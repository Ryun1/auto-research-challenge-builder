# Aero theme for the status site

Date: 2026-12-06. Spans the builder (`cb`, where the site is rendered) and
`Ryun1/cardano-pq-challenges` (served at improve.blue), which switches it on.
Visual target: the demo at https://claude.ai/artifact/7CwgAUHDCPuqBda2gga4qK
(a throwaway spike; its markup and script are not to be copied, see Constraints).

## Intent

Ryan wants improve.blue to feel like Frutiger Aero, done as a Windows 7 Aero
desktop. It should be memorable and optimistic, but still uncluttered and
trustworthy. The decisions came out of four rounds on the demo:

- **The home page (hub) is the full desktop:** a wallpaper with soft light
  streaks, a glass taskbar, a Welcome window, a glass "gadget" with the record,
  and a Challenges window. Windows have Aero title bars with minimise, maximise
  and close buttons, and can be resized.
- **Inner pages are modern and calm:** the challenge pages, People, How it
  works, Bring your agent and submission pages. They have a pale sky
  background, plain white rounded cards and glossy Aero buttons, and keep the
  same glass taskbar. Challenge pages keep the large progress graph.
- **Navigation stays as it is today:** the Challenges ▾ menu (now drawn as a
  Start-menu panel), People, How it works, the Bring your agent button and the
  theme icon, each leading to its own page. Only the look changes.
- **Little on screen:** the Aero hub drops the five-step strip, the activity
  table and "New here?". The challenge pages keep every section they have
  today.

## Goals

- A `theme = "aero"` option in `site.toml`. Without it, every site renders
  byte-for-byte as now.
- Aero CSS ships as its own sheet (`assets/aero.css`) plus a wallpaper
  (`assets/aero-wall.svg`). Both are written and linked only when the theme is
  aero.
- The hub has an Aero-specific layout: the Welcome window (headline, intro and
  both buttons), the record gadget, and the Challenges window (today's
  challenges table).
- `enhance.js` adds window controls on the hub: minimise to the taskbar,
  maximise (also by double-clicking the title bar), close (minimises), restore
  from the taskbar, and Esc to leave maximise. Resizing is CSS `resize: both`,
  with no script.
- Every other page is re-skinned by CSS only: same markup, same tests.
- cb 0.6.0. The challenges repo bumps `cb.pin` and sets `theme = "aero"`.

## Non-goals

- A units toggle on the chart. The demo's "₳ per check / times cheaper" switch
  does not exist on the real site, and the real chart already has a right-hand
  ada axis.
- Changing what any page says, the scoring, the data or `results.jsonl`.
- Re-theming research pages beyond the shared shell.
- Remembering window state across page loads.

## Anti-goals

- Weakening the site's security model:
  - the CSP (`style-src 'self'`, no inline style or script);
  - escaping through `pages/html.rs`;
  - the `script_check` scan of shipped scripts;
  - no `style` attribute or `style`/`classList` use in scripts.
- A hub that needs JavaScript to be complete. With scripts off, the windows
  are static panels with no caption buttons.
- Any change to plain-theme output.

## Constraints found in the code (builder `main` at 60172f1, cb 0.5.0)

- **No inline style anywhere.** That rules out window dragging, which needs
  per-element positions. Dragging is a separate decision (see "Open").
- **`style.css` budget:** 36 KiB, and 35,041 bytes are used. So the Aero rules
  live in `aero.css`, with their own budget.
- **`box-shadow` is banned in `style.css`** (`box-shadow: none` only). That is
  a design rule, not a security one. `aero.css` may use shadows.
- **The colour contrast test** reads `--bg`, `--card`, `--ink`, `--dim`,
  `--good`, `--red`, `--bar` and `--accent` from the `:root`, dark and
  system-dark blocks. `aero.css` must pass the same check, and the
  `site.toml` accent must also pass on the Aero backgrounds.
- **`every_class_in_the_style_sheet_is_used`** must also cover `aero.css`.
- **The `lib.js` + `enhance.js` budget** is 16 KiB, and 14,566 bytes are used.
- **`enhance.js` may set classes only through its `attr()` helper.** Its TAGS
  table has no `button` today.
- **Every `<button>` in the HTML must be `hidden`** and shown by script, and
  exactly two `.hidden = false;` are pinned. Caption and restore buttons are
  therefore created by the script, never written into the HTML.
- **The font stays Instrument Sans** (already served, within its 60 KiB budget)
  with "Segoe UI" first in the Aero stack. Open Sans is not shipped.

## Design

**Config.** `RawSite.theme: Option<String>`, which accepts `"plain"` (the
default) or `"aero"`; anything else is refused with a message naming both. It
becomes `SiteConfig.theme: Theme { Plain, Aero }` and is documented in
`docs/site.md`. With Aero, the accent is also checked at ≥ 4.5:1 against
`AERO_PAPER_LIGHT #EEF4FA`, `AERO_PAPER_DARK #08121F`, `AERO_SURFACE_LIGHT
#FFFFFF` and `AERO_SURFACE_DARK #0E1D33`.

**Assets.** When the theme is Aero:

- `assets/aero.css` is linked after `accent.css` on every page, including 404.
- `assets/aero-wall.svg` is written. It holds white and aqua light streaks on a
  transparent background; the CSS paints the blue gradient underneath.
- `<body>` gets `class="aero"`, plus `aero-home` on the hub. The class goes on
  `<body>` because `enhance.js` overwrites `<html class>` with `js`.

**Shell (CSS only).** The markup is unchanged and every existing shell test
holds.

- `.site-header` becomes the glass taskbar (52 px).
- `.menupanel` becomes the Start-menu panel: a glass frame around a white list.
- `.button` becomes the glossy Windows 7 button; `.button.outline` becomes the
  grey one.
- In Aero, the brand shows a glossy orb SVG and the site title. The wordmark
  stays in the footer.

**Hub (Aero).** `hub()` renders `hub_aero()`:

- `section.win#welcome`: the Welcome title bar, then `h1`, `p.intro` and
  `p.buttons`, as today.
- `aside.gadget`: the open challenge with the best record (cost per check,
  times cheaper, ♛ holder). If none has a record yet, it shows the first open
  challenge's starting cost. If there are no open challenges, the gadget is
  left out.
- `section.win#challenges`: the Challenges title bar around today's challenges
  table.

A window is `section.win` holding `div.tb` (an `svg.wi` icon with
`aria-hidden`, `span.wt` for the title and an empty `span.caps`) and then
`div.client`.

**Window controls.** `enhance.js` gets a `windows()` feature:

- On each `.win`, it fills `.caps` with three buttons (Minimise, Maximise,
  Close) and binds a double-click on `.tb`.
- It creates `span.mins` in the header, before `.button.small`, for restore
  buttons. Each restore button carries the window title as its text and
  `aria-label`.
- The next class string comes from a pure `CB.winNext(cls, action)` in
  `lib.js`.
- On phones (CSS ≤ 719.98 px), windows are static and the caption buttons are
  hidden by CSS.

**Inner pages (CSS only).**

- The page background is the pale sky (`--bg`), and the sections are white
  rounded cards.
- The menu, buttons and tables get Aero touches.
- The chart keeps its markup. Its area is filled with a green `color-mix`, the
  record line is green, the bar line is gold and the ada axis is muted.

**Print and motion.** Aero prints as plain: backgrounds and frames are reset.
Nothing animates.

## Approaches considered

1. **A theme flag with a separate sheet and a hub variant (chosen).** Other
   sites are untouched, the security rules are kept, and the plain style sheet
   doesn't grow.
2. **Replace the plain look for every site.** Rejected: it changes sites that
   didn't ask, and it would push past the 36 KiB style budget.
3. **A full client-side desktop (draggable windows everywhere).** Rejected: it
   needs inline styles and scripts doing layout, and pages that don't work
   without scripts.

## Calls made (Ryan can overturn)

- The taskbar shows an orb and the title instead of the block wordmark; the
  wordmark stays in the footer.
- The Aero hub drops the strip, the activity table and "New here?"; the
  activity stays reachable from People.
- No dragging in this release (see "Open").
- The `lib.js` + `enhance.js` budget rises from 16 KiB to 18 KiB for
  `windows()`.

## Open

- **Dragging windows:** this needs one pinned exception to the script rule.
  It would be a single line that sets two CSS custom properties (`--wx`,
  `--wy`) through `style.setProperty`, on `.win` only, with numbers clamped to
  the viewport. Ryan decides. Plan Task 7 is gated on it.
