#!/usr/bin/env python3
"""End-to-end smoke test for the OpenBrowse MCP server (isolated Chrome/CDP backend).

Usage: python3 scripts/smoke.py [path-to-openbrowse-binary]

Serves a tiny local page, speaks MCP over stdio, and checks the dev/design-review
loop: navigate, snapshot, console, inspect, design_audit, screenshot image block,
click, eval, fill_form, cookies, pdf, compare, close_browser.
"""
import functools
import http.server
import json
import os
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target/release/openbrowse"
if not BIN.exists():
    sys.exit(f"binary not found: {BIN} (run: cargo build --release)")

HTML = """<!doctype html><html><head><title>OpenBrowse Smoke</title><style>
:root{--brand:#2563eb}body{font-family:system-ui;margin:24px}h1{color:var(--brand)}
button{background:var(--brand);color:#fff;padding:8px 16px;border-radius:8px}
</style></head><body><h1>OpenBrowse probe</h1><p id="msg">ready</p>
<button id="go" onclick="document.getElementById('msg').textContent='clicked';console.log('button was clicked')">Click me</button>
<form><input id="nm" name="nm"><input id="em" type="email"><select id="sz"><option value="s">S</option><option value="m">M</option></select><input id="ok" type="checkbox"></form>
<script>console.error('probe-error-boom')</script></body></html>"""


class Handler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        body = HTML.encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Set-Cookie", "smoke=1; Path=/")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def main():
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    threading.Thread(target=server.serve_forever, daemon=True).start()
    tmp = tempfile.mkdtemp(prefix="openbrowse-smoke-")
    env = os.environ.copy()
    env.update(
        {
            "OPENBROWSE_BROWSER_BACKEND": "cdp",
            "OPENBROWSE_BROWSER_HEADLESS": "1",
            "OPENBROWSE_BROWSER_IMAGE_ENGINE": "native",
            "OPENBROWSE_CONFIG_DIR": os.path.join(tmp, "cfg"),
        }
    )
    proc = subprocess.Popen(
        [str(BIN), "mcp"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=env,
    )
    seq = 0

    def rpc(method, params=None):
        nonlocal seq
        seq += 1
        proc.stdin.write(json.dumps({"jsonrpc": "2.0", "id": seq, "method": method, "params": params or {}}) + "\n")
        proc.stdin.flush()
        line = proc.stdout.readline()
        if not line:
            raise RuntimeError("server exited: " + proc.stderr.read())
        return json.loads(line)

    failed = []

    def check(name, condition, detail=""):
        print(("PASS " if condition else "FAIL ") + name + (f" — {detail}" if detail else ""))
        if not condition:
            failed.append(name)

    def call(name, args=None):
        response = rpc("tools/call", {"name": name, "arguments": args or {}})
        result = response.get("result", response)
        text = next((c["text"] for c in result.get("content", []) if c.get("type") == "text"), "")
        try:
            data = json.loads(text)
        except Exception:
            data = {"raw": text}
        return result, data

    try:
        init = rpc("initialize", {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "smoke", "version": "1"}})
        info = init["result"]["serverInfo"]
        check("initialize", info["name"] == "openbrowse" and "instructions" in init["result"], f"{info['name']} {info['version']}")
        proc.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
        proc.stdin.flush()
        tools = [t["name"] for t in rpc("tools/list")["result"]["tools"]]
        check("tools/list", len(tools) == 36, f"{len(tools)} tools")

        result, data = call("navigate", {"url": f"http://127.0.0.1:{port}/"})
        check("navigate", not result.get("isError"), data.get("url", data.get("raw", "")[:80]))

        result, data = call("page_snapshot")
        refs = [t.get("ref") for t in data.get("targets", []) if t.get("ref")]
        check("page_snapshot", not result.get("isError") and len(refs) > 0 and "OpenBrowse probe" in str(data.get("texts", "")), f"{len(refs)} refs")

        result, data = call("console_messages", {"level": "all"})
        errors = [m.get("text", "") for m in data.get("messages", [])]
        check("console_messages", any("probe-error-boom" in e for e in errors), f"{len(errors)} messages")

        result, data = call("inspect", {"selector": "button"})
        tokens = data.get("tokens_matching", {})
        check("inspect", data.get("contrast", {}).get("ratio", 0) > 4.5 and "--brand" in tokens.values(), f"contrast {data.get('contrast', {}).get('ratio')}, tokens {tokens}")

        result, data = call("design_audit")
        check("design_audit", "--brand" in data.get("root_vars", {}) and len(data.get("colors", [])) >= 2, f"{len(data.get('colors', []))} colors")

        result, data = call("screenshot", {"full_page": True})
        images = [c for c in result.get("content", []) if c.get("type") == "image"]
        shot_path = data.get("path", "")
        latest = Path(env["OPENBROWSE_CONFIG_DIR"]) / "browser" / "screenshots" / "latest.png"
        check("screenshot", bool(images) and images[0].get("mimeType") == "image/png" and bool(images[0].get("data")) and Path(shot_path).is_file(), f"image block ({images[0].get('mimeType') if images else 'none'}) + {Path(shot_path).name}")
        check("latest.png", latest.is_file() and latest.stat().st_size > 0, str(latest.name))

        result, data = call("click", {"selector": "#go"})
        check("click", data.get("clicked") is True, str(data.get("method")))
        result, data = call("eval", {"expression": "document.getElementById('msg').textContent"})
        check("eval", data.get("result") == "clicked", str(data.get("result")))

        result, data = call("read_page")
        check("read_page", "clicked" in data.get("text", ""), data.get("title", ""))

        result, data = call("fill_form", {"fields": [
            {"selector": "#nm", "value": "Ada"},
            {"selector": "#em", "value": "ada@example.dev"},
            {"selector": "#sz", "value": "m"},
            {"selector": "#ok", "value": True},
        ]})
        check("fill_form", data.get("filled") == 4, str(data.get("results"))[:120])
        result, data = call("eval", {"expression": "document.getElementById('nm').value + '/' + document.getElementById('sz').value + '/' + document.getElementById('ok').checked"})
        check("fill_form applied", data.get("result") == "Ada/m/true", str(data.get("result")))

        result, data = call("cookies", {})
        smoke_cookie = next((c for c in data.get("cookies", []) if c.get("name") == "smoke"), None)
        check("cookies list", smoke_cookie is not None and smoke_cookie.get("value") == "1", f"{data.get('count')} cookies")
        result, data = call("cookies", {"action": "set", "cookies": [{"name": "extra", "value": "42", "url": f"http://127.0.0.1:{port}/"}]})
        check("cookies set", data.get("set") == 1, str(data.get("raw", ""))[:80])
        result, data = call("cookies", {"action": "clear"})
        check("cookies clear guarded", result.get("isError") is True, str(data.get("raw", ""))[:80])

        result, data = call("pdf", {})
        pdf_path = Path(data.get("path", ""))
        check("pdf", pdf_path.is_file() and pdf_path.read_bytes()[:5] == b"%PDF-", data.get("path", ""))

        if shot_path:
            result, data = call("compare", {"design": shot_path, "url": f"http://127.0.0.1:{port}/", "full_page": True})
            mismatch = data.get("mismatch_pct", data.get("mismatch", data.get("mismatch_percent")))
            check("compare", not result.get("isError") and mismatch is not None, f"mismatch={mismatch}")
            images = [c for c in result.get("content", []) if c.get("type") == "image"]
            check("compare returns image", bool(images), f"{len(images)} image block(s)")

        result, data = call("close_browser")
        check("close_browser", data.get("closed") is True or not result.get("isError"))
        activity = Path(env["OPENBROWSE_CONFIG_DIR"]) / "browser" / "activity.jsonl"
        lines = activity.read_text().splitlines() if activity.is_file() else []
        events = [json.loads(line) for line in lines if line.strip()]
        check("activity.jsonl", len(events) >= 10 and all("tool" in e and "ts" in e for e in events), f"{len(events)} events")
    finally:
        try:
            proc.stdin.close()
        except Exception:
            pass
        try:
            proc.wait(timeout=5)
        except Exception:
            proc.kill()
        server.shutdown()

    if failed:
        print(f"\n{len(failed)} FAILED: {', '.join(failed)}")
        sys.exit(1)
    print("\nSMOKE OK")


if __name__ == "__main__":
    main()
