# Aero Theme Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add an opt-in Windows 7 Aero theme to the status site. With it on, the hub is an Aero desktop (windows, a gadget, a glass taskbar) and the inner pages are calm modern cards. Then switch improve.blue to it.

**Architecture:** `site.toml` gets `theme = "aero"`. `cb feed` then writes `assets/aero.css` and `assets/aero-wall.svg`, links the sheet after `accent.css`, adds `aero` classes to `<body>`, and renders the hub through a new `hub_aero()`. Every other page changes by CSS only. Window controls are a new `windows()` feature in `enhance.js`, built on a pure `CB.winNext()` in `lib.js`. The plain theme's output does not change.

**Tech Stack:** Rust (crate `cb`, `crates/cb/src/pages*`), CSS, vanilla JS checked by `script_check.rs`, `node --test` for `lib.js`.

**Spec:** `docs/superpowers/specs/2026-12-06-aero-theme-design.md`

**Base:** builder `origin/main` at `60172f1` (cb 0.5.0, #130). Branch `aero-theme` in a fresh worktree. The challenges-repo task waits for `Ryun1/cardano-pq-challenges` PR #24 (`site-ada-first`, cb 0.5.0) to merge, and builds on it.

## Global Constraints

- **No `style` attribute, no `<style>`, no inline script.** CSP `style-src 'self'` and `script-src 'self'` stay as they are (`html.rs:797`).
- **Scripts:**
  - Scripts never use `style`, `cssText`, `classList`, `innerHTML` or `toggleAttribute`.
  - Classes are set only through `enhance.js`'s `attr()`.
  - Every new global or member must pass `script_check.rs`.
- **Buttons:** no `<button>` in the generated HTML except the existing hidden theme and copy buttons. Window and restore buttons are created by script.
- **Plain theme:** a site without `theme` renders exactly as on `main`.
- **Byte budgets:**
  - `style.css` stays at or under 36 KiB and keeps its no-shadow rule.
  - `aero.css` at most 20 KiB.
  - `aero-wall.svg` at most 6 KiB.
  - `lib.js + enhance.js` at most 18 KiB (raised from 16 KiB).
- **Contrast:** every text colour in `aero.css` is ≥ 4.5:1 on its `--bg` and `--card`, in light, dark and system-dark. The dark and system-dark blocks are identical.
- **Accessibility:**
  - Every window icon SVG has `aria-hidden="true"`.
  - Window titles are `span`s; the page's one `<h1>` stays inside the Welcome window.
  - Caption buttons have `aria-label`s "Minimise", "Maximise" and "Close".
- **Copy:** caption glyphs are `–`, `□` and `✕`. The taskbar restore button's text is the window title.
- **Aero values:**
  - Page backgrounds: `--bg` `#EEF4FA` light / `#08121F` dark.
  - Cards: `--card` `#FFFFFF` light / `#0E1D33` dark.
  - Wallpaper gradient: `#0A3F86 → #1576C9 → #5CC2F2` light, `#030B18 → #0A2547 → #14507E` dark.
  - Taskbar: 52 px tall.
  - Phone breakpoint: the existing `719.98px`.

## Review Focus

- **Hub with scripts off:** the windows must read as complete static panels, with no empty caption strip and no hidden content. Pinned in Task 5 by `aero_hub_is_complete_without_script`.
- **Gadget data edge cases:** no open challenge has a record yet; only research challenges are open; nothing is open at all. The gadget must show the starting cost, skip research, and be left out, respectively. Pinned in Task 5 by `gadget_picks_best_record_or_start_or_nothing`.
- **Maximised window versus the taskbar:** a maximised window must sit below the taskbar, so the menu and the restore buttons stay usable, and Esc must restore it. Pinned in Task 6 by `winNext` tests plus the CSS rule check `aero_max_window_sits_under_the_taskbar`.
- **Phone at 390 px:** no sideways scroll, no resize handles, no caption buttons, and the taskbar fits (brand text hidden). Pinned in Task 3 by `aero_phone_rules_present`, plus the screenshot step in Task 8.
- **Plain sites drifting:** a plain site must emit no `aero` class, link and asset. Pinned in Task 2 by `plain_theme_writes_nothing_aero`.

---

### Task 1: `theme` in site.toml

**Files:**
- Modify: `crates/cb/src/pages/config.rs`
  - `RawSite` (111-122)
  - `SiteConfig` (50-70)
  - `accent()` (250-273)
  - constants (13-20)
- Modify: `docs/site.md`: add `theme` to the site.toml keys, with an "Aero theme" subsection
- Test: `crates/cb/src/pages/config.rs` (tests module)

**Interfaces:**
- Produces: `pub(crate) enum Theme { Plain, Aero }` (derive `Clone, Copy, PartialEq, Eq, Debug`).
- Produces: the field `SiteConfig.theme: Theme`.
- Produces: the constants `AERO_PAPER_LIGHT = "#EEF4FA"`, `AERO_PAPER_DARK = "#08121F"`, `AERO_SURFACE_LIGHT = "#FFFFFF"` and `AERO_SURFACE_DARK = "#0E1D33"`.

- [ ] **Step 1: Write the failing tests**
  - `theme_defaults_to_plain`: a site.toml with no `theme` gives `Theme::Plain`.
  - `theme_aero_parses`: `theme = "aero"` gives `Theme::Aero`.
  - `theme_unknown_is_refused`: `theme = "vista"` gives an error containing both `"plain"` and `"aero"`.
  - `aero_accent_meets_contrast_on_aero_backgrounds`: `theme = "aero"` with accent `#5cc3d1` is refused, because it is under 4.5:1 on `#EEF4FA`; `#1d5fd6` is accepted.
- [ ] **Step 2: Run them and see them fail**
  - Run: `cargo test -p cb theme_ aero_accent`
  - Expected: FAIL (an unknown field, or `Theme` not found).
- [ ] **Step 3: Implement**
  - Add `theme: Option<String>` to `RawSite`.
  - Map it in the existing `RawSite → SiteConfig` conversion.
  - When the theme is Aero, `accent()` also checks the light accent against `AERO_PAPER_LIGHT` and `AERO_SURFACE_LIGHT`, and the dark accent against `AERO_PAPER_DARK` and `AERO_SURFACE_DARK`.
  - Document the key in `docs/site.md`, so that `docs_name_every_site_toml_key` passes.
- [ ] **Step 4: Run the tests and see them pass**
  - Run: `cargo test -p cb config`
  - Expected: PASS, including `docs_name_every_site_toml_key`.
- [ ] **Step 5: Commit** `site config: theme = "plain" | "aero"`

### Task 2: Write and link the Aero assets; tokens and contrast

**Files:**
- Create: `crates/cb/assets/site/aero.css`
  - This task adds only the tokens: three `:root` blocks mirroring `style.css`'s selectors (`:root {`, `:root[data-theme=dark] {` and `:root:not([data-theme=light]) {`), plus `--sans` with "Segoe UI" first.
- Create: `crates/cb/assets/site/aero-wall.svg`, with `viewBox="0 0 1600 1000"`, `preserveAspectRatio="xMidYMid slice"`, and the light streaks from the demo as gradient strokes (white or aqua, no fill background).
- Modify: `crates/cb/src/pages.rs`
  - Add `const AERO_CSS` and `const AERO_WALL` (`include_str!`).
  - Write both next to `accent.css` (1159-1168), only when `cfg.theme == Theme::Aero`.
- Modify: `crates/cb/src/pages/layout.rs`
  - Add `pub(crate) const AERO: &str = "assets/aero.css"`.
  - In `page()` (407-442) and `not_found()` (446-484), link `AERO` after `ACCENT` when the theme is Aero.
  - On `<body>`, add `class="aero"`, or `class="aero aero-home"` when `shell.depth == 0` and the page is the hub.
  - Add `pub home: bool` to `Shell`, set to true only by the hub writer.
- Modify: `crates/cb/src/pages.rs` tests:
  - `assets_stay_within_their_byte_budget`: add the `aero.css` (20 KiB) and `aero-wall.svg` (6 KiB) limits, raise `LIB + ENHANCE` to 18 KiB, and add a no-URL rule for `aero.css` except `url("aero-wall.svg")`.
  - `every_text_colour_pair_meets_contrast`: run the same checks over `AERO_CSS`, with its `--bg`/`--card` equal to the `AERO_*` constants.
  - `every_class_in_the_style_sheet_is_used`: include `AERO_CSS`.
- Modify: `crates/cb/src/pages/fixture.rs`: add `FIXTURE_SITE_TOML_AERO` (the existing fixture plus `theme = "aero"` and accent `#1d5fd6`/`#7fb0ff`) and `fn aero_repo()`.

**Interfaces:**
- Consumes: `Theme` and `SiteConfig.theme` (Task 1).
- Produces: `layout::AERO`, `Shell.home: bool`, the body classes `aero` and `aero-home`, and `fixture::aero_repo()`.

- [ ] **Step 1: Write the failing tests**
  - `plain_theme_writes_nothing_aero`: build the pq fixture. No file under `assets/` starts with `aero`, and no page contains `aero`.
  - `aero_theme_links_its_sheet_last`: build `aero_repo()`. Every page has `href="…assets/aero.css"` after `accent.css`. `index.html`'s body has `class="aero aero-home"`; the challenge page's body has `class="aero"`. `assets/aero-wall.svg` exists.
- [ ] **Step 2: Run them and see them fail**
  - Run: `cargo test -p cb aero_theme_ plain_theme_`
  - Expected: FAIL.
- [ ] **Step 3: Implement**
  - Do the wiring above, with the tokens only in `aero.css`, using the Aero values from Global Constraints.
  - Keep `--good`, `--red` and `--bar` dark enough for 4.5:1 on `#EEF4FA`: light `#21850F`, `#C2362B`, `#946300`; dark `#7AD957`, `#FF8A7E`, `#FFCD4D`.
- [ ] **Step 4: Run the suite**
  - Run: `cargo test -p cb`
  - Expected: PASS, including the contrast, class-use and budget tests.
- [ ] **Step 5: Commit** `site: aero.css and wallpaper, linked when theme = "aero"`

### Task 3: Aero shell: taskbar, Start-menu panel, buttons, brand orb

**Files:**
- Modify: `crates/cb/assets/site/aero.css`, scoping everything under `body.aero`:
  - `.site-header` as the glass taskbar: 52 px, a two-tone gloss gradient, `backdrop-filter`.
  - The `nav.top` links and `summary` as taskbar buttons.
  - `.menupanel` as the Start-menu panel (`.mgroup`, `.mi`, `.soon`, `.mval`, `.all`).
  - `.button`, `.button.outline` and `.button.small` as Windows 7 gloss buttons.
  - `.theme` as an icon on the taskbar.
  - The footer in light text.
  - Phone rules and `@media print` resets.
- Modify: `crates/cb/src/pages/layout.rs`
  - In `brand()` (315-328), when the theme is Aero, render `<a class="brand brand-orb" aria-label=title>` holding an `svg.orb` (aria-hidden; the glossy circle, shield and tick from the demo, all class-styled with no `style`) and `<span class="brandtitle">title</span>`.
  - The footer keeps the wordmark.
- Test: `crates/cb/src/pages/layout.rs` tests

**Interfaces:**
- Consumes: `Shell.cfg.theme`, `layout::AERO`.
- Produces: the classes `brand-orb`, `orb` and `brandtitle`.

- [ ] **Step 1: Write the failing tests**
  - `aero_brand_is_an_orb_and_title`: the Aero fixture's header contains `class="brand brand-orb"`, `<svg class="orb" aria-hidden="true"` and `<span class="brandtitle">`. The menu order assertions from `every_page_has_the_menu_with_open_and_upcoming` still hold.
  - `aero_phone_rules_present`: `AERO_CSS` contains `@media (max-width: 719.98px)`, and inside it `.brandtitle { display: none`.
- [ ] **Step 2: Run them and see them fail:** `cargo test -p cb aero_brand aero_phone`
- [ ] **Step 3: Implement** the `brand()` branch and the shell CSS.
- [ ] **Step 4: Run the suite and look at the result**
  - Run: `cargo test -p cb`. Expected: PASS.
  - Then: `CB_SITE_OUT=target/site-aero cargo test -p cb write_aero_fixture_site -- --ignored --nocapture` (added in Task 8; until then use the challenge page from `aero_repo()` via a scratch test) and `python3 -m http.server 8000 --bind 127.0.0.1 -d target/site-aero`.
  - Check the taskbar and menu at 1280 px and 390 px, light and dark.
- [ ] **Step 5: Commit** `site aero: glass taskbar, Start-menu panel, gloss buttons, orb brand`

### Task 4: Aero inner pages (CSS only)

**Files:**
- Modify: `crates/cb/assets/site/aero.css`, scoped `body.aero:not(.aero-home)`:
  - The page uses `--bg`.
  - Top-level `main > section` and `.board` become white cards with a 14 px radius and a soft shadow.
  - Tables get a light header gradient.
  - The pills.
  - The chart:
    - `.chart .area` fill `color-mix(in srgb, var(--good) 22%, transparent)`;
    - `.rec-line` and `.pts` stroke `var(--good)`;
    - `.bar-line` and `.goal-line` `var(--bar)`, dashed;
    - `.grid` `var(--line)`;
    - `.axis` and `.axis-ada` `var(--dim)`.
  - The `.term` figure on the challenge `#about` diagram: a black console client inside an Aero title bar.
- Test: `crates/cb/src/pages.rs` tests

**Interfaces:**
- Consumes: the existing markup classes from `challenge.rs`, `chart.rs`, `people.rs`, `how.rs`, `join.rs` and `submission.rs` (unchanged).

- [ ] **Step 1: Write the failing test** `aero_inner_pages_restyle_the_chart`: `AERO_CSS` contains rules for `.chart .area`, `.rec-line`, `.bar-line` and `.axis-ada`, each under `body.aero`.
- [ ] **Step 2: Run it and see it fail:** `cargo test -p cb aero_inner_pages`
- [ ] **Step 3: Implement** the CSS. No markup changes; if a selector needs a class that doesn't exist, use a structural selector instead of adding markup.
- [ ] **Step 4: Run the suite and look at the result**
  - Run: `cargo test -p cb`. Expected: PASS; `every_class_in_the_style_sheet_is_used` proves no dead selectors.
  - In the browser, check the challenge (both fixtures), People, How it works, join and submission pages: light and dark at 1280 px, and 390 px.
- [ ] **Step 5: Commit** `site aero: calm card layout for inner pages; chart colours`

### Task 5: Aero hub: windows and the record gadget

**Files:**
- Create: `crates/cb/src/pages/aero.rs`, holding the window and gadget builders only.
- Modify: `crates/cb/src/pages/hub.rs`
  - `hub()` (467-504) returns `hub_aero(...)` when `cfg.theme == Theme::Aero`.
  - Factor today's challenges-table builder (used by `section("challenges", …)`) into `fn challenges_table(...) -> Html`, so both layouts share it.
- Modify: `crates/cb/src/pages.rs`: add `mod aero;`, and set `Shell.home = true` for the hub.
- Modify: `crates/cb/assets/site/aero.css`, scoped `body.aero-home`:
  - The wallpaper: `background: url("aero-wall.svg") center / cover fixed no-repeat, linear-gradient(160deg, …)` per theme.
  - `.win`, `.tb`, `.wi`, `.wt`, `.caps`, `.client` and `.gadget`, from the demo's frame, title bar and gadget.
  - `.win { resize: both; overflow: hidden; min-width: 300px }` above 719.98 px; `resize: none` below.
- Test: `crates/cb/src/pages/aero.rs` and `crates/cb/src/pages/hub.rs` tests

**Interfaces:**
- Consumes: `challenges_table`, the existing `num.rs` formatting for ada and ratios (whatever `hub.rs` uses for "Cost per check" and "Cheaper"), and `Shell.home`.
- Produces:
  - `pub(crate) enum WinIcon { Home, Folder }`
  - `pub(crate) fn window(id: &str, title: &str, icon: WinIcon, body: Html) -> Html`. It emits `<section class="win" id="{id}"><div class="tb"><svg class="wi wi-home|wi-folder" aria-hidden="true">…</svg><span class="wt">{title}</span><span class="caps"></span></div><div class="client">{body}</div></section>`.
  - `pub(crate) fn gadget(open: &[&Value]) -> Option<Html>`. It emits `<aside class="gadget" aria-label="Best result so far"><dl>…</dl></aside>`.
  - `fn hub_aero(data: &Value, cfg: &SiteConfig) -> Html` in `hub.rs`.

- [ ] **Step 1: Write the failing tests**
  - `aero_hub_reads_in_order`: the Aero fixture's `index.html` main contains, in order:
    - `<section class="win" id="welcome">`
    - `<span class="wt">Welcome</span>`
    - `<h1>`
    - `class="buttons"`
    - `<aside class="gadget"`
    - `<section class="win" id="challenges">`
    - `<table class="challenges stack"`

    It contains none of `class="strip"`, `id="activity"`, `id="new"`, `class="bgmesh"` or `<figure class="term">`.
  - `aero_hub_is_complete_without_script`: the hub HTML has no `<button` except the existing hidden theme button; every `span.caps` is empty; `structure_problems` returns none.
  - `gadget_picks_best_record_or_start_or_nothing`, with three inputs:
    - With two open challenges where one has a record (LMS, 0.185 ₳ and 3.48×): `dd` contains `0.185 ₳`, `3.48×` and `♛`.
    - With only unbeaten challenges: it shows the first challenge's starting cost and "No one yet".
    - With no open, non-research challenges: `None`.
  - `plain_hub_is_unchanged`: the existing `the_fixture_hub_reads_in_order` still passes on the plain fixture (no edit to that test).
- [ ] **Step 2: Run them and see them fail:** `cargo test -p cb aero_hub gadget_ plain_hub`
- [ ] **Step 3: Implement** `aero.rs`, `hub_aero()`, the `challenges_table` extraction and the hub CSS.
  - The gadget's ada and ratio strings use the same functions as the board's "Cost per check" and "Cheaper" cells.
  - Research challenges (no `[cost]`) are skipped.
- [ ] **Step 4: Run the suite**
  - Run: `cargo test -p cb`. Expected: PASS.
  - Look at the hub in the browser with scripts on and off.
- [ ] **Step 5: Commit** `site aero: hub as Welcome and Challenges windows with a record gadget`

### Task 6: Window controls in enhance.js

**Files:**
- Modify: `crates/cb/assets/site/lib.js`: add `winNext`, frozen into `CB`.
- Modify: `crates/cb/assets/site/test/lib.test.js`
- Modify: `crates/cb/assets/site/enhance.js`
  - Add `button` to `TAGS`, and `type` to `ATTRS` if it is not already allowed.
  - Add `function windows()`, called through `guarded()` at start-up.
- Modify: `crates/cb/src/pages/script_check.rs`: admit the widened `TAGS`/`ATTRS` for `enhance.js`, add any new allowed globals (`dblclick` and `keydown` are already allowed through `addEventListener`), and update `a_missing_guard_or_a_widened_table_is_refused` to the new exact tables.
- Modify: `crates/cb/assets/site/aero.css`:
  - `.win.min { display: none }`
  - `.win.max { position: fixed; inset: 52px 0 0 0; z-index: 90; resize: none }`, with the taskbar at `z-index: 100`
  - `.mins` restore buttons
  - caption buttons hidden at ≤ 719.98 px

**Interfaces:**
- Consumes: the Task 5 markup (`section.win > div.tb > span.wt + span.caps`).
- Produces: `CB.winNext(cls: string, action: "min" | "max" | "close" | "restore" | "unmax") -> string`. It returns the window's full class string: `"win"`, `"win min"` or `"win max"`. The `front` class is not used.

- [ ] **Step 1: Write the failing JS tests** in `lib.test.js`:
  - `winNext("win","min") === "win min"`
  - `winNext("win","close") === "win min"`
  - `winNext("win","max") === "win max"`
  - `winNext("win max","max") === "win"`
  - `winNext("win max","min") === "win min"`
  - `winNext("win min","restore") === "win"`
  - `winNext("win max","unmax") === "win"`
  - an unknown action returns its input unchanged
- [ ] **Step 2: Run them and see them fail**
  - Run: `node --test crates/cb/assets/site/test/lib.test.js`
  - Expected: FAIL (`winNext` is not a function).
- [ ] **Step 3: Implement** `winNext` in `lib.js`, then `windows()` in `enhance.js`:
  - For each `section.win`, fill `.caps` with three `el("button", {class: "cap cap-min|cap-max|cap-close", "aria-label": …}, glyph)`.
  - Clicks call `attr(win, "class", CB.winNext(cls, action))`.
  - On min and close, add a restore button labelled with the `.wt` text to `span.mins`. `span.mins` is created once and inserted before `.button.small` in `.site-header`.
  - A double-click on `.tb` (not on `.caps`) toggles max.
  - Esc applies `unmax` to every window. Extend the existing `menus()` keydown handler, rather than adding a second listener, if that saves bytes.
  - It does nothing when there is no `.win`.
- [ ] **Step 4: Run the checks**
  - Run: `node --test crates/cb/assets/site/test/lib.test.js && cargo test -p cb script_check assets_stay_within aero_max_window_sits_under_the_taskbar only_script_controls`
  - Expected: PASS.
  - `aero_max_window_sits_under_the_taskbar` is a new CSS assertion: `AERO_CSS` contains `.win.max` with `inset: 52px 0 0 0`, and `.site-header` with `z-index: 100`.
  - `only_script_controls_are_hidden_and_the_scripts_show_them` must still count exactly two `.hidden = false;`. The new buttons are created visible, never hidden.
- [ ] **Step 5: Manual check:** in the Aero fixture, minimise, restore, maximise (button and double-click), Esc and close, and the resize handle at 1280 px; none of them at 390 px.
- [ ] **Step 6: Commit** `site aero: minimise, maximise and restore windows from the taskbar`

### Task 7 (gated: only if Ryan approves the exception): dragging windows

Ryan decides first. This needs a pinned `script_check` exception: one line in `enhance.js` that calls `win.style.setProperty("--wx", n + "px")` (and the same for `--wy`), with `n` a clamped integer. Its CSS is `.win { translate: var(--wx, 0) var(--wy, 0) }`. If he declines, skip this task; the spec already lists dragging as out.

- [ ] **Step 1:** Add a pin `WIN_MOVE` in `script_check.rs` (next to `THEME_SET`, 677-683) that admits exactly that line, and a refusal test `win_move_pin_admits_only_its_line`: a second `setProperty` line, or one with a property other than `--wx`/`--wy`, is refused.
- [ ] **Step 2:** Implement pointer dragging on `.tb` at ≥ 720 px (the width read with `matchMedia`; `innerWidth` is not allowed), clamped so the title bar stays below 52 px.
- [ ] **Step 3:** `cargo test -p cb script_check` must PASS. Then drag in the browser, and confirm the CSP console shows no violations.
- [ ] **Step 4: Commit** `site aero: drag windows by the title bar (pinned style exception)`

### Task 8: Fixture preview, docs, cb 0.6.0

**Files:**
- Modify: `crates/cb/src/pages/fixture.rs`: add `#[test] #[ignore] fn write_aero_fixture_site()`, writing to `$CB_SITE_OUT` or `target/site-aero`.
- Modify: `docs/site.md`: add the theme section (what changes, with screenshots of the hub and a challenge page, light and dark), and the preview command.
- Modify: `crates/cb/Cargo.toml` (version `0.6.0`) and `crates/cb/tests/patch_flow.rs:497` (`"0.6.0"`).

- [ ] **Step 1: Build the previews**
  - Run: `cargo test -p cb write_aero_fixture_site write_fixture_site -- --ignored --nocapture`
- [ ] **Step 2: Take screenshots** of both fixtures at 1280 px and 390 px: light, dark, scripts off, and reduced motion. Compare the plain fixture with `main`'s output (`diff -r`): it must be identical apart from the `Generated` time.
- [ ] **Step 3: Run everything:** `cargo test --workspace && CB_REQUIRE_NODE=1 cargo test -p cb site_js_unit_tests`. Expected: PASS.
- [ ] **Step 4: Commit** `cb 0.6.0: theme = "aero"`, push the branch, and open the PR.
- [ ] **Step 5:** Tagging `cb-v0.6.0` publishes a release. Ask Ryan before pushing the tag.

### Task 9 (challenges repo, after PR #24 has merged and `cb-v0.6.0` is released): switch improve.blue

**Files:**
- Modify: `cb.pin` (via `scripts/dev/bump-cb.sh 0.6.0`), `site.toml` (`theme = "aero"`), and `README.md`/`MAINTAINING.md` where they name the cb version.

- [ ] **Step 1:** Run `scripts/dev/bump-cb.sh 0.6.0` and review the diff: only the version and the two hashes change.
- [ ] **Step 2:** Add `theme = "aero"` under `[site]`. The accent stays `#1d5fd6`/`#7fb0ff` (`cb feed` refuses it if it fails contrast on the Aero backgrounds).
- [ ] **Step 3: Preview**
  - Run: `scripts/get-cb.sh && export PATH="$PWD/.cb/bin:$PATH" && cb feed --root challenges --out target/site-preview --base-url http://127.0.0.1:8000 --at "$(date -u +%FT%TZ)"`
  - Serve it, and check the hub and both challenge pages, light and dark, at 1280 px and 390 px.
- [ ] **Step 4:** Run `docs.test.sh` and `get-cb.test.sh`. Expected: PASS.
- [ ] **Step 5:** Commit `site: Aero theme; cb 0.6.0`, and open the PR.
