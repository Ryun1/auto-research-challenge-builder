//! The JSON the pages render beyond what the page script already had: the
//! public part of each attempt's runs, one object per patch submission with
//! its verdict, value and lineage, the hub's recent activity and upcoming
//! challenges, each challenge's threat model, and its display fields, cost and
//! budget from `context.toml`.
//!
//! Everything here but `context.toml` (the maintainer's, checked when it is
//! parsed) comes from `results.jsonl`, which a stranger's submission or run
//! wrote: every field is treated as JSON of any type and any size.
//! Only allowlisted keys and shapes are copied, strings are clipped and have
//! invisible characters stripped, and nothing panics.

use super::config::SiteConfig;
use super::{clip, plain};
use crate::patch::{is_id, strip_invisible};
use serde_json::{json, Map, Value};
use std::path::Path;

/// The most runs of one entry that are published (a real entry has one or two, a pooled
/// promotion up to 8).
const MAX_RUNS: usize = 8;
/// The most metrics of one run that are published.
const MAX_METRICS: usize = 40;
/// Longest host string published, in characters.
const MAX_HOST: usize = 120;
/// Longest header field (`by`, `model`, `harness`, `summary`, `builds_on`) of a patch object.
const MAX_FIELD: usize = 200;
/// Longest timestamp of a patch object.
const MAX_AT: usize = 64;
/// THREAT_MODEL.md: the most bytes read, sections and items kept, and characters per item.
const MAX_THREAT_FILE: u64 = 64 * 1024;
const MAX_THREAT_SECTIONS: usize = 8;
const MAX_THREAT_ITEMS: usize = 8;
const MAX_THREAT_ITEM: usize = 600;
const MAX_THREAT_TITLE: usize = 200;

/// `^[a-z][a-z0-9_]{0,39}$`: a metric key that can be shown and selected on as it is.
fn metric_key(k: &str) -> bool {
    let b = k.as_bytes();
    (1..=40).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// `^[a-z0-9_.-]{1,24}$`: a short word such as `pass` or `valid`.
fn word(s: &str) -> bool {
    (1..=24).contains(&s.len())
        && s.bytes().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'.' | b'-')
        })
}

/// A JSON number that is finite (serde_json numbers always are), else null.
fn finite(v: &Value) -> Value {
    v.as_f64()
        .filter(|x| x.is_finite())
        .map_or(Value::Null, |_| v.clone())
}

/// A string field, invisible characters dropped and clipped to `max` characters; None if it
/// is not a string or nothing visible is left.
fn text(v: &Value, max: usize) -> Option<String> {
    let s = v.as_str()?;
    // Clip before stripping as well, so a huge string is never copied whole.
    let s = strip_invisible(&s.chars().take(max * 4 + 1).collect::<String>());
    (!s.is_empty()).then(|| clip(&s, max))
}

/// The public part of an entry's runs. Per run: seed (only if 1–24 ASCII digits, else null), value, status,
/// sandboxed (bool or null), paired_ratio (paired.ratio as a finite number, or null), host (clipped to 120),
/// metrics (public_metrics). Never verify_detail or host_policy.
pub(crate) fn public_runs(entry: &Value) -> Value {
    let Some(runs) = entry["runs"].as_array() else {
        return json!([]);
    };
    runs.iter()
        .take(MAX_RUNS)
        .map(|r| {
            let seed = r["seed"]
                .as_str()
                .filter(|s| (1..=24).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()));
            json!({
                "seed": seed,
                "value": finite(&r["value"]),
                "status": r["status"].as_str().filter(|s| word(s)),
                "sandboxed": r["sandboxed"].as_bool(),
                "paired_ratio": finite(&r["paired"]["ratio"]),
                "host": text(&r["host"], MAX_HOST),
                "metrics": public_metrics(&r["metrics"]),
            })
        })
        .collect()
}

/// At most 40 keys matching ^[a-z][a-z0-9_]{0,39}$, whose values are finite numbers, booleans, or strings matching ^[a-z0-9_.-]{1,24}$.
pub(crate) fn public_metrics(m: &Value) -> Map<String, Value> {
    let Some(m) = m.as_object() else {
        return Map::new();
    };
    m.iter()
        .filter(|(k, _)| metric_key(k))
        .filter_map(|(k, v)| {
            let v = match v {
                Value::Number(_) => Some(finite(v)).filter(|v| !v.is_null()),
                Value::Bool(_) => Some(v.clone()),
                Value::String(s) if word(s) => Some(v.clone()),
                _ => None,
            }?;
            Some((k.clone(), v))
        })
        .take(MAX_METRICS)
        .collect()
}

/// One of: "record", "former_record", "valid", "rejected", "deciding", "failed_checks", "run_failed".
/// `entries` are one submission id's entries, oldest first.
pub(crate) fn verdict(
    entries: &[&Value],
    landed: bool,
    current_record_id: Option<&str>,
) -> &'static str {
    let decided = |status: &str| {
        entries
            .iter()
            .any(|e| e["stage"] == "promotion" && e["status"] == status)
    };
    if decided("promoted") {
        let id = entries.iter().find_map(|e| e["submission"].as_str());
        return if id.is_some() && id == current_record_id {
            "record"
        } else {
            "former_record"
        };
    }
    if decided("valid_not_promoted") {
        return "valid";
    }
    if decided("rejected") {
        return "rejected";
    }
    if landed {
        return "deciding";
    }
    match entries.last().and_then(|e| e["status"].as_str()) {
        Some("rejected") => "failed_checks",
        Some("infra_failed") => "run_failed",
        _ => "deciding",
    }
}

/// The one check of a submission id from results.jsonl before it names anything (a diff path,
/// a `patches` item, the record holder): it passes `patch::is_id` and is not
/// `baseline`, the lineage root.
pub(crate) fn submission_id(v: &Value) -> Option<&str> {
    v.as_str().filter(|id| is_id(id) && *id != "baseline")
}

/// Patch mode: one object per submission id, in order of first appearance.
pub(crate) fn patches(
    attempts_newest_first: &[Value],
    landed: &dyn Fn(&str) -> bool,
    current_record_id: Option<&str>,
) -> Vec<Value> {
    // (id, indexes into the newest-first array, oldest first)
    let mut ids: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, a) in attempts_newest_first.iter().enumerate().rev() {
        let Some(id) = submission_id(&a["submission"]) else {
            continue;
        };
        match ids.iter_mut().find(|(x, _)| *x == id) {
            Some((_, idx)) => idx.push(i),
            None => ids.push((id, vec![i])),
        }
    }
    let mut out: Vec<Value> = ids
        .iter()
        .map(|(id, idx)| {
            let entries: Vec<&Value> = idx.iter().map(|&i| &attempts_newest_first[i]).collect();
            // Newest entry with a (visible) value for `k`.
            let newest = |k: &str, max: usize| entries.iter().rev().find_map(|e| text(&e[k], max));
            let newest_value = |promotion: bool| {
                entries
                    .iter()
                    .rev()
                    .filter(|e| !promotion || e["stage"] == "promotion")
                    .find_map(|e| e["value"].as_f64().filter(|v| v.is_finite()))
            };
            let mut attempts = idx.clone();
            attempts.sort_unstable();
            let landed = landed(id);
            json!({
                "id": id,
                "by": newest("by", MAX_FIELD),
                "model": newest("model", MAX_FIELD),
                "harness": newest("harness", MAX_FIELD),
                "summary": newest("summary", MAX_FIELD),
                "builds_on": newest("builds_on", MAX_FIELD),
                "pr": entries.iter().rev().find_map(|e| e["pr"].as_u64()),
                "landed": landed,
                "verdict": verdict(&entries, landed, current_record_id),
                "value": newest_value(true).or_else(|| newest_value(false)),
                "first_at": entries.first().and_then(|e| text(&e["at"], MAX_AT)),
                "last_at": entries.last().and_then(|e| text(&e["at"], MAX_AT)),
                "attempts": attempts,
                "diff": entries.iter().rev().find_map(|e| e["diff"].as_str()),
            })
        })
        .collect();
    let children: Vec<Vec<Value>> = out
        .iter()
        .map(|p| {
            out.iter()
                .filter(|c| c["builds_on"].as_str().is_some() && c["builds_on"] == p["id"])
                .filter(|c| c["id"] != p["id"])
                .map(|c| c["id"].clone())
                .collect()
        })
        .collect();
    for (p, c) in out.iter_mut().zip(children) {
        p["built_on_by"] = Value::Array(c);
    }
    out
}

/// Exactly 40 lower-case hex characters: a full git object id.
pub(crate) fn is_commit(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// At most `max` bytes of a file, as text (invalid UTF-8 replaced), cut at its last whole
/// line when the file is longer. None if it cannot be read.
pub(crate) fn read_capped(path: &Path, max: u64) -> Option<String> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(max + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() as u64 > max {
        buf.truncate(max as usize);
        let end = buf.iter().rposition(|b| *b == b'\n').unwrap_or(0);
        buf.truncate(end);
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// A threat-model line as plain text: Markdown inline syntax and invisible characters dropped.
fn plain_line(s: &str, max: usize) -> String {
    clip(&plain(&strip_invisible(s)), max)
}

/// THREAT_MODEL.md: each "## " section's title (number prefix dropped) and its "- " bullets as plain() text,
/// each clipped to 600; ≤ 8 sections, ≤ 8 items each. [] if the file is missing.
///
/// The file is the maintainer's, but it is read as text of any shape: fenced code is
/// skipped, a `# ` heading ends the current section, a line that continues a bullet (indented,
/// or straight after it) joins it, and a section with no bullets is left out.
pub(crate) fn threat_model(dir: &Path) -> Value {
    let Some(text) = read_capped(&dir.join("THREAT_MODEL.md"), MAX_THREAT_FILE) else {
        return json!([]);
    };
    // (title, raw items) per `## ` section; `in_section` is false after a `# ` heading.
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    let mut in_section = false;
    let mut in_item = false;
    let mut in_fence = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
            in_item = false;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(h) = line.strip_prefix("## ") {
            let h = h.trim();
            let title = match h.split_once(". ") {
                Some((n, rest)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => rest,
                _ => h,
            };
            sections.push((plain_line(title, MAX_THREAT_TITLE), Vec::new()));
            in_section = true;
            in_item = false;
        } else if line.starts_with("# ") || line == "#" {
            in_section = false;
            in_item = false;
        } else if !in_section || t.is_empty() {
            in_item = false;
        } else if let Some(item) = line.strip_prefix("- ") {
            if let Some((_, items)) = sections.last_mut() {
                items.push(item.to_string());
                in_item = true;
            }
        } else if in_item && !t.starts_with('#') {
            if let Some(last) = sections.last_mut().and_then(|(_, i)| i.last_mut()) {
                // A space, not a newline: `strip_invisible` drops control characters.
                last.push(' ');
                last.push_str(t);
            }
        } else {
            in_item = false;
        }
    }
    sections
        .into_iter()
        .filter_map(|(title, items)| {
            let items: Vec<String> = items
                .iter()
                .map(|i| plain_line(i, MAX_THREAT_ITEM))
                .filter(|i| !i.is_empty())
                .take(MAX_THREAT_ITEMS)
                .collect();
            (!title.is_empty() && !items.is_empty())
                .then(|| json!({"title": title, "items": items}))
        })
        .take(MAX_THREAT_SECTIONS)
        .collect()
}

/// The n newest submissions across challenges, one row each: {slug, at, by, submission?,
/// commit?, stage, status, value}. A submission is its newest attempt (attempts sharing a
/// submission id, else a commit, are one submission: a pull request's claim and the decision
/// on main that followed it are one row, the decision). One whose newest attempt was
/// refused (`rejected`) or whose run failed (`infra_failed`) is left out, as is the baseline.
///
/// Newest by `at` read as a time (an offset converted to UTC, so `13:00+01:00` is before
/// `12:30Z`); an `at` that is not a time sorts after every one that is, by its text; ties
/// broken by results order (later first). Only challenges whose
/// `attempts` is an array take part (a research challenge's is a count object). Every field
/// is re-checked as it is copied: `by` and `at` as clipped text, `submission` through
/// `submission_id`, `commit` only when `is_commit`, `stage` and `status` as short words,
/// `value` finite.
pub(crate) fn activity(challenges: &[Value], n: usize) -> Vec<Value> {
    // ((at as a time, at as text), results index, row)
    let mut rows: Vec<((Option<i64>, String), usize, Value)> = Vec::new();
    for c in challenges {
        let (Some(slug), Some(attempts)) = (c["slug"].as_str(), c["attempts"].as_array()) else {
            continue;
        };
        // Attempts are newest first: the first attempt seen of a submission is its newest.
        let mut seen: Vec<&str> = Vec::new();
        for (i, a) in attempts.iter().enumerate() {
            if a["stage"] == "baseline" || a["status"] == "baseline" {
                continue;
            }
            let key = a["submission"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| a["commit"].as_str().filter(|s| !s.is_empty()));
            if let Some(k) = key {
                if seen.contains(&k) {
                    continue;
                }
                seen.push(k);
            }
            if matches!(a["status"].as_str(), Some("rejected" | "infra_failed")) {
                continue;
            }
            let at = text(&a["at"], MAX_AT).unwrap_or_default();
            let mut row = json!({
                "slug": slug,
                "at": at,
                "by": text(&a["by"], MAX_FIELD),
                "stage": a["stage"].as_str().filter(|s| word(s)),
                "status": a["status"].as_str().filter(|s| word(s)),
                "value": finite(&a["value"]),
            });
            if let Some(id) = submission_id(&a["submission"]) {
                row["submission"] = id.into();
            }
            if let Some(commit) = a["commit"].as_str().filter(|c| is_commit(c)) {
                row["commit"] = commit.into();
            }
            if a["stage"] == "promotion"
                && a["status"] == "promoted"
                && !super::num::holds_record(c, i)
            {
                row["former_record"] = true.into();
            }
            // `attempts` is newest first: index `i` is results entry `len - 1 - i`.
            rows.push(((super::num::epoch(&at), at), attempts.len() - 1 - i, row));
        }
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    rows.into_iter().take(n).map(|(_, _, r)| r).collect()
}

/// site.toml's upcoming list minus any slug already listed (warns "site.toml: upcoming <slug> is already listed").
pub(crate) fn upcoming(cfg: &SiteConfig, listed: &[&str]) -> Vec<Value> {
    cfg.upcoming
        .iter()
        .filter(|u| {
            let dup = listed.contains(&u.slug.as_str());
            if dup {
                eprintln!("site.toml: upcoming {} is already listed", u.slug);
            }
            !dup
        })
        .map(|u| json!(u))
        .collect()
}

/// The display fields of `context.toml` (as `pages::context` publishes it) that are set:
/// `name`, `title`, `headline`, `params`, `plain`, `diagram`, `diagram_title`,
/// `diagram_caption`, `rules`. `context::Context` has already cleared a field that broke its
/// rule; an empty string or list is a field left out. `name` falls back to the slug, `title`
/// to the challenge's `title` (its candidate or README title, else the slug), and `headline` to
/// `one_line`.
pub(crate) fn display(ctx: &Value, slug: &str, title: &str) -> Value {
    let set = |k: &str| match &ctx[k] {
        Value::String(s) if !s.trim().is_empty() => Some(ctx[k].clone()),
        Value::Array(a) if !a.is_empty() => Some(ctx[k].clone()),
        _ => None,
    };
    let mut d = Map::new();
    d.insert("name".into(), set("name").unwrap_or_else(|| slug.into()));
    d.insert("title".into(), set("title").unwrap_or_else(|| title.into()));
    if let Some(h) = set("headline").or_else(|| set("one_line")) {
        d.insert("headline".into(), h);
    }
    for k in [
        "params",
        "plain",
        "diagram",
        "diagram_title",
        "diagram_caption",
        "rules",
        "links",
    ] {
        if let Some(v) = set(k) {
            d.insert(k.into(), v);
        }
    }
    Value::Object(d)
}

/// A positive finite number, else None.
fn positive(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite() && *x > 0.0)
}

/// `{unit, per, was, now}` from `context.toml`'s `[cost]`, or null without one. `was` is
/// `cost.baseline`; `now` is `baseline / score` of `record`, the promoted record (the score is
/// how many times cheaper than the baseline it is). With no record `now` is `was`; a record
/// whose score is not a finite number above 0 has no `now` (null), so nothing divides by zero.
pub(crate) fn cost(ctx: &Value, record: Option<&Value>) -> Value {
    let c = &ctx["cost"];
    let Some(was) = positive(&c["baseline"]) else {
        return Value::Null;
    };
    let now = match record {
        None => Some(was),
        Some(r) => positive(&r["value"]).map(|v| was / v),
    };
    json!({"unit": c["unit"], "per": c["per"], "was": was, "now": now})
}

/// The mean of metric `key` over the public runs of `entry` that have it as a number.
fn run_mean(entry: Option<&Value>, key: &str) -> Option<f64> {
    let runs = public_runs(entry?);
    let xs: Vec<f64> = runs
        .as_array()?
        .iter()
        .filter_map(|r| r["metrics"][key].as_f64())
        .collect();
    (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64)
}

/// One row per `[[budget]]` of `context.toml`: `{key, label, limit, started, now}`, where
/// `started` is the mean of the metric over the baseline entry's runs and `now` over the
/// current record's (the baseline's when nothing has beaten it). A metric the runs lack is null.
pub(crate) fn budget(ctx: &Value, baseline: Option<&Value>, record: Option<&Value>) -> Value {
    ctx["budget"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let key = b["key"].as_str()?;
            Some(json!({
                "key": key,
                "label": b["label"],
                "limit": positive(&b["limit"]),
                "started": run_mean(baseline, key),
                "now": run_mean(record, key),
            }))
        })
        .collect()
}

/// A challenge's cost `(now, was)` from its `cost`, when it has one with both.
pub(crate) fn cost_of(c: &Value) -> Option<(f64, f64)> {
    let cost = &c["cost"];
    Some((positive(&cost["now"])?, positive(&cost["was"])?))
}

/// [`cost_of`] for a `[cost]` in lovelace, the only unit the site shows in ada.
pub(crate) fn ada_cost(c: &Value) -> Option<(f64, f64)> {
    cost_of(c).filter(|_| c["cost"]["unit"] == "lovelace")
}

/// The challenge's name: `display.name` when it is not blank, else its slug.
pub(crate) fn display_name(c: &Value) -> &str {
    [&c["display"]["name"], &c["slug"]]
        .into_iter()
        .filter_map(Value::as_str)
        .find(|n| !n.trim().is_empty())
        .unwrap_or("")
}

/// Lovelace as ada. Three decimals (`184714.0` is `0.185 ₳`) unless that rounds a cost above
/// zero to `0.000`; then three significant figures, counted after rounding (`123.0` is
/// `0.000123 ₳`, `99.996` is `0.000100 ₳`); and below one lovelace, `< 0.000001 ₳`. So a
/// cost above zero never reads `0.000 ₳`. (`cost_of` only gives costs above zero; zero or
/// less reads with three decimals.)
pub(crate) fn ada(lovelace: f64) -> String {
    let v = lovelace / 1e6;
    let three = format!("{v:.3}");
    if three != "0.000" || v.is_nan() || v <= 0.0 {
        format!("{three} ₳")
    } else if lovelace < 1.0 {
        "< 0.000001 ₳".into()
    } else {
        // v rounded to 3 significant figures, which fixes the decimals: v is in
        // [1e-6, 5e-4], so 6 to 8 of them.
        let r: f64 = format!("{v:.2e}").parse().unwrap_or(v);
        let d = (2 - r.log10().floor() as i32).clamp(3, 8) as usize;
        format!("{v:.d$} ₳")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aiken() -> Value {
        let repo = crate::pages::fixture::pq_repo();
        let mut patches = Vec::new();
        crate::pages::challenge(
            &repo.join("challenges"),
            &repo.join("none"),
            "aiken-lms",
            true,
            &mut patches,
        )
        .unwrap()
    }

    #[test]
    fn every_patch_gets_its_verdict_and_lineage() {
        let c = aiken();
        let by_id = |id: &str| {
            c["patches"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["id"] == id)
                .unwrap()
                .clone()
        };
        for (id, v) in [
            ("alice-prefix-once", "former_record"),
            ("bob-constant", "failed_checks"),
            ("carol-bitwise-digits", "former_record"),
            ("dave-tidy", "valid"),
            ("alice-unrolled", "former_record"),
            ("erin-kc-appends", "rejected"),
            ("mallory-xss", "valid"),
            ("frank-w-batch", "former_record"),
            ("grace-merkle-path", "former_record"),
            ("heidi-flat-chains", "record"),
        ] {
            assert_eq!(by_id(id)["verdict"], v, "{id}");
        }
        assert_eq!(c["patches"].as_array().unwrap().len(), 10);
        assert_eq!(
            by_id("alice-prefix-once")["built_on_by"],
            json!(["carol-bitwise-digits", "dave-tidy"])
        );
        assert_eq!(
            by_id("alice-unrolled")["built_on_by"],
            json!(["erin-kc-appends", "frank-w-batch"])
        );
        assert_eq!(by_id("bob-constant")["landed"], false);
        assert_eq!(
            by_id("bob-constant")["attempts"].as_array().unwrap().len(),
            2
        );
        assert_eq!(by_id("alice-unrolled")["value"], 1.3418);
        assert_eq!(by_id("heidi-flat-chains")["value"], 3.4817);
        assert_eq!(by_id("erin-kc-appends")["diff"], Value::Null);
    }

    #[test]
    fn runs_are_public_numbers_only() {
        let c = aiken();
        let promo = c["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["submission"] == "alice-unrolled" && a["status"] == "promoted")
            .unwrap();
        let run = &promo["runs"][0];
        assert_eq!(run["metrics"]["script_bytes"], 1672);
        assert_eq!(run["metrics"]["fits_tx"], true);
        assert_eq!(run["metrics"]["guard"], "pass");
        assert_eq!(run["paired_ratio"], 1.1179);
        assert!(run.get("verify_detail").is_none() && run.get("host_policy").is_none());
        let m = public_metrics(
            &json!({"ok": 1, "Bad": 2, "nan": f64::NAN, "s": "<b>", "long": "a".repeat(30), "w": "pass"}),
        );
        assert_eq!(serde_json::Value::Object(m), json!({"ok": 1, "w": "pass"}));
        assert_eq!(
            public_runs(&json!({"runs": [{"seed": "12 3", "value": 1.0}]}))[0]["seed"],
            Value::Null
        );
        assert_eq!(public_runs(&json!({})), json!([]));
    }

    #[test]
    fn in_place_attempts_gain_runs_but_no_patches() {
        let dir = crate::pipeline::tests::repo();
        let root = dir.join("challenges");
        crate::pipeline::tests::record_baseline(&root);
        let mut p = Vec::new();
        let c = crate::pages::challenge(&root, &root.join("none"), "toy", true, &mut p).unwrap();
        assert!(c.get("patches").is_none());
        assert!(c["attempts"][0]["runs"].is_array());
    }

    fn append(root: &Path, slug: &str, entry: &Value) {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .append(true)
            .open(root.join(slug).join("results.jsonl"))
            .and_then(|mut f| writeln!(f, "{entry}"))
            .unwrap();
    }

    fn build(root: &Path, slug: &str) -> (Value, Vec<(String, String)>) {
        let mut patches = Vec::new();
        let c =
            crate::pages::challenge(root, &root.join("none"), slug, true, &mut patches).unwrap();
        (c, patches)
    }

    /// Ruling S21: a diff comes only from the patch file in the tree being built. A patch
    /// deleted from the tree (a rejected one) keeps its row, verdict and summary, never its diff,
    /// even though its blob is still in the object store.
    #[test]
    fn a_patch_deleted_from_the_tree_gets_no_diff() {
        use crate::pipeline::tests::sh;
        let dir = crate::patchgate::tests::patch_repo(); // alice-first.patch landed on main
        let root = dir.join("challenges");
        let file = root.join("toy/submissions/alice-first.patch");
        let sha = crate::pipeline::patch_blob_id(&root, "toy", "alice-first").unwrap();
        append(
            &root,
            "toy",
            &json!({"stage": "promotion", "status": "rejected", "submission": "alice-first",
                    "patch_sha": sha, "by": "alice", "at": "t1"}),
        );
        sh(
            &dir,
            "git rm -q challenges/toy/submissions/alice-first.patch && git commit -qm gone",
        );
        assert!(!file.exists());
        let (c, patches) = build(&root, "toy");
        assert!(c["attempts"][0]["diff"].is_null());
        assert!(patches.is_empty(), "{patches:?}");
        let p = c["patches"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == "alice-first")
            .unwrap();
        assert_eq!(
            (&p["id"], &p["landed"], &p["verdict"], &p["diff"]),
            (
                &json!("alice-first"),
                &json!(false),
                &json!("rejected"),
                &Value::Null
            )
        );
    }

    /// An entry's diff is the file in the tree only when that file is the patch the entry
    /// recorded (its blob id equals `patch_sha`); an entry with no `patch_sha` takes the file.
    #[test]
    fn a_patch_sha_names_the_file_in_the_tree_or_nothing() {
        let dir = crate::patchgate::tests::patch_repo();
        let root = dir.join("challenges");
        let text = std::fs::read_to_string(root.join("toy/submissions/alice-first.patch")).unwrap();
        let sha = crate::pipeline::patch_blob_id(&root, "toy", "alice-first").unwrap();
        for bad in [
            json!(sha.to_uppercase()),
            json!("f".repeat(40)),
            json!(format!("{sha} ")),
            json!(42),
            json!({"sha": sha}),
            json!("x".repeat(10_000_000)),
        ] {
            append(
                &root,
                "toy",
                &json!({"stage": "pr", "status": "rejected", "submission": "alice-first", "patch_sha": bad}),
            );
            let (c, patches) = build(&root, "toy");
            assert!(c["attempts"][0]["diff"].is_null(), "{bad}");
            assert!(patches.is_empty(), "{bad}");
            // Landed means the file is the recorded patch, not that a file exists: no
            // "Landed: yes" beside "No patch file on main."
            let item = c["patches"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["id"] == "alice-first");
            assert_eq!(item.unwrap()["landed"], false, "{bad}");
        }
        let bad_entries = 6;
        for (n, good) in [json!(sha), Value::Null].into_iter().enumerate() {
            append(
                &root,
                "toy",
                &json!({"stage": "pr", "status": "rejected", "submission": "alice-first", "patch_sha": good}),
            );
            let (c, patches) = build(&root, "toy");
            assert_eq!(
                c["attempts"][0]["diff"], "diffs/toy/alice-first.patch",
                "{good}"
            );
            assert_eq!(
                patches,
                vec![("diffs/toy/alice-first.patch".to_string(), text.clone())]
            );
            // The older entries with a bad `patch_sha` stay without a diff.
            for k in n + 1..=n + bad_entries {
                assert!(c["attempts"][k]["diff"].is_null(), "{good} {k}");
            }
            let item = c["patches"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["id"] == "alice-first");
            assert_eq!(item.unwrap()["landed"], true, "{good}");
        }
    }

    #[test]
    fn verify_detail_and_host_policy_never_reach_the_site() {
        let repo = crate::pages::fixture::pq_repo();
        let root = repo.join("challenges");
        append(
            &root,
            "aiken-lms",
            &json!({"stage": "pr", "status": "valid_not_promoted", "submission": "zed-leak", "value": 1.0,
                    "verify_detail": "SECRET-VD", "host_policy": {"x": "SECRET-HP"},
                    "runs": [{"seed": "1", "value": 1.0, "verify_detail": "SECRET-VD2",
                              "host_policy": "SECRET-HP2", "metrics": {"ok": 1}}]}),
        );
        let (c, _) = build(&root, "aiken-lms");
        assert_eq!(c["attempts"][0]["runs"][0]["metrics"], json!({"ok": 1}));
        let text = c.to_string();
        for k in ["verify_detail", "host_policy", "SECRET"] {
            assert!(!text.contains(k), "{k}");
        }
    }

    #[test]
    fn hostile_runs_and_metrics_are_dropped_not_copied() {
        let huge = "9".repeat(10_000_000);
        let mut many = serde_json::Map::new();
        for i in 0..100 {
            many.insert(format!("k{i:03}"), json!(i));
        }
        let entry = json!({"runs": [
            {"seed": 7, "value": "1.0", "status": "<b>", "sandboxed": "yes", "paired": {"ratio": "1"},
             "host": {"a": 1}, "metrics": [1, 2]},
            {"seed": huge, "value": 2.5, "status": "valid", "sandboxed": false, "paired": [1],
             "host": format!("h\u{202E}{}", "x".repeat(10_000_000)),
             "metrics": {"<script>": 1, "a b": 2, "x": {"y": 1}, "y": [1], "z": null, "s": "pass<",
                         &"k".repeat(41): 1, &"k".repeat(40): 2, "neg": -3.5, "big": u64::MAX}},
            "not a run", 5, null,
            {"seed": "123456789012345678901234", "metrics": Value::Object(many)},
            {}, {}, {}, {}
        ]});
        let runs = public_runs(&entry);
        let runs = runs.as_array().unwrap();
        assert_eq!(runs.len(), MAX_RUNS);
        let blank = json!({"seed": null, "value": null, "status": null, "sandboxed": null,
                           "paired_ratio": null, "host": null, "metrics": {}});
        assert_eq!(runs[0], blank);
        assert_eq!(runs[2], blank);
        assert_eq!(runs[1]["seed"], Value::Null);
        assert_eq!(runs[1]["value"], 2.5);
        assert_eq!(runs[1]["status"], "valid");
        assert_eq!(runs[1]["sandboxed"], false);
        let host = runs[1]["host"].as_str().unwrap();
        assert!(
            host.starts_with("hxx")
                && host.chars().count() == MAX_HOST + 1
                && !host.contains('\u{202E}')
        );
        assert_eq!(
            runs[1]["metrics"],
            json!({&"k".repeat(40): 2, "neg": -3.5, "big": u64::MAX})
        );
        assert_eq!(runs[5]["seed"], "123456789012345678901234");
        assert_eq!(runs[5]["metrics"].as_object().unwrap().len(), MAX_METRICS);
        assert_eq!(public_runs(&json!({"runs": {"0": {}}})), json!([]));
        assert!(public_metrics(&json!("x")).is_empty());
    }

    #[test]
    fn hostile_entries_make_safe_patch_objects() {
        let long = format!("\u{202E}{}", "s".repeat(1_000_000));
        let attempts = vec![
            json!({"submission": "eve-x", "stage": "pr", "status": "rejected", "by": {"a": 1},
                   "model": 5, "summary": long, "builds_on": "eve-x", "pr": "7", "at": "a".repeat(5000),
                   "value": "1.0", "diff": 3}),
            json!({"submission": 12, "stage": "pr", "status": "rejected"}),
            json!({"submission": "../x", "stage": "pr", "status": "rejected"}),
            json!({"submission": "baseline", "stage": "baseline", "status": "baseline"}),
            json!("not an object"),
            json!({"submission": "eve-x", "stage": "pr", "status": "infra_failed", "by": "eve\u{200B}",
                   "harness": "", "at": "t0", "value": 2.0}),
        ];
        let p = patches(&attempts, &|_| false, Some("eve-x"));
        assert_eq!(p.len(), 1);
        let p = &p[0];
        assert_eq!(p["id"], "eve-x");
        assert_eq!(p["by"], "eve");
        assert_eq!(
            (&p["model"], &p["harness"], &p["pr"]),
            (&Value::Null, &Value::Null, &Value::Null)
        );
        let summary = p["summary"].as_str().unwrap();
        assert!(summary.chars().count() == MAX_FIELD + 1 && !summary.contains('\u{202E}'));
        // Newest entry (index 0) failed its checks; nothing was promoted, so not the record.
        assert_eq!(p["verdict"], "failed_checks");
        assert_eq!(p["value"], 2.0);
        assert_eq!(p["attempts"], json!([0, 5]));
        assert_eq!(
            (
                &p["first_at"],
                p["last_at"].as_str().unwrap().chars().count()
            ),
            (&json!("t0"), MAX_AT + 1)
        );
        assert_eq!(p["built_on_by"], json!([])); // building on itself is no lineage
        assert_eq!(p["diff"], Value::Null);
        assert!(p.get("page").is_none());
        assert!(patches(&[], &|_| true, None).is_empty());
    }

    #[test]
    fn verdicts_follow_the_rules() {
        let e = |stage: &str, status: &str| json!({"stage": stage, "status": status, "submission": "a-b"});
        let (pr_ok, pr_rej, pr_infra) = (
            e("pr", "valid_claim_better"),
            e("pr", "rejected"),
            e("pr", "infra_failed"),
        );
        let promo = |s: &str| e("promotion", s);
        let (promoted, vnp, rej, infra) = (
            promo("promoted"),
            promo("valid_not_promoted"),
            promo("rejected"),
            promo("infra_failed"),
        );
        assert_eq!(
            verdict(&[&pr_ok, &infra, &promoted], true, Some("a-b")),
            "record"
        );
        assert_eq!(
            verdict(&[&pr_ok, &promoted], true, Some("c-d")),
            "former_record"
        );
        assert_eq!(verdict(&[&pr_ok, &promoted], true, None), "former_record");
        assert_eq!(verdict(&[&pr_ok, &vnp], false, None), "valid");
        assert_eq!(verdict(&[&pr_ok, &rej], false, None), "rejected");
        assert_eq!(verdict(&[&pr_ok, &infra], true, None), "deciding");
        assert_eq!(verdict(&[&pr_ok, &pr_rej], false, None), "failed_checks");
        assert_eq!(verdict(&[&pr_rej, &pr_infra], false, None), "run_failed");
        assert_eq!(verdict(&[&pr_infra, &pr_ok], false, None), "deciding");
        assert_eq!(verdict(&[], false, None), "deciding");
        // A pr entry that says "promoted" is not a promotion.
        assert_eq!(
            verdict(&[&e("pr", "promoted")], false, Some("a-b")),
            "deciding"
        );
    }

    #[test]
    fn the_record_names_its_submission() {
        let c = aiken();
        assert_eq!(c["record"]["submission"], "heidi-flat-chains");
        assert_eq!(c["record"]["by"], "heidi");
        let attempts = c["attempts"].as_array().unwrap();
        let base = attempts.iter().find(|a| a["stage"] == "baseline").unwrap();
        assert!(base["runs"].as_array().unwrap().len() == 2);
        assert!(base["diff"].is_null());
        // Every attempt of a landed patch publishes it, not only the scored ones.
        let dave = attempts
            .iter()
            .find(|a| a["submission"] == "dave-tidy" && a["status"] == "valid_not_promoted")
            .unwrap();
        assert_eq!(dave["diff"], "diffs/aiken-lms/dave-tidy.patch");
        let p = c["patches"].as_array().unwrap();
        let ids: Vec<&str> = p.iter().map(|p| p["id"].as_str().unwrap()).collect();
        assert_eq!(ids[0], "alice-prefix-once");
        let mallory = p.iter().find(|p| p["id"] == "mallory-xss").unwrap();
        // Its hostile builds_on is no id here, so nothing lists it as a child.
        assert_eq!(mallory["builds_on"], "javascript:alert(1)//../../index");
        assert!(p.iter().all(|q| !q["built_on_by"]
            .as_array()
            .unwrap()
            .contains(&json!("mallory-xss"))));
        assert!(mallory["summary"].as_str().unwrap().chars().count() <= MAX_FIELD + 1);
        // In-place: the record has no submission.
        let dir = crate::pipeline::tests::repo();
        let root = dir.join("challenges");
        crate::pipeline::tests::record_baseline(&root);
        let (c, _) = build(&root, "toy");
        assert!(c["record"].get("submission").is_none());
    }

    #[test]
    fn hostile_submission_ids_never_reach_a_path() {
        let dir = crate::patchgate::tests::patch_repo();
        let root = dir.join("challenges");
        let sha = crate::pipeline::patch_blob_id(&root, "toy", "alice-first").unwrap();
        let out = crate::paths::scratch("hostile-ids-site");
        for bad in [
            json!("../../evil"),
            json!("a/b"),
            json!(".."),
            json!(""),
            json!("x".repeat(300)),
            json!(42),
            json!({"a": 1}),
        ] {
            append(
                &root,
                "toy",
                &json!({"stage": "pr", "status": "rejected", "submission": bad, "patch_sha": sha}),
            );
            let (c, patches) = build(&root, "toy");
            assert!(c["attempts"][0]["diff"].is_null(), "{bad}");
            assert!(patches.is_empty(), "{bad}: {patches:?}");
            assert!(c["patches"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| p["id"] != bad));
        }
        crate::pages::write(&root, &out, &["toy".to_string()], "t", "https://x").unwrap();
        assert!(!out.join("evil.patch").exists() && !dir.join("evil.patch").exists());
        assert!(!out.join("diffs").exists(), "no diff is published at all");
    }

    /// Ruling S21: a patch that never landed is never re-hosted from the object store, and
    /// nothing in the written site names a diff for it; its summary is still published.
    #[test]
    fn a_blob_in_the_object_store_is_never_published() {
        let dir = crate::patchgate::tests::patch_repo();
        let root = dir.join("challenges");
        // A valid patch for `zed-never`, written to the object store as a fetched PR head
        // would leave it, but never landed under submissions/.
        let stray = dir.join("stray.patch");
        std::fs::write(&stray, crate::patchgate::tests::P40).unwrap();
        let sha = crate::pipeline::git_str(&dir, &["hash-object", "-w", "--", "stray.patch"])
            .unwrap()
            .trim()
            .to_string();
        std::fs::remove_file(&stray).unwrap();
        assert!(crate::patch::split(crate::patchgate::tests::P40).is_ok());
        append(
            &root,
            "toy",
            &json!({"stage": "pr", "status": "valid_claim_better", "submission": "zed-never",
                    "summary": "a never landed summary", "by": "zed", "value": 1.0,
                    "at": "2026-12-04T10:00:00Z", "patch_sha": sha}),
        );
        let (c, patches) = build(&root, "toy");
        assert!(c["attempts"][0]["diff"].is_null() && patches.is_empty());
        let out = crate::paths::scratch("never-landed-site");
        // The whole build: feeds, challenges.json, briefs and pages.
        crate::feed::build(&root, &out, "https://x", "2026-12-05T00:00:00Z").unwrap();
        fn walk(d: &Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                if e.file_type().unwrap().is_dir() {
                    walk(&e.path(), out);
                } else {
                    out.push(e.path());
                }
            }
        }
        let mut files = Vec::new();
        walk(&out, &mut files);
        assert!(files.iter().any(|f| f.ends_with("feeds/toy.json")));
        for f in &files {
            assert!(!f.ends_with("zed-never.patch"), "{}", f.display());
            let t = String::from_utf8_lossy(&std::fs::read(f).unwrap()).into_owned();
            assert!(!t.contains("zed-never.patch"), "{}", f.display());
        }
        let data = std::fs::read_to_string(out.join("challenges.json")).unwrap();
        assert!(data.contains("a never landed summary"));
    }

    #[test]
    fn the_write_layer_refuses_paths_outside_diffs() {
        // `out` sits two levels inside a fresh directory, so an escape of one or two
        // levels would land in `top` and be seen.
        let top = crate::paths::scratch("diff-paths");
        let out = top.join("a/out");
        std::fs::create_dir_all(&out).unwrap();
        let bad = [
            "../x.patch",
            "/tmp/abs.patch",
            "diffs//x.patch",
            "diffs/t\\x.patch",
            "diffs/../x.patch",
            "diffs/t/../../x.patch",
            "diffs/t/./x.patch",
            "other/x.patch",
            "diffs",
            "diffs/",
            "",
        ];
        let mut patches: Vec<(String, String)> = bad
            .iter()
            .map(|p| (p.to_string(), "bad\n".to_string()))
            .collect();
        patches.push(("diffs/t/ok.patch".into(), "ok\n".into()));
        crate::pages::write_diffs(&out, &patches).unwrap();
        for p in bad {
            assert!(!crate::pages::diff_path_ok(p), "{p}");
        }
        assert_eq!(
            std::fs::read_to_string(out.join("diffs/t/ok.patch")).unwrap(),
            "ok\n"
        );
        let mut written = Vec::new();
        fn walk(d: &Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                if e.file_type().unwrap().is_dir() {
                    walk(&e.path(), out);
                } else {
                    out.push(e.path());
                }
            }
        }
        walk(&top, &mut written);
        assert_eq!(written, [out.join("diffs/t/ok.patch")]);
        assert!(!Path::new("/tmp/abs.patch").exists());
    }

    #[test]
    fn an_in_place_commit_never_becomes_a_git_option() {
        let dir = crate::pipeline::tests::repo();
        let root = dir.join("challenges");
        crate::pipeline::tests::record_baseline(&root);
        let target = crate::paths::scratch("injected");
        for commit in [
            format!("--output={}", target.display()),
            "-h".to_string(),
            "A".repeat(40),
            format!("-{}", "a".repeat(39)),
        ] {
            for stage in ["promotion", "pr"] {
                append(
                    &root,
                    "toy",
                    &json!({"stage": stage, "status": "promoted", "commit": commit, "value": 1.0}),
                );
                let (c, patches) = build(&root, "toy");
                assert!(
                    c["attempts"][0]["diff"].is_null() && patches.is_empty(),
                    "{commit}"
                );
            }
        }
        assert!(!target.exists());
    }

    fn threat(name: &str, text: &[u8]) -> Value {
        let dir = crate::paths::scratch(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("THREAT_MODEL.md"), text).unwrap();
        threat_model(&dir)
    }

    #[test]
    fn the_threat_model_is_plain_text_sections() {
        let dir = crate::paths::scratch("threat-none");
        assert_eq!(threat_model(&dir), json!([])); // no directory, no file
        std::fs::create_dir_all(dir.join("THREAT_MODEL.md")).unwrap();
        assert_eq!(threat_model(&dir), json!([])); // a directory is not a file
        let t = threat(
            "threat-shape",
            "# Threat model\n\nIntro.\n\n## 1. Scope **now**\n\n- a [link](https://x) **b** `c` mail me@x.io\n  continued\nand lazily\n- \u{202E}second\n\n- third\n\n```\n## 2. Not a heading\n- not an item\n```\n\n## Prose only\n\nNo bullets here.\n\n# Appendix\n\n- orphan\n\n## 12. Last\n- * not emphasis\n### Sub\n- kept\n".as_bytes(),
        );
        assert_eq!(
            t,
            json!([
                {"title": "Scope now", "items": ["a link b c mail [email] continued and lazily", "second", "third"]},
                {"title": "Last", "items": ["* not emphasis", "kept"]}
            ])
        );
        // Bounded: 8 sections of 8 items, 600 characters an item.
        let mut big = String::new();
        // Under the 64 KiB read cap: 10 sections of 10 items of 620 characters.
        for i in 0..10 {
            big += &format!("## S{i}\n");
            for j in 0..10 {
                big += &format!("- item {j} {}\n", "x".repeat(610));
            }
        }
        assert!(big.len() < MAX_THREAT_FILE as usize);
        let t = threat("threat-big", big.as_bytes());
        let secs = t.as_array().unwrap();
        assert_eq!(secs.len(), 8);
        assert!(secs
            .iter()
            .all(|s| s["items"].as_array().unwrap().len() == 8));
        assert_eq!(
            secs[0]["items"][0].as_str().unwrap().chars().count(),
            MAX_THREAT_ITEM + 1
        );
    }

    #[test]
    fn any_threat_model_parses_without_panicking() {
        let mut inputs: Vec<Vec<u8>> = [
            "",
            "#",
            "##",
            "## ",
            "## . ",
            "## 1.",
            "## 1. ",
            "-",
            "- ",
            "## a\n-",
            "## a\n- [",
            "## a\n- [](",
            "## a\n- ](",
            "## a\n- [x](y",
            "## a\n- @",
            "## a\n- a@.",
            "## a\n- @b.c",
            "## a\n- a@b.",
            "```",
            "## a\n```\n- x",
            "\r\n## a\r\n- b\r\n",
            "## é\u{202E}\n- ü\u{200B}",
        ]
        .iter()
        .map(|s| s.as_bytes().to_vec())
        .collect();
        inputs.push(vec![
            0xff, 0xfe, b'#', b'#', b' ', 0xc3, b'\n', b'-', b' ', 0xe2, 0x80,
        ]);
        inputs.push(b"## a\n- ".iter().copied().chain([b'x'; 200_000]).collect());
        for (i, text) in inputs.iter().enumerate() {
            let t = threat(&format!("threat-any-{i}"), text);
            for s in t.as_array().unwrap() {
                assert!(s["title"].is_string() && !s["items"].as_array().unwrap().is_empty());
            }
        }
        // `\r\n` lines and invisible characters.
        assert_eq!(
            threat("threat-crlf", b"## a\r\n- b\r\n"),
            json!([{"title": "a", "items": ["b"]}])
        );
        assert_eq!(
            threat("threat-bidi", "## é\u{202E}\n- ü\u{200B}".as_bytes()),
            json!([{"title": "é", "items": ["ü"]}])
        );
    }

    #[test]
    fn activity_is_newest_first_and_re_checked() {
        let row = |at: &str, id: Value, by: &str| {
            json!({"at": at, "stage": "pr", "status": "valid_not_promoted", "submission": id, "by": by,
                   "value": 1.5, "page": "p/s/x.html", "summary": "never copied"})
        };
        let a = json!({"slug": "a", "page": "a/index.html", "attempts": [
            row("2026-01-02", json!("al-two"), "al"),
            row("2026-01-02", json!("al-one"), "al"),
            {"at": "2026-01-09", "stage": "baseline", "status": "baseline", "by": "baseline"},
        ]});
        let b = json!({"slug": "b", "page": null, "attempts": [
            row("2026-01-03", json!("../x"), "bo\u{202E}b"),
            row("2026-01-02", json!(7), "bob"),
        ]});
        let research = json!({"slug": "r", "attempts": {"accepted": 3}});
        let odd = json!({"attempts": [row("2026-01-09", json!("zz-z"), "z")]}); // no slug
        let act = activity(&[a, b, research, odd, json!(null)], 10);
        let ids: Vec<(&str, Option<&str>)> = act
            .iter()
            .map(|r| (r["slug"].as_str().unwrap(), r["submission"].as_str()))
            .collect();
        // Ties on `at`: the later results entry (earlier in `attempts`) first; then challenge order.
        assert_eq!(
            ids,
            [
                ("b", None),
                ("a", Some("al-two")),
                ("a", Some("al-one")),
                ("b", None)
            ]
        );
        assert_eq!(act[0]["by"], "bob");
        // A row names no page: submissions have none.
        assert!(act
            .iter()
            .all(|r| r.get("page").is_none() && r.get("summary").is_none()));
        // A commit is copied only when it is a full lower-case object id.
        let commit = "c".repeat(40);
        let rows = |c: Value| {
            let a = json!({"slug": "ip", "attempts": [
                {"at": "2026-01-01", "stage": "promotion", "status": "promoted", "commit": c}]});
            activity(&[a], 1)
        };
        assert_eq!(rows(json!(commit))[0]["commit"], commit);
        for bad in [
            json!("C".repeat(40)),
            json!("HEAD"),
            json!("--output=x"),
            json!(7),
        ] {
            assert!(rows(bad.clone())[0].get("commit").is_none(), "{bad}");
        }
        assert_eq!(activity(&[], 15), Vec::<Value>::new());
        assert_eq!(act.len(), 4);
        assert_eq!(activity(&act, 1).len(), 0); // rows are not challenges
                                                // Times with offsets sort as times, not as text; text that is no time goes last.
        let c = json!({"slug": "c", "page": "c/index.html", "attempts": [
            row("2026-12-04T13:00:00+01:00", json!("c-offset"), "c"),
            row("2026-12-04T12:30:00Z", json!("c-utc"), "c"),
            row("t0", json!("c-text"), "c"),
        ]});
        let ids: Vec<Value> = activity(&[c], 5)
            .iter()
            .map(|r| r["submission"].clone())
            .collect();
        assert_eq!(ids, [json!("c-utc"), json!("c-offset"), json!("c-text")]);
    }

    /// One row per submission, its newest attempt: a pull request's claim and the record on
    /// main that followed it are one row; refused pull requests and failed runs are not shown.
    #[test]
    fn activity_shows_each_submission_once_and_no_refusals() {
        let e = |at: &str, stage: &str, status: &str, id: &str, v: Value| json!({"at": at, "stage": stage, "status": status, "submission": id, "by": "r", "value": v});
        // As aiken-lms's results read, newest first.
        let c = json!({"slug": "lms", "attempts": [
            e("2026-12-05T14:09:52Z", "pr", "rejected", "r-live-l7", Value::Null),
            e("2026-12-05T14:04:54Z", "pr", "rejected", "r-live-l4", Value::Null),
            e("2026-12-05T13:00:00Z", "pr", "infra_failed", "r-flaky", Value::Null),
            e("2026-12-05T12:00:00Z", "pr", "valid_claim_better", "r-waiting", json!(3.6)),
            e("2026-12-05T11:31:02Z", "promotion", "promoted", "r-unrolled", json!(3.4817)),
            e("2026-12-05T11:28:35Z", "pr", "valid_claim_better", "r-unrolled", json!(3.4834)),
            e("2026-12-05T11:18:10Z", "baseline", "baseline", "baseline", json!(1.0)),
        ]});
        let rows: Vec<(String, String)> = activity(&[c], 15)
            .iter()
            .map(|r| {
                (
                    r["submission"].as_str().unwrap().to_string(),
                    r["status"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("r-waiting".to_string(), "valid_claim_better".to_string()),
                ("r-unrolled".to_string(), "promoted".to_string()),
            ]
        );
    }

    #[test]
    fn cost_is_baseline_over_record_score() {
        let c = aiken();
        assert_eq!(c["record"]["value"], 3.4817);
        let cost = &c["cost"];
        assert_eq!(
            (&cost["unit"], &cost["per"], &cost["was"]),
            (
                &json!("lovelace"),
                &json!("signature check"),
                &json!(643118.0)
            )
        );
        let now = cost["now"].as_f64().unwrap();
        assert_eq!(now.round(), 184714.0);
        assert_eq!(cost_of(&c), Some((now, 643118.0)));
        assert_eq!(ada(184714.0), "0.185 ₳");
        assert_eq!(ada(643118.0), "0.643 ₳");
        assert_eq!(ada(now), "0.185 ₳");
        // Small costs keep three significant figures, never `0.000 ₳`.
        assert_eq!(ada(499.0), "0.000499 ₳");
        assert_eq!(ada(500.0), "0.001 ₳");
        assert_eq!(ada(123.0), "0.000123 ₳");
        assert_eq!(ada(12.0), "0.0000120 ₳");
        assert_eq!(ada(1.0), "0.00000100 ₳");
        assert_eq!(ada(0.4), "< 0.000001 ₳");
        assert_eq!(ada(99.996), "0.000100 ₳");
        assert_eq!(ada(499.9999), "0.000500 ₳");
        assert_eq!(
            display_name(&json!({"slug": "s", "display": {"name": " "}})),
            "s"
        );
        assert_eq!(
            display_name(&json!({"slug": "s", "display": {"name": "N"}})),
            "N"
        );
        // Only lovelace reads as ada.
        let mut other = c.clone();
        other["cost"]["unit"] = json!("cycles");
        assert_eq!(ada_cost(&other), None);
        assert_eq!(ada_cost(&c), cost_of(&c));
        // No [cost]: null, and no cost to show.
        assert_eq!(cost_of(&json!({"cost": null})), None);
        assert_eq!(cost_of(&json!({})), None);
    }

    /// Review Focus 4: a challenge with only its baseline costs what it started at; a record
    /// that is not a finite score above 0 gives no "now", never `inf`.
    #[test]
    fn cost_without_a_record_is_the_baseline() {
        let dir = crate::pipeline::tests::repo();
        let root = dir.join("challenges");
        crate::pipeline::tests::record_baseline(&root);
        std::fs::write(
            root.join("toy").join(crate::context::FILE),
            "one_line = \"x\"\nstakes = \"y\"\n[cost]\nbaseline = 500000\nunit = \"lovelace\"\nper = \"call\"\n",
        )
        .unwrap();
        let (c, _) = build(&root, "toy");
        assert!(c["record"].is_null());
        assert_eq!(c["cost"]["was"], 500000.0);
        assert_eq!(c["cost"]["now"], c["cost"]["was"]);
        assert_eq!(cost_of(&c), Some((500000.0, 500000.0)));
        let ctx = json!({"cost": {"baseline": 10.0, "unit": "lovelace", "per": "x"}});
        for bad in [
            json!({"value": 0.0}),
            json!({"value": -1.0}),
            json!({"value": null}),
        ] {
            let cost = cost(&ctx, Some(&bad));
            assert!(cost["now"].is_null(), "{bad}");
            assert_eq!(cost_of(&json!({ "cost": cost })), None, "{bad}");
        }
        assert_eq!(cost(&ctx, None)["now"], 10.0);
        assert!(cost(&json!({}), None).is_null());
        assert!(cost(&Value::Null, None).is_null());
    }

    #[test]
    fn budget_uses_the_mean_of_record_and_baseline_runs() {
        let ctx = json!({"budget": [
            {"key": "cpu", "label": "Compute", "limit": 100.0},
            {"key": "mem", "label": "Memory", "limit": 50.0},
        ]});
        let run = |cpu: Value| json!({"value": 1.0, "metrics": {"cpu": cpu, "mem": 4}});
        let base = json!({"runs": [run(json!(10)), run(json!(20))]});
        let rec = json!({"runs": [run(json!(3)), run(json!(4)), run(json!("x"))]});
        let b = budget(&ctx, Some(&base), Some(&rec));
        assert_eq!(
            b,
            json!([
                {"key": "cpu", "label": "Compute", "limit": 100.0, "started": 15.0, "now": 3.5},
                {"key": "mem", "label": "Memory", "limit": 50.0, "started": 4.0, "now": 4.0},
            ])
        );
        // A metric the runs lack, or no entry at all: null.
        let b = budget(
            &ctx,
            None,
            Some(&json!({"runs": [{"metrics": {"mem": 1}}]})),
        );
        assert_eq!(
            (&b[0]["started"], &b[0]["now"]),
            (&Value::Null, &Value::Null)
        );
        assert_eq!(b[1]["now"], 1.0);
        assert_eq!(budget(&json!({}), Some(&base), Some(&rec)), json!([]));
        // The fixture: three rows, from the baseline's runs to the record's.
        let c = aiken();
        let b = c["budget"].as_array().unwrap();
        let keys: Vec<&str> = b.iter().map(|r| r["key"].as_str().unwrap()).collect();
        assert_eq!(keys, ["cpu_max", "mem_max", "script_bytes"]);
        assert_eq!(b[0]["label"], "Compute");
        assert_eq!(b[0]["limit"], 1e10);
        assert_eq!(b[0]["started"], 3879000000.0);
        assert_eq!(b[0]["now"], (3879000000.0_f64 / 3.4817).round());
        assert_eq!(b[2]["started"], 1852.0);
        assert_eq!(b[2]["now"], 1492.0);
    }

    #[test]
    fn display_fields_and_their_fallbacks() {
        let c = aiken();
        let d = &c["display"];
        assert_eq!(d["name"], "LMS");
        assert_eq!(d["title"], "LMS signatures in Plutus V3");
        assert_eq!(
            d["headline"],
            "Make quantum-safe signatures affordable on Cardano."
        );
        assert_eq!(d["params"], "RFC 8554 · SHA-256 · H10 · W4");
        assert_eq!(d["plain"].as_array().unwrap().len(), 3);
        assert_eq!(d["rules"].as_array().unwrap().len(), 5);
        assert_eq!(d["diagram_title"], "lms-key.txt");
        assert!(d["diagram"].as_str().unwrap().contains("public key (root)"));
        assert!(d["diagram_caption"]
            .as_str()
            .unwrap()
            .starts_with("How an LMS key works"));
        assert!(d.get("agent_prompt").is_none() && d.get("cost").is_none());
        assert_eq!(c["patch_mode"], true);
        // Without display fields: the slug, today's title and the one-liner.
        let ctx = json!({"one_line": "Do x.", "name": "", "plain": [], "headline": ""});
        assert_eq!(
            display(&ctx, "toy", "Toy title"),
            json!({"name": "toy", "title": "Toy title", "headline": "Do x."})
        );
        assert_eq!(
            display(&Value::Null, "toy", "toy"),
            json!({"name": "toy", "title": "toy"})
        );
        let dir = crate::pipeline::tests::repo();
        let root = dir.join("challenges");
        crate::pipeline::tests::record_baseline(&root);
        let (c, _) = build(&root, "toy");
        assert_eq!(c["patch_mode"], false);
        assert_eq!(c["display"]["name"], "toy");
        assert!(c["cost"].is_null());
        assert_eq!(c["budget"], json!([]));
    }

    #[test]
    fn attempts_carry_no_page_field() {
        let c = aiken();
        for k in ["attempts", "patches"] {
            for r in c[k].as_array().unwrap() {
                assert!(r.get("page").is_none(), "{k}: {r}");
            }
        }
        let dir = crate::pipeline::tests::repo();
        let root = dir.join("challenges");
        crate::pipeline::tests::record_baseline(&root);
        let (c, _) = build(&root, "toy");
        assert!(c["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a.get("page").is_none()));
    }

    #[test]
    fn upcoming_leaves_out_what_is_listed() {
        let cfg = super::super::config::parse(crate::pages::fixture::FIXTURE_SITE_TOML).unwrap();
        let u = upcoming(&cfg, &["plutus-slh-dsa", "aiken-lms"]);
        assert_eq!(u.len(), 1);
        assert_eq!(u[0]["slug"], "zkposp-guest-cycles");
        assert_eq!(u[0]["when"], "Later");
        assert!(u[0]["link"].is_null());
        assert_eq!(upcoming(&cfg, &[]).len(), 2);
    }
}
