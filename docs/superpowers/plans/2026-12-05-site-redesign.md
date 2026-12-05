# Site redesign, entry tooling and participant docs: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a plain-language, agent-first status site rendered by `cb feed`, with real entry commands
(`cb score` on `work/`, `cb submit`, `join.sh`) and restructured participant docs in
`cardano-pq-challenges`.

**Architecture:** evolve cb's server-rendered pages in place. Published copy and cost figures
come from new optional `context.toml` fields. Art is SVG and text generated in Rust. The new
entry commands are a small CLI change plus a new `submit` module. The challenge repository adopts
the result through a `cb-v0.3.0` release and a `cb.pin` bump.

**Tech Stack:** Rust (crate `cb`, serde/toml, clap), the existing `pages/html.rs` builder,
plain CSS, and the two shipped scripts checked by `script_check.rs`. Bash in the challenge
repository.

**Spec:** `docs/superpowers/specs/2026-12-05-site-redesign-design.md`. The visual and copy
reference is `docs/superpowers/specs/2026-12-05-site-redesign-spike/`; its final state (v6) is
the target.

The plan is in three parts, and each ships on its own:
- **Part A** is the entry CLI. It is independent of the site.
- **Part B** is the site. Its join and Enter text reference `cb submit` from Part A.
- **Part C** is the challenge repository. It needs the release that contains A and B.

Do A, then B, then the release, then C.

## Global Constraints

- CSP is unchanged: `default-src 'none'; script-src 'self'; style-src 'self'; …`. There is no
  inline script or style and no `style=` attribute; every visual comes from a class in `style.css`.
- Every string goes through `pages/html.rs` (`text`, `untrusted`, `el`, `a`). Links are `Href` only.
  New SVG uses only the tags in `html.rs` `SVG` (`svg g path line polyline polygon rect circle
  ellipse text tspan desc title`). Do not add `clipPath` or `style`.
- Every page is complete without JS. Scripts only enhance, and each new construct passes
  `script_check.rs`.
- Rendering is deterministic. There is no clock and no randomness at render time: art is seeded
  from a stable hash of the page and slug, and coordinates are rounded to one decimal.
- Pages render for every builder challenge: `coin-select` (research), `golomb-14`, `lean-sum`,
  `ledger-cbor` (in-place), `pedersen`, `sortnet-8`. They also render for a `context.toml`
  without any new field.
- The site never mentions front-running.
- The official score stays `fee_ratio`. The cost in ada is derived as `baseline ÷ score`, and is
  labelled "about" wherever the formula is shown.
- Copy is plain-language and follows the spike text. The crown glyph is `♛`.
- `docs/site.md` is updated in the same task as the code it documents. `docs/pipeline.md` is
  updated for `cb score` and `cb submit`.
- CI must pass on every commit:
  - `cargo fmt --all --check`
  - `cargo clippy --locked --all-targets -- -D warnings`
  - `cargo test --locked`
  - `node --test crates/cb/assets/site/test/` (the existing `lib.test.js`)
- Work in a worktree of the builder on a branch `site-redesign`. Part C works from
  `origin/main` of `cardano-pq-challenges` on a branch `site-redesign`.

## Review Focus

1. **A participant runs `cb score aiken-lms` before `join.sh` or `cb work`.** They expect one line
   telling them to run `cb work aiken-lms` first, not a stack trace or a score of the baseline.
   This is pinned in Task A1.
2. **`cb submit` with uncommitted edits to tracked files (not `work/`), or on `main`.** Expected:
   it refuses before anything is committed or pushed, and lists the files. This is pinned in
   Task A2.
3. **A `context.toml` field with bidi/control characters, an oversized diagram, or `cost.baseline
   = 0`.** Expected: the field is dropped with a warning, the page still renders, and no
   division by zero shows `inf ₳`. This is pinned in Task B1.
4. **A challenge with no record yet, or only a baseline.** Expected: the hub, menu, challenge and
   People pages show "No one has beaten the starting program yet", with no crown, no `NaN`, and
   cost "now" equal to "was". This is pinned in Tasks B5 and B6.
5. **A hostile record holder login or summary** (HTML, `javascript:`, bidi). Expected: it is
   escaped on the People page, the menu, the crown line and the join page exactly as on today's
   pages. This is pinned in Task B8, using the existing `fixture.rs` hostile entries.

---

## Part A: entry CLI (builder)

### Task A1: `cb score <slug>` with no flags scores `work/<slug>/` in patch mode

**Files:**
- Modify: `crates/cb/src/workdir.rs`. Split the header-and-diff part of `write_patch_listed`
  (lines ~135–205) into a new function, without changing behaviour.
- Modify: `crates/cb/src/main.rs:425-460`. Add the `(None, None, false)` arm for patch mode.
- Modify: `crates/cb/src/pipeline.rs:485`. Update the error text.
- Modify: `docs/pipeline.md`, in its `cb score` section.
- Test: `crates/cb/tests/patch_flow.rs`

**Interfaces:**
- Produces: `pub fn work_patch_text(root: &Path, slug: &str, summary: &str) -> Result<String, String>`
  in `workdir.rs`. It returns the patch text that `cb patch` would write for the default work
  tree, with builds-on taken from `work/<slug>.from`, and applies the same `max_patch_bytes`
  check. `write_patch_listed` calls it.
- Produces: the CLI behaviour. In patch mode with no flags, cb writes the text to
  `paths::scratch("score-work-<slug>")/work.patch`, then runs `pipeline::patched_tree`, then
  `Source::Tree`. It also prints one line to stderr: `scored work/<slug>/: <status> <value>×`.

- [ ] **Step 1: Write the failing tests** in `tests/patch_flow.rs`:

```rust
#[test]
fn score_without_flags_scores_the_work_tree() {
    let f = Flow::new();
    f.ok(&["work", "toy"]);
    std::fs::write(f.p("work/toy/answer"), "42\n").unwrap(); // same edit make_patch uses
    let v = f.json(&["score", "toy"]);
    assert_eq!(v["status"], "valid");
    let by_patch = f.json(&["score", "toy", "--patch", &f.make_patch("alice-x", "42", "s")]);
    assert_eq!(v["value"], by_patch["value"]);
}

#[test]
fn score_without_flags_and_without_work_says_run_cb_work() {
    let f = Flow::new();
    let e = f.refused(&["score", "toy"]);
    assert!(e.contains("no work/toy/") && e.contains("cb work toy"), "{e}");
}
```

Adapt the edit to whatever `make_patch` writes for the toy fixture.

- [ ] **Step 2: Run them to see them fail.** Run
  `cargo test --locked -p cb --test patch_flow score_without_flags`.
  Expected: FAIL with "patch mode: give --patch, --id, --baseline or --submission".

- [ ] **Step 3: Implement.**
  - Add `work_patch_text` and refactor `write_patch_listed` to call it.
  - Add the main.rs arm. When `work/<slug>/` is missing, return the error
    `no work/<slug>/ yet: run \`cb work <slug>\` (or scripts/join.sh <slug>) first`.
  - Change the pipeline.rs message to `patch mode: give --patch, --id, --baseline or --submission,
    or none to score work/<slug>/`.
  - Remove the scratch directory on every path.

- [ ] **Step 4: Run the tests.** Run `cargo test --locked -p cb`.
  Expected: all pass, including `patch_leaves_nothing_in_tmpdir`.

- [ ] **Step 5: Update `docs/pipeline.md`**, adding the no-flag form and what it scores.

- [ ] **Step 6: Commit.** Message: `cb score: with no flags in patch mode, score work/<slug>/`.

### Task A2: `cb submit`

**Files:**
- Create: `crates/cb/src/submit.rs`
- Modify: `crates/cb/src/main.rs`, adding `Command::Submit` and its dispatch.
- Modify: `docs/pipeline.md`, adding a "cb submit" section.
- Test: `crates/cb/tests/submit_flow.rs` (new). It reuses the `Flow` helpers by copying the few it
  needs; do not make `patch_flow.rs` a module.

**Interfaces:**
- Consumes: `workdir::write_patch_listed`, `workdir::PatchArgs`, `patch::is_id`,
  `patch::id_belongs_to`, `pipeline::{git, git_str, patched_tree, score, Source}`.
- Produces: `pub struct SubmitArgs<'a> { pub summary: &'a str, pub model: Option<&'a str>, pub
  harness: Option<&'a str>, pub id: Option<&'a str>, pub no_pr: bool }`. It also produces
  `pub fn submit(repo: &Path, root: &Path, slug: &str, a: &SubmitArgs) -> Result<(), String>`.
- CLI: `cb submit <slug> --summary <text> [--model M] [--harness H] [--id ID] [--no-pr]
  [--root challenges]`.

Behaviour is fixed by the spec, "Entry tooling". These are the exact decisions:
- **Login:** `gh api user --jq .login`, lower-cased. `CB_LOGIN`, when set, replaces the call; it is
  used by tests and documented as such.
- **Upstream remote:** `upstream` if `git remote` lists it (as `gh repo fork --clone` sets),
  otherwise `origin`. Fetch with `git fetch <remote> main`.
- **Order:**
  1. Resolve the id.
  2. Refuse on `main`/`master`.
  3. Refuse a dirty tracked tree (`git status --porcelain --untracked-files=no` not empty),
     listing the files.
  4. If `--id` differs from the branch, run `git switch -c <id> <remote>/main`.
  5. Refuse if `submissions/<id>.patch` is committed. If it exists uncommitted, delete it.
  6. Run `write_patch_listed`.
  7. Score that patch as `--patch` does, writing `score.json`. If the status is not `valid`, stop
     and print the `reason`, keeping the patch file uncommitted.
  8. If `--no-pr`, stop here and print `scored <value>×; not submitted (--no-pr)`.
  9. Check the one-file rule: `git diff --name-only <remote>/main...HEAD` plus the new file must
     equal exactly `[challenges/<slug>/submissions/<id>.patch]`.
  10. `git add` that file and commit `<slug>: <id>`.
  11. `git push -u origin <id>`.
  12. `gh pr create --fill --base main`. If the upstream remote is `upstream`, add
      `--repo <upstream owner/name>`.
- **Output:** each step prints `✓ <step>`. Any failure after the commit prints the exact command
  that is left to run (`git push -u origin <id>`, or `gh pr create --fill --base main`).

- [ ] **Step 1: Write the failing tests.** They live in `tests/submit_flow.rs`, with a fake `gh`
  on `PATH` that appends its argv to `$FLOW/gh.log` and prints `alice` for `api user`, and a
  bare repository as the `upstream` remote. Each test and its assertions:
  - `submit_scores_commits_pushes_and_opens_a_pr`: on branch `alice-x` with a valid edit in
    `work/toy/`, the command succeeds.
    - The `git log -1 --name-only` names only `challenges/toy/submissions/alice-x.patch`.
    - The pushed branch exists in the bare remote.
    - `gh.log` contains `pr create --fill --base main`.
  - `submit_no_pr_stops_after_scoring`: no commit is made (`git log` is unchanged), `score.json`
    exists, and `gh.log` has no `pr create`.
  - `submit_refuses_an_invalid_score_and_commits_nothing`: a work edit that the toy verifier
    rejects. The error contains the claim's reason and `git log` is unchanged.
  - `submit_refuses_a_used_id`: after one successful submit, a second plain submit on the same
    branch fails with `pass --id alice-<new-name>`.
  - `submit_with_a_new_id_branches_from_upstream_main`: after one submit, run
    `--id alice-y`. The current branch is `alice-y`, its merge-base equals `upstream/main`, and
    its commit adds one file.
  - `submit_refuses_an_id_not_starting_with_the_login`: `--id bob-x` with login `alice` fails
    with the gate's wording.
  - `submit_refuses_a_dirty_tracked_tree_and_main` (Review Focus 2): it fails on `main`, and it
    fails with a modified tracked file. The error lists the file, and nothing is committed.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb --test submit_flow`.
  Expected: FAIL to compile (no `submit` subcommand).

- [ ] **Step 3: Implement `submit.rs` and the CLI wiring** in the order above. Every git call
  goes through `pipeline::git`; `gh` goes through `Command::new("gh")`.

- [ ] **Step 4: Run all tests.** Run `cargo test --locked -p cb`, then
  `cargo clippy --locked --all-targets -- -D warnings`. Expected: pass.

- [ ] **Step 5: Document it.** Add `cb submit` to `docs/pipeline.md` and to the README's command
  list if the README has one.

- [ ] **Step 6: Commit.** Message: `cb submit: patch, score, commit, push and open the PR`.

---

## Part B: the site (builder)

### Task B1: published display fields in `context.toml` and `site.toml`

**Files:**
- Modify: `crates/cb/src/context.rs`
- Modify: `crates/cb/src/pages/config.rs`
- Modify: `docs/site.md`, in the "context.toml" and "site.toml" sections.
- Test: unit tests in both files.

**Interfaces:**
- Produces, as new optional fields on `Context`, all `#[serde(default)]`:
  - `name: String`, `title: String`, `headline: String`, `params: String`
  - `plain: Vec<String>`
  - `diagram: String`, `diagram_title: String`, `diagram_caption: String`
  - `rules: Vec<String>`
  - `agent_prompt: String`
  - `cost: Option<Cost>`, `budget: Vec<Budget>`, `scoring: Option<ScoringText>`,
    `checks: Vec<Check>`
  - `judge_note: String`
- Produces these types, each `#[serde(deny_unknown_fields)]`:
  - `Cost { baseline: f64, unit: String, per: String }`
  - `Budget { key: String, label: String, limit: f64 }`
  - `ScoringText { formula: String, explain: Vec<String> }`
  - `Check { group: String, cases: u32, catches: String }`
- Produces `pub fn display_warnings(&mut self) -> Vec<String>`. It is called inside
  `Context::parse` after today's checks. **It clears each invalid new field and returns one
  warning per field**. The site prints these warnings as `site: <slug>: <warning>`. Today's
  fields keep today's hard errors.
- Limits:
  - Short lines (`name`, `params`, `diagram_title`): at most 60 characters.
  - `title` and `headline`: at most 120 characters.
  - `plain`: 1–4 items, each at most 600 characters.
  - `rules`: at most 6 items, each at most 200 characters.
  - `diagram`: at most 12 lines × 48 columns. Allowed characters are printable ASCII plus the
    U+2500–U+257F (box drawing) and U+2580–U+259F (block) ranges.
  - `agent_prompt`: at most 2000 characters.
  - `cost.baseline` and `budget.limit`: finite and > 0. `budget.key` follows the metric key rule.
  - At most 8 entries in `budget` and in `checks`.
  - Every string field refuses control and bidi characters with `patch::is_invisible` (as
    bc80791 did for `state.json`), except `\n` in `diagram` and `agent_prompt`.
- Produces new `SiteConfig` fields: `headline: Option<String>` (at most 120 characters),
  `wordmark: Option<String>` (at most 4 lines × 60 columns, same character rule as `diagram`),
  and `join: Option<String>` (must be a relative path matching `scripts/[a-z0-9_-]+\.sh`).

- [ ] **Step 1: Write the failing tests** in `context.rs`:
  - `display_fields_parse_and_round_trip`: parse the aiken-lms example from the spec's "New
    published content fields" block. It parses to `Some`, with `cost.baseline == 643118.0`
    and `budget.len() == 3`.
  - `a_bad_display_field_is_dropped_with_a_warning` (Review Focus 3): there are three variants.
    Each still parses `Ok(Some)`, the named field ends empty or `None`, and each produces one
    warning naming the field.
    - A `headline` with U+202E.
    - A 13-line `diagram`.
    - `cost.baseline = 0`.
  - `an_existing_context_toml_parses_unchanged`: for every `challenges/*/context.toml` in the
    builder, parsing gives no warnings.

  In `config.rs`:
  - `site_toml_headline_wordmark_join`
  - `a_join_path_outside_scripts_is_refused`, using `join = "../x.sh"` and `join = "scripts/x"`

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb context:: config::`.
  Expected: FAIL. The unknown fields are refused by `deny_unknown_fields`.

- [ ] **Step 3: Implement the fields, `display_warnings`, and the `SiteConfig` fields.** Then
  print the warnings from `pages::context()` with `eprintln!`, as it prints load errors today.

- [ ] **Step 4: Run the tests.** Run `cargo test --locked -p cb`. Expected: pass.

- [ ] **Step 5: Document the new keys** in `docs/site.md`, with their limits and fallbacks.

- [ ] **Step 6: Commit.** Message: `context.toml, site.toml: optional published display fields`.

### Task B2: data: cost, budget, display in `challenges.json`; submission pages removed

**Files:**
- Modify: `crates/cb/src/pages/data.rs`, adding cost and budget and dropping attempt `page`.
- Modify: `crates/cb/src/pages.rs`. Remove `submission_pages`, `submission_page` and the loop in
  `write` that renders them. Keep `write_diffs`, since the raw patches stay.
- Delete: `crates/cb/src/pages/submission.rs`, and `crates/cb/src/pages/diff.rs` if nothing else
  uses it (`grep -rn "diff::" crates/cb/src`).
- Modify: `crates/cb/assets/site/enhance.js` and `script_check.rs`, removing code and rows for the
  diff viewer and the attempts filter.
- Modify: `docs/site.md`. Update the page list and the `challenges.json` schema, removing
  attempt `page` and adding `display`, `cost` and `budget`. Note that old `s/<key>.html` URLs now
  get `404.html`. Bump `SITE_SCHEMA_VERSION` to 2.
- Modify: `crates/cb/src/pages/fixture.rs`. Give its patch-mode challenge a `context.toml` with
  the spec's example display fields, `[cost] baseline = 643118` and three `[[budget]]` rows, and
  a current record of value `3.4817` with at least 6 records in total. B5–B9 use these figures.
- Test: `data.rs` unit tests (update the `page` assertions at lines 461, 749, 798, 804, 828 and
  853), and `layout.rs` `check_links`.

**Interfaces:**
- Produces, for each challenge `c` in `challenges.json`:
  - `c["display"]`: the B1 display fields that are present (`name`, `title`, `headline`,
    `params`, `plain`, `diagram`, `diagram_title`, `diagram_caption`, `rules`). `name` falls
    back to the slug, `title` to today's title, and `headline` to `one_line`.
  - `c["cost"]`: `{ "unit", "per", "was": baseline, "now": baseline / record_value }`, or
    `null` without `[cost]`. With no record, `now == was`.
  - `c["budget"]`: `[{ "key", "label", "limit", "started": mean over the baseline entry's runs,
    "now": mean over the record's runs }]`. Use `null` for a value whose metric is missing.
  - `c["patch_mode"]`: a bool (check whether it already exists; if not, add it).
- Produces `pub(crate) fn cost_of(c: &Value) -> Option<(f64, f64)>`, returning `(now, was)`,
  and `pub(crate) fn ada(lovelace: f64) -> String`, which formats as `0.185 ₳` with three
  significant decimals. Both are in `data.rs` and used by B5–B9.

- [ ] **Step 1: Write the failing tests:**
  - `cost_is_baseline_over_record_score`: the fixture record value is `3.4817` and
    `cost.baseline` is `643118`, so `now` rounds to `184714`. `ada(184714.0) == "0.185 ₳"`.
  - `cost_without_a_record_is_the_baseline` (Review Focus 4).
  - `budget_uses_the_mean_of_record_and_baseline_runs`.
  - `attempts_carry_no_page_field`.
  - `no_submission_pages_are_written`: after `write` on the `fixture_site`, no
    `*/s/*.html` exists, and `check_links` returns empty.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb pages::`.
  Expected: FAIL.

- [ ] **Step 3: Implement and delete.** Fix any test that asserted submission-page output by
  deleting it with its subject.

- [ ] **Step 4: Run the tests.** Run `cargo test --locked -p cb` and `node --test
  crates/cb/assets/site/test/`. Expected: pass.

- [ ] **Step 5: Commit.** Message: `site data: cost, budget and display; drop submission pages`.

### Task B3: art: low-poly mesh, shield, terminal window, ASCII

**Files:**
- Create: `crates/cb/src/pages/art.rs`. Register it in `pages.rs`.
- Test: unit tests in `art.rs`.

**Interfaces:**
- Produces:
  - `pub(crate) enum Mode { Wire, Fill }`
  - `pub(crate) fn seed(s: &str) -> u64`: FNV-1a 64. It must not use `DefaultHasher`, which is
    not stable across Rust versions.
  - `pub(crate) fn mesh(w: u32, h: u32, cols: u32, rows: u32, seed: u64, mode: Mode, class:
    &'static str) -> Html`. This is an `<svg aria-hidden="true" focusable="false"
    viewBox="0 0 w h">` of jittered-grid triangles. A cell's diagonal direction comes from the
    RNG. Fill mode draws polygons with class `f0`…`f5`; wire mode draws `polygon` outlines plus
    `circle` dots on about 1 in 7 vertices. The algorithm is the spike's `mesh()` in
    `spike/site/app.js`, ported, with an xorshift64* RNG.
  - `pub(crate) fn shield(seed: u64) -> Html`. Fill-mesh triangles are kept only when their
    centroid is inside the shield polygon; this replaces `clipPath`, which is not allowed. Then
    add a rim `path` (class `rim`) and `text` "pq" (class `shieldtext`).
  - `pub(crate) fn term(title: &str, lines: &[(&'static str, String)], typed: bool) -> Html`.
    Each line is `(class, text)`. With `typed`, line *i* gets the class `ln ln{i}` (1–8), and a
    `span.cursor` follows. The output is a `figure.term`.
  - `pub(crate) const CROWN: &str` and `pub(crate) const WORDMARK: &str`, copied from the spike.

- [ ] **Step 1: Write the failing tests:**
  - `mesh_is_deterministic`: two calls give the same string, and different seeds give different
    strings.
  - `art_never_uses_style_and_passes_the_structure_check`: `!s.contains("style=")` and
    `layout::structure_problems(&s).is_empty()`, for mesh (both modes), shield and term.
  - `coordinates_have_at_most_one_decimal`
  - `shield_triangles_lie_inside_the_shield`, checking each centroid.
  - `term_escapes_its_lines`: a line `"<b>"` renders as `&lt;b&gt;`.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb art::`.
  Expected: FAIL (no module).

- [ ] **Step 3: Implement.**

- [ ] **Step 4: Run the tests.** Expected: pass.

- [ ] **Step 5: Commit.** Message: `site: deterministic low-poly and terminal art`.

### Task B4: the shell: header menu, footer, new style sheet

**Files:**
- Modify: `crates/cb/src/pages/layout.rs`, in `Shell`, `body_parts`, `footer` and `not_found`.
- Rewrite: `crates/cb/assets/site/style.css`. Port the spike's `style.css` and adapt its
  selectors to cb's markup. Delete the rules for the removed sections. Keep the theme variables
  that `accent_css` writes (`--accent`, `--accent-dark` or whatever it names; check
  `html.rs::accent_css`).
- Modify: `docs/site.md`, covering the "Pages", "Accessibility" and "No JS" sections.
- Test: `layout.rs` tests.

**Interfaces:**
- Produces `pub(crate) struct MenuItem { pub name: String, pub headline: String, pub cost:
  Option<String>, pub href: Option<Href>, pub when: Option<String> }`. `href` is `None` for an
  upcoming challenge. Also `Shell.menu: &'a [MenuItem]` and
  `pub(crate) fn menu_items(data: &Value, cfg: &SiteConfig, depth: usize) -> Vec<MenuItem>`.
  It lists open challenges (any mode) in `challenges.json` order, then `cfg.upcoming`.
- The header markup is fixed:

  ```
  a.brand
  nav.top
    details.menu
      summary "Challenges" + chevron svg
      div.menupanel
        a.mi           (per open challenge)
        div.mi.soon    (per upcoming)
        a "All challenges →"
    a "People"
    a "How it works"
  a.button.small "Bring your agent"
  existing theme toggle
  ```

  The links go to `index.html`, `people/index.html`, `how/index.html` and `join/index.html`, and
  are built with `Href::internal(…, depth)`.
- Footer: `pre.footart` holds `cfg.wordmark` or `art::WORDMARK`, `aria-hidden="true"`. After it
  come the licence and the repository link (when `public_repo`) and the "Data: challenges.json"
  link.
- Breadcrumbs are removed from the shell (`crumbs` stays in `Shell` for the `<title>` only).
  Update the docs to match.

- [ ] **Step 1: Write the failing tests:**
  - `every_page_has_the_menu_with_open_and_upcoming`: render `fixture_site`. Every
    `walk_html` page except `404.html` contains `<details class="menu">`, one `a.mi` per open
    fixture challenge and one `div.mi soon` per upcoming one.
  - `the_menu_links_resolve_at_every_depth`: `check_links` is empty, which covers depth 0 and 1.
  - `no_page_has_a_style_attribute`: no file from `walk_html` contains `style=`.
  - `the_footer_wordmark_is_aria_hidden`

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb layout::`.
  Expected: FAIL.

- [ ] **Step 3: Implement the shell and rewrite `style.css`.**
  - **Palette:** the spike's tokens. Keep `accent` from `site.toml`; green is `--good` and amber
    is `--bar`.
  - **Classes:** `.term .ln1`…`.ln8` carry `animation-delay` in steps of 0.35 s. Mesh fills
    `.f0`–`.f5` use `fill: var(--accent)` with `fill-opacity` 0.06–0.30.
  - **Reduced motion:** `@media (prefers-reduced-motion: reduce)` turns off all animation and
    shows every `.ln`.
  - **Menu:** `details.menu[open] .menupanel` is displayed as an absolute panel. On screens of
    720 px or less it is a full-width static list.

- [ ] **Step 4: Run the tests.** Run `cargo test --locked -p cb`. Expected: pass. Existing page
  tests that assert old markup are updated in the task that rewrites that page (B5–B9). Here,
  mark them `#[ignore = "rewritten in B5–B9"]` **only if** they test page bodies, and list them
  in the commit message.

- [ ] **Step 5: Commit.** Message: `site shell: header menu, footer wordmark, new style sheet`.

### Task B5: hub page

**Files:**
- Modify: `crates/cb/src/pages/hub.rs`, in `hub()`. Remove `how()`, which moves to B7, and the old
  section helpers it no longer uses.
- Test: `hub.rs` tests.

**Interfaces:**
- Consumes: `art::{shield, term}`, `data::{cost_of, ada}`, and `MenuItem` data.
- Produces the hub `main` in this order. The copy is the spike's v6 home page:
  1. Hero: `cfg.headline` or "Make Cardano quantum-safe, one cheaper check at a time.", the
     intro, and two buttons. On the right is the shield over a wire mesh, plus a typed term
     `cb score <first open slug>`. Its lines use the live record's value and cost, or the
     baseline's when there is none.
  2. A five-step strip: "Pick a challenge", "Bring your agent", "Score it locally",
     "Open a PR", "♛ Take the crown".
  3. A challenges table with the columns Challenge (name + headline), Cost per check (now, then
     "was" in muted text), Cheaper, People and a link. Upcoming rows are greyed, with "when" and
     a design link.
  4. Latest activity. Its pills are "♛ New record" (a promotion that was promoted), "Scored"
     (pr valid), "Landed" and "Refused". It shows at most `ACTIVITY` (15) items.
  5. A "New here?" card linking to How it works and Bring your agent.

- [ ] **Step 1: Write the failing tests:**
  - `hub_shows_cost_now_and_was_and_the_crown_holder`: the fixture with a record contains
    `0.185 ₳` and `0.643 ₳` (given B2's fixture cost), plus `♛` next to the holder's login.
  - `hub_without_records_says_no_one_yet` (Review Focus 4): `No one has beaten the starting
    program yet`, with no `♛`, no `NaN` and no `inf`.
  - `hub_lists_upcoming_greyed_with_when`

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb hub::`.
  Expected: FAIL.

- [ ] **Step 3: Implement.**

- [ ] **Step 4: Run the tests.** Expected: pass.

- [ ] **Step 5: Commit.** Message: `site hub: plain-language hero, cost per check, crown`.

### Task B6: challenge page (patch and in-place; research keeps its body)

**Files:**
- Modify: `crates/cb/src/pages/challenge.rs`, in `challenge_page`. Delete `attempts_section`,
  `lineage_section`, `measured_section`, `judging_section`, `not_checked_section`,
  `why_section` and the reference-points rendering, together with their helpers and tests. If
  `lineage.rs` is no longer used, delete it too.
- Modify: `crates/cb/src/pages/chart.rs`, restyling `record_chart`: classes only, a step line and
  area, a dot per record, a dashed bar, and a right-hand axis in ₳ when `cost` exists.
- Modify: `crates/cb/src/pages.rs`, in `research_challenge`. Only the shell changes.
- Test: `challenge.rs` and `chart.rs` tests.

**Interfaces:**
- Consumes: B1–B4, and `prompt::generated` from B9. Build B9's `prompt.rs` first if you run the
  tasks out of order. Otherwise B6 leaves the Enter section to B9, which wires it in.
- Produces the sections, in order (spec, "Challenge page (trimmed)"):
  1. `hero`. Contains a pill, `params`, h1 `headline`, the `plain` paragraphs, buttons, and
     `term(diagram_title, diagram lines)` over `mesh(Fill)` with the caption.
  2. `stands`. One sentence, then four stats: Cost per check, Score, Record holder ♛, and To take
     the crown (`≥ bar`).
  3. `progress`, which is the chart.
  4. `budget`, only when `c["budget"]` is not empty. It has one SVG per row: three `rect`s
     (limit, started, now) with widths in viewBox units out of 1000, and labels such as
     "Compute 38% of a transaction (was 39%)".
  5. `records`. Newest first, with the first 5 shown; the rest go in
     `<details><summary>Show all N records</summary>`. Each row shows `♛` on the holder,
     "with <model>", the summary, the score, the cost per check, the date, the PR link and a
     `diffs/<slug>/<key>.patch` link.
  6. `enter`. B9 wires it in; its content follows the spec's "Entry by challenge mode" table.
- In-place challenges render sections 1–5 in the same way, but their Enter section keeps today's
  `submit_steps` and `PROMPT.md` content.

- [ ] **Step 1: Write the failing tests:**
  - `challenge_page_has_the_trimmed_sections_in_order`: the ids in order are `hero, stands,
    progress, budget, records, enter`. The page contains no `id="attempts"`, `id="lineage"` or
    `id="measured"`.
  - `records_beyond_five_are_in_a_details`: the fixture has at least 6 records.
  - `budget_bars_use_rect_widths_not_styles`
  - `a_challenge_without_display_fields_renders_with_fallbacks`: headline equals `one_line`,
    with no budget section and no diagram figure.
  - `every_builder_challenge_renders`: run `pages::write` on the builder's own `challenges/`
    into a temporary directory. It returns `Ok`, `check_links` is empty, and
    `structure_problems` is empty on every page, including the research one.
  - `chart_has_no_style_attribute_and_a_role_img_label`

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb challenge:: chart::`.
  Expected: FAIL.

- [ ] **Step 3: Implement and delete.**

- [ ] **Step 4: Run all tests.** Run `cargo test --locked -p cb`. Expected: pass, with nothing
  left `#[ignore]` from B4 for this page.

- [ ] **Step 5: Commit.** Message: `site challenge page: plain language first, trimmed detail`.

### Task B7: "How it works" page

**Files:**
- Create: `crates/cb/src/pages/how.rs`
- Modify: `crates/cb/src/pages.rs`, in `write`, to emit `how/index.html`.
- Test: unit tests in `how.rs`.

**Interfaces:**
- Produces `pub(crate) fn how_page(data: &Value, cfg: &SiteConfig) -> Html`. Its structure:
  - A sticky contents list.
  - `h2.group` "How it's scored", with these sections: the idea, the fee (`scoring.formula`
    and `scoring.explain`), the score, fresh signatures every time, from entry to crown, and
    shown but not scored.
  - `h2.group#g-safe` "Why it's safe", with these sections: can a wrong answer win (a table from
    `checks`), can an entry attack the scoring system, is the judge the real node
    (`judge_note`), can I use a record in production (`cautions`), and found a problem (the
    security policy link, only when `public_repo`).
  - The ASCII flow under "from entry to crown" is a fixed `pre` constant in `how.rs`, copied
    from the spike's `how()`.
  - The pipeline statements are cb's fixed text. The 1% figure comes from `min_improvement_bips`,
    and the two runs are as today's `judging_section` says. Move the reusable sentences from
    there rather than re-deriving them.
  - With several open challenges, the challenge-specific sections repeat under an `h3` with each
    challenge's name.

- [ ] **Step 1: Write the failing tests:**
  - `how_page_has_both_groups_and_the_safe_anchor`
  - `how_page_never_says_front_running`: a case-insensitive search finds no `front-run` or
    `front run`. Repeat it over every page from `walk_html`.
  - `how_page_uses_checks_and_formula_when_present_and_omits_them_when_not`
  - `found_a_problem_only_with_a_public_repo`

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb how::`.
  Expected: FAIL.

- [ ] **Step 3: Implement.**

- [ ] **Step 4: Run the tests.** Expected: pass.

- [ ] **Step 5: Commit.** Message: `site: How it works page (scoring and safety)`.

### Task B8: People page

**Files:**
- Create: `crates/cb/src/pages/people.rs`
- Modify: `crates/cb/src/pages.rs`, in `write`, to emit `people/index.html`.
- Test: unit tests in `people.rs`.

**Interfaces:**
- Produces `pub(crate) fn people(challenges: &[Value]) -> Vec<Person>`, where
  `Person { login: String, records: u32, entries: u32, best: Option<(String /*slug*/, f64)>,
  models: Vec<String>, joined: String, holds: Vec<String> /*slugs*/ }`. It excludes
  `stage == "baseline"` and takes the login from the existing `brief::login` rule, so that only
  logins that pass it are counted.
- Produces `pub(crate) fn people_page(challenges: &[Value], cfg: &SiteConfig) -> Html`. It has an
  ASCII crown hero, a table sorted by records, then entries, then joined, and "Holds the <name>
  record ♛". With fewer than 5 people it adds an invitation card linking to the join page.

- [ ] **Step 1: Write the failing tests:**
  - `people_excludes_the_baseline_and_counts_records`
  - `crown_goes_to_the_current_record_holder_only`
  - `hostile_logins_and_models_are_escaped_or_dropped` (Review Focus 5): use `fixture.rs`'s
    hostile entries. The output has no raw `<`, no `javascript:` and no bidi characters, and a
    login that fails `brief::login` is not listed.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb people::`.
  Expected: FAIL.

- [ ] **Step 3: Implement.**

- [ ] **Step 4: Run the tests.** Expected: pass.

- [ ] **Step 5: Commit.** Message: `site: People page with record holders`.

### Task B9: the generated prompt, the join page, Enter sections and agent briefs

**Files:**
- Create: `crates/cb/src/pages/prompt.rs`
- Create: `crates/cb/src/pages/join.rs`, which emits `join/index.html` from `write`.
- Modify: `crates/cb/src/pages/challenge.rs`, in `enter_section`. Remove `ID_LINE` and
  `SETUP_LEAD` usage for patch mode.
- Modify: `crates/cb/src/pages/brief.rs`. Rewrite `challenge_brief` and `site_brief` for patch
  mode to the new flow. In-place and research keep today's content. `enter_commands` either
  goes or is reduced to the in-place case.
- Test: unit tests in `prompt.rs`, `join.rs` and `brief.rs`.

**Interfaces:**
- Produces `pub(crate) fn generated(c: &Value, cfg: &SiteConfig) -> Option<String>`. It returns
  `None` for in-place and research challenges. It returns `context.agent_prompt` when set;
  otherwise it returns the spec's template exactly, with these substitutions:
  - `<site title>` is `cfg.title`.
  - `<slug>` is the challenge slug.
  - `<title …>` is `display.title` with its first letter lower-cased.
  - `<repo>` is `cfg.repo` when `public_repo`. Otherwise the fork and cd lines become
    `brief::PRIVATE_REPO`'s wording.
  - `<repo name>` is the part after the `/`.
  - The `scripts/join.sh <slug>` line is used when `cfg.join` is set. Otherwise it becomes the
    `cfg.setup` lines plus `cb work <slug>`.
- Produces `pub(crate) fn by_hand(c: &Value, cfg: &SiteConfig) -> Option<Vec<String>>`. For patch
  mode it returns three commands: `scripts/join.sh <slug>` (or the setup lines),
  `cb score <slug>`, and `cb submit <slug> --summary "what you changed"`. It returns `None` in
  other modes.
- Produces `pub(crate) fn join_page(challenges: &[Value], cfg: &SiteConfig) -> Html`.
  - Each challenge in `challenges` is an `article.joincard#join-<slug>`, in menu order. Open
    patch-mode challenges carry their prompt in a `pre.code` with the existing copy button.
    In-place and research challenges say "Enter from the challenge page" with a link.
  - Upcoming challenges are greyed out.
  - There is a "What your agent reads" list.
  - Without JS every card shows. With JS, B10 shows only the selected one.
- The Enter section on a patch-mode challenge page has the prompt block first. A
  `<details><summary>By hand</summary>` holds `by_hand`, then come "The rules, briefly"
  (`display.rules`) and links to How it works and the repository's `RULES.md` (when
  `public_repo`).

- [ ] **Step 1: Write the failing tests:**
  - `generated_prompt_matches_the_template`: compare against the exact expected string for the
    fixture with `join` set and a public repository.
  - `generated_prompt_without_join_uses_setup_and_cb_work`
  - `generated_prompt_for_a_private_repo_never_names_it`: extend the existing
    `a_private_repository_is_never_named` test to cover `join/index.html`.
  - `agent_prompt_override_wins`
  - `in_place_and_research_have_no_generated_prompt`
  - `patch_mode_briefs_have_no_id_paste_block`: `agent.md` and `<slug>/agent.md` contain neither
    `ID=yourlogin` nor `cb patch`, and they do contain `cb score <slug>` and `cb submit <slug>`.
  - `join_page_lists_every_open_challenge_and_greys_upcoming`

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb prompt:: join::
  brief::`. Expected: FAIL.

- [ ] **Step 3: Implement.**

- [ ] **Step 4: Run all tests.** Run `cargo test --locked -p cb`. Expected: pass.

- [ ] **Step 5: Commit.** Message: `site: generated agent prompt, join page, new Enter and briefs`.

### Task B10: script enhancements

**Files:**
- Modify: `crates/cb/assets/site/enhance.js`
- Modify: `crates/cb/src/pages/script_check.rs`, in its `Expect` rows.
- Modify: `crates/cb/assets/site/lib.js`, only if a pure helper is needed.
- Test: `script_check.rs` tests and `assets/site/test/lib.test.js`.

**Interfaces:** there are only two new behaviours.
1. **Menu:** on `click` outside, or on `keydown` Escape, any open `details.menu` has its `open`
   attribute removed. This uses `removeAttribute`. If `removeAttribute` is not on the allow-list,
   add it with a row that admits only the literal `"open"`.
2. **Join page:** when `body` has a `.joinlist`, cb adds a `select#joinpick` of the open
   patch-mode slugs, built with `el("option", …)` from the card ids. On change, every
   `.joincard` but the chosen one gets the `hidden` class; the first card is chosen at load.

Also remove the code and pinned rows that B2 left unused, which is anything for the diff viewer
or the attempts filter.

- [ ] **Step 1: Extend the tests.** In `enhance_js_allowances_admit_only_their_own_shape`, add a
  refused variant for each new allowance, for example `removeAttribute("onclick")` is refused.
  The test `every_shipped_script_uses_only_safe_constructs` must still pass.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test --locked -p cb script_check::`.
  Expected: the new refusal test FAILs until the row exists.

- [ ] **Step 3: Implement the JS and the rows.**

- [ ] **Step 4: Run the tests.** Run `cargo test --locked -p cb` and
  `node --test crates/cb/assets/site/test/`. Expected: pass.

- [ ] **Step 5: Commit.** Message: `site scripts: close the menu, pick a challenge on the join page`.

### Task B11: preview, docs, release

**Files:**
- Modify: `docs/site.md`, a final consistency pass. Every page, field and section must match the
  output.
- Modify: `crates/cb/Cargo.toml`, setting `version = "0.3.0"`, and `Cargo.lock`.
- Modify: `CHANGELOG.md`, if one exists.

- [ ] **Step 1: Preview against the builder's challenges.** Run
  `cargo run -p cb -- feed --out /tmp/site-b` with the flags that `site.yml` uses (copy them
  from `.github/workflows/site.yml`). Serve the output with `python3 -m http.server
  --directory /tmp/site-b`.

- [ ] **Step 2: Preview against `cardano-pq-challenges`.** Use `origin/main` checked out in a
  worktree with the Part C `context.toml` from Task C2 applied locally, and run the same command
  with `--root <that>/challenges`.

- [ ] **Step 3: Take screenshots** of the hub, challenge, how, people and join pages, plus a
  research page, in each of these conditions:
  - light mode
  - dark mode
  - a 390 px wide viewport
  - JS disabled
  - `prefers-reduced-motion`

  Compare them with `spike/shots/v4-*.png`, `v5-menu.png` and `v6-how.png`. Fix the
  differences that matter: layout, hierarchy and the menu. Pixel parity is not a goal. Commit
  the fixes as `site: preview fixes`.

- [ ] **Step 4: Run the full CI set** from Global Constraints. Expected: all pass.

- [ ] **Step 5: Bump the version, then open the PR.** Bump to 0.3.0 and commit
  `cb 0.3.0`. Open the PR `site redesign, cb score on work/, cb submit` with the screenshots
  attached. After it merges, tag `cb-v0.3.0` so that `release.yml` builds the binaries.
  **Tagging is a release: ask Ryan before pushing the tag.**

---

## Part C: `cardano-pq-challenges`

Work from `origin/main` on the branch `site-redesign`. All of C is one PR, because
`docs.test.sh` checks the commands in the docs against the pinned cb.

### Task C1: `scripts/join.sh`

**Files:**
- Create: `scripts/join.sh` (executable). The draft is `spike/docs/scripts/join.sh`.
- Create: `scripts/test/join.test.sh`
- Modify: `.github/workflows/ci.yml`, adding a `shellcheck scripts/*.sh scripts/*/*.sh` step
  (or adding `join.sh` to an existing shellcheck step) and running `join.test.sh`.

**Interfaces:**
- CLI: `scripts/join.sh <slug> [short-name]`.
  - The branch is `<login>-<short-name>`. The default short name is `try-<YYYYMMDD>`.
  - The login comes from `gh api user --jq .login`, lower-cased. `CB_LOGIN` overrides it.
- Steps are the spec's, in order. The key one: `cb work <slug>` runs only if `work/<slug>/` is
  absent. Otherwise it prints `keeping your work/<slug>/`.
- The last lines printed:
  - `next: edit work/<slug>/, then cb score <slug>`
  - `when it's good: cb submit <slug> --summary "what you changed"`
  - `another attempt later: cb submit <slug> --id <login>-<new-name> …`

- [ ] **Step 1: Write the failing test** `scripts/test/join.test.sh`. It uses a temporary clone,
  with fake `gh`, `cb` and `rustup` on `PATH` that log their argv. It asserts:
  - The first run creates branch `alice-x` and logs `cb work aiken-lms`.
  - A second run with an existing `work/aiken-lms/marker` keeps the marker and does not log
    `cb work` again.
  - A missing `gh` exits non-zero with `install the GitHub CLI`.
  - `bash -n` passes, and so does `shellcheck`.

- [ ] **Step 2: Run it to see it fail.** Run `scripts/test/join.test.sh`.
  Expected: FAIL (no `join.sh`).

- [ ] **Step 3: Implement `join.sh` from the draft**, adjusted to the steps above.

- [ ] **Step 4: Run the test.** Expected: `all passed`.

- [ ] **Step 5: Commit.** Message: `scripts/join.sh: one command to start on a challenge`.

### Task C2: `context.toml` and `site.toml`

**Files:**
- Modify: `challenges/aiken-lms/context.toml`. Add the B1 fields, filled from the spike's
  `DISPLAY["aiken-lms"]` in `spike/site/app.js`, its scoring and safety copy, and the README's
  figures:
  - `[cost] baseline = 643118, unit = "lovelace", per = "signature check"`
  - the `[[budget]]` limits `10000000000`, `16500000` and `16384`, from
    `judge/cost-model/mainnet.json`
  - the `[[checks]]` table, with its seven classes summing to 217 cases. Take the per-class
    counts from `THREAT_MODEL.md`.
- Modify: `site.toml`, adding `headline`, `join = "scripts/join.sh"` and `wordmark`, the last
  from the spike footer.

- [ ] **Step 1: Validate with the release binary.** Run
  `cb feed --root challenges --out /tmp/site-c` with the 0.3.0 binary (or a builder build).
  Expected: no `site: aiken-lms:` warnings.

- [ ] **Step 2: Check the cost figure.** The generated `challenges.json` must have
  `cost.now ≈ 184714` and `cost.was == 643118`. Also check the README's 643,118.05 against
  `cost.baseline`: the integer is fine, and the page shows three decimals of ada.

- [ ] **Step 3: Commit.** Message: `aiken-lms: published display fields; site.toml headline and join`.

### Task C3: participant docs and `docs.test.sh`

**Files:**
- Rewrite: `README.md`, from the spike's `docs/README.md` (about one screen).
- Create: `AGENT.md`, from the spike's `docs/AGENT.md`.
- Rewrite: `challenges/aiken-lms/PROMPT.md`, from the spike's `docs/challenges/aiken-lms/BRIEF.md`.
- Rewrite: `challenges/aiken-lms/SUBMITTING.md`. This is the by-hand path (`join.sh`,
  `cb score`, `cb submit`) and "What the judge refuses".
- Create: `challenges/aiken-lms/RULES.md`, `SCORING.md` and `SAFETY.md`, from the spike drafts.
  Check every number in them against `challenge.toml`, `THREAT_MODEL.md` and `results.jsonl`.
- Modify: `CONTRIBUTING.md`, only where it repeats the old paste blocks.
- Rewrite: `scripts/test/docs.test.sh`, in its "blocks" check. The new rule: README.md,
  SUBMITTING.md and PROMPT.md each contain the three lines `scripts/join.sh aiken-lms`,
  `cb score aiken-lms` and `cb submit aiken-lms --summary` with identical text, and none
  contains `ID=yourlogin`. The other checks (`files`, `commands`, `facts`, `links`, `private`)
  stay, extended to AGENT.md, RULES.md, SCORING.md and SAFETY.md.

- [ ] **Step 1: Write the test first.** Edit `docs.test.sh` to the new rule, and run it against
  the old docs. Expected: FAIL in `blocks`, because the old docs contain `ID=yourlogin`.

- [ ] **Step 2: Write the docs.** None of them mentions front-running. Check them with
  `grep -ri "front.run"`, which must return nothing.

- [ ] **Step 3: Run the test.** Run `CB_BIN=<0.3.0 cb> scripts/test/docs.test.sh`.
  Expected: `all passed`.

- [ ] **Step 4: Commit.** Message: `docs: agent-first README, AGENT.md, RULES/SCORING/SAFETY,
  one-page brief`.

### Task C4: `cb.pin` bump, rehearsal and PR

- [ ] **Step 1: Bump the pin.** Run `scripts/dev/bump-cb.sh 0.3.0`. Expected: `cb.pin` names
  0.3.0 and the checksums verify.

- [ ] **Step 2: Run the CI scripts locally**, the ones `ci.yml` runs, including
  `scripts/test/docs.test.sh`, `join.test.sh` and `check-challenges.sh`. Then run the
  rehearsal suite (`scripts/rehearsal` and its malicious-PR cases). Expected: all pass. The
  rehearsal must still refuse all 31 hostile cases.

- [ ] **Step 3: Run an end-to-end check with the new flow** on a scratch fork. Run
  `scripts/join.sh aiken-lms`, then `cb score aiken-lms`, then
  `cb submit aiken-lms --summary "rehearsal" --no-pr`. Expected: a valid score, and no commit.

- [ ] **Step 4: Commit, push and open the PR.** Commit as `cb 0.3.0`, push, and open the PR
  "Site redesign: agent-first docs, join.sh, cb 0.3.0" with the preview screenshots. **Ask Ryan
  before pushing.** After the merge, the Site workflow republishes. Check the live hub, challenge,
  how, people and join pages.
