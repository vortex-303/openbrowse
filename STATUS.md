# OpenBrowse — STATUS

Last updated: 2026-12-14.

## What this is

Standalone browser engine + MCP server extracted from Parity's browser layer
(`browser.rs`, `browser_tools.rs`, `chrome_native.rs`, `image_fit.rs`, `ocr.rs`).
One implementation serves Parity's TUI and OpenCode (or any MCP client).

Location: `/Users/n/openbrowse` (git repo, initial commit local, no remote yet).
Binary installed at `~/.local/bin/openbrowse` (v0.1.0).

## Done (MVP)

- Rust crate + binary `openbrowse`:
  - `openbrowse mcp` (default): MCP stdio server, 26 browser tools, `serverInfo.name = openbrowse`, usage instructions in MCP `initialize`.
  - `openbrowse doctor`: config dir, image engine, Chrome path, extension bridge sockets, OCR, image caps.
  - Legacy entry points kept: `--browser-mcp`, `--chrome-native-host`.
  - `OPENBROWSE_*` env vars, with `PARITY_*` accepted as fallback; config dir `~/.openbrowse`.
- Both backends:
  - isolated Chrome via CDP (own profile under `~/.openbrowse/browser/profile`; headed by default, headless with `OPENBROWSE_BROWSER_HEADLESS=1`);
  - user's own Chrome via MV3 extension `extension/` + native host `com.openbrowse.browser` (wrapper installed by `scripts/install-browser-host.sh` to `~/.openbrowse/bin/openbrowse-chrome-native-host`).
- Image engine: standalone default `auto` → `native` (screenshot/compare return MCP image blocks + saved path); `ocr` (macOS Vision helper via `scripts/install-ocr.sh`), `off` (path only).
- Real-time groundwork: newest screenshot mirrored to `<config>/browser/screenshots/latest.png`; every tool call appended to `<config>/browser/activity.jsonl` (no args/typed text); in-page agent overlay in headed mode.
- Docs: README, extension/README, `examples/opencode.json`, MIT LICENSE, `scripts/smoke.py`.
- Verified:
  - `cargo test`: 17/17.
  - `python3 scripts/smoke.py`: 14/14 checks with isolated headless Chrome (navigate, page_snapshot refs, console error, inspect contrast/tokens, design_audit, screenshot image block, click, eval, read_page, compare mismatch=0.0 + image, close).
  - Extension bridge plumbing: fake-extension probe passed native host `ready` → `hello` → MCP `tabs_context` → host forward → fake response. Installer tested with a temp HOME (writes all browser manifests + wrapper).
  - OpenCode 2.4.5: temp project `opencode.json` with `mcp.servers.openbrowse` (`protocol: legacy`) → `opencode mcp list` shows `✓ openbrowse connected` (second call after project loads).

## Not done yet / next

1. **OpenCode plugin wrapper** (`opencode-openbrowse` npm package) for one-line install/marketplace distribution: server part registers the MCP via `ctx.mcp.transform`, adds `/review`/`/compare` commands, a web-review skill/subagent, and TUI footer/panel. MCP config entry works today without it.
2. **Real Parity dedupe**: make Parity depend on this crate (the browser engine is still duplicated in `~/parity`; Parity untouched so far). Keep `PARITY_*` fallback and OCR/image_fit compatibility.
3. **Real-time viewer effort**: Sculta (or similar) polls `latest.png` + tails `activity.jsonl`, or a live stream/RPC; decide event schema and viewer UI. Possibly add human takeover / live Chrome window controls.
4. **Distribution**: decide GitHub repo/remote, release binaries (macOS arm64/x86_64, Linux), extension packaging/Web Store, LICENSE/author naming, maybe paid marketplace listing; OpenCode plugin package on npm.
5. **Hardening**: extension per-origin optional permissions; Windows native host not supported yet; `OPENBROWSE_BROWSER_OVERLAY` docs; compare sheet latest sync; concurrency (one browser per MCP process).

## Quick checks

```sh
cd ~/openbrowse
cargo test
python3 scripts/smoke.py
openbrowse doctor
```
