# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

Developers running coding agents (OpenCode first, any MCP client second) who need their agent to see and drive real web pages: debugging local dev servers, visual revisions against designs, and research on live sites. They live in a terminal; the landing page visitor is deciding whether to install in the next five minutes.

## Product Purpose

OpenBrowse gives coding agents a real Chrome over MCP — navigate, click, type, read pages, screenshot, inspect computed styles/design tokens/WCAG contrast, pixel-compare against a design, and debug console/network/perf while the agent works. Success = the visitor understands in seconds what the agent gains and installs it the same day.

## Positioning

A standalone browser engine extracted from Parity: trusted real-browser input + native image blocks + design-level inspection (computed styles, tokens, contrast, pixel-diff) as MCP tools, plus a bridge to the user's own signed-in Chrome through an MV3 extension — with passwords, one-time codes and card values scrubbed from every tool result. Neighboring "browser for agents" tools do not ship the own-Chrome bridge with secret scrubbing, nor the design-audit/pixel-compare toolset.

## Operating Context

- Install: `git clone` the repo, `scripts/install.sh` (builds release, installs `~/.local/bin/openbrowse`), then register the OpenCode plugin (`packages/opencode-plugin`) in `~/.config/opencode/opencode.json`; it auto-registers the MCP server and adds `/web-review` and `/web-compare` commands.
- Backends: isolated Chrome via CDP (own profile), or the user's Chrome via extension + native host.
- Platform binaries: macOS arm64/x86_64 + Linux x86_64/arm64 (release workflow on `v*` tags).
- While the agent works, the page shows an "OpenBrowse is working" overlay (orange `#ff7a1a` glow, agent cursor, status pill; persistent focus glow on the focused tab).

## Capabilities and Constraints

- 36 MCP tools (incl. extension-backend tabs_group/group_info/tabs_ungroup, record_start/record_stop session recordings, fill_form/cookies/pdf): tabs/navigation, reading (snapshot with stable refs), interaction (batch form fill), visual/design (screenshot, inspect, design_audit, compare, pdf), debugging (console, network, cookies with session-value masking, perf, eval), lifecycle + evidence (activity journal, frame recordings).
- Rust binary, MIT license, v0.1.0. Repo is public (pushed 2026-12-15, tag v0.1.0); no npm/brew publication yet. Install on the page: `cargo install --git` one-liner as the lead method + the working git-clone procedure as fallback + agent-skill step (skill bundled at `skills/openbrowse/`, user decision 2026-12-15, superseding the git-clone-only decision of 2026-12-14).
- GitHub repo URL: `https://github.com/vortex-303/openbrowse` (remote not pushed yet — landing links must not promise stars/issues that cannot exist).
- Landing page lives at `landing/index.html`, deployed to Cloudflare Pages (`openbrowse.pages.dev`), static single file, no build step (see DEPLOY.md).
- Undecided: none blocking; npm publish is a distribution TODO, not a page constraint.

## Brand Commitments

- Name: **OpenBrowse** (confirmed 2026-12-14; "openscreen" was an earlier working name, not used).
- User-stated landing constraints: super minimalistic, modern look, one-line/quick install instruction, URL `openbrowse.pages.dev`.
- Voice: direct, technical, no hype — matches README ("A real browser for coding agents, over MCP").
- Product identity color in-browser: orange `#ff7a1a` (agent overlay).

## Evidence on Hand

- `README.md`: quick start, 33-tool table, backend diagram, overlay description.
- `STATUS.md`: build state, verified smoke tests (17/17 cargo, 16/16 smoke), distribution checklist.
- `DEPLOY.md`: live URL, deploy command, wrangler caveats.
- Live site: https://openbrowse.pages.dev (previous minimal version, being redesigned).
- Absent and must not be fabricated: testimonials, user counts, benchmarks, pricing, GitHub stars/activity.

## Product Principles

1. Honest early stage — show what verifiably works; never invent social proof.
2. Speak agent-first — the reader's agent is the user; terminology comes from the README (MCP, tools, backends).
3. Install is the conversion — every design decision serves "clone → install → plugin registered" in minutes.
4. Show, don't claim — real tool output (snapshot refs, audit values, screenshots) is the strongest evidence the product has.