# The status site

`cb feed` writes the machine-readable feeds and a static status site beside
them: a hub and one page per challenge, with each submission's raw patch. The output is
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
  people/index.html              People: everyone who has entered, and the record holders
  how/index.html                 How it works: how entries are scored, and why it is safe
  join/index.html                Bring your agent: a card and agent prompt per open challenge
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
- **No submission pages.** A submission has no page of its own. Its raw patch
  stays at `diffs/<slug>/<key>.patch` (see "Diffs"), named by the `diff` of its
  rows in `challenges.json`; the challenge page links each record's raw patch
  (from that `diff`, only when it is there), and a research challenge's page
  draws each submission in a panel. Sites built
  before `site_schema_version` 2 wrote `<slug>/s/<key>.html`; each build
  rewrites the challenge's directory whole, so those URLs now get `404.html`.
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
    from `main`), has no diff file and no `diff` path in `challenges.json`,
    even when its blob is still in the repository. Its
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
directory whole, so a diff whose row left the results goes too. It also
deletes `assets/app.js`, the script of the old single-page site.

`challenges.json` holds `site_schema_version` (2), `generated_at`, `site` (the
title, intro, accents and, only when `public_repo` is true, `repo`),
`upcoming`, `activity` (the hub's 15 most recent submissions, one row each: its
newest attempt; refused pull requests and failed runs left out; cb 0.4.0 on,
where 0.3.0 listed every attempt, with the same fields) and `challenges`.
Changes to the feeds are additions only, and so, from version 2 on, are changes
to `challenges.json`: a field is removed or changes meaning only with a new
`site_schema_version`. Version 2 removed
the `page` of each attempt, patch and activity row (no submission has a page),
and added to each challenge:

- `patch_mode`: whether submissions are patch files (`false` in place and for a
  research challenge).
- `rules_file`: whether `challenges/<slug>/RULES.md` is a file (not a link);
  absent for a research challenge.
- `display`: the display fields of `context.toml` that are set (`name`,
  `title`, `headline`, `params`, `plain`, `diagram`, `diagram_title`,
  `diagram_caption`, `rules`; see "Display fields in `context.toml`").
  `name` falls back to the slug, `title` to the challenge's title (from
  `candidates/` or the README, else the slug), and `headline` to `one_line`;
  the others are left out when not set. The whole parsed `context` is published too: the How it works page
  reads its `scoring`, `checks`, `judge_note` and `cautions` from there.
- `cost`: `{"unit", "per", "was", "now"}` from `[cost]`, or `null` without it.
  `was` is `[cost].baseline`; `now` is `baseline ÷` the record's score. With no
  record yet `now` equals `was`; a record whose score is not a finite number
  above 0 has `now: null`. A research challenge's is `null`.
- `budget`: one `{"key", "label", "limit", "started", "now"}` per `[[budget]]`
  entry, in order: `started` is the mean of the metric over the baseline
  entry's runs, and `now` the mean over the current record's runs (the
  baseline's while nothing has beaten it). A value is `null` when the runs do
  not carry the metric. `[]` without `[[budget]]`, and for a research
  challenge.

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
| `accent` | `#rrggbb` (either case; stored lower-case), at least 4.5:1 against the light paper `#F7F7F5` and the light surface `#FFFFFF`. | `#0f6b7a` |
| `accent_dark` | `#rrggbb`, at least 4.5:1 against the dark paper `#0E1016` and the dark surface `#161922`. | `#5cc3d1` |
| `setup` | At most 4 lines, each not blank, at most 120 characters, no control characters, and no `#`, `<` or `>` (each line is pasted into a shell). | none |
| `headline` | Not blank; at most 120 characters; no control, bidi or zero-width character. | the hub's default headline |
| `wordmark` | Not blank; at most 4 lines of at most 60 columns, of printable ASCII, `·` (U+00B7), `×` (U+00D7), arrows (U+2190–U+21FF), box drawing (U+2500–U+257F), blocks (U+2580–U+259F) and geometric shapes (U+25A0–U+25FF, such as `●`). | the site title, as plain text |
| `join` | A relative path `scripts/<name>.sh`, the name of `a-z 0-9 _ -`. | none: the setup lines and `cb work` |
| `theme` | `"plain"` or `"aero"`. Under `aero` the accents are also held to 4.5:1 on the aero backgrounds (see "Aero theme"). | `plain` |
| `[[upcoming]]` | At most 8 entries. | none |
| `[[upcoming]]` `slug` | Required: lower-case letters, digits and `-`, 3 to 63 characters, starting with a letter or digit. | |
| `[[upcoming]]` `title` | Required; not blank; at most 120 characters. | |
| `[[upcoming]]` `one_line` | Required; not blank; at most 200 characters. | |
| `[[upcoming]]` `when` | Free text such as `After aiken-lms`; at most 80 characters. | empty: the hub's pill says `Not open yet` |
| `[[upcoming]]` `link` | A `https://github.com/` URL of at most 200 characters with no whitespace, control or invisible character and none of `" < > \`. | no link |

What each key does:

- `title`: the brand in the header of every page, the end of every `<title>`
  (`<page>: <title>`; the hub's is the title alone) and the
  heading of `agent.md`.
- `intro`: the paragraph under the hub's headline, the
  `<meta name="description">` of every page that has no summary of its own (the
  hub, `404.html`, a challenge without a README summary), and the second
  paragraph of `agent.md`.
- `repo`: with `public_repo` true, the fork and `cd` lines of a patch-mode
  challenge's generated agent prompt (`gh repo fork <repo> --clone`, then
  `cd <name>`), and the same two commands named above its "By hand" commands,
  on the page and in its brief. With `public_repo` false `cb` names the
  repository nowhere: there is no fork line, and the prompt, the Enter box and
  the brief say "The repository is private: entry is by invitation, and invited
  participants get access to it." instead. Files the maintainer wrote
  (`PROMPT.md`, `SUBMITTING.md`, the README, `context.toml`, `site.toml`'s
  `setup` and links) are published as written: if they name the repository, so
  does the site.
- `public_repo`: with `repo` set and `public_repo` true, the pages link to the
  repository: the footer's Licence (its `LICENSE` on `main`) and Repository
  links, the "Open pull requests on GitHub"
  link, pull-request and commit links, and the link to the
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
  per line, in a patch-mode challenge's generated prompt and "By hand" commands
  (page and brief) when there is no `join`.
- `headline`: the hub's headline, in place of the default "Make Cardano
  quantum-safe, one cheaper check at a time."
- `wordmark`: the text art in the header and the footer of every page, in
  place of the site title (in the header from cb 0.5.0). It is shown as text,
  hidden from screen readers; the header's link keeps the site title as its
  `aria-label`.
- `theme`: the look of the site, `"plain"` or `"aero"`; anything else is
  refused, naming both.
- `join`: the repository's join script. With it, a patch-mode challenge's
  generated agent prompt and "By hand" commands run `<join> <slug>`, then
  `source .cb/env` (the script runs as a child process, so the pinned `cb` it
  writes to `.cb/env` is not on the shell's `PATH` until then); without it,
  they use the `setup` lines and `cb work`. `cb` does not check that the
  script exists.
- `[[upcoming]]`: greyed rows at the end of the hub's challenges table, each
  with its `when` (or "Not open yet") and a "Design ↗" link to `link` when it
  has one; and the menu's greyed items. An entry whose slug
  is already a listed challenge is dropped, with
  `site.toml: upcoming <slug> is already listed` on stderr.

### Aero theme

`theme = "aero"` (cb 0.6.0) gives the site a Windows 7 Aero look. Every page's
URL and data are the same as under `plain`, and every page but the hub has the
same content. The hub shows only the Welcome window (what the site is for) and
the Challenges window (a card per challenge): no table, no five-step strip, no activity table, no "New here?" and no hero art or terminal.
The Aero site has no activity feed: no page shows it. A plain site's pages and
style sheets are unchanged; the shared
scripts (`lib.js`, `enhance.js`) gain the window code, which does nothing
without Aero windows. The site writes two more files, `assets/aero.css` (at most
20,480 bytes) and the wallpaper `assets/aero-wall.svg`, and links the sheet
after `accent.css`.

- **The hub is a desktop.** A glass taskbar runs along the top. On it sit the
  orb and the site title, the Challenges menu and the theme button. Below it
  are two windows. Welcome holds the headline, the intro and two buttons.
  Challenges holds a card per challenge, each with its own figures: its name
  and state, its headline, its cost per check in ₳ with how many times cheaper
  than the start (or its score, without a cost), the holder's crown or "no one
  yet", how many people, and a button to its page. Upcoming challenges get a
  greyed card with a link to their design. Under the cards, with a public
  repository, a card invites a proposal and links to the repository's
  `.github/ISSUE_TEMPLATE/propose-a-challenge.yml` form (the repository must
  have it). Each window has minimise,
  maximise and close buttons, added by the script. A minimised or closed
  window becomes a button on the taskbar, and clicking it restores the window.
  A double-click on a title bar maximises the window or puts it back, and Esc
  puts a maximised window back. A window can be resized by its corner, and on
  a wide screen (720 px and up) dragged by its title bar; it stays on screen,
  below the taskbar. A window that was never dragged never moves. A window
  wholly under another can be reached by keyboard (Tab raises it), or by
  reloading the page.
- **Inner pages are calm cards.** Challenge, submission, research and the
  other pages keep their layout, set as white cards on a pale sky. They have
  no windows and no controls.
- **The orb is the brand.** The taskbar carries the orb with the site title.
  The footer carries the block wordmark.
- **Without script** the hub still shows both windows and every card in order,
  with no buttons and nothing hidden. The buttons, the taskbar restore buttons
  and dragging all need script.
- **On a phone** (under 720 px) the windows stack in one column and stay put:
  no title-bar buttons, no dragging and no resizing.
- **Printed**, a page is plain: the controls are hidden, the footer loses its
  glass, and the cards print without the sky.
- **Motion and colour scheme.** Nothing animates under Aero.
  `prefers-color-scheme: dark`, or the theme button, switches to the dark
  palette.
- **Accent contrast.** Because the aero backgrounds differ from the plain
  ones, `accent` must also reach at least 4.5:1 on the aero light paper
  `#EEF4FA` and light surface `#FFFFFF`, and `accent_dark` on the aero dark
  paper `#08121F` and dark surface `#0E1D33`, in addition to the plain
  backgrounds above. A colour that passes the plain backgrounds can still be
  refused, with a message naming the aero background.

To preview it on the test fixture:

```sh
cargo test -p cb write_aero_fixture_site -- --ignored --nocapture
```

This writes the site to `target/site-aero`, or to `$CB_SITE_OUT` (a relative
`CB_SITE_OUT` resolves under `crates/cb/`, where the test runs). The plain
fixture is `write_fixture_site`, which writes `target/site-fixture`. Serve it
over HTTP, as under [Previewing](#previewing), then open
`http://127.0.0.1:8000/`:

```sh
python3 -m http.server 8000 --bind 127.0.0.1 -d target/site-aero
```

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

The challenge page shows the label of the challenge's own metric (`metric`)
under its score ("Fee ratio vs the reference, higher is better"); without one,
the key. The other labels are published in `challenges.json` with the rest of
the context; no page shows a table of them (the challenge page's Measured table
was dropped in the redesign: the values stay in `challenges.json` and
`results.jsonl`).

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
| `diagram` | At most 12 lines of at most 48 columns, of printable ASCII, `·` (U+00B7), `×` (U+00D7), arrows (U+2190–U+21FF), box drawing (U+2500–U+257F), blocks (U+2580–U+259F) and geometric shapes (U+25A0–U+25FF, such as `●`). | no diagram |
| `diagram_title` | At most 60 characters. | none |
| `diagram_caption` | At most 200 characters. | none |
| `rules` | At most 6 items, each at most 200 characters. | none |
| `links` | At most 8 tables `{ label, url, note }`: `label` required, at most 200 characters; `url` an `https://` URL of at most 300 ASCII characters (letters, digits and `-._~:/?#[]!$&'()*+,;=%`, a host with a dot, no credentials); `note` at most 200 characters. Shown under "Learn more" in About (the standard, the CIP, the reference implementation). | none |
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

Every page has the same header and footer; `404.html` differs only in the
menu (see below).

**Header.** A sticky bar: the site title (`a.brand`, a link to the hub; with a
`wordmark`, `a.brand.brand-art` holding it as `span.brandart`, named by
`aria-label`), then
`nav.top` with the **Challenges** menu, People (`people/index.html`) and How it
works (`how/index.html`), then the "Bring your agent" button
(`join/index.html`) and the theme button (an icon for the current mode:
system, light or dark). The menu is a `<details
class="menu">`: its `<summary>` says "Challenges", and its panel lists, under
the label "Open now" (`p.mgroup`), each
open or pending challenge of `challenges.json`, in its order and of any mode
(`a.mi`: the `display.name`, the `display.headline`, and with a `[cost]` in
lovelace the cost per check now in ada; one without a page to link is left
out), then under "Coming up" each upcoming challenge of
`site.toml` that is not also listed (`div.mi.soon`, greyed out: its title and
when it opens, or its one line when that is empty); a group with no items has
no label. Then "All challenges →"
to the hub. The header has no breadcrumb: the menu and the brand take you
anywhere a trail would (a challenge page's hero has its own one-step link back
to the hub). On a screen 720 px wide or less the nav wraps onto its own row
and the open menu is a full-width list in the header that scrolls when it is
taller than the window.

**Footer.** `site.toml`'s `wordmark` as text art (`pre.footart`,
`aria-hidden`: the header's brand already names the site), or without one the
site title as plain text (`p.foottitle`); then, when the repository is public,
the Licence and Repository links, the "Data: challenges.json" link and the
build time.

A challenge whose slug is `people`, `how` or
`join` (or `assets`, `feeds`, `diffs`) gets no page.

`404.html` differs only in the menu: it has a plain Challenges link to the hub
in its place. Its links (header and footer alike) are absolute, under
`--base-url`, as everything on that page is.

### The hub

`index.html`, in this order:

1. **Hero.** `site.toml`'s `headline` (else "Make Cardano quantum-safe, one
   cheaper check at a time."), its `intro`, and two buttons: "Bring your agent →"
   (`join/index.html`) and "See the open challenge" (its page; "See the
   challenge" when it is only pending; "See the challenges", to the table, when more than one is open or pending; none when
   nothing is). Beside them the "pq" shield over a wire mesh, and a terminal
   typing `cb score <slug>` for the first open challenge that is not research: its record's value,
   and with a `[cost]` in lovelace the cost per check (highlighted, with `♛`
   when someone holds the record), then the baseline's cost and how many times
   cheaper that is; the baseline's value and cost when no one does. The terminal is titled
   `~/<repo name>` (`~` for a private repository) and holds only site text,
   the slug and numbers `cb` formats, never a login. With no open challenge
   but research there is no terminal.
2. **Five steps**: "Pick a challenge", "Bring your agent", "Score it locally",
   "Open a PR", "♛ Take the crown". "Open a PR" says CI scores it again "on
   fresh inputs" only when there is an open or pending challenge that is not
   research and every such one salts its inputs (`judging.salted_inputs` not
   false).
3. **Challenges**: a table of every listed challenge in `challenges.json` order
   (pill Open, Opening or Closed), then the upcoming ones greyed (`tr.soon`,
   with their `when` and a "Design ↗" link). Columns: the challenge
   (`display.name`, else the slug, linked to its page, `display.headline`, then `♛ <login>` when
   someone holds the record, or "No one has beaten the starting program yet"
   for an open challenge with only its baseline); the cost per check now in ada
   and "was" the baseline's, for a `[cost]` in lovelace only (a cost in another
   unit, or none, is a dash); how many times cheaper (`was ÷ now`, `1.00×` with
   only a baseline); the number of people who entered (a `by` that passes the
   login rule, as on the People page); and a "View →" link. A
   research challenge has no crown line. With nothing listed or upcoming: "No
   challenges are open yet."
4. **Latest activity**: the 15 newest submissions, one row each (who, what,
   challenge, score, when), from its newest attempt: a pull request's claim and
   the decision on main that followed it are one row, the decision. A
   submission whose newest attempt was refused (failed checks, or rejected on
   main) or whose run failed is not listed. Each row has a pill: "♛ New record"
   (a decision on main that promoted it), "Scored" (a valid pull request not
   yet decided on main), "Landed" (valid on main, not a record); any other
   outcome reads its word.
   "Everyone →" links to People. With none: "Quiet so far. Be the first."
5. **New here?**: two plain sentences, then links to How it works and Bring
   your agent.

Costs in ada have three decimals (`0.185 ₳`), or, when that would round to
`0.000`, three significant figures (`0.000120 ₳`; below one lovelace
`< 0.000001 ₳`), so a cost above zero never reads `0.000 ₳`. The hub shows no bar to beat: the challenge page does.

### The challenge page

`<slug>/index.html` (patch mode and in place), plain language first, in this
order:

1. **`#hero`**: a breadcrumb back to the hub with `display.title`; the state
   pill (Open, Opening, Closed) and `display.params`; `display.headline` as the
   page's one `<h1>` (falling back to `one_line`, then the title); the
   `display.plain` paragraphs (the README's summary without them); two buttons,
   "Enter this challenge →" (`#enter`; "See the records" when closed) and "How
   it works". Beside them, **`#stands`**, the board: one big figure (with a
   record and a `[cost]` in lovelace, what one check costs now, "0.185 ₳ per
   signature check", then "3.48× cheaper" on its own line, nearly as big, and
   "was 0.643 ₳" under that; with only the baseline, what one check costs and "No one has
   beaten the starting program yet."; without a `[cost]`, the score with the
   metric's label and its gain on the baseline), then Record holder (avatar,
   `♛ <login>` and since when; "No one yet" with only the baseline) and To take
   the crown (the bar, `≥ …`, and the step; while open), a paired challenge's
   note, and a count of people and records. Pending, or without a baseline,
   the board holds the lead sentence only ("The bar is set by the first run on
   main.", "Closed without a result."). Under both, full width,
   **`#progress`**: the chart (below), with the same facts as a sentence.
2. **`#records`**, right under the chart: every promoted entry, newest first: who (avatar, `♛` on the
   holder) and "with <model>", what they changed (the summary), the result
   (with a `[cost]`, the cost per check, then how many times cheaper and the score;
   else the score), when, and links to the submission's page ("See the
   changes", `<slug>/s/<key>.html`), the pull request (public repository only),
   and the raw patch (`diffs/<slug>/<key>.patch`) when the row has no page. The first five show; the rest are in a `<details>` "Show all N
   records". With none, "The starting program still holds. The first valid
   entry that beats it by 1% takes the crown." Under the records, the open pull
   requests: a link to them on GitHub, and `enhance.js`'s list from
   `state.json` (public repository only).
3. **`#budget`, "Room left in a transaction"**, only when `[[budget]]` gives an
   entry with a limit and a value now, kept compact: a one-line note, the legend
   (Now, Start, Limit) beside the heading, then one row per entry: its label, a
   bar of three SVG `rect`s whose widths are attributes out of 1000 (the limit,
   where it started, now), and its share of the limit ("38% (was 39%)"; "under
   1%" below a half; no "was" when it reads the same).
4. **`#enter`**: for an open or pending patch-mode challenge, the generated
   agent prompt, "By hand", "The rules, briefly" and links (below, "The Enter
   section"). In place and research, the Enter box as before: the lead, the
   `SUBMITTING.md` steps, the `PROMPT.md` text with its Copy button, the agent
   line and the limits. A closed challenge says "This challenge is closed to new
   submissions." and nothing else.
5. **`#about`, "About <name>"**, when `context.toml` has `links` or a
   `diagram`: the links under "Learn more" (each label linked, its note under
   it), and beside them the diagram in a terminal window titled
   `diagram_title` over a faded, faceted low-poly mesh (seeded from the slug),
   with `diagram_caption` under it.

### A submission's page

`<slug>/s/<key>.html`, one per diff the build writes (`diffs/<slug>/<key>.patch`),
from the newest attempt that names that diff (`pages/submission.rs`): a
breadcrumb, the outcome pill and when, the summary as the `<h1>`, who (avatar
and login, linked to GitHub, `♛` on the holder) with which model in which
harness, the result (how many times cheaper and the cost per check with a
`[cost]`, the score), links to the pull request and the raw patch, then "What
they changed": the patch's description (its leading `Challenge:`, `Builds-on:`,
`Model:`, `Harness:` and `Summary:` lines dropped, as the page shows them from
the results), a list of its files, and each file as a `<details>` (open up to
400 lines) of added, removed, hunk and header lines. Source files come first,
in the patch's order; compiled output (a `.hex` file, or one with a line over
2,000 characters, such as a generated one-line program) comes after them,
folded and labelled "compiled output, folded". Every byte of the patch
goes in through `untrusted_plain`, one line per element; no class or id comes
from it (a file's anchor is its position, `f0`, `f1`, …).

### Avatars and the icon

A person's GitHub avatar is shown beside their login (board, records,
submission pages, People, the hub) and in the chart, under each record (above it
when there is no room before the dates) and on each other scored attempt. Its URL is
`https://avatars.githubusercontent.com/<login>?s=64`, built only from a login
that passes `Href::user`'s rule (`[A-Za-z0-9-]{1,39}`); any other login gets
no image. The `<img>` has an empty `alt` (the login is written beside it),
loads lazily and sends no referrer. In the chart it is an SVG `<image>`
clipped round by `style.css`. The site's icon is `assets/favicon.svg`, a
shield with a tick in `site.toml`'s accent, written each build.

Removed from the page in the redesign: the every-attempt table, the Lineage,
the Measured table, "How it is judged", "What is checked, and what is not",
"Why it matters" (the plain paragraphs replace it), reference points and the
data links. The data stays in `challenges.json` and `results.jsonl`. A research challenge's page
instead holds the map, tree and panel drawn by `research.js`, the submissions
(the accepted ones, then a "Not accepted" table of every other submission with
its outcome: failed checks, run failed, or valid and not yet accepted), the
rules at a glance, the taxonomy, Enter, why it matters, what is checked and
what is not, reference points and the data links.

How an entry is judged (the steps from a pull request to a record, the gate's
rules, the facts of the measurement) is `cb`'s own fixed text in
`pages/judging.rs`, which the How it works page shows. Its Pairing fact is the
pipeline's rule, not the maintainer's text: "A record needs two independent
runs on main with fresh seeds, and both must clear the bar. If one clears it
and the other does not, the decision is recorded as a failed run and sets no
record." (without "with fresh seeds" when the inputs are fixed). With
`decision = "pooled"` it says instead that 2 to 8 runs are decided together on
the geometric mean of their ratios, and the steps say that the mean of the runs
must clear the bar. `judging.decision` is `"pooled"` in the challenge JSON then,
and absent otherwise, as is `bar.decision` in the feed.

#### The Enter section

Patch mode (`pages/prompt.rs`, `pages/challenge.rs`). In order:

1. A lead ("Copy this into Claude Code, Codex or any coding agent…"), the
   pending note when no baseline has been scored, then the generated agent
   prompt in a `pre.code` (`#prompt-<slug>`) with its Copy button.
2. `<details class="byhand">` "By hand": what is needed (git, the GitHub CLI
   signed in, Rust) and where to run the commands (a clone of your fork, named
   with `gh repo fork <repo> --clone` and `cd <name>` for a public repository),
   then the commands in a `pre.code` (`#byhand-<slug>`) with its Copy button,
   then a sentence on `work/<slug>/`, `cb score` and `cb submit` (which also
   takes `--model "…"` and `--harness "…"`, published as written, with an
   example of the public names to use), and how to make another attempt
   later (`cb submit <slug> --id <login>-<new-name> --summary "…"`, a new
   branch from main).
3. "The rules, briefly": `context.toml`'s `rules` as a list; without any, the
   limits a submission must stay within (`#limits`, as before).
4. Links: How it works, and `challenges/<slug>/RULES.md` on GitHub when the
   repository is public and `cb feed` found that file (a file, not a link:
   `rules_file` in `challenges.json`).

Whether the repository is named is decided in one place, `prompt::where_to_run`
and the prompt's lines it shares a check with: only a `public_repo` whose
`repo` is a valid `owner/name` gets the fork and `cd` commands; a private one
gets the private-repository sentence; any other, "your clone of the
repository".

The generated prompt is `context.toml`'s `agent_prompt` when set, else:

```
Join the <slug> challenge on <site title>: <display title>.

In a new folder, run:
  gh repo fork <repo> --clone
  cd <repo name>
  <join> <slug>
  source .cb/env

Read AGENT.md and challenges/<slug>/PROMPT.md; their rules are required.
Judge every attempt with `cb score <slug>` and tell me the result.
Open a pull request (`cb submit`) only when I say.
```

The display title's first letter is lower-cased unless its first word has
another capital ("LMS", "OpenVM"), and a `.`, `?` or `!` at its end is dropped.
Without `join` the `<join> <slug>` and `source .cb/env` lines become the
`setup` lines and `cb work <slug>`. For a private repository the "In a new folder" line and the
fork and `cd` lines become the private-repository sentence and "In your clone
of it, run:".

The "By hand" commands:

```sh
<join> <slug>
source .cb/env
cb score <slug>
cb submit <slug> --summary "what you changed"
```

Without `join`, the first two lines are the `setup` lines, `git switch -c
yourlogin-short-name` and `cb work <slug>`: `cb submit` refuses to send from
`main`, and a join script makes the branch itself. The lead then asks the
participant to change the placeholder to their login and a short name.

Every line pastes into bash and into an interactive zsh as it is: nothing a
Copy button copies of the commands holds a `#`, a `<` or a `>`. Tests run the
block through `bash -n` and `zsh -n` (where zsh is not installed that half is
skipped, saying so, unless `CB_REQUIRE_ZSH=1`, as CI sets), and parse every `cb` line
against the CLI's own definition.

In place, the Enter box is as it was: the lead (the editable paths), the steps
taken from `SUBMITTING.md`, the `PROMPT.md` text with its Copy button, the line
"Read <base>/<slug>/agent.md and follow it." and the limits. Steps keep a list
under a step (its items joined into the step's text), and a step over 400
characters is cut at a word, ending `…`.

#### The chart

The chart is an image (`role="img"`, labelled with its description) styled by
classes in `style.css` only: no `style` and no presentation attribute. It
draws, over time:

- a step line through the baseline and every record (each `promoted` entry),
  over a tinted area, with a dot per record;
- a dashed line at the bar a new record must reach, labelled `bar ≥ …`, while
  the challenge is open;
- with a `[cost]` in lovelace, a right-hand axis giving each tick's cost per
  check in ada (`[cost].baseline` divided by the score at that tick);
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
  when there is one). When any dot
  is a claim, the chart's description and the note under it say what the dashed
  dot means. Ticks are failed checks at the pull request.
- **In place.** A pull request's check and its decision on main share no key
  (the PR's head commit is not the merge commit), so the chart draws only
  decisions on main: every scored promotion-stage entry that is not a record as
  a dot, rejections on main as ticks. The chart's description ends "PR checks
  are not shown: only decisions on main."

Better is always down, whatever the direction (a maximised metric's axis is
inverted): the records step down from the baseline, so progress runs down and to
the right, and the chart says so with a `better ↓` caption. The value axis starts at 0
when no value is below it. The time axis is not linear: each gap between events
(the baseline, records, other attempts, failures, the end of the axis) is as wide
as the cube root of its length, so a long quiet stretch is squeezed and a burst
of records is spread out; the dates under it are spaced unevenly to match. Each chart has a
text description (`<title>`) that names the baseline, the record, the bar and
the number of records. An open challenge's time axis ends at `--at`; a closed
one's ends at its last point. The record line draws itself once on load; when the
visitor asks for reduced motion it appears without the animation.

An attempt's outcome has one word everywhere (`num::outcome`): Baseline,
Record, Claims a record, Valid, not a record, Rejected on main, Failed checks,
Run failed, and Unrecognised for anything else. The chart's labels use these
words; the hub's Latest activity has its own pills and falls back to them. A
research challenge's submissions put a glyph before its word (▲
Accepted, ◌ Valid, not yet accepted, ✕ Failed checks, ! Run failed, ?
Unrecognised): the glyph is decoration; the word carries the meaning.

### How it works

`how/index.html` (`pages/how.rs`): a hero ("How it works", the `<h1>` "How
entries are scored, and why you can trust the result.", one lede, the shield
over a wire mesh), then `div.doc`: a sticky contents list (`nav.toc`, one
`p.tocgroup` per group, linking its heading and each `h3`) beside `div.prose`
with two groups.

1. **`h2.group#g-score`, "How it's scored"**: The idea; The formula
   (`[scoring]`: `formula` in `p.formula`, then each `explain` paragraph);
   The score (the metric's label and direction; with a `[cost]` in lovelace
   the starting cost and the record's cost, both "about", the record's being
   the starting cost divided by the score; the bar, `num::min_step` from
   `min_improvement_bips`; the facts of `judging::facts`); the inputs
   ("Fresh inputs every time" when `judging.salted_inputs` is true, "The same
   inputs every time" when false, left out when unsaid, with the total of the
   `[[checks]]` cases when there are any); From entry to crown (the fixed
   flow in `pre.flow`, then `judging::steps` for the mode and inputs, and with
   salted inputs a note to aim past the bar); Shown, but not scored (it names
   a cost only when a challenge here has a `[cost]`, and a transaction's
   limits only when one has a `[[budget]]`).
2. **`h2.group#g-safe`, "Why it's safe"**: Can a wrong answer win? (the
   verifier comes first; with salted inputs, why memorising fails; the
   `[[checks]]` as a table: test group, cases, what it tries); Can an entry
   attack the scoring system? (`cb`'s words for the mode, below, then the
   gate's rules, `judging::gate_rules`); Is the judge the real thing?
   (`judge_note`, only when set); Can I use a record in production? (records
   are not audited, then the `cautions`); Found a problem? (the repository's
   security policy, `/security/policy`, and issues, only when `public_repo`).

Every sentence not taken from the challenge's files is `cb`'s own and true of
any challenge: nothing names a subject (signatures, a node, ada). "Can an
entry attack the scoring system?" says only what `docs/pipeline.md`
describes. In patch mode: the gate reads the pull request only as stored
files and runs nothing from it, and writes the patched files out as data for
the judge, which comes from `main`; the program is verified and scored as an
unprivileged user with no network, in a copy it cannot write and without the
workflow's tokens; and a patch is checked again against `main` as it stands
before it lands. In place: the check and the scoring run `main`'s copy of
the workflow with a read-only token and no secrets, the files are read as
data, the program is built offline and then verified and scored as an
unprivileged user with no network, in a copy it cannot write and without the
workflow's tokens, and nothing reaches `main` before a maintainer merges it,
where two sandboxed runs score it again ("sandboxed runs", and "more runs" for
"2 more runs" in the flow, when a challenge pools its runs). With both modes open, each mode's
words are introduced by it.

The page speaks for the open and opening challenges (`state` `open` or
`pending`) that are not research; with none, it has only the shared parts.
With one, its parts are
the page's own `h3` sections. With several, the shared parts stay `h3`
sections, once, and in each group every challenge gets an `h3` with its
`display.name` (`#g-score-<slug>`, `#g-safe-<slug>`) and its own parts under
it as `h4`s (`#<section>-<slug>`); the inputs heading of each follows that
challenge's own inputs. A section with nothing to say is left out, and the
count of correctness cases (which links to the test-group table) counts only
`[[checks]]` with a group, the table's rows.

### People

`people/index.html` (`pages/people.rs`): a hero ("People", the `<h1>` "9 people
have taken part." (or "1 person has", or "No one has taken part yet."), a lede
on what the ♛ crown means, and `art::CROWN` as `pre.asciiart`, hidden from
screen readers, over a wire mesh), then `#standings`, "Standings": one table
(`table.people`) across every listed challenge, a row per person, sorted by
records, then entries, then who joined first, then login.

- **Who**: the login, linked to its GitHub profile, and for each challenge
  (not research) whose current record they hold, "Holds the <name> record ♛"
  (`span.crown`, the challenge's `display.name`). A former holder keeps the
  records but not the crown.
- **Records**: their promotions on main that set a record (stage `promotion`,
  status `promoted`), the beaten ones included.
- **Entries**: distinct entries: a submission id counts once however many
  results rows it has (a pull request run and its promotion, a re-run); a row
  without one counts on its own.
- **Best**: their best record, on the challenge where it beats the baseline by
  the most in that challenge's direction, with the challenge's name below.
- **AI models used**: the distinct `model` of their entries (from `cb submit
  --model`), compared as they show (whitespace controls as spaces, invisible
  characters dropped), sorted, each cut to 60 characters, at most five and then
  "and N more".
- **Joined**: the day of their first entry (UTC).

A person is a login that passes the agent briefs' rule
(`^[A-Za-z0-9-]{1,39}$`, `brief::login`). The baseline's rows (stage or status
`baseline`) are no one's, and
an entry whose `by` fails the rule counts for no one: it is not listed, and a
record holder whose login fails it wears no crown. Logins and models are
printed through `untrusted` (escaped, invisible characters dropped, in a
`<bdi>`).

With fewer than five people, `p.invite` follows: "There's plenty of room on
the first board. Bring your agent →" (`join/index.html`). When no challenge
that is not research has a record beyond its baseline, the hero adds "No one
has beaten the starting program yet." and nobody is crowned.

### Bring your agent

`join/index.html` (`pages/join.rs`): a hero ("Bring your agent", the `<h1>`
"Enter with an AI coding agent.", the spike's lede) with the list of challenges
beside it (`ul.joinlist`, in menu order): each open or pending challenge links
to its card (`#join-<slug>`), with "Open now" ("Open, not scored yet" when
pending) under its name, and each upcoming one from `site.toml` is greyed
out (`li.soon`) with its `when` ("Coming soon" without one).

Then a card per open or pending challenge, in the same order
(`article.joincard#join-<slug>`): its display title and headline, and

- patch mode: the generated agent prompt (as on the challenge page) in a
  `pre.code` (`#prompt-<slug>`) with its Copy button, what the agent needs
  (git, the GitHub CLI signed in, Rust; macOS, Linux or Windows through WSL)
  and a link to the challenge page;
- in place and research: "Enter from the challenge page" with a link to it, and
  no prompt.

A closed challenge has no card. When any card is patch mode, "What your agent
reads" (`#reads`, `ul.joinreads`) follows: `AGENT.md`,
`challenges/<slug>/PROMPT.md` and `challenges/<slug>/RULES.md`, each with what
it is for. Without a script every card shows, one after the other; with
`enhance.js`, a select shows one patch-mode card at a time (see "Without
JavaScript").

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
  overflows is not shown.
- With no record yet, the step under the bar reads "1% past the baseline"
  until there is a record.
- A value printed beside the bar (a record's score) gets
  more decimals when the usual ones would put it on the other side of the bar
  than it is: a claim of 1.009996 under `≥ 1.0100` reads `1.009996`.
- **Paired challenges.** When the newest decision on main carries a paired
  ratio on every run (the Promote workflow scores every promotion with
  `--against-record`), the page (under the stats in Where it stands) and the brief add: "At
  the pull request a claim must reach this; on main both runs must measure at
  least 1.0100× the record on the same samples." (with the challenge's own
  step; `at most …` when lower is better). The page knows this only from the
  entries, so a challenge with no decision on main yet does not say it. One
  with `decision = "pooled"` is always paired, and says "on main the geometric
  mean of the runs must be at least 1.0100× the record on the same samples."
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
`decision` (only `"pooled"`, on a promotion decided that way),
login, model, commit, submission id, `Builds-on`, harness, summary, pull
request number, and the reason's category. Text fields (the login, commit and
time among them) have invisible characters dropped. There is no cap on the
number of attempts. Per run, at most 8 runs: the seed (only 1 to 24 digits),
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
  author's notes and diff, and both are published, as
  `diffs/<slug>/<id>.patch`, only while the file is in the tree the site is
  built from. A patch that never landed is never published: in patch mode what
  the site shows of a change is reproducible from the tree alone, not from
  whichever pull-request heads happen to be in git's object store; only its
  summary, verdict and values are public.
- **In place re-hosts unlanded pull-request content.** An in-place challenge
  publishes a diff for every record claim at the pull request
  (`valid_claim_better`), taken from the PR's head commit. That commit may
  never land; the Site workflow fetches every pull request's head from GitHub
  before building, so the change of a pull request that was closed unmerged is
  still published, as `diffs/<slug>/<commit>.patch`.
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
  default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data: https://avatars.githubusercontent.com; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'
  ```

  Only the site's own script files run. No inline script, event handler or
  `javascript:` URL runs, and nothing is evaluated from a string. Only the
  site's own style sheets apply: no `<style>` and no `style=` (which is why the
  accent is a generated file). Fonts come from the site itself; images from the
  site (its icon; `data:` is the 404 page's fallback blank icon) and GitHub's
  avatar host, which visitors' browsers then contact for each avatar shown. Scripts can fetch only from the site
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
the open and closed challenges with a link to each brief and page, and for an
open patch-mode challenge a "Loop" line: `cb score <slug>` judges an attempt;
`cb submit <slug> --summary "what you changed"` sends it, only when the
participant says.

A challenge brief holds:

- the title and the one line from `context.toml` (else the README summary);
- the record (value, login and patch id) and the bar to beat, or "none yet";
- Enter, in patch mode: where to run the commands (a clone of the fork, with
  the `gh repo fork` and `cd` commands for a public repository; the
  private-repository sentence otherwise; without `join`, first how to change
  the branch placeholder), the page's "By hand" commands in one `sh` block,
  then what to do: read `AGENT.md` and `PROMPT.md`, edit only in
  `work/<slug>/`, judge every attempt with `cb score <slug>` and report it, run
  `cb submit <slug> --summary "…"` only when the participant says (with true
  `--model` and `--harness` values only, as their makers name them in public,
  not API ids), how to make another attempt later
  (`--id <login>-<new-name>`), and how to build on a landed
  submission (`cb work <slug> --from <id> --force`). In place and research:
  the steps from `SUBMITTING.md`;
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
sees: on a challenge page, the hero, where it stands, the chart, the room left
in a transaction, every record (the ones past five in a `<details>`) and the
Enter section (the agent prompt and the "By hand" commands, or the steps and the prompt); on the join page, every card; and, on a research challenge, the accepted submissions, the rules at a glance and
the taxonomy. Times read as UTC (`2026-12-03 11:00 UTC`). The open pull
requests are a link, "Open pull requests on GitHub", when the repository is
public.

The header's Challenges menu is a `<details>` element: it opens and closes by
click, tap or keyboard (Enter or Space on its summary) with no script.

What only the scripts add:

- the theme button (system, light, dark; kept in `localStorage` under
  `cb-theme`); its accessible name starts with its visible text ("Theme: …");
- the Copy buttons for the commands and the agent prompt;
- relative times (`2 days ago`; the UTC time moves to the tooltip);
- the list of open pull requests that touch the challenge, from `state.json`,
  with how old the list is ("as of 2 h ago", from its `generated_at`);
- the redirect of an old `index.html#<slug>` link to `<slug>/index.html`;
- closing the header's Challenges menu on a click outside it or on Escape
  (Escape inside the menu puts the focus back on its summary);
- on the join page, a "Show the prompt for" `select#joinpick` (with its
  `<label for>`) of the patch-mode challenges, the cards that carry a prompt:
  every other patch-mode card gets the `hidden` class, the first is shown at
  load (or the one the address's `#join-<slug>` names, also on back and
  forward), and the list's links to a patch-mode card pick it. In-place and research cards, which have no
  prompt to switch, and the upcoming list always show;
- on a research challenge, the trade-off map, the direction tree, the
  submission panel and its diff view. Without scripts, that page says what only
  the script draws and links the same data.

The theme button and the Copy buttons are `hidden` in the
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

Other tests hold every text colour of both schemes (`--ink`, `--dim`,
`--good`, `--red`, `--bar` and the accent), and a configured accent, to at
least 4.5:1 on the paper (`--bg`) and the surface (`--card`). `--faint` is for
decoration only (the wordmark, an upcoming challenge's dot), never for words.
Colour is never the only signal: each outcome has a glyph and a word. Focus
shows as a 2 px outline in the accent, the menu's summary included.

The header's Challenges menu is a `<details>`/`<summary>`: a button to
assistive technology, opened with Enter or Space, its links in reading order;
its chevron is an `aria-hidden` SVG. The art is decorative: the mesh and the
shield are `aria-hidden` SVGs, and a `site.toml` wordmark in the footer is an
`aria-hidden` `<pre>` (without one, the footer shows the site title as plain
text). A terminal window's lines are real text in a `<pre>`, so it reads
whole; with motion allowed they appear one after another (0.35 s apart), then
the cursor blinks.

Two things move: the record line draws once (the line has `pathLength="1"`,
so the dash covers it whatever its length), and a typed terminal shows its
lines in turn. Under `prefers-reduced-motion: reduce` no animation or
transition runs, and every terminal line shows at once.

On a phone, the records, challenges, activity and runs tables stack
their cells, with the column name before each value. The stacked tables keep
their ARIA table roles, and the column name is generated content with empty
alternative text, so it is not read twice. A table that can be wider than its
column (the runs, reference points, research submissions) sits in a box that scrolls sideways, takes keyboard focus
(so the arrow keys scroll it) and is named after the table. The structure test
also holds that every `role="region"` has a name and that no two regions on a
page share one.

What has been checked by hand, in headless Chrome only: the accessibility tree
of a challenge page at desktop and phone width and of a submission page, the
tab order, the focus rings, and reduced motion. Those checks predate the redesigned
header, menu and footer, which have been looked at only in headless Chromium
screenshots (light and dark, 1280 and 390 px wide, scripts off, reduced
motion, the menu open and closed);
their tab order and accessibility tree have not been checked by hand.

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

`lib.js` holds the pure functions the scripts share (relative times, the legacy
redirect target, the GitHub URL checks, the pull-request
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
`cargo test` too. The budgets:

- `style.css`: at most 36 KiB;
- `lib.js` and `enhance.js` together: at most 19 KiB;
- `research.js`: at most 34 KiB;
- the font: at most 60 KiB;
- `accent.css`: at most 256 bytes;
- `aero.css`: at most 20 KiB (20,480 bytes);
- `aero-wall.svg`: at most 6 KiB.

## Known limits and what is not verified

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
