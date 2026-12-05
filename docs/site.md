# The status site

`cb feed` writes the machine-readable feeds and a static status site beside
them: a hub, one page per challenge and one page per submission. The output is
plain files. It needs no build step other than `cb feed`, no server code and
nothing from another origin, and it works when served from a sub-path such as
`https://<owner>.github.io/<repo>/`.

This document is for two readers: a maintainer who runs a challenge
repository, and a contributor to `cb`. The code lives in
`crates/cb/src/pages.rs` and `crates/cb/src/pages/`; the scripts and the style
sheet in `crates/cb/assets/site/`.

## What `cb feed` writes

```sh
cb feed --root challenges --out <dir> --base-url <url> --at <UTC time>
```

`--root` defaults to `challenges` and `--out` to `target/public`. `--base-url`
is where `<dir>` is served. It must be an `http://` or `https://` URL with a
host, and no credentials, query, fragment, whitespace, invisible or control
characters, `"`, `<`, `>`, `\` or backtick; `cb feed` fails before writing
anything when it is not. It also refuses, before writing anything, an `--out`
that is `--root`, lies inside it, or contains it (the repository root among
them): the build deletes and rewrites directories under `--out`. `--at` is the
time the site says it was generated.
Rendering reads no clock, so the same repository and `--at` give the same
files.

For the test fixture (one patch-mode challenge, `aiken-lms`), the output is:

```
<out>/
  index.html                     the hub
  404.html                       the page for a missing path
  agent.md                       the brief for coding agents: every challenge
  challenges.json                the data the pages are rendered from
  state.json                     a placeholder (see below)
  assets/
    style.css                    the whole visual system
    accent.css                   the accent colours from site.toml
    lib.js                       pure functions, the global CB
    enhance.js                   every page's enhancements
    research.js                  a research challenge's map, tree and panel
    instrument-sans.woff2        the one font
  feeds/
    aiken-lms.json               the challenge's feed
  aiken-lms/
    index.html                   the challenge page
    agent.md                     the challenge's brief
    s/
      alice-unrolled.html        one page per submission
      bob-constant.html
      ...
  diffs/
    aiken-lms/
      alice-unrolled.patch       the raw patch of each submission that has one
      ...
```

The rules behind that tree:

- **Feeds.** `feeds/<slug>.json` is written for every directory under `--root`
  that has a `results.jsonl`, drafts included.
- **Listed challenges.** Only `open` and `closed` challenges are listed on the
  site. A `draft` is not listed and gets no page.
- **A challenge that fails to load fails the build.** A `results.jsonl` line
  that does not parse fails `cb feed` while it writes the feeds, before any
  page. Any other challenge whose site entry fails to load (a `challenge.toml`
  that does not parse, say) gets nothing written for it and one line on stderr
  (`site: skipping <slug>: …`); the rest of the site is written, and then
  `cb feed` exits non-zero. So does a build in which `git hash-object` fails on
  a landed patch file that is there (git missing, or refusing the repository):
  without it every landed patch would read "Not on main", so the build fails,
  with one line on stderr however many files it hit. The Site workflow stops at
  a failed `cb feed`, before it pushes anything, so the published site keeps
  the challenge, and also stops updating: until the challenge loads again,
  no challenge's pages change, however many results land.
- **Dropped attributes.** An attribute whose value fails its rule is left out
  of the page (see "Security model of the pages"), and the build prints
  `site: warning: <n> attribute(s) left out …` on stderr. The pages stay safe,
  but may mean something else (a `hidden` left out shows a control).
- **Challenge pages.** A listed challenge gets `<slug>/index.html` and
  `<slug>/agent.md` when its slug is page-safe (it passes
  `challenge::is_slug`) and is not `assets`, `feeds` or `diffs`. Otherwise it
  stays in `challenges.json` with no page, and stderr says why.
- **Submission pages.** `<slug>/s/<key>.html`. In patch mode the key is the
  submission id (lower-case letters, digits and hyphens, 3 to 63 characters,
  never `baseline`). In place it is the full 40-character commit. The
  baseline has no page. A research challenge has no submission pages: its page
  draws each submission in a panel.
- **Diffs.** `diffs/<slug>/<key>.patch`.
  - In place: the change a promoted or record-claiming commit made to the
    editable paths, from the git history the site is built in. A commit that is
    not in that history gets no diff. A record claim at the pull request
    (`valid_claim_better`) is the PR's head commit, which may never land: the
    Site workflow fetches every pull request's head from GitHub before
    building, so in place the site re-hosts the changes of pull requests that
    never landed (see "What is public").
  - Patch mode: only the submission's patch file as it is in the tree being
    built, `submissions/<id>.patch` (UTF-8), and only for an entry whose
    recorded `patch_sha` is that file's git blob id (an entry that records none
    takes the file of that id: see "What is public"). Nothing is read from
    git's object store: a patch that never
    landed, or that landed and was later removed (a rejected patch is deleted
    from `main`), has no diff file, no `diff` path in `challenges.json` and no
    diff on its page, even when its blob is still in the repository. Its
    summary, verdict and values stay public.
  - Research: for a `builds-on` submission, the change from its parent's
    directory to its own.
  - A text over 512 KiB is cut after the last whole line within that size, and
    ends with the line `[diff cut at 512 KiB of <n> KiB]`.
- **`state.json`.** `cb feed` writes a placeholder
  (`{"generated_at": null, "pulls": []}`) only when none exists. The Site
  workflow overwrites it with the time and the repository's open pull requests
  (`gh api`, at deploy time; see "What is public" for the fields). The
  challenge page's open pull-request list reads it, and only when `public_repo`
  is true; nothing else does.

Each build rewrites `diffs/` whole and each listed or upcoming challenge's
directory whole, so a page or diff whose row left the results goes too. It also
deletes `assets/app.js`, the script of the old single-page site.

`challenges.json` holds `site_schema_version` (1), `generated_at`, `site` (the
title, intro, accents and, only when `public_repo` is true, `repo`),
`upcoming`, `activity` (the hub's 15 most recent attempts) and `challenges`.
Changes to it and to the feeds are additions only.

## `site.toml`

`site.toml` sets the site's identity. `cb feed` reads it from the directory
above `--root`: the repository root, with the default `--root challenges` run
from that root (as the Site workflow does).

The file is optional. It is written by the maintainer, but its values end up in
page markup and CSS, so it is parsed strictly:

- **Missing:** the default identity, with no message.
- **Unreadable, not TOML, an unknown key, or any value that breaks a rule:**
  each problem goes to stderr as `site.toml: <problem>` and the site uses the
  default identity, whole. One bad value does not keep the rest. `cb feed` never
  fails because of `site.toml`.

Lengths are counted in characters.

| Key | Rule | Default |
|---|---|---|
| `[site]` | Required table. | |
| `title` | Required; not blank; at most 80 characters. | `Auto-research challenges` (the whole file missing or refused) |
| `intro` | At most 600 characters. | none |
| `repo` | `owner/name` on GitHub: owner 1 to 39 of `A-Z a-z 0-9 -`, name 1 to 100 of `A-Z a-z 0-9 . _ -`. | none |
| `public_repo` | `true` or `false`. | `true` |
| `accent` | `#rrggbb` (either case; stored lower-case), at least 4.5:1 against the light paper `#F5F6F8` and the light surface `#FFFFFF`. | `#0f6b7a` |
| `accent_dark` | `#rrggbb`, at least 4.5:1 against the dark paper `#161A21` and the dark surface `#1D222B`. | `#5cc3d1` |
| `setup` | At most 4 lines, each not blank, at most 120 characters, no control characters, and no `#`, `<` or `>` (each line is pasted into a shell). | none |
| `headline` | Not blank; at most 120 characters; no control, bidi or zero-width character. | the hub's default headline |
| `wordmark` | Not blank; at most 4 lines of at most 60 columns, of printable ASCII, box drawing (U+2500–U+257F) and blocks (U+2580–U+259F). | the default wordmark |
| `join` | A relative path `scripts/<name>.sh`, the name of `a-z 0-9 _ -`. | none: the setup lines and `cb work` |
| `[[upcoming]]` | At most 8 entries. | none |
| `[[upcoming]]` `slug` | Required: lower-case letters, digits and `-`, 3 to 63 characters, starting with a letter or digit. | |
| `[[upcoming]]` `title` | Required; not blank; at most 120 characters. | |
| `[[upcoming]]` `one_line` | Required; not blank; at most 200 characters. | |
| `[[upcoming]]` `when` | Free text such as `After aiken-lms`; at most 80 characters. | empty: the hub says only `Not open yet.` |
| `[[upcoming]]` `link` | A `https://github.com/` URL of at most 200 characters with no whitespace, control or invisible character and none of `" < > \`. | no link |

What each key does:

- `title`: the header of every page, the end of every `<title>`
  (`<page>: <title>`; the hub's is the title alone), the hub's heading and the
  heading of `agent.md`.
- `intro`: the paragraph under the hub's heading, the
  `<meta name="description">` of every page that has no summary of its own (the
  hub, `404.html`, a challenge without a README summary), and the second
  paragraph of `agent.md`.
- `repo`: with `public_repo` true, the first line of a patch-mode challenge's
  Enter commands, on the page and in its brief
  (`gh repo fork <repo> --clone && cd <name>`). With `public_repo` false `cb`
  names the repository nowhere: there is no fork line, and the Enter box and the
  brief say "The repository is private: entry is by invitation, and invited
  participants get access to it." instead. Files the maintainer wrote
  (`PROMPT.md`, `SUBMITTING.md`, the README, `context.toml`, `site.toml`'s
  `setup` and links) are published as written: if they name the repository, so
  does the site.
- `public_repo`: with `repo` set and `public_repo` true, the pages link to the
  repository: the footer's Repository link, the "Open pull requests on GitHub"
  link, pull-request and commit links on submission pages, and the link to the
  full threat model. `challenges.json` then carries `site.repo` (`null` when
  `public_repo` is false), and the
  challenge page lists the open pull requests from `state.json`. Set it to
  `false` for a private repository: the pages then make no link into it, name
  it nowhere and list none of its pull requests.
- `accent`, `accent_dark`: the colour of the record, the bar and links, in the
  light and the dark scheme. They are written into `assets/accent.css` as three
  numbers each inside fixed CSS; no string from `site.toml` reaches a style
  sheet.
- `setup`: commands a participant runs after forking and before `cb work`, one
  per line, in a patch-mode challenge's Enter commands (page and brief).
- `headline`: the hub's headline, in place of the default.
- `wordmark`: the text art in the footer of every page, in place of the
  default. It is shown as text, hidden from screen readers.
- `join`: the repository's join script. With it, a patch-mode challenge's
  generated agent prompt and "By hand" commands run `<join> <slug>`; without
  it, they use the `setup` lines and `cb work`. `cb` does not check that the
  script exists.
- `[[upcoming]]`: the hub's Upcoming section, each with "Not open yet." and
  its `when`. The title is linked to `link` when it has one. An entry whose slug
  is already a listed challenge is dropped, with
  `site.toml: upcoming <slug> is already listed` on stderr.

### Two examples

The builder's own `site.toml`, at this repository's root, sets `title`,
`intro`, `repo`, and `public_repo = false`: the repository is private, so its
pages make no GitHub link into it, and it keeps the default accents.

The test fixture's file is `FIXTURE_SITE_TOML` in
`crates/cb/src/pages/fixture.rs`. It uses every key; with the owner left out,
it reads:

```toml
[site]
title = "Cardano post-quantum challenges"
intro = "Make post-quantum signature checks cheap enough to use on Cardano mainnet today. Anyone can enter from a fork; every attempt is scored in public."
repo = "<owner>/cardano-pq-challenges"
accent = "#5b3fd1"
accent_dark = "#b4a6ff"
setup = ["scripts/get-cb.sh", "export PATH=\"$PWD/bin:$PATH\""]

[[upcoming]]
slug = "plutus-slh-dsa"
title = "SLH-DSA-SHA2-128s verification in Plutus V3"
one_line = "Verify a stateless post-quantum signature on mainnet today, using only sha2_256."
when = "After aiken-lms"
link = "https://github.com/<owner>/<repo>/issues/<n>"

[[upcoming]]
slug = "zkposp-guest-cycles"
title = "Cheaper key-ownership proofs in OpenVM (CIP-0197)"
one_line = "Cut the zkVM execution cost of proving you own a Cardano key without revealing it."
when = "Later"
```

## `[[metrics]]` in `context.toml`

A run can carry extra measured values in its `metrics` object (script size,
CPU, memory, a yes/no). `[[metrics]]` in the challenge's `context.toml` names
them for the site.

| Key | Rule | Default |
|---|---|---|
| `key` | Required: the key in a run's `metrics`, `[a-z][a-z0-9_]{0,39}`, not used twice. | |
| `label` | Required; not blank; at most 200 characters. | |
| `unit` | At most 40 characters. | empty: unitless |
| `better` | `"higher"`, `"lower"`, or empty when neither is better. | empty |
| `note` | At most 1500 characters. Published in `challenges.json` with the rest of the context; no page shows it. | empty |

At most 12 entries. A broken entry makes the whole `context.toml` fail to load:
preflight fails on it, and the site leaves the challenge's context off its page
with `site: <slug>: no context section: …` on stderr.

With labels, the challenge page's Measured table has one row per entry, in the
order given: the label and unit, the value on the baseline and on the record
(the mean over that entry's runs; `yes`, `no` or `mixed` for a yes/no value), the
change, and which way is better. The change is signed so that `+` is better, and
only when `better` is `higher` or `lower`; any other metric shows `–`. A key no
run carries shows `–`. Without labels, the page shows the record's (else the
baseline's) first run's raw keys and values in a collapsed table, "All measured
values".

The `aiken-lms` fixture's table:

| `key` | `label` | `unit` | `better` |
|---|---|---|---|
| `fee_ratio` | Fee ratio vs the reference | `×` | `higher` |
| `fee_mean_lovelace` | Fee per signature (mean) | `lovelace` | `lower` |
| `script_bytes` | Script size | `bytes` | `lower` |
| `cpu_mean` | CPU per signature (mean) | `steps` | `lower` |
| `mem_mean` | Memory per signature (mean) | `units` | `lower` |
| `cpu_max` | CPU, worst signature | `steps` | `lower` |
| `mem_max` | Memory, worst signature | `units` | `lower` |
| `fits_tx` | Fits one transaction | | |
| `fidelity_wrapper_fee` | Fee inside the example validator | `lovelace` | `lower` |

**Warning.** `context.toml` refuses unknown keys. A `cb` built before
`[[metrics]]` support was added refuses a `context.toml` that has the table, so
preflight fails and that `cb`'s site drops the context section. Add the table
only once the `cb` your workflows install has this support.

## Display fields in `context.toml`

These optional keys give the redesigned pages their copy. A challenge without
them renders with the fallbacks in the table.

Unlike the rest of `context.toml`, a display field whose value breaks its rule
(a length, a count, a character, a number that is not finite and above 0, a
given but blank string) does not fail the file. It is left out, as if absent,
and `cb feed` prints one line for it,
`site: <slug>: <field…>: <problem>; <field> left out`. The rest of the
context, the other display fields included, is kept. A table such as `[cost]`
or `[[budget]]` is left out whole when any of its values breaks a rule.
Preflight does not warn about these.

A display field of the wrong shape still fails the whole file, as it does
today: an unknown key (in the file or in one of these tables), a required key
missing from a table (such as `[cost]` without `per`), or a value of the wrong
type (such as `baseline = "643118"`, `cases = -1` or `plain = "text"`).
Preflight fails on it, and the site leaves the challenge's context off its
page, as described under `[[metrics]]`.

Every string refuses control, bidi and zero-width characters (as `state.json`
values do). Only `diagram` and `agent_prompt` may hold line breaks. Lengths are
in characters. A string that is given must not be blank (only spaces or line
breaks): it would hide the fallback. A list item must not be blank.

| Key | Rule | Fallback |
|---|---|---|
| `name` | At most 60 characters. | the slug |
| `title` | At most 120 characters. | the challenge's title as the pages show it today |
| `headline` | At most 120 characters. | `one_line` |
| `params` | At most 60 characters, e.g. `RFC 8554 · SHA-256 · H10 · W4`. | none |
| `plain` | 1 to 4 paragraphs, each at most 600 characters. | none |
| `diagram` | At most 12 lines of at most 48 columns, of printable ASCII, box drawing (U+2500–U+257F) and blocks (U+2580–U+259F). | no diagram |
| `diagram_title` | At most 60 characters. | none |
| `diagram_caption` | At most 200 characters. | none |
| `rules` | At most 6 items, each at most 200 characters. | none |
| `agent_prompt` | At most 2000 characters; line breaks allowed. | the generated prompt |
| `judge_note` | At most 1500 characters. | none |
| `[cost]` | Turns the score into a cost per check. | no cost shown |
| `[cost]` `baseline` | Required: a finite number above 0, the baseline's cost per `per` in `unit`, as the README states it. | |
| `[cost]` `unit` | Required; not blank; at most 40 characters. `lovelace` is shown as ada. | |
| `[cost]` `per` | Required; not blank; at most 60 characters, e.g. `signature check`. | |
| `[[budget]]` | At most 8 entries: the bars of "Room left in a transaction". | no budget card |
| `[[budget]]` `key` | Required: a metric key, `[a-z][a-z0-9_]{0,39}`, not used twice. | |
| `[[budget]]` `label` | Required; not blank; at most 60 characters. | |
| `[[budget]]` `limit` | Required: a finite number above 0, in the metric's unit. | |
| `[scoring]` | How the score is worked out. | none |
| `[scoring]` `formula` | Required; not blank; at most 200 characters. | |
| `[scoring]` `explain` | At most 12 paragraphs, each at most 1500 characters. | none |
| `[[checks]]` | At most 8 entries: the test-group table. | none |
| `[[checks]]` `group` | Required; not blank; at most 200 characters. | |
| `[[checks]]` `cases` | Required: a whole number, 0 or more. | |
| `[[checks]]` `catches` | At most 200 characters. | empty |

The cost now is `baseline ÷` the record's score, since `fee_ratio` is the
baseline fee over the candidate fee. Because `baseline` is above 0 and
finite, it never shows as `inf` or `NaN`.

**Warning.** As with `[[metrics]]`, a `cb` built before these keys were added
refuses a `context.toml` that has any of them. Add them only once the `cb` your
workflows install has this support.

## The pages

### The hub

`index.html`: the title and intro, "How entering works", the open challenges
(each with its record or baseline and the bar), the upcoming ones from
`site.toml`, the closed ones, and the recent activity. The hub has no
breadcrumb: a trail of one item would only repeat its title.

With no record yet, a challenge's line says what the first record needs: "No
record yet: the first record needs ≥ 1.0100, 1% past the baseline." (without
the step when there is none; "No record yet." with no baseline either). The
challenge page says the same under its bar, and its step row reads "1% past the
baseline" until there is a record.

"How entering works" appears when a challenge is open or pending. It lists the
patch-mode steps when any of them is in patch mode, else the in-place steps
when any is in place. When the steps shown do not cover every open challenge
(a research challenge, or an in-place one beside a patch-mode one), it adds
"Each challenge page says how to enter it."; with no steps to show, that
sentence is all it says. The steps say "with fresh seeds" only when every open
challenge they describe salts its inputs (`judging.salted_inputs`); one with
fixed inputs drops it. With `public_repo` false the first step is not
"Fork the repository" but "Get access to the repository (it is private: entry
is by invitation)".

### The challenge page

`<slug>/index.html`, in this order: the bar to beat, with the ruler under it;
Enter (commands or the steps from `SUBMITTING.md`, the agent prompt from
`PROMPT.md`, the limits); Progress (the chart); the Leaderboard; Measured (its
column "Improvement" is the change from the baseline to the record, signed so
that better is `+`); then every attempt, the Lineage (patch mode), how it is
judged, "What is checked, and what is not", why it matters, reference points
and the data links. A closed challenge that never had a run on main says
"Closed without a result." where the bar would be. A research challenge's page
instead holds the map, tree and panel drawn by `research.js`, the submissions
(the accepted ones, then a "Not accepted" table of every other submission with
its outcome: failed checks, run failed, or valid and not yet accepted), the
rules at a glance, the taxonomy, Enter, why it matters, what is checked and
what is not, reference points and the data links.

In "How it is judged", the Pairing row is the pipeline's rule, not the
maintainer's text: "A record needs two independent runs on main with fresh
seeds, and both must clear the bar. If one clears it and the other does not,
the decision is recorded as a failed run and sets no record." (without "with
fresh seeds" when the inputs are fixed).

#### The Enter commands

Patch mode. The commands come in two blocks, each with its own Copy button:
"Set up" and "After editing". Every line pastes into bash and into macOS's
default interactive zsh as it is: nothing a Copy button copies holds a `#`
(an interactive zsh does not read it as a comment, so a trailing comment would
leave `$ID` empty), a `<` or a `>` (redirections). Explanations are prose above
each block. Above "Set up": `ID` is your GitHub login in lower case, a hyphen
and a short name for this attempt; change it on the first line. Above "After
editing": the optional `--model "…"` and `--harness "…"` flags of `cb patch`;
that the chain stops at the first command that fails, so a failed check opens
no pull request; and how to try again after a failed check: delete the patch it
wrote (`rm "challenges/<slug>/submissions/$ID.patch"`), keep the same `ID`, and
paste the block again. (`cb patch` refuses to overwrite a patch file: "…
already exists; delete it to write it again, or choose another --id". A new id
would commit on the old id's branch and push to a branch that does not exist.)

Set up:

```sh
ID=yourlogin-short-name
gh repo fork <repo> --clone && cd <name>
<the setup lines from site.toml>
[ "$ID" != yourlogin-short-name ] && git switch -c "$ID"
cb work <slug>
```

The fork line is there for a public repository only. An unedited paste makes
no branch named after the placeholder; `cb work` still runs, which is harmless:
it only copies the baseline into `work/<slug>/` (which git ignores) and refuses
to overwrite a non-empty one, so pasting again after editing `ID` loses
nothing.

After editing:

```sh
[ "$ID" != yourlogin-short-name ] && cb patch <slug> --id "$ID" --summary "what you changed" &&
cb score <slug> --patch "challenges/<slug>/submissions/$ID.patch" && grep -q '^  "status": "valid"' score.json && git add "challenges/<slug>/submissions/$ID.patch" && git commit -m "<slug>: $ID" && git push -u origin "$ID" && gh pr create --fill
```

The chain refuses to run while `ID` is still the placeholder. `cb score`
exits 0 for a patch that does not verify (its claim says `rejected`), so the
chain goes on only when `score.json` says `"status": "valid"` at its top level.
`cb score` writes it with `serde_json::to_string_pretty` (two-space indent), so
the pattern `^  "status"` matches the top-level key and never a nested one (a
`"status"` inside `metrics`); a test runs the real serialisation of valid,
rejected and nested cases through the same command.

Tests run both blocks through `bash -n` and `zsh -n`, and paste them into
`zsh -f -i` with stub `cb`, `git` and `gh` that log their arguments: the id
reaches every command, and a rejected patch stops the chain before `git add`.
Where zsh is not installed those halves print that they were skipped, unless
`CB_REQUIRE_ZSH=1` is set: then a missing zsh fails them. CI installs `zsh` and
sets `CB_REQUIRE_ZSH=1` on its `cargo test` step. Under
the commands, the steps taken from `SUBMITTING.md` are headed "What the
commands do".

A test parses every `cb` command, each flag included, against the CLI's own
definition. The brief carries the same blocks and the same prose. Steps taken from `SUBMITTING.md`
keep a list under a step (its items joined into the step's text), and a step
over 400 characters is cut at a word, ending `…`.

#### The chart and the ruler

The chart draws, over time:

- a step line through the baseline and every record (each `promoted` entry);
- a dashed line at the bar a new record must reach, labelled `bar ≥ …`, while
  the challenge is open;
- a hollow dot for each other scored attempt;
- a tick, in a band under the time axis, for each failure.

Which attempts become dots and ticks depends on the mode:

- **Patch mode.** A claim at the pull request and its decision on main share a
  submission id, so the chart draws one dot per submission that never became the
  record: its newest scored value (`valid_claim_better` or
  `valid_not_promoted`). For a patch with no scored run on main, that value is
  its claim at the pull request. A value claimed at the pull request and not
  measured on main is drawn as a dashed hollow dot; its label ends "(claim, not
  measured on main)", for example "Rejected on main: 1.3601 (claim, not
  measured on main), …" (the label names the outcome from the decision on main
  when there is one). The lineage marks the same values `(claim)`. When any dot
  is a claim, the chart's description and the note under it say what the dashed
  dot means. Ticks are failed checks at the pull request.
- **In place.** A pull request's check and its decision on main share no key
  (the PR's head commit is not the merge commit), so the chart draws only
  decisions on main: every scored promotion-stage entry that is not a record as
  a dot, rejections on main as ticks. The chart's description ends "PR checks
  are not shown: only decisions on main."

Better is always up, whatever the direction (a minimised metric's axis is
inverted), and the chart says so with a `better ↑` caption. Each chart has a
text description (`<title>`) that names the baseline, the record, the bar and
the number of records. An open challenge's time axis ends at `--at`; a closed
one's ends at its last point. The record line draws itself once on load; when the
visitor asks for reduced motion it appears without the animation.

The ruler, in the bar section under the bar, sets the bar on a scale with the
baseline (a hollow mark) and each record. Better is always to the right. While the challenge is open, the bar has
its own mark and the band beyond it, where a new record would fall, is hatched.

#### The lineage

Patch mode only: who built on whom, from the baseline. Each line shows the
submission's id (linked to its page), its author, its verdict, and its value.

- A value marked `(claim)` was not measured on main: no decision on main
  carries a value for that submission, so the value is its claim at the pull
  request. Every other value was measured on main.
- The record's node is filled with the accent.
- An edge is the submission's declared `Builds-on`. The gate checks that it is
  `baseline` or a landed submission's id (gate rule 7), but it is attribution
  only: every patch applies to the frozen baseline, and nothing checks that the
  work derives from what it names.
- A parent is linked only through the page of the submission it names; the
  declared text is never built into a link. A submission whose parent is not in
  the tree is listed under "Builds on a submission not in this record", with
  the declared parent as text. One whose chain of parents never reaches the
  baseline is listed under "Builds on a loop of submissions that never reaches
  the baseline".
- Each submission is drawn once. The tree is drawn to a depth of 24 below the
  baseline (`lineage::MAX_DEPTH`); what lies deeper is counted in a note
  ("… N more further down this line, not drawn here; each is in the attempts
  table.").

The verdicts, everywhere on the site: ▲ Record, △ Former record, ● Valid, not
a record, ✕ Rejected on main, ◌ Deciding, ✕ Failed checks, ! Run failed, and ?
Unrecognised for anything else. The glyph is decoration; the word carries the
meaning.

### The submission page

`<slug>/s/<key>.html`: the heading (the summary, else the id), the verdict
sentence, the facts (author, pull request, whether it landed, model, harness,
when, `Builds-on` and what was built on it), a table per run, the author's
notes and the diff.

A patch that never reached main (no decision on main and its patch not
landed) shows only its summary, its outcome, its author, its pull request and
when: "Not on main: only the summary is public." It has no diff: its patch is
not published anywhere on the site.

Each runs table sits in its own region, named by its caption (`aria-labelledby`),
so the regions of a page with several runs tables have distinct names. A paired
ratio prints with four decimals (`1.0000`).

#### What a verdict sentence means

A verdict sentence states the rule the pipeline applied to that entry, with the
numbers from the entry itself:

- **Paired** (every run on main carries a candidate/record ratio measured on the
  same samples): the decision is on the mean ratio. "Record: on main its runs
  averaged 1.0250× the record on the same samples; it needed at least
  1.0100×." With a step of 0 it reads "more than 1×" (or "less than 1×" for a
  minimised metric). The ratio is printed to 4 decimals, or more when 4 would
  put it on the other side of the bar.
- **Unpaired**: each run's value against the record before it. "Record: both
  runs on main beat the record before it, 1.2003, by at least 1%." Both runs
  must agree for a promotion, which is what "both runs" states. The step is left
  out when it is 0 or the record is at or below zero, where the record itself is
  what had to be beaten.
- **Valid, not the record**: the same two rules, saying what it did not
  reach: "Valid on main, but its runs did not beat the record before it, 1.2003,
  by 2.5%."

The step is the `min_improvement_bips` that `pipeline::record` stores in each
entry it writes. Entries recorded before that field existed get a sentence with
no step and no claim about each run: "Record: on main its runs averaged
1.0250× the record on the same samples." or "Record: promoted on main over the
record before it, 1.2003." When an entry has neither ratios on every run nor a
`record_before`, the sentence is neutral: "Record: promoted on main." / "Valid
on main; it did not become the record." The page never takes the step from the
challenge's current `challenge.toml`, and never parses it out of the reason.

The other verdicts:

- "Was the record until <the next record>."
- "Rejected on main: <reason>. Its patch was removed." (in place: "The change
  was reverted.")
- "Landed; waiting for the two runs on main." Patch-mode promotions are
  scored by the Accept drain (`cb pending`). When the newest decision on main
  of a landed patch failed for reasons outside it (`infra_failed`), the drain
  runs it again: "Landed; its runs on main failed for reasons outside the
  submission, and the next run on main tries again." At three such entries
  (`pending::STUCK_AFTER`) the drain stops and lists it as stuck: "Landed; its
  runs on main failed for reasons outside the submission, and it is waiting for
  a maintainer."
- "Checked at the pull request. Not on main."
- "Failed checks at the pull request: <reason>. Not on main." (in place, without
  "Not on main.")
- In place, at the pull request: "Claims a record at the pull request; only the
  two runs on main decide. Decisions on main are separate rows in Attempts."
  (Attempts links to the challenge page's attempts table) and "Valid at the pull request, but not past the
  record by the minimum step."
- A run that failed for reasons outside the submission (`infra_failed`):
  - at the pull request (either mode): "The last run failed for reasons outside
    the submission; push again to re-run." A new push runs the check again;
  - in place, on main: "Its runs on main failed for reasons outside the change,
    and the change was reverted. Open a new pull request to try again." The
    Promote workflow reverts every promotion that does not become the record,
    and nothing runs it again;
  - patch mode, on main, for a patch that is not in the tree: "Its runs on main
    failed for reasons outside the submission; it is waiting for a
    maintainer."
- For an outcome the page does not know: "The outcome recorded for this
  submission is not one this page knows."

The reason is the public category only (see "What is public").

#### The diff viewer

The notes and the diff are rendered on the server as text, with no script: a
`<details open>` per file, `<pre>` lines, and every cut said in a sentence. A
"Raw patch" link leads to `diffs/<slug>/<key>.patch`.

- At most 4000 lines of a diff are rendered (`MAX_RENDERED_LINES`), each cut at
  1000 characters (`MAX_LINE_CHARS`, never inside a character), with "… N more
  characters in the raw patch". Notes lines are cut the same way, and at most
  200 notes lines are rendered. The file list names at most 200 files
  (`MAX_LISTED_FILES`) and each path at most 200 characters.
- The HTML is capped too (about 200 KB of notes, 300 KB of file list and
  1.2 MB of diff), so the notes and diff of one page stay under about 1.81 MB
  whatever the input. When a cap stops rendering, the page says "Showing the
  first N lines. The rest is in the raw patch." (or the files or notes
  equivalent).
- The `+n −n` counts are of the whole file, lines not rendered included. A
  hunk's lines are told apart by position, from its `@@` counts, so for a diff
  git wrote the counts match `git diff --numstat`. The page says "N files: +A −D
  lines, counted over the whole patch." When the patch was cut at 512 KiB before
  it was published, it says instead "counted over the first 512 KiB; the patch
  was cut": the counts, the rendered diff and the raw patch then hold only that
  first part, and the rest is not on the site.
- Control, bidirectional and zero-width characters (everything
  `patch::is_invisible` names, except a tab) are not dropped but shown as
  visible marks, such as `U+202E`, so a reviewer sees them.
- A carriage return in a changed or context line is file content: it is
  marked `U+000D`, so `-y` and `+y\r` read differently, and a file with any such
  line says "(CRLF line endings in this change)" in its summary. Only header and
  `@@` lines lose a trailing carriage return, for parsing.
- Binary patches are not shown ("Binary patch: not shown. It is in the raw
  patch."). A file path from a diff is only ever text: never a link, an id or a
  class. Notes are not Markdown, and nothing in them becomes a link.

### Numbers

- A negative number is printed with U+2212 (`−`), never `-`.
- Halves round away from zero, a zero never has a minus sign, a non-finite
  value prints as `–`, and very large or very small values print in scientific
  form. A bar is never rounded toward the record.
- **The bar is the pipeline's rule.** `pipeline::record` lets a value `x` beat
  the record `r` with step `m` (`min_improvement_bips / 10000`) when
  `x > r and x ≥ r × (1 + m)` (maximise; mirrored for minimise). The site
  derives every bar it prints from one function beside that rule
  (`pipeline::unpaired_bar`): normally `≥ r × (1 + m)` (`≤ r × (1 − m)`); but
  when that term lies on the near side of the record (a record at or below
  zero, or a step of 0) the record itself decides, and the bar reads `> r`
  (`< r`). The challenge JSON carries it as `to_beat` and `to_beat_strict`
  (an addition). The step is not capped: a step over 10000 bips gives the bar
  the pipeline would decide by (past zero, when minimising), and a bar that
  overflows is not shown. The verdict sentences use the same function.
- A value printed beside the bar (the attempts table, the leaderboard) gets
  more decimals when the usual ones would put it on the other side of the bar
  than it is: a claim of 1.009996 under `≥ 1.0100` reads `1.009996`.
- **Paired challenges.** When the newest decision on main carries a paired
  ratio on every run (the Promote workflow scores every promotion with
  `--against-record`), the page, the hub and the brief add under the bar: "At
  the pull request a claim must reach this; on main both runs must measure at
  least 1.0100× the record on the same samples." (with the challenge's own
  step; `at most …` when lower is better). The page knows this only from the
  entries, so a challenge with no decision on main yet does not say it.
- A headline value (a record, the baseline, the bar, a chart label) of 1000 or
  more is printed as a whole number.
- One grouping style on every page and brief: a number of five or more digits
  is grouped with commas (`12,345`, `3,383,000,000`); four digits are not
  (`4950`). A measured value is a whole number from a million.
- A byte limit reads `262,144 bytes (256 KiB)` (the KiB or MiB only for an
  exact multiple).
- The briefs print negatives with U+2212, as the pages do.

## What is public

The site is written to be published: treat everything `cb feed` writes as
public. The repository behind it can be private, so the site carries only what
follows.

From the repository, written by the maintainer:

- `challenge.toml` metadata (status, direction, metric, editable paths, size
  limits, runner, targets);
- the title from `candidates/<slug>.toml` (its `[candidate] title` only,
  nothing else from `candidates/`), else the README's title (from a
  `# <slug>: <title>` heading); and the README's first paragraph as a summary,
  at most 900 characters. Both are plain text, with anything shaped like an
  email address replaced by `[email]`;
- the steps from `SUBMITTING.md` (at most 8, 400 characters each, emails
  redacted);
- `PROMPT.md` as written, at most 8000 characters: it is written to be
  published;
- `context.toml` as parsed, and `THREAT_MODEL.md`'s sections and bullets (at
  most 8 of each, 600 characters a bullet);
- `site.toml`, except that `repo` is left out of `challenges.json` (`site.repo`
  is `null`) when `public_repo` is false.

From the Site workflow, `state.json`: `generated_at` and `pulls`, the
repository's open pull requests, each with its number, title, author's login,
`created_at`, whether it is a draft, and the challenges whose files it
touches. The workflow writes it whatever `public_repo` says, so a private
repository's open pull-request titles and authors are in this public file;
only its pages leave them out. No workflow runs, no URL and no repository name:
the page builds each pull request's link from its number and `site.toml`'s
`repo` (`CB.prUrl`), and only when `public_repo` is true.

From `results.jsonl`, which a submission's pull request or run writes, each
entry's: time, stage, status, value, `record_before`, `min_improvement_bips`,
login, model, commit, submission id, `Builds-on`, harness, summary, pull
request number, and the reason's category. Text fields (the login, commit and
time among them) have invisible characters dropped. There is no cap on the
number of attempt rows: every entry is a row of the challenge page's attempts
table. Per run, at most 8 runs: the seed (only 1 to 24 digits),
value, status (a short word), whether it was sandboxed, the paired ratio, the
host (at most 120 characters) and its metrics (at most 40 keys of
`[a-z][a-z0-9_]{0,39}`, whose values are finite numbers, true/false or short
words).

Never published:

- `verify_detail`, and any other field of a run not listed above;
- the reason after its category: a reason reads `<category>: <detail>`, and the
  detail of a failed setup, build or score is the tail of that command's
  output, which a submission can write. Only the category is published (at most
  240 characters, emails redacted); the detail stays in `results.jsonl` and the
  pull-request comment;
- `host_policy` in `challenges.json`. (The feed, `feeds/<slug>.json`, carries
  the record's first run's `host_policy` under `measurement_policy`, as it did
  before this site.)

What each mode publishes of a change, which matters when choosing a mode:

- **Patch mode publishes only what is in the tree.** A patch file holds its
  author's notes and diff, and both are published, on the submission page and
  as `diffs/<slug>/<id>.patch`, only while the file is in the tree the site is
  built from. A patch that never landed is never published: in patch mode what
  the site shows of a change is reproducible from the tree alone, not from
  whichever pull-request heads happen to be in git's object store, and its page
  says "Not on main: only the summary is public."
- **In place re-hosts unlanded pull-request content.** An in-place challenge
  publishes a diff for every record claim at the pull request
  (`valid_claim_better`), taken from the PR's head commit. That commit may
  never land; the Site workflow fetches every pull request's head from GitHub
  before building, so the change of a pull request that was closed unmerged is
  still published, as `diffs/<slug>/<commit>.patch` and on its submission page.
  Promotions on main are published from `main`'s history.

Patch mode relies on one rule to match a row to its file: an entry that
recorded a `patch_sha` gets a diff only when that is the blob id of
`submissions/<id>.patch` in the tree; an entry with no recorded `patch_sha`
takes the file of that id as it is. That is safe because the pipeline records
`patch_sha` in every entry it writes, and the gate refuses an id that is
already landed or decided (gate rule 4), so one id never names two authors'
patches. A hand-written legacy entry with no `patch_sha` could show another
author's patch under its row.

A research challenge's entry in `challenges.json` is its schema-2 feed
(accepted submissions with their declared claims, predictions, axes and checks
as recorded), plus each `builds-on` submission's diff or each new submission's
file list and README excerpt.

How each kind of untrusted text reaches a page:

| Surface | Rule |
|---|---|
| Header fields (summary, model, harness, `Builds-on`), id, login, reason | invisible characters dropped, line breaks as spaces, escaped, then wrapped in `<bdi>` so the text cannot reorder what follows it |
| Notes and diff | escaped, one line at a time inside `<pre>`; every invisible character shown as a `U+XXXX` mark; lines and files cut as above |
| `<title>`, `<option>` and SVG `<title>` text | the same cleaning and escaping, without the `<bdi>` |
| URLs | built only by `cb` from parts that pass a check: `https://github.com/<repo>/pull/<n>`, `…/commit/<40 hex>`, `https://github.com/<login>`, a `site.toml` link, a relative internal path, or a file `cb` ships. Anything else is text, never an `href` |
| Embedded JSON (research page) | `<`, `>` and `&` escaped, in a `<script type="application/json">` that no browser runs |
| Scripts | `textContent` and allowlisted attributes only; links only to GitHub (`CB.safeGithubUrl`, `CB.prUrl`) or, in `research.js`, to a relative path inside the site |
| `agent.md` | no free text a submission wrote: only a login that matches `^[A-Za-z0-9-]{1,39}$` and a submission id that passes the id check, the id printed as code (see "Agent briefs") |

## Security model of the pages

- **Participant text is data.** It reaches a page only through the typed
  builders in `pages/html.rs`, as escaped text. Rendering code never builds
  markup, CSS, script data or a URL from a `String`: markup written in `cb`'s
  source is checked by a strict scanner, every element and attribute name is on
  an allowlist, and every URL is an `Href` that passed its kind's check. An
  attribute value that fails its rule is dropped, never passed through. The
  hostile fixture submission (`mallory-xss`: markup, `javascript:`, bidi
  characters and 3000-character tokens in its summary, notes, diff, model and
  harness) renders as inert text on every page, and a test checks it.
- **A Content-Security-Policy on every page.** Each page carries, right after
  its charset:

  ```
  default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'
  ```

  Only the site's own script files run. No inline script, event handler or
  `javascript:` URL runs, and nothing is evaluated from a string. Only the
  site's own style sheets apply: no `<style>` and no `style=` (which is why the
  accent is a generated file). Fonts and images come from the site itself
  (`data:` is the blank favicon). Scripts can fetch only from the site
  (`state.json`, `diffs/…`), so they cannot send data elsewhere. No `<base>`
  can move relative links, and no form can submit anywhere.

  What it does not do: it does not restrict navigation, so a script that ran
  could still send the visitor elsewhere, and it does not limit what a running
  script does to its own page. It is a `<meta>` policy, and browsers
  ignore `frame-ancestors`, `report-uri`/`report-to` and `sandbox` in a
  `<meta>` policy: it cannot stop another site framing a page, and violations
  are not reported anywhere.
- **The script scan is a build-time tripwire, not a proof.**
  `pages/script_check.rs` reads each shipped script (`lib.js`, `enhance.js`,
  `research.js`; a test checks that these are exactly the files the site
  ships) and refuses what is not allowed by construction: globals and the member
  paths reached from them are an allow-list per script, the DOM is built only
  through pinned helpers with run-time tag and attribute allowlists, every `/`
  in code (each regular expression and division) and every fetch sits on a line
  pinned by its exact text, and a list of identifiers (`innerHTML`, `eval`, …)
  is refused anywhere. The scripts keep to a narrow surface (printable ASCII in
  code, no backslash or backtick, lines ending only at `\n`) so that the scan
  and a JavaScript engine split the text into code, strings and comments the
  same way. Its module doc names what it cannot guarantee: it is a hand-written
  lexer, not a JavaScript parser, and that agreement is an argument, not a
  proof, resting on the pinned lines having been read; it reads text and does
  not follow values or scopes; and a property name built at run time and read
  through a computed member can reach anything; and the member deny-list is
  incomplete by nature (a window listener's `ev.target` is the window, and a
  node reaches its document through `parentNode` chains, names that cannot be
  refused because elements need them). Behind those stand the CSP (for loading
  and evaluating code) and review.
- **No third-party origin.** No page loads anything from another origin: no
  CDN, web font service, analytics or tracker. The font, styles and scripts are
  embedded in the `cb` binary and written into `assets/`. The scripts fetch only
  `state.json` and `diffs/…` from the site itself. Links to GitHub are links;
  nothing is loaded from it. `404.html` loads its style sheets by absolute URL
  under `--base-url`. That is the site itself when `--base-url` names where the
  site is served; served from any other origin, the policy refuses them and the
  404 page is unstyled (its text and links still work).

## Agent briefs

`agent.md` (the site) and `<slug>/agent.md` (one challenge) are plain Markdown
for a participant's coding agent: what the challenge is, where it stands, the
commands to enter, the limits, the links and the prompt. The site brief lists
the open and closed challenges with a link to each brief and page.

A challenge brief holds:

- the title and the one line from `context.toml` (else the README summary);
- the record (value, login and patch id) and the bar to beat, or "none yet";
- Enter: the patch-mode commands in the same two blocks as the page's Enter
  box, with the same prose ("Set up": the `ID=` line, the fork line for a
  public repository, the `setup` lines, `git switch -c`, `cb work`; "After
  editing": `cb patch`, `cb score`, the status check, commit, push and
  `gh pr create` in one chain) and how to declare
  `Builds-on`, or the steps from `SUBMITTING.md`;
- the limits: editable paths, patch file and tree sizes, the id format, and
  that `Builds-on` is attribution only;
- links to the page, the feed and the site brief, as absolute URLs under
  `--base-url`;
- `PROMPT.md`. A closed challenge's brief says it is closed instead of giving
  Enter commands or the prompt.

An agent follows what a brief says, so a brief carries no text a submission
wrote. Only the maintainer can change what a brief prints from the repository
(`site.toml`, the title, `context.toml`'s one line, `challenge.toml`, the slug,
`SUBMITTING.md`, `PROMPT.md`): the gate lets a pull request add one patch file
and nothing else. From the results a brief prints numbers, a login only when it
matches `^[A-Za-z0-9-]{1,39}$` and a submission id only when it passes the id
check; anything else reads `(see the page)`. Never a summary, model, harness,
`Builds-on`, notes or reason.

## Without JavaScript

Every page is complete as `cb feed` writes it. Without scripts a visitor still
sees: the bar, the ruler and the chart, the leaderboard, the measured values,
the Enter commands and the prompt, every attempt, the lineage, the judging and
context sections, each submission's verdict, facts, runs, notes and diff, and,
on a research challenge, the accepted submissions, the rules at a glance and
the taxonomy. Times read as UTC (`2026-12-03 11:00 UTC`). The open pull
requests are a link, "Open pull requests on GitHub", when the repository is
public.

What only the scripts add:

- the theme button (system, light, dark; kept in `localStorage` under
  `cb-theme`); its accessible name starts with its visible text ("Theme: …");
- the Copy buttons for the commands and the agent prompt;
- relative times (`2 days ago`; the UTC time moves to the tooltip);
- the attempts filter (by outcome and by author, kept in the URL as
  `#attempts?by=…&status=…`);
- the list of open pull requests that touch the challenge, from `state.json`,
  with how old the list is ("as of 2 h ago", from its `generated_at`);
- the redirect of an old `index.html#<slug>` link to `<slug>/index.html`;
- on a research challenge, the trade-off map, the direction tree, the
  submission panel and its diff view. Without scripts, that page says what only
  the script draws and links the same data.

The theme button, the Copy buttons and the filter form are `hidden` in the
HTML; `enhance.js` shows each one only once it works. Each feature runs on its
own, so one that fails leaves the others, and its part of the page, as the
server wrote it. `404.html` loads no scripts.

## Accessibility

A test (`pages::tests::every_page_meets_the_structure_rules`) runs these rules
over every page but `404.html` of the fixture site and of this repository's own
challenges:

- exactly one `<h1>`, and heading levels never skip downward;
- `<main id="main">` and a skip link to it;
- every `<table>` opens with a non-empty `<caption>` (visually hidden where the
  section heading already says it), and every `<th>` has a `scope`;
- every `<svg>` has `role="img"` and a non-empty `aria-label`, or is
  `aria-hidden`;
- every `<button>` has text or an `aria-label`; every `<button>` and `<form>`
  is `hidden` in the HTML;
- every `<select>` and `<input>` has a `<label for>`;
- an outcome glyph is `aria-hidden` and followed by its word;
- `<html lang="en">`, and a `<title>` that ends with the site title;
- no `tabindex` above 0, no `autofocus`, no `<noscript>`;
- every `role="region"` has a name, and no two on a page share it.

Other tests hold every text colour of both schemes, and a configured accent, to
at least 4.5:1 on the paper and the surface. Colour is never the only signal:
each outcome has a glyph and a word. Focus shows as a 2 px outline in the
accent. The only animation is the record line drawing once (the line has
`pathLength="1"`, so the dash covers it whatever its length); under
`prefers-reduced-motion: reduce` no animation or transition runs.

On a phone, the leaderboard, measured, attempts, activity and runs tables stack
their cells, with the column name before each value. The stacked tables keep
their ARIA table roles, and the column name is generated content with empty
alternative text, so it is not read twice. A table that can be wider than its
column (the leaderboard, the runs, reference points, all measured values,
research submissions) sits in a box that scrolls sideways, takes keyboard focus
(so the arrow keys scroll it) and is named after the table. The structure test
also holds that every `role="region"` has a name and that no two regions on a
page share one.

What has been checked by hand, in headless Chrome only: the accessibility tree
of a challenge page at desktop and phone width and of a submission page, the
tab order, the focus rings, and reduced motion.

What has **not** been checked:

- no screen reader has been used on any page;
- no Safari or other WebKit browser has been used, and that is where stacked
  tables most risk losing their table semantics;
- browsers older than the generated-content alternative-text syntax (Chrome
  before 77, Safari before 17.4, Firefox before 128) show the stacked column
  name and may read it twice;
- 200% text zoom has not been checked.

## Previewing

Serve the pages over HTTP. Opened from disk (`file://`), a page has an opaque
origin, and the browser refuses the scripts' fetches (`state.json`, a research
page's diffs) and the font. The static content still reads, but the open
pull-request list and a research page's diff view cannot work.

The fixture site (one patch-mode challenge with every kind of attempt,
including the hostile one):

```sh
cargo test -p cb write_fixture_site -- --ignored --nocapture
python3 -m http.server 8000 --bind 127.0.0.1 -d target/site-fixture
```

The first command builds the site into `target/site-fixture` (or into
`$CB_SITE_OUT` when that is set) and prints the path of its `index.html`. Then
open `http://127.0.0.1:8000/index.html`.

This repository's own challenges, built for the local address:

```sh
cargo run -q -p cb -- feed --root challenges --out target/site-preview \
  --base-url http://127.0.0.1:8000 --at "$(date -u +%FT%TZ)"
python3 -m http.server 8000 --bind 127.0.0.1 -d target/site-preview
```

Preview locally only. The fixture site is built with a public `--base-url`,
which its `404.html` and agent briefs print as absolute URLs: do not follow
those links. The fixture's `404.html` shows unstyled, because the policy
refuses style sheets from another origin. To see `404.html` styled, open
`http://127.0.0.1:8000/404.html` on a site built with
`--base-url http://127.0.0.1:8000`, as above; `python3 -m http.server` does not
serve it for a missing path. The open pull-request list stays empty in a
preview, because the placeholder `state.json` has no `generated_at`.

## Testing the scripts

`lib.js` holds the pure functions the scripts share (relative times, the filter
hash, the legacy redirect target, the GitHub URL checks, the pull-request
lookup). Its tests run under Node's test runner:

```sh
node --test crates/cb/assets/site/test/lib.test.js
```

`cargo test` runs the same tests (`pages::tests::site_js_unit_tests` passes
every `test/*.test.js` file to `node --test`). When `node` is not installed the
test prints that it skipped them and passes, unless `CB_REQUIRE_NODE=1` is set:
then a missing `node` fails it. CI sets `CB_REQUIRE_NODE=1` on its `cargo test`
step.

The script scan (`pages::script_check`) and the byte budgets run with
`cargo test` too. The budgets: `style.css` at most 24 KiB, `lib.js` and
`enhance.js` together at most 16 KiB, `research.js` at most 34 KiB, the font at
most 60 KiB and `accent.css` at most 256 bytes.

## Known limits and what is not verified

- **Old entries name no step.** Entries written before `min_improvement_bips`
  was stored get verdict sentences with no step (see above). Every entry in this
  repository's own `results.jsonl` files predates the field.
- **In place, a pull request's check and its decision on main are separate
  rows**, and the chart draws only decisions on main.
- **`Builds-on` is attribution only**: nothing checks that a patch derives
  from what it names.
- **In place, unlanded pull-request changes are published** (record claims
  from fetched PR heads; see "What is public"). Only patch mode publishes
  changes from the tree alone.
- **The theme can flash on load.** The stored theme is applied by a deferred
  script; there is no inline script in `<head>` (the policy forbids one), so a
  visitor whose stored choice differs from the system's may see the other
  scheme first.
- **The policy is a `<meta>` policy**: no `frame-ancestors`, no reports, and no
  limit on navigation (see "Security model").
- **The script scan is a tripwire, not a proof**, for the reasons its module
  doc names.
- **The research page draws its map, tree and panel only with scripts.**
- **The open pull-request list** depends on the Site workflow's `state.json`,
  and lists at most 50 pull requests.
- **Not checked by hand:** a screen reader, Safari or WebKit, 200% zoom, the
  clipboard fallback in a browser without the Clipboard API, and the theme
  persisting across pages in a real browser profile.
