# OpenBrowse — visual world

Chosen world: **Phosphor Live Scene** (ASCII Live Scene lineage — medium-native ASCII rendering: sculpture at a glance, text up close). Selected by the owner from direction roll `a83aaed1` over the assigned Transit Map. First surface: `landing/index.html`.

## Palette
- **Phosphor ground `#0c0c0c`** with terminal-green ink **`#b8ffb0`**; structural grey **`#4a4a4a`** is held to rules and borders only, never to text.
- Dim phosphor **`#7ea87a`** carries secondary/meta text (≥4.5:1 on ground).
- **`#ff7a1a`** is the single accent, reserved for the agent's voice (LIVE dot, status pill, current-row marker), copy stamps, selection and focus. Green carries everything else.

## Type
- **IBM Plex Mono only** — no display face; the scene's box-drawing glyphs (`─│┌┐└┘▸█▓░`) are the display.
- `font-variant-numeric: tabular-nums` globally; h1 in mono caps `clamp(24px, 3.6vw, 40px)` `+.03em`; body 12–14px; micro-labels floor at 12px with `.08em–.14em` tracking by rank.
- No italics, no gradient text, no kicker/eyebrow labels.

## Signature geometry
- **ASCII scene**: a 48-column box-drawn browser frame (`chrome()` pads every row to one width) rendering a synthetic 7-step agent session — tabs_create → read_page → type (secret shown as masked blocks) → design_audit → compare → console → close_browser.
- **Sculpture/text split**: at a glance the frame reads as browser sculpture; up close every glyph is a real tool call. The scene column is sized so the frame fills its panel (no dead gutter).
- Hairline `1px` `#4a4a4a` rules as the only borders. No shadows, no radius, no glow.

## Motion
- One authored motion: the session steps through the frame on a 1.7s clock, with a blinking agent cursor (`▌`). Click-to-seek: log rows jump the frame to any step.
- `prefers-reduced-motion`: no clock, no blink; a static mid-session frame (step 03, the scrubbed secret) renders instead.

## Ranks and interaction
- Install-first spread: the offer and three-step procedure print solid in the left column, never covered by the scene; the live scene sits right.
- Copy stamps carry a denial fallback (`SELECT + ⌘C`) and announce success/failure through a polite live region.
- Section heads are real `<h2>`s; install and scene carry visually-hidden `<h2>`s for AT heading navigation. Log rows expose state via `aria-current`.

## Never
- No greys as text, no second accent, no glow/soft shadow, no card grids with drop shadows, no kicker/eyebrow, no fabricated proof — every number on the page is repo truth (28 tools, 17/17 cargo, 16/16 smoke, MIT, v0.1.0).
