//! `cb submit` end to end, through the `cb` binary, in a fork-shaped clone: `upstream` and
//! `origin` are bare repositories reached through GitHub-looking URLs, and `gh` is a stand-in
//! on `PATH` that logs its arguments to `$FLOW/gh.log` and prints `alice` for `api user`.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

const SPEC: &str = r#"[challenge]
slug = "toy"
family = "resource"
direction = "minimise"
status = "open"
runner = "ubuntu-24.04"

[submissions]
mode = "patch"
base = "baseline"
editable = ["answer"]
max_patch_bytes = 4096
max_tree_bytes = 64

[commands]
setup = "./setup.sh"
verify = "./verifier/run"
score = "./bench/run"

[objective]
expr = "value"
min_improvement_bips = 0
"#;

/// Accepts an answer of at most 100.
const VERIFY: &str = "#!/usr/bin/env bash\nif [ \"$(cat candidate/answer)\" -le 100 ]; then echo '{\"ok\": true}'; else echo '{\"ok\": false}'; exit 1; fi\n";

/// The answer is the metric (lower is better).
const BENCH: &str =
    "#!/usr/bin/env bash\necho \"{\\\"metrics\\\": {\\\"value\\\": $(cat candidate/answer)}}\"\n";

/// Logs its arguments; `gh api user ...` prints `alice`, `gh pr create ...` a PR URL.
const GH: &str = "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$FLOW/gh.log\"\ncase \"$1 $2\" in\n  'api user') echo alice ;;\n  'pr create') echo https://github.com/acme/challenges/pull/1 ;;\nesac\n";

const UPSTREAM_URL: &str = "https://github.com/acme/challenges.git";
const ORIGIN_URL: &str = "https://github.com/alice/challenges.git";

/// The test's temp dir: the clone, the two bare remotes, the fake `gh`, and `TMPDIR` for
/// every child process. Removed on drop, pass or fail.
struct Flow {
    tmp: PathBuf,
    repo: PathBuf,
}

impl Drop for Flow {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.tmp);
    }
}

impl Flow {
    /// A clone on branch `alice-x`, fresh from `upstream/main`, with `work/toy/` from the
    /// baseline.
    fn new() -> Flow {
        let tmp = std::env::temp_dir().join(format!("cb-it-submit-flow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let repo = tmp.join("repo");
        std::fs::create_dir_all(tmp.join("tmp")).unwrap();
        std::fs::write(tmp.join("gitconfig"), "").unwrap();
        let ch = repo.join("challenges/toy");
        for (path, body, mode) in [
            ("challenge.toml", SPEC, 0o644),
            ("baseline/answer", "50\n", 0o644),
            ("setup.sh", "#!/usr/bin/env bash\ntrue\n", 0o755),
            ("verifier/run", VERIFY, 0o755),
            ("bench/run", BENCH, 0o755),
        ] {
            let p = ch.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, body).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        std::fs::write(repo.join(".gitignore"), "work/\n").unwrap();
        let gh = tmp.join("bin/gh");
        std::fs::create_dir_all(gh.parent().unwrap()).unwrap();
        std::fs::write(&gh, GH).unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let f = Flow { tmp, repo };
        f.git(&["init", "-q", "-b", "main"]);
        f.git(&["add", "-A"]);
        f.git(&["commit", "-qm", "base"]);
        for (name, url) in [("upstream", UPSTREAM_URL), ("origin", ORIGIN_URL)] {
            let bare = f.bare(name);
            f.git(&["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()]);
            // The remotes keep GitHub-looking URLs; git reaches them on disk.
            f.git(&["config", &format!("url.{}.insteadOf", bare.display()), url]);
            f.git(&["remote", "add", name, url]);
            f.git(&["push", "-q", name, "main"]);
        }
        f.git(&["fetch", "-q", "upstream"]);
        f.git(&["switch", "-q", "-c", "alice-x"]);
        f.ok(&["work", "toy"]);
        f
    }

    fn bare(&self, name: &str) -> PathBuf {
        self.tmp.join(format!("{name}.git"))
    }

    fn env(&self, c: &mut Command) {
        let path = format!(
            "{}:{}",
            self.tmp.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        c.current_dir(&self.repo)
            .env_remove("GITHUB_ACTIONS")
            .env_remove("GIT_DIR")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_WORK_TREE")
            .env_remove("CB_LOGIN")
            .env("PATH", path)
            .env("FLOW", &self.tmp)
            .env("TMPDIR", self.tmp.join("tmp"))
            .env("GIT_CONFIG_GLOBAL", self.tmp.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t");
    }

    fn git(&self, args: &[&str]) -> String {
        let o = self.git_out(args);
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    }

    fn git_out(&self, args: &[&str]) -> Output {
        let mut c = Command::new("git");
        c.args(args);
        self.env(&mut c);
        c.output().unwrap()
    }

    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    fn edit(&self, answer: &str) {
        std::fs::write(self.repo.join("work/toy/answer"), answer).unwrap();
    }

    fn gh_log(&self) -> String {
        std::fs::read_to_string(self.tmp.join("gh.log")).unwrap_or_default()
    }

    fn run_with(&self, args: &[&str], vars: &[(&str, &str)]) -> Output {
        self.run_in(&self.repo, args, vars)
    }

    /// Runs cb from `dir` (a directory of the clone).
    fn run_in(&self, dir: &std::path::Path, args: &[&str], vars: &[(&str, &str)]) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_cb"));
        c.args(args);
        self.env(&mut c);
        c.current_dir(dir);
        c.envs(vars.iter().copied());
        c.output().unwrap()
    }

    /// Runs cb, asserts it succeeded, returns its stdout.
    fn ok(&self, args: &[&str]) -> String {
        let o = self.run_with(args, &[]);
        assert!(
            o.status.success(),
            "cb {args:?} failed:\n{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap()
    }

    /// Runs cb, asserts it failed cleanly (no panic), returns its stderr.
    fn refused_with(&self, args: &[&str], vars: &[(&str, &str)]) -> String {
        let o = self.run_with(args, vars);
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(!o.status.success(), "cb {args:?} succeeded");
        assert!(!err.contains("panicked"), "cb {args:?} panicked: {err}");
        err
    }

    fn refused(&self, args: &[&str]) -> String {
        self.refused_with(args, &[])
    }
}

const PATCH_X: &str = "challenges/toy/submissions/alice-x.patch";

#[test]
fn submit_scores_commits_pushes_and_opens_a_pr() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("42\n");
    let out = f.ok(&["submit", "toy", "--summary", "forty-two"]);
    assert!(out.contains("✓ scored valid 42×"), "{out}");
    assert_eq!(f.git(&["log", "-1", "--name-only", "--format="]), PATCH_X);
    assert_eq!(f.git(&["log", "-1", "--format=%s"]), "toy: alice-x");
    let pushed = f.git(&[
        "--git-dir",
        f.bare("origin").to_str().unwrap(),
        "rev-parse",
        "refs/heads/alice-x",
    ]);
    assert_eq!(pushed, f.head());
    let log = f.gh_log();
    assert!(
        log.contains("pr create --fill --base main --repo acme/challenges"),
        "{log}"
    );
    assert!(f.repo.join("score.json").is_file());
}

#[test]
fn submit_no_pr_stops_after_scoring() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("42\n");
    let before = f.head();
    let out = f.ok(&["submit", "toy", "--summary", "s", "--no-pr"]);
    assert!(out.contains("scored 42×; not submitted (--no-pr)"), "{out}");
    assert_eq!(f.head(), before);
    assert!(f.repo.join("score.json").is_file());
    assert!(f.repo.join(PATCH_X).is_file()); // written, not committed
    assert!(!f.gh_log().contains("pr create"));
    // Iterating: a second run replaces the uncommitted patch.
    f.edit("41\n");
    let out = f.ok(&["submit", "toy", "--summary", "s", "--no-pr"]);
    assert!(out.contains("scored 41×; not submitted (--no-pr)"), "{out}");
}

#[test]
fn submit_refuses_an_invalid_score_and_commits_nothing() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("200\n");
    let before = f.head();
    let err = f.refused(&["submit", "toy", "--summary", "s"]);
    let claim: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(f.repo.join("score.json")).unwrap()).unwrap();
    let reason = claim["reason"].as_str().unwrap();
    assert_ne!(claim["status"], "valid");
    assert!(err.contains(reason), "{reason}: {err}");
    assert_eq!(f.head(), before);
    assert!(f.repo.join(PATCH_X).is_file()); // kept, uncommitted
    assert!(!f.gh_log().contains("pr create"));
    // A refusal after `--id` switched branches says so and how to go back.
    let err = f.refused(&["submit", "toy", "--summary", "s", "--id", "alice-y"]);
    assert!(err.contains(reason), "{err}");
    assert!(
        err.contains("switched to the new branch alice-y") && err.contains("`git switch alice-x`"),
        "{err}"
    );
    assert_eq!(f.git(&["branch", "--show-current"]), "alice-y");
    assert_eq!(f.head(), f.git(&["rev-parse", "upstream/main"]));
}

#[test]
fn submit_refuses_a_used_id() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("42\n");
    f.ok(&["submit", "toy", "--summary", "s"]);
    let before = f.head();
    f.edit("41\n");
    let err = f.refused(&["submit", "toy", "--summary", "s"]);
    assert!(err.contains("pass `--id alice-<new-name>`"), "{err}");
    assert_eq!(f.head(), before);
}

#[test]
fn submit_with_a_new_id_branches_from_upstream_main() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("42\n");
    f.ok(&["submit", "toy", "--summary", "s"]);
    f.edit("41\n");
    f.ok(&["submit", "toy", "--summary", "s", "--id", "alice-y"]);
    assert_eq!(f.git(&["branch", "--show-current"]), "alice-y");
    assert_eq!(
        f.git(&["merge-base", "HEAD", "upstream/main"]),
        f.git(&["rev-parse", "upstream/main"])
    );
    assert_eq!(
        f.git(&["show", "--name-status", "--format=", "HEAD"]),
        "A\tchallenges/toy/submissions/alice-y.patch"
    );
    assert_eq!(f.git(&["rev-list", "--count", "upstream/main..HEAD"]), "1");
}

/// A `--no-pr` run leaves alice-x.patch uncommitted; a new attempt with the same edit is not
/// refused as a duplicate of it, because the switch to the new branch removes it first.
#[test]
fn submit_new_id_after_no_pr_with_the_same_edit() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("42\n");
    f.ok(&["submit", "toy", "--summary", "s", "--no-pr"]);
    assert!(f.repo.join(PATCH_X).is_file());
    let out = f.ok(&["submit", "toy", "--summary", "s", "--id", "alice-y"]);
    assert!(out.contains("removed the uncommitted"), "{out}");
    assert!(!f.repo.join(PATCH_X).exists());
    assert_eq!(f.git(&["branch", "--show-current"]), "alice-y");
    assert_eq!(
        f.git(&["show", "--name-status", "--format=", "HEAD"]),
        "A\tchallenges/toy/submissions/alice-y.patch"
    );
}

/// The default `--root challenges` is the top level's, wherever in the clone `cb submit` runs;
/// an explicit relative `--root` is relative to the current directory.
#[test]
fn submit_from_a_subdirectory() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("42\n");
    let sub = f.repo.join("challenges/toy");
    let o = f.run_in(&sub, &["submit", "toy", "--summary", "s", "--no-pr"], &[]);
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(f.repo.join(PATCH_X).is_file());
    std::fs::remove_file(f.repo.join(PATCH_X)).unwrap();
    // An explicit relative --root: from challenges/toy, `..` is challenges/.
    let o = f.run_in(
        &sub,
        &["submit", "toy", "--root", "..", "--summary", "s", "--no-pr"],
        &[],
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(f.repo.join(PATCH_X).is_file());
    // ...and the same --root from the top level names a directory that is not there.
    std::fs::remove_file(f.repo.join(PATCH_X)).unwrap();
    let err = f.refused(&["submit", "toy", "--root", "..", "--summary", "s", "--no-pr"]);
    assert!(err.contains("is not inside"), "{err}");
}

/// A new id whose branch already exists locally is refused before anything is deleted or
/// switched: the old branch's uncommitted patch stays.
#[test]
fn submit_refuses_a_new_id_whose_branch_exists() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("42\n");
    f.ok(&["submit", "toy", "--summary", "s", "--no-pr"]);
    assert!(f.repo.join(PATCH_X).is_file());
    f.git(&["branch", "alice-y", "upstream/main"]);
    let err = f.refused(&["submit", "toy", "--summary", "s", "--id", "alice-y"]);
    assert!(
        err.contains("branch alice-y already exists: `git switch alice-y` to continue it, or pick another --id"),
        "{err}"
    );
    assert!(f.repo.join(PATCH_X).is_file());
    assert_eq!(f.git(&["branch", "--show-current"]), "alice-x");
    assert_eq!(f.gh_log().matches("pr create").count(), 0);
}

#[test]
fn submit_refuses_an_id_not_starting_with_the_login() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("42\n");
    let before = f.head();
    let err = f.refused(&["submit", "toy", "--summary", "s", "--id", "bob-x"]);
    assert!(err.contains("must start with `alice-`"), "{err}");
    assert_eq!(f.head(), before);
    assert_eq!(f.git(&["branch", "--show-current"]), "alice-x");
}

/// Review Focus 2: on `main`, or with uncommitted edits to tracked files, nothing is
/// written, committed or pushed, and the files are listed.
#[test]
fn submit_refuses_a_dirty_tracked_tree_and_main() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("42\n");
    f.git(&["switch", "-q", "main"]);
    let before = f.head();
    let err = f.refused(&["submit", "toy", "--summary", "s"]);
    assert!(err.contains("`main`"), "{err}");
    let err = f.refused(&["submit", "toy", "--summary", "s", "--id", "alice-y"]);
    assert!(err.contains("`main`"), "{err}");
    assert_eq!(f.head(), before);
    assert_eq!(f.git(&["branch", "--show-current"]), "main");

    f.git(&["switch", "-q", "alice-x"]);
    let before = f.head();
    std::fs::write(f.repo.join("challenges/toy/setup.sh"), "#!/bin/sh\n").unwrap();
    // CB_LOGIN stands in for `gh api user` (lower-cased).
    let err = f.refused_with(
        &["submit", "toy", "--summary", "s"],
        &[("CB_LOGIN", "Alice")],
    );
    assert!(err.contains("challenges/toy/setup.sh"), "{err}");
    assert_eq!(f.head(), before);
    assert!(!f.repo.join(PATCH_X).exists());
    assert!(!f.repo.join("score.json").exists());
    assert!(f.gh_log().is_empty(), "{}", f.gh_log());
    let pushed = f.git_out(&[
        "--git-dir",
        f.bare("origin").to_str().unwrap(),
        "rev-parse",
        "--verify",
        "refs/heads/alice-x",
    ]);
    assert!(!pushed.status.success(), "alice-x was pushed");
}

/// The gate's rule 1, checked before committing: another file on the branch is listed.
#[test]
fn submit_refuses_a_branch_that_changes_another_file() {
    let _serial = serial();
    let f = Flow::new();
    std::fs::write(f.repo.join("notes.txt"), "mine\n").unwrap();
    f.git(&["add", "notes.txt"]);
    f.git(&["commit", "-qm", "notes"]);
    let before = f.head();
    f.edit("42\n");
    let err = f.refused(&["submit", "toy", "--summary", "s"]);
    assert!(err.contains("exactly one file"), "{err}");
    assert!(err.contains("  notes.txt"), "{err}");
    assert_eq!(f.head(), before);
    assert!(!f.gh_log().contains("pr create"));
}

/// After the commit, a failed push names the commands left to run.
#[test]
fn submit_after_a_failed_push_names_what_is_left_to_run() {
    let _serial = serial();
    let f = Flow::new();
    let missing = f.tmp.join("missing.git");
    f.git(&["remote", "set-url", "origin", missing.to_str().unwrap()]);
    f.edit("42\n");
    let err = f.refused(&["submit", "toy", "--summary", "s"]);
    assert!(err.contains("the push failed"), "{err}");
    assert!(err.contains("\n  git push -u origin alice-x\n"), "{err}");
    assert!(
        err.contains("  gh pr create --fill --base main --repo acme/challenges"),
        "{err}"
    );
    assert_eq!(f.git(&["log", "-1", "--format=%s"]), "toy: alice-x");
    assert!(!f.gh_log().contains("pr create"));
}

/// `cb submit` has no --builds-on: a missing work/<slug>.from is refused before any switch,
/// with the way to restore it.
#[test]
fn submit_without_the_from_file_says_restore_it() {
    let _serial = serial();
    let f = Flow::new();
    f.edit("42\n");
    std::fs::remove_file(f.repo.join("work/toy.from")).unwrap();
    let before = f.head();
    let err = f.refused(&["submit", "toy", "--summary", "s", "--id", "alice-y"]);
    assert!(
        err.contains("no work/toy.from: write `baseline`") && !err.contains("--builds-on"),
        "{err}"
    );
    assert_eq!(f.head(), before);
    assert_eq!(f.git(&["branch", "--show-current"]), "alice-x");
}

/// See `tests/patch_flow.rs`: one lock per test binary, so no fork can overlap the write of
/// a stand-in executable (Linux ETXTBSY).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}
