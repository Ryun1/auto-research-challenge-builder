//! What the repository's workflows must and must not say. The workflows cannot run here, so
//! these read the files.

use std::path::{Path, PathBuf};

fn workflows() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(workflows().join(name)).unwrap()
}

/// The ids of a workflow's jobs: the keys indented two spaces under `jobs:`.
fn job_ids(yml: &str) -> Vec<String> {
    let mut in_jobs = false;
    let mut ids = Vec::new();
    for line in yml.lines() {
        if !line.starts_with(' ') && !line.is_empty() && !line.starts_with('#') {
            in_jobs = line == "jobs:";
            continue;
        }
        if in_jobs {
            if let Some(id) = line
                .strip_prefix("  ")
                .filter(|l| !l.starts_with(' ') && !l.starts_with('#'))
                .and_then(|l| l.strip_suffix(':'))
            {
                ids.push(id.to_string());
            }
        }
    }
    ids
}

/// A release is published only after every CI job passed on the tagged commit (CI is
/// where the UPLC kit's tests and differential run), and only from a checkout with
/// nothing untracked or ignored under `kits/`, which build.rs embeds.
#[test]
fn a_release_needs_green_ci_and_a_clean_kits_tree() {
    let rel = read("release.yml");
    let ci = read("ci.yml");

    let ci_jobs = job_ids(&ci);
    assert_eq!(ci_jobs, ["check", "uplc-kit"], "ci.yml's jobs changed");
    let gate = rel
        .lines()
        .find_map(|l| l.trim().strip_prefix("for job in "))
        .and_then(|l| l.strip_suffix("; do"))
        .expect("release.yml loops over the CI jobs");
    assert_eq!(
        gate.split_whitespace().collect::<Vec<_>>(),
        ci_jobs,
        "release.yml must require every job of ci.yml"
    );
    // No other workflow names a job like a CI job, so a run of it cannot stand in.
    for e in std::fs::read_dir(workflows()).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if name == "ci.yml" || !name.ends_with(".yml") {
            continue;
        }
        let ids = job_ids(&std::fs::read_to_string(&p).unwrap());
        for j in &ci_jobs {
            assert!(!ids.contains(j), "{name} has a job named {j}");
        }
    }

    for want in [
        "  ci-passed:\n",
        "      checks: read\n",
        // One query per job name: a commit's other check runs cannot push a CI job's
        // run off the page read.
        "commits/$GITHUB_SHA/check-runs?check_name=$job&filter=latest&per_page=100",
        r#".app.slug == "github-actions""#,
        r#"[ "$got" = "completed/success" ] || {"#,
        "  build:\n    needs: ci-passed\n",
        "extra=$(git status --porcelain --ignored -- kits)\n",
        r#"[ -z "$extra" ] || {"#,
    ] {
        assert!(rel.contains(want), "release.yml lacks {want:?}");
    }
    // Only the CI check job may read checks; only publish may write.
    assert_eq!(rel.matches("checks: read").count(), 1);
    assert_eq!(rel.matches("contents: write").count(), 1);
    // The kits check runs before anything is built.
    let porcelain = rel
        .find("git status --porcelain --ignored -- kits")
        .unwrap();
    let build = rel.find("cargo build --locked --release").unwrap();
    assert!(porcelain < build);

    // No expression is expanded inside a script, and every action is pinned by commit.
    for (i, line) in rel.lines().enumerate() {
        if let Some(u) = line.trim().strip_prefix("- uses: ") {
            let sha = u.split('@').nth(1).unwrap_or("");
            assert!(
                sha.len() >= 40 && sha[..40].bytes().all(|b| b.is_ascii_hexdigit()),
                "release.yml:{}: {u}",
                i + 1
            );
        }
    }
    let mut in_run = None;
    for (i, line) in rel.lines().enumerate() {
        let indent = line.len() - line.trim_start().len();
        if let Some(n) = in_run {
            if line.trim().is_empty() || indent > n {
                assert!(!line.contains("${{"), "release.yml:{}: {line}", i + 1);
                continue;
            }
            in_run = None;
        }
        let t = line.trim_start().trim_start_matches("- ");
        if let Some(rest) = t.strip_prefix("run:") {
            assert!(!rest.contains("${{"), "release.yml:{}: {line}", i + 1);
            in_run = Some(indent);
        }
    }
}

/// Test-only environment variables change what a script or the judge trusts; no
/// workflow may set or mention them.
#[test]
fn no_workflow_mentions_a_test_only_variable() {
    for e in std::fs::read_dir(workflows()).unwrap() {
        let p = e.unwrap().path();
        let text = std::fs::read_to_string(&p).unwrap();
        for var in [
            "UPLC_KIT_TEST_PLATFORM",
            "CB_UPLC_FETCH_TEST_PIN",
            "CB_UPLC_RUN_CI_TEST_SHA256",
            "UPLC_KIT_TEST_LIMITS_MS",
            "CHECK_KOIOS_RESPONSE",
        ] {
            assert!(!text.contains(var), "{} mentions {var}", p.display());
        }
    }
}

/// The `if:` of the cb action's save step: only trusted runs on main write the cache.
/// `pull_request_target` runs also have `refs/heads/main` as their ref (and run
/// submission code in Submission's score job), so the event is checked as well.
const CB_SAVE_IF: &str = "if: inputs.save == 'true' && steps.restore.outputs.cache-hit != 'true' && github.ref == 'refs/heads/main' && contains(fromJSON('[\"push\", \"schedule\", \"workflow_dispatch\", \"workflow_run\"]'), github.event_name)";

/// The cb binary cache is written only by trusted runs on main: never a PR, never
/// pull_request_target. Its key covers everything the build reads (build.rs embeds kits/).
#[test]
fn the_cb_cache_is_saved_only_by_trusted_runs_on_main() {
    let action = std::fs::read_to_string(workflows().join("../actions/cb/action.yml")).unwrap();
    assert_eq!(action.matches("uses: actions/cache/save@").count(), 1);
    assert!(action
        .contains("uses: actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0"));
    assert!(action.contains(CB_SAVE_IF));
    assert!(action.contains(
        "hashFiles('rust-toolchain.toml', 'Cargo.toml', 'Cargo.lock', 'crates/**', 'kits/**')"
    ));
}

/// Submission's score job compiles and runs submission code in main's cache scope.
#[test]
fn submission_never_saves_a_cache() {
    let s = read("submission.yml");
    assert!(!s.contains("actions/cache/save"));
    assert!(!s.contains("save: true") && !s.contains("save: 'true'"));
}

/// The text of one job: from its `  <id>:` line to the next job's (or the end).
fn job_text(yml: &str, id: &str) -> String {
    let ids = job_ids(yml);
    let start = yml
        .find(&format!("\n  {id}:\n"))
        .unwrap_or_else(|| panic!("no job {id}"));
    let next = ids
        .iter()
        .skip_while(|j| j.as_str() != id)
        .nth(1)
        .and_then(|n| {
            yml[start + 1..]
                .find(&format!("\n  {n}:\n"))
                .map(|i| start + 1 + i)
        });
    yml[start..next.unwrap_or(yml.len())].to_string()
}

/// A cached cb runs only where its output is a claim: Submission's gate and score (Comment
/// treats their artifacts as untrusted data) and the manual Preflight. Every job that decides
/// something on main (Accept and Promote: detect routes, run measures what record writes),
/// and every job holding a deploy key, builds cb from source. Site, the one saver, uses the
/// action only to save a fresh build (the action skips its restore when saving).
#[test]
fn a_cached_cb_runs_only_where_its_output_is_a_claim() {
    let cached = [
        ("submission.yml", "gate"),
        ("submission.yml", "score"),
        ("preflight.yml", "preflight"),
    ];
    let saver = ("site.yml", "publish");
    let entries = std::fs::read_dir(workflows()).unwrap();
    let mut seen = 0;
    for e in entries {
        let f = e.unwrap().file_name().into_string().unwrap();
        if !f.ends_with(".yml") {
            continue;
        }
        let y = read(&f);
        for job in job_ids(&y) {
            let t = job_text(&y, &job);
            let uses = t.contains("uses: ./.github/actions/cb");
            let key = (f.as_str(), job.as_str());
            if cached.contains(&key) {
                seen += 1;
                assert!(
                    uses && !t.contains("save:"),
                    "{f}/{job}: should restore the cached cb"
                );
                assert!(
                    !t.contains("cargo build --locked --release"),
                    "{f}/{job} still builds cb itself"
                );
            } else if key == saver {
                seen += 1;
                assert!(
                    uses && t.contains("save: 'true'"),
                    "{f}/{job}: saves a fresh build"
                );
            } else {
                assert!(
                    !uses,
                    "{f}/{job} must build cb from source, not run a cached one"
                );
            }
        }
    }
    assert_eq!(seen, cached.len() + 1, "a listed job is missing");
    for (f, job) in [
        ("accept.yml", "detect"),
        ("accept.yml", "run"),
        ("accept.yml", "record"),
        ("promote.yml", "detect"),
        ("promote.yml", "run"),
        ("promote.yml", "record"),
        ("comment.yml", "comment"),
    ] {
        assert!(
            job_text(&read(f), job).contains("cargo build --locked --release"),
            "{f}/{job}"
        );
    }
    let action = std::fs::read_to_string(workflows().join("../actions/cb/action.yml")).unwrap();
    assert!(
        action.contains("if: inputs.save != 'true'\n      uses: actions/cache/restore@"),
        "a saving run must not restore: it builds fresh"
    );
    // The runner image is in the key: a binary built on one image never runs on another.
    assert!(action.contains("key=cb-bin-$ImageOS-$RUNNER_ARCH-$HASH"));
}

/// CI restores its cargo caches everywhere but saves them only from pushes to main, and
/// only on a miss: a PR's run (its own code) never writes a cache main's runs read.
#[test]
fn ci_saves_its_build_caches_only_on_pushes_to_main() {
    let ci = read("ci.yml");
    let pin = "@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0";
    assert_eq!(
        ci.matches(&format!("uses: actions/cache/restore{pin}"))
            .count(),
        2
    );
    assert_eq!(
        ci.matches(&format!("uses: actions/cache/save{pin}"))
            .count(),
        2
    );
    assert_eq!(
        ci.matches("if: github.event_name == 'push' && github.ref == 'refs/heads/main' && steps.")
            .count(),
        2
    );
    assert!(ci.contains("CARGO_INCREMENTAL: '0'"));
}
