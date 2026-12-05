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
