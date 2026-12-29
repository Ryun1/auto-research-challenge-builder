//! Patch mode end to end, through the `cb` binary, in a repo laid out like the public
//! challenges repo: only `challenges/toy/` (no Cargo workspace, no `kits/`, no `candidates/`).

use serde_json::Value;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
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

/// The test's temp dir: the repo, outputs, and `TMPDIR` for every child process.
/// Removed on drop, pass or fail.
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
    fn new() -> Flow {
        let tmp = std::env::temp_dir().join(format!("cb-it-patch-flow-{}", std::process::id()));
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
        // `cb work` writes work/ beside challenges/; participants keep it out of git.
        std::fs::write(repo.join(".gitignore"), "work/\n").unwrap();
        let f = Flow { tmp, repo };
        f.git(&["init", "-q", "-b", "main"]);
        f.commit("base");
        f
    }

    fn out(&self, name: &str) -> PathBuf {
        self.tmp.join(name)
    }

    /// The child's environment. `GITHUB_ACTIONS` changes what `cb gate` requires, and CI runs
    /// these tests with it set, so it is cleared here and set only where a test means it.
    fn env(&self, c: &mut Command) {
        // A git hook or a caller's environment can set these; they would point the
        // test's git commands at another repository.
        c.current_dir(&self.repo)
            .env_remove("GITHUB_ACTIONS")
            .env_remove("GIT_DIR")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_WORK_TREE")
            .env("TMPDIR", self.tmp.join("tmp"))
            .env("GIT_CONFIG_GLOBAL", self.tmp.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t");
    }

    fn git(&self, args: &[&str]) -> String {
        let mut c = Command::new("git");
        c.args(args);
        self.env(&mut c);
        let o = c.output().unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    }

    /// Commits everything on the current branch; returns the commit.
    fn commit(&self, msg: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_with(args, &[])
    }

    /// `run` with extra environment variables.
    fn run_with(&self, args: &[&str], vars: &[(&str, &str)]) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_cb"));
        c.args(args);
        self.env(&mut c);
        c.envs(vars.iter().copied());
        c.output().unwrap()
    }

    /// Runs cb, asserts it succeeded, returns its stdout.
    fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(
            o.status.success(),
            "cb {args:?} failed:\n{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap()
    }

    /// Runs cb, asserts it failed cleanly (no panic), returns its stderr.
    fn refused(&self, args: &[&str]) -> String {
        let o = self.run(args);
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(!o.status.success(), "cb {args:?} succeeded");
        assert!(!err.contains("panicked"), "cb {args:?} panicked: {err}");
        err
    }

    fn json(&self, args: &[&str]) -> Value {
        let text = self.ok(args);
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("cb {args:?}: {e}: {text}"))
    }

    fn file_json(&self, path: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn p(&self, name: &str) -> String {
        self.out(name).display().to_string()
    }

    /// `cb work` from the baseline, set the answer, `cb patch`; returns the patch path.
    fn make_patch(&self, id: &str, answer: &str, summary: &str) -> String {
        let work = self.ok(&["work", "toy", "--force"]);
        let work = PathBuf::from(work.trim());
        std::fs::write(work.join("answer"), answer).unwrap();
        let path = self.ok(&["patch", "toy", "--id", id, "--summary", summary]);
        let path = path.trim().to_string();
        assert!(
            path.ends_with(&format!("challenges/toy/submissions/{id}.patch")),
            "{path}"
        );
        path
    }

    /// Commits the patch (already written in the working tree) on branch `name` off main,
    /// returns to main and returns the PR head.
    fn pr_branch(&self, name: &str) -> String {
        self.git(&["checkout", "-q", "-b", name]);
        let head = self.commit(name);
        self.git(&["checkout", "-q", "main"]);
        head
    }

    fn gate(&self, head: &str, actor: Option<&str>, tag: &str) -> (bool, Value) {
        self.gate_with(head, actor, tag, &[])
    }

    fn gate_with(
        &self,
        head: &str,
        actor: Option<&str>,
        tag: &str,
        vars: &[(&str, &str)],
    ) -> (bool, Value) {
        let json = self.p(&format!("gate-{tag}.json"));
        let sub = self.p(&format!("sub-{tag}"));
        let mut args = vec!["gate", "--base", "main", "--head", head];
        if let Some(a) = actor {
            args.extend(["--actor", a]);
        }
        args.extend(["--out", &sub, "--json", &json]);
        let ok = self.run_with(&args, vars).status.success();
        (ok, self.file_json(Path::new(&json)))
    }

    /// Gate (as bob), score and record a PR; returns the record output.
    fn pr_stage(&self, head: &str, tag: &str, pr: &str) -> Value {
        let (ok, g) = self.gate(head, Some("bob"), tag);
        assert!(ok, "{g}");
        assert_eq!(g["ok"], true, "{g}");
        assert_eq!(g["mode"], "patch", "{g}");
        let score = self.p(&format!("score-{tag}.json"));
        self.ok(&[
            "score",
            "toy",
            "--submission",
            &self.p(&format!("sub-{tag}")),
            "--out",
            &score,
        ]);
        // The claim names the tree it scored: the gate's.
        assert_eq!(self.file_json(Path::new(&score))["tree"], g["tree"], "{g}");
        self.json(&[
            "record",
            "toy",
            "--stage",
            "pr",
            "--gate",
            &self.p(&format!("gate-{tag}.json")),
            "--run",
            &score,
            "--commit",
            head,
            "--by",
            "bob",
            "--pr",
            pr,
            "--at",
            "t",
        ])
    }

    /// Lands the PR branch's patch on main; returns the landing commit.
    fn land(&self, branch: &str, id: &str) -> String {
        let path = format!("challenges/toy/submissions/{id}.patch");
        self.git(&["checkout", "-q", branch, "--", &path]);
        self.commit(&format!("land {id}"))
    }

    fn pending(&self) -> Value {
        self.json(&["pending", "toy"])
    }

    /// Scores the landed patch twice against the record and records the promotion.
    fn promotion(&self, id: &str, commit: &str) -> Value {
        let (a, b) = (
            self.p(&format!("{id}-a.json")),
            self.p(&format!("{id}-b.json")),
        );
        for out in [&a, &b] {
            self.ok(&["score", "toy", "--id", id, "--against-record", "--out", out]);
            assert_eq!(self.file_json(Path::new(out))["submission"], id);
        }
        self.json(&[
            "record",
            "toy",
            "--stage",
            "promotion",
            "--id",
            id,
            "--run",
            &a,
            "--run",
            &b,
            "--commit",
            commit,
            "--at",
            "t",
        ])
    }
}

#[test]
fn patch_flow_from_work_to_record() {
    let _serial = serial();
    let f = Flow::new();

    // 1. The baseline record.
    let (b1, b2) = (f.p("b1.json"), f.p("b2.json"));
    for out in [&b1, &b2] {
        f.ok(&["score", "toy", "--baseline", "--out", out]);
    }
    let r = f.json(&[
        "record", "toy", "--stage", "baseline", "--run", &b1, "--run", &b2, "--commit", "c0",
        "--by", "baseline", "--at", "t",
    ]);
    assert_eq!(r["entry"]["status"], "baseline", "{r}");
    assert_eq!(r["entry"]["submission"], "baseline", "{r}");
    f.commit("record baseline");

    // (c) Patch mode has no "score the checkout as it is": no flags means work/<slug>/.
    let err = f.refused(&["score", "toy", "--out", &f.p("x.json")]);
    assert!(err.contains("no work/toy/ yet"), "{err}");

    // 2. Work, edit, patch.
    f.make_patch("bob-forty", "40\n", "forty");

    // 3. The PR, gated as its author, as nobody and as somebody else.
    let head = f.pr_branch("pr-1");
    let (ok, g) = f.gate(&head, None, "no-actor");
    assert!(ok, "{g}");
    assert_eq!(g["ok"], true, "{g}");
    assert_eq!(g["submission"], "bob-forty", "{g}");
    // Under GitHub Actions a gate without --actor is refused: ownership would go unchecked.
    let (ok, g) = f.gate_with(&head, None, "ci-no-actor", &[("GITHUB_ACTIONS", "true")]);
    assert!(!ok, "{g}");
    assert_eq!(g["ok"], false, "{g}");
    assert!(g["errors"].to_string().contains("--actor"), "{g}");
    assert!(!f.out("sub-ci-no-actor").exists());
    let (ok, g) = f.gate(&head, Some("mallory"), "mallory");
    assert!(!ok, "{g}");
    assert_eq!(g["ok"], false, "{g}");
    let errors = g["errors"].to_string();
    assert!(errors.contains("must start with `mallory-`"), "{g}");

    // 4. Score and record the PR.
    let r = f.pr_stage(&head, "1", "1");
    assert_eq!(r["entry"]["status"], "valid_claim_better", "{r}");
    assert_eq!(r["remove"], Value::Null, "{r}");
    f.commit("record pr 1");

    // 5. Land it: the drain sees it.
    let landing = f.land("pr-1", "bob-forty");
    assert_eq!(f.pending()["pending"], serde_json::json!(["bob-forty"]));

    // 6. The drain decides it, crediting the PR's author.
    let r = f.promotion("bob-forty", &landing);
    assert_eq!(r["entry"]["status"], "promoted", "{r}");
    assert_eq!(r["entry"]["by"], "bob", "{r}");
    assert_eq!(r["entry"]["pr"], 1, "{r}");
    assert_eq!(r["remove"], Value::Null, "{r}");
    f.commit("promote bob-forty");

    // 7. Nothing left.
    assert_eq!(f.pending()["pending"], serde_json::json!([]));

    // 8. A patch the verifier rejects, landed and decided the same way.
    f.make_patch("bob-bad", "200\n", "too big");
    let head = f.pr_branch("pr-2");
    let r = f.pr_stage(&head, "2", "2");
    assert_eq!(r["entry"]["status"], "rejected", "{r}");
    assert_eq!(r["remove"], Value::Null, "{r}");
    f.commit("record pr 2");
    let landing = f.land("pr-2", "bob-bad");
    assert_eq!(f.pending()["pending"], serde_json::json!(["bob-bad"]));
    let r = f.promotion("bob-bad", &landing);
    assert_eq!(r["entry"]["status"], "rejected", "{r}");
    assert_eq!(
        r["remove"], "challenges/toy/submissions/bob-bad.patch",
        "{r}"
    );
    f.git(&["rm", "-q", "challenges/toy/submissions/bob-bad.patch"]);
    f.commit("reject bob-bad");
    assert_eq!(f.pending()["pending"], serde_json::json!([]));

    // (b) The decided id cannot come back in a new PR.
    f.make_patch("bob-bad", "30\n", "again");
    let head = f.pr_branch("pr-3");
    let (ok, g) = f.gate(&head, Some("bob"), "3");
    assert!(!ok, "{g}");
    assert!(g["errors"].to_string().contains("already used"), "{g}");

    // 9. The feed.
    let site = f.p("site");
    f.ok(&[
        "feed",
        "--root",
        "challenges",
        "--out",
        &site,
        "--base-url",
        "http://x",
        "--at",
        "t",
    ]);
    assert!(f.out("site/feeds/toy.json").is_file());

    // 10. The builder's internal commands say what is missing.
    let err = f.refused(&["rank"]);
    assert!(err.contains("candidates"), "{err}");
    let err = f.refused(&["site", "--out", &f.p("internal")]);
    assert!(err.contains("candidates"), "{err}");
}

/// Records the baseline, then lands and promotes `alice-fast` (answer 40).
fn promoted_alice(f: &Flow) {
    let (b1, b2) = (f.p("b1.json"), f.p("b2.json"));
    for out in [&b1, &b2] {
        f.ok(&["score", "toy", "--baseline", "--out", out]);
    }
    f.json(&[
        "record", "toy", "--stage", "baseline", "--run", &b1, "--run", &b2, "--commit", "c0",
        "--by", "baseline", "--at", "t",
    ]);
    f.commit("record baseline");
    f.make_patch("alice-fast", "40\n", "forty");
    let landing = f.commit("land alice-fast");
    let r = f.promotion("alice-fast", &landing);
    assert_eq!(r["entry"]["status"], "promoted", "{r}");
    f.commit("promote alice-fast");
}

fn tree_files(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel = p.strip_prefix(base).unwrap().display().to_string();
                out.push((rel, std::fs::read(&p).unwrap()));
            }
        }
    }
    let mut v = vec![];
    walk(root, root, &mut v);
    v.sort();
    v
}

#[test]
fn export_writes_the_record_tree_and_one_json_line() {
    let _serial = serial();
    let f = Flow::new();
    promoted_alice(&f);
    let work = PathBuf::from(f.ok(&["work", "toy", "--from", "record", "--force"]).trim());
    let out = f.p("exp");
    let stdout = f.ok(&["export", "toy", "--from", "record", "--out", &out]);
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    let j: Value = serde_json::from_str(stdout.trim()).unwrap();
    let sha = f.git(&["hash-object", "challenges/toy/submissions/alice-fast.patch"]);
    assert_eq!(j["slug"], "toy", "{j}");
    assert_eq!(j["id"], "alice-fast", "{j}");
    assert_eq!(j["patch_sha"], sha, "{j}");
    assert_eq!(tree_files(Path::new(&out)), tree_files(&work));
    // The default is the record.
    let out2 = f.p("exp2");
    let j2 = f.json(&["export", "toy", "--out", &out2]);
    assert_eq!(j2["id"], "alice-fast", "{j2}");
}

#[test]
fn export_baseline_prints_null_patch_sha() {
    let _serial = serial();
    let f = Flow::new();
    let out = f.p("exp");
    let j = f.json(&["export", "toy", "--from", "baseline", "--out", &out]);
    assert_eq!(j["id"], "baseline", "{j}");
    assert_eq!(j["patch_sha"], Value::Null, "{j}");
    assert_eq!(std::fs::read(f.out("exp/answer")).unwrap(), b"50\n");
}

#[test]
fn export_refuses_a_non_empty_out() {
    let _serial = serial();
    let f = Flow::new();
    let out = f.out("exp");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("keep"), "mine").unwrap();
    let o = f.run(&["export", "toy", "--from", "baseline", "--out", &f.p("exp")]);
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty());
    assert_eq!(std::fs::read(out.join("keep")).unwrap(), b"mine");
    assert!(!out.join("answer").exists());
}

#[test]
fn export_refuses_a_record_whose_patch_changed() {
    let _serial = serial();
    let f = Flow::new();
    promoted_alice(&f);
    let patch = f.repo.join("challenges/toy/submissions/alice-fast.patch");
    let mut b = std::fs::read(&patch).unwrap();
    b.push(b'\n');
    std::fs::write(&patch, b).unwrap();
    let out = f.p("exp");
    let o = f.run(&["export", "toy", "--out", &out]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("has changed since it was promoted"));
    assert!(!f.out("exp").exists() || tree_files(&f.out("exp")).is_empty());
}

/// `cb patch` computes tree ids against a temporary object database; it leaves nothing
/// behind in `$TMPDIR`.
#[test]
fn patch_leaves_nothing_in_tmpdir() {
    let _serial = serial();
    let f = Flow::new();
    f.make_patch("alice-first", "40\n", "lower");
    let left: Vec<_> = std::fs::read_dir(f.tmp.join("tmp"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "left in TMPDIR: {left:?}");
}

/// `cb score <slug>` with no flags scores `work/<slug>/` as `cb patch` + `--patch` would,
/// says so on stderr, and leaves nothing in `$TMPDIR`.
#[test]
fn score_without_flags_scores_the_work_tree() {
    let _serial = serial();
    let f = Flow::new();
    // `cb work` points at the flow: edit, `cb score`, then `cb submit`.
    let o = f.run(&["work", "toy"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{err}");
    assert!(
        err.contains(
            "Edit the files there, then run `cb score toy`; when it is good, \
             `cb submit toy --summary \"…\"`."
        ) && !err.contains("cb patch"),
        "{err}"
    );
    std::fs::write(f.repo.join("work/toy/answer"), "42").unwrap(); // the edit make_patch makes
    let o = f.run(&["score", "toy", "--out", &f.p("work.json")]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{err}");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["status"], "valid");
    assert_eq!(v["value"], 42.0);
    assert!(err.contains("scored work/toy/: valid 42×"), "{err}");
    assert_eq!(f.file_json(&f.out("work.json")), v);
    let left: Vec<_> = std::fs::read_dir(f.tmp.join("tmp"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "left in TMPDIR: {left:?}");
    // No patch was written into submissions/.
    assert!(!f.repo.join("challenges/toy/submissions").exists());
    let by_patch = f.json(&[
        "score",
        "toy",
        "--out",
        &f.p("patch.json"),
        "--patch",
        &f.make_patch("alice-x", "42", "s"),
    ]);
    assert_eq!(v["value"], by_patch["value"]);
}

#[test]
fn score_without_flags_and_without_work_says_run_cb_work() {
    let _serial = serial();
    let f = Flow::new();
    let e = f.refused(&["score", "toy"]);
    assert!(
        e.contains("no work/toy/") && e.contains("cb work toy"),
        "{e}"
    );
}

/// An unedited work tree is refused in one line, not scored as the baseline.
#[test]
fn score_without_flags_and_without_edits_says_no_changes() {
    let _serial = serial();
    let f = Flow::new();
    f.ok(&["work", "toy"]);
    let e = f.refused(&["score", "toy", "--out", &f.p("x.json")]);
    assert!(e.contains("no changes"), "{e}");
    assert_eq!(e.trim_end().lines().count(), 1, "{e}");
    assert!(!f.out("x.json").exists());
}

/// The work tree's patch is materialised like any other, so the policy refuses it before
/// anything of the challenge's runs.
#[test]
fn score_from_work_applies_the_haskell_policy() {
    let _serial = serial();
    let f = Flow::new();
    let built = f.out("built");
    let ch = f.repo.join("challenges/toy");
    let spec = SPEC
        .replace(
            "editable = [\"answer\"]",
            "editable = [\"answer\", \"src/\"]",
        )
        .replace("max_tree_bytes = 64", "max_tree_bytes = 4096")
        .replace(
            "[commands]\n",
            &format!(
                "[haskell]\nsrc = [\"src\"]\n\n[commands]\nbuild = \"touch '{}'\"\n",
                built.display()
            ),
        );
    std::fs::write(ch.join("challenge.toml"), spec).unwrap();
    std::fs::create_dir_all(ch.join("baseline/src")).unwrap();
    std::fs::write(ch.join("baseline/src/M.hs"), "module M where\nx = 1\n").unwrap();
    f.commit("haskell");
    f.ok(&["work", "toy"]);
    let module = f.repo.join("work/toy/src/M.hs");

    std::fs::write(&module, "module M where\nimport System.IO.Unsafe\nx = 1\n").unwrap();
    let e = f.refused(&["score", "toy", "--out", &f.p("x.json")]);
    assert!(e.contains("haskell policy: src/M.hs: "), "{e}");
    assert!(!built.exists(), "the build ran on a refused tree");
    assert!(!f.out("x.json").exists());

    // The control: an allowed edit is scored, and its build does run.
    std::fs::write(&module, "module M where\n{-# INLINE x #-}\nx = 1\n").unwrap();
    f.ok(&["score", "toy", "--out", &f.p("x.json")]);
    assert!(built.exists());
}

#[test]
fn version_flag_prints_the_crate_version() {
    let _serial = serial();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cb"))
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        concat!("cb ", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(env!("CARGO_PKG_VERSION"), "0.6.5");
}

/// Every test in this binary holds this lock for its whole run. On Linux,
/// `execve` of a file that some process still has open for writing fails
/// with ETXTBSY ("Text file busy"). A test writes its stand-in executables
/// and then runs them; if another test thread forks (any `Command::spawn`)
/// while the file is open for writing, the child holds a copy of that
/// descriptor until its own exec, and an exec of the stand-in in that window
/// fails. Writing to a temp name and renaming does not help: the inherited
/// descriptor is on the same inode. Holding one lock from before the first
/// write until every spawned process has exited means no fork in this
/// binary can overlap a write. (macOS has no ETXTBSY for scripts, so this
/// showed only on Linux CI.)
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}
