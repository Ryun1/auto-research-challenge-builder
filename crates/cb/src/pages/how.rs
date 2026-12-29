//! The How it works page (`how/index.html`): a hero, then a sticky contents list beside two
//! groups, "How it's scored" (`#g-score`) and "Why it's safe" (`#g-safe`), as the spike's
//! `how()` lays them out.
//!
//! Every fixed sentence is `cb`'s own and true of any challenge: the steps from a pull
//! request to a record and the facts of the measurement come from `judging`, and the bar from
//! `min_improvement_bips` (`num::min_step`). What is particular to a challenge comes only from
//! its data (mode, `judging.salted_inputs`, the step, the cost) and its `context.toml`
//! (`scoring`, `checks`, `judge_note`, `cautions`, `display.name`), as repository text through
//! `untrusted_plain`.
//!
//! The page covers the open (and opening) challenges that are not research; with none, every
//! listed one that is not research. With one, its own parts sit in the page's sections (h3).
//! With several, the shared parts stay h3 sections, once, and each challenge gets an h3 with
//! its name in each group, its own parts under it as h4s.

use serde_json::Value;

use super::art;
use super::challenge::{better_words, code_text, metric_label, public_repo};
use super::config::SiteConfig;
use super::data::{ada, ada_cost, display_name};
use super::html::{
    a, caption, el, stack_cell, stack_col, stack_row, stack_row_head, stack_table, text,
    untrusted_plain, Href, Html,
};
use super::hub::has_record;
use super::{judging, num};

pub(crate) const TITLE: &str = "How it works";
pub(crate) const DESCRIPTION: &str = "How entries are scored, and why you can trust the result.";

const LEDE: &str = "One number decides each challenge, measured by the main repository's own judge. And two promises: a program that fails the challenge's checks can't take the record, and nothing in your pull request decides how it is judged.";

/// From entry to crown, as the spike draws it: `(class, text)`, where the class is `""` for
/// plain text, `"b"` for a `<b>` and otherwise a `<span>`'s. "2 more runs", not "2 fresh
/// runs": a challenge whose inputs are fixed draws no fresh ones; and a run that misses the
/// bar is recorded (in place it is also reverted), so "(recorded)", not "(still credited)".
const FLOW: [(&str, &str); 20] = [
    ("", " "),
    ("b", "your PR"),
    ("", " ──▶ "),
    ("b", "checked"),
    ("", " ──▶ "),
    ("b", "scored"),
    ("", " ──▶ "),
    ("b", "added to main"),
    ("", " ──▶ "),
    ("b", "2 more runs"),
    ("", " ──▶ "),
    ("flow-crown", "♛ record"),
    ("", "\n               │            │                              │\n               ▼            ▼                              ▼\n          "),
    ("flow-no", "✗ refused"),
    ("", "    "),
    ("flow-ok", "a claim"),
    ("", "                  "),
    ("flow-no", "✗ not past the bar"),
    ("", "\n        "),
    ("flow-aside", "(push again)  (posted on PR)               (recorded)"),
];

/// [`FLOW`]'s step on main when a challenge pools its runs: how many is its workflow's choice.
/// The arrow after it takes up the two characters, so the drawing below stays in line.
const MORE_RUNS: [(&str, &str); 2] = [("b", "more runs"), ("", " ────▶ ")];

/// "Can an entry attack the scoring system?" in patch mode, from `docs/pipeline.md`: `cb gate`
/// reads the PR head only as git objects and runs nothing from it, and exports the patched
/// tree to `candidate/`; the judge always comes from main; verify and score run as `nobody`
/// with no network in a copy it cannot write, with `*TOKEN*` variables stripped; the workflow
/// that lands a patch re-gates it against main's current tip just before it commits it.
const ATTACK_PATCH: &str = "The gate reads your pull request only as stored files and runs nothing from it; it writes your patched files out as data for the judge, which comes from the main repository. Your program is verified and scored as an unprivileged user with no network, in a copy it cannot write, with the workflow's tokens removed. A patch is checked again against main as it stands before it lands.";

/// The same in place, from `docs/pipeline.md`: the Submission workflow runs main's copy with a
/// read-only token and no secrets; the gate exports the editable files as data; the build is
/// offline; verify and score run as `nobody` with no network in a copy it cannot write, with
/// `ACTIONS_*`, `GITHUB_*` and `*TOKEN*` stripped; nothing lands before a merge; Promote's two
/// runs are sandboxed.
const ATTACK_INPLACE: &str = "The judge always comes from the main repository, never from your pull request: the check and the scoring run main's own copy of the workflow, with a read-only token and no secrets. The check reads your files as data. Your program is built offline, then run to be verified and scored as an unprivileged user with no network, in a copy it cannot write, with the workflow's tokens removed from its environment. Nothing reaches main until a maintainer merges it, and there it is scored again in two sandboxed runs.";

/// One section of a group: its id and heading, the part every challenge shares and the part
/// for one challenge.
struct Section {
    id: &'static str,
    title: &'static str,
    shared: Option<Html>,
    /// The challenge's own part, given the suffix of its ids: `-<slug>` with several
    /// challenges, empty with one.
    own: fn(&Value, &str) -> Option<Html>,
    /// The heading of a challenge's own part when it differs from `title` (the inputs).
    own_title: Option<fn(&Value) -> &'static str>,
}

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// A string that is not blank.
fn set(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.trim().is_empty())
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn p(body: Html) -> Html {
    el("p", &[], body)
}

fn none(_: &Value, _: &str) -> Option<Html> {
    None
}

/// The challenges the page speaks for: the open and opening ones (`state` `open` or
/// `pending`) that are not research. With none, the page says only what is shared.
fn covered(data: &Value) -> Vec<&Value> {
    arr(&data["challenges"])
        .iter()
        .filter(|c| {
            c["type"] != "research" && matches!(c["state"].as_str(), Some("open" | "pending"))
        })
        .collect()
}

/// The flow from entry to crown, `pre.flow`.
fn flow(cs: &[&Value]) -> Html {
    let mut steps = FLOW;
    if cs.iter().any(|c| judging::pooled(c)) {
        let at = FLOW.iter().position(|s| s.1 == "2 more runs");
        if let Some(at) = at {
            steps[at..at + 2].copy_from_slice(&MORE_RUNS);
        }
    }
    let body = Html::concat(steps.iter().map(|(class, t)| match *class {
        "" => text(t),
        "b" => el("b", &[], text(t)),
        class => el("span", &[("class", class)], text(t)),
    }));
    el("pre", &[("class", "flow"), ("tabindex", "0")], body)
}

// ---- How it's scored ----

/// The formula and its explanation, from `[scoring]`.
fn formula(c: &Value, _: &str) -> Option<Html> {
    let s = &c["context"]["scoring"];
    let f = set(&s["formula"])?;
    let mut out = el("p", &[("class", "formula")], untrusted_plain(f));
    for e in arr(&s["explain"]).iter().filter_map(set) {
        out.push(p(untrusted_plain(e)));
    }
    Some(out)
}

/// What the score is and which way is better; with a `[cost]` in lovelace, what it costs
/// (about, as worked out from the score); the bar; the facts of the measurement.
fn score(c: &Value, _: &str) -> Option<Html> {
    let mut out = p(Html::concat([
        text("The score is the "),
        untrusted_plain(&metric_label(c)),
        text(&format!(", and {}.", better_words(c))),
    ]));
    if let Some((now, was)) = ada_cost(c) {
        let per = set(&c["cost"]["per"]).map_or_else(|| text("check"), untrusted_plain);
        let mut cost = text(&format!(
            "The starting program costs about {} per ",
            ada(was)
        ));
        cost.push(per.clone());
        cost.push(text("."));
        if has_record(c) {
            let v = num::minus(&num::value_text(c, c["record"]["value"].as_f64()));
            cost.push(text(&format!(
                " The record's score of {v} means about {} per ",
                ada(now)
            )));
            cost.push(per);
            cost.push(text(", the starting cost divided by the score."));
        }
        out.push(p(cost));
    }
    out.push(p(text(&format!(
        "The bar for a new record: {}.",
        num::min_step(c)
    ))));
    let facts = judging::facts(c);
    out.push(el(
        "dl",
        &[("class", "facts")],
        Html::concat(facts.into_iter().map(|(k, v)| {
            el(
                "div",
                &[],
                Html::concat([el("dt", &[], text(k)), el("dd", &[], v)]),
            )
        })),
    ));
    Some(out)
}

/// The `[[checks]]` with a group: the rows of the test-group table.
fn checks(c: &Value) -> Vec<&Value> {
    arr(&c["context"]["checks"])
        .iter()
        .filter(|k| set(&k["group"]).is_some())
        .collect()
}

/// The sum of the cases of [`checks`], when there are any: the table they point to is then
/// on the page.
fn cases(c: &Value) -> Option<u64> {
    let n: u64 = checks(c).iter().filter_map(|k| k["cases"].as_u64()).sum();
    (n > 0).then_some(n)
}

/// Whether the inputs are salted: `Some(true)`, fixed: `Some(false)`, or unsaid.
fn salted(c: &Value) -> Option<bool> {
    c["judging"]["salted_inputs"].as_bool()
}

/// Fresh or fixed inputs, and the correctness cases that come first.
fn inputs(c: &Value, sfx: &str) -> Option<Html> {
    let mut out = p(text(if salted(c)? {
        "Each run draws new inputs from a fresh random seed, so there's no fixed test to memorise."
    } else {
        "Every run uses the same fixed inputs."
    }));
    if let Some(n) = cases(c) {
        let id = format!("y-wrong{sfx}");
        let mut s = text(&format!(
            "Before it is measured, your program must answer all {n} correctness cases (see "
        ));
        s.push(a(
            Href::fragment_id(&id).as_ref(),
            text("can a wrong answer win?"),
        ));
        s.push(text(" below)."));
        out.push(p(s));
    }
    Some(out)
}

/// The steps from a pull request to a record, for the challenge's mode and inputs.
fn steps(c: &Value, _: &str) -> Option<Html> {
    let mut out = el(
        "ol",
        &[],
        Html::concat(
            judging::steps(c)
                .into_iter()
                .map(|s| el("li", &[], text(s))),
        ),
    );
    if salted(c) == Some(true) {
        out.push(el(
            "p",
            &[("class", "note")],
            text("A claim that only just clears the bar can miss on the confirming runs. Aim comfortably past it."),
        ));
    }
    Some(out)
}

// ---- Why it's safe ----

/// Fresh inputs, then the test groups from `[[checks]]`.
fn wrong(c: &Value, _: &str) -> Option<Html> {
    let mut out = Html::default();
    if salted(c) == Some(true) {
        out.push(p(text(
            "Every run draws fresh inputs, so a program that's right only on examples it has seen will fail.",
        )));
    }
    let checks = checks(c);
    if !checks.is_empty() {
        out.push(p(text(
            "Each group of tests is there to catch one kind of shortcut:",
        )));
        let cols = Html::concat(
            ["Test group", "Cases", "What it tries"]
                .into_iter()
                .map(|h| stack_col(text(h))),
        );
        let rows = Html::concat(checks.iter().map(|k| {
            let n = k["cases"]
                .as_u64()
                .map_or_else(String::new, |n| n.to_string());
            stack_row(
                &[],
                Html::concat([
                    stack_row_head(untrusted_plain(str_of(&k["group"]))),
                    stack_cell("Cases", "num", text(&n)),
                    stack_cell("What it tries", "", untrusted_plain(str_of(&k["catches"]))),
                ]),
            )
        }));
        out.push(stack_table(
            "checks",
            caption(text("The test groups"), false),
            cols,
            rows,
        ));
    }
    (!out.is_empty()).then_some(out)
}

/// The gate's rules for the challenge's mode.
fn attack(c: &Value, _: &str) -> Option<Html> {
    let mut out = p(text("Before anything is scored, the gate checks that:"));
    out.push(el(
        "ul",
        &[],
        Html::concat(
            judging::gate_rules(c)
                .iter()
                .map(|r| el("li", &[], code_text(r))),
        ),
    ));
    Some(out)
}

/// `judge_note`.
fn judge(c: &Value, _: &str) -> Option<Html> {
    set(&c["context"]["judge_note"]).map(|n| p(untrusted_plain(n)))
}

/// The cautions, "what the score leaves out".
fn cautions(c: &Value, _: &str) -> Option<Html> {
    let list = judging::cautions(c);
    if list.is_empty() {
        return None;
    }
    let mut out = p(text("What the score leaves out:"));
    out.push(el(
        "ul",
        &[],
        Html::concat(list.iter().map(|t| el("li", &[], untrusted_plain(t)))),
    ));
    Some(out)
}

/// The shared paragraph of "Can an entry attack the scoring system?", for the modes of
/// `cs`: one mode's words as they are; both, each introduced by its mode. None with none.
fn attack_shared(cs: &[&Value]) -> Option<Html> {
    let patch = cs.iter().any(|c| c["submission_mode"] == "patch");
    let inplace = cs.iter().any(|c| c["submission_mode"] != "patch");
    let pooled = cs.iter().any(|c| judging::pooled(c));
    let attack_inplace = if pooled {
        ATTACK_INPLACE.replace("in two sandboxed runs", "in sandboxed runs")
    } else {
        ATTACK_INPLACE.to_string()
    };
    match (patch, inplace) {
        (true, true) => Some(Html::concat([
            p(text(&format!(
                "For a challenge that takes a patch file: {ATTACK_PATCH}"
            ))),
            p(text(&format!(
                "For a challenge whose files you change in place: {attack_inplace}"
            ))),
        ])),
        (true, false) => Some(p(text(ATTACK_PATCH))),
        (false, true) => Some(p(text(&attack_inplace))),
        (false, false) => None,
    }
}

/// "Found a problem?": the security policy and the issues, when the repository is public.
fn report(cfg: &SiteConfig) -> Option<Html> {
    let (_, r) = public_repo(cfg)?;
    let security = Href::github(&format!("https://github.com/{r}/security/policy"))?;
    let issue = Href::github(&format!("https://github.com/{r}/issues/new/choose"))?;
    Some(p(Html::concat([
        text("If you find a wrong program that passes, or a judge bug that could change a result, please report it privately through the "),
        a(Some(&security), text("security policy")),
        text(". For anything else, "),
        a(Some(&issue), text("open an issue")),
        text("."),
    ])))
}

// ---- The page ----

/// One group: `h2.group#<gid>`, then its sections (see the module's doc). Adds its entries to
/// `toc` under a `p.tocgroup`.
fn group(
    gid: &'static str,
    heading: &'static str,
    first: bool,
    sections: &[Section],
    cs: &[&Value],
    toc: &mut Html,
) -> Html {
    let class = if first { "group first" } else { "group" };
    let mut out = el("h2", &[("class", class), ("id", gid)], text(heading));
    let mut items = Html::default();
    let mut entry = |id: &str, label: Html| {
        if let Some(h) = Href::fragment_id(id) {
            items.push(el("li", &[], a(Some(&h), label)));
        }
    };
    if cs.len() <= 1 {
        for s in sections {
            let mut body = s.shared.clone().unwrap_or_default();
            if let Some(own) = cs.first().and_then(|c| (s.own)(c, "")) {
                body.push(own);
            }
            if body.is_empty() {
                continue;
            }
            out.push(el("h3", &[("id", s.id)], text(s.title)));
            out.push(body);
            entry(s.id, text(s.title));
        }
    } else {
        for s in sections {
            if let Some(shared) = &s.shared {
                out.push(el("h3", &[("id", s.id)], text(s.title)));
                out.push(shared.clone());
                entry(s.id, text(s.title));
            }
        }
        for c in cs {
            // Each id of a challenge's own is suffixed with its slug.
            let sfx = format!("-{}", str_of(&c["slug"]));
            let mut own = Html::default();
            for s in sections {
                if let Some(body) = (s.own)(c, &sfx) {
                    let id = format!("{}{sfx}", s.id);
                    let title = s.own_title.map_or(s.title, |t| t(c));
                    own.push(el("h4", &[("id", &id)], text(title)));
                    own.push(body);
                }
            }
            if own.is_empty() {
                continue;
            }
            let id = format!("{gid}{sfx}");
            let name = untrusted_plain(display_name(c));
            out.push(el("h3", &[("id", &id)], name.clone()));
            out.push(own);
            entry(&id, name);
        }
    }
    let mut label = el(
        "p",
        &[("class", "tocgroup")],
        a(Some(&Href::fragment(gid)), text(heading)),
    );
    label.push(el("ul", &[], items));
    toc.push(label);
    out
}

/// "Shown, but not scored": what a page shows beside the score, naming a cost or a
/// transaction's limits only when a challenge here has one (`cost`, `budget`).
fn not_scored(cs: &[&Value]) -> Html {
    let cost = cs.iter().any(|c| !c["cost"].is_null());
    let budget = cs.iter().any(|c| !arr(&c["budget"]).is_empty());
    let shown = match (cost, budget) {
        (true, true) => "A challenge's page can show more than its score: a cost worked out from the score, or how much of a transaction's limits the program takes.",
        (true, false) => "A challenge's page can show more than its score, such as a cost worked out from the score.",
        (false, true) => "A challenge's page can show more than its score, such as how much of a transaction's limits the program takes.",
        (false, false) => "A challenge's page can show figures beside its score.",
    };
    p(text(&format!(
        "{shown} These are there for context. Only the score decides a record."
    )))
}

/// The heading of the inputs section: fresh when every challenge's are salted, the same when
/// every one's are fixed, else plain.
fn inputs_title(cs: &[&Value]) -> &'static str {
    if !cs.is_empty() && cs.iter().all(|c| salted(c) == Some(true)) {
        "Fresh inputs every time"
    } else if !cs.is_empty() && cs.iter().all(|c| salted(c) == Some(false)) {
        "The same inputs every time"
    } else {
        "The inputs"
    }
}

/// The `<main>` of the How it works page: the hero (an eyebrow, the `<h1>`, the lede, the
/// shield over a wire mesh), then `div.doc`: `nav.toc` and `div.prose` with the two groups.
pub(crate) fn how_page(data: &Value, cfg: &SiteConfig) -> Html {
    let cs = covered(data);
    let scored = [
        Section {
            id: "s-idea",
            title: "The idea",
            shared: Some(p(text("Each challenge comes down to one number, its score. The judge comes from the main repository, never from your pull request: it checks that your program is correct, then measures it and compares it with the record. The best score confirmed on main holds the record."))),
            own: none,
            own_title: None,
        },
        Section {
            id: "s-formula",
            title: "The formula",
            shared: None,
            own: formula,
            own_title: None,
        },
        Section {
            id: "s-score",
            title: "The score",
            shared: None,
            own: score,
            own_title: None,
        },
        Section {
            id: "s-inputs",
            title: inputs_title(&cs),
            shared: None,
            own: inputs,
            own_title: Some(|c| inputs_title(&[c])),
        },
        Section {
            id: "s-steps",
            title: "From entry to crown",
            shared: Some(flow(&cs)),
            own: steps,
            own_title: None,
        },
        Section {
            id: "s-not",
            title: "Shown, but not scored",
            shared: Some(not_scored(&cs)),
            own: none,
            own_title: None,
        },
    ];
    let safe = [
        Section {
            id: "y-wrong",
            title: "Can a wrong answer win?",
            shared: Some(p(text("No. The challenge's verifier checks every entry before it is scored, and an entry that fails is rejected with no score."))),
            own: wrong,
            own_title: None,
        },
        Section {
            id: "y-attack",
            title: "Can an entry attack the scoring system?",
            shared: attack_shared(&cs),
            own: attack,
            own_title: None,
        },
        Section {
            id: "y-judge",
            title: "Is the judge the real thing?",
            shared: None,
            own: judge,
            own_title: None,
        },
        Section {
            id: "y-use",
            title: "Can I use a record in production?",
            shared: Some(el(
                "p",
                &[("class", "note")],
                text("Not as it is. Records aren't audited. Treat a record as a fast starting point for a proper review."),
            )),
            own: cautions,
            own_title: None,
        },
        Section {
            id: "y-report",
            title: "Found a problem?",
            shared: report(cfg),
            own: none,
            own_title: None,
        },
    ];
    let mut toc = Html::default();
    let mut prose = group("g-score", "How it's scored", true, &scored, &cs, &mut toc);
    prose.push(group(
        "g-safe",
        "Why it's safe",
        false,
        &safe,
        &cs,
        &mut toc,
    ));

    let mut copy = el("p", &[("class", "params")], text(TITLE));
    copy.push(el("h1", &[], text(DESCRIPTION)));
    copy.push(el("p", &[("class", "intro")], text(LEDE)));
    let mut art = art::mesh(800, 520, 12, 8, art::seed("how"), art::Mode::Wire, "bgmesh");
    art.push(art::shield(art::seed("how shield")));
    let hero = el(
        "section",
        &[("class", "hero")],
        Html::concat([el("div", &[], copy), el("div", &[("class", "art")], art)]),
    );
    let doc = el(
        "div",
        &[("class", "doc")],
        Html::concat([
            el("nav", &[("class", "toc"), ("aria-label", "Contents")], toc),
            el("div", &[("class", "prose")], prose),
        ]),
    );
    Html::concat([hero, doc])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::layout::{check_links, fixture_site, structure_problems, walk_html};
    use serde_json::json;

    /// The fixture site, built into scratch dir `name`: its `how/index.html`, its data and
    /// the fixture's `site.toml`.
    fn fixture(name: &str) -> (String, Value, SiteConfig) {
        let (out, data) = fixture_site(name);
        assert_eq!(
            check_links(&out, "https://ryun1.github.io/cardano-pq-challenges"),
            Vec::<String>::new()
        );
        let page = std::fs::read_to_string(out.join("how/index.html")).unwrap();
        let _ = std::fs::remove_dir_all(&out);
        let cfg = crate::pages::config::load(&crate::pages::fixture::pq_repo());
        (page, data, cfg)
    }

    fn render(data: &Value, cfg: &SiteConfig) -> String {
        let _ = crate::pages::html::dropped_attrs();
        let s = how_page(data, cfg).as_str().to_string();
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
        for bad in ["NaN", "undefined", ">null<", "inf<", "inf ₳"] {
            assert!(!s.contains(bad), "{bad} in {s}");
        }
        s
    }

    /// The whole page, with the layout, for `structure_problems`.
    fn document(data: &Value, cfg: &SiteConfig) -> String {
        crate::pages::how_doc(data, cfg, "2026-12-05T00:00:00Z")
    }

    /// A challenge with none of the published display fields: in place, fixed inputs.
    fn bare(slug: &str, mode: &str, salted: bool) -> Value {
        json!({"slug": slug, "type": "resource", "status": "open", "state": "open",
            "submission_mode": mode, "direction": "minimise", "metric": "instructions",
            "min_improvement_bips": 100, "max_bytes": 4096, "max_patch_bytes": 1024,
            "judging": {"salted_inputs": salted}, "baseline": {"value": 10.0},
            "record": null, "to_beat": 9.9, "attempts": [], "context": {},
            "display": {"name": slug}, "cost": null, "budget": []})
    }

    /// Every id an `<h3 id="…">` carries.
    fn h3_ids(s: &str) -> Vec<&str> {
        s.match_indices("<h3 id=\"")
            .map(|(i, _)| {
                let v = &s[i + 8..];
                &v[..v.find('"').unwrap()]
            })
            .collect()
    }

    #[test]
    fn how_page_has_both_groups_and_the_safe_anchor() {
        let (page, _, _) = fixture("how-groups");
        assert_eq!(structure_problems(&page), Vec::<String>::new());
        assert!(
            page.contains("<h2 class=\"group first\" id=\"g-score\">How it&#39;s scored</h2>"),
            "{page}"
        );
        assert!(
            page.contains("<h2 class=\"group\" id=\"g-safe\">Why it&#39;s safe</h2>"),
            "{page}"
        );
        let toc = &page[page.find("<nav class=\"toc\"").unwrap()..];
        let toc = &toc[..toc.find("</nav>").unwrap()];
        assert!(
            toc.contains("href=\"#g-score\"") && toc.contains("href=\"#g-safe\""),
            "{toc}"
        );
        // The contents list names every section, in order, and the groups come in order.
        let ids = h3_ids(&page);
        assert_eq!(
            ids,
            [
                "s-idea",
                "s-formula",
                "s-score",
                "s-inputs",
                "s-steps",
                "s-not",
                "y-wrong",
                "y-attack",
                "y-judge",
                "y-use",
                "y-report"
            ],
            "{page}"
        );
        for id in &ids {
            assert!(
                toc.contains(&format!("href=\"#{id}\"")),
                "{id} not in {toc}"
            );
        }
        assert!(page.find("id=\"g-score\"") < page.find("id=\"g-safe\""));
        // One challenge: its sections are the page's own, with no name heading.
        assert!(!page.contains("<h4"), "{page}");
        // The flow from entry to crown, in its `<pre>`.
        assert!(page.contains("<pre class=\"flow\""), "{page}");
        assert!(page.contains("♛ record"), "{page}");
    }

    #[test]
    fn how_page_never_says_front_running() {
        let (out, _) = fixture_site("how-front-fixture");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
        let out2 = crate::paths::scratch("how-front-builder");
        crate::pages::write(&root, &out2, &[], "2026-12-05T00:00:00Z", "https://x").unwrap();
        let mut pages = walk_html(&out);
        pages.extend(walk_html(&out2));
        assert!(pages.iter().any(|p| p.ends_with("how/index.html")));
        for p in &pages {
            let t = std::fs::read_to_string(p).unwrap().to_lowercase();
            for bad in ["front-run", "front run"] {
                assert!(!t.contains(bad), "{bad} in {}", p.display());
            }
        }
        // The builder's How it works page: in place, and the repository is private.
        let how = std::fs::read_to_string(out2.join("how/index.html")).unwrap();
        assert_eq!(structure_problems(&how), Vec::<String>::new());
        assert!(!how.contains("id=\"y-report\""), "{how}");
        let _ = std::fs::remove_dir_all(&out);
        let _ = std::fs::remove_dir_all(&out2);
    }

    #[test]
    fn how_page_uses_checks_and_formula_when_present_and_omits_them_when_not() {
        let (_, data, cfg) = fixture("how-checks");
        let s = render(&data, &cfg);
        assert!(
            s.contains("<p class=\"formula\">fee = memory × 0.0577 + compute × 0.0000721 + bytes × 15  (lovelace)</p>"),
            "{s}"
        );
        assert!(
            s.contains("Size is paid every time the program runs"),
            "{s}"
        );
        // The test groups: a row each, the cases a number.
        assert!(s.contains("<table class=\"checks stack\""), "{s}");
        assert!(s.contains("Valid signatures</th>"), "{s}");
        assert!(s.contains(">87</td>"), "{s}");
        assert!(s.contains("one byte of the public key changed"), "{s}");
        // 16 + 7 + 21 + 30 + 8 + 87 + 48 cases.
        assert!(s.contains("all 217 correctness cases"), "{s}");
        // The judge's note and the cautions, from context.toml.
        assert!(s.contains("faithful re-implementation"), "{s}");
        assert!(s.contains("a real validator adds its own costs"), "{s}");
        // The cost is "about" beside the formula; the bar from min_improvement_bips.
        assert!(s.contains("about 0.643 ₳"), "{s}");
        assert!(s.contains("1% past the record"), "{s}");
        // Without them: no formula, no table, no judge section; the generic text stays.
        let mut bare_data = data.clone();
        for c in bare_data["challenges"].as_array_mut().unwrap() {
            let x = &mut c["context"];
            x["scoring"] = Value::Null;
            x["checks"] = json!([]);
            x["judge_note"] = json!("");
            x["cautions"] = json!([]);
        }
        let b = render(&bare_data, &cfg);
        for gone in [
            "id=\"s-formula\"",
            "class=\"formula\"",
            "<table",
            "id=\"y-judge\"",
            "correctness cases",
        ] {
            assert!(!b.contains(gone), "{gone} in {b}");
        }
        for kept in [
            "id=\"s-idea\"",
            "id=\"s-score\"",
            "id=\"y-wrong\"",
            "id=\"y-use\"",
            "Records aren&#39;t audited",
        ] {
            assert!(b.contains(kept), "{kept} not in {b}");
        }
    }

    #[test]
    fn found_a_problem_only_with_a_public_repo() {
        let (_, data, mut cfg) = fixture("how-report");
        let s = render(&data, &cfg);
        assert!(s.contains("id=\"y-report\""), "{s}");
        assert!(
            s.contains("href=\"https://github.com/Ryun1/cardano-pq-challenges/security/policy\""),
            "{s}"
        );
        cfg.public_repo = false;
        let s = render(&data, &cfg);
        assert!(
            !s.contains("id=\"y-report\"") && !s.contains("/security"),
            "{s}"
        );
        cfg.public_repo = true;
        cfg.repo = None;
        let s = render(&data, &cfg);
        assert!(!s.contains("id=\"y-report\""), "{s}");
    }

    /// With several open challenges, each challenge's own sections sit under an h3 with its
    /// name, as h4s; the shared sections stay h3s, once.
    #[test]
    fn several_challenges_get_a_heading_each() {
        let cfg = SiteConfig::default();
        let mut two = bare("two-b", "inplace", true);
        two["display"]["name"] = json!("Two <b>");
        two["context"]["judge_note"] = json!("Two's own judge.");
        two["context"]["checks"] = json!([{"group": "Edges", "cases": 4}]);
        // A check without a group is no row of the table: its cases are not counted, so
        // nothing links to a table that is not there.
        let mut one = bare("one-a", "inplace", false);
        one["context"]["checks"] = json!([{"group": " ", "cases": 5}]);
        let data = json!({"challenges": [one, two]});
        let page = document(&data, &cfg);
        assert_eq!(structure_problems(&page), Vec::<String>::new());
        // Every link within the page lands on an id it has.
        for (i, _) in page.match_indices("href=\"#") {
            let v = &page[i + 7..];
            let id = &v[..v.find('"').unwrap()];
            assert!(
                page.contains(&format!("id=\"{id}\"")),
                "#{id} has no target"
            );
        }
        assert!(page.contains("all 4 correctness cases"), "{page}");
        assert!(page.contains("href=\"#y-wrong-two-b\""), "{page}");
        assert!(
            !page.contains("all 5 correctness") && !page.contains("#y-wrong-one-a"),
            "{page}"
        );
        let ids = h3_ids(&page);
        for id in [
            "s-idea",
            "s-steps",
            "s-not",
            "y-wrong",
            "y-attack",
            "y-use",
            "g-score-one-a",
            "g-score-two-b",
            "g-safe-one-a",
            "g-safe-two-b",
        ] {
            assert_eq!(
                ids.iter().filter(|i| **i == id).count(),
                1,
                "{id} in {ids:?}"
            );
        }
        assert!(
            page.contains("<h3 id=\"g-score-two-b\">Two &lt;b&gt;</h3>"),
            "{page}"
        );
        assert!(page.contains("<h4 id=\"s-score-one-a\">"), "{page}");
        assert!(page.contains("<h4 id=\"y-judge-two-b\">"), "{page}");
        assert!(!page.contains("id=\"y-judge-one-a\""), "{page}");
        // Each challenge's inputs heading, as its own data says.
        assert!(
            page.contains("<h4 id=\"s-inputs-one-a\">The same inputs every time</h4>"),
            "{page}"
        );
        assert!(
            page.contains("<h4 id=\"s-inputs-two-b\">Fresh inputs every time</h4>"),
            "{page}"
        );
        // A closed or research challenge is left out while one is open.
        let mut closed = bare("three-c", "inplace", true);
        closed["state"] = json!("closed");
        let mut research = bare("four-d", "inplace", true);
        research["type"] = json!("research");
        let data = json!({"challenges": [bare("one-a", "inplace", false), closed, research]});
        let s = render(&data, &cfg);
        assert!(
            !s.contains("three-c") && !s.contains("four-d") && !s.contains("<h4"),
            "{s}"
        );
        // Only closed ones: none is covered, and the page says only what is shared.
        let mut closed = bare("three-c", "inplace", true);
        closed["state"] = json!("closed");
        let s = render(&json!({"challenges": [closed]}), &cfg);
        assert!(
            !s.contains("id=\"s-score\"") && s.contains("id=\"s-idea\""),
            "{s}"
        );
    }

    /// cb's fixed text is generic: nothing about one challenge's subject. The wording of
    /// "Can an entry attack the scoring system?" follows the mode.
    #[test]
    fn fixed_text_is_generic_and_follows_the_mode() {
        let cfg = SiteConfig::default();
        for mode in ["inplace", "patch"] {
            for salted in [true, false] {
                let data = json!({"challenges": [bare("zed", mode, salted)]});
                let s = render(&data, &cfg);
                for bad in [
                    "LMS",
                    "signature",
                    "217",
                    "Cardano",
                    "lovelace",
                    "₳",
                    "transaction",
                ] {
                    assert!(!s.contains(bad), "{bad} in {mode} {salted}: {s}");
                }
                let patch_words =
                    "A patch is checked again against main as it stands before it lands.";
                let inplace_words = "Nothing reaches main until a maintainer merges it";
                if mode == "patch" {
                    assert!(s.contains(patch_words) && !s.contains(inplace_words), "{s}");
                } else {
                    assert!(s.contains(inplace_words) && !s.contains(patch_words), "{s}");
                    assert!(s.contains("A maintainer merges it."), "{s}");
                }
                assert_eq!(s.contains("fresh seeds"), salted, "{s}");
                assert_eq!(s.contains("Fresh inputs every time"), salted, "{s}");
                assert_eq!(s.contains("The same inputs every time"), !salted, "{s}");
            }
        }
        // The step from min_improvement_bips.
        let mut c = bare("zed", "inplace", true);
        c["min_improvement_bips"] = json!(250);
        let s = render(&json!({"challenges": [c.clone()]}), &cfg);
        assert!(s.contains("2.5% past the baseline"), "{s}");
        c["min_improvement_bips"] = json!(0);
        let s = render(&json!({"challenges": [c]}), &cfg);
        assert!(s.contains("any improvement"), "{s}");
        // No challenge at all: the shared sections only.
        let s = render(&json!({"challenges": []}), &cfg);
        assert!(
            s.contains("id=\"s-idea\"") && !s.contains("id=\"s-score\""),
            "{s}"
        );
    }

    /// Repository text (the formula, the checks, the judge's note, the cautions) is escaped.
    #[test]
    fn context_text_is_escaped() {
        let cfg = SiteConfig::default();
        let mut c = bare("zed", "inplace", true);
        c["context"] = json!({
            "scoring": {"formula": "<script>f</script>", "explain": ["<b>e</b>"]},
            "checks": [{"group": "<i>g</i>", "cases": 3, "catches": "<u>c</u>"}],
            "judge_note": "<img src=x>", "cautions": ["<s>w</s>"]});
        let s = render(&json!({"challenges": [c]}), &cfg);
        for raw in ["<script", "<b>e", "<i>g", "<u>c", "<img", "<s>w"] {
            assert!(!s.contains(raw), "{raw} in {s}");
        }
        assert!(s.contains("&lt;script&gt;f&lt;/script&gt;"), "{s}");
    }
}
