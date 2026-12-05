//! The UPLC kit end to end, through the `cb` binary as released: `cb new --kit uplc` in a
//! repo that holds only `challenges/` (no Cargo workspace, no `kits/`), then preflight, a
//! participant's patch, the gate and the score. Nothing here reads `kits/uplc` from the source
//! tree: everything comes from the files embedded in the binary.
//!
//! The scaffold's `setup.sh` builds the judge (`uplc` 1.1.24 and its dependencies) with cargo.
//! `cargo fetch --locked` needs crates.io, or a cargo registry that already holds every crate in
//! the kit's `judge/Cargo.lock`. The judge is built once into `CB_UPLC_CACHE` (under this
//! target dir's `tmp/`) and reused by every later run, so only the first run is slow.
//!
//! A cold build (empty cache) took 39 s on an M2 with the registry warm; a warm run takes 7 s.
//! Run it alone with `cargo test -p cb --test uplc_kit`. With `CB_REQUIRE_SANDBOX=1` (Linux
//! runners with passwordless sudo, as CI sets) it also scores sandboxed.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SLUG: &str = "toy-uplc";

/// `λa b. a + b` (14 bytes of flat), uppercase, split over two lines, CRLF: a file written by
/// another tool. Layout and case must not change the bytes scored.
const FAST_HEX: &str = "01010022337006EB\r\n4008DD680081\r\n";

/// The kit's toy, from the constraints' table: BASE = 548,004 cpu / 2,068 mem, 18 bytes;
/// FAST = 382,796 / 1,666, 14 bytes. Execution fee (1e-7 lovelace) = mem·577000 + cpu·721:
/// BASE 1,588,346,884, FAST 1,237,277,916. Reference-script fee (Ruling K3) = 15 lovelace per
/// byte of the flat wrapped once as a CBOR bytestring (+1 header byte under 24 bytes): BASE 19 B
/// = 285 lovelace, FAST 15 B = 225 lovelace. Per case, in 1e-7 lovelace: BASE 4,438,346,884,
/// FAST 3,487,277,916; every case costs the same, so the sums' ratio is the per-case ratio.
const FEE_RATIO: f64 = 4_438_346_884.0 / 3_487_277_916.0; // 1.2727253149616768
/// The execution-only ratio, 397086721/309319479.
const EXEC_FEE_RATIO: f64 = 1.2837430163911534;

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
        let tmp = std::env::temp_dir().join(format!("cb-it-uplc-kit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let repo = tmp.join("repo");
        std::fs::create_dir_all(tmp.join("tmp")).unwrap();
        std::fs::create_dir_all(repo.join("challenges")).unwrap();
        std::fs::write(tmp.join("gitconfig"), "").unwrap();
        // `cb work` writes work/ beside challenges/; participants keep it out of git.
        std::fs::write(repo.join(".gitignore"), "work/\n").unwrap();
        let f = Flow { tmp, repo };
        f.git(&["init", "-q", "-b", "main"]);
        f
    }

    fn p(&self, name: &str) -> String {
        self.tmp.join(name).display().to_string()
    }

    /// The child's environment. `GITHUB_ACTIONS` changes what `cb gate` requires, and CI runs
    /// these tests with it set, so it is cleared; so are the variables that would point git at
    /// another repository (a git hook sets them). Every child shares one judge cache, so the
    /// judge is built once per target dir, not once per run.
    fn env(&self, c: &mut Command) {
        c.current_dir(&self.repo)
            .env_remove("GITHUB_ACTIONS")
            .env_remove("GIT_DIR")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_WORK_TREE")
            .env(
                "CB_UPLC_CACHE",
                Path::new(env!("CARGO_TARGET_TMPDIR")).join("uplc-judge-cache"),
            )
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
        let mut c = Command::new(env!("CARGO_BIN_EXE_cb"));
        c.args(args);
        self.env(&mut c);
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

    fn file_json(&self, path: &str) -> Value {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}: {text}"))
    }

    /// `cb score` with `args`; returns the claim it wrote.
    fn score(&self, args: &[&str], out: &str) -> Value {
        let path = self.p(out);
        let mut all = vec!["score", SLUG];
        all.extend(args);
        all.extend(["--out", &path]);
        self.ok(&all);
        self.file_json(&path)
    }
}

/// The preflight check named `name`: (status, detail).
fn check<'a>(pf: &'a Value, name: &str) -> (&'a str, &'a str) {
    let c = pf["checks"]
        .as_array()
        .unwrap_or_else(|| panic!("no checks: {pf}"))
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no check {name:?}: {pf}"));
    (
        c["status"].as_str().unwrap(),
        c["detail"].as_str().unwrap_or(""),
    )
}

/// A valid claim of FAST: the K3 ratio and FAST's size.
fn assert_fast(s: &Value) {
    assert_eq!(s["status"], "valid", "{s}");
    let m = &s["metrics"];
    let fee = m["fee_ratio"].as_f64().unwrap_or_else(|| panic!("{s}"));
    assert!((fee - FEE_RATIO).abs() < 1e-12, "fee_ratio {fee}: {s}");
    let exec = m["exec_fee_ratio"]
        .as_f64()
        .unwrap_or_else(|| panic!("{s}"));
    assert!(
        (exec - EXEC_FEE_RATIO).abs() < 1e-12,
        "exec_fee_ratio {exec}: {s}"
    );
    assert_eq!(m["script_bytes"], 14, "{s}");
    assert_eq!(m["ref_script_fee_lovelace"].as_f64(), Some(225.0), "{s}");
    // Reported, never ranked: FAST inside the kit's toy wrapper (Task 12).
    // Execution 9,116 mem / 2,783,127 cpu = 726.6566567 lovelace; plus the
    // reference-script fee of FAST (15 B × 15 = 225) and of the 62-byte
    // wrapper (64 B × 15 = 960): 1,911.6566567.
    let wrapped = m["fidelity_wrapper_fee"]
        .as_f64()
        .unwrap_or_else(|| panic!("{s}"));
    assert!((wrapped - 1_911.6566567).abs() < 1e-9, "{s}");
    let wrapped_exec = m["fidelity_wrapper_exec_fee"]
        .as_f64()
        .unwrap_or_else(|| panic!("{s}"));
    assert!((wrapped_exec - 726.6566567).abs() < 1e-9, "{s}");
    assert!(m.get("fidelity_wrapper_error").is_none(), "{s}");
}

#[test]
fn uplc_kit_scaffold_preflight_and_submission() {
    let f = Flow::new();

    // 1. Scaffold from the embedded kit.
    f.ok(&["new", SLUG, "--family", "resource", "--kit", "uplc"]);
    let ch = f.repo.join("challenges").join(SLUG);
    assert!(ch.join("KIT_VERSION").is_file());
    f.commit("scaffold");

    // 2. Preflight.
    let pf_dir = f.p("pf");
    let o = f.run(&["preflight", SLUG, "--out", &pf_dir]);
    let pf_path = format!("{pf_dir}/{SLUG}.json");
    // A crash writes no report: show how cb exited before reading one.
    let pf: Value = match std::fs::read_to_string(&pf_path)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(pf) => pf,
        Err(e) => panic!(
            "cb preflight ({}) left no readable report at {pf_path}: {e}\n{}{}",
            o.status,
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        ),
    };
    if let Some(setup) = pf["checks"]
        .as_array()
        .and_then(|c| c.iter().find(|c| c["name"] == "setup"))
    {
        panic!(
            "the scaffold's setup.sh failed: {setup}\nIts detail says which step. A \
             `cargo fetch --locked` failure needs crates.io, or a cargo registry that already \
             holds every crate of the kit's judge/Cargo.lock (warm ~/.cargo/registry); a \
             toolchain failure needs rustup or Rust at judge/rust-toolchain.toml's version."
        );
    }
    assert!(
        o.status.success(),
        "cb preflight failed:\n{}{}\n{pf}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    eprintln!("preflight checks: {}", pf["checks"]);
    assert_eq!(pf["blocked"], false, "{pf}");
    let fails: Vec<_> = pf["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["status"] == "fail")
        .collect();
    assert!(fails.is_empty(), "failing checks: {fails:?}");
    for name in [
        "broken: off-by-one",
        "broken: partial",
        "broken: constant",
        "determinism",
        "salted inputs",
        "baseline passes",
    ] {
        assert_eq!(check(&pf, name).0, "pass", "{name}: {pf}");
    }
    let (status, detail) = check(&pf, "baseline scores");
    assert_eq!(status, "pass", "{pf}");
    assert!(detail.contains("fee_ratio = 1 "), "{detail}");
    let (status, detail) = check(&pf, "kit placeholders");
    assert_eq!(status, "warn", "{pf}");
    assert!(detail.contains("[KIT-TOY]"), "{detail}");
    // The toy wrapper is toy text too.
    assert!(detail.contains("judge/wrapper/wrapper.uplc"), "{detail}");
    // Preflight works on copies: the scaffold gains no build output.
    assert!(!ch.join("judge/bin").exists() && !ch.join("judge/target").exists());

    // 3. Open the challenge; a participant writes FAST as another tool would and makes a patch.
    let spec = ch.join("challenge.toml");
    let text = std::fs::read_to_string(&spec).unwrap();
    let opened = text.replacen("status    = \"draft\"", "status    = \"open\"", 1);
    assert_ne!(opened, text, "no draft status line in {text}");
    std::fs::write(&spec, opened).unwrap();
    f.commit("open toy-uplc");
    let work = PathBuf::from(f.ok(&["work", SLUG]).trim());
    assert!(work.ends_with(format!("work/{SLUG}")), "{}", work.display());
    std::fs::write(work.join("program.flat.hex"), FAST_HEX).unwrap();
    let patch = f.ok(&[
        "patch",
        SLUG,
        "--id",
        "bob-fast",
        "--summary",
        "drop the + 0",
    ]);
    assert!(
        patch
            .trim()
            .ends_with(&format!("challenges/{SLUG}/submissions/bob-fast.patch")),
        "{patch}"
    );

    // 4. The PR, gated as its author.
    f.git(&["checkout", "-q", "-b", "pr-1"]);
    let head = f.commit("bob-fast");
    f.git(&["checkout", "-q", "main"]);
    let (sub, gate) = (f.p("sub"), f.p("gate.json"));
    let o = f.run(&[
        "gate", "--base", "main", "--head", &head, "--actor", "bob", "--out", &sub, "--json", &gate,
    ]);
    let g = f.file_json(&gate);
    assert!(o.status.success(), "{g}");
    assert_eq!(g["ok"], true, "{g}");
    assert_eq!(g["mode"], "patch", "{g}");

    // 5. Score it.
    let s = f.score(&["--submission", &sub], "s.json");
    assert_fast(&s);
    eprintln!("score metrics: {}", s["metrics"]);

    // 6. Sandboxed (verify and bench as `nobody`, no network): the same metrics.
    if std::env::var("CB_REQUIRE_SANDBOX").is_ok_and(|v| v == "1") {
        let s2 = f.score(&["--submission", &sub, "--sandbox"], "s2.json");
        assert_eq!(s2["sandboxed"], true, "{s2}");
        assert_eq!(s2["status"], "valid", "{s2}");
        assert_eq!(s2["metrics"], s["metrics"], "{s2}");
    } else {
        eprintln!("sandboxed score not run (set CB_REQUIRE_SANDBOX=1 on Linux)");
    }

    // 7. A broken patch from the kit is not valid, and for the verifier's reason.
    let r = f.score(
        &[
            "--patch",
            &format!("challenges/{SLUG}/preflight/broken/off-by-one.patch"),
        ],
        "r.json",
    );
    assert_ne!(r["status"], "valid", "{r}");
    assert_eq!(r["status"], "rejected", "{r}");
    assert_eq!(r["reason"], "verify failed", "{r}");
    assert!(
        r["verify"]["detail"]
            .as_str()
            .is_some_and(|d| d.contains("expected 5, got 6")),
        "{r}"
    );
}
