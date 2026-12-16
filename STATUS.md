# OpenBrowse — STATUS

Last updated: 2026-12-15.

## What this is

Standalone browser engine + MCP server extracted from Parity's browser layer as a
**separate branch of the engine** — Parity is left untouched and keeps its own copy.
One engine serves OpenCode (via the plugin/MCP) and any other MCP client.

Location: `/Users/n/openbrowse` (git repo, initial commit `0037f96` + plugin work,
no remote yet). Binary installed at `~/.local/bin/openbrowse` (v0.1.0).

## Done

### Core engine (0.1.0)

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

### OpenCode plugin (`packages/opencode-plugin`, npm name `opencode-openbrowse`)

- Plugin package with `Plugin.define({ id: "openbrowse" })` server part:
  - auto-registers the `openbrowse` MCP via `ctx.mcp.transform` (local, `protocol: "legacy"`, codemode default true); resolves binary from `options.binary` → `OPENBROWSE_BIN` → `~/.local/bin/openbrowse` → Homebrew paths → `~/openbrowse/target/release/openbrowse` → `openbrowse` on PATH;
  - options: `binary`, `headless`, `backend`, `imageEngine`, `codemode`;
  - commands `web-review` and `web-compare` (renamed from `review`/`compare` to avoid colliding with OpenCode's built-in `/review`; verified built-in `/review` stays intact).
- Verified with OpenCode 2.4.5 in a temp project whose `opencode.json` has only `"plugins": ["/Users/n/openbrowse/packages/opencode-plugin"]`:
  - `opencode plugin list` → `openbrowse local /Users/n/openbrowse/packages/opencode-plugin`;
  - server log → `mcp connected server=openbrowse tools=26`;
  - API `/api/mcp` for that location → `openbrowse connected`; `/api/command` → `web-review`, `web-compare` registered alongside built-in `review`.

### Pinned-tab highlighting (2026-12-15)

- In-page overlay: pinned gets its own violet treatment — violet frame glow, violet status pill with a 📌 label, and a persistent 3px violet top bar that stays while pinned (`OVERLAY_JS` in `src/browser_tools.rs`).
- Extension toolbar: real action icons (`extension/icons/`) plus a violet "PIN" badge and a "pinned to tab N" title while pinned; badge/title re-sync at startup and when the pinned tab is closed (`extension/src/background.js`).
- Colored tab group (always on): pinning moves the tab into a purple group titled "🤖 agent"; unpinning dissolves it (only OpenBrowse's own group is ever ungrouped).
- `tabs_context` marks each tab with `pinned` (CDP `Browser::is_pinned`; extension reads storage); top-level `pinned` id unchanged.
- `smoke.py` tool count 26 → 28 (stale since the pin tools landed; README already said 28).
- Chrome's tab strip and its "started debugging" infobar are Chrome-owned surfaces: no extension/CDP API recolors them. Group + badge + overlay are the closest available marks.

### Verification

- `cargo test`: 18/18 (2026-12-15).
- MCP image content fix: OpenCode rejected the Anthropic-style `{type:"image",source:{media_type,data}}` block; server now emits MCP-spec `{type:"image", data, mimeType}`; verified in live session (screenshot rendered in-chat) and in smoke.
- `python3 scripts/smoke.py`: 16/16 checks with isolated headless Chrome (navigate, page_snapshot refs, console error, inspect contrast/tokens, design_audit, screenshot image block, latest.png, click, eval, read_page, compare mismatch=0.0 + image, activity.jsonl, close).
- Extension bridge plumbing: fake-extension probe passed native host `ready` → `hello` → MCP `tabs_context` → host forward → fake response. Installer tested with a temp HOME (writes all browser manifests + wrapper).
- Plugin is active in the user's global OpenCode config: `~/.config/opencode/opencode.json` has `"plugins": ["/Users/n/openbrowse/packages/opencode-plugin"]` (backup `opencode.json.bak-20261214-pre-openbrowse`). Live session tool catalog shows the 26 openbrowse tools and the MCP instructions; a live `tools["openbrowse"].tabs_context({})` call returned `{"backend":"cdp","running":false,"tabs":[]}`.
- Real Chrome extension not yet loaded in the user's Chrome profile; real native host not yet installed in the real HOME (only tested with temp HOME).

## Not done yet / next

1. **Real-time viewer effort (agreed)**: Sculta (or similar) watches `latest.png` + tails `activity.jsonl`, or a live stream/RPC; decide event schema and viewer UI. Possibly add human takeover / richer live events.
2. **Distribution (agreed)**: `.github/workflows/release.yml` added (builds macOS arm64/x86_64 + Linux x86_64/arm64 tarballs on `v*` tags). Still to do: create the GitHub remote (`gh` is logged in as vortex-303; `vortex-303/openbrowse` does not exist yet; decide public vs private), push, tag `v0.1.0`, publish `opencode-openbrowse` to npm, extension packaging/Web Store, final LICENSE/author naming for any paid listing.
3. **Hardening**: extension per-origin optional permissions; Windows native host not supported yet; compare sheet latest sync; concurrency (one browser per MCP process); TUI footer/panel part for the plugin if wanted.

## Quick checks

```sh
cd ~/openbrowse
cargo test
python3 scripts/smoke.py
openbrowse doctor
```
