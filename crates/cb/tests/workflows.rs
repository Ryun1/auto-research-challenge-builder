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
    assert!(action.contains(
        "uses: actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0"
    ));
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
    let start = yml.find(&format!("\n  {id}:\n")).unwrap_or_else(|| panic!("no job {id}"));
    let next = ids
        .iter()
        .skip_while(|j| j.as_str() != id)
        .nth(1)
        .and_then(|n| yml[start + 1..].find(&format!("\n  {n}:\n")).map(|i| start + 1 + i));
    yml[start..next.unwrap_or(yml.len())].to_string()
}

/// Jobs without secrets get cb from the cb action. A job with an `environment:` (a deploy
/// key) never runs a cached binary: it builds cb from source, as Release does. The one
/// saver, Site, always builds fresh (the action skips its restore when saving).
#[test]
fn only_jobs_without_secrets_run_a_cached_cb() {
    for (f, job) in [
        ("submission.yml", "gate"),
        ("submission.yml", "score"),
        ("accept.yml", "detect"),
        ("accept.yml", "run"),
        ("promote.yml", "detect"),
        ("promote.yml", "run"),
        ("preflight.yml", "preflight"),
    ] {
        let t = job_text(&read(f), job);
        assert!(!t.contains("cargo build --locked --release"), "{f}/{job} still builds cb itself");
        assert!(t.contains("uses: ./.github/actions/cb"), "{f}/{job} does not use the cb action");
        assert!(!t.contains("save: 'true'"), "{f}/{job} must not save");
    }
    for (f, job) in [
        ("comment.yml", "comment"),
        ("accept.yml", "record"),
        ("promote.yml", "record"),
    ] {
        let t = job_text(&read(f), job);
        assert!(t.contains("environment: results"), "{f}/{job}");
        assert!(!t.contains("./.github/actions/cb"), "{f}/{job} holds the deploy key: build cb from source");
        assert!(t.contains("cargo build --locked --release"), "{f}/{job}");
    }
    let site = job_text(&read("site.yml"), "publish");
    assert!(site.contains("uses: ./.github/actions/cb") && site.contains("save: 'true'"));
    assert!(!read("release.yml").contains("./.github/actions/cb"), "releases build from source");
    let action = std::fs::read_to_string(workflows().join("../actions/cb/action.yml")).unwrap();
    assert!(action.contains("if: inputs.save != 'true'\n      uses: actions/cache/restore@"),
        "a saving run must not restore: it builds fresh");
}

/// CI restores its cargo caches everywhere but saves them only from pushes to main, and
/// only on a miss: a PR's run (its own code) never writes a cache main's runs read.
#[test]
fn ci_saves_its_build_caches_only_on_pushes_to_main() {
    let ci = read("ci.yml");
    let pin = "@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0";
    assert_eq!(ci.matches(&format!("uses: actions/cache/restore{pin}")).count(), 2);
    assert_eq!(ci.matches(&format!("uses: actions/cache/save{pin}")).count(), 2);
    assert_eq!(
        ci.matches("if: github.event_name == 'push' && github.ref == 'refs/heads/main' && steps.")
            .count(),
        2
    );
    assert!(ci.contains("CARGO_INCREMENTAL: '0'"));
}
