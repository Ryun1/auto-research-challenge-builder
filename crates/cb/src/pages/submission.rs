//! A submission's page (`<slug>/s/<key>.html`): what it is, what happened to it on main, and
//! every run that scored it. Patch mode keys a page by the submission id; in place, by the
//! commit.
//!
//! Every string from a submission (summary, id, login, model, harness, `builds_on`, reason,
//! metric names and string values) goes in through `untrusted`; a login is linked only through
//! `Href::user`, a pull request only through `Href::pr` (numeric, public repo), a commit only
//! through `Href::commit`, a submission only through the `page` the data layer wrote for its
//! `patches` item or attempt. No class or id comes from data.
//!
//! A submission that never reached main (no decision on main, its patch not landed) shows its
//! summary, its outcome and when and by whom: never its runs or its diff.

use std::collections::BTreeSet;

use serde_json::Value;

use super::config::SiteConfig;
use super::html::{
    a, el, stack_cell, stack_col, stack_note_row, stack_row, stack_row_head, stack_table,
    table_wrap_by, text, untrusted, Href, Html, Repo,
};
use super::hub::{outcome_badge, time_html};
use super::lineage::verdict_badge;
use super::num;

/// The page sits two directories down: `<slug>/s/<key>.html`.
const DEPTH: usize = 2;

const NOT_PUBLIC: &str = "Not on main: only the summary is public.";

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

/// A dash for an empty string, else the string as untrusted text.
fn or_dash(s: &str) -> Html {
    if s.trim().is_empty() {
        text("–")
    } else {
        untrusted(s)
    }
}

fn dl_row(term: &str, def: Html) -> Html {
    let mut row = el("dt", &[], text(term));
    row.push(el("dd", &[], def));
    row
}

fn public_repo(cfg: &SiteConfig) -> Option<Repo> {
    cfg.repo
        .as_deref()
        .filter(|_| cfg.public_repo)
        .and_then(Repo::parse)
}

/// The value as the page prints numbers: `value_text`, U+2212 for minus.
fn vt(c: &Value, v: Option<f64>) -> String {
    num::minus(&num::value_text(c, v))
}

/// The login, linked to its GitHub profile when it is one; a dash when empty.
fn author(login: &str) -> Html {
    if login.trim().is_empty() {
        return text("–");
    }
    a(Href::user(login).as_ref(), untrusted(login))
}

/// The stage of an attempt in words; an unknown stage as untrusted text.
fn stage_word(stage: &str) -> Html {
    match stage {
        "pr" => text("PR check"),
        "promotion" => text("Decision on main"),
        "" => text("–"),
        other => untrusted(other),
    }
}

/// The `patches` item for `id`.
fn patch_item<'a>(c: &'a Value, id: &str) -> Option<&'a Value> {
    arr(&c["patches"]).iter().find(|p| p["id"] == id)
}

/// A submission id linked through its `patches` item's `page`, else as text.
fn id_link(c: &Value, id: &str) -> Html {
    let href = patch_item(c, id)
        .and_then(|p| p["page"].as_str())
        .and_then(|p| Href::internal(p, DEPTH));
    a(href.as_ref(), untrusted(id))
}

/// The page's attempts (indexes into the newest-first `attempts`), oldest first.
fn oldest_first<'a>(c: &'a Value, newest_first: &[usize]) -> Vec<(usize, &'a Value)> {
    let all = arr(&c["attempts"]);
    let mut out: Vec<(usize, &Value)> = newest_first
        .iter()
        .filter_map(|&i| all.get(i).map(|e| (i, e)))
        .collect();
    out.sort_by_key(|e| std::cmp::Reverse(e.0));
    out
}

fn is_promotion(e: &Value, status: &str) -> bool {
    e["stage"] == "promotion" && e["status"] == status
}

/// How `pipeline::record` decided a promotion entry. Paired when every run carries a
/// candidate/record ratio measured on one sample: then on the mean ratio against 1 ± m.
/// Otherwise on the value against the record before it (`record_before`), which both runs
/// had to clear alike.
enum Rule {
    Paired { mean: f64 },
    Unpaired { record: f64 },
}

fn rule_of(e: &Value) -> Option<Rule> {
    let runs = arr(&e["runs"]);
    let ratios: Vec<f64> = runs
        .iter()
        .filter_map(|r| finite(&r["paired_ratio"]))
        .collect();
    if !runs.is_empty() && ratios.len() == runs.len() {
        let n = ratios.len() as f64;
        let mean = ratios.iter().map(|r| r / n).sum::<f64>();
        return mean.is_finite().then_some(Rule::Paired { mean });
    }
    finite(&e["record_before"]).map(|record| Rule::Unpaired { record })
}

/// The step the entry was decided with (`min_improvement_bips`, which `pipeline::record`
/// stores in each entry since it began to). None for an older entry: today's spec may differ,
/// so it is never used in its place.
fn entry_bips(e: &Value) -> Option<u64> {
    e["min_improvement_bips"].as_u64()
}

/// The bar a paired mean ratio had to clear with step `bips`: the record's own bar
/// (`num::bar_for`) with the record at 1.
fn ratio_bar(c: &Value, bips: u64) -> (f64, bool) {
    num::bar_for(c["direction"] == "maximise", 1.0, bips).unwrap_or((1.0, true))
}

/// Whether a candidate/record ratio clears the step `bips`, as `pipeline::record`'s `clears`.
fn ratio_clears(c: &Value, bips: u64, x: f64) -> bool {
    num::clears(c["direction"] == "maximise", x, ratio_bar(c, bips))
}

/// A mean ratio as `1.0209×`: at least 4 decimals, more when 4 would put it on the other
/// side of the bar (of step `bips`; with no step known, of 1) than it is.
fn ratio_text(c: &Value, bips: u64, x: f64) -> String {
    let side = ratio_clears(c, bips, x);
    for d in 4..=15 {
        let s = format!("{x:.d$}");
        if s.parse::<f64>()
            .is_ok_and(|p| ratio_clears(c, bips, p) == side)
        {
            return format!("{s}×");
        }
    }
    format!("{x}×")
}

/// The ratio a paired promotion had to reach with step `bips`.
fn ratio_needed(c: &Value, bips: u64) -> String {
    num::ratio_needed(c["direction"] == "maximise", bips)
}

/// `<record>, by <by><step>` for an unpaired decision; just `<record>` when the bar
/// (`num::bar_for`) is the record itself: a step of 0, or a record at or below zero (the step
/// term `record × (1 ± m)` then lies on the near side of the record).
fn record_and_step(c: &Value, record: f64, bips: u64, by: &str) -> String {
    let rec = vt(c, Some(record));
    let strict = num::bar_for(c["direction"] == "maximise", record, bips).is_none_or(|b| b.1);
    match num::step_pct(bips).filter(|_| !strict) {
        Some(pct) => format!("{rec}, by {by}{pct}"),
        None => rec,
    }
}

/// The record sentence for the promotion `e`, by the rule that decided it and the step the
/// entry recorded. With no recorded step it names none and makes no claim about each run.
fn record_sentence(c: &Value, e: Option<&Value>) -> Html {
    let bips = e.and_then(entry_bips);
    let sentence = match (e.and_then(rule_of), bips) {
        (Some(Rule::Paired { mean }), Some(b)) => format!(
            "Record: on main its runs averaged {} the record on the same samples; it needed {}.",
            ratio_text(c, b, mean),
            ratio_needed(c, b)
        ),
        (Some(Rule::Paired { mean }), None) => format!(
            "Record: on main its runs averaged {} the record on the same samples.",
            ratio_text(c, 0, mean)
        ),
        (Some(Rule::Unpaired { record }), Some(b)) => format!(
            "Record: both runs on main beat the record before it, {}.",
            record_and_step(c, record, b, "at least ")
        ),
        (Some(Rule::Unpaired { record }), None) => format!(
            "Record: promoted on main over the record before it, {}.",
            vt(c, Some(record))
        ),
        (None, _) => "Record: promoted on main.".into(),
    };
    text(&sentence)
}

/// What entry `e` (one of `c`'s attempts, newest first) had to get past: "the record", or
/// "the baseline" when no promotion older than it set one (as `num::min_step` says it).
/// "the record" for an entry it cannot place.
fn standing_before(c: &Value, e: &Value) -> &'static str {
    let attempts = arr(&c["attempts"]);
    match attempts.iter().position(|x| std::ptr::eq(x, e)) {
        Some(i)
            if !attempts[i + 1..]
                .iter()
                .any(|x| is_promotion(x, "promoted")) =>
        {
            "the baseline"
        }
        _ => "the record",
    }
}

/// The sentence for a promotion `e` that was valid but did not become the record, by the
/// same rules as [`record_sentence`].
fn valid_sentence(c: &Value, e: Option<&Value>) -> Html {
    const NOT: &str = "Valid on main; it did not become the record.";
    let past = e.map_or("the record", |e| standing_before(c, e));
    let bips = e.and_then(entry_bips);
    let sentence = match (e.and_then(rule_of), bips) {
        (Some(Rule::Paired { mean }), Some(0)) => format!(
            "Valid on main, but it did not beat the record on the same samples: its runs \
             averaged {}; it needed {}.",
            ratio_text(c, 0, mean),
            ratio_needed(c, 0)
        ),
        (Some(Rule::Paired { mean }), Some(b)) => format!(
            "Valid on main, but not past {past} by the minimum step: its runs averaged {} \
             {past} on the same samples; it needed {}.",
            ratio_text(c, b, mean),
            ratio_needed(c, b)
        ),
        (Some(Rule::Paired { mean }), None) => format!(
            "{NOT} Its runs averaged {} the record on the same samples.",
            ratio_text(c, 0, mean)
        ),
        (Some(Rule::Unpaired { record }), Some(b)) => format!(
            "Valid on main, but its runs did not beat the record before it, {}.",
            record_and_step(c, record, b, "")
        ),
        (Some(Rule::Unpaired { record }), None) => {
            format!("{NOT} The record before it was {}.", vt(c, Some(record)))
        }
        (None, Some(b)) if b > 0 => {
            format!("Valid on main, but not past {past} by the minimum step.")
        }
        (None, _) => NOT.into(),
    };
    text(&sentence)
}

/// The promotion that took the record from the one at `attempts[i]`: the next newer one.
fn next_record(c: &Value, i: usize) -> Option<&Value> {
    arr(&c["attempts"])
        .iter()
        .take(i)
        .rev()
        .find(|e| is_promotion(e, "promoted"))
}

/// `Was the record until <next>.`, `next` linked by `link`.
fn former_sentence(next: Option<Html>) -> Html {
    match next {
        Some(n) => {
            let mut s = text("Was the record until ");
            s.push(n);
            s.push(text("."));
            s
        }
        None => text("Was the record; a later submission holds it now."),
    }
}

/// `<lead>: <reason>.<tail>` (the reason through `untrusted`), or `<lead>.<tail>` when there
/// is no reason.
fn with_reason(lead: &str, reason: &str, tail: &str) -> Html {
    let reason = reason.trim();
    if reason.is_empty() {
        return text(&format!("{lead}.{tail}"));
    }
    let mut s = text(&format!("{lead}: "));
    s.push(untrusted(reason));
    s.push(text(&format!(".{tail}")));
    s
}

const UNKNOWN: &str = "The outcome recorded for this submission is not one this page knows.";

/// In place, a promotion whose runs failed: `promote.yml` reverts every promotion that is not
/// promoted, and nothing runs it again.
pub(crate) const FAILED_ON_MAIN_REVERTED: &str = "Its runs on main failed for reasons outside the change, and the change was reverted. Open a new pull request to try again.";
/// Either mode, a pull request whose run failed: a new push runs the check again.
pub(crate) const FAILED_AT_PR: &str =
    "The last run failed for reasons outside the submission; push again to re-run.";
/// Patch mode, a landed patch whose newest promotion entry is `infra_failed`, with fewer than
/// `pending::STUCK_AFTER` such entries: the Accept drain runs it again.
pub(crate) const FAILED_ON_MAIN_RETRY: &str = "Landed; its runs on main failed for reasons outside the submission, and the next run on main tries again.";
/// The same at `pending::STUCK_AFTER` or more: the drain stops retrying it, and a maintainer
/// decides what happens next.
pub(crate) const FAILED_ON_MAIN_LANDED: &str = "Landed; its runs on main failed for reasons outside the submission, and it is waiting for a maintainer.";
/// Patch mode, a run that failed on main for a patch that is not in the tree.
const FAILED_ON_MAIN: &str =
    "Its runs on main failed for reasons outside the submission; it is waiting for a maintainer.";

/// The verdict sentence of a patch, from `data::verdict`.
fn patch_verdict(c: &Value, item: &Value, entries: &[(usize, &Value)]) -> Html {
    let last = entries.last().map(|(_, e)| *e);
    let reason = |status: &str| {
        entries
            .iter()
            .rev()
            .find(|(_, e)| e["status"] == status)
            .map_or("", |(_, e)| str_of(&e["reason"]))
    };
    let decided = |status: &str| {
        entries
            .iter()
            .rev()
            .find(|(_, e)| is_promotion(e, status))
            .copied()
    };
    let promoted = decided("promoted").map(|(i, _)| i);
    match str_of(&item["verdict"]) {
        "record" => record_sentence(c, decided("promoted").map(|(_, e)| e)),
        "former_record" => former_sentence(promoted.and_then(|i| {
            let next = next_record(c, i)?;
            let id = super::data::submission_id(&next["submission"])?;
            Some(id_link(c, id))
        })),
        "valid" => valid_sentence(c, decided("valid_not_promoted").map(|(_, e)| e)),
        "rejected" => with_reason(
            "Rejected on main",
            reason("rejected"),
            " Its patch was removed.",
        ),
        "deciding" if item["landed"] == true => {
            // The newest decision on main failed: the Accept drain runs it again until
            // `pending::STUCK_AFTER` failures, then leaves it for a maintainer.
            let failed = |e: &Value| e["stage"] == "promotion" && e["status"] == "infra_failed";
            let newest_promotion = entries
                .iter()
                .rev()
                .find(|(_, e)| e["stage"] == "promotion");
            if newest_promotion.is_some_and(|(_, e)| failed(e)) {
                let failures = entries.iter().filter(|(_, e)| failed(e)).count();
                text(if failures >= crate::pending::STUCK_AFTER {
                    FAILED_ON_MAIN_LANDED
                } else {
                    FAILED_ON_MAIN_RETRY
                })
            } else {
                text("Landed; waiting for the two runs on main.")
            }
        }
        "deciding" => text("Checked at the pull request. Not on main."),
        "failed_checks" => with_reason(
            "Failed checks at the pull request",
            last.map_or("", |e| str_of(&e["reason"])),
            " Not on main.",
        ),
        "run_failed" if last.is_some_and(|e| e["stage"] == "promotion") => text(FAILED_ON_MAIN),
        "run_failed" => text(FAILED_AT_PR),
        _ => text(UNKNOWN),
    }
}

/// The verdict sentence of an in-place commit, from its newest entry's stage and status.
fn inplace_verdict(c: &Value, newest: usize) -> Html {
    let Some(e) = arr(&c["attempts"]).get(newest) else {
        return text(UNKNOWN);
    };
    let reason = str_of(&e["reason"]);
    match (str_of(&e["stage"]), str_of(&e["status"])) {
        ("promotion", "promoted") => {
            if num::holds_record(c, newest) {
                record_sentence(c, Some(e))
            } else {
                former_sentence(next_record(c, newest).and_then(|n| {
                    let commit = n["commit"].as_str().filter(|s| super::data::is_commit(s))?;
                    let href = n["page"].as_str().and_then(|p| Href::internal(p, DEPTH));
                    Some(a(href.as_ref(), text(&commit[..7])))
                }))
            }
        }
        ("promotion", "valid_not_promoted") => valid_sentence(c, Some(e)),
        ("promotion", "rejected") => {
            with_reason("Rejected on main", reason, " The change was reverted.")
        }
        ("pr", "rejected") => with_reason("Failed checks at the pull request", reason, ""),
        ("pr", "valid_claim_better") => {
            let mut s = text(
                "Claims a record at the pull request; only the two runs on main decide. \
                 Decisions on main are separate rows in ",
            );
            let slug = str_of(&c["slug"]);
            let href = Href::internal_at(&format!("{slug}/index.html"), DEPTH, "attempts");
            s.push(a(href.as_ref(), text("Attempts")));
            s.push(text("."));
            s
        }
        ("pr", "valid_not_promoted") => text(&format!(
            "Valid at the pull request, but not past {} by the minimum step.",
            standing_before(c, e)
        )),
        ("promotion", "infra_failed") => text(FAILED_ON_MAIN_REVERTED),
        ("pr", "infra_failed") => text(FAILED_AT_PR),
        (_, "infra_failed") => text("The last run failed for reasons outside the submission."),
        _ => text(UNKNOWN),
    }
}

fn verdict_section(sentence: Html) -> Html {
    el(
        "section",
        &[("id", "verdict"), ("aria-label", "Verdict")],
        el("p", &[("class", "verdict")], sentence),
    )
}

fn facts_section(rows: Html) -> Html {
    let mut body = el("h2", &[], text("Facts"));
    body.push(el("dl", &[("class", "facts")], rows));
    el("section", &[("id", "facts")], body)
}

/// The metric columns: (key, label, header). One per labelled metric (`context.metrics`),
/// else one per public metric key the runs carry, in key order.
fn metric_columns(c: &Value, runs: &[Value]) -> Vec<(String, String, Html)> {
    let labelled: Vec<(String, String, Html)> = arr(&c["context"]["metrics"])
        .iter()
        .filter_map(|m| {
            let key = m["key"].as_str().filter(|k| !k.is_empty())?;
            let label = m["label"]
                .as_str()
                .filter(|l| !l.trim().is_empty())
                .unwrap_or(key);
            let mut h = untrusted(label);
            let unit = str_of(&m["unit"]);
            if !unit.trim().is_empty() {
                h.push(text(" "));
                h.push(el("span", &[("class", "unit")], untrusted(unit)));
            }
            Some((key.to_string(), label.to_string(), h))
        })
        .collect();
    if !labelled.is_empty() {
        return labelled;
    }
    let keys: BTreeSet<&str> = runs
        .iter()
        .filter_map(|r| r["metrics"].as_object())
        .flat_map(|m| m.keys().map(String::as_str))
        .collect();
    keys.into_iter()
        .map(|k| (k.to_string(), k.to_string(), untrusted(k)))
        .collect()
}

/// A measured value in a cell: the challenge's own metric as the page prints its value, other
/// numbers as measured values, booleans as yes/no, short strings as text; `–` otherwise.
fn metric_cell(c: &Value, key: &str, v: &Value) -> Html {
    match v {
        Value::Number(_) if key == str_of(&c["metric"]) => text(&vt(c, finite(v))),
        Value::Number(_) => v.as_f64().map_or(text("–"), num::measure_html),
        Value::Bool(b) => text(if *b { "yes" } else { "no" }),
        Value::String(s) if !s.trim().is_empty() => untrusted(s),
        _ => text("–"),
    }
}

/// One entry's runs: `<stage word>, <UTC time>: <outcome word>` as the caption, a row a run.
fn runs_table(c: &Value, e: &Value, n: usize) -> Html {
    let stage = str_of(&e["stage"]);
    let (_, word, _) = num::outcome(stage, str_of(&e["status"]));
    let mut cap = stage_word(stage);
    cap.push(text(", "));
    cap.push(time_html(str_of(&e["at"])));
    cap.push(text(&format!(": {word}")));
    let runs = arr(&e["runs"]);
    let metrics = metric_columns(c, runs);
    let fixed = ["Run", "Value", "Seed", "Sandboxed", "Paired ratio"];
    let mut head = Html::concat(fixed.iter().map(|h| stack_col(text(h))));
    for (_, _, h) in &metrics {
        head.push(stack_col(h.clone()));
    }
    let body = if runs.is_empty() {
        stack_note_row(fixed.len() + metrics.len(), text("No runs recorded."))
    } else {
        Html::concat(runs.iter().enumerate().map(|(i, r)| {
            let seed = str_of(&r["seed"]);
            let seed = if !seed.is_empty() && seed.bytes().all(|b| b.is_ascii_digit()) {
                el("code", &[], text(seed))
            } else {
                text("–")
            };
            let sandboxed = match r["sandboxed"].as_bool() {
                Some(true) => "yes",
                Some(false) => "no",
                None => "–",
            };
            // Four decimals, as the verdict sentences print ratios (`1.0000`, never `1`).
            let ratio =
                finite(&r["paired_ratio"]).map_or("–".into(), |x| num::minus(&format!("{x:.4}")));
            let num_td = |label: &str, body: Html| stack_cell(label, "num", body);
            let mut tr = stack_row_head(text(&(i + 1).to_string()));
            tr.push(num_td("Value", text(&vt(c, finite(&r["value"])))));
            tr.push(stack_cell("Seed", "", seed));
            tr.push(stack_cell("Sandboxed", "", text(sandboxed)));
            tr.push(num_td("Paired ratio", text(&ratio)));
            for (key, label, _) in &metrics {
                tr.push(num_td(
                    label,
                    metric_cell(c, key, &r["metrics"][key.as_str()]),
                ));
            }
            stack_row(&[], tr)
        }))
    };
    // Several runs tables on one page: each region is named by its own caption.
    let id = format!("runs-{n}");
    let cap = el("caption", &[("id", &id)], cap);
    table_wrap_by(&id, stack_table("runs", cap, head, body))
}

fn runs_section(c: &Value, entries: &[(usize, &Value)]) -> Html {
    let mut body = el("h2", &[], text("Runs"));
    if entries.is_empty() {
        body.push(el("p", &[("class", "empty")], text("No runs recorded.")));
    }
    for (n, (_, e)) in entries.iter().enumerate() {
        body.push(runs_table(c, e, n + 1));
    }
    el("section", &[("id", "runs")], body)
}

/// `#notes` (a patch file's) and `#diff`: `diff::change_sections` on the text `pages::write`
/// wrote for `diff`, with the raw patch linked, or `missing` when there is none.
fn diff_section(
    diff: Option<&str>,
    patches: &[(String, String)],
    patch_file: bool,
    missing: &str,
) -> Html {
    super::diff::change_sections(diff, patches, patch_file, missing, DEPTH)
}

/// The `<main>` of submission `key`'s page: a patch id in patch mode, a commit in place. None
/// when `key` names no `patches` item (patch mode) or no attempt's commit (in place).
/// `patches` holds the (path, text) of each diff written, for `#notes` and `#diff`.
pub(crate) fn submission_page(
    c: &Value,
    key: &str,
    cfg: &SiteConfig,
    patches: &[(String, String)],
) -> Option<Html> {
    if c["submission_mode"] == "patch" {
        patch_page(c, patch_item(c, key)?, cfg, patches)
    } else {
        inplace_page(c, key, cfg, patches)
    }
}

fn patch_page(
    c: &Value,
    item: &Value,
    cfg: &SiteConfig,
    patches: &[(String, String)],
) -> Option<Html> {
    let id = item["id"].as_str()?;
    let idx: Vec<usize> = arr(&item["attempts"])
        .iter()
        .filter_map(|i| i.as_u64().and_then(|i| usize::try_from(i).ok()))
        .collect();
    let entries = oldest_first(c, &idx);
    let landed = item["landed"] == true;
    let on_main = landed || entries.iter().any(|(_, e)| e["stage"] == "promotion");
    let verdict = str_of(&item["verdict"]);

    let summary = str_of(&item["summary"]);
    let heading = if summary.trim().is_empty() {
        id
    } else {
        summary
    };
    let mut main = el("h1", &[], untrusted(heading));
    let mut sub = el("code", &[], untrusted(id));
    sub.push(text(" "));
    sub.push(verdict_badge(verdict));
    main.push(el("p", &[("class", "sub-id")], sub));
    main.push(verdict_section(patch_verdict(c, item, &entries)));

    let mut facts = dl_row("Author", author(str_of(&item["by"])));
    if let (Some(repo), Some(n)) = (public_repo(cfg), item["pr"].as_u64()) {
        let pr = Href::pr(&repo, n);
        facts.push(dl_row("Pull request", a(Some(&pr), text(&format!("#{n}")))));
    }
    // `landed` is the patch file on main now; a decision on main means it landed once.
    let landed_words = match (landed, on_main) {
        (true, _) => "yes",
        (false, true) => "yes; its patch file is no longer on main",
        (false, false) => "no",
    };
    facts.push(dl_row("Landed", text(landed_words)));
    if on_main {
        facts.push(dl_row("Model", or_dash(str_of(&item["model"]))));
        facts.push(dl_row("Harness", or_dash(str_of(&item["harness"]))));
    }
    facts.push(dl_row("First seen", time_html(str_of(&item["first_at"]))));
    facts.push(dl_row("Last activity", time_html(str_of(&item["last_at"]))));
    if on_main {
        let parent = str_of(&item["builds_on"]);
        let builds_on = match parent {
            "" => text("–"),
            "baseline" => text("baseline"),
            p if p != id && patch_item(c, p).is_some() => id_link(c, p),
            p => untrusted(p),
        };
        facts.push(dl_row("Builds on", builds_on));
        let children: Vec<&str> = arr(&item["built_on_by"])
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let mut by = Html::default();
        for (i, child) in children.iter().enumerate() {
            if i > 0 {
                by.push(text(", "));
            }
            by.push(id_link(c, child));
        }
        if children.is_empty() {
            by = text("–");
        }
        facts.push(dl_row("Built on by", by));
    }
    main.push(facts_section(facts));

    if on_main {
        main.push(runs_section(c, &entries));
        main.push(diff_section(
            item["diff"].as_str(),
            patches,
            true,
            "No patch file on main.",
        ));
    } else {
        let mut body = el("h2", &[], text("Runs"));
        body.push(el("p", &[], text(NOT_PUBLIC)));
        main.push(el("section", &[("id", "runs")], body));
    }
    Some(main)
}

fn inplace_page(
    c: &Value,
    commit: &str,
    cfg: &SiteConfig,
    patches: &[(String, String)],
) -> Option<Html> {
    if !super::data::is_commit(commit) {
        return None;
    }
    let idx: Vec<usize> = arr(&c["attempts"])
        .iter()
        .enumerate()
        .filter(|(_, e)| e["commit"] == commit && e["page"].is_string())
        .map(|(i, _)| i)
        .collect();
    let newest = *idx.first()?;
    let entries = oldest_first(c, &idx);
    let e = &arr(&c["attempts"])[newest];
    let (stage, status) = (str_of(&e["stage"]), str_of(&e["status"]));

    let mut h = stage_word(stage);
    h.push(text(&format!(" {}", &commit[..7])));
    let mut main = el("h1", &[], h);
    let mut sub = el("code", &[], text(commit));
    sub.push(text(" "));
    // A promotion that has since been beaten is a former record, as its sentence says.
    sub.push(
        if (stage, status) == ("promotion", "promoted") && !num::holds_record(c, newest) {
            super::lineage::verdict_badge("former_record")
        } else {
            outcome_badge(stage, status)
        },
    );
    main.push(el("p", &[("class", "sub-id")], sub));
    main.push(verdict_section(inplace_verdict(c, newest)));

    let mut facts = dl_row("Author", author(str_of(&e["by"])));
    let commit_html = match public_repo(cfg).and_then(|r| Href::commit(&r, commit)) {
        Some(href) => a(Some(&href), el("code", &[], text(commit))),
        None => el("code", &[], text(commit)),
    };
    facts.push(dl_row("Commit", commit_html));
    facts.push(dl_row("Date", time_html(str_of(&e["at"]))));
    main.push(facts_section(facts));
    main.push(runs_section(c, &entries));
    let diff = entries.iter().rev().find_map(|(_, e)| e["diff"].as_str());
    if diff.is_some() {
        main.push(diff_section(diff, patches, false, ""));
    }
    Some(main)
}

#[cfg(test)]
mod tests {
    use super::super::html;
    use super::super::layout::{check_links, fixture_site};
    use super::{
        FAILED_AT_PR, FAILED_ON_MAIN_LANDED, FAILED_ON_MAIN_RETRY, FAILED_ON_MAIN_REVERTED,
    };
    use serde_json::json;

    fn page(out: &std::path::Path, rel: &str) -> String {
        std::fs::read_to_string(out.join(rel)).unwrap()
    }

    #[test]
    fn a_submission_page_tells_the_whole_story() {
        let (out, _) = fixture_site("sub");
        let p = page(&out, "aiken-lms/s/alice-unrolled.html");
        assert!(p.contains("<h1><bdi>unroll the Winternitz chains</bdi></h1>"));
        // alice's promotion was paired: the sentence is the rule that decided it.
        assert!(p.contains(
            "Record: on main its runs averaged 1.1179× the record on the same samples; \
             it needed at least 1.0100×."
        ));
        assert!(
            p.contains("https://github.com/alice")
                && p.contains("https://github.com/Ryun1/cardano-pq-challenges/pull/5")
        );
        assert!(
            p.contains("carol-bitwise-digits.html")
                && p.contains("erin-kc-appends.html")
                && p.contains("frank-w-batch.html")
        );
        assert_eq!(p.matches("<table").count(), 3); // pr claim, infra_failed, promoted
        assert!(p.contains("Run failed"));
        let bob = page(&out, "aiken-lms/s/bob-constant.html");
        assert!(bob.contains("Not on main: only the summary is public."));
        assert!(bob.contains("Failed checks at the pull request: <bdi>gate</bdi>."));
        let frank = page(&out, "aiken-lms/s/frank-w-batch.html");
        assert!(frank.contains("Landed; waiting for the two runs on main."));
        let erin = page(&out, "aiken-lms/s/erin-kc-appends.html");
        assert!(erin.contains("<dt>Landed</dt><dd>yes; its patch file is no longer on main</dd>"));
        assert!(bob.contains("<dt>Landed</dt><dd>no</dd>") && !bob.contains("<table"));
        assert_eq!(html::dropped_attrs(), 0);
    }

    #[test]
    fn a_submission_page_survives_missing_fields() {
        let repo = super::super::fixture::pq_repo();
        let root = repo.join("challenges");
        std::fs::remove_file(root.join("aiken-lms/submissions/alice-unrolled.patch")).unwrap();
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(root.join("aiken-lms/results.jsonl"))
            .unwrap();
        writeln!(f, "{}", json!({"stage": "promotion", "status": "promoted", "submission": "zed-old", "value": 2.0})).unwrap();
        let out = crate::paths::scratch("sub-missing");
        crate::feed::build(&root, &out, "https://x", "2026-12-05T00:00:00Z").unwrap();
        let z = page(&out, "aiken-lms/s/zed-old.html");
        assert!(z.contains("<h1><bdi>zed-old</bdi></h1>"));
        for bad in ["NaN", "undefined", ">null<"] {
            assert!(!z.contains(bad), "{bad}");
        }
        let a = page(&out, "aiken-lms/s/alice-unrolled.html");
        assert!(a.contains("No patch file on main."));
        assert_eq!(check_links(&out, "https://x"), Vec::<String>::new());
        assert_eq!(html::dropped_attrs(), 0);
    }

    fn cfg() -> super::SiteConfig {
        super::super::config::parse(super::super::fixture::FIXTURE_SITE_TOML).unwrap()
    }

    fn render(c: &serde_json::Value, key: &str) -> String {
        let h = super::submission_page(c, key, &cfg(), &[]).expect("a page");
        assert_eq!(html::dropped_attrs(), 0);
        h.as_str().to_string()
    }

    /// A patch-mode challenge with one item `p` whose attempts are `entries` (newest first).
    fn patch_challenge(item: serde_json::Value, entries: serde_json::Value) -> serde_json::Value {
        json!({"slug": "t", "submission_mode": "patch", "direction": "maximise", "metric": "fee_ratio",
               "min_improvement_bips": 100, "attempts": entries, "patches": [item]})
    }

    #[test]
    fn runs_read_with_none_missing_hostile_and_negative_values() {
        let runs = json!([
            {"seed": "12", "value": -1.5, "sandboxed": true, "paired_ratio": -0.25,
             "metrics": {"<b>k</b>": "<script>x</script>", "cpu": -3383000000.0, "ok": false, "n": null}},
            {"seed": null, "value": null, "sandboxed": null, "paired_ratio": null, "metrics": null},
            {"seed": "1e9", "value": "NaN", "metrics": {"cpu": "Infinity"}}
        ]);
        let entries = json!([
            {"stage": "promotion", "status": "promoted", "submission": "a-x", "at": "2026-12-03T11:00:00Z", "value": -1.5, "runs": runs},
            {"stage": "pr", "status": "valid_claim_better", "submission": "a-x", "at": "nope", "runs": []},
        ]);
        let item = json!({"id": "a-x", "by": "a", "landed": true, "verdict": "record", "attempts": [0, 1],
                          "page": "t/s/a-x.html", "diff": null, "summary": "", "builds_on": "baseline"});
        let mut c = patch_challenge(item, entries);
        c["baseline"] = json!({"value": -2.0});
        let h = render(&c, "a-x");
        assert!(h.contains("<h1><bdi>a-x</bdi></h1>"));
        assert_eq!(h.matches("<table").count(), 2);
        // Oldest first: the PR claim (no runs, a time that does not parse) before the decision.
        let pr = h.find("No runs recorded.").unwrap();
        assert!(pr < h.find("Decision on main, ").unwrap());
        assert!(h.contains("PR check, <bdi>nope</bdi>: Claims a record"));
        assert!(h.contains("−1.5") && h.contains("−0.25") && h.contains("−3,383,000,000"));
        assert!(h.contains("&lt;b&gt;k&lt;/b&gt;") && h.contains("&lt;script&gt;x&lt;/script&gt;"));
        assert!(!h.contains("<script") && !h.contains("<b>"));
        assert!(h.contains(">no<"));
        // A ratio on one run only and no record_before: no rule the page can state.
        assert!(h.contains("Record: promoted on main."), "{h}");
        // A value or seed of the wrong type is a dash; a string metric value is text.
        assert!(h.contains("data-label=\"cpu\"><bdi>Infinity</bdi>"));
        for bad in ["NaN", "undefined", ">null<", "1e9"] {
            assert!(!h.contains(bad), "{bad}");
        }
        assert!(h.contains("No patch file on main."));
        // Every row has a cell per column.
        for row in h.split("<tr>").skip(1) {
            let cells = row.matches("<td").count() + row.matches("<th scope").count();
            assert!(cells == 1 || cells >= 5, "{row}");
        }
    }

    #[test]
    fn every_verdict_has_a_sentence_and_an_unknown_one_is_neutral() {
        for (verdict, landed, status, want) in [
            (
                "valid",
                true,
                "valid_not_promoted",
                "Valid on main; it did not become the record.",
            ),
            (
                "rejected",
                false,
                "rejected",
                "Rejected on main: <bdi>verify failed</bdi>. Its patch was removed.",
            ),
            (
                "deciding",
                true,
                "valid_claim_better",
                "Landed; waiting for the two runs on main.",
            ),
            (
                "deciding",
                false,
                "valid_claim_better",
                "Checked at the pull request. Not on main.",
            ),
            ("run_failed", false, "infra_failed", FAILED_AT_PR),
            ("weird", true, "promoted", "not one this page knows"),
            ("", true, "promoted", "not one this page knows"),
        ] {
            let stage = if verdict == "rejected" || verdict == "valid" {
                "promotion"
            } else {
                "pr"
            };
            let entries = json!([{"stage": stage, "status": status, "submission": "a-x", "reason": "verify failed", "runs": []}]);
            let item = json!({"id": "a-x", "landed": landed, "verdict": verdict, "attempts": [0]});
            let h = render(&patch_challenge(item, entries), "a-x");
            assert!(h.contains(want), "{verdict}: {h}");
            assert!(h.contains("id=\"verdict\"") && h.contains("id=\"facts\""));
        }
        // A former record names the record that followed it, linked through its page.
        let entries = json!([
            {"stage": "promotion", "status": "promoted", "submission": "b-y", "runs": []},
            {"stage": "promotion", "status": "promoted", "submission": "a-x", "runs": []},
        ]);
        let mut c = patch_challenge(
            json!({"id": "a-x", "landed": true, "verdict": "former_record", "attempts": [1]}),
            entries,
        );
        c["patches"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "b-y", "page": "t/s/b-y.html", "attempts": [0]}));
        let h = render(&c, "a-x");
        assert!(
            h.contains("Was the record until <a href=\"../../t/s/b-y.html\"><bdi>b-y</bdi></a>."),
            "{h}"
        );
        assert_eq!(super::submission_page(&c, "nobody", &cfg(), &[]), None);
    }

    #[test]
    fn a_submission_that_never_landed_shows_only_its_summary_and_outcome() {
        let entries = json!([{"stage": "pr", "status": "valid_claim_better", "submission": "a-x", "value": 9.0,
                              "diff": "diffs/t/a-x.patch", "runs": [{"seed": "1", "value": 9.0}]}]);
        let item = json!({"id": "a-x", "landed": false, "verdict": "deciding", "attempts": [0], "summary": "s",
                          "model": "secret-model", "harness": "h", "builds_on": "zz-q", "diff": "diffs/t/a-x.patch",
                          "by": "<b>a</b>", "pr": 3});
        // Its patch text is at hand, notes and all: the page still shows none of it.
        let patches = [(
            "diffs/t/a-x.patch".to_string(),
            "Challenge: t\nSummary: s\n\nSecret notes.\n\ndiff --git a/x b/x\n@@ -1 +1 @@\n-a\n+b\n"
                .to_string(),
        )];
        let c = patch_challenge(item, entries);
        let h = super::submission_page(&c, "a-x", &cfg(), &patches).expect("a page");
        assert_eq!(html::dropped_attrs(), 0);
        let h = h.as_str();
        assert!(h.contains("<p>Not on main: only the summary is public.</p>"));
        for hidden in [
            "<table",
            "a-x.patch",
            "secret-model",
            "zz-q",
            "id=\"diff\"",
            "id=\"notes\"",
            "Secret notes.",
            "dl-add",
            "9.0000",
            ">9<",
        ] {
            assert!(!h.contains(hidden), "{hidden}");
        }
        // A login that is not one is text, never a link; the PR links only to the public repo.
        assert!(h.contains("&lt;b&gt;a&lt;/b&gt;") && !h.contains("github.com/<"));
        assert!(h.contains("https://github.com/Ryun1/cardano-pq-challenges/pull/3"));
    }

    #[test]
    fn an_in_place_page_is_keyed_by_its_commit() {
        let commit = "c365181aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let c = json!({"slug": "t", "submission_mode": "inplace", "direction": "maximise", "metric": "speedup",
        "min_improvement_bips": 100, "baseline": {"value": 1.0}, "record": {"value": 1.6, "at": "2026-11-01T00:00:00Z", "status": "promoted"},
        "attempts": [
            {"stage": "promotion", "status": "promoted", "commit": commit, "by": "ptrdsh", "at": "2026-11-01T00:00:00Z",
             "value": 1.6, "record_before": 1.5, "min_improvement_bips": 100, "page": format!("t/s/{commit}.html"), "diff": format!("diffs/t/{commit}.patch"),
             "runs": [{"seed": "1", "value": 1.6, "sandboxed": true, "metrics": {"instructions": 75784854}}]},
            {"stage": "promotion", "status": "infra_failed", "commit": commit, "by": "ptrdsh", "at": "2026-10-31T00:00:00Z",
             "page": format!("t/s/{commit}.html"), "runs": []},
            {"stage": "pr", "status": "rejected", "commit": "0".repeat(40), "reason": "gate", "page": format!("t/s/{}.html", "0".repeat(40)), "runs": []},
        ]});
        let h = render(&c, commit);
        assert!(h.contains("<h1>Decision on main c365181</h1>"), "{h}");
        // Unpaired, with the step the entry recorded.
        assert!(
            h.contains(
                "Record: both runs on main beat the record before it, 1.500×, by at least 1%."
            ),
            "{h}"
        );
        assert!(h.contains(&format!(
            "https://github.com/Ryun1/cardano-pq-challenges/commit/{commit}"
        )));
        assert_eq!(h.matches("<table").count(), 2);
        assert!(h.contains("75,784,854"));
        assert!(h.contains(&format!("../../diffs/t/{commit}.patch")));
        let r = render(&c, &"0".repeat(40));
        assert!(
            r.contains("Failed checks at the pull request: <bdi>gate</bdi>.")
                && !r.contains("id=\"diff\"")
        );
        assert_eq!(
            super::submission_page(&c, "C365181AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", &cfg(), &[]),
            None
        );
        assert_eq!(
            super::submission_page(&c, &"1".repeat(40), &cfg(), &[]),
            None
        );
    }

    /// Review B Important 1, on the fixture: a run that failed at the pull request says to push
    /// again; a landed patch whose newest decision on main failed waits for a maintainer.
    #[test]
    fn a_failed_run_says_what_happens_next_on_the_fixture() {
        let repo = crate::pages::fixture::pq_repo();
        let results = repo.join("challenges/aiken-lms/results.jsonl");
        let text = std::fs::read_to_string(&results).unwrap();
        // frank-w-batch is landed and claims a record; its first run on main fails. A new
        // id's only run, at its pull request, fails too.
        let more = [
            json!({"at": "2026-12-04T14:00:00Z", "stage": "promotion", "status": "infra_failed",
                   "submission": "frank-w-batch", "by": "frank", "value": null, "runs": [],
                   "reason": "a run failed for infrastructure reasons"}),
            json!({"at": "2026-12-04T15:00:00Z", "stage": "pr", "status": "infra_failed",
                   "submission": "erin-again", "by": "erin", "value": null, "runs": [],
                   "reason": "a run failed for infrastructure reasons", "pr": 9}),
        ];
        let more: String = more.iter().map(|e| format!("{e}\n")).collect();
        std::fs::write(&results, format!("{text}{more}")).unwrap();
        let out = crate::paths::scratch("failed-runs-fixture");
        crate::pages::write(&repo.join("challenges"), &out, &[], "t", "https://x/").unwrap();
        // One failure on main: the Accept drain runs it again (Review S29 D8).
        let frank = page(&out, "aiken-lms/s/frank-w-batch.html");
        assert!(
            frank.contains(FAILED_ON_MAIN_RETRY) && !frank.contains("maintainer"),
            "{frank}"
        );
        let erin = page(&out, "aiken-lms/s/erin-again.html");
        assert!(erin.contains(FAILED_AT_PR), "{erin}");
        // alice-unrolled's failed run was followed by a decision: its page reads the decision.
        let alice = page(&out, "aiken-lms/s/alice-unrolled.html");
        assert!(!alice.contains("reasons outside"), "{alice}");
        for p in [&frank, &erin, &alice] {
            assert!(!p.contains("retried"));
        }
        // At `pending::STUCK_AFTER` failures the drain leaves it for a human.
        let fail = format!("{}\n", more.lines().next().unwrap());
        let mut all = format!("{text}{more}");
        for _ in 1..crate::pending::STUCK_AFTER {
            all += &fail;
        }
        std::fs::write(&results, all).unwrap();
        crate::pages::write(&repo.join("challenges"), &out, &[], "t", "https://x/").unwrap();
        let frank = page(&out, "aiken-lms/s/frank-w-batch.html");
        assert!(frank.contains(FAILED_ON_MAIN_LANDED), "{frank}");
    }

    /// Review B Important 1, on the two real shapes in this repository's ledger-cbor results:
    /// in place, a promotion whose runs failed was reverted (one run failed; two runs disagreed).
    #[test]
    fn a_failed_run_says_what_happens_next_on_ledger_cbor() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
        let lines = std::fs::read_to_string(root.join("ledger-cbor/results.jsonl")).unwrap();
        let failed: Vec<(String, String)> = lines
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|e| e["status"] == "infra_failed")
            .map(|e| {
                (
                    e["stage"].as_str().unwrap().into(),
                    e["commit"].as_str().unwrap().into(),
                )
            })
            .collect();
        let on_main: Vec<&String> = failed
            .iter()
            .filter(|(s, _)| s == "promotion")
            .map(|(_, c)| c)
            .collect();
        // Live data that grows: at least the two known today, never an exact count.
        assert!(on_main.len() >= 2, "{failed:?}");
        let mut patches = Vec::new();
        let c =
            crate::pages::challenge(&root, &root.join("none"), "ledger-cbor", true, &mut patches)
                .unwrap();
        for commit in on_main {
            let h = render(&c, commit);
            assert!(h.contains(FAILED_ON_MAIN_REVERTED), "{commit}: {h}");
            assert!(!h.contains("retried"));
        }
        // Its pull request's three failed runs were followed by a push that ran: the page reads
        // the newest entry, a claim (the push the sentence asks for).
        let at_pr = failed
            .iter()
            .find(|(s, _)| s == "pr")
            .map(|(_, c)| c)
            .unwrap();
        let h = render(&c, at_pr);
        assert!(h.contains("Claims a record at the pull request") && !h.contains("retried"));
        // An in-place claim points at where main's decisions are: the challenge's Attempts.
        assert!(
            h.contains("Decisions on main are separate rows in <a href=\"../../ledger-cbor/index.html#attempts\">Attempts</a>."),
            "{h}"
        );
        // Each runs table is its own region, named by its own caption.
        assert!(
            h.contains("role=\"region\" aria-labelledby=\"runs-1\"")
                && h.contains("<caption id=\"runs-1\">")
        );
        let regions: Vec<String> = crate::pages::layout::structure_problems(&h)
            .into_iter()
            .filter(|p| p.contains("region"))
            .collect();
        assert_eq!(regions, Vec::<String>::new());
    }

    /// Found by eye (Task 16): a replaced in-place record's page said "Was the record until …"
    /// under a "▲ Record" badge. Its badge says what its sentence says, as a patch's does.
    #[test]
    fn an_in_place_former_record_is_badged_as_one() {
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let row = |commit: &str, at: &str, v: f64| {
            json!({"stage": "promotion", "status": "promoted", "commit": commit, "by": "u", "at": at,
                   "value": v, "page": format!("t/s/{commit}.html"), "runs": []})
        };
        let c = json!({"slug": "t", "submission_mode": "inplace", "direction": "maximise", "metric": "speedup",
            "min_improvement_bips": 100, "baseline": {"value": 1.0},
            "record": {"value": 1.7, "at": "2026-11-02T00:00:00Z", "status": "promoted"},
            "attempts": [row(&b, "2026-11-02T00:00:00Z", 1.7), row(&a, "2026-11-01T00:00:00Z", 1.6)]});
        let old = render(&c, &a);
        let badge = &old[old.find("class=\"sub-id\"").unwrap()..];
        let badge = &badge[..badge.find("</p>").unwrap()];
        assert!(
            badge.contains("Former record") && !badge.contains("▲"),
            "{badge}"
        );
        assert!(old.contains("Was the record until"), "{old}");
        let new = render(&c, &b);
        let badge = &new[new.find("class=\"sub-id\"").unwrap()..];
        let badge = &badge[..badge.find("</p>").unwrap()];
        assert!(badge.contains("▲") && !badge.contains("Former"), "{badge}");
        // The attempts table and the hub's activity read the same as each page (review A M1).
        let mut c = c;
        c["slug"] = "t".into();
        c["state"] = "open".into();
        let page =
            super::super::challenge::challenge_page(&c, &json!({}), &cfg(), "t", "https://x");
        let att = page.as_str();
        let att = &att[att.find("id=\"attempts\"").unwrap()..];
        let rows: Vec<&str> = att.split("<tr").skip(2).collect();
        assert_eq!(rows.len(), 2, "{att}");
        assert!(rows[0].contains("▲") && rows[0].contains("Record") && !rows[0].contains("Former"));
        assert!(
            rows[1].contains("△") && rows[1].contains("Former record"),
            "{}",
            rows[1]
        );
        let activity = super::super::data::activity(&[c.clone()], 15);
        assert_eq!(activity[0].get("former_record"), None);
        assert_eq!(activity[1]["former_record"], true);
        let hub = super::super::hub::hub(
            &json!({"site": {}, "challenges": [c], "activity": activity, "upcoming": []}),
            &cfg(),
        );
        let hub = hub.as_str();
        assert_eq!(hub.matches("Former record").count(), 1, "{hub}");
    }

    /// One promotion-stage entry of `status` with `runs` and the step `bips` it recorded, in a
    /// patch challenge whose spec today says 500 (never what the page uses), as its page reads.
    fn decided(direction: &str, bips: u64, status: &str, runs: serde_json::Value) -> String {
        decided_with(direction, json!(bips), 1.2003, status, runs)
    }

    fn decided_with(
        direction: &str,
        bips: serde_json::Value,
        record_before: f64,
        status: &str,
        runs: serde_json::Value,
    ) -> String {
        let verdict = if status == "promoted" {
            "record"
        } else {
            "valid"
        };
        let mut entry = json!({"stage": "promotion", "status": status, "submission": "a-x",
                               "value": 1.2, "record_before": record_before, "runs": runs});
        if !bips.is_null() {
            entry["min_improvement_bips"] = bips;
        }
        let item = json!({"id": "a-x", "landed": true, "verdict": verdict, "attempts": [0]});
        // An older record, so the entry had a record to get past.
        let older = json!({"stage": "promotion", "status": "promoted", "submission": "o-ld",
                           "value": 1.1});
        let mut c = patch_challenge(item, json!([entry, older]));
        c["direction"] = json!(direction);
        c["min_improvement_bips"] = json!(500);
        render(&c, "a-x")
    }

    /// Review S28: with no record before it (the baseline standing), a sentence never says
    /// "past the record"; the same entry after a record says it.
    #[test]
    fn with_no_record_a_sentence_says_past_the_baseline() {
        let item = json!({"id": "a-x", "landed": true, "verdict": "valid", "attempts": [0]});
        let entry = json!({"stage": "promotion", "status": "valid_not_promoted",
            "submission": "a-x", "value": 1.2, "min_improvement_bips": 100,
            "runs": [{"value": 1.19, "paired_ratio": 1.005}, {"value": 1.2, "paired_ratio": 1.004}]});
        let base = json!({"stage": "baseline", "status": "baseline", "submission": "baseline",
            "value": 1.0});
        let c = patch_challenge(item, json!([entry, base]));
        let h = render(&c, "a-x");
        assert!(h.contains("Valid on main, but not past the baseline by the minimum step: its runs averaged 1.0045× the baseline on the same samples"), "{h}");
        assert!(!h.contains("past the record"), "{h}");
        // In place, at the pull request.
        let pr = json!({"stage": "pr", "status": "valid_not_promoted", "value": 1.0,
            "commit": "a".repeat(40)});
        let mut c = json!({"slug": "toy", "submission_mode": "inplace", "direction": "maximise",
            "attempts": [pr, base]});
        assert_eq!(
            super::inplace_verdict(&c, 0).to_string(),
            "Valid at the pull request, but not past the baseline by the minimum step."
        );
        c["attempts"] =
            json!([pr, {"stage": "promotion", "status": "promoted", "value": 1.0}, base]);
        assert_eq!(
            super::inplace_verdict(&c, 0).to_string(),
            "Valid at the pull request, but not past the record by the minimum step."
        );
    }

    /// Each sentence states the rule `pipeline::record` decided by: the mean candidate/record
    /// ratio when the runs are paired, else the value against the record before it.
    #[test]
    fn a_decision_on_main_is_stated_by_its_own_rule() {
        let paired = |a: f64, b: f64| json!([{"value": 1.19, "paired_ratio": a}, {"value": 1.2, "paired_ratio": b}]);
        // Paired: the run values (1.19, 1.20) are below record_before × 1.01 = 1.2123, and the
        // promotion still stands on the ratio.
        let h = decided("maximise", 100, "promoted", paired(1.02, 1.03));
        assert!(h.contains("Record: on main its runs averaged 1.0250× the record on the same samples; it needed at least 1.0100×."), "{h}");
        assert!(!h.contains("cleared") && !h.contains("1.2124") && !h.contains("both runs"));
        let h = decided("minimise", 100, "promoted", paired(0.97, 0.98));
        assert!(
            h.contains(
                "averaged 0.9750× the record on the same samples; it needed at most 0.9900×."
            ),
            "{h}"
        );
        let h = decided("maximise", 0, "promoted", paired(1.001, 1.002));
        assert!(
            h.contains("averaged 1.0015× the record on the same samples; it needed more than 1×."),
            "{h}"
        );
        // Unpaired: the value against the record before it.
        let unpaired = json!([{"value": 1.22}, {"value": 1.23}]);
        let h = decided("maximise", 100, "promoted", unpaired.clone());
        assert!(
            h.contains(
                "Record: both runs on main beat the record before it, 1.2003, by at least 1%."
            ),
            "{h}"
        );
        let h = decided("maximise", 0, "promoted", unpaired.clone());
        assert!(
            h.contains("Record: both runs on main beat the record before it, 1.2003."),
            "{h}"
        );
        // Valid, not promoted: the same two rules.
        let h = decided("maximise", 100, "valid_not_promoted", paired(1.005, 1.004));
        assert!(h.contains("Valid on main, but not past the record by the minimum step: its runs averaged 1.0045× the record on the same samples; it needed at least 1.0100×."), "{h}");
        let h = decided("maximise", 250, "valid_not_promoted", unpaired);
        assert!(
            h.contains(
                "Valid on main, but its runs did not beat the record before it, 1.2003, by 2.5%."
            ),
            "{h}"
        );
        // A mean just short of the bar never prints as the bar itself.
        let h = decided(
            "maximise",
            100,
            "valid_not_promoted",
            paired(1.00999, 1.00999),
        );
        assert!(
            h.contains("averaged 1.00999×") && !h.contains("averaged 1.0100×"),
            "{h}"
        );
        // One run without a ratio is not paired; without record_before there is no rule to state.
        let mixed = json!([{"value": 1.3, "paired_ratio": 1.02}, {"value": 1.3}]);
        let entries = json!([{"stage": "promotion", "status": "promoted", "submission": "a-x", "runs": mixed}]);
        let item = json!({"id": "a-x", "landed": true, "verdict": "record", "attempts": [0]});
        let h = render(&patch_challenge(item, entries), "a-x");
        assert!(h.contains("Record: promoted on main."), "{h}");
    }

    /// The step a sentence names is the entry's own, never today's spec; an entry recorded
    /// before entries carried one names no step and claims nothing about each run.
    #[test]
    fn a_sentence_names_only_the_step_its_entry_recorded() {
        let paired = |a: f64, b: f64| json!([{"value": 1.19, "paired_ratio": a}, {"value": 1.2, "paired_ratio": b}]);
        let unpaired = json!([{"value": 1.22}, {"value": 1.23}]);
        // Stored 100, spec 500: the stored one.
        let h = decided("maximise", 100, "promoted", paired(1.02, 1.03));
        assert!(
            h.contains("it needed at least 1.0100×.") && !h.contains("1.0500"),
            "{h}"
        );
        let h = decided("maximise", 100, "promoted", unpaired.clone());
        assert!(h.contains("by at least 1%.") && !h.contains("5%"), "{h}");
        // No stored step: every kind of sentence names none.
        let none = serde_json::Value::Null;
        for (status, runs, before, want) in [
            ("promoted", paired(1.02, 1.03), 1.2003,
             "Record: on main its runs averaged 1.0250× the record on the same samples."),
            ("promoted", unpaired.clone(), 1.2003,
             "Record: promoted on main over the record before it, 1.2003."),
            ("promoted", json!([]), f64::NAN, "Record: promoted on main."),
            ("valid_not_promoted", paired(1.005, 1.004), 1.2003,
             "Valid on main; it did not become the record. Its runs averaged 1.0045× the record on the same samples."),
            ("valid_not_promoted", unpaired.clone(), 1.2003,
             "Valid on main; it did not become the record. The record before it was 1.2003."),
            ("valid_not_promoted", json!([]), f64::NAN,
             "Valid on main; it did not become the record.</p>"),
        ] {
            let h = decided_with("maximise", none.clone(), before, status, runs);
            assert!(h.contains(want), "{want}\n{h}");
            let verdict = &h[h.find("id=\"verdict\"").unwrap()..];
            let verdict = &verdict[..verdict.find("</section>").unwrap()];
            for named in ["%", "needed", "minimum step", "both runs", "1.0500", "1.0100"] {
                assert!(!verdict.contains(named), "{named}\n{verdict}");
            }
        }
        // Stored 0: the paired valid sentence names no minimum step.
        let h = decided("maximise", 0, "valid_not_promoted", paired(0.999, 0.999));
        assert!(h.contains("Valid on main, but it did not beat the record on the same samples: its runs averaged 0.9990×; it needed more than 1×."), "{h}");
        assert!(!h.contains("minimum step"), "{h}");
        // Stored, but no rule to state: the step is still the entry's.
        let h = decided_with(
            "maximise",
            json!(100),
            f64::NAN,
            "valid_not_promoted",
            json!([]),
        );
        assert!(
            h.contains("Valid on main, but not past the record by the minimum step."),
            "{h}"
        );
        // A record at or below zero: the record itself is the bar, printed with U+2212.
        let h = decided_with(
            "maximise",
            json!(100),
            -2.0,
            "promoted",
            json!([{"value": -1.5}, {"value": -1.4}]),
        );
        assert!(
            h.contains("Record: both runs on main beat the record before it, \u{2212}2.0000."),
            "{h}"
        );
        let h = decided_with(
            "minimise",
            json!(100),
            -2.0,
            "promoted",
            json!([{"value": -2.5}, {"value": -2.6}]),
        );
        assert!(
            h.contains("Record: both runs on main beat the record before it, \u{2212}2.0000."),
            "{h}"
        );
    }
}
