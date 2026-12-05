//! A challenge's page (`<slug>/index.html`), first half: the bar to beat, the progress
//! chart, the leaderboard and the measured values. Task 9 adds the rest.
//!
//! Every string from a submission (login, id, model, harness, metric keys and string values
//! from runs) goes in through `untrusted`; links only through `Href::internal` of a `page`
//! the data layer wrote. No class or id is derived from data.

use serde_json::Value;

use super::chart::{self, ChartSize};
use super::config::SiteConfig;
use super::html::{a, el, text, untrusted, untrusted_plain, Href, Html};
use super::hub::time_html;
use super::num;

/// The page sits one directory down: `<slug>/index.html`.
const DEPTH: usize = 1;

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn section(id: &'static str, heading: &str, body: Html) -> Html {
    let mut inner = el("h2", &[], text(heading));
    inner.push(body);
    el("section", &[("id", id)], inner)
}

fn dl_row(term: &str, def: Html) -> Html {
    let mut row = el("dt", &[], text(term));
    row.push(el("dd", &[], def));
    row
}

fn td(body: Html) -> Html {
    el("td", &[], body)
}

fn thead(cols: &[&str]) -> Html {
    let ths = Html::concat(cols.iter().map(|c| el("th", &[("scope", "col")], text(c))));
    el("thead", &[], el("tr", &[], ths))
}

/// The metric in words: its label from `context.metrics`, else its key.
fn metric_label(c: &Value) -> String {
    let key = str_of(&c["metric"]);
    arr(&c["context"]["metrics"])
        .iter()
        .find(|m| m["key"] == key)
        .and_then(|m| m["label"].as_str())
        .filter(|l| !l.trim().is_empty())
        .unwrap_or(key)
        .to_string()
}

fn better_words(c: &Value) -> &'static str {
    if c["direction"] == "maximise" {
        "higher is better"
    } else {
        "lower is better"
    }
}

/// A submission's label: its id, else a commit's first 7 digits.
fn key_label(row: &Value) -> Option<String> {
    let id = str_of(&row["submission"]);
    let commit = str_of(&row["commit"]);
    if !id.is_empty() {
        Some(id.to_string())
    } else if super::data::is_commit(commit) {
        Some(commit[..7].to_string())
    } else {
        None
    }
}

/// The page of the submission a board row or record names: the matching patch's, else the
/// matching attempt's. Never built from the id itself.
fn page_of<'a>(c: &'a Value, row: &Value) -> Option<&'a str> {
    let id = str_of(&row["submission"]);
    let commit = str_of(&row["commit"]);
    let by_id = |x: &&Value| !id.is_empty() && (x["id"] == id || x["submission"] == id);
    let by_commit = |x: &&Value| id.is_empty() && !commit.is_empty() && x["commit"] == commit;
    arr(&c["patches"])
        .iter()
        .chain(arr(&c["attempts"]))
        .filter(|x| by_id(x) || by_commit(x))
        .find_map(|x| x["page"].as_str())
}

/// The submission, linked to its page when it has one; a dash when it has no label.
fn submission_link(c: &Value, row: &Value) -> Html {
    match key_label(row) {
        Some(label) => {
            let href = page_of(c, row).and_then(|p| Href::internal(p, DEPTH));
            a(href.as_ref(), untrusted(&label))
        }
        None => text("–"),
    }
}

/// The attempt that set the standing record (newest first): the record's submission, else
/// (in place) the promoted entry at the record's time, which must be a non-empty string.
fn record_entry(c: &Value) -> Option<&Value> {
    if num::record_is_baseline(c) {
        return None;
    }
    let rec = &c["record"];
    let id = str_of(&rec["submission"]);
    let at = str_of(&rec["at"]);
    if id.is_empty() && at.is_empty() {
        return None;
    }
    arr(&c["attempts"]).iter().find(|a| {
        a["status"] == "promoted"
            && if id.is_empty() {
                a["at"] == at
            } else {
                a["submission"] == id
            }
    })
}

/// `value_text` with U+2212 for minus, as the page prints numbers.
fn vt(c: &Value, v: Option<f64>) -> String {
    num::minus(&num::value_text(c, v))
}

/// `1% past the record` from `min_improvement_bips`; `any improvement` when 0.
fn min_step(c: &Value) -> String {
    match c["min_improvement_bips"].as_u64().unwrap_or(0) {
        0 => "any improvement".into(),
        b => {
            let pct = format!("{:.2}", b as f64 / 100.0);
            let pct = pct.trim_end_matches('0').trim_end_matches('.');
            format!("{pct}% past the record")
        }
    }
}

/// `#bar`: the number to beat first, what it measures, who holds the record, the ruler.
fn bar_section(c: &Value) -> Html {
    let state = str_of(&c["state"]);
    let base = finite(&c["baseline"]["value"]);
    let on_baseline = num::record_is_baseline(c);
    let rec_value = if on_baseline {
        base
    } else {
        finite(&c["record"]["value"])
    };
    let mut body = Html::default();
    match state {
        "pending" => body.push(el(
            "p",
            &[("class", "bar-lead")],
            text("The bar is set by the first run on main."),
        )),
        "closed" if on_baseline => body.push(el(
            "p",
            &[("class", "bar-lead")],
            text(&format!(
                "Closed. No record was set; the baseline was {}.",
                vt(c, base)
            )),
        )),
        "closed" => {
            body.push(el(
                "p",
                &[("class", "bar-lead")],
                text("Closed. Final record"),
            ));
            body.push(el("p", &[("class", "bar-value")], text(&vt(c, rec_value))));
        }
        _ => {
            body.push(el("p", &[("class", "bar-lead")], text("To set a record")));
            if let Some(t) = num::target_text(c) {
                body.push(el("p", &[("class", "bar-value")], text(&num::minus(&t))));
            }
        }
    }
    let metric = format!("{}, {}", metric_label(c), better_words(c));
    body.push(el(
        "p",
        &[("class", "bar-metric")],
        untrusted_plain(&metric),
    ));
    if state == "pending" || base.is_none() {
        return el("section", &[("id", "bar"), ("aria-label", "The bar")], body);
    }

    let mut facts = Html::default();
    if on_baseline {
        facts.push(dl_row("Baseline", text(&vt(c, base))));
        facts.push(dl_row("Since", time_html(str_of(&c["baseline"]["at"]))));
    } else {
        facts.push(dl_row("Record", text(&vt(c, rec_value))));
        let entry = record_entry(c);
        let login = str_of(&c["record"]["by"]);
        if !login.trim().is_empty() {
            let mut who = untrusted(login);
            if let Some(e) = entry {
                if key_label(e).is_some() {
                    who.push(text(" · "));
                    who.push(submission_link(c, e));
                }
            }
            facts.push(dl_row("Held by", who));
        }
        facts.push(dl_row("Since", time_html(str_of(&c["record"]["at"]))));
        if let (Some(v), Some(b)) = (rec_value, base) {
            facts.push(dl_row("On the baseline", text(&num::gain_text(c, v, b))));
        }
    }
    if state != "closed" {
        facts.push(dl_row("Minimum step", text(&min_step(c))));
    }
    body.push(el("dl", &[("class", "bar-facts")], facts));
    if on_baseline && state != "closed" {
        body.push(el(
            "p",
            &[("class", "bar-note")],
            text("No record yet: the baseline is the bar."),
        ));
    }
    if let Some(r) = chart::ruler(c) {
        body.push(r);
    }
    el("section", &[("id", "bar"), ("aria-label", "The bar")], body)
}

/// `#progress`: the chart at both sizes and the same facts as a sentence. None without a
/// baseline.
fn progress_section(c: &Value, generated_at: &str) -> Option<Html> {
    let wide = chart::record_chart(c, generated_at, ChartSize::Wide)?;
    let narrow = chart::record_chart(c, generated_at, ChartSize::Narrow)?;
    let note = chart::summary(c)?;
    let mut body = wide;
    body.push(narrow);
    body.push(el("p", &[("class", "chart-note")], text(&note)));
    Some(section("progress", "Progress", body))
}

/// A string cell from a submission, `—` when empty.
fn opt_text(v: &Value) -> Html {
    match v.as_str().filter(|s| !s.trim().is_empty()) {
        Some(s) => untrusted(s),
        None => text("—"),
    }
}

/// `#board`: the promoted rows. None without a baseline.
fn board_section(c: &Value) -> Option<Html> {
    let base = finite(&c["baseline"]["value"])?;
    let rows = arr(&c["board"]);
    if rows.is_empty() {
        let empty = el("p", &[("class", "empty")], text("No records yet."));
        return Some(section("board", "Leaderboard", empty));
    }
    let body = Html::concat(rows.iter().map(|r| {
        let v = finite(&r["value"]);
        let rank = r["rank"]
            .as_u64()
            .map_or("–".to_string(), |n| n.to_string());
        let gain = v.map_or("–".to_string(), |v| num::gain_text(c, v, base));
        let mut tr = td(text(&rank));
        tr.push(el("td", &[("class", "num")], text(&vt(c, v))));
        tr.push(el("td", &[("class", "num")], text(&gain)));
        tr.push(td(opt_text(&r["solver"])));
        tr.push(td(submission_link(c, r)));
        tr.push(td(opt_text(&r["model"])));
        tr.push(td(opt_text(&r["harness"])));
        tr.push(td(time_html(str_of(&r["at"]))));
        el("tr", &[], tr)
    }));
    let mut table = thead(&[
        "Rank",
        "Value",
        "On the baseline",
        "Who",
        "Submission",
        "Model",
        "Harness",
        "Date",
    ]);
    table.push(el("tbody", &[], body));
    Some(section(
        "board",
        "Leaderboard",
        el("table", &[("class", "board")], table),
    ))
}

/// A measured value over an entry's runs: the mean of numbers, `yes`/`no` for booleans
/// (`mixed` when the runs disagree), text as the first run has it.
#[derive(Clone, Debug, PartialEq)]
enum Measure {
    Num(f64),
    Bool(&'static str),
    Text(String),
}

impl Measure {
    /// `own`: the challenge, when this is the challenge's own metric (printed as the bar is).
    fn html(&self, own: Option<&Value>) -> Html {
        match self {
            Measure::Num(v) => text(&match own {
                Some(c) => vt(c, Some(*v)),
                None => num::measure_text(*v),
            }),
            Measure::Bool(w) => text(w),
            Measure::Text(s) => untrusted(s),
        }
    }
}

/// The runs' metric objects of `entry`.
fn run_metrics(entry: &Value) -> Vec<&serde_json::Map<String, Value>> {
    arr(&entry["runs"])
        .iter()
        .filter_map(|r| r["metrics"].as_object())
        .collect()
}

fn measure(entry: Option<&Value>, key: &str) -> Option<Measure> {
    let runs = run_metrics(entry?);
    let vals: Vec<&Value> = runs.iter().filter_map(|m| m.get(key)).collect();
    let first = *vals.first()?;
    if let Some(b) = first.as_bool() {
        let all = |x: bool| vals.iter().all(|v| v.as_bool() == Some(x));
        return Some(Measure::Bool(if all(b) {
            if b {
                "yes"
            } else {
                "no"
            }
        } else {
            "mixed"
        }));
    }
    if first.is_number() {
        let nums: Vec<f64> = vals.iter().filter_map(|v| finite(v)).collect();
        if nums.is_empty() {
            return None;
        }
        // Each divided first, so a sum of large values never overflows.
        let n = nums.len() as f64;
        return Some(Measure::Num(nums.iter().map(|x| x / n).sum()));
    }
    first.as_str().map(|s| Measure::Text(s.to_string()))
}

/// The baseline's entry (newest) in the attempts.
fn baseline_entry(c: &Value) -> Option<&Value> {
    arr(&c["attempts"])
        .iter()
        .find(|a| a["status"] == "baseline")
}

/// `#measured`: the labelled metrics on the baseline and the record, else the record's
/// run-1 metrics in a collapsed table. None when no run carries metrics.
fn measured_section(c: &Value) -> Option<Html> {
    let base = baseline_entry(c);
    // No record yet: the Record column is a dash.
    let rec = record_entry(c);
    let any = [base, rec]
        .iter()
        .flatten()
        .any(|e| !run_metrics(e).is_empty());
    if !any {
        return None;
    }
    let labels = arr(&c["context"]["metrics"]);
    if !labels.is_empty() {
        let rows = labels.iter().filter_map(|m| {
            let key = m["key"].as_str()?;
            let label = m["label"]
                .as_str()
                .filter(|l| !l.trim().is_empty())
                .unwrap_or(key);
            let (b, r) = (measure(base, key), measure(rec, key));
            let better = str_of(&m["better"]);
            // A metric where neither direction is better carries no sign.
            let change = match (&b, &r, better) {
                (Some(Measure::Num(b)), Some(Measure::Num(r)), "higher" | "lower") => {
                    num::change_text(*r, *b, better == "higher")
                }
                _ => "–".into(),
            };
            let own = (key == str_of(&c["metric"])).then_some(c);
            let cell = |m: &Option<Measure>| m.as_ref().map_or(text("–"), |m| m.html(own));
            let unit = str_of(&m["unit"]);
            let mut name = untrusted_plain(label);
            if !unit.trim().is_empty() {
                name.push(text(" "));
                name.push(el("span", &[("class", "unit")], untrusted_plain(unit)));
            }
            let mut tr = el("th", &[("scope", "row")], name);
            tr.push(el("td", &[("class", "num")], cell(&b)));
            tr.push(el("td", &[("class", "num")], cell(&r)));
            tr.push(el("td", &[("class", "num")], text(&change)));
            let better = match better {
                "higher" | "lower" => better,
                _ => "–",
            };
            tr.push(td(text(better)));
            Some(el("tr", &[], tr))
        });
        let mut table = thead(&["Measure", "Baseline", "Record", "Change", "Better"]);
        table.push(el("tbody", &[], Html::concat(rows)));
        return Some(section(
            "measured",
            "Measured",
            el("table", &[("class", "measured")], table),
        ));
    }
    let first = [rec, base]
        .into_iter()
        .flatten()
        .find_map(|e| run_metrics(e).into_iter().next())?;
    let rows = first.iter().map(|(k, v)| {
        let value = match v {
            Value::Bool(true) => text("yes"),
            Value::Bool(false) => text("no"),
            Value::Number(_) => text(&finite(v).map_or("–".into(), num::measure_text)),
            Value::String(s) => untrusted(s),
            _ => text("–"),
        };
        let mut tr = el("th", &[("scope", "row")], untrusted(k));
        tr.push(el("td", &[("class", "num")], value));
        el("tr", &[], tr)
    });
    let mut table = thead(&["Measure", "Value"]);
    table.push(el("tbody", &[], Html::concat(rows)));
    let mut details = el("summary", &[], text("All measured values"));
    details.push(el("table", &[("class", "measured")], table));
    Some(section("measured", "Measured", el("details", &[], details)))
}

/// The `<main>` of a challenge's page; the progress chart's time axis ends at `generated_at`.
pub(crate) fn challenge_page(
    c: &Value,
    _data: &Value,
    _cfg: &SiteConfig,
    generated_at: &str,
) -> Html {
    let title = c["title"]
        .as_str()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| str_of(&c["slug"]));
    let mut main = el("h1", &[], untrusted_plain(title));
    if let Some(s) = c["summary"].as_str().filter(|s| !s.trim().is_empty()) {
        main.push(el("p", &[("class", "summary")], untrusted_plain(s)));
    }
    main.push(bar_section(c));
    for part in [
        progress_section(c, generated_at),
        board_section(c),
        measured_section(c),
    ]
    .into_iter()
    .flatten()
    {
        main.push(part);
    }
    main
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::layout::{check_links, fixture_site};
    use serde_json::json;

    fn read(out: &std::path::Path, page: &str) -> String {
        std::fs::read_to_string(out.join(page)).unwrap()
    }

    #[test]
    fn the_bar_states_the_number_to_beat() {
        let (out, _) = fixture_site("bar");
        let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        assert!(p.contains("<p class=\"bar-value\">≥ 1.3553</p>"), "{p}");
        assert!(p.contains("Fee ratio vs the reference") && p.contains("higher is better"));
        assert!(p.contains("+34.18%") && p.contains("1% past the record"));
        assert!(p.contains("href=\"../aiken-lms/s/alice-unrolled.html\""));
        assert!(
            p.contains("class=\"chart chart-wide\"") && p.contains("class=\"chart chart-narrow\"")
        );
        assert!(p.contains("failed checks"));
        assert!(p.contains("<th scope=\"col\">Measure</th>"));
        assert!(p.contains("Script size") && p.contains("1852") && p.contains("1672"));
        assert!(p.contains("Fits one transaction") && p.contains(">yes<"));
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    #[test]
    fn a_pending_challenge_says_what_happens_next() {
        let repo = crate::pages::fixture::pq_repo();
        let r = repo.join("challenges/aiken-lms/results.jsonl");
        std::fs::write(&r, "").unwrap();
        let out = crate::paths::scratch("pending");
        crate::feed::build(
            &repo.join("challenges"),
            &out,
            "https://x",
            "2026-12-05T00:00:00Z",
        )
        .unwrap();
        let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        assert!(p.contains("The bar is set by the first run on main."));
        assert!(!p.contains("<svg"));
        for bad in ["NaN", "undefined", ">null<", "Infinity"] {
            assert!(!p.contains(bad), "{bad}");
        }
        assert_eq!(check_links(&out, "https://x"), Vec::<String>::new());
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    /// The fixture page, section by section.
    #[test]
    fn the_fixture_page_reads_in_order() {
        let (out, _) = fixture_site("challenge-order");
        let p = read(&out, "aiken-lms/index.html");
        let at = |s: &str| p.find(s).unwrap_or_else(|| panic!("{s} missing"));
        assert!(at("<h1>") < at("id=\"bar\"") && at("id=\"bar\"") < at("id=\"progress\""));
        assert!(
            at("id=\"progress\"") < at("id=\"board\"")
                && at("id=\"board\"") < at("id=\"measured\"")
        );
        // the bar's number comes before any other number in the section
        let bar = &p[at("id=\"bar\"")..at("id=\"progress\"")];
        assert!(bar.find("1.3553").unwrap() < bar.find("1.3418").unwrap());
        assert!(bar.contains("<dt>Held by</dt><dd><bdi>alice</bdi> · <a href=\"../aiken-lms/s/alice-unrolled.html\"><bdi>alice-unrolled</bdi></a></dd>"), "{bar}");
        assert!(
            bar.contains("<time datetime=\"2026-12-03T11:00:00Z\">")
                && bar.contains("class=\"ruler\"")
        );
        // leaderboard: three promoted rows, columns as asked
        let board = &p[at("id=\"board\"")..at("id=\"measured\"")];
        for col in [
            "Rank",
            "Value",
            "On the baseline",
            "Who",
            "Submission",
            "Model",
            "Harness",
            "Date",
        ] {
            assert!(
                board.contains(&format!("<th scope=\"col\">{col}</th>")),
                "{col}"
            );
        }
        assert_eq!(board.matches("<tr>").count(), 4);
        assert!(
            board.contains("+20.03%")
                && board.contains("<bdi>gpt-6</bdi>")
                && board.contains("<bdi>codex</bdi>")
        );
        // measured: big numbers with narrow no-break spaces, booleans without a change
        let m = &p[at("id=\"measured\"")..];
        assert!(m.contains("3\u{202F}383\u{202F}000\u{202F}000"), "{m}");
        assert!(
            m.contains("<td class=\"num\">1852</td><td class=\"num\">1672</td><td class=\"num\">+9.72%</td>"),
            "{m}"
        );
        assert!(!p.contains("<script>alert") && !p.contains("javascript:"));
        for bad in ["NaN", "undefined", ">null<", "inf<"] {
            assert!(!p.contains(bad), "{bad}");
        }
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
        assert_eq!(
            check_links(&out, "https://ryun1.github.io/cardano-pq-challenges"),
            Vec::<String>::new()
        );
    }

    fn cfg() -> SiteConfig {
        crate::pages::config::SiteConfig::default()
    }

    fn render(c: &Value) -> String {
        let _ = crate::pages::html::dropped_attrs();
        let h = challenge_page(c, &json!({}), &cfg(), "2026-12-05T00:00:00Z");
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
        let s = h.as_str().to_string();
        for bad in ["NaN", "undefined", ">null<", "inf<", "Infinity"] {
            assert!(!s.contains(bad), "{bad} in {s}");
        }
        s
    }

    /// A challenge nobody has beaten: the producer writes `record: null` until a promotion;
    /// a record object marked `status: "baseline"` reads the same.
    #[test]
    fn only_a_baseline_is_not_a_held_record() {
        let base = json!({"at": "2026-12-01T10:00:00Z", "stage": "baseline", "status": "baseline", "by": "maint",
                          "submission": "baseline", "commit": "", "value": 1.0,
                          "runs": [{"metrics": {"fee_ratio": 1.0, "fits_tx": true, "bytes": 1852}}]});
        let metrics = json!([
            {"key": "fee_ratio", "label": "Fee ratio", "better": "higher", "unit": ""},
            {"key": "fits_tx", "label": "Fits", "better": "", "unit": ""},
            {"key": "bytes", "label": "Size", "better": "lower", "unit": "bytes"}]);
        for record in [
            Value::Null,
            json!({"value": 1.0, "by": "maint", "at": "2026-12-01T10:00:00Z", "status": "baseline"}),
        ] {
            let c = json!({"slug": "x", "title": "X", "state": "open", "direction": "maximise", "metric": "fee_ratio",
                           "submission_mode": "patch", "min_improvement_bips": 100,
                           "baseline": {"value": 1.0, "at": "2026-12-01T10:00:00Z"},
                           "record": record, "to_beat": 1.01, "board": [], "attempts": [base.clone()], "patches": [],
                           "context": {"metrics": metrics.clone()}});
            let s = render(&c);
            assert!(s.contains("<p class=\"bar-value\">≥ 1.0100</p>"), "{s}");
            assert!(s.contains("<dt>Baseline</dt>") && !s.contains("<dt>Record</dt>"));
            assert!(s.contains("No record yet: the baseline is the bar."));
            assert!(!s.contains("Held by") && !s.contains("maint"), "{s}");
            assert!(s.contains("No records yet.") && s.contains("no record yet"));
            // measured: the record column is a dash, so is every change; the own metric
            // prints as the bar does
            assert!(
                s.contains("<th scope=\"row\">Fee ratio</th><td class=\"num\">1.0000</td><td class=\"num\">–</td><td class=\"num\">–</td>"),
                "{s}"
            );
            assert!(s.contains("<td class=\"num\">1852</td><td class=\"num\">–</td>"));
            assert!(!s.contains("±0.00%"));
            // closed with no record
            let mut closed = c.clone();
            closed["state"] = json!("closed");
            let s = render(&closed);
            assert!(
                s.contains(
                    "<p class=\"bar-lead\">Closed. No record was set; the baseline was 1.0000.</p>"
                ) && !s.contains("bar-value")
                    && !s.contains("Final record"),
                "{s}"
            );
        }
    }

    /// A metric whose author says neither direction is better shows no change; a negative
    /// number prints with U+2212.
    #[test]
    fn neutral_metrics_carry_no_sign() {
        let run = |v: f64, n: f64| json!([{"metrics": {"m": v, "n": n}}]);
        let c = json!({"slug": "x", "title": "X", "state": "open", "direction": "minimise", "metric": "m",
            "submission_mode": "patch", "min_improvement_bips": 0,
            "baseline": {"value": -2.0, "at": "2026-12-01T10:00:00Z"},
            "record": {"value": -3.5, "by": "a", "at": "2026-12-02T10:00:00Z", "submission": "a-x", "status": "promoted"},
            "to_beat": -3.6, "board": [],
            "attempts": [
                {"at": "2026-12-02T10:00:00Z", "stage": "promotion", "status": "promoted", "by": "a", "submission": "a-x",
                 "value": -3.5, "runs": run(-3.5, 7.0)},
                {"at": "2026-12-01T10:00:00Z", "stage": "baseline", "status": "baseline", "value": -2.0, "runs": run(-2.0, 5.0)}],
            "context": {"metrics": [{"key": "m", "label": "Em", "better": "lower", "unit": ""},
                                    {"key": "n", "label": "En", "better": "", "unit": ""}]}});
        let s = render(&c);
        assert!(
            s.contains("<th scope=\"row\">En</th><td class=\"num\">5</td><td class=\"num\">7</td><td class=\"num\">–</td><td>–</td>"),
            "{s}"
        );
        assert!(s.contains("<td class=\"num\">−2.0000</td><td class=\"num\">−3.5000</td><td class=\"num\">+75.00%</td>"), "{s}");
        assert!(
            s.contains("<p class=\"bar-value\">&lt; −3.6000</p>")
                || s.contains("<p class=\"bar-value\">< −3.6000</p>"),
            "{s}"
        );
        assert!(!s.contains(">-"), "an ASCII minus: {s}");
    }

    #[test]
    fn closed_minimised_and_in_place() {
        let c = json!({"slug": "g", "title": "", "state": "closed", "direction": "minimise", "metric": "length",
            "min_improvement_bips": 0, "baseline": {"value": 181.0, "at": "2026-09-30T15:38:29Z"},
            "record": {"value": 127.0, "by": "Ryun1", "at": "2026-09-30T15:46:42Z"}, "to_beat": 127.0,
            "board": [{"rank": 1, "value": 127.0, "solver": "Ryun1", "commit": "c365181c62898e047ecbeb19f803bac3da8fe6d7",
                       "model": "", "at": "2026-09-30T15:46:42Z"}],
            "attempts": [
                {"at": "2026-09-30T15:46:42Z", "stage": "promotion", "status": "promoted", "by": "Ryun1", "value": 127.0,
                 "commit": "c365181c62898e047ecbeb19f803bac3da8fe6d7", "page": "g/s/c365181c62898e047ecbeb19f803bac3da8fe6d7.html",
                 "runs": [{"metrics": {"length": 127, "n": 14, "big": 12345678.0, "<b>": "x<y"}}]},
                {"at": "2026-09-30T15:38:29Z", "stage": "baseline", "status": "baseline", "by": "Ryun1", "value": 181.0,
                 "commit": "", "runs": []}]});
        let s = render(&c);
        assert!(s.contains("<h1>g</h1>"));
        assert!(
            s.contains(
                "<p class=\"bar-lead\">Closed. Final record</p><p class=\"bar-value\">127</p>"
            ),
            "{s}"
        );
        assert!(
            s.contains("length, lower is better")
                && !s.contains("Minimum step")
                && !s.contains("bar ≥")
        );
        assert!(s.contains("+29.83%"), "{s}"); // 181 → 127, lower is better
        assert!(s.contains(
            "href=\"../g/s/c365181c62898e047ecbeb19f803bac3da8fe6d7.html\"><bdi>c365181</bdi>"
        ));
        assert!(
            s.contains("<td><span>—</span></td>") || s.contains("<td>—</td>"),
            "{s}"
        );
        assert!(
            s.contains("12\u{202F}345\u{202F}678")
                && s.contains("&lt;b&gt;")
                && s.contains("x&lt;y")
        );
        assert!(!s.contains("<b>"));
    }

    #[test]
    fn hostile_rows_are_text() {
        let evil = "\"><script>alert(1)</script>\u{202E}";
        let c = json!({"slug": "h", "title": evil, "state": "open", "direction": "maximise", "metric": evil,
            "min_improvement_bips": 250, "baseline": {"value": 2.0, "at": "t0"},
            "record": {"value": 3.0, "by": evil, "at": evil, "submission": "javascript:alert(1)"}, "to_beat": 3.075,
            "board": [{"rank": 1, "value": 3.0, "solver": evil, "submission": "javascript:alert(1)", "model": evil,
                       "harness": evil, "at": evil}],
            "attempts": [{"at": evil, "status": "promoted", "stage": "promotion", "value": 3.0, "by": evil,
                          "submission": "javascript:alert(1)", "page": "javascript:alert(1)",
                          "runs": [{"metrics": {evil: evil}}]}]});
        let s = render(&c);
        assert!(
            !s.contains("<script") && !s.contains('\u{202E}') && !s.contains("href="),
            "{s}"
        );
        assert!(s.contains("2.5% past the record") && s.contains("+50.00%"));
    }

    #[test]
    fn no_metrics_anywhere_leaves_the_section_out() {
        let c = json!({"slug": "n", "title": "N", "state": "open", "direction": "maximise", "metric": "m",
            "min_improvement_bips": 100, "baseline": {"value": 1.0, "at": "2026-12-01T00:00:00Z"},
            "record": {"value": 1.0, "status": "baseline"}, "to_beat": 1.01,
            "context": {"metrics": [{"key": "m", "label": "Em", "better": "higher", "unit": ""}]},
            "attempts": [{"at": "2026-12-01T00:00:00Z", "status": "baseline", "stage": "baseline", "value": 1.0}]});
        let s = render(&c);
        assert!(!s.contains("id=\"measured\"") && s.contains("Em, higher is better"));
    }
}
