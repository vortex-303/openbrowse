# OpenBrowse tool map

Generated from the binary's tool registrations — do not edit by hand.

- `tabs_context` — List open Chrome tabs and the selected tab (with the pinned tab, if any).
- `tabs_create` — Open a new Chrome tab and select it. Agent-opened tabs join the numbered OpenBrowse group automatically (extension backend); group_number joins (or creates) that numbered group instead; group:false opts out.
- `tabs_select` — Select an open Chrome tab by id or id prefix.
- `tabs_close` — Close a Chrome tab by id, or the selected tab.
- `tabs_pin` — Bind the agent's focus to a numbered group (extension backend): `group` picks it, omitted pins the selected tab's group (creating one if needed). Selecting outside the group is refused; re-pinning switches focus. On CDP without `group`, binds the selected tab.
- `tabs_unpin` — Release the pinned group (or tab on CDP); tools may act on any tab again.
- `tabs_group` — Group the given tab ids into a numbered colored group (extension backend); the chip shows the number. Returns the group number, color and title.
- `group_info` — Everything about one numbered group: its tabs, color, pinned state and selection.
- `tabs_ungroup` — Dissolve a numbered group (refused while it is pinned).
- `navigate` — Navigate the selected tab to an http(s):// or file:// URL (dev servers like http://localhost:3000 included), creating a tab if needed.
- `read_page` — Read the selected page's title, URL and text (scripts/styles removed). Long pages: use offset.
- `page_snapshot` — List visible text, interactive targets and images with refs like k3f9e12 (use them with click/type/form_input/scroll_to/inspect/screenshot). A ref stays valid while its element is on the page; after navigation or reload take a new snapshot. Values of password/code/card fields are hidden.
- `find` — Find controls, images, or text by label, role, kind, or query (takes a fresh snapshot; results carry refs).
- `click` — Click an element by ref (preferred) or CSS selector with a real mouse event at its centre, or click page coordinates x,y. Reports if something covers the element.
- `type` — Type text with real key input. With ref/selector the field is focused and its content replaced (clear:false appends). submit:true presses Enter. The text is never echoed back.
- `form_input` — Set an input, textarea, select, checkbox, or radio value by ref or selector (fires input/change, works with React-controlled fields).
- `fill_form` — Fill many fields in one call: fields is a list of {ref|selector, value} with the same semantics as form_input (selects, checkboxes, sensitive-field masking). Returns per-field outcomes.
- `scroll_to` — Scroll an element into view by ref or selector.
- `key` — Press a keyboard key such as Enter, Tab, Escape, or an arrow key.
- `scroll` — Scroll the page with the mouse wheel (delta_y px, default 600; negative scrolls up) at x,y or the viewport centre. Reports scrollY before/after.
- `screenshot` — Capture the page (viewport, full_page, or one element by ref/selector) and return its local path. How the model sees it depends on /browser engine (native image or OCR text).
- `viewport` — Emulate a device size for responsive checks: preset mobile (390x844@3), tablet (820x1180@2), desktop (1440x900@1), reset; or width/height/dpr/mobile.
- `inspect` — Design check for one element (ref or selector): computed font, size, weight, line-height, colours, background, border, radius, spacing, box, contrast ratio (WCAG AA) and which :root design tokens it uses.
- `design_audit` — Audit the visible page's design values: colours, fonts, font sizes, weights, line heights, spacing, radii (with counts and example elements) and :root CSS variables. With tokens_file (DESIGN.md, CSS or JSON tokens) it lists values used on the page that are not in the tokens.
- `compare` — Compare the current page (or url) with a design: an image file (png/jpg; its width sets the viewport, divided by dpr) or another URL (e.g. staging vs localhost). Returns mismatch %, changed regions, and reference/current/diff/side-by-side images.
- `eval` — Run a JavaScript expression in the page (awaits promises, 10 s timeout) and return the result as JSON. For debugging app state; sensitive field values are hidden.
- `wait_for` — Wait until text appears, a selector is visible, a selector is gone, the URL contains a string, or the network goes idle (timeout seconds, default 10, max 30). For dev servers and hot reload.
- `console_messages` — Read browser console messages, uncaught exceptions (with stack) and browser log entries. level: all|warn|error.
- `network_requests` — Read page network requests: method, URL, status, type, duration, size, failures. only_errors shows HTTP >= 400 and failed requests. Use response_body for a request's body.
- `response_body` — Read the response body of a request_id from network_requests (text, capped).
- `cookies` — Browser cookies: list (values of session-ish names masked), set a list of {name,value,...}, or clear everything (requires {\"all\":true}).
- `pdf` — Save the current page as a PDF into the artifacts directory; returns the path and byte size (no inline data).
- `perf` — Page performance: TTFB, DOMContentLoaded, load, FCP, LCP, CLS, resources and transfer size, slow resources, DOM nodes, JS heap.
- `record_start` — Start recording the page as timestamped jpeg frames (both backends); frames stream into an artifacts directory while the agent keeps working. Returns the directory immediately.
- `record_stop` — Stop the active recording; returns the frames directory, frame count and whether it auto-stopped at the frame cap.
- `close_browser` — Close the OpenBrowse-managed Chrome browser (with the extension: detach from your Chrome tabs).
