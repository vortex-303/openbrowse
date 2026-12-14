# opencode-openbrowse

OpenCode plugin for [OpenBrowse](../../README.md). It:

- **auto-registers the `openbrowse` MCP server** (26 browser tools) so you don't edit `mcp.servers` by hand;
- adds **`/web-review <url>`** — full web review loop: console errors, failed requests, screenshot, design audit, inspect, prioritized revisions;
- adds **`/web-compare <url> <design>`** — pixel-compare a page against a design image or a staging URL, name the cause of each mismatch, and re-check after edits.

## Use from this repo

1. Build and install the `openbrowse` binary (`../../scripts/install.sh`, or `cargo install --path ../..`).
2. Add the plugin to `~/.config/opencode/opencode.json`:

```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "plugins": [
    "/Users/you/openbrowse/packages/opencode-plugin"
  ]
}
```

With options:

```jsonc
{
  "plugins": [
    {
      "package": "/Users/you/openbrowse/packages/opencode-plugin",
      "options": {
        "binary": "/Users/you/.local/bin/openbrowse",
        "headless": true,
        "backend": "auto",
        "imageEngine": "native"
      }
    }
  ]
}
```

3. Check `opencode mcp list` — it should show `✓ openbrowse connected`. Then use `/web-review http://localhost:3000` or ask OpenCode to review a page.

## From npm (once published)

```sh
opencode plugin add opencode-openbrowse
```

or add `"opencode-openbrowse"` to `plugins` in your OpenCode config.

## Options

| Option | Values | Default |
|---|---|---|
| `binary` | path to `openbrowse` | `OPENBROWSE_BIN`, then `~/.local/bin/openbrowse`, Homebrew paths, `~/openbrowse/target/release/openbrowse`, then `openbrowse` on `PATH` |
| `headless` | `true` / `false` | `false` — a visible Chrome window opens; set `true` to hide it |
| `backend` | `auto` \| `extension` \| `cdp` | `auto` — uses your connected Chrome extension if present, else isolated Chrome |
| `imageEngine` | `auto` \| `native` \| `ocr` \| `off` | `auto` (= `native` image blocks in MCP) |
| `codemode` | `true` / `false` | `true` — tools under `tools.openbrowse.*` in Code Mode; `false` exposes them directly as `openbrowse_*` |

Any option can also be set with the matching `OPENBROWSE_*` environment variable; options take precedence only for `headless`, `backend`, `imageEngine` when provided.

## Notes

- The plugin only registers the MCP server and commands. It does not bundle the Rust binary; install `openbrowse` first.
- A user-defined `openbrowse` MCP entry is replaced by the plugin's config (same server name). Remove manual `mcp.servers.openbrowse` entries when switching to the plugin.
- Extension mode (your own signed-in Chrome) still needs the one-time setup in [../../extension/README.md](../../extension/README.md).
