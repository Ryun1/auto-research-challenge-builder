//! `cb feed` (PLAN.md §5): per-challenge JSON the toolkit reads natively,
//! plus the public status site (`pages`): a hub, a page per challenge and per
//! submission, agent briefs and diffs, described in `docs/site.md`.
//!
//! The feed carries the toolkit `Snapshot` fields (auto-research-toolkit
//! src/autoresearch/challenge.py) so its `builder` source is a field mapping,
//! not scraping. `feed_schema_version` is owned here; the toolkit pins the
//! versions it accepts. Candidate evaluations (`candidates/`) never enter a
//! feed: only challenge results do.

use crate::challenge::{Decision, Spec};
use crate::pipeline::{current_record, read_results};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

pub const FEED_SCHEMA_VERSION: u32 = 1;
/// What a board value means: it survived two agreeing sandboxed runs on main.
pub const TRUTH_LABEL: &str = "promoted: two agreeing sandboxed runs on main, fresh seeds";
/// [`TRUTH_LABEL`] with `decision = "pooled"`; the board may hold earlier, unpooled promotions.
const TRUTH_LABEL_POOLED: &str =
    "promoted: two agreeing sandboxed runs on main, or the mean of 2 to 8, fresh seeds";

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Patch mode: adds to a board `row` the submission id and, when the entry has them, its
/// summary, Builds-on and PR, text cleaned as the site cleans it.
fn submission_fields(entry: &Value, row: &mut Value) {
    for k in ["submission", "summary", "builds_on"] {
        if let Some(s) = entry[k].as_str() {
            row[k] = crate::patch::strip_invisible(s).into();
        }
    }
    if entry["pr"].is_number() {
        row["pr"] = entry["pr"].clone();
    }
}

/// The feed for one challenge. `url` is where this feed is published.
pub fn feed(root: &Path, slug: &str, url: &str, generated_at: &str) -> Result<Value, String> {
    if crate::challenge::challenge_type(&root.join(slug))? == "research" {
        return crate::research::feed::feed(root, slug, url, generated_at);
    }
    let spec = Spec::load(&root.join(slug))?;
    let results = read_results(root, slug)?;
    let maximise = spec.challenge.direction == "maximise";
    let baseline = results
        .iter()
        .find(|r| r["status"] == "baseline")
        .and_then(|r| r["value"].as_f64());
    // Board: every promoted attempt, best first. Each promotion beat the one
    // before, so this is also the record history.
    let mut promoted: Vec<&Value> = results
        .iter()
        .filter(|r| r["status"] == "promoted")
        .collect();
    promoted.sort_by(|a, b| {
        let (x, y) = (
            a["value"].as_f64().unwrap_or(f64::NAN),
            b["value"].as_f64().unwrap_or(f64::NAN),
        );
        let o = x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal);
        if maximise {
            o.reverse()
        } else {
            o
        }
    });
    let board: Vec<Value> = promoted
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let v = r["value"].as_f64();
            let delta = v.zip(baseline).map(|(v, b)| v - b);
            let pct = delta.zip(baseline).filter(|(_, b)| *b != 0.0).map(|(d, b)| (d / b * 10_000.0).round() / 100.0);
            let mut row = json!({"rank": i + 1, "solver": str_of(&r["by"]), "model": str_of(&r["model"]), "value": v,
                   "delta": delta, "delta_pct": pct, "at": str_of(&r["at"]), "commit": str_of(&r["commit"])});
            if spec.patch_mode().is_some() {
                submission_fields(r, &mut row);
            }
            row
        })
        .collect();
    let record = current_record(&results).map(|r| {
        json!({"value": r["value"].as_f64(), "unit": spec.objective.expr, "by": str_of(&r["by"]), "at": str_of(&r["at"])})
    });
    let mut by_status: BTreeMap<String, u64> = BTreeMap::new();
    for r in results.iter().filter(|r| r["status"] != "baseline") {
        *by_status
            .entry(format!("{}:{}", str_of(&r["stage"]), str_of(&r["status"])))
            .or_default() += 1;
    }
    let host_policy = current_record(&results)
        .and_then(|r| r["runs"].get(0))
        .map(|run| run["host_policy"].clone())
        .filter(|h| !h.is_null());
    // Repo-relative globs, in the shape the toolkit's `check()` compares
    // against a domain's [policy]: the editable surface, and every judge
    // path beside it.
    let prefix = format!(
        "{}/{slug}",
        root.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("challenges")
    );
    let editable: Vec<String> = spec
        .editable()
        .iter()
        .map(|e| e.trim_end_matches('/').to_string())
        .collect();
    // Patch mode: a submission is one file under submissions/; its editable
    // paths are inside baseline/, which only a patch changes.
    let patch_mode = spec.patch_mode();
    let allowed: Vec<String> = match patch_mode {
        Some(_) => vec![format!("{prefix}/submissions/*.patch")],
        None => editable
            .iter()
            .map(|e| format!("{prefix}/{e}/**"))
            .collect(),
    };
    let mut forbidden = Vec::new();
    let mut judge = |dir: &str| {
        for e in std::fs::read_dir(root.join(slug).join(dir))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = if dir.is_empty() {
                name.clone()
            } else {
                format!("{dir}/{name}")
            };
            if patch_mode.is_some() && rel == "submissions" {
                continue;
            }
            if editable.contains(&rel) || name == "target" || name == "results.jsonl" {
                continue;
            }
            // A directory holding an editable path is judge except that path.
            if editable.iter().any(|ed| ed.starts_with(&format!("{rel}/"))) {
                continue;
            }
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            forbidden.push(if is_dir {
                format!("{prefix}/{rel}/**")
            } else {
                format!("{prefix}/{rel}")
            });
        }
    };
    judge("");
    for ed in editable.iter().filter(|_| patch_mode.is_none()) {
        if let Some((parent, _)) = ed.rsplit_once('/') {
            judge(parent);
        }
    }
    forbidden.sort();
    forbidden.push(".github/**".into());
    let bips = spec.objective.min_improvement_bips;
    let statistic = statistic(&spec);
    let pooled = spec.objective.decision == Decision::Pooled;
    let mut feed = json!({
        "feed_schema_version": FEED_SCHEMA_VERSION,
        "source": "builder",
        "challenge": slug,
        "url": url,
        "benchmark": slug,
        "generated_at": generated_at,
        "fetched_at": generated_at,
        "truth_label": if pooled { TRUTH_LABEL_POOLED } else { TRUTH_LABEL },
        "record": record,
        "board": board,
        "bar": {
            "direction": spec.challenge.direction,
            "metric": spec.objective.expr,
            "min_improvement_bips": bips,
            "statistic": statistic,
            "pairing": pairing(&spec),
            "baseline": baseline,
        },
        "policy": {
            "allowed_paths": allowed,
            "forbidden_paths": forbidden,
            "selection_basis": match patch_mode {
                Some(_) => "PR gate: one patch file under submissions/, applied to baseline/; only editable paths change; size caps",
                None => "PR gate: only editable paths change; no symlinks or gitlinks; size cap",
            },
            "measurement_policy": {
                "runner": spec.challenge.runner,
                "max_submission_bytes": patch_mode.map_or(spec.max_tree_bytes(), |p| p.max_patch_bytes),
                "perf": spec.perf.as_ref().map(|p| json!({"blocks": p.blocks, "max_dispersion": p.max_dispersion})),
                "salted_inputs": spec.inputs.salted,
                "rust_allow": spec.rust.as_ref().map(|r| r.allow.clone()),
                "host_policy": host_policy,
            },
        },
        "attempts_count": by_status.values().sum::<u64>(),
        "attempts_by_status": by_status,
    });
    if pooled {
        feed["bar"]["decision"] = "pooled".into();
    }
    Ok(feed)
}

/// The feed's `bar.pairing`, also shown on the challenge page.
pub(crate) fn pairing(spec: &crate::challenge::Spec) -> &'static str {
    match spec.objective.decision {
        Decision::Each => "two independent runs on main must both clear the bar, or both miss it",
        Decision::Pooled => "2 to 8 independent runs on main are decided together: the geometric mean of their candidate/record ratios must clear the bar",
    }
}

/// The feed's `bar.statistic`: how a challenge's score is computed, by kit and family. Also
/// shown on the challenge page (`pages::challenge`'s `judging`).
pub(crate) fn statistic(spec: &crate::challenge::Spec) -> &'static str {
    match (spec.challenge.kit.as_deref(), spec.challenge.family.as_str()) {
        (Some("rust"), _) => "callgrind instruction ratio vs frozen reference; paired wall-time guard (mirrored blocks, rel-MAD)",
        (_, "math") => "exact: certificate checked as data",
        _ => "the challenge's score command",
    }
}

/// Writes `<out>/feeds/<slug>.json` for every challenge with results, and the
/// status site (`pages`) covering every challenge. `base_url` is where `<out>`
/// is served.
pub fn build(
    root: &Path,
    out: &Path,
    base_url: &str,
    generated_at: &str,
) -> Result<Vec<String>, String> {
    let mut slugs: Vec<String> = std::fs::read_dir(root)
        .map_err(|e| format!("{}: {e}", root.display()))?
        .flatten()
        .filter(|e| e.path().join("results.jsonl").exists())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    slugs.sort();
    // Checked before anything is written; `pages::write` takes the same value. A usable URL
    // comes back with its trailing slashes dropped, as the feed URLs always had them.
    let base = crate::pages::base_url(base_url)?;
    crate::pages::out_ok(root, out)?;
    std::fs::create_dir_all(out.join("feeds")).map_err(|e| e.to_string())?;
    let mut feeds = Vec::new();
    for slug in &slugs {
        let url = format!("{base}/feeds/{slug}.json");
        let f = feed(root, slug, &url, generated_at)?;
        let path = out.join("feeds").join(format!("{slug}.json"));
        std::fs::write(&path, serde_json::to_string_pretty(&f).unwrap() + "\n")
            .map_err(|e| format!("{}: {e}", path.display()))?;
        feeds.push(f);
    }
    crate::pages::write(root, out, &slugs, generated_at, &base)?;
    Ok(slugs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{record, score, Attempt, Source};

    #[test]
    fn feed_from_a_recorded_challenge() {
        let dir = crate::pipeline::tests::repo();
        let root = dir.join("challenges");
        let run = |src| score(&root, "toy", src, false, None).unwrap();
        let at = |stage, commit, by| Attempt {
            stage,
            commit,
            by,
            model: "m",
            at: "2026-09-30T00:00:00Z",
            submission: None,
            meta: None,
        };
        record(
            &root,
            "toy",
            &[run(Source::Baseline), run(Source::Baseline)],
            &at("baseline", "c0", "baseline"),
        )
        .unwrap();
        std::fs::write(root.join("toy/candidate/answer"), "60\n").unwrap();
        record(
            &root,
            "toy",
            &[run(Source::AsIs), run(Source::AsIs)],
            &at("promotion", "c1", "alice"),
        )
        .unwrap();
        std::fs::write(root.join("toy/candidate/answer"), "500\n").unwrap();
        record(
            &root,
            "toy",
            &[run(Source::AsIs)],
            &at("pr", "c2", "mallory"),
        )
        .unwrap();

        let f = feed(
            &root,
            "toy",
            "https://x/feeds/toy.json",
            "2026-09-30T01:00:00Z",
        )
        .unwrap();
        assert_eq!(f["record"]["value"], 60.0);
        assert_eq!(f["record"]["by"], "alice");
        assert_eq!(f["board"][0]["delta_pct"], 20.0);
        assert_eq!(f["bar"]["baseline"], 50.0);
        assert_eq!(f["attempts_count"], 2);
        assert_eq!(f["attempts_by_status"]["pr:rejected"], 1);
        let forbidden: Vec<&str> = f["policy"]["forbidden_paths"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(
            forbidden.contains(&"challenges/toy/verifier/**")
                && forbidden.contains(&"challenges/toy/challenge.toml"),
            "{forbidden:?}"
        );
        assert!(
            !forbidden.iter().any(|p| p.contains("candidate")),
            "{forbidden:?}"
        );
        assert_eq!(
            f["policy"]["allowed_paths"][0],
            "challenges/toy/candidate/**"
        );
        // Every Snapshot field the toolkit knows is present.
        for k in [
            "source",
            "challenge",
            "url",
            "fetched_at",
            "benchmark",
            "truth_label",
            "generated_at",
            "record",
            "board",
            "bar",
            "policy",
            "attempts_count",
        ] {
            assert!(f.get(k).is_some(), "{k}");
        }
        let out = crate::paths::scratch("feed-out");
        assert_eq!(build(&root, &out, "https://x", "t").unwrap(), vec!["toy"]);
        let html = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert!(html.contains("alice") && html.contains("assets/style.css"));
        assert!(out.join("assets/style.css").exists());
        let site: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap())
                .unwrap();
        let toy = &site["challenges"][0];
        assert_eq!(toy["state"], "open");
        assert_eq!(toy["record"]["by"], "alice");
        assert_eq!(toy["baseline"]["value"], 50.0);
        assert_eq!(toy["attempts"][0]["status"], "rejected"); // newest first
        assert_eq!(toy["feed"], "feeds/toy.json");

        // The site lists open challenges only: a draft is left off it.
        crate::challenge::scaffold(&root, "fresh", "math", None).unwrap();
        let listed = |out: &Path| -> Vec<Value> {
            let site: Value = serde_json::from_str(
                &std::fs::read_to_string(out.join("challenges.json")).unwrap(),
            )
            .unwrap();
            site["challenges"].as_array().unwrap().clone()
        };
        assert_eq!(build(&root, &out, "https://x", "t").unwrap(), vec!["toy"]);
        assert_eq!(listed(&out).len(), 1);
        assert_eq!(listed(&out)[0]["slug"], "toy");
        // Once open it appears, without results or a feed: baseline pending.
        let toml = root.join("fresh/challenge.toml");
        let text = std::fs::read_to_string(&toml).unwrap();
        assert!(text.contains("\"draft\""));
        std::fs::write(&toml, text.replacen("\"draft\"", "\"open\"", 1)).unwrap();
        assert_eq!(build(&root, &out, "https://x", "t").unwrap(), vec!["toy"]);
        let fresh = listed(&out)[0].clone();
        assert_eq!(fresh["slug"], "fresh");
        assert_eq!(fresh["state"], "pending");
        assert!(fresh["feed"].is_null() && fresh["baseline"].is_null());
        assert!(!out.join("feeds/fresh.json").exists());
    }

    #[test]
    fn patch_mode_feed_rows_identify_the_submission() {
        let dir = crate::pipeline::tests::patch_repo_with_results();
        let root = dir.join("challenges");
        let f = feed(&root, "toy", "https://x/feeds/toy.json", "t").unwrap();
        let row = &f["board"][0];
        assert_eq!(row["submission"], "alice-first");
        assert_eq!(row["summary"], "lower");
        assert_eq!(row["builds_on"], "baseline");
        assert_eq!(row["pr"], 7);
        // Written by other means, with invisible characters and no PR: cleaned, and left out.
        use std::io::Write;
        let entry = json!({"stage": "promotion", "status": "promoted", "submission": "bob-\u{202E}x",
                           "value": 30.0, "summary": "a\u{2028}b\u{061C}c"});
        std::fs::OpenOptions::new()
            .append(true)
            .open(root.join("toy/results.jsonl"))
            .and_then(|mut f| writeln!(f, "{entry}"))
            .unwrap();
        let f = feed(&root, "toy", "https://x/feeds/toy.json", "t").unwrap();
        let row = &f["board"][0];
        assert_eq!(row["submission"], "bob-x");
        assert_eq!(row["summary"], "abc");
        assert!(
            row.get("pr").is_none() && row.get("builds_on").is_none(),
            "{row}"
        );
    }

    #[test]
    fn in_place_feed_rows_carry_no_submission_fields() {
        let dir = crate::pipeline::tests::repo();
        let root = dir.join("challenges");
        crate::pipeline::tests::record_baseline(&root);
        std::fs::write(root.join("toy/candidate/answer"), "60\n").unwrap();
        let run = || score(&root, "toy", Source::AsIs, false, None).unwrap();
        let a = Attempt {
            stage: "promotion",
            commit: "c1",
            by: "alice",
            model: "m",
            at: "t",
            submission: None,
            meta: None,
        };
        record(&root, "toy", &[run(), run()], &a).unwrap();
        let f = feed(&root, "toy", "https://x/feeds/toy.json", "t").unwrap();
        let keys: Vec<&String> = f["board"][0].as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            [
                "at",
                "commit",
                "delta",
                "delta_pct",
                "model",
                "rank",
                "solver",
                "value"
            ]
        );
    }

    #[test]
    fn patch_mode_feed_allows_only_patch_files() {
        let dir = crate::pipeline::tests::patch_repo_with_results();
        let f = feed(
            &dir.join("challenges"),
            "toy",
            "https://x/feeds/toy.json",
            "t",
        )
        .unwrap();
        let text = f.to_string();
        assert!(text.contains("challenges/toy/submissions/*.patch"));
        assert!(!text.contains("candidate"));
        assert_eq!(
            f["policy"]["allowed_paths"],
            json!(["challenges/toy/submissions/*.patch"])
        );
        assert_eq!(
            f["policy"]["measurement_policy"]["max_submission_bytes"],
            600
        );
        let forbidden = f["policy"]["forbidden_paths"].as_array().unwrap();
        assert!(
            forbidden.contains(&json!("challenges/toy/baseline/**")),
            "{forbidden:?}"
        );
        assert!(
            !forbidden
                .iter()
                .any(|p| p.as_str().unwrap().contains("submissions")),
            "{forbidden:?}"
        );
    }

    #[test]
    fn an_unusable_base_url_fails_before_anything_is_written() {
        let dir = crate::pipeline::tests::repo();
        let root = dir.join("challenges");
        crate::pipeline::tests::record_baseline(&root);
        let out = crate::paths::scratch("feed-bad-base");
        let e = build(&root, &out, "localhost:8000", "t").unwrap_err();
        assert!(e.contains("--base-url"), "{e}");
        assert!(!out.exists());
        // A trailing slash makes the same feed URL as before.
        build(&root, &out, "https://x/", "t").unwrap();
        let f: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("feeds/toy.json")).unwrap())
                .unwrap();
        assert_eq!(f["url"], "https://x/feeds/toy.json");
    }
}
