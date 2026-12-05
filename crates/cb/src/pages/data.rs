//! The JSON the pages render beyond what the page script already had: the
//! public part of each attempt's runs, one object per patch submission with
//! its verdict, value and lineage, and the page of each attempt.
//!
//! Everything here comes from `results.jsonl`, which a stranger's submission
//! or run wrote: every field is treated as JSON of any type and any size.
//! Only allowlisted keys and shapes are copied, strings are clipped and have
//! invisible characters stripped, and nothing panics.

use super::{clip, MAX_PATCH};
use crate::patch::{is_id, strip_invisible};
use serde_json::{json, Map, Value};
use std::path::Path;

/// The most runs of one entry that are published (a real entry has one or two).
const MAX_RUNS: usize = 8;
/// The most metrics of one run that are published.
const MAX_METRICS: usize = 40;
/// Longest host string published, in characters.
const MAX_HOST: usize = 120;
/// Longest header field (`by`, `model`, `harness`, `summary`, `builds_on`) of a patch object.
const MAX_FIELD: usize = 200;
/// Longest timestamp of a patch object.
const MAX_AT: usize = 64;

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
/// a page, a `patches` item, the record holder): it passes `patch::is_id` and is not
/// `baseline`, the lineage root.
pub(crate) fn submission_id(v: &Value) -> Option<&str> {
    v.as_str().filter(|id| is_id(id) && *id != "baseline")
}

/// Patch mode: one object per submission id, in order of first appearance.
pub(crate) fn patches(
    slug: &str,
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
                "page": attempt_page(slug, true, &json!({"submission": id})),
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

/// The page of an attempt: "<slug>/s/<id>.html" (patch mode, id passes patch::is_id) or "<slug>/s/<commit>.html" (in-place, 40 lower-hex); else None.
/// The baseline entry has none.
pub(crate) fn attempt_page(slug: &str, patch_mode: bool, attempt: &Value) -> Option<String> {
    if attempt["stage"] == "baseline" || attempt["status"] == "baseline" {
        return None;
    }
    let key = if patch_mode {
        submission_id(&attempt["submission"])?
    } else {
        attempt["commit"].as_str().filter(|c| is_commit(c))?
    };
    Some(format!("{slug}/s/{key}.html"))
}

/// Exactly 40 lower-case hex characters: a full git object id.
pub(crate) fn is_commit(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `git -C <repo> cat-file <args>`'s stdout, or None if git fails. Arguments go as argv.
fn cat_file(repo: &Path, args: &[&str]) -> Option<Vec<u8>> {
    // A relative root's parent is empty: git's `-C ""` leaves the directory as it is.
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .arg("cat-file")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

/// Patch mode: the text of the patch whose git blob id an entry recorded (`patch_sha`), read
/// from the repository's object store, for a patch no longer in the working tree (a rejected
/// patch is deleted from main). Only a patch file is published: None for anything but 40
/// lower-hex, a missing or non-blob object, a directory that is not a repository, a blob
/// over `MAX_PATCH` bytes (its size is asked first, so it is never read), text that is not
/// UTF-8, or text that `patch::split` refuses.
pub(crate) fn blob_patch(repo: &Path, sha: &str) -> Option<String> {
    if !is_commit(sha) {
        return None;
    }
    let size = cat_file(repo, &["-t", sha])
        .filter(|t| t == b"blob\n")
        .and_then(|_| cat_file(repo, &["-s", sha]))?;
    let size: usize = std::str::from_utf8(&size).ok()?.trim().parse().ok()?;
    if size > MAX_PATCH {
        return None;
    }
    let text = String::from_utf8(cat_file(repo, &["blob", sha])?).ok()?;
    crate::patch::split(&text).is_ok().then_some(text)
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
            ("alice-unrolled", "record"),
            ("erin-kc-appends", "rejected"),
            ("mallory-xss", "valid"),
            ("frank-w-batch", "deciding"),
        ] {
            assert_eq!(by_id(id)["verdict"], v, "{id}");
        }
        assert_eq!(c["patches"].as_array().unwrap().len(), 8);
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
        assert_eq!(
            by_id("alice-unrolled")["page"],
            "aiken-lms/s/alice-unrolled.html"
        );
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
        assert_eq!(run["paired_ratio"], 1.0);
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
    fn attempt_pages_only_for_safe_keys() {
        let commit = "a".repeat(40);
        assert_eq!(
            attempt_page("t", true, &json!({"submission": "bob-x"})).as_deref(),
            Some("t/s/bob-x.html")
        );
        assert_eq!(
            attempt_page("t", true, &json!({"submission": "../x"})),
            None
        );
        assert_eq!(
            attempt_page("t", false, &json!({"commit": commit})),
            Some(format!("t/s/{commit}.html"))
        );
        assert_eq!(attempt_page("t", false, &json!({"commit": "HEAD"})), None);
        // The baseline has no page.
        assert_eq!(
            attempt_page("t", true, &json!({"submission": "baseline"})),
            None
        );
    }

    #[test]
    fn in_place_attempts_gain_runs_and_pages_but_no_patches() {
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

    #[test]
    fn a_patch_deleted_from_the_tree_is_published_from_its_blob() {
        use crate::pipeline::tests::sh;
        let dir = crate::patchgate::tests::patch_repo(); // alice-first.patch landed on main
        let root = dir.join("challenges");
        let file = root.join("toy/submissions/alice-first.patch");
        let text = std::fs::read_to_string(&file).unwrap();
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
        let row = &c["attempts"][0];
        assert_eq!(row["diff"], "diffs/toy/alice-first.patch");
        assert_eq!(
            patches,
            vec![("diffs/toy/alice-first.patch".to_string(), text.clone())]
        );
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
                &json!("diffs/toy/alice-first.patch")
            )
        );
        // The blob directly, and ids that are not one.
        assert_eq!(blob_patch(&dir, &sha).as_deref(), Some(text.as_str()));
        let tree = crate::pipeline::git_str(&dir, &["rev-parse", "HEAD^{tree}"]).unwrap();
        for bad in [
            sha.to_uppercase(),
            sha[..39].to_string(),
            format!("{sha}0"),
            format!("-{}", &sha[1..]),
            "HEAD".into(),
            "0".repeat(40),
            tree.trim().to_string(), // a tree, not a blob
        ] {
            assert_eq!(blob_patch(&dir, &bad), None, "{bad}");
        }
        // A directory that is not a git repository has no blobs.
        assert_eq!(blob_patch(&crate::pages::fixture::pq_repo(), &sha), None);
    }

    #[test]
    fn a_bad_patch_sha_yields_no_diff() {
        let dir = crate::patchgate::tests::patch_repo();
        let root = dir.join("challenges");
        let sha = crate::pipeline::patch_blob_id(&root, "toy", "alice-first").unwrap();
        std::fs::remove_file(root.join("toy/submissions/alice-first.patch")).unwrap();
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
            assert!(c["attempts"][0]["diff"].is_null() && patches.is_empty());
        }
        // The fixture's directory is no repository: an entry's real-looking blob id gives nothing.
        let repo = crate::pages::fixture::pq_repo();
        let root = repo.join("challenges");
        append(
            &root,
            "aiken-lms",
            &json!({"stage": "pr", "status": "rejected", "submission": "erin-kc-appends", "patch_sha": sha}),
        );
        let (c, _) = build(&root, "aiken-lms");
        assert!(c["attempts"][0]["diff"].is_null());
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
        let p = patches("toy", &attempts, &|_| false, Some("eve-x"));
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
        assert_eq!(p["page"], "toy/s/eve-x.html");
        assert!(patches("toy", &[], &|_| true, None).is_empty());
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
    fn the_record_names_its_submission_and_attempts_their_pages() {
        let c = aiken();
        assert_eq!(c["record"]["submission"], "alice-unrolled");
        assert_eq!(c["record"]["by"], "alice");
        let attempts = c["attempts"].as_array().unwrap();
        let base = attempts.iter().find(|a| a["stage"] == "baseline").unwrap();
        assert!(base["page"].is_null() && base["runs"].as_array().unwrap().len() == 2);
        assert!(base["diff"].is_null());
        let mallory = attempts
            .iter()
            .find(|a| a["submission"] == "mallory-xss")
            .unwrap();
        assert_eq!(mallory["page"], "aiken-lms/s/mallory-xss.html");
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
        assert!(c["attempts"][0]["page"].is_null()); // the baseline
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
            assert!(c["attempts"][0]["page"].is_null(), "{bad}");
            assert!(patches.is_empty(), "{bad}: {patches:?}");
            assert!(c["patches"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| p["id"] != bad));
        }
        crate::pages::write(&root, &out, &["toy".to_string()], "t").unwrap();
        assert!(!out.join("evil.patch").exists() && !dir.join("evil.patch").exists());
        assert!(!out.join("diffs").exists(), "no diff is published at all");
    }

    #[test]
    fn a_blob_that_is_not_a_patch_is_not_published() {
        use crate::pipeline::tests::sh;
        let dir = crate::patchgate::tests::patch_repo();
        let root = dir.join("challenges");
        let blob = |name: &str, text: &str| {
            std::fs::write(dir.join(name), text).unwrap();
            sh(&dir, &format!("git add {name} && git commit -qm {name}"));
            crate::pipeline::git_str(&dir, &["hash-object", "--", name])
                .unwrap()
                .trim()
                .to_string()
        };
        let not_a_patch = blob("notes.txt", "just some text\n");
        let p40 = crate::patchgate::tests::P40;
        let notes = "n".repeat(super::super::MAX_PATCH);
        let too_big = blob("big.patch", &p40.replacen("notes here", &notes, 1));
        assert!(
            crate::patch::split(&std::fs::read_to_string(dir.join("big.patch")).unwrap()).is_ok()
        );
        let a_patch = blob("ok.patch", p40);
        for sha in [&not_a_patch, &too_big] {
            assert_eq!(blob_patch(&dir, sha), None, "{sha}");
            append(
                &root,
                "toy",
                &json!({"stage": "pr", "status": "rejected", "submission": "bob-gone", "patch_sha": sha}),
            );
            let (c, patches) = build(&root, "toy");
            assert!(
                c["attempts"][0]["diff"].is_null() && patches.is_empty(),
                "{sha}"
            );
        }
        assert_eq!(blob_patch(&dir, &a_patch).as_deref(), Some(p40));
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
                assert!(c["attempts"][0]["page"].is_null(), "{commit}");
            }
        }
        assert!(!target.exists());
    }
}
