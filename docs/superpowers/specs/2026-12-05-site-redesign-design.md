# Status-site redesign, entry tooling and participant docs

Date: 2026-12-05. Spans two repositories: the builder (`cb`, where the site is
rendered) and `Ryun1/cardano-pq-challenges` (the first repository to ship it).
The spike is a throwaway reference copied next to this file:
`2026-12-05-site-redesign-spike/`. Its final state (v6, with screenshots
`v3`–`v6`) is the visual and copy target. `docs/` there holds the draft
participant docs.

## Intent

The status site works but reads as a contract: dense legal phrasing ("At the
pull request a claim must reach this; on main both runs must measure…"), two
fragile paste blocks guarded by `ID=yourlogin-short-name`, and long pages of
judge detail. People comparing it with postquantum.provably.fast and
yukon.org/qsb see a site that is harder to enter and harder to understand.

The goal: someone who isn't a cryptographer lands on the site, understands in
plain words what each challenge is and why it matters, sees what it costs today
in ada, and is entering within ten minutes, usually by pasting one prompt into
their coding agent. Results stay as trustworthy and as public as they are now.

## Goals

- **Plain language first.** Each challenge page opens with a human headline
  ("Make quantum-safe signatures affordable on Cardano.") and two to four short
  paragraphs: the problem, what this signature is, and the participant's job.
- **Cost in real units.** The headline number is the cost of one check in ada,
  plus the share of one transaction's budget it uses. `fee_ratio` stays the
  official score.
- **Agent-first entry.** Each challenge has its own copyable agent prompt. The
  manual path is one setup command (`scripts/join.sh`, then `source .cb/env`),
  `cb score`, then `cb submit`.
- **Credit.** A ♛ crown for whoever holds a challenge's current record: on the
  challenge page, the records table, activity and a People page.
- **Look.** An approachable website (sans-serif text, cards, top nav) with light
  terminal accents: monospace for numbers and code, a deterministic low-poly
  mesh and shield, ASCII diagrams, a terminal window that "types" a sample judge
  run.
- **Navigation.** The header's "Challenges" opens a menu of open challenges (and
  upcoming ones, greyed out); "How it works" is one page covering both scoring
  and safety.

## Non-goals

- Changing how anything is judged, scored, gated or recorded. No change to the
  workflows' trust model, `results.jsonl`, or any challenge's judge.
- Redesigning research-type challenge pages (`research.js`'s map and tree). They
  get the new shell (header, footer, styles), and their body is otherwise left alone.
- Points or medals beyond the crown.
- Mentioning front-running on the site.

## Anti-goals (failure even if it works)

- Breaking the site's security model: the Content-Security-Policy (`html::CSP`:
  only the site's own scripts and styles, no inline script, style or
  `style="…"` attribute), escaping every string through `pages/html.rs`,
  allow-listed links, and the `script_check` scan of shipped scripts.
- A page that needs JavaScript to be complete. Today every page is complete
  without scripts. That stays true; scripts only enhance.
- Numbers on the site that disagree with `results.jsonl`, or a cost figure
  presented as more exact than it is.
- A heavy terminal UI. A btop/yazi-style version was tried in the spike and
  rejected as unapproachable.

## Constraints

- The site is rendered by `cb feed` in Rust (`crates/cb/src/pages.rs`,
  `crates/cb/src/pages/*.rs`, about 19.6k lines) with assets in
  `crates/cb/assets/site/`. `docs/site.md` documents the output as a contract;
  it is updated with the code.
- It ships to a challenge repository only through a cb release and a `cb.pin`
  bump there (`scripts/dev/bump-cb.sh`).
- The same `cb` renders the builder's own challenges (`coin-select` (research),
  `golomb-14`, `lean-sum`, `ledger-cbor`, `pedersen`, `sortnet-8`), in both patch
  and in-place modes. Every change must render correctly for all of them, and
  for a challenge without the new optional fields.
- Rendering reads no clock; same input and `--at` give the same bytes. Art must
  be deterministic (seeded from the slug or page, never random at render time).

## Approaches considered

1. **Evolve cb's server-rendered site (chosen).** Rebuild the spike's look in the
   existing Rust page modules and `style.css`. Art is produced server-side as SVG
   and text. The menu, typing animation and theme work with CSS plus the existing
   `enhance.js`. This keeps no-JS pages, the CSP, escaping and the existing tests.
   It is the most work and the safest.
2. **Port the spike as a client-rendered app.** Fastest to port, but its inline
   styles break the CSP. It needs a large expansion of the `script_check`
   allow-list and loses the works-without-JS guarantee. Rejected.
3. **A separate hand-written front site in the challenge repository** reading
   `challenges.json`, with cb's pages as detail pages. No cb release is needed
   for the front, but it means two sites and two styles outside cb's security
   checks. Rejected.

Ryan chose 1. He also chose to **trim the challenge page hard** rather than keep
the detailed sections lower down, and to ship **`cb submit` and `join.sh` in the
same release**.

## Design

### Pages (output of `cb feed`)

| Path | Content |
|---|---|
| `index.html` (hub) | Hero: site headline, intro, buttons (Bring your agent, See the open challenge); shield art + terminal typing a sample `cb score` using the live record's numbers. Five-step strip ending "♛ Take the crown". Challenges table: name + headline, cost per check (now / was), × cheaper, people, link; upcoming rows greyed with "when" and design link. Latest activity (pills: ♛ New record, Scored, Landed, Refused). "New here?" card. |
| `<slug>/index.html` (patch and in-place) | See "Challenge page" below. |
| `how/index.html` (new) | "How it works": two groups, *How it's scored* and *Why it's safe*, with a sticky contents list. |
| `people/index.html` (new) | Standings across all challenges: who, records, entries, best, AI models used (from `--model`), joined; crown holders marked "Holds the X record". Empty-state invitation when fewer than five people. ASCII crown in the hero. |
| `join/index.html` (new) | "Bring your agent": list of challenges (open selectable, upcoming disabled), the selected challenge's prompt, what the agent reads. Without JS, every open challenge's prompt is shown in turn; with JS, the list switches between them. |
| `404.html` | Restyled. |
| `agent.md`, `<slug>/agent.md`, `challenges.json`, `state.json`, `diffs/` | Kept. `challenges.json` gains the new fields below. |
| `<slug>/s/<key>.html` (submission pages) | **Removed** (trim). Records link to the PR and to the raw `diffs/<slug>/<key>.patch`. Redirect stubs or a 404 for old URLs: builder's call (a stub keeps old links working). |

**Header, on every page:** brand, a **Challenges** menu, People, How it works, a
"Bring your agent" button and the theme toggle (existing). The menu is a
`<details>`/`<summary>` element rendered server-side. It works on touch and
keyboard with no JS. Open challenges show their name, headline and cost per
check; upcoming ones are greyed out with their "when"; "All challenges →" closes
the list. `enhance.js` may close it on an outside click or Esc if the
`script_check` row allows it; otherwise it stays CSS and `<details>` only.

**Footer:** an ASCII "cardano-pq" wordmark (from `site.toml`, optional; plain
title otherwise), licence and repository link.

### Challenge page (trimmed)

In order:

1. **Hero:** the open pill, technical parameters (mono), the headline (h1),
   the plain paragraphs, buttons (Enter this challenge, How it works). On the
   right, the challenge's ASCII diagram in a terminal-window frame titled with
   its file name, over a faded low-poly mesh, with its caption.
2. **Where it stands:** one sentence ("Checking one signature now costs
   0.185 ₳, down from 0.643 ₳. That's 3.48× cheaper than where we started."),
   then four stats: cost per check, score, record holder (♛), to take the crown
   (≥ bar). The header line shows people and record counts. With no record,
   "No one has beaten the starting program yet…" and the bar.
3. **Progress:** the existing `chart.rs` step chart restyled: green step line
   and area, a dot per record, the amber dashed bar. Server-rendered SVG with
   classes, no `style=`. The ₳ view becomes a secondary axis rather than a toggle,
   which keeps it no-JS: the builder may instead render both and toggle in
   `enhance.js`.
4. **Room left in a transaction** (only when `[[budget]]` is declared):
   one bar per budget entry, now vs where it started vs the limit, drawn as SVG
   `<rect>` widths (attributes, not styles).
5. **Records:** newest first, crown on the holder, "with <model>", what
   changed (the summary), score and cost per check, date, links to the PR and the
   patch. The first five are shown; the rest are in a `<details>` "Show all N
   records".
6. **Enter:** the agent prompt block (copy button through the existing helper)
   first; a "By hand" `<details>` with the three-step commands (`join.sh` and
   `source .cb/env`, `cb score`, `cb submit`); "The rules, briefly" (from `context.toml`, see below)
   and links to How it works and the repository's `RULES.md`.

**Removed from the challenge page:** every-attempt table, Lineage, Measured
table, "How it is judged", "What is checked, and what is not", "Why it matters"
(replaced by the plain paragraphs), reference points, the long data-links
section (one "Data: challenges.json" link remains in the footer). The data stays
in `challenges.json` and `results.jsonl`.

### How it works page

Group 1, *How it's scored*: the idea; the fee (formula from `context.toml`);
the score; fresh signatures every time; from entry to crown with an ASCII flow
(your PR → checked → scored → added to main → 2 fresh runs → ♛ record, with
the refusal branches); shown but not scored.

Group 2, *Why it's safe*: can a wrong answer win? (with the test-group table
from `context.toml`); can an entry attack the scoring system? (cb-authored, one
text per mode, saying only what `docs/pipeline.md` says. The patch-mode text:
the gate reads the PR as stored files and runs nothing from it; the patched
files go to the judge, which comes from `main`, as data; the program is
verified and scored as an unprivileged user with no network, in a copy it
cannot write, with the workflow's tokens removed; a patch is checked again
against `main` before it lands. The in-place text: the judge and the workflow
come from `main`, with a read-only token and no secrets; the program is built
offline, then verified and scored under the same sandbox; nothing reaches
`main` until a maintainer merges it, and there it is scored again in two
sandboxed runs); is the judge the real node?
(challenge-supplied); can I use a record in production? (from `cautions`);
found a problem? (security policy link when `public_repo`).

Pipeline statements are cb's own fixed text, as "How it is judged" is today:
the claim, landing, two runs, the 1% step from `min_improvement_bips`, and
how the pipeline keeps an entry away from the judge and the repository. That
text does not say "nothing from your PR is executed": the entry's program is
run, to be verified and scored, in the sandbox described above. Challenge-specific text comes from
`context.toml`. With several open challenges, each challenge's specific
subsections appear under its name.

### New published content fields (`context.toml`, all optional)

`context.toml` is already "written to be published" (#101) and read by the site.
New optional keys; a challenge without them renders as today's content in the
new layout (headline falls back to `one_line`, no budget card, no diagram,
generic prompt).

```toml
name      = "LMS"                                    # short name: menu, tables
title     = "LMS signatures in Plutus V3"            # display title
headline  = "Make quantum-safe signatures affordable on Cardano."
params    = "RFC 8554 · SHA-256 · H10 · W4"          # mono eyebrow
plain     = ["Every Cardano wallet today …", "LMS is …", "Your job: …"]   # 1–4 paragraphs
diagram   = """…ASCII…"""                            # optional, ≤ 12 lines × 48 cols
diagram_title   = "lms-key.txt"
diagram_caption = "How an LMS key works: …"
rules     = ["Change only the program …", "…"]       # 3–6 "rules, briefly"
agent_prompt = """…"""   # optional override of the generated prompt (see below)

[cost]                    # turns the score into a cost per check
baseline = 643118         # baseline cost per unit, in `unit`, as measured in README
unit     = "lovelace"     # shown as ada (÷ 1e6, "₳") when lovelace
per      = "signature check"
# cost now = baseline ÷ record score (fee_ratio is baseline fee ÷ candidate fee)

[[budget]]                # bars in "Room left in a transaction"
key = "cpu_max";      label = "Compute";      limit = 10000000000
[[budget]]
key = "mem_max";      label = "Memory";       limit = 16500000
[[budget]]
key = "script_bytes"; label = "Program size"; limit = 16384
# "now" = mean of the record's two promotion runs; "started" = the baseline entry's runs

[scoring]
formula = "fee = memory × 0.0577 + compute × 0.0000721 + bytes × 15  (lovelace)"
explain = ["Size is paid every time …"]

[[checks]]                # the test-group table on How it works
group = "Valid signatures"; cases = 16; catches = "random positions in the key"
# … one per class

judge_note = "It's a faithful re-implementation …"   # "Is the judge the real node?"
```

Validation (in `pages/data.rs` or a new `pages/content.rs`) follows the existing
pattern: lengths capped, control and bidi characters refused (as for
`state.json`, commit bc80791), `diagram` restricted to printable characters and
box-drawing, numbers finite and positive. On a bad field the site falls back and
`cb feed` warns; it never fails the build. **Cost honesty:** the cost is labelled
"about" where it is shown with the formula, and `[cost].baseline` must be the
figure the README states. The builder may later have bench emit an absolute
`fee_lovelace` metric for new challenges; that is out of scope here.

`site.toml` gains optional `headline`, `wordmark` (ASCII, ≤ 4 lines) and
`steps` overrides. The defaults are the spike's text.

### The generated agent prompt

Unless `agent_prompt` overrides it, cb renders one per open challenge:

```
Join the <slug> challenge on <site title>: <title, lower-cased first word>.
My GitHub login is <your-github-login>.

In a new folder, run:
  gh repo fork <repo> --clone
  cd <repo name>
  scripts/join.sh <slug>
  source .cb/env

Read AGENT.md and challenges/<slug>/PROMPT.md; their rules are required.
Judge every attempt with `cb score <slug>` and tell me the result.
Open a pull request (`cb submit`) only when I say.
```

`PROMPT.md` stays the file cb reads and the name in the kit. Its content becomes
the one-page brief (the spike's `BRIEF.md` draft). For a private repository
(`public_repo = false`), the fork line becomes the existing "get access" wording.

### Art (new `pages/art.rs`)

- `mesh(w, h, cols, rows, seed, Mode::Wire|Fill)`: a jittered-grid
  triangulation. Wire mode draws outline polygons with a few vertex dots; fill
  mode draws facets with a class `f0`–`f5` (colour and opacity set in
  `style.css`, never inline). Seeded from a stable hash of the page and slug.
  Coordinates are rounded to one decimal so output is byte-stable.
- `shield(seed)`: the fill mesh clipped to a shield path, a rim and the text
  "pq".
- ASCII constants: the crown and the default wordmark. Challenge diagrams come
  from `context.toml`.
- The terminal window is a component with a title, lines and an optional
  `typed` flag. `typed` adds `ln1`…`ln8` classes, whose `animation-delay` lives
  in `style.css`, plus a blinking cursor. `prefers-reduced-motion` shows
  everything at once. All of it is markup and classes, so no CSP change is
  needed.

### Style

`style.css` is rewritten to the spike v3–v6 look:
- Instrument Sans (already shipped) for text and a monospace stack for numbers
  and code.
- Cards, pills, a sticky blurred header, light and dark palettes (the existing
  `accent` and `accent_dark` from `site.toml` drive the accent), green for good
  results and amber for the bar and crown.
- The existing contrast checks in `config.rs` still apply to the accents.
- `docs/site.md`'s Accessibility section is updated and kept true: focus
  styles, the `<details>` menu, and text alternatives on art (`aria-hidden` for
  decorative SVG, `role="img"` with a label for the chart).

### Scripts

`lib.js` and `enhance.js` keep their roles (theme, copy buttons, `state.json`
open PRs). Code for removed sections is deleted. New behaviour is optional
enhancement only: closing the menu, and switching the join page's prompt. Each
addition goes through its `script_check` row. If a behaviour can't be expressed
within the pinned helpers, it is dropped, not forced. `research.js` is
untouched apart from class names if the shell requires it.

### Entry by challenge mode

The new entry flow (generated prompt, `join.sh`, `cb score`, `cb submit`) is for
**patch-mode** challenges in a repository that declares it. `site.toml` gets
`join = "scripts/join.sh"` (optional). cb doesn't probe the repository.

| Mode | Enter section | Menu and join page |
|---|---|---|
| Patch, `join` set | Generated prompt plus the "By hand" block (`join.sh`, `source .cb/env`, `cb score`, `cb submit`) | Listed with its prompt |
| Patch, no `join` | Generated prompt with today's setup (`site.toml` `setup` lines plus `cb work`), and the `cb score` / `cb submit` by-hand block | Listed with its prompt |
| In-place | Today's `SUBMITTING.md` steps (`submit_steps`, unchanged), and the `PROMPT.md` agent text as today | Listed in the menu; on the join page it says "Enter from the challenge page" with a link, no generated prompt |
| Research | Today's research page body in the new shell | As in-place |

So cb still cuts steps from `SUBMITTING.md` for in-place challenges. For patch
mode the Enter section is generated, and `SUBMITTING.md` is a document for
humans.

### Entry tooling (builder)

**`cb score <slug>` with no flags in patch mode** scores `work/<slug>/`. It
builds the patch in memory, exactly as `cb patch` would, and scores it as
`--patch` does. It writes `score.json` and prints a one-line summary. Today this
form refuses ("give --patch, --id, --baseline or --submission",
`pipeline.rs:485`); the other forms are unchanged. This is the participant's
main loop, and the prompt, the brief and `join.sh` all point to it.

**`cb submit <slug> --summary <text> [--model M] [--harness H] [--id ID] [--no-pr]`:**
1. Pick the id.
   - It must pass the existing id rule and start with `gh api user`'s login in
     lower case.
   - Without `--id`, it is the current branch. If that branch already holds a
     committed submission, cb refuses and says "this id is used; pass
     `--id <login>-<new-name>` for a new attempt".
   - **A new attempt:** when `--id` differs from the current branch, cb fetches
     upstream `main` (the repository from `site.toml` `repo`) and creates the
     branch `<id>` from it. `work/` is git-ignored, so the edits carry over.
   - Before committing, cb checks that the branch adds exactly one file
     compared with upstream `main`, the gate's rule 1. It refuses with the list
     otherwise.
   - A retry after a refusal reuses the same id and branch: push again, as
     today.
2. Run `cb patch`. If `challenges/<slug>/submissions/<id>.patch` already exists
   and is uncommitted, it is replaced; a committed one is refused, since the id
   is used.
3. Run `cb score` on that patch. Stop with `score.json`'s `reason` unless the
   status is `valid`.
4. Commit only that file (`<slug>: <id>`).
5. `git push -u origin <id>`.
6. `gh pr create --fill --base main`.
7. Each step prints one line. A failure says what to run next, for example when
   it stopped after the commit.
8. `--no-pr` stops after scoring, for agents iterating.

Tests sit alongside `tests/patch_flow.rs`, with `git` and `gh` faked through
`PATH`.

**`cb work`** is unchanged. **`scripts/join.sh <slug> [short-name]`** ships
**only in `cardano-pq-challenges`**: the builder has no repository template, and
creating one is out of scope. `scripts/get-cb.sh` already lives only there.
`join.sh` does the following:
1. Checks for git, `gh` (signed in), a git identity and rustup (a warning
   only).
2. Runs `scripts/get-cb.sh`.
3. Writes `.cb/env` so a new shell can `source` it.
4. Derives `<login>-<short-name>`, with a dated default.
5. Switches to that branch.
6. Runs `cb work <slug>` **only if `work/<slug>/` doesn't exist yet**. An
   existing `work/` is kept and never wiped, and `join.sh` says so.
7. Prints next steps. New attempts afterwards go through
   `cb submit --id <new id>`, not through `join.sh` again.

It is POSIX-safe under `set -euo pipefail` and checked with shellcheck in CI.

The kits' scaffolded `PROMPT.md` and `SUBMITTING.md` (`kits/uplc`, `kits/rust`)
are **not** reshaped in this work. New challenges keep today's shape until a
later change.

**Agent briefs (`agent.md`, `<slug>/agent.md`, `brief.rs`).** These are
rewritten to the new patch-mode flow: the generated prompt's steps, `cb score`,
and `cb submit`. That removes the `ID=yourlogin-short-name` paste block and the
`cb patch` chain, so an agent reading `agent.md` sees the same flow as the page.
In-place and research briefs keep today's content. `brief.rs`'s trust rules
(its module header) still hold, and its tests are updated.

### Participant docs (`cardano-pq-challenges`; files stay separate)

| File | Change |
|---|---|
| `README.md` | Rewritten to about one screen: what, why, the challenge table, "Bring your agent" prompt, by-hand block, the six-step flow, links. Pipeline detail moves to `SCORING.md`. |
| `AGENT.md` (new) | Conduct for any coding agent, all challenges. |
| `scripts/join.sh` (new) | As above. |
| `challenges/aiken-lms/PROMPT.md` | Becomes the one-page brief (spike `BRIEF.md` draft). |
| `challenges/aiken-lms/SUBMITTING.md` | Shortened to the by-hand path with `join.sh`, `cb score`, `cb submit`, and "what the judge refuses". cb no longer cuts steps from it for the page (the Enter section is generated). Builder: confirm nothing else reads it. |
| `challenges/aiken-lms/RULES.md` (new) | Ids, limits, refusals, records, conduct. |
| `challenges/aiken-lms/SCORING.md` (new) | Fee, workload, bar, PR → record table, verdicts, not ranked. |
| `challenges/aiken-lms/SAFETY.md` (new) | Plain-language front of `THREAT_MODEL.md`, without front-running. |
| `challenges/aiken-lms/context.toml` | New fields above, filled from the spike's copy. |
| `challenges/aiken-lms/README.md`, `THREAT_MODEL.md` | Unchanged (reviewer contract). |
| `site.toml` | Optional `headline` and `wordmark`. |
| `site.toml` | Also `join = "scripts/join.sh"`. |
| `scripts/test/docs.test.sh` | Rewritten with the docs. Today it requires README, `SUBMITTING.md` and `PROMPT.md` to share their command blocks byte for byte, and requires the `ID=` guard line. The new test checks the shared `join.sh` / `cb score` / `cb submit` lines instead. |
| `cb.pin` | Bumped to the new release. |

Work from `origin/main` of `cardano-pq-challenges`. Its `aiken-lms` is open with
a record and has a `results.jsonl`; a stale local checkout may still show
`draft`.

Doc changes that need nothing from cb (README, AGENT.md, RULES, SCORING, SAFETY)
can land before the release. Mentions of `join.sh` and `cb submit` must wait for
the release, or say "coming".

### Release and rollout

1. Builder: art, content fields, the restyle and new pages, the trimmed challenge
   page, `cb score` (default to `work/`), `cb submit`, the agent briefs,
   `docs/site.md`, `docs/pipeline.md` (score and submit), tests. One PR or a short stack, then the `cb-v0.3.0` release.
2. Preview: `cb feed` against `cardano-pq-challenges` and the builder's own
   challenges (both modes plus research); screenshots in light, dark, mobile,
   no-JS and reduced motion.
3. `cardano-pq-challenges`: context and docs PR, `join.sh`, `site.toml` `join`, `cb.pin` bump to
   0.3.0, then CI and the rehearsal suite (`scripts/rehearsal`, malicious-PR
   cases), then merge. The Site workflow republishes.

## Decided by Ryan

- Website look with light terminal accents, not a heavy terminal UI; no live
  bar at the top; plain-language headlines on challenge pages.
- Agent-first, with a prompt per challenge.
- Cost in ada as the headline number; `fee_ratio` stays the official score.
- A crown for the record holder.
- Front-running is not mentioned on the site.
- "Challenges" in the header lists open challenges.
- "How it's scored" and "Why it's safe" form one page, but the repository docs
  stay as separate files.
- Evolve cb's site; trim the challenge page hard; ship `cb submit` and `join.sh`
  in the same release.

## Calls made by Claude (open to correction)

- Published copy and numbers go in `context.toml`, not `challenge.toml`. This
  keeps judge configuration and published prose apart.
- `PROMPT.md` keeps its name; the copyable prompt is generated, with an override
  available.
- The cost per check comes from a declared baseline cost divided by the score,
  not from a new judge metric. This avoids touching a live judge.
- The menu is `<details>`-based, so it needs no JS.
- Submission pages are removed (trim); records link to the PR and the raw patch.
- `cb work` is unchanged; branching happens in `join.sh`.
- `cb score <slug>` with no flags scores `work/<slug>/` in patch mode.
- `cb submit --id <new>` starts a new attempt on a fresh branch from upstream
  `main` and checks the one-file rule before committing. `join.sh` never wipes
  `work/`.
- The new entry flow is patch-mode only and switched on by `site.toml` `join`.
  In-place and research challenges keep today's Enter content in the new shell.
- `join.sh` ships only in `cardano-pq-challenges`. There is no builder repository
  template, and the kits' `PROMPT.md` and `SUBMITTING.md` are not reshaped now.
- Patch-mode `agent.md` briefs are rewritten to the new flow.
- Removing submission pages drops the `page` fields from `challenges.json`
  entries (a schema change noted in `docs/site.md`).
- The spike is kept next to the design as a reference, and v6 is the target.

## Left to the builder

- Exact module split, CSS class names and token names.
- Chart details within the visual brief.
- Redirect stubs or a 404 for removed submission URLs.
- Whether the ₳ chart is a second axis or an enhanced toggle.
- How `cb feed` warns about a bad content field.
- The shellcheck setup.
- Fixture updates.
