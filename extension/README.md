# OpenBrowse Browser Bridge

MV3 extension that connects an existing Chrome-family browser to OpenBrowse via a local native-messaging host. Loaded unpacked for development.

## Install

```sh
# Build the binary used by the native host wrapper.
cargo build --release

# Install the native-messaging host for Chrome/Chromium/Edge/Brave/Arc/Vivaldi/Opera.
scripts/install-browser-host.sh
```

Then:

1. Open `chrome://extensions`.
2. Enable **Developer mode**.
3. Choose **Load unpacked** and select this `extension/` directory.
4. Open the extension popup and confirm it says **connected**.

The extension ID is fixed by the `key` field in `manifest.json` and is printed by the installer. Do not change the key unless you also reinstall the native host manifest (name: `com.openbrowse.browser`).

The extension requests `<all_urls>` so page scripting and `captureVisibleTab` work without a user gesture on every page. Per-origin optional permissions are a later hardening step.

## Backend selection

```sh
OPENBROWSE_BROWSER_BACKEND=auto       # extension when connected, otherwise CDP (default)
OPENBROWSE_BROWSER_BACKEND=extension  # require the signed-in browser
OPENBROWSE_BROWSER_BACKEND=cdp        # require the isolated Chrome profile
```

With the extension active, OpenBrowse uses your existing Chrome profile and tabs. CDP remains available for isolated, zero-install automation.

## How it works (0.1.0)

Every page tool (`read_page`, `page_snapshot`, `click`, `type`, `screenshot`, `eval`, `inspect`, `design_audit`, `compare`, `console_messages`, `network_requests`, `perf`, …) is written once in OpenBrowse (`src/browser_tools.rs`) on top of the Chrome DevTools Protocol. The extension only:

- answers tab commands (`tabs_*`, `navigate`, `close_browser`) with `chrome.tabs`;
- attaches `chrome.debugger` to the selected tab on the first page tool (`cdp_attach`), forwards commands (`cdp_send`), and buffers the tab's events, the last 500 (`cdp_events`).

So the extension backend and the isolated CDP backend behave the same, including trusted mouse/keyboard input, console exceptions, network capture, device emulation and full-page screenshots.

While attached, Chrome shows its “OpenBrowse Browser Bridge started debugging this browser” bar. Attach is lazy and the debugger detaches after 10 minutes without use, or on `close_browser`. DevTools can stay open at the same time. Cancelling from the bar detaches; OpenBrowse re-attaches on its next browser tool.

## Pin presentation

While a tab is pinned the extension marks itself in Chrome's UI: a violet "PIN" badge and a
"pinned to tab N" title on the toolbar icon, and the pinned tab sits in a purple group titled
"🤖 agent" (always on; unpinning dissolves it). Chrome's tab strip and its
"started debugging" infobar are Chrome-owned surfaces — no extension or CDP API recolors them —
so the group, the badge and the in-page overlay are the closest available marks.
Reload the unpacked extension in `chrome://extensions` after pulling changes.

## Current limits

- Chrome/Chromium-family only.
- Unpacked install only; no Web Store package yet.
- Restricted pages (`chrome://`, Chrome Web Store, PDF viewer) cannot be debugged; navigate to a normal page first.
- `file://` pages need “Allow access to file URLs” for the extension in `chrome://extensions`.
