//! A challenge's page (`<slug>/index.html`): the bar to beat and how to enter, the progress
//! chart, the leaderboard and the measured values; then every attempt, the lineage, how it is
//! judged and what that does not check, the context, reference points and data links.
//!
//! Every string from a submission (login, id, model, harness, metric keys and string values
//! from runs) goes in through `untrusted`; links only through `Href::internal` of a `page`
//! the data layer wrote. No class or id is derived from data.

use serde_json::Value;

use super::chart::{self, ChartSize};
use super::config::SiteConfig;
use super::html::{
    a, caption, el, stack_cell, stack_col, stack_row, stack_row_head, stack_table, table_wrap,
    text, untrusted, untrusted_plain, wrapped_table, Href, Html,
};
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

/// The column headings of a `stack` table.
fn stack_cols(cols: &[&str]) -> Html {
    Html::concat(cols.iter().map(|c| stack_col(text(c))))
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
        // Closed before any run on main: nothing to call a record.
        "closed" if base.is_none() && rec_value.is_none() => body.push(el(
            "p",
            &[("class", "bar-lead")],
            text("Closed without a result."),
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
            if let Some(note) = num::paired_bar_note(c) {
                body.push(el("p", &[("class", "bar-note")], text(&note)));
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
        facts.push(dl_row("Minimum step", text(&num::min_step(c))));
    }
    body.push(el("dl", &[("class", "bar-facts")], facts));
    if on_baseline && state != "closed" {
        body.push(el(
            "p",
            &[("class", "bar-note")],
            text(&num::no_record_note(c)),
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
        None => text("–"),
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
        let mut tr = stack_cell("Rank", "", text(&rank));
        tr.push(stack_cell("Value", "num", value_html(c, v)));
        tr.push(stack_cell("On the baseline", "num", text(&gain)));
        tr.push(stack_cell("Who", "", opt_text(&r["solver"])));
        tr.push(stack_cell("Submission", "", submission_link(c, r)));
        tr.push(stack_cell("Model", "", opt_text(&r["model"])));
        tr.push(stack_cell("Harness", "", opt_text(&r["harness"])));
        tr.push(stack_cell("Date", "", time_html(str_of(&r["at"]))));
        stack_row(&[], tr)
    }));
    let cols = stack_cols(&[
        "Rank",
        "Value",
        "On the baseline",
        "Who",
        "Submission",
        "Model",
        "Harness",
        "Date",
    ]);
    let cap = caption(text("Leaderboard"), false);
    // Wrapped: a long id or model scrolls the table, never the page.
    Some(section(
        "board",
        "Leaderboard",
        table_wrap("Leaderboard", stack_table("board", cap, cols, body)),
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
            Measure::Num(v) => match own {
                Some(c) => text(&vt(c, Some(*v))),
                None => num::measure_html(*v),
            },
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
            let mut tr = stack_row_head(name);
            tr.push(stack_cell("Baseline", "num", cell(&b)));
            tr.push(stack_cell("Record", "num", cell(&r)));
            tr.push(stack_cell("Improvement", "num", text(&change)));
            let better = match better {
                "higher" | "lower" => better,
                _ => "–",
            };
            tr.push(stack_cell("Better", "", text(better)));
            Some(stack_row(&[], tr))
        });
        let cols = stack_cols(&["Measure", "Baseline", "Record", "Improvement", "Better"]);
        let cap = caption(text("Measured on the baseline and the record"), false);
        return Some(section(
            "measured",
            "Measured",
            stack_table("measured", cap, cols, Html::concat(rows)),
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
            Value::Number(_) => finite(v).map_or(text("–"), num::measure_html),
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
    details.push(wrapped_table("measured", "All measured values", table));
    Some(section("measured", "Measured", el("details", &[], details)))
}

/// The `<main>` of a challenge's page; the progress chart's time axis ends at `generated_at`.
/// `base_url` (where the site is served) is printed in the agent line of `#enter`.
pub(crate) fn challenge_page(
    c: &Value,
    _data: &Value,
    cfg: &SiteConfig,
    generated_at: &str,
    base_url: &str,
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
    // Enter straight after the bar, where the wide layout shows it beside the bar and the
    // phone layout under it: reading order, tab order and the DOM agree.
    main.push(enter_section(c, cfg, base_url));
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
    main.push(second_half(c, cfg));
    main
}

// ---- Task 9: the second half of the page: enter, attempts, lineage, judging, context. ----
//
// Repository text (PROMPT.md, SUBMITTING.md steps, context.toml, targets, THREAT_MODEL.md)
// goes in through `text`/`untrusted_plain`; submission text (login, id, reason, a declared
// parent) through `untrusted`. The only data-derived attribute value is `data-by`, a login
// that passes `ident`.

use super::brief;
use super::html::{ident, Repo};
use super::lineage;
use crate::patch::strip_invisible;

/// A number as the page prints it: `value_text`, with U+2212 for minus.
fn value_html(c: &Value, v: Option<f64>) -> Html {
    text(&num::minus(&num::value_by_bar(c, v)))
}

/// Text with `code` spans between backticks, as `brief::limit_rows` writes them.
fn code_text(s: &str) -> Html {
    Html::concat(s.split('`').enumerate().map(|(i, part)| {
        if i % 2 == 1 {
            el("code", &[], text(part))
        } else {
            text(part)
        }
    }))
}

/// The repository, when the site may link to it.
fn public_repo(cfg: &SiteConfig) -> Option<(Repo, &str)> {
    let r = cfg.repo.as_deref().filter(|_| cfg.public_repo)?;
    Some((Repo::parse(r)?, r))
}

/// `<button class="copy" data-copy="…" hidden>`: Task 12's script shows it and copies `target`.
fn copy_button(target: &'static str, label: &str) -> Html {
    el(
        "button",
        &[
            ("type", "button"),
            ("class", "copy"),
            ("data-copy", target),
            ("hidden", ""),
        ],
        text(label),
    )
}

/// The lead sentence of `#enter`, as the old page's `enter()` wrote it.
fn enter_lead(c: &Value, cfg: &SiteConfig) -> Html {
    let slug = str_of(&c["slug"]);
    let mut lead;
    if c["type"] == "research" {
        lead = text("Open a pull request that adds one directory under ");
        lead.push(el(
            "code",
            &[],
            text(&format!("challenges/{slug}/submissions/")),
        ));
        lead.push(text(". CI judges it and comments the result on the PR."));
        return el("p", &[("class", "enter-lead")], lead);
    }
    if c["submission_mode"] == "patch" {
        lead = text(if cfg.public_repo {
            "Open a pull request from your fork that adds one file, "
        } else {
            "Open a pull request that adds one file, "
        });
        lead.push(el(
            "code",
            &[],
            text(&format!(
                "challenges/{slug}/submissions/yourlogin-short-name.patch"
            )),
        ));
    } else {
        lead = text("Open a pull request that changes only ");
        for (i, e) in arr(&c["editable"])
            .iter()
            .filter_map(Value::as_str)
            .enumerate()
        {
            if i > 0 {
                lead.push(text(", "));
            }
            lead.push(el("code", &[], text(&format!("challenges/{slug}/{e}"))));
        }
    }
    lead.push(text(". CI scores it and comments the result on the PR."));
    el("p", &[("class", "enter-lead")], lead)
}

/// The `SUBMITTING.md` steps, each split into a head and a body at its first `. ` as before.
fn steps_list(c: &Value) -> Option<Html> {
    let steps: Vec<&str> = arr(&c["submit_steps"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect();
    if steps.is_empty() {
        return None;
    }
    let items = steps.iter().map(|t| {
        let body = match t.find(". ").filter(|&i| i > 0 && i < 80) {
            Some(i) => {
                let mut b = el("span", &[("class", "step-head")], text(&t[..=i]));
                b.push(text(" "));
                b.push(el("span", &[("class", "step-body")], text(&t[i + 2..])));
                b
            }
            None => el("span", &[("class", "step-head")], text(t)),
        };
        el("li", &[], body)
    });
    Some(el("ol", &[("class", "steps")], Html::concat(items)))
}

/// `#limits`: what a submission must stay within, as a `<dl>`.
fn limits_html(c: &Value) -> Option<Html> {
    let rows = brief::limit_rows(c);
    if rows.is_empty() {
        return None;
    }
    let dl = Html::concat(rows.into_iter().map(|(term, value)| {
        let value = if term == "Builds-on" {
            brief::BUILDS_ON_PAGE.to_string()
        } else {
            value
        };
        dl_row(term, code_text(&value))
    }));
    let mut h = el("h3", &[("id", "limits")], text("Limits"));
    h.push(el("dl", &[("class", "limits")], dl));
    Some(h)
}

/// `#enter`: the lead, the commands (patch mode), the steps, the agent prompt and line, the
/// limits. A closed challenge says so and nothing else. A pending one (no baseline yet) is
/// open to entries: it reads as an open one, with a note that the bar is not set yet.
fn enter_section(c: &Value, cfg: &SiteConfig, base_url: &str) -> Html {
    if c["state"] == "closed" {
        let p = el(
            "p",
            &[("class", "enter-lead")],
            text("This challenge is closed to new submissions."),
        );
        return section("enter", "Enter", p);
    }
    let slug = str_of(&c["slug"]);
    let mut body = enter_lead(c, cfg);
    if !cfg.public_repo {
        body.push(el(
            "p",
            &[("class", "enter-note")],
            text(brief::PRIVATE_REPO),
        ));
    }
    if c["state"] == "pending" {
        body.push(el(
            "p",
            &[("class", "enter-note")],
            text("No baseline has been scored yet: the bar is set by the first run on main."),
        ));
    }
    let commands = brief::enter_commands(c, cfg);
    if let Some([setup, after]) = &commands {
        // Two blocks, each with its own Copy button (the script copies its target's text).
        let blocks = [
            (
                "Set up",
                brief::SETUP_LEAD.to_string(),
                setup,
                "enter-setup",
                "Copy set-up commands",
            ),
            (
                "After editing",
                brief::after_lead(slug),
                after,
                "enter-after",
                "Copy after-editing commands",
            ),
        ];
        for (head, lead, lines, id, label) in blocks {
            body.push(el("h3", &[], text(head)));
            body.push(el("p", &[], code_text(&lead)));
            let code = el("code", &[("id", id)], text(&lines.join("\n")));
            body.push(el("pre", &[("class", "cmds"), ("tabindex", "0")], code));
            body.push(copy_button(id, label));
        }
        if let Some(note) = brief::builds_on_note(c) {
            body.push(el("p", &[("class", "builds-on-note")], code_text(&note)));
        }
    }
    if let Some(steps) = steps_list(c) {
        // Under the commands, SUBMITTING.md's steps explain them.
        if commands.is_some() {
            body.push(el("h3", &[], text("What the commands do")));
        }
        body.push(steps);
    }
    let prompt = c["prompt"].as_str().filter(|p| !p.trim().is_empty());
    // Shown when the challenge has a brief; the base is checked again by `pages::base_url`.
    let agent = super::base_url(base_url)
        .ok()
        .filter(|_| c["agent"].is_string())
        .map(|base| format!("Read {base}/{slug}/agent.md and follow it."));
    if prompt.is_some() || agent.is_some() {
        body.push(el("h3", &[], text("With a coding agent")));
    }
    if let Some(p) = prompt {
        body.push(el("pre", &[("id", "agent-prompt")], text(p)));
        body.push(copy_button("agent-prompt", "Copy agent prompt"));
    }
    if let Some(line) = agent {
        let lead = if prompt.is_some() {
            "Or give your agent one line:"
        } else {
            "Give your agent one line:"
        };
        body.push(el("p", &[("class", "agent-lead")], text(lead)));
        body.push(el(
            "p",
            &[("class", "agent-line")],
            el("code", &[], text(&line)),
        ));
    }
    if let Some(l) = limits_html(c) {
        body.push(l);
    }
    section("enter", "Enter", body)
}

/// A long measured float to 6 significant figures (`1.0211453723953268` → `1.02115`).
fn six_figures(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return format!("{v}");
    }
    let mag = v.abs().log10().floor() as i64;
    let decimals = (5 - mag).clamp(0, 17) as usize;
    format!("{v:.decimals$}")
}

/// A reason with each long measured float cut to 6 significant figures (when that is
/// shorter than what was written), as the old page's `tidy()` shortened them. If that would make two
/// different numbers in the reason read the same (`0.000123 beats 0.000131`, a ratio just
/// under its bar), the reason is kept exactly as it was.
fn tidy(s: &str) -> String {
    let b = s.as_bytes();
    // (start, end, value as written, text to show)
    let mut nums: Vec<(usize, usize, f64, String)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let mut end = i;
        if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
            end = i + 1;
            while end < b.len() && b[end].is_ascii_digit() {
                end += 1;
            }
        }
        i = end;
        // Digits and '.' are ASCII: these slices never split a character.
        let written = &s[start..end];
        let Ok(v) = written.parse::<f64>() else {
            continue;
        };
        // Shortened only when the six figures are shorter than what was written, and only
        // inside about 1e-12..1e15, where six figures with at most 17 decimals are exact
        // enough (smaller would read 0, larger or overflowing would read `inf`).
        let six = six_figures(v);
        let in_range = v.is_finite() && (v == 0.0 || (1e-12..1e15).contains(&v.abs()));
        let shown = if in_range && written.contains('.') && six.len() < written.len() {
            six
        } else {
            written.to_string()
        };
        nums.push((start, end, v, shown));
    }
    let reads = |t: &str| t.parse::<f64>().ok();
    for (x, y) in nums.iter().flat_map(|x| nums.iter().map(move |y| (x, y))) {
        if x.2 != y.2 && reads(&x.3) == reads(&y.3) {
            return s.to_string();
        }
    }
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    for (start, end, _, shown) in &nums {
        out.push_str(&s[at..*start]);
        out.push_str(shown);
        at = *end;
    }
    out.push_str(&s[at..]);
    out
}

/// The stage of an attempt in words.
fn stage_html(stage: &str) -> Html {
    match stage {
        "pr" => text("PR check"),
        "promotion" => text("Decision on main"),
        "" => text("–"),
        other => untrusted(other),
    }
}

/// `#attempts`: every attempt but the baseline, newest first, failures included. In place, a
/// PR check and the decision on main are separate rows (they share no key to pair them on).
fn attempts_section(c: &Value, cfg: &SiteConfig) -> Html {
    let mut body = Html::default();
    let pulls = public_repo(cfg)
        .and_then(|(_, r)| Href::github(&format!("https://github.com/{r}/pulls")))
        .map(|h| el("p", &[], a(Some(&h), text("Open pull requests on GitHub"))))
        .unwrap_or_default();
    // enhance.js lists this challenge's open pull requests here, from the deploy's state.json.
    let slug = str_of(&c["slug"]);
    let mut box_attrs: Vec<(&'static str, &str)> = vec![("id", "open-prs")];
    // Mounted only for a public repository: a private one's pull requests are not published.
    // The repository a listed pull request must belong to is the one this page's own GitHub
    // links use (site.toml, checked), never anything state.json says.
    if cfg.public_repo && crate::challenge::is_slug(slug) {
        box_attrs.push(("data-slug", slug));
        if let Some((_, r)) = public_repo(cfg) {
            box_attrs.push(("data-repo", r));
        }
    }
    body.push(el("div", &box_attrs, pulls));
    let rows: Vec<(usize, &Value)> = arr(&c["attempts"])
        .iter()
        .enumerate()
        .filter(|(_, a)| a["stage"] != "baseline" && a["status"] != "baseline")
        .collect();
    if rows.is_empty() {
        body.push(el("p", &[("class", "empty")], text("No attempts yet.")));
        return section("attempts", "Attempts", body);
    }
    body.push(el(
        "form",
        &[("class", "filters"), ("hidden", "")],
        Html::default(),
    ));
    let trs = Html::concat(rows.iter().map(|&(i, r)| {
        let stage = str_of(&r["stage"]);
        let outcome = num::attempt_outcome(c, i);
        let class = outcome.2;
        let by = strip_invisible(str_of(&r["by"]));
        let mut attrs: Vec<(&'static str, &str)> = vec![("data-status", class)];
        if let Some(b) = ident(by.trim()) {
            attrs.push(("data-by", b));
        }
        let sub = match key_label(r) {
            Some(label) => {
                let href = r["page"].as_str().and_then(|p| Href::internal(p, DEPTH));
                a(href.as_ref(), untrusted(&label))
            }
            None => text("–"),
        };
        let value = finite(&r["value"]);
        let mut tr = stack_cell("When", "", time_html(str_of(&r["at"])));
        tr.push(stack_cell("Who", "", opt_text(&r["by"])));
        tr.push(stack_cell("Submission", "", sub));
        tr.push(stack_cell("Stage", "", stage_html(stage)));
        tr.push(stack_cell("Outcome", "", super::hub::badge(outcome)));
        tr.push(stack_cell("Value", "num", value_html(c, value)));
        tr.push(stack_cell(
            "Why",
            "",
            opt_text(&Value::String(tidy(str_of(&r["reason"])))),
        ));
        stack_row(&attrs, tr)
    }));
    let cols = stack_cols(&[
        "When",
        "Who",
        "Submission",
        "Stage",
        "Outcome",
        "Value",
        "Why",
    ]);
    let cap = caption(text("Attempts, newest first"), false);
    body.push(stack_table("attempts", cap, cols, trs));
    section("attempts", "Attempts", body)
}

/// `#lineage`: who built on whom. Patch mode only.
fn lineage_section(c: &Value) -> Option<Html> {
    let tree = lineage::lineage(c, DEPTH)?;
    let mut body = el(
        "p",
        &[("class", "lineage-note")],
        text("Each submission names the one it builds on. Every patch still applies to the frozen baseline."),
    );
    body.push(tree);
    Some(section("lineage", "Lineage", body))
}

const PATCH_JUDGING: [&str; 6] = [
    "The gate checks the pull request adds one patch file and nothing else.",
    "CI applies it to the frozen baseline and scores it once: a claim.",
    "A patch that verifies is landed on main; one that fails stays open for another push.",
    FRESH_SEEDS,
    "It becomes the record only if both runs clear the bar.",
    "A patch rejected on main is removed.",
];

const INPLACE_JUDGING: [&str; 6] = [
    "The gate checks the pull request changes only the challenge's editable files.",
    "CI scores it once: a claim.",
    "A maintainer merges it.",
    FRESH_SEEDS,
    "It becomes the record only if both runs clear the bar.",
    "A change that does not become the record is reverted.",
];

/// What the two runs on main must do (`pipeline::record`: runs that disagree on clearing the bar
/// are recorded as `infra_failed`, which sets no record).
const PAIRING: &str = "A record needs two independent runs on main with fresh seeds, and both must clear the bar. If one clears it and the other does not, the decision is recorded as a failed run and sets no record.";
const PAIRING_FIXED: &str = "A record needs two independent runs on main, and both must clear the bar. If one clears it and the other does not, the decision is recorded as a failed run and sets no record.";

/// The step that runs twice on main; inputs that are not salted have no seeds to draw.
const FRESH_SEEDS: &str =
    "On main, two independent runs with fresh seeds score it against the current record.";
const FIXED_INPUTS: &str =
    "On main, two independent runs score it against the current record, on the same fixed inputs.";

/// The gate's rules, one line each: patch mode from `docs/pipeline.md` "Gate rules", in
/// place from its diagram ("which challenge; diff + full head tree (modes, symlinks,
/// gitlinks, size cap, Rust token policy)") and `pipeline::gate_checks`. Code in backticks.
fn gate_rules(c: &Value) -> Vec<String> {
    let slug = str_of(&c["slug"]);
    let bytes = |k: &str| c[k].as_u64().map_or("the cap".to_string(), num::bytes_text);
    if c["submission_mode"] == "patch" {
        vec![
            format!("The pull request adds exactly one file, `challenges/{slug}/submissions/<id>.patch`, and changes nothing else."),
            "The challenge is open.".into(),
            "The id is well-formed and starts with the pull request author's login and a hyphen.".into(),
            "The id has not landed on main before and has no decision on main.".into(),
            format!("The file is a regular file of at most {}.", bytes("max_patch_bytes")),
            format!("The header names this challenge, every path is editable, the diff applies to the baseline, and the patched tree is at most {} and differs from the baseline.", bytes("max_bytes")),
            "Builds-on is `baseline` or a landed patch.".into(),
            "The patched tree differs from every landed patch's tree, so a copy cannot land as a new entry.".into(),
        ]
    } else {
        vec![
            format!("Every changed path is under one challenge, `challenges/{slug}/`."),
            "The challenge is open.".into(),
            "Only the challenge's editable paths change.".into(),
            "Nothing in the editable tree is a symlink or a gitlink, and every path is canonical.".into(),
            format!("The editable tree is at most {}.", bytes("max_bytes")),
            "A Rust challenge's source passes its token policy; a Haskell challenge's, its source policy.".into(),
        ]
    }
}

/// `#judging`: the steps from a pull request to a record, the gate's rules and the facts of
/// the measurement (`judging`, the feed's `bar` and the runner).
fn judging_section(c: &Value) -> Html {
    let patch = c["submission_mode"] == "patch";
    let steps = if patch {
        PATCH_JUDGING
    } else {
        INPLACE_JUDGING
    };
    let mut body = el(
        "ol",
        &[("class", "judging-steps")],
        Html::concat(steps.iter().map(|&s| {
            let fixed = c["judging"]["salted_inputs"] == false;
            el(
                "li",
                &[],
                text(if s == FRESH_SEEDS && fixed {
                    FIXED_INPUTS
                } else {
                    s
                }),
            )
        })),
    );
    body.push(el(
        "h3",
        &[("id", "gate-rules")],
        text("What the gate checks"),
    ));
    body.push(el(
        "ol",
        &[("class", "gate-rules")],
        Html::concat(gate_rules(c).iter().map(|r| el("li", &[], code_text(r)))),
    ));
    let j = &c["judging"];
    let mut facts = Html::default();
    if let Some(v) = j["statistic"].as_str().filter(|v| !v.trim().is_empty()) {
        facts.push(dl_row("Statistic", untrusted_plain(v)));
    }
    // What `pipeline::record` does with the two runs; the feed's `bar.pairing` says it in its
    // own (stable) words.
    facts.push(dl_row(
        "Pairing",
        text(if j["salted_inputs"] == false {
            PAIRING_FIXED
        } else {
            PAIRING
        }),
    ));
    if let Some(v) = j["runner"].as_str().filter(|v| !v.trim().is_empty()) {
        facts.push(dl_row("Runner", untrusted_plain(v)));
    }
    if let Some(salted) = j["salted_inputs"].as_bool() {
        facts.push(dl_row(
            "Inputs",
            text(if salted { "Salted per run" } else { "Fixed" }),
        ));
    }
    if patch {
        facts.push(dl_row(
            "Large jumps",
            text("Promoted automatically; the verifier's checks are the only guard."),
        ));
    }
    body.push(el("dl", &[("class", "judging")], facts));
    section("judging", "How it is judged", body)
}

/// `#not-checked`: the threat model's sections, the context's cautions, and a link to the
/// whole threat model when the repository is public. None when there is nothing to say.
fn not_checked_section(c: &Value, cfg: &SiteConfig) -> Option<Html> {
    let mut body = Html::default();
    let sections = arr(&c["threat_model"]);
    for s in sections {
        let items: Vec<&str> = arr(&s["items"]).iter().filter_map(Value::as_str).collect();
        if items.is_empty() {
            continue;
        }
        body.push(el("h3", &[], untrusted_plain(str_of(&s["title"]))));
        body.push(el(
            "ul",
            &[],
            Html::concat(items.iter().map(|i| el("li", &[], untrusted_plain(i)))),
        ));
    }
    let cautions: Vec<&str> = arr(&c["context"]["cautions"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect();
    if !cautions.is_empty() {
        body.push(el("h3", &[], text("What the score leaves out")));
        body.push(el(
            "ul",
            &[],
            Html::concat(cautions.iter().map(|t| el("li", &[], untrusted_plain(t)))),
        ));
    }
    if body.is_empty() {
        return None;
    }
    if !sections.is_empty() {
        let path = format!("challenges/{}/THREAT_MODEL.md", str_of(&c["slug"]));
        if let Some(h) = public_repo(cfg).and_then(|(r, _)| Href::blob(&r, &path)) {
            body.push(el(
                "p",
                &[("class", "threat-link")],
                a(Some(&h), text("Read the full threat model")),
            ));
        }
    }
    Some(section(
        "not-checked",
        "What is checked, and what is not",
        body,
    ))
}

/// A `<p class=…>` of repository text, when it is not blank.
fn para(class: &'static str, s: &str) -> Option<Html> {
    (!s.trim().is_empty()).then(|| el("p", &[("class", class)], untrusted_plain(s)))
}

/// `#why`: `context.toml`, as the old page's `contextSection` (cautions are in
/// `#not-checked`). None without a one-line summary, as before.
fn why_section(c: &Value) -> Option<Html> {
    let x = &c["context"];
    let one = x["one_line"].as_str().filter(|s| !s.trim().is_empty())?;
    let mut body = el("p", &[("class", "ctx-lead")], untrusted_plain(one));
    body.push(para("ctx-p", str_of(&x["stakes"])).unwrap_or_default());
    let flow: Vec<&Value> = arr(&x["flow"])
        .iter()
        .filter(|f| !str_of(&f["label"]).trim().is_empty())
        .collect();
    if !flow.is_empty() {
        body.push(el("h3", &[], text("Where it sits")));
        let items = flow.iter().map(|f| {
            let here = f["this_challenge"] == true;
            let mut li = el(
                "span",
                &[("class", "ctx-step")],
                untrusted_plain(str_of(&f["label"])),
            );
            if here {
                li.push(text(" "));
                li.push(el(
                    "span",
                    &[("class", "out out-wait")],
                    text("this challenge"),
                ));
            }
            if let Some(d) = para("ctx-detail", str_of(&f["detail"])) {
                li.push(d);
            }
            if here {
                el("li", &[("class", "ctx-here")], li)
            } else {
                el("li", &[], li)
            }
        });
        body.push(el("ol", &[("class", "ctx-flow")], Html::concat(items)));
    }
    let k = &x["calls"];
    if let Some(v) = k["value"].as_str().filter(|s| !s.trim().is_empty()) {
        body.push(el("h3", &[], text("How often it runs")));
        body.push(el("p", &[("class", "ctx-p")], untrusted_plain(v)));
        body.push(para("ctx-detail", str_of(&k["basis"])).unwrap_or_default());
        let src = str_of(&k["source"]);
        body.push(
            para("ctx-source", &format!("Source: {src}"))
                .filter(|_| !src.trim().is_empty())
                .unwrap_or_default(),
        );
    }
    let levers: Vec<&Value> = arr(&x["value_levers"])
        .iter()
        .filter(|l| !str_of(&l["quantity"]).trim().is_empty())
        .collect();
    if !levers.is_empty() {
        body.push(el("h3", &[], text("What an improvement is worth")));
        let items = levers.iter().map(|l| {
            let est = l["is_estimate"] == true;
            let mut li = el(
                "strong",
                &[("class", "ctx-qty")],
                untrusted_plain(str_of(&l["quantity"])),
            );
            if est {
                li.push(text(" "));
                li.push(el("span", &[("class", "out out-plain")], text("estimate")));
            }
            if let Some(s) = para("ctx-detail", str_of(&l["statement"])) {
                li.push(s);
            }
            let src = str_of(&l["source"]);
            if !src.trim().is_empty() {
                let label = if est { "Method: " } else { "Source: " };
                li.push(para("ctx-source", &format!("{label}{src}")).unwrap_or_default());
            }
            el("li", &[], li)
        });
        body.push(el("ul", &[("class", "ctx-levers")], Html::concat(items)));
    }
    if let Some(w) = para("ctx-p", str_of(&x["why_this_instance"])) {
        body.push(el("h3", &[], text("Why these inputs")));
        body.push(w);
    }
    let sources: Vec<&str> = arr(&x["sources"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect();
    if !sources.is_empty() {
        body.push(el("h3", &[], text("Sources")));
        body.push(el(
            "ul",
            &[("class", "ctx-list ctx-sources")],
            Html::concat(sources.iter().map(|s| el("li", &[], untrusted_plain(s)))),
        ));
    }
    Some(section("why", "Why it matters", body))
}

/// The `[[targets]]` with a label: the rows of either kind of `#targets`.
fn labelled_targets(c: &Value) -> Vec<&Value> {
    arr(&c["targets"])
        .iter()
        .filter(|t| !str_of(&t["label"]).trim().is_empty())
        .collect()
}

/// A target's name cell: its label, then its year.
fn target_name(t: &Value) -> Html {
    let mut name = el("strong", &[], untrusted_plain(str_of(&t["label"])));
    if let Some(y) = t["year"].as_u64() {
        name.push(text(" "));
        name.push(el("span", &[("class", "sub")], text(&y.to_string())));
    }
    name
}

/// A target's `status` and `comparable` in words.
fn status_word(s: &str) -> &str {
    match s {
        "measured-here" => "measured here",
        _ => s,
    }
}

fn comparable_word(s: &str) -> &str {
    match s {
        "exact" => "like for like",
        "different" => "different setup",
        _ => s,
    }
}

/// `#targets` of either kind: the note, the table, then each target's note and source.
fn targets_body(ts: &[&Value], table: Html) -> Html {
    let mut body = el(
        "p",
        &[("class", "block-note")],
        text("Outside results, for context. Never ranked with submissions."),
    );
    body.push(wrapped_table("targets", "Reference points", table));
    let notes = Html::concat(ts.iter().map(|t| {
        let mut li = el(
            "strong",
            &[],
            untrusted_plain(&format!("{}: ", str_of(&t["label"]))),
        );
        let note = str_of(&t["note"]);
        if !note.trim().is_empty() {
            li.push(untrusted_plain(&format!("{note} ")));
        }
        li.push(el(
            "span",
            &[("class", "ctx-source")],
            untrusted_plain(&format!("Source: {}", str_of(&t["source"]))),
        ));
        el("li", &[], li)
    }));
    body.push(el("ul", &[("class", "ctx-list ctx-sources")], notes));
    section("targets", "Reference points", body)
}

/// `#targets`: outside reference points from `[[targets]]`, never ranked with submissions.
fn targets_section(c: &Value) -> Option<Html> {
    let ts = labelled_targets(c);
    if ts.is_empty() {
        return None;
    }
    // As the bar: with nothing promoted, the baseline holds the record.
    let rec = if num::record_is_baseline(c) {
        finite(&c["baseline"]["value"])
    } else {
        finite(&c["record"]["value"]).or_else(|| finite(&c["baseline"]["value"]))
    };
    let maximise = c["direction"] == "maximise";
    let rows = Html::concat(ts.iter().map(|t| {
        let name = target_name(t);
        let comparable = str_of(&t["comparable"]);
        let mut kind = untrusted_plain(&format!("{}, ", status_word(str_of(&t["status"]))));
        let class = if comparable == "exact" {
            "out out-wait"
        } else {
            "out"
        };
        kind.push(el(
            "span",
            &[("class", class)],
            untrusted_plain(comparable_word(comparable)),
        ));
        let v = finite(&t["value"]);
        let cmp = match (comparable, v, rec) {
            ("exact", Some(v), Some(r)) if r == v => "the record matches it",
            ("exact", Some(v), Some(r)) if (maximise && r > v) || (!maximise && r < v) => {
                "the record beats it"
            }
            ("exact", Some(_), Some(_)) => "the record trails it",
            ("exact", _, _) => "no record yet",
            _ => "context only",
        };
        let mut tr = td(name);
        tr.push(el("td", &[("class", "num")], value_html(c, v)));
        tr.push(td(kind));
        tr.push(td(text(cmp)));
        el("tr", &[], tr)
    }));
    let mut table = thead(&["Reference", &metric_label(c), "Kind", "vs record"]);
    table.push(el("tbody", &[], rows));
    Some(targets_body(&ts, table))
}

/// `#data`: the challenge's feed (when one was written), the site's data and the agent brief.
fn data_section(c: &Value) -> Html {
    let mut links = Vec::new();
    if let Some(f) = c["feed"].as_str() {
        if let Some(h) = Href::internal(f, DEPTH) {
            links.push(el("li", &[], a(Some(&h), untrusted_plain(f))));
        }
    }
    if let Some(h) = Href::internal("challenges.json", DEPTH) {
        links.push(el("li", &[], a(Some(&h), text("challenges.json"))));
    }
    if let Some(h) = c["agent"].as_str().and_then(|p| Href::internal(p, DEPTH)) {
        links.push(el(
            "li",
            &[],
            a(Some(&h), text("agent.md (the brief for coding agents)")),
        ));
    }
    section(
        "data",
        "Data",
        el("ul", &[("class", "data-links")], Html::concat(links)),
    )
}

/// The second half of a challenge's page, in order: `#attempts`, `#lineage`,
/// `#judging`, `#not-checked`, `#why`, `#targets`, `#data`.
pub(crate) fn second_half(c: &Value, cfg: &SiteConfig) -> Html {
    let mut out = attempts_section(c, cfg);
    for part in [
        lineage_section(c),
        Some(judging_section(c)),
        not_checked_section(c, cfg),
        why_section(c),
        targets_section(c),
        Some(data_section(c)),
    ]
    .into_iter()
    .flatten()
    {
        out.push(part);
    }
    out
}

// ---- Task 10: a research challenge's page. ----
//
// The page is complete without script: the state, the accepted submissions as a table, how to
// enter, why it matters, the reference points and the data. `#research-app` holds a sentence
// and a link to the data until `research.js` replaces it with the trade-off map, the direction
// tree and a submission's panel. The taxonomy and the deferred contracts are written here.
// Every field of an accepted submission (id, direction, parent, login) comes from a pull
// request: `untrusted`.

/// The data `research.js` draws from, embedded as `site-data`: only the research fields.
pub(crate) fn research_data(c: &Value) -> Value {
    let keys = [
        "slug",
        "axes",
        "submissions",
        "directions",
        "attempts",
        "taxonomy",
        "contracts",
        "runner",
    ];
    let fields: serde_json::Map<String, Value> = keys
        .iter()
        .map(|k| (k.to_string(), c[*k].clone()))
        .collect();
    serde_json::json!({ "challenge": fields })
}

/// The state in words, as the old page's badge read it.
fn state_words(state: &str) -> &'static str {
    match state {
        "pending" => "Open, baseline pending",
        "open" => "Open for submissions",
        "closed" => "Closed",
        _ => "Draft",
    }
}

/// A research submission's outcome (`pages::research_outcomes`) as a badge.
fn research_outcome(status: &str) -> Html {
    let (glyph, word, class) = match status {
        "accepted" => ("▲", "Accepted", "good"),
        "valid" => ("◌", "Valid, not yet accepted", "wait"),
        "rejected" => ("✕", "Failed checks", "bad"),
        "infra_failed" => ("!", "Run failed", "warn"),
        _ => ("?", "Unrecognised", "plain"),
    };
    super::hub::badge((glyph, word, class))
}

/// `#submissions`: every accepted submission, the baseline first, as the data lists them;
/// then every submission that was not accepted, with its outcome, so the page without script
/// lists every attempt.
fn research_subs_section(c: &Value) -> Html {
    let subs = arr(&c["submissions"]);
    let others: Vec<&Value> = arr(&c["outcomes"])
        .iter()
        .filter(|o| o["status"] != "accepted")
        .filter(|o| !subs.iter().any(|s| s["id"] == o["id"]))
        .collect();
    if subs.is_empty() && others.is_empty() {
        let p = el(
            "p",
            &[("class", "empty")],
            text("No submissions have been accepted yet."),
        );
        return section("submissions", "Accepted submissions", p);
    }
    let dash_or = |s: &str| {
        if s.trim().is_empty() {
            text("–")
        } else {
            untrusted(s)
        }
    };
    let rows = Html::concat(subs.iter().map(|s| {
        let novelty = if s["baseline"] == true {
            text("baseline")
        } else if s["novelty"] == "new" {
            text("new")
        } else if s["novelty"] == "builds-on" {
            let mut n = text("builds on ");
            n.push(dash_or(str_of(&s["parent"])));
            n
        } else {
            dash_or(str_of(&s["novelty"]))
        };
        let mut tr = el("th", &[("scope", "row")], dash_or(str_of(&s["id"])));
        tr.push(td(dash_or(str_of(&s["direction"]))));
        tr.push(td(novelty));
        tr.push(td(time_html(str_of(&s["at"]))));
        tr.push(td(dash_or(str_of(&s["by"]))));
        el("tr", &[], tr)
    }));
    let mut table = thead(&["Submission", "Direction", "Novelty", "Accepted", "By"]);
    table.push(el("tbody", &[], rows));
    let mut body = if subs.is_empty() {
        el(
            "p",
            &[("class", "empty")],
            text("No submissions have been accepted yet."),
        )
    } else {
        wrapped_table("research-subs", "Accepted submissions", table)
    };
    if !others.is_empty() {
        let rows = Html::concat(others.iter().map(|o| {
            let mut tr = el("th", &[("scope", "row")], dash_or(str_of(&o["id"])));
            tr.push(td(research_outcome(str_of(&o["status"]))));
            tr.push(td(time_html(str_of(&o["at"]))));
            tr.push(td(dash_or(str_of(&o["by"]))));
            el("tr", &[], tr)
        }));
        let mut t = thead(&["Submission", "Outcome", "Latest", "By"]);
        t.push(el("tbody", &[], rows));
        body.push(el("h3", &[], text("Not accepted")));
        body.push(wrapped_table(
            "research-subs",
            "Submissions not accepted",
            t,
        ));
    }
    section("submissions", "Submissions", body)
}

/// `#targets` for a research challenge: each reference point's value on each axis it reports.
fn research_targets_section(c: &Value) -> Option<Html> {
    let ts = labelled_targets(c);
    if ts.is_empty() {
        return None;
    }
    let axes: Vec<&str> = arr(&c["axes"])
        .iter()
        .filter_map(|a| a["id"].as_str())
        .filter(|id| ts.iter().any(|t| finite(&t["values"][*id]).is_some()))
        .collect();
    let mut cols = vec!["Reference"];
    cols.extend(axes.iter().copied());
    cols.push("Kind");
    let rows = Html::concat(ts.iter().map(|t| {
        let mut tr = td(target_name(t));
        for ax in &axes {
            let v = finite(&t["values"][*ax]).map_or(text("–"), num::measure_html);
            tr.push(el("td", &[("class", "num")], v));
        }
        let status = status_word(str_of(&t["status"]));
        let comparable = comparable_word(str_of(&t["comparable"]));
        tr.push(td(untrusted_plain(&format!("{status}, {comparable}"))));
        el("tr", &[], tr)
    }));
    let mut table = thead(&cols);
    table.push(el("tbody", &[], rows));
    Some(targets_body(&ts, table))
}

/// `#rules` "Rules at a glance": each axis (id, unit, which way is better), the open
/// contracts and the runner, from `challenge.toml` (the script does not draw these).
fn research_rules_section(c: &Value) -> Html {
    let axes: Vec<Html> = arr(&c["axes"])
        .iter()
        .filter_map(|a| {
            let id = a["id"].as_str().filter(|s| !s.trim().is_empty())?;
            let unit = a["unit"].as_str().filter(|u| !u.trim().is_empty());
            let better = if a["direction"] == "maximise" {
                "higher is better"
            } else {
                "lower is better"
            };
            let mut li = el("code", &[], untrusted_plain(id));
            li.push(untrusted_plain(&format!(
                " ({}, {better})",
                unit.unwrap_or("no unit")
            )));
            Some(el("li", &[], li))
        })
        .collect();
    let axes = if axes.is_empty() {
        text("–")
    } else {
        el("ul", &[("class", "research-axes")], Html::concat(axes))
    };
    let open: Vec<&str> = arr(&c["contracts"])
        .iter()
        .filter(|k| k["status"] != "deferred")
        .filter_map(|k| k["id"].as_str())
        .collect();
    let contracts = if open.is_empty() {
        text("–")
    } else {
        Html::concat(open.iter().enumerate().map(|(i, k)| {
            let mut h = if i > 0 { text(", ") } else { Html::default() };
            h.push(el("code", &[], untrusted_plain(k)));
            h
        }))
    };
    let runner = str_of(&c["runner"]);
    let mut dl = dl_row("Axes", axes);
    dl.push(dl_row("Open contracts", contracts));
    let deferred: Vec<Html> = arr(&c["contracts"])
        .iter()
        .filter(|k| k["status"] == "deferred")
        .filter_map(|k| {
            let mut li = el("code", &[], untrusted_plain(k["id"].as_str()?));
            if let Some(w) = k["admits_when"].as_str().filter(|w| !w.trim().is_empty()) {
                li.push(untrusted_plain(&format!(" — admits when: {w}")));
            }
            Some(el("li", &[], li))
        })
        .collect();
    if !deferred.is_empty() {
        dl.push(dl_row(
            "Deferred contracts",
            el("ul", &[("class", "deferred")], Html::concat(deferred)),
        ));
    }
    dl.push(dl_row(
        "Runner",
        if runner.trim().is_empty() {
            text("–")
        } else {
            untrusted_plain(runner)
        },
    ));
    section(
        "rules",
        "Rules at a glance",
        el("dl", &[("class", "facts")], dl),
    )
}

/// `#taxonomy`: each axis of variation with its values and how many accepted submissions use
/// each, then the taxonomy's rules. None when the challenge defines none.
fn research_taxonomy_section(c: &Value) -> Option<Html> {
    let t = &c["taxonomy"];
    let axes: Vec<&Value> = arr(&t["axes"])
        .iter()
        .filter(|a| a["id"].as_str().is_some_and(|i| !i.trim().is_empty()))
        .collect();
    if axes.is_empty() {
        return None;
    }
    let mut body = el(
        "p",
        &[("class", "block-note")],
        text("Axes of variation, with how many accepted submissions use each value."),
    );
    let note = |class: &'static str, s: &str| el("span", &[("class", class)], untrusted_plain(s));
    for a in axes {
        body.push(el("h3", &[], untrusted_plain(str_of(&a["id"]))));
        if let Some(d) = a["definition"].as_str().filter(|d| !d.trim().is_empty()) {
            body.push(el("p", &[("class", "tax-def")], untrusted_plain(d)));
        }
        let values = arr(&a["values"]).iter().filter_map(|v| {
            // A value may be one a participant proposed (research feed): submission text.
            let mut li = el("code", &[], untrusted(v["id"].as_str()?));
            let n = v["count"].as_u64().unwrap_or(0);
            let s = if n == 1 { "" } else { "s" };
            li.push(text(" "));
            li.push(note("tax-count", &format!("{n} submission{s}")));
            if v["proposed"] == true {
                li.push(text(" (proposed)"));
            }
            if let Some(d) = v["definition"].as_str().filter(|d| !d.trim().is_empty()) {
                li.push(note("tax-vdef", d));
            }
            Some(el("li", &[], li))
        });
        body.push(el("ul", &[("class", "tax-values")], Html::concat(values)));
    }
    let rules: Vec<Html> = arr(&t["rules"])
        .iter()
        .filter_map(|r| {
            let mut li = untrusted_plain(r["text"].as_str().filter(|x| !x.trim().is_empty())?);
            if let Some(why) = r["reason"].as_str().filter(|x| !x.trim().is_empty()) {
                li.push(note("tax-vdef", why));
            }
            Some(el("li", &[], li))
        })
        .collect();
    if !rules.is_empty() {
        body.push(el("h3", &[], text("Rules")));
        body.push(el("ul", &[("class", "tax-values")], Html::concat(rules)));
    }
    Some(section("taxonomy", "Taxonomy", body))
}

/// `#research-app`: what `research.js` replaces, a sentence and a link to the same data.
fn research_app(c: &Value) -> Html {
    let data = c["feed"]
        .as_str()
        .and_then(|f| Some((f, Href::internal(f, DEPTH)?)))
        .or_else(|| Some(("challenges.json", Href::internal("challenges.json", DEPTH)?)));
    let mut p = text(
        "The trade-off map, the direction tree and each submission's checks and measurements \
         are drawn by a script.",
    );
    if let Some((label, href)) = data {
        p.push(text(" The same data is in "));
        p.push(a(Some(&href), untrusted_plain(label)));
        p.push(text("."));
    }
    el(
        "div",
        &[("id", "research-app")],
        el("p", &[("class", "research-nojs")], p),
    )
}

/// The `<main>` of a research challenge's page: the header, the map (drawn by `research.js`),
/// the accepted submissions, the rules at a glance, how to enter, why it matters, what it does not check (the threat
/// model and the context's cautions), reference points and the data.
pub(crate) fn research_page(c: &Value, cfg: &SiteConfig, base_url: &str) -> Html {
    let title = c["title"]
        .as_str()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| str_of(&c["slug"]));
    let mut main = el("h1", &[], untrusted_plain(title));
    if let Some(s) = c["summary"].as_str().filter(|s| !s.trim().is_empty()) {
        main.push(el("p", &[("class", "summary")], untrusted_plain(s)));
    }
    main.push(el(
        "p",
        &[("class", "research-state")],
        text(&format!(
            "{} · Research challenge",
            state_words(str_of(&c["state"]))
        )),
    ));
    main.push(research_app(c));
    main.push(research_subs_section(c));
    main.push(research_rules_section(c));
    if let Some(t) = research_taxonomy_section(c) {
        main.push(t);
    }
    main.push(enter_section(c, cfg, base_url));
    for part in [
        why_section(c),
        not_checked_section(c, cfg),
        research_targets_section(c),
    ]
    .into_iter()
    .flatten()
    {
        main.push(part);
    }
    main.push(data_section(c));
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
        assert!(p.contains("<th scope=\"col\" role=\"columnheader\">Measure</th>"));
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
                board.contains(&format!(
                    "<th scope=\"col\" role=\"columnheader\">{col}</th>"
                )),
                "{col}"
            );
        }
        assert_eq!(board.matches("<tr role=\"row\">").count(), 4);
        assert!(
            board.contains("+20.03%")
                && board.contains("<bdi>gpt-6</bdi>")
                && board.contains("<bdi>codex</bdi>")
        );
        // measured: big numbers grouped with commas, booleans without a change
        let m = &p[at("id=\"measured\"")..];
        assert!(m.contains("3,383,000,000"), "{m}");
        assert!(
            m.contains("<td class=\"num\" role=\"cell\" data-label=\"Baseline\">1852</td><td class=\"num\" role=\"cell\" data-label=\"Record\">1672</td><td class=\"num\" role=\"cell\" data-label=\"Improvement\">+9.72%</td>"),
            "{m}"
        );
        // mallory's declared parent is shown as text in the lineage; never in an attribute.
        assert!(!p.contains("<script>alert") && !p.contains("=\"javascript:"));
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
        let h = challenge_page(c, &json!({}), &cfg(), "2026-12-05T00:00:00Z", "https://x");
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
            assert!(
                s.contains("No record yet: the first record needs ≥ 1.0100, 1% past the baseline.")
            );
            assert!(s.contains("<dd>1% past the baseline</dd>"), "{s}");
            assert!(!s.contains("Held by") && !s.contains("maint"), "{s}");
            assert!(s.contains("No records yet.") && s.contains("no record yet"));
            // measured: the record column is a dash, so is every change; the own metric
            // prints as the bar does
            assert!(
                s.contains("<th scope=\"row\" role=\"rowheader\">Fee ratio</th><td class=\"num\" role=\"cell\" data-label=\"Baseline\">1.0000</td><td class=\"num\" role=\"cell\" data-label=\"Record\">–</td><td class=\"num\" role=\"cell\" data-label=\"Improvement\">–</td>"),
                "{s}"
            );
            assert!(s.contains("<td class=\"num\" role=\"cell\" data-label=\"Baseline\">1852</td><td class=\"num\" role=\"cell\" data-label=\"Record\">–</td>"));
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
            s.contains("<th scope=\"row\" role=\"rowheader\">En</th><td class=\"num\" role=\"cell\" data-label=\"Baseline\">5</td><td class=\"num\" role=\"cell\" data-label=\"Record\">7</td><td class=\"num\" role=\"cell\" data-label=\"Improvement\">–</td><td role=\"cell\" data-label=\"Better\">–</td>"),
            "{s}"
        );
        assert!(s.contains("<td class=\"num\" role=\"cell\" data-label=\"Baseline\">−2.0000</td><td class=\"num\" role=\"cell\" data-label=\"Record\">−3.5000</td><td class=\"num\" role=\"cell\" data-label=\"Improvement\">+75.00%</td>"), "{s}");
        assert!(s.contains("<p class=\"bar-value\">&lt; −3.6000</p>"), "{s}");
        // No ASCII minus in any number the page prints: every numeric cell, the bar and the
        // facts beside it (scoped to them, so a hyphen in prose or an id is not flagged).
        let mut numbers = 0;
        for open in ["class=\"num\"", "class=\"bar-value\"", "<dd"] {
            for (at, _) in s.match_indices(open) {
                // The text from the end of this start tag to the next tag.
                let body = &s[at..];
                let body = &body[body.find('>').map_or(body.len(), |i| i + 1)..];
                let body = &body[..body.find('<').unwrap_or(body.len())];
                if body.chars().any(|c| c.is_ascii_digit()) {
                    numbers += 1;
                    assert!(!body.contains('-'), "an ASCII minus in {body:?}");
                }
            }
        }
        assert!(numbers >= 6, "{numbers}");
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
            s.contains("<td role=\"cell\" data-label=\"Model\"><span>–</span></td>")
                || s.contains("<td role=\"cell\" data-label=\"Model\">–</td>"),
            "{s}"
        );
        assert!(s.contains("12,345,678") && s.contains("&lt;b&gt;") && s.contains("x&lt;y"));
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
        assert!(!s.contains("<script") && !s.contains('\u{202E}'), "{s}");
        assert!(s.contains("2.5% past the record") && s.contains("+50.00%"));
        // Every href on the page: only the site's own data (#data); nothing the rows wrote.
        let hrefs: Vec<&str> = s
            .split("href=\"")
            .skip(1)
            .map(|r| &r[..r.find('"').unwrap()])
            .collect();
        assert_eq!(hrefs, ["../challenges.json"], "{s}");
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

    // Task 9: enter, attempts, lineage, judging, context.

    #[test]
    fn enter_gives_copyable_commands_and_the_prompt() {
        let (out, _) = fixture_site("enter");
        let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        assert!(p.contains(
            "gh repo fork Ryun1/cardano-pq-challenges --clone &amp;&amp; cd cardano-pq-challenges"
        ));
        // Two blocks, each with its Copy button; the fixture's setup lines in the first.
        assert!(
            p.contains("<h3>Set up</h3><p><code>ID</code> is your GitHub login")
                && p.contains("<pre class=\"cmds\" tabindex=\"0\"><code id=\"enter-setup\">ID=yourlogin-short-name\ngh repo fork ")
                && p.contains("scripts/get-cb.sh\nexport PATH=&quot;$PWD/bin:$PATH&quot;\n[ &quot;$ID&quot; != yourlogin-short-name ] &amp;&amp; git switch -c &quot;$ID&quot;\ncb work aiken-lms</code></pre><button type=\"button\" class=\"copy\" data-copy=\"enter-setup\" hidden=\"\">Copy set-up commands</button><h3>After editing</h3>"),
            "{p}"
        );
        assert!(p.contains("<code id=\"enter-after\">[ &quot;$ID&quot; != yourlogin-short-name ] &amp;&amp; cb patch aiken-lms --id &quot;$ID&quot;"));
        assert!(p.contains("gh pr create --fill</code></pre><button type=\"button\" class=\"copy\" data-copy=\"enter-after\" hidden=\"\">Copy after-editing commands</button>"));
        assert!(
            p.contains("<h3>What the commands do</h3><ol class=\"steps\">"),
            "{p}"
        );
        // Nothing a Copy button copies (the block's text, unescaped) holds `#`, `<` or `>`.
        for id in ["enter-setup", "enter-after"] {
            let at = p.find(&format!("<code id=\"{id}\">")).unwrap();
            let block = &p[at + id.len() + 12..];
            let block = block[..block.find("</code>").unwrap()]
                .replace("&quot;", "\"")
                .replace("&#39;", "'")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            assert!(!block.contains(['#', '<', '>']), "{block}");
        }
        assert!(!p.contains("&lt;your-login&gt;"));
        assert!(
            p.contains("<pre id=\"agent-prompt\">")
                && p.contains("Read https://ryun1.github.io/cardano-pq-challenges/aiken-lms/agent.md and follow it.")
        );
        // Ruling: Builds-on is checked by the gate (rule 7) and is attribution only.
        assert!(
            p.contains("checked by gate rule 7, attribution only"),
            "{p}"
        );
        assert!(!p.contains("never checked"));
        // How to declare Builds-on, right under the commands.
        assert!(
            p.contains("<p class=\"builds-on-note\">To build on a landed submission, start with <code>cb work aiken-lms --from &lt;id&gt;</code>")
                && p.contains("Or declare it on the patch line: <code>cb patch aiken-lms … --builds-on &lt;id&gt;</code>."),
            "{p}"
        );
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    #[test]
    fn attempts_include_failures_with_reasons() {
        let (out, _) = fixture_site("attempts");
        let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        let rows = p.split("<tr data-status=").count() - 1;
        assert_eq!(rows, 16);
        assert!(p.contains("data-status=\"bad\" data-by=\"bob\""));
        assert!(p.contains(">verify failed<") && !p.contains("/home/runner"));
        assert!(
            p.contains("Failed checks")
                && p.contains("Rejected on main")
                && p.contains("Run failed")
        );
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    #[test]
    fn lineage_is_a_tree_from_the_baseline() {
        let (out, _) = fixture_site("lineage");
        let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        let l = &p[p.find("id=\"lineage\"").unwrap()..];
        let pos = |s: &str| l.find(s).unwrap();
        assert!(
            pos("alice-prefix-once") < pos("carol-bitwise-digits")
                && pos("carol-bitwise-digits") < pos("alice-unrolled")
                && pos("alice-unrolled") < pos("erin-kc-appends")
        );
        assert!(l.contains("Builds on a submission not in this record"));
        let tail = &l[pos("Builds on a submission not in this record")..];
        assert!(tail.contains("mallory-xss") && tail.contains("javascript:alert(1)//../../index"));
        assert!(!l[..l.find("</section>").unwrap()].contains("href=\"javascript"));
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    #[test]
    fn judging_says_what_is_not_checked() {
        let (out, _) = fixture_site("judging");
        let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        assert!(p.contains("It becomes the record only if both runs clear the bar."));
        assert!(p.contains("Statefulness is the user&#39;s risk: a reused one-time key leaks."));
        assert!(p.contains(
            "https://github.com/Ryun1/cardano-pq-challenges/blob/main/challenges/aiken-lms/THREAT_MODEL.md"
        ));
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    /// The attempts table with nothing, with only failures, and with a pair it does not know.
    #[test]
    fn attempts_read_with_none_failures_only_and_unknown_pairs() {
        let base = json!({"slug": "z", "title": "Z", "state": "open", "direction": "maximise", "metric": "m",
            "submission_mode": "patch", "min_improvement_bips": 100,
            "baseline": {"value": 1.0, "at": "2026-12-01T00:00:00Z"}, "record": null, "to_beat": 1.01,
            "board": [], "patches": []});
        let with = |attempts: Value| {
            let mut c = base.clone();
            c["attempts"] = attempts;
            render(&c)
        };
        let att = |s: &str| s[s.find("id=\"attempts\"").unwrap()..].to_string();
        // Nothing but the baseline: an empty note, no table, no filter form.
        let s = with(
            json!([{"at": "2026-12-01T00:00:00Z", "stage": "baseline", "status": "baseline", "value": 1.0}]),
        );
        let a = att(&s);
        assert!(
            a.contains("No attempts yet.") && !a.contains("<table") && !a.contains("<form"),
            "{a}"
        );
        assert!(
            a.contains("<div id=\"open-prs\" data-slug=\"z\"></div>"),
            "{a}"
        );
        assert!(!s.contains("id=\"lineage\""), "no patches, no lineage");
        // Only failures: each a row, with its reason, a dash for no value.
        let s = with(json!([
            {"at": "2026-12-02T00:00:00Z", "stage": "pr", "status": "rejected", "by": "bob", "submission": "bob-x",
             "page": "z/s/bob-x.html", "value": null, "reason": "verify failed"},
            {"at": "2026-12-01T12:00:00Z", "stage": "promotion", "status": "infra_failed", "by": "eve\u{202E}",
             "submission": "eve-y", "page": "z/s/eve-y.html", "value": null, "reason": ""}]));
        let a = att(&s);
        assert_eq!(a.matches("<tr data-status=").count(), 2, "{a}");
        assert!(
            a.contains("<form class=\"filters\" hidden=\"\"></form>"),
            "{a}"
        );
        assert!(
            a.contains("<tr data-status=\"bad\" data-by=\"bob\" role=\"row\">")
                && a.contains("<tr data-status=\"warn\" data-by=\"eve\" role=\"row\">"),
            "{a}"
        );
        assert!(
            a.contains("<td role=\"cell\" data-label=\"Stage\">PR check</td>")
                && a.contains("<td role=\"cell\" data-label=\"Stage\">Decision on main</td>"),
            "{a}"
        );
        assert!(
            a.contains("<bdi>verify failed</bdi>")
                && a.contains("<td class=\"num\" role=\"cell\" data-label=\"Value\">–</td>"),
            "{a}"
        );
        // An unknown pair, a hostile login and stage: words, not markup; no data-by.
        let s = with(
            json!([{"at": "t?", "stage": "<i>s</i>", "status": "weird", "by": "<b>x</b>",
            "submission": "javascript:alert(1)", "page": "javascript:alert(1)", "value": 2.0, "reason": "<script>"}]),
        );
        let a = att(&s);
        assert!(
            a.contains(
                "<tr data-status=\"plain\" role=\"row\"><td role=\"cell\" data-label=\"When\">"
            ) && a.contains("Unrecognised"),
            "{a}"
        );
        assert!(
            a.contains("&lt;i&gt;s&lt;/i&gt;") && !a.contains("<b>") && !a.contains("<script"),
            "{a}"
        );
        assert!(!a.contains("href=\"javascript"), "{a}");
    }

    #[test]
    fn long_floats_in_a_reason_keep_six_figures_and_their_order() {
        assert_eq!(
            tidy("candidate/record = 1.0211453723953268 on the same samples (bar 0.01)"),
            "candidate/record = 1.02115 on the same samples (bar 0.01)"
        );
        assert_eq!(
            tidy("claims 1.596178373815663 vs record 1.5677011091813022; promotion decides"),
            "claims 1.59618 vs record 1.56770; promotion decides"
        );
        // Small values and near-ties never read as equal: the reason is kept as written.
        for r in [
            "0.000123 beats 0.000131 by >= 0.01",
            "0.000123456789 beats 0.000123457001 by >= 0",
            "candidate/record = 1.000499999 on the same samples (bar 1.0005)",
            "1.00049 vs a bar of 1.0005",
        ] {
            assert_eq!(tidy(r), r);
        }
        // Equal numbers may stay equal; short numbers are left alone.
        assert_eq!(
            tidy("1.23456789 = 1.23456789; 3.14"),
            "1.23457 = 1.23457; 3.14"
        );
        assert_eq!(tidy("12345678.123456789 and 0"), "12345678 and 0");
        assert_eq!(tidy(""), "");
        assert_eq!(tidy("1.234567."), "1.23457.");
        // Hostile text: no panic, no split character, nothing but the floats change.
        for r in [
            "é1.2345678—≥",
            "\u{202E}9.99999999\u{202C}",
            ".......",
            "1.",
            "1.é",
            &"9".repeat(400),
        ] {
            let t = tidy(r);
            assert!(t.chars().count() <= r.chars().count() + 1, "{r:?} → {t:?}");
        }
        assert_eq!(tidy("é1.2345678—≥"), "é1.23457—≥");
        // Outside about 1e-12..1e15 a number is kept as written: never `0` or `inf`.
        let tiny = "0.000000000000000000001234567";
        assert_eq!(tidy(tiny), tiny);
        let huge = format!("{}.5", "9".repeat(310));
        assert_eq!(tidy(&huge), huge);
        assert_eq!(tidy(&format!("x {huge} y")), format!("x {huge} y"));
        assert_eq!(tidy("0.0000000000012345678"), "0.00000000000123457");
    }

    /// Closed: the sentence and nothing else. Pending: commands and a note. In place: steps
    /// and in-place judging, no lineage.
    #[test]
    fn enter_and_judging_in_every_state_and_mode() {
        let mut c = json!({"slug": "z", "title": "Z", "state": "closed", "direction": "maximise", "metric": "m",
            "submission_mode": "patch", "min_improvement_bips": 100, "editable": ["a/"], "max_bytes": 64,
            "max_patch_bytes": 32, "baseline": {"value": 1.0, "at": "2026-12-01T00:00:00Z"}, "record": null,
            "to_beat": 1.01, "attempts": [], "prompt": "Go.", "agent": "z/agent.md",
            "submit_steps": ["Fork it. Then edit."],
            "judging": {"statistic": "s", "pairing": "p", "runner": "r", "salted_inputs": false}});
        let s = render(&c);
        let e = &s[s.find("id=\"enter\"").unwrap()..s.find("id=\"attempts\"").unwrap()];
        assert!(
            e.contains("This challenge is closed to new submissions."),
            "{e}"
        );
        assert!(
            !e.contains("cb work") && !e.contains("agent-prompt") && !e.contains("Limits"),
            "{e}"
        );
        c["state"] = "pending".into();
        c["baseline"] = Value::Null;
        let s = render(&c);
        assert!(
            s.contains("No baseline has been scored yet") && s.contains("cb work z"),
            "{s}"
        );
        assert!(
            s.contains("<pre id=\"agent-prompt\">Go.</pre>")
                && s.contains("Read https://x/z/agent.md and follow it.")
        );
        assert!(s.contains("<span class=\"step-head\">Fork it.</span> <span class=\"step-body\">Then edit.</span>"), "{s}");
        assert!(
            s.contains("<dt>Patch file</dt>") && s.contains("at most 32 bytes"),
            "{s}"
        );
        assert!(
            s.contains("<dt>Inputs</dt><dd>Fixed</dd>") && s.contains("<dt>Large jumps</dt>"),
            "{s}"
        );
        assert_eq!(
            s.matches("<button type=\"button\" class=\"copy\"").count(),
            3,
            "{s}"
        );
        c["submission_mode"] = "inplace".into();
        c["state"] = "open".into();
        let s = render(&c);
        assert!(
            s.contains("Open a pull request that changes only <code>challenges/z/a/</code>."),
            "{s}"
        );
        assert!(
            !s.contains("enter-setup")
                && !s.contains("What the commands do")
                && s.contains("A maintainer merges it."),
            "{s}"
        );
        assert!(
            s.contains("The editable tree is at most 64 bytes.")
                && s.contains("<li>Every changed path is under one challenge, <code>challenges/z/</code>.</li>")
                && s.contains("is a symlink or a gitlink")
                && !s.contains("Large jumps"),
            "{s}"
        );
        // Fixed inputs: two independent runs, no seeds claimed; no builds-on note in place.
        assert!(
            s.contains("two independent runs score it against the current record, on the same fixed inputs.")
                && !s.contains("fresh seeds")
                && !s.contains("builds-on-note"),
            "{s}"
        );
        // The Pairing row is the pipeline's rule, never the maintainer's text.
        assert!(
            s.contains(&format!("<dd>{PAIRING_FIXED}</dd>")) && !s.contains("<dd>p</dd>"),
            "{s}"
        );
        c["judging"]["salted_inputs"] = true.into();
        let salted = render(&c);
        assert!(salted.contains("two independent runs with fresh seeds"));
        assert!(salted.contains(&format!("<dd>{PAIRING}</dd>")), "{salted}");
        // Closed before any run on main: no "Final record –".
        let mut never = c.clone();
        never["state"] = "closed".into();
        never["baseline"] = Value::Null;
        never["record"] = Value::Null;
        let n = render(&never);
        assert!(
            n.contains("Closed without a result.") && !n.contains("Final record"),
            "{n}"
        );
        assert!(
            !s.contains("id=\"not-checked\"") && !s.contains("id=\"why\""),
            "{s}"
        );
    }
}
