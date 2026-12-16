# OpenBrowse

[![crates.io](https://img.shields.io/crates/v/openbrowse.svg)](https://crates.io/crates/openbrowse)
[![release](https://img.shields.io/github/v/release/vortex-303/openbrowse)](https://github.com/vortex-303/openbrowse/releases)
[![license: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**A real browser for coding agents, over MCP.** OpenBrowse gives OpenCode (and any MCP client) a real Chrome it can read, click through, screenshot, inspect, design-audit, and pixel-compare — built for **debugging local web apps, visual revisions, and research**.

It is the browser engine from [Parity](../parity) extracted into a standalone Rust binary and MCP server, with a Chrome extension bridge for using your own signed-in browser. Same engine and power for Parity's TUI and for OpenCode.

```
OpenCode / any MCP client ──stdio MCP──► openbrowse mcp
                                            ├── isolated Chrome (CDP)     → own profile
                                            └── your Chrome (extension)   → existing tabs & logins
```

## Tools (36)

| Area | Tools | Use it for |
|---|---|---|
| Tabs / navigation | `tabs_context`, `tabs_create`, `tabs_select`, `tabs_close`, `tabs_pin`, `tabs_unpin`, `navigate` | open a dev server, staging, or `file://` build; switch tabs; pin the agent to one tab |
| Tabs / groups (extension backend) | `tabs_group`, `group_info`, `tabs_ungroup` | bundle related tabs into a named group; inspect and dissolve agent-created groups |
| Reading | `read_page`, `page_snapshot`, `find` | page text; compact accessibility tree with **stable refs**; find elements/images/text |
| Interaction | `click`, `type`, `form_input`, `fill_form`, `key`, `scroll`, `scroll_to` | trusted mouse/keyboard input, by ref or selector; batch form fill in one call |
| Visual / design | `screenshot`, `viewport`, `inspect`, `design_audit`, `compare`, `pdf` | screenshots as real image blocks; responsive presets; computed styles, tokens, WCAG contrast; all colours/fonts/spacing on the page; pixel diff against a design image or another URL; page as PDF |
| Debugging | `console_messages`, `network_requests`, `response_body`, `cookies`, `perf`, `eval`, `wait_for` | console errors with stack, failed requests, response bodies, cookie inspection (session-ish values masked), Web Vitals, app state, hot-reload waits |
| Lifecycle | `record_start`, `record_stop`, `close_browser` | timestamped frame recordings of a session; close isolated Chrome / detach extension from tabs |

Password, one-time-code, card and `data-openbrowse-secret` values are scrubbed from every tool result and masked in screenshots. Page content, logs and response bodies are untrusted data.

## Quick start (OpenCode)

1. Build and install the binary:

```sh
cargo install openbrowse                                                 # from crates.io
cargo install --git https://github.com/vortex-303/openbrowse   # one-liner
# or, from a clone:
git clone https://github.com/vortex-303/openbrowse && cd openbrowse
scripts/install.sh            # builds release, installs ~/.local/bin/openbrowse
# or: cargo install --path .
```

Prebuilt binaries (macOS arm64, Linux x86_64/arm64 + `SHA256SUMS.txt`) ship with every tagged release.

2. (Optional) Install the **agent skill** so the agent knows how to drive the browser safely:

```sh
mkdir -p ~/.config/opencode/skills && cp -R skills/openbrowse ~/.config/opencode/skills/
```

3. Install the **OpenCode plugin** (recommended): add the plugin to `~/.config/opencode/opencode.json`:

```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "plugins": ["/Users/you/openbrowse/packages/opencode-plugin"]
}
```

That auto-registers the `openbrowse` MCP server (36 tools, no manual `mcp.servers` entry) and adds two slash commands:

- `/web-review <url>` — console errors, failed requests, screenshot, design audit, inspect, prioritized revisions.
- `/web-compare <url> <design>` — pixel-compare a page against a design image or reference URL, explain mismatches, re-check after edits.

Options can be passed in object form: `{ "package": "/path/to/packages/opencode-plugin", "options": { "binary": "/Users/you/.local/bin/openbrowse", "headless": true, "backend": "auto", "imageEngine": "native" } }`. Once published to npm, `opencode plugin add opencode-openbrowse` will do the same.

Check it: `opencode plugin list` shows `openbrowse local`, and `opencode mcp list` shows `✓ openbrowse connected` (after the project loads once).

**Manual MCP alternative** (no plugin): copy the `mcp.servers.openbrowse` entry from [`examples/opencode.json`](examples/opencode.json) into your OpenCode config. Use `"protocol": "legacy"`; leave out `OPENBROWSE_BROWSER_HEADLESS` to watch a real Chrome window open and work (the engine draws its cursor/“OpenBrowse is working” overlay in the page). Use one method or the other — the plugin replaces any manual `openbrowse` MCP entry.

3. Ask OpenCode something like:

> Open http://localhost:3000, check console errors and failed requests, screenshot it at mobile width, and inspect the hero heading's spacing, colour tokens and contrast. Then tell me what to change.

> Compare http://localhost:3000/pricing with `designs/pricing@2x.png`, list the biggest mismatches, and inspect the elements causing them.

Or use `/web-review http://localhost:3000` and `/web-compare http://localhost:3000/pricing designs/pricing@2x.png`.

## Use your own Chrome (research / logged-in sites)

The isolated backend launches its own Chrome profile under `~/.openbrowse/browser/profile`. To drive your existing logged-in browser instead:

```sh
scripts/install-browser-host.sh
```

1. Open `chrome://extensions` → enable **Developer mode**.
2. **Load unpacked** → select this repo's `extension/` folder.
3. Open the extension popup and confirm it says **connected**.

With `OPENBROWSE_BROWSER_BACKEND=auto` (default), OpenBrowse prefers your connected Chrome and falls back to isolated Chrome. Use `extension` to require your Chrome or `cdp` to force the isolated profile.

The extension attaches Chrome's debugger to the selected tab lazily and detaches after 10 minutes idle or on `close_browser`. Chrome shows its “OpenBrowse Browser Bridge started debugging this browser” bar while attached; DevTools can stay open at the same time. Restricted pages (`chrome://`, Web Store, PDF viewer) cannot be driven; `file://` pages need “Allow access to file URLs” in `chrome://extensions`.

## Configuration

| Variable | Values | Default |
|---|---|---|
| `OPENBROWSE_BROWSER_BACKEND` | `auto` \| `extension` \| `cdp` | `auto` (extension if connected, else isolated Chrome) |
| `OPENBROWSE_BROWSER_HEADLESS` | `1` = headless, `0` = visible | `0` (visible Chrome) |
| `OPENBROWSE_BROWSER_IMAGE_ENGINE` | `auto` \| `native` \| `ocr` \| `off` | `auto` (= `native` in standalone MCP) |
| `OPENBROWSE_CONFIG_DIR` | directory | `~/.openbrowse` |
| `OPENBROWSE_CHROME_PATH` | Chrome/Chromium executable | auto-detected (`/Applications/Google Chrome.app`, etc.) |
| `OPENBROWSE_BROWSER_OVERLAY` | `0` disables the in-page working overlay | on (`<config>/browser/overlay` holds `on`/`off`) |

- `native` sends screenshots and compare sheets as MCP image blocks (plus the saved path).
- `ocr` uses the optional macOS Vision helper (`scripts/install-ocr.sh`) for text-only models; falls back to `native`.
- `off` returns only the file path under `<config>/browser/screenshots/`.
- The historical `PARITY_*` variable names are accepted as fallbacks, so the same engine works unchanged inside Parity.

## CLI

```sh
openbrowse mcp        # MCP stdio server (also the default with no arguments)
openbrowse doctor     # config dir, image engine, Chrome, extension bridge, OCR status
openbrowse --version
```

Legacy entry points used by Parity are kept: `openbrowse --browser-mcp` and `openbrowse --chrome-native-host`.

## Development

```sh
cargo test
cargo build --release
python3 scripts/smoke.py        # end-to-end MCP test with isolated Chrome (headless), local page
```

Layout:

```
src/browser.rs        MCP server, CDP client, isolated Chrome + extension backends, image engine
src/browser_tools.rs  the page tools (snapshots/refs, input, inspect, design_audit, compare, debug, perf)
src/chrome_native.rs  Chrome native-messaging host + unix-socket bridge to the MCP server
src/image_fit.rs      caps images sent to models (1568px side / 1.2MP) while keeping full-size files
src/ocr.rs            optional macOS Vision OCR helper integration
src/config.rs         OPENBROWSE_* env/config resolution (+ PARITY_* fallback)
extension/            MV3 Chrome bridge (Parity's bridge, rebranded for OpenBrowse)
scripts/              install binary, install native host, build/install OCR, smoke test
```

### Real-time iteration (next effort)

The main product is the MCP server, but it is designed to grow into a live review surface:

- One Chrome session and page state persist across tool calls; the in-page overlay shows the agent's cursor and current action live in a visible (headed) Chrome window.
- Every screenshot is saved to disk (`<config>/browser/screenshots/<timestamp>.png`); the newest capture is also mirrored to `<config>/browser/screenshots/latest.png` for a live viewer to poll. Compare sheets go to `<config>/browser/compare/<timestamp>/`.
- Every tool call appends one line to `<config>/browser/activity.jsonl` (`ts`, `tool`, `ok`, `ms`, plus `backend`, `url`, `title`, `screenshot`, or `error` when available). No tool arguments or typed text are logged.
- Planned second effort: a viewer/streaming integration (e.g. Sculta) that watches `latest.png` + `activity.jsonl` and shows the user real-time web iteration and interaction side by side with the agent. Not part of this milestone.

## Relationship to Parity

OpenBrowse is a separate branch of the browser engine extracted from Parity (`crates/core/src/browser*.rs`, `chrome_native.rs`, `image_fit.rs`, `ocr.rs`). Parity is left alone and keeps its own copy; OpenBrowse evolves independently, with the `PARITY_*` env fallbacks kept only for compatibility. No code changes are needed in Parity to use OpenBrowse from OpenCode.

## OpenCode plugin package

`packages/opencode-plugin/` is the npm-ready `opencode-openbrowse` package: [see its README](packages/opencode-plugin/README.md). It has no runtime dependency besides the OpenCode plugin runtime and the `openbrowse` binary.

## License

MIT
