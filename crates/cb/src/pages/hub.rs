//! The hub (`index.html`): the site's title and intro, how entering works, then the open,
//! upcoming and closed challenges and the recent activity.
//!
//! Every string from `challenges.json` is data: titles, one-liners and "when" go in through
//! `untrusted_plain`, logins and ids through `untrusted`, links only through `Href`. No class
//! or id is derived from data.

use serde_json::Value;

use super::config::SiteConfig;
use super::html::{
    a, caption, el, stack_cell, stack_col, stack_row, stack_table, text, untrusted,
    untrusted_plain, Href, Html,
};
use super::num;

/// Patch mode: how an entry goes from a fork to a record.
const PATCH_STEPS: [&str; 7] = [
    "Fork the repository",
    "Run cb work <slug>",
    "Edit the copy in work/<slug>/",
    "Run cb patch to write your patch file",
    "Open a pull request that adds only that file",
    "CI scores it and comments; a patch that verifies is landed on main",
    "Two runs on main with fresh seeds decide whether it is the record",
];

/// In-place mode (the pipeline in `docs/pipeline.md`).
const INPLACE_STEPS: [&str; 4] = [
    "Fork the repository and change the challenge's editable files",
    "Open a pull request; CI scores it and comments",
    "A maintainer merges it",
    "Two runs on main with fresh seeds decide whether it is the record; a change that is not is reverted",
];

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// The challenge's one line: `context.one_line`, else its README summary; None when blank.
fn one_line(c: &Value) -> Option<&str> {
    [&c["context"]["one_line"], &c["summary"]]
        .into_iter()
        .filter_map(Value::as_str)
        .find(|s| !s.trim().is_empty())
}

/// `<span class="out out-<class>"><span aria-hidden="true">glyph</span> word</span>` for an
/// attempt's stage and status (`num::outcome`).
pub(crate) fn outcome_badge(stage: &str, status: &str) -> Html {
    badge(num::outcome(stage, status))
}

/// The badge of one `(glyph, word, class)`.
pub(crate) fn badge((glyph, word, class): (&str, &str, &str)) -> Html {
    let mut body = el("span", &[("aria-hidden", "true")], text(glyph));
    body.push(text(" "));
    body.push(text(word));
    el("span", &[("class", &format!("out out-{class}"))], body)
}

/// `<time datetime="…Z">2026-12-04 13:00 UTC</time>` for an ISO time, else the text as it is
/// (a dash when empty).
pub(crate) fn time_html(at: &str) -> Html {
    match num::utc_iso(at) {
        Some(iso) => el("time", &[("datetime", &iso)], text(&num::utc(at))),
        None if at.trim().is_empty() => text("–"),
        None => untrusted(at),
    }
}

/// `1 attempt` / `9 attempts`, `1 person` / `7 people`.
fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The newest of `times`, compared in UTC; a time that does not parse counts only when none does.
fn newest<'a>(times: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let times: Vec<&str> = times.filter(|t| !t.trim().is_empty()).collect();
    times
        .iter()
        .filter_map(|t| Some((num::utc_iso(t)?, *t)))
        .max()
        .map(|(_, t)| t)
        .or_else(|| times.first().copied())
}

/// `<n> attempts by <m> people` and the newest time, for a challenge's attempts. An attempt is
/// a `pr`-stage entry (promotion entries are decisions on one); people are the distinct
/// authors of every entry but the baseline. A research challenge's count is
/// its feed's `attempts.total` (else its submissions); its people are its submissions' authors.
fn attempt_counts(c: &Value) -> (usize, usize, Option<&str>) {
    let rows: Vec<&Value> = match (c["attempts"].as_array(), c["submissions"].as_array()) {
        (Some(a), _) => a.iter().collect(),
        (None, Some(s)) => s.iter().collect(),
        _ => Vec::new(),
    };
    let base =
        |r: &Value| r["stage"] == "baseline" || r["status"] == "baseline" || r["baseline"] == true;
    let research = c["attempts"].as_array().is_none();
    let n = if research {
        // Its feed's attempt count, which includes attempts that never became a submission.
        c["attempts"]["total"]
            .as_u64()
            .and_then(|t| usize::try_from(t).ok())
            .unwrap_or_else(|| rows.iter().filter(|r| !base(r)).count())
    } else {
        rows.iter().filter(|r| r["stage"] == "pr").count()
    };
    let mut people: Vec<&str> = rows
        .iter()
        .filter(|r| !base(r))
        .filter_map(|r| r["by"].as_str())
        .filter(|b| !b.trim().is_empty())
        .collect();
    people.sort_unstable();
    people.dedup();
    let last = newest(rows.iter().filter_map(|r| r["at"].as_str()));
    (n, people.len(), last)
}

/// A labelled line: `<p class="…"><span class="label">Label</span> body</p>`.
fn line(class: &'static str, label: &str, body: Html) -> Html {
    let mut p = el("span", &[("class", "label")], text(label));
    p.push(text(" "));
    p.push(body);
    el("p", &[("class", class)], p)
}

/// The challenge's title as a heading, linked to its page when it has one.
fn title_heading(c: &Value) -> Html {
    let href = c["page"].as_str().and_then(|p| Href::internal(p, 0));
    el(
        "h3",
        &[],
        a(href.as_ref(), untrusted_plain(super::title_of(c))),
    )
}

/// The record line, and the bar while the challenge is open:
/// - a held record: `Record` (`Final record` when closed), the value, `held by <login>`;
/// - only a baseline (`num::record_is_baseline`): `Baseline`, the value, and
///   `No record yet: the baseline is the bar.` (closed: `No record was set.`), never a holder;
/// - neither: `No record yet.` (closed: `Closed without a result.`);
/// - a research challenge, which has no single record: a note saying so.
fn record_lines(c: &Value, closed: bool) -> Html {
    let mut out = Html::default();
    if c["type"] == "research" {
        out.push(el(
            "p",
            &[("class", "rec")],
            text("No single record: submissions are mapped on several axes."),
        ));
        return out;
    }
    let finite = |v: &Value| v.as_f64().filter(|v| v.is_finite());
    let rec = &c["record"];
    let value_html = |v: f64| {
        el(
            "strong",
            &[("class", "rec-value")],
            text(&num::minus(&num::value_text(c, Some(v)))),
        )
    };
    let baseline_value = if num::record_is_baseline(c) {
        Some(finite(&rec["value"]).or_else(|| finite(&c["baseline"]["value"])))
    } else {
        None
    };
    match (baseline_value, finite(&rec["value"])) {
        (Some(Some(v)), _) => {
            let mut body = value_html(v);
            body.push(text(" "));
            body.push(el(
                "span",
                &[("class", "note")],
                text(&if closed {
                    "No record was set.".to_string()
                } else {
                    num::no_record_note(c)
                }),
            ));
            out.push(line("rec", "Baseline", body));
        }
        (None, Some(v)) => {
            let mut body = value_html(v);
            if let Some(by) = rec["by"].as_str().filter(|b| !b.trim().is_empty()) {
                body.push(text(" held by "));
                body.push(untrusted(by));
            }
            let label = if closed { "Final record" } else { "Record" };
            out.push(line("rec", label, body));
        }
        _ => {
            let none = if closed {
                "Closed without a result."
            } else {
                "No record yet."
            };
            out.push(el("p", &[("class", "rec")], text(none)));
        }
    }
    if !closed {
        if let Some(t) = num::target_text(c) {
            out.push(line(
                "bar",
                "Next record needs",
                el("strong", &[("class", "bar-value")], text(&num::minus(&t))),
            ));
        }
        if let Some(note) = num::paired_bar_note(c) {
            out.push(el("p", &[("class", "bar-note")], text(&note)));
        }
    }
    out
}

/// `9 attempts by 7 people · last activity <time>`, or `No attempts yet` (then the time of the
/// baseline, when there is one).
fn activity_line(c: &Value) -> Html {
    let (n, people, last) = attempt_counts(c);
    let mut body = if n == 0 {
        text("No attempts yet")
    } else {
        text(&format!(
            "{} by {}",
            counted(n, "attempt", "attempts"),
            counted(people, "person", "people")
        ))
    };
    if let Some(at) = last {
        body.push(text(" · last activity "));
        body.push(time_html(at));
    }
    el("p", &[("class", "meta")], body)
}

/// One open, pending or closed challenge.
fn challenge_row(c: &Value) -> Html {
    let state = str_of(&c["state"]);
    let mut body = title_heading(c);
    if let Some(l) = one_line(c) {
        body.push(el("p", &[("class", "one")], untrusted_plain(l)));
    }
    if state == "pending" {
        body.push(el(
            "p",
            &[("class", "rec")],
            text("Opening: the baseline run on main sets the bar."),
        ));
    } else {
        body.push(record_lines(c, state == "closed"));
    }
    body.push(activity_line(c));
    el("article", &[("class", "ch")], body)
}

/// One upcoming challenge from `site.toml`.
fn upcoming_row(u: &Value) -> Html {
    let href = u["link"].as_str().and_then(Href::github);
    let title = Some(str_of(&u["title"]))
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| str_of(&u["slug"]));
    let mut body = el("h3", &[], a(href.as_ref(), untrusted_plain(title)));
    if let Some(l) = u["one_line"].as_str().filter(|l| !l.trim().is_empty()) {
        body.push(el("p", &[("class", "one")], untrusted_plain(l)));
    }
    let mut when = text("Not open yet.");
    if let Some(w) = u["when"].as_str().filter(|w| !w.trim().is_empty()) {
        when.push(text(" "));
        when.push(untrusted_plain(w));
    }
    body.push(el("p", &[("class", "when")], when));
    el("article", &[("class", "ch upcoming")], body)
}

/// A section with its id and `<h2>`.
fn section(id: &'static str, heading: &str, body: Html) -> Html {
    let mut s = el("h2", &[], text(heading));
    s.push(body);
    el("section", &[("id", id)], s)
}

/// How entering works, for the open and pending challenges: the patch steps if any is in
/// patch mode, else the in-place steps if any is in place; then, if some open challenge enters
/// another way (a research challenge, or in-place beside patch), the sentence
/// `Each challenge page says how to enter it.` (which is all there is when none has steps).
/// With a private repository (`public_repo` false) the first step says so instead of
/// "Fork the repository".
fn how(open: &[&Value], public_repo: bool) -> Html {
    let patch = |c: &&Value| c["submission_mode"] == "patch";
    let inplace = |c: &&Value| c["submission_mode"] == "inplace" && c["type"] != "research";
    // The steps shown, and whether they describe every open challenge.
    let (steps, all): (&[&str], bool) = if open.iter().any(patch) {
        (&PATCH_STEPS, open.iter().all(patch))
    } else if open.iter().any(inplace) {
        (&INPLACE_STEPS, open.iter().all(inplace))
    } else {
        (&[], false)
    };
    // "with fresh seeds" only when every open challenge it describes salts its inputs (the
    // challenge page's rule).
    let fixed = open
        .iter()
        .filter(|c| {
            if steps == PATCH_STEPS {
                patch(c)
            } else {
                inplace(c)
            }
        })
        .any(|c| c["judging"]["salted_inputs"] == false);
    let mut body = Html::default();
    if !steps.is_empty() {
        let items = steps.iter().map(|s| {
            let s = match s.strip_prefix("Fork the repository") {
                Some(rest) if !public_repo => {
                    let rest = rest.strip_prefix(" and").unwrap_or(rest);
                    format!(
                        "Get access to the repository (it is private: entry is by invitation){}",
                        if rest.is_empty() {
                            String::new()
                        } else {
                            format!(", then{rest} on a branch")
                        }
                    )
                }
                _ => s.to_string(),
            };
            let s = if fixed {
                s.replace(" with fresh seeds", "")
            } else {
                s.to_string()
            };
            el("li", &[], text(&s))
        });
        body.push(el("ol", &[("class", "steps")], Html::concat(items)));
    }
    if !all {
        body.push(el(
            "p",
            &[("class", "how-note")],
            text("Each challenge page says how to enter it."),
        ));
    }
    section("how", "How entering works", body)
}

/// The page key of an activity row's page (`<slug>/s/<key>.html`), as the submission pages
/// name it: a patch id as is, a commit by 7 digits.
fn page_label<'a>(slug: &str, page: &'a str) -> Option<&'a str> {
    page.strip_prefix(slug)?
        .strip_prefix("/s/")?
        .strip_suffix(".html")
        .map(super::key_label)
}

/// The recent-activity table; empty when there is none.
fn activity_table(rows: &[Value], challenges: &[Value]) -> Html {
    const HEAD: [&str; 6] = ["When", "Challenge", "Who", "Submission", "Outcome", "Value"];
    let head = HEAD.iter().map(|h| stack_col(text(h)));
    let body = rows.iter().map(|r| {
        let slug = str_of(&r["slug"]);
        let c = challenges
            .iter()
            .find(|c| c["slug"] == slug)
            .unwrap_or(&Value::Null);
        let challenge = if c.is_null() {
            untrusted(slug)
        } else {
            let href = c["page"].as_str().and_then(|p| Href::internal(p, 0));
            a(href.as_ref(), untrusted_plain(super::title_of(c)))
        };
        let who = match r["by"].as_str().filter(|b| !b.trim().is_empty()) {
            Some(b) => untrusted(b),
            None => text("–"),
        };
        let page = r["page"].as_str();
        let label = r["submission"]
            .as_str()
            .or_else(|| page.and_then(|p| page_label(slug, p)));
        let submission = match label {
            Some(l) => a(
                page.and_then(|p| Href::internal(p, 0)).as_ref(),
                untrusted(l),
            ),
            None => text("–"),
        };
        let cells = [
            time_html(str_of(&r["at"])),
            challenge,
            who,
            submission,
            // `former_record`: `data::activity` asked `num::holds_record`, as every page does.
            if r["former_record"] == true {
                badge(num::FORMER_RECORD)
            } else {
                outcome_badge(str_of(&r["stage"]), str_of(&r["status"]))
            },
            text(&num::minus(&num::value_text(c, r["value"].as_f64()))),
        ];
        stack_row(
            &[],
            Html::concat(
                cells
                    .into_iter()
                    .zip(HEAD)
                    .map(|(h, l)| stack_cell(l, "", h)),
            ),
        )
    });
    stack_table(
        "activity",
        caption(text("Recent activity, newest first"), false),
        Html::concat(head),
        Html::concat(body),
    )
}

/// The hub's `<main>` content from `challenges.json`'s data.
pub(crate) fn hub(data: &Value, cfg: &SiteConfig) -> Html {
    let challenges: &[Value] = data["challenges"].as_array().map_or(&[], Vec::as_slice);
    let upcoming: &[Value] = data["upcoming"].as_array().map_or(&[], Vec::as_slice);
    let activity: &[Value] = data["activity"].as_array().map_or(&[], Vec::as_slice);
    let open: Vec<&Value> = challenges
        .iter()
        .filter(|c| c["state"] == "open" || c["state"] == "pending")
        .collect();
    let closed: Vec<&Value> = challenges
        .iter()
        .filter(|c| c["state"] == "closed")
        .collect();

    let mut main = el("h1", &[], untrusted_plain(&cfg.title));
    if !cfg.intro.trim().is_empty() {
        main.push(el("p", &[("class", "intro")], untrusted_plain(&cfg.intro)));
    }
    let none_open = el(
        "p",
        &[("class", "empty")],
        text("No challenges are open yet."),
    );
    if open.is_empty() && closed.is_empty() && upcoming.is_empty() {
        main.push(none_open);
        return main;
    }
    if !open.is_empty() {
        main.push(how(&open, cfg.public_repo));
    }
    let open_body = if open.is_empty() {
        none_open
    } else {
        Html::concat(open.iter().map(|c| challenge_row(c)))
    };
    main.push(section("open", "Open", open_body));
    if !upcoming.is_empty() {
        let rows = Html::concat(upcoming.iter().map(upcoming_row));
        main.push(section("upcoming", "Upcoming", rows));
    }
    if !closed.is_empty() {
        let rows = Html::concat(closed.iter().map(|c| challenge_row(c)));
        main.push(section("closed", "Closed", rows));
    }
    if !activity.is_empty() {
        main.push(section(
            "activity",
            "Recent activity",
            activity_table(activity, challenges),
        ));
    }
    main
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::html;
    use serde_json::json;

    #[test]
    fn the_hub_states_records_and_upcoming() {
        let (out, _) = crate::pages::layout::fixture_site("hub");
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert!(h.contains("<h1>Cardano post-quantum challenges</h1>"));
        assert!(h.contains("aiken-lms/index.html"));
        assert!(h.contains("1.3418") && h.contains("≥ 1.3553"));
        assert!(h.contains("9 attempts by 7 people"), "{h}");
        assert!(
            h.contains("SLH-DSA-SHA2-128s verification in Plutus V3")
                && h.contains("Not open yet. After aiken-lms")
        );
        assert!(h.contains("https://github.com/Ryun1/auto-research-challenge-builder/issues/121"));
        assert!(h.contains("Run cb work"));
        assert_eq!(h.matches("<h1").count(), 1);
    }

    #[test]
    fn a_hub_with_nothing_open() {
        let root = crate::paths::scratch("hub-empty").join("challenges");
        std::fs::create_dir_all(&root).unwrap();
        let out = root.parent().unwrap().join("out");
        crate::pages::write(&root, &out, &[], "2026-12-05T00:00:00Z", "https://x").unwrap();
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert!(h.contains("No challenges are open yet."));
        for bad in ["NaN", "undefined", ">null<", "Recent activity"] {
            assert!(!h.contains(bad), "{bad}");
        }
    }

    /// Markup that must never appear on a hub, whatever the data.
    const BAD: [&str; 6] = [
        "NaN",
        "undefined",
        ">null<",
        "inf<",
        "<h2></h2>",
        "<h3></h3>",
    ];

    fn render(data: &Value, cfg: &SiteConfig) -> String {
        let _ = html::dropped_attrs();
        let h = hub(data, cfg).to_string();
        assert_eq!(html::dropped_attrs(), 0, "{h}");
        for bad in BAD {
            assert!(!h.contains(bad), "{bad} in {h}");
        }
        h
    }

    /// The number of steps in the `#how` list (0 when there is none).
    fn steps(h: &str) -> usize {
        h.split_once("<ol class=\"steps\">")
            .and_then(|(_, rest)| rest.split_once("</ol>"))
            .map_or(0, |(list, _)| list.matches("<li>").count())
    }

    const HOW_NOTE: &str = "<p class=\"how-note\">Each challenge page says how to enter it.</p>";

    fn ch(slug: &str, state: &str, extra: Value) -> Value {
        let mut c = json!({"slug": slug, "title": format!("T {slug}"), "state": state,
            "status": if state == "closed" { "closed" } else { "open" },
            "submission_mode": "inplace", "direction": "maximise", "metric": "score",
            "min_improvement_bips": 100, "page": format!("{slug}/index.html"),
            "attempts": [], "record": null, "baseline": null, "to_beat": null});
        for (k, v) in extra.as_object().unwrap() {
            c[k] = v.clone();
        }
        c
    }

    #[test]
    fn the_fixture_hub_has_its_sections_in_order() {
        let (out, _) = crate::pages::layout::fixture_site("hub-sections");
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert_eq!(html::dropped_attrs(), 0);
        let at = |s: &str| h.find(s).unwrap_or_else(|| panic!("{s}"));
        assert!(at("<h1>") < at("id=\"how\"") && at("id=\"how\"") < at("id=\"open\""));
        assert!(at("id=\"open\"") < at("id=\"upcoming\""));
        assert!(at("id=\"upcoming\"") < at("id=\"activity\""));
        assert!(!h.contains("id=\"closed\""));
        assert!(steps(&h) == 7 && !h.contains(HOW_NOTE));
        assert!(h.contains("Run cb work &lt;slug&gt;"));
        assert!(h.contains("<span class=\"label\">Record</span> <strong class=\"rec-value\">1.3418</strong> held by <bdi>alice</bdi>"));
        assert!(h.contains("<span class=\"label\">Next record needs</span> <strong class=\"bar-value\">≥ 1.3553</strong>"));
        assert!(h.contains(
            "last activity <time datetime=\"2026-12-04T13:00:00Z\">2026-12-04 13:00 UTC</time>"
        ));
        // Activity: newest first, with the outcome glyphs as hidden text beside their word.
        for col in ["When", "Challenge", "Who", "Submission", "Outcome", "Value"] {
            assert!(
                h.contains(&format!(
                    "<th scope=\"col\" role=\"columnheader\">{col}</th>"
                )),
                "{col}"
            );
        }
        assert!(h.contains(
            "<span class=\"out out-bad\"><span aria-hidden=\"true\">✕</span> Failed checks</span>"
        ));
        assert!(h.contains("<span class=\"out out-wait\"><span aria-hidden=\"true\">◌</span> Claims a record</span>"));
        assert!(
            h.contains("<a href=\"aiken-lms/s/frank-w-batch.html\"><bdi>frank-w-batch</bdi></a>")
        );
        assert!(
            h.contains("<td role=\"cell\" data-label=\"Value\">1.3600</td>")
                && h.contains("<td role=\"cell\" data-label=\"Value\">–</td>")
        );
        assert!(h.contains("<p class=\"when\">Not open yet. Later</p>"));
        // The hostile fixture submission is text.
        assert!(!h.contains("<script>alert") && !h.contains("javascript:"));
        for bad in BAD {
            assert!(!h.contains(bad), "{bad}");
        }
        assert_eq!(
            crate::pages::layout::check_links(
                &out,
                "https://ryun1.github.io/cardano-pq-challenges"
            ),
            Vec::<String>::new()
        );
    }

    /// "with fresh seeds" is said only when every challenge the steps describe salts its
    /// inputs; a challenge of the other mode does not change it.
    #[test]
    fn a_hub_with_fixed_inputs_claims_no_fresh_seeds() {
        let cfg = SiteConfig::default();
        let salted = |slug: &str, mode: &str, salted: bool| {
            ch(
                slug,
                "open",
                json!({"submission_mode": mode, "judging": {"salted_inputs": salted}}),
            )
        };
        let h = render(&json!({"challenges": [salted("a", "inplace", true)]}), &cfg);
        assert!(h.contains("Two runs on main with fresh seeds"), "{h}");
        // A private repository is never "forked" (Review S29).
        let private = SiteConfig {
            public_repo: false,
            ..SiteConfig::default()
        };
        let h = render(
            &json!({"challenges": [salted("a", "inplace", true)]}),
            &private,
        );
        assert!(h.contains("<li>Get access to the repository (it is private: entry is by invitation), then change the challenge&#39;s editable files on a branch</li>") && !h.contains("Fork"), "{h}");
        let patch = json!({"challenges": [salted("p", "patch", true)]});
        let h = render(&patch, &private);
        assert!(
            h.contains(
                "<li>Get access to the repository (it is private: entry is by invitation)</li>"
            ) && !h.contains("Fork"),
            "{h}"
        );
        let public = cfg.clone();
        assert!(render(&patch, &public).contains("<li>Fork the repository</li>"));
        let h = render(
            &json!({"challenges": [salted("a", "inplace", true), salted("b", "inplace", false)]}),
            &cfg,
        );
        assert!(
            !h.contains("fresh seeds") && h.contains("Two runs on main decide"),
            "{h}"
        );
    }

    #[test]
    fn the_hub_reads_with_awkward_data() {
        let cfg = SiteConfig::default();
        let pending = ch("pend", "pending", json!({"submission_mode": "patch"}));
        // A record that is the baseline entry (`record.status`), run by the maintainer.
        let quiet = ch(
            "quiet",
            "open",
            json!({"baseline": {"value": 0.0, "at": "2026-01-02T03:04:05Z"}, "to_beat": 0.0,
                   "to_beat_strict": true,
                   "record": {"value": 0.0, "by": "Ryun1", "at": "2026-01-02T03:04:05Z",
                              "status": "baseline"},
                   "attempts": [{"stage": "baseline", "status": "baseline", "by": "Ryun1",
                                 "at": "2026-01-02T03:04:05Z", "value": 0.0}]}),
        );
        // No record object at all beside a baseline (what `pages::challenge` writes today).
        let bare = ch(
            "bare",
            "open",
            json!({"baseline": {"value": 7.0, "at": "2026-01-02T03:04:05Z"}, "to_beat": 7.07}),
        );
        let no_holder = ch(
            "noholder",
            "open",
            json!({"record": {"value": -12.5, "by": null, "at": null}, "to_beat": -12.375,
                   "attempts": [{"stage": "pr", "status": "rejected", "by": "a", "at": "t0"}]}),
        );
        let null_record = ch(
            "nullrec",
            "open",
            json!({"record": {"value": null, "by": "ghost"}, "attempts": "nonsense"}),
        );
        let huge = ch(
            "huge",
            "closed",
            json!({"record": {"value": 1e300, "by": "big"}, "to_beat": 1.01e300,
                   "attempts": [{"stage": "pr", "status": "valid_claim_better", "by": "big",
                                 "at": "2026-12-04T13:00:00+01:00", "value": 1e300}]}),
        );
        let data = json!({
            "challenges": [pending, quiet, bare, no_holder, null_record, huge],
            "upcoming": [{"slug": "u", "title": "", "one_line": "", "when": "", "link": "javascript:alert(1)"}],
            "activity": [
                {"slug": "huge", "at": "2026-12-04T13:00:00+01:00", "by": "big", "stage": "pr",
                 "status": "valid_claim_better", "value": 1e300},
                {"slug": "gone", "at": "", "by": null, "stage": null, "status": null, "value": null},
                {"slug": "noholder", "at": "t0", "by": "a", "stage": "pr", "status": "rejected",
                 "value": null, "page": "noholder/s/0123456789abcdef0123456789abcdef01234567.html"},
            ],
        });
        let h = render(&data, &cfg);
        assert!(h.contains("Opening: the baseline run on main sets the bar."));
        // Patch mode open beside in-place: the seven steps, then the pointer to each page.
        assert_eq!(steps(&h), 7);
        assert!(h.contains(&format!("</ol>{HOW_NOTE}")));
        // Only a baseline: labelled Baseline, its bar, and no holder (not even the maintainer).
        assert!(h.contains(
            "<span class=\"label\">Baseline</span> <strong class=\"rec-value\">0</strong> <span class=\"note\">No record yet: the first record needs &gt; 0.</span></p>"
        ));
        assert!(h.contains(
            "<span class=\"label\">Baseline</span> <strong class=\"rec-value\">7.0000</strong> <span class=\"note\">No record yet: the first record needs ≥ 7.0700, 1% past the baseline.</span></p>"
        ));
        assert!(
            !h.contains("Ryun1") && h.matches("held by").count() == 1,
            "{h}"
        );
        assert!(h.contains("No attempts yet · last activity <time datetime=\"2026-01-02T03:04:05Z\">2026-01-02 03:04 UTC</time>"));
        assert!(h.contains("&gt; 0</strong>"));
        // A negative record with no holder; an unparsed time is text.
        assert!(
            h.contains("<strong class=\"rec-value\">−12.5000</strong></p>"),
            "{h}"
        );
        assert!(h.contains("1 attempt by 1 person · last activity <bdi>t0</bdi>"));
        // A null record value and no baseline: no number, no "held by".
        assert!(!h.contains("ghost"));
        assert!(h.contains(
            "<a href=\"nullrec/index.html\">T nullrec</a></h3><p class=\"rec\">No record yet.</p>"
        ));
        // Huge, closed: final record, no bar; an offset converted to UTC.
        assert!(h.contains("<span class=\"label\">Final record</span> <strong class=\"rec-value\">1.000e300</strong> held by <bdi>big</bdi>"));
        assert!(!h.contains("1.010e300"));
        assert!(h.contains("<time datetime=\"2026-12-04T12:00:00Z\">2026-12-04 12:00 UTC</time>"));
        // An upcoming entry with no title or link: its slug, unlinked, and no empty `when`.
        assert!(
            h.contains("<h3><span>u</span></h3>")
                && h.contains("<p class=\"when\">Not open yet.</p>")
        );
        assert!(!h.contains("javascript:"));
        // Activity: an unknown challenge and missing fields read as dashes; a commit page by 7 digits.
        assert!(h.contains("<td role=\"cell\" data-label=\"When\">–</td><td role=\"cell\" data-label=\"Challenge\"><bdi>gone</bdi></td><td role=\"cell\" data-label=\"Who\">–</td><td role=\"cell\" data-label=\"Submission\">–</td><td role=\"cell\" data-label=\"Outcome\"><span class=\"out out-plain\"><span aria-hidden=\"true\">?</span> Unrecognised</span></td><td role=\"cell\" data-label=\"Value\">–</td>"));
        assert!(h.contains("<a href=\"noholder/s/0123456789abcdef0123456789abcdef01234567.html\"><bdi>0123456</bdi></a>"));
        let sections = [
            "id=\"how\"",
            "id=\"open\"",
            "id=\"upcoming\"",
            "id=\"closed\"",
            "id=\"activity\"",
        ];
        let pos: Vec<usize> = sections.iter().map(|s| h.find(s).expect(s)).collect();
        assert!(pos.windows(2).all(|w| w[0] < w[1]), "{pos:?}");
    }

    #[test]
    fn only_upcoming_or_only_closed() {
        let cfg = SiteConfig::default();
        let up = json!({"challenges": [], "activity": [], "upcoming": [
            {"slug": "u", "title": "Soon", "one_line": "A thing.", "when": "March", "link": null}]});
        let h = render(&up, &cfg);
        assert!(h.contains("<section id=\"open\"><h2>Open</h2><p class=\"empty\">No challenges are open yet.</p></section>"));
        assert!(h.contains("Not open yet. March") && h.contains("<h3><span>Soon</span></h3>"));
        assert!(
            !h.contains("id=\"how\"")
                && !h.contains("id=\"closed\"")
                && !h.contains("Recent activity")
        );

        let closed = json!({"challenges": [
            ch("old", "closed", json!({"record": {"value": 41.0, "by": "x", "status": "promoted"},
                "to_beat": 40.0, "direction": "minimise"})),
            ch("void", "closed", json!({})),
            ch("stood", "closed", json!({"baseline": {"value": 3.0},
                "record": {"value": 3.0, "by": "Ryun1", "status": "baseline"}})),
        ]});
        let h = render(&closed, &cfg);
        assert!(h.contains("No challenges are open yet.") && h.contains("id=\"closed\""));
        assert!(h.contains("Final record</span> <strong class=\"rec-value\">41</strong>"));
        assert!(h.contains("<p class=\"rec\">Closed without a result.</p>"));
        assert!(h.contains("Baseline</span> <strong class=\"rec-value\">3</strong> <span class=\"note\">No record was set.</span>"));
        assert!(!h.contains("Ryun1"));
        assert!(!h.contains("id=\"how\"") && !h.contains("Next record needs"));
        // In-place only: the four in-place steps and nothing more.
        let inplace = json!({"challenges": [ch("ip", "open", json!({}))]});
        let h = render(&inplace, &cfg);
        assert_eq!(steps(&h), 4, "{h}");
        assert!(!h.contains("cb patch") && !h.contains(HOW_NOTE));
        // In-place beside research: the in-place steps, then the pointer.
        let research = ch(
            "r",
            "open",
            json!({"type": "research", "submission_mode": null}),
        );
        let mixed = json!({"challenges": [ch("ip", "open", json!({})), research.clone()]});
        let h = render(&mixed, &cfg);
        assert_eq!(steps(&h), 4);
        assert!(h.contains(&format!("</ol>{HOW_NOTE}")));
        // Research only: no step list, only the pointer.
        let h = render(&json!({"challenges": [research]}), &cfg);
        assert_eq!(steps(&h), 0);
        assert!(h.contains(&format!("<h2>How entering works</h2>{HOW_NOTE}")));
        // Data that is not even the right shape.
        for d in [
            json!(null),
            json!({"challenges": {"a": 1}, "upcoming": 7}),
            json!([1, 2]),
        ] {
            assert!(render(&d, &cfg).contains("No challenges are open yet."));
        }
    }

    #[test]
    fn hostile_titles_and_logins_are_text() {
        let cfg = SiteConfig {
            title: "Site <script>alert(1)</script>\u{202E}gnp.exe".into(),
            intro: "Intro <img src=x onerror=alert(1)>".into(),
            ..SiteConfig::default()
        };
        let evil = "<script>alert(1)</script>\u{202E}evil\u{200B}";
        let c = ch(
            "evil",
            "open",
            json!({"title": evil, "context": {"one_line": evil},
                   "record": {"value": 2.0, "by": evil}, "baseline": {"value": 1.0}, "to_beat": 2.02,
                   "attempts": [{"stage": "pr", "status": "promoted\" onclick=\"x", "by": evil,
                                 "at": "2026-12-04T13:00:00Z\"><script>"}]}),
        );
        let data = json!({"challenges": [c],
            "upcoming": [{"slug": "u", "title": evil, "one_line": evil, "when": evil,
                          "link": "https://github.com/o/r\"><script>"}],
            "activity": [{"slug": "evil", "at": evil, "by": evil, "submission": evil,
                          "page": "../../etc/passwd", "stage": evil, "status": evil, "value": 1.5}]});
        let h = render(&data, &cfg);
        assert!(!h.contains("<script") && !h.contains("<img") && !h.contains("onclick=\""));
        assert!(!h.contains('\u{202E}') && !h.contains('\u{200B}'));
        assert!(h.contains("<h1>Site &lt;script&gt;alert(1)&lt;/script&gt;gnp.exe</h1>"));
        assert!(h.contains("held by <bdi>&lt;script&gt;alert(1)&lt;/script&gt;evil</bdi>"));
        assert!(h.contains(
            "<h3><a href=\"evil/index.html\">&lt;script&gt;alert(1)&lt;/script&gt;evil</a></h3>"
        ));
        // A link that is not a plain GitHub URL, and a page outside the site, are not links.
        assert_eq!(h.matches("href=").count(), 2, "{h}");
    }

    #[test]
    fn a_baseline_is_not_a_held_record() {
        // The fixture repo with only its baseline entry, through the real producer.
        let repo = crate::pages::fixture::pq_repo();
        let results = repo.join("challenges/aiken-lms/results.jsonl");
        let text = std::fs::read_to_string(&results).unwrap();
        let base: String = text
            .lines()
            .filter(|l| l.contains("\"stage\":\"baseline\""))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(base.lines().count(), 1);
        std::fs::write(&results, base).unwrap();
        let out = crate::paths::scratch("hub-baseline-only");
        let base_url = "https://ryun1.github.io/cardano-pq-challenges";
        crate::feed::build(
            &repo.join("challenges"),
            &out,
            base_url,
            "2026-12-05T00:00:00Z",
        )
        .unwrap();
        let data: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap())
                .unwrap();
        assert!(num::record_is_baseline(&data["challenges"][0]));
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert_eq!(html::dropped_attrs(), 0);
        assert!(h.contains("<span class=\"label\">Baseline</span> <strong class=\"rec-value\">1.0000</strong> <span class=\"note\">No record yet: the first record needs ≥ 1.0100, 1% past the baseline.</span>"), "{h}");
        assert!(h.contains("Next record needs"));
        assert!(!h.contains("held by") && !h.contains("<bdi>baseline</bdi>"));
        assert!(h.contains("No attempts yet"));
    }

    #[test]
    fn the_builders_open_baselines_name_no_holder() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
        let out = crate::paths::scratch("hub-builder");
        crate::feed::build(&root, &out, "http://localhost", "2026-12-05T00:00:00Z").unwrap();
        let data: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap())
                .unwrap();
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert_eq!(html::dropped_attrs(), 0);
        // Each listed challenge's article: one that has only a baseline never says "held by".
        for c in data["challenges"].as_array().unwrap() {
            let Some(page) = c["page"].as_str() else {
                continue;
            };
            let start = h.find(&format!("<a href=\"{page}\">")).unwrap();
            let article = &h[start..start + h[start..].find("</article>").unwrap()];
            if num::record_is_baseline(c) {
                assert!(!article.contains("held by"), "{article}");
                assert!(article.contains("Baseline"), "{article}");
            } else if c["record"]["value"].is_number() {
                assert!(article.contains("held by"), "{article}");
            }
        }
    }
}
