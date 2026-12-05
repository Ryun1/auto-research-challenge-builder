# Status site rebuild (design)

Written 2026-12-05 for the request "radically improve the site; look at
provably.fast" and its goal, "a full participant-ready site" for
`Ryun1/cardano-pq-challenges` (first `aiken-lms`, #122). The same `cb feed` output
must keep serving the builder's own challenges (`ledger-cbor` in place,
`coin-select` research). Lines marked **(call)** are listed at the end.

## What is wrong today

The site is one page drawn by 66 KB of JavaScript. Fetched without JS, as a
tool or a visitor's agent sees it, the live site reads as only its title. It
has one URL, so a PR comment has no submission page to link to. The run
metrics, seeds, notes and lineage are recorded but not shown. There is no hub,
so upcoming challenges can't be listed, and closed ones are hidden. Its title,
links and colour are hard-coded for the builder.

From provably.fast, structure only: the goal stated as a number with its
baseline; one copyable line for your agent; failed work kept in the open and
credited by name; a scoring page that says what is checked, what is held out
and what is not audited; short, exact copy. Not taken: its name, look, points,
medals, crowns, sign-in or subdomains.

## Who lands here, and what they need in ten seconds

| Visitor | First ten seconds | Where it is |
|---|---|---|
| Deciding whether to try | what the problem is, why it matters, the number to beat, that strangers can enter | hub row; challenge page top |
| Pointing an agent at it | one copyable prompt, and a URL an agent can read | "Enter" box at the top of the challenge page; `<slug>/agent.md` |
| An agent | static HTML with the numbers in text; a markdown brief; stable JSON | every page; `agent.md`; `challenges.json`, `feeds/` |
| Returning participant | did my PR verify, did it land, was it decided, did it take the record | submission page (linked from the PR comment by id); the attempts table filtered by author |
| Sceptic | how a number is made, what is checked and what is not, the raw diff, the seeds | "How it is judged" on the challenge page; runs and raw patch on the submission page |

## Pages

All paths are relative to the site root. Links always name the file
(`aiken-lms/index.html`), so the site works on GitHub Pages under a sub-path and
from `file://` **(call)**.

**Hub, `index.html`.** The site title and intro from `site.toml`. "How entering
works" is a numbered sequence, because it is one: for patch mode, fork, `cb work`,
edit, `cb patch`, open a PR, scored and commented, landed, decided on main; for
an in-place-only site, the builder's branch flow. Then the challenges in three
groups. *Open*: one wide row each, not cards, with the title and its one-line
summary on the left, and on the right the record (a large number in the metric's
words), "next record needs ≥ X", the holder, the attempt and author counts and
the last activity. *Upcoming*: title, one line, "Not open yet" with the
`when` text, and the issue link if any. *Closed*: the final record. Then
"Recent activity": the 15 newest entries across challenges (when, challenge,
who, submission, outcome, value). The footer has the data links
(`challenges.json`, each feed, `agent.md`), the repo link and the build time.
An old `index.html#<slug>` link is sent on to `<slug>/index.html` by script.

**Challenge page, `<slug>/index.html`.**
1. Breadcrumb, title, one line (`context.one_line`, else README summary), state.
2. *The bar.* "To set a record: fee ratio ≥ 1.3553". Below it the record
   1.3418, its holder `alice` with id `alice-unrolled`, when, and "+34.18% on the
   baseline 1.0000". The minimum step is "1% past the record". A ruler under
   the number places the baseline, every past record and the bar on one scale.
   Beside it, the *Enter* box: three commands and "Copy agent prompt". A
   pending challenge says "The bar is set by the first run on main"; a closed
   one, "Closed. Final record …".
3. *Progress.* A step chart of the record over time, every other scored attempt
   as a hollow dot, and failed attempts as ticks in a strip under the axis,
   labelled "failed checks". It is static SVG with a text summary, and the
   history table is its text equivalent.
4. *Leaderboard.* The records, best first: rank, value, change on the baseline,
   who, submission, model, harness, date.
5. *Measured with it.* The challenge's labelled metrics (`[[metrics]]`, below)
   for the baseline and the record side by side, with the change and the
   direction that counts as better. Booleans read "yes"/"no". Without labels,
   a collapsed "All measured values" lists the record's raw numeric metrics.
6. *Enter, step by step.* Each command in a copyable block. Patch mode: fork
   and clone (from `site.repo`); the `site.setup` lines (e.g.
   `scripts/get-cb.sh`); `cb work <slug>`; edit `work/<slug>/`;
   `cb patch <slug> --id <login>-<name> --summary "…"`;
   `cb score <slug> --patch challenges/<slug>/submissions/<id>.patch`; commit
   only that file, push, open a PR. In-place and research: the steps from
   `SUBMITTING.md`, as today. Then the agent prompt (`PROMPT.md`, as written) with
   Copy, the one-liner "Read <base>/<slug>/agent.md and follow it", and the
   limits: editable paths, `max_patch_bytes`, `max_tree_bytes`, one patch file
   per PR, the id rule, patches apply to the frozen baseline, `Builds-on` is
   declared and never checked.
7. *Attempts.* Every entry except the baseline, newest first, failures
   included: when, who, submission (linked to its page), stage in words,
   outcome (word plus glyph), value, public reason category. Client-side
   filters by outcome and author narrow the rows; without JS every row shows.
8. *Lineage* (patch mode). A tree from `baseline` along `Builds-on`. Each
   node is the submission id, its author, its outcome and value. A declared
   parent that never landed shows as text under "builds on an unknown
   submission".
9. *How it is judged.* For patch mode, the pipeline as six numbered steps (gate,
   claim score, land on verify, two runs on main with fresh seeds, record if
   both clear the bar, rejected patches removed). Then the gate rules in one
   list, the statistic and pairing (from the feed's `bar`), the runner, and
   salted inputs. Then "What this does not check", from the `THREAT_MODEL.md`
   section bullets and `context.cautions`, with a link to the full file.
10. *Why it matters* (`context.toml`: stakes, flow, calls, levers, sources) and
    *Reference points* (`[[targets]]`), as today but static.
11. *Data*: this challenge's feed, `agent.md`, `challenges.json`.

**Submission page, `<slug>/s/<key>.html`.** The key is the submission id in
patch mode and the 40-hex commit for an in-place attempt. Research
submissions keep their in-page panel (below). Contents, top to bottom:
- the summary as the heading, then the id and the outcome;
- facts: author (a GitHub profile link if the login is valid), PR (link),
  landed commit (link), model, harness, first and last activity;
- builds on (a link if landed) and built on by (links);
- the verdict in a sentence, for example "Record: both runs on main cleared
  1.2124", "Rejected on main: verify failed. Its patch was removed", or
  "Landed, waiting for the two runs on main";
- one table per entry (the PR claim, each decision, each infra retry): stage,
  time, value, seed, sandboxed, paired ratio, every labelled metric;
- the notes, then the diff, rendered with a per-file list and +/− counts,
  plus a link to the raw `.patch`. A patch that never landed shows "Not on main:
  only the summary is public".

**Research challenges** (`coin-select`) get the new shell, a static header
(title, summary, axes, accepted count), the static Enter, context and
attempt-count sections, and today's JavaScript map, tree and submission panel,
moved into `research.js` and loaded only there. No static per-submission
pages for research in this round **(call)**.

**Agent briefs.** `<slug>/agent.md`: plain markdown with the title, one line,
the bar and record as numbers, the commands, the limits, absolute links to the
page and feed (from `--base-url`), then `PROMPT.md` verbatim. It carries no
text a submission wrote, only numbers and ids or logins that pass their
regexes, so another participant cannot put instructions in front of your agent
**(call)**. The root `agent.md` lists the open challenges and their briefs.

**`404.html`**: one line and a link home. It is the only page with absolute
links (from `--base-url`), because Pages serves it at any depth.

## Upcoming challenges and site identity: `site.toml`

One optional file at the repo root (`<root>/../site.toml`), read by `cb feed`
and owned by the site **(call)**. Upcoming challenges live here, not in
`challenge.toml`, because a draft directory may not exist yet and drafts stay
unpublished. A missing file gives defaults. A broken one prints a warning and
gives defaults, never a failed build, because Comment and Promote run
`cb feed` before they commit.

```toml
[site]
title       = "Cardano post-quantum challenges"     # ≤ 80; default "Auto-research challenges"
intro       = "…"                                   # ≤ 600, plain text; default ""
repo        = "Ryun1/cardano-pq-challenges"         # owner/name; default none (no repo links)
public_repo = true          # false: never link into the repo (the builder is private)
accent      = "#5b3fd1"     # #rrggbb, ≥ 4.5:1 on the light paper; else default + warning
accent_dark = "#b4a6ff"     # ≥ 4.5:1 on the dark paper
setup       = ["scripts/get-cb.sh"]   # ≤ 4 commands shown before `cb work`, each ≤ 120 chars

[[upcoming]]                # ≤ 8
slug     = "plutus-slh-dsa" # [a-z0-9-]; ignored with a warning once that slug is open
title    = "SLH-DSA-SHA2-128s verification in Plutus V3"
one_line = "Verify a stateless post-quantum signature on mainnet today, using only sha2_256."
when     = "After aiken-lms"                         # optional
link     = "https://github.com/…/issues/121"         # optional, https://github.com/ only
```

The builder gets its own `site.toml`: the title, `repo` and `public_repo = false`.

**Extra metrics.** `context.toml` gains an optional `[[metrics]]` list:
`key` (`[a-z][a-z0-9_]{0,39}`), `label`, `unit`, `better`
(`"higher"`/`"lower"`/`""`) and `note`, with at most 12 entries. The
challenge's maintainer owns it, beside the rest of its public context. For
`aiken-lms`: `fee_ratio`, `script_bytes`, `cpu_mean`, `mem_mean`, `cpu_max`,
`mem_max`, the mean fee per signature, `fits_tx` and `fidelity_wrapper_fee`.

## What the JSON newly carries (additions only)

`feeds/<slug>.json` is unchanged. `challenges.json` keeps
`site_schema_version: 1` and every existing key, and gains the following:
- top level: `site` (title, intro, repo when public, accent) and `upcoming`
  (as in `site.toml`), plus `activity` (the hub's 15 rows);
- per challenge: `page`; `agent`; `threat_model` (sections of title and items,
  plain text, capped); `context.metrics`; closed challenges, now listed;
- per attempt: `runs` (seed if all digits, value, status, sandboxed, paired
  ratio, host, and `metrics` filtered to allowed keys with finite numbers,
  booleans and short `[a-z0-9_.-]` words); `page` when it has one;
- patch mode, `patches`: one object per submission id (by, model, harness,
  summary, builds_on, built_on_by, pr, landed, verdict, value, first and last
  `at`, attempt indexes, page, diff).

`verify_detail` stays unpublished: it is verifier stdout, which can quote
candidate output, and only reason categories are public today **(call)**.

## Untrusted text

Strings from a submission are the login, id, summary, model, harness,
builds_on, notes, diff, reason and the titles in `state.json`. All HTML
comes from one Rust module with two kinds of value: escaped text, and markup
built only by its own functions. There is no other way to put a string on a
page.

| Surface | Rule |
|---|---|
| Header fields, login, reason | invisible characters stripped (`patch::strip_invisible`), escaped, wrapped in `<bdi>`; CSS `overflow-wrap: anywhere` breaks long tokens |
| Notes, diff | escaped inside `<pre>`; every invisible character shown as a visible `U+202E` mark, not dropped, so a reviewer sees it; lines over 1,000 characters cut, more than 4,000 lines cut, with the raw `.patch` linked |
| URLs | built only by cb from validated parts: `https://github.com/<repo>/pull/<n>` (n an integer), `…/commit/<40 hex>`, `https://github.com/<login>` (`[A-Za-z0-9-]{1,39}`), `site.toml` links (`https://github.com/` prefix). Internal links use ids that pass `patch::is_id` or a 40-hex commit. Anything else is text, never `href` |
| Embedded JSON (research page only) | as today: `<`, `>`, `&` escaped |
| JavaScript | `textContent`/`setAttribute` only; URLs via `safeGithubUrl` |
| `agent.md` | no submission text at all |

## Visual direction

The subject is measurement: signatures checked by hashing, cost in CPU and
memory units, a record that moves only when two runs agree. The look is a
calibrated instrument, not a marketing page or a newspaper. The two signature
elements are *the ruler*, the bar to beat set on a scale, and *the chain*,
the lineage drawn as linked nodes on a rail. Everything else stays quiet.

- **Type.** One web font: the Instrument Sans already embedded (57 KB,
  variable weight 400–700 and width 75–100, OFL). No new font files: every
  byte ships in `cb`. The width axis does the work. Numbers that matter are
  set condensed (width 75), weight 650, with tabular figures. Prose is width
  100, 16 px with 1.55 leading, at most 68 characters a line. The scale steps
  by 1.25: 13, 16, 20, 25, 31, 39, then 61 px for the bar's number (40 px on a
  phone). Code, commands and diffs use the system monospace stack
  (`ui-monospace, "SF Mono", Menlo, Consolas, monospace`), and only those, not
  small labels. Sentence case everywhere, with no tracked capitals and no
  eyebrow labels.
- **Colour.** Light: paper `#F5F6F8`, surface `#FFFFFF`, ink `#18202A`, muted
  `#556070`, rule `#D5DAE1`. Dark: paper `#161A21`, surface `#1D222B`, ink
  `#E6E9EE`, muted `#A2AAB6`, rule `#2E3541`. The accent comes from
  `site.toml`. The builder default is `#0F6B7A`/`#5CC3D1`; the pq repo's is
  violet `#5B3FD1`/`#B4A6FF`. It marks the record, the bar and links. Outcomes
  have fixed colours: pass `#1E7344`/`#5CC48A`, fail `#B42318`/`#FF8B7E`,
  waiting `#8A5300`/`#E0B15A`. Each pairs with a glyph and a word (▲ record,
  ● valid, ✕ failed, ◌ waiting, ! run failed). Colour is never the only signal.
  A test holds every text pair at ≥ 4.5:1.
- **Space and layout.** An 8 px base. Left-aligned, with one 68-character
  column for prose and tables up to 1,120 px. Sections are separated by
  space and a 1 px rule: no card grid and no shadows. A 4 px radius appears
  only on buttons and code blocks.
- **Charts.** Static SVG, drawn in Rust in two sizes (720×260 and 360×240) and
  swapped by CSS, so the axis labels stay 12 px on a phone. The record is a
  2 px accent step line. Other attempts are 1.5 px hollow muted circles, and
  failures are ticks in a strip under the axis. The bar is a dashed accent
  line labelled at its right end. Labels sit on the data; there are no
  legend boxes and no gridline clutter (three or four horizontal guides).
  Each point has an SVG `<title>`. The only motion is the record line
  drawing once on load, and it is off under `prefers-reduced-motion`.
- **Code and diffs.** Commands are in a surface-coloured block with a Copy
  button that appears only with JS. Diff lines have a 3 px left bar and a
  faint tint (add or delete), so the bar, not the hue alone, carries the
  signal. File headers are sticky inside the viewer, and long lines scroll
  sideways inside the block, never the page.
- **Phone (< 720 px).** One column. The Enter box comes after the bar. Tables
  become stacked rows with labels (today's `data-label` pattern), and the
  attempts filters wrap.
- **Weight.** CSS ≤ 24 KB, `enhance.js` + `lib.js` ≤ 16 KB, `research.js`
  ≤ 34 KB. These caps are tested. A challenge page with 20 attempts is under
  150 KB of HTML.

## Hard constraints

- Fully static output that works on GitHub Pages under a sub-path; no build step other than `cb feed`.
- No network requests to third parties (no CDNs, web fonts, analytics or trackers); everything is embedded in the `cb` binary, so weigh every byte.
- Works without JavaScript for the essential content where practical, and degrades readably where not.
- Accessible: keyboard, contrast, reduced motion, colour not the only signal.
- Every value that originates in a submission (login, id, summary, model, harness, notes, diff text, error text) is untrusted and is only ever inserted as text, never as HTML, and never into a URL except through a strict allowlist.
- The machine-readable feeds (`feeds/<slug>.json`, `challenges.json`) stay stable for existing consumers, with additions only.
- `cb` gains no new crate dependencies (it has libc, clap, serde, serde_json, toml).

Without JS, everything works except: the copy buttons, which are hidden while
the text stays selectable; the filters, where all rows show; relative times,
where absolute UTC shows; the theme toggle, where the system scheme applies;
open PRs from `state.json`; and the research map, where a static submissions
table stands in.

## Deliberately out

Accounts, sign-in, points, medals and crowns; comments; anything server-side;
search beyond the attempts filters; per-person pages (the author filter is the
person view, and links to it are `#attempts?by=<login>`); RSS; images of
patches; per-submission pages for research.

## Approaches

| | Shape | Against the constraints |
|---|---|---|
| A | keep one client-rendered app over JSON, redesigned | smallest change; still blank without JS and to agents; no linkable submissions; escaping spread over 1,300 lines of JS that no test runner covers |
| **B (chosen)** | Rust renders every page as static HTML; small scripts enhance it | readable by people, agents and `curl`; one escaping module tested in Rust where the site's tests already live; per-submission URLs; costs porting the chart and formatting from JS to Rust |
| C | static shells per page, each filled by JS from its JSON | linkable pages, but the content is still missing without JS, and every page is still untestable without a JS runner |

B, because both of the brief's two hardest audiences (an agent reading the page, a sceptic)
need the content in the HTML, and because the untrusted-text rule is easiest to
keep when one tested Rust function is the only way text reaches markup. The
research map stays in JS (it needs pointer interaction), moved, not rewritten.

## Calls made here

1. Static pages rendered in Rust; the single-page app is retired except the research map.
2. Links name `index.html`, so `file://` previews work, at the cost of uglier URLs.
3. `site.toml` at the repo root holds identity and upcoming challenges; `challenge.toml` is untouched.
4. A broken `site.toml` warns and falls back; it never fails `cb feed`.
5. Extra-metric labels live in `context.toml` `[[metrics]]`, not `challenge.toml` or `site.toml`.
6. Closed challenges are now listed; drafts stay unpublished.
7. In-place attempts get submission pages keyed by commit; research submissions do not (yet).
8. `verify_detail` and full failure text stay off the site; only reason categories are shown.
9. Seeds and per-run metrics become public.
10. `agent.md` briefs carry no submission-written text.
11. Invisible characters are stripped from header fields but shown as marks in notes and diffs.
12. The only web font remains the embedded Instrument Sans; no new font bytes.
13. Accent colours are configurable per site and rejected below 4.5:1 contrast.
14. No per-person pages; the author filter on each challenge stands in.
15. The builder's site sets `public_repo = false`, so it links to no PRs or commits in its private repo.
16. JavaScript logic is tested with `node --test` when `node` is on the machine, required in CI.
