//! A dry run of `differential/run-ci.sh` against FAKE Haskell executables:
//! every branch of its log and exit status (agree, mismatch, rust-stricter,
//! rust-laxer, an evaluator panic, Haskell output it cannot read, a Haskell
//! exit status other than 0 or 1, a timeout, an expectation contradicted or
//! uncheckable, "unknown" never failing). The real Haskell executable is
//! never fetched or run.
//!
//! The judge's `differential` runs only the pinned executable on x86_64
//! Linux, so the script is given a stand-in judge: `import` is the real
//! judge's, and `differential` prints a report that the REAL
//! `differential::run` produced in this test, on the real program, against a
//! fake executable (a `#!/bin/sh` script printing the documented output). The
//! script's own direct runs (version, raw sample, a probe whose executable
//! exited 3) use another fake, accepted through CB_UPLC_RUN_CI_TEST_SHA256.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use uplc_kit::costs::mainnet;
use uplc_kit::differential::{exit_code, pinned, run, Pin};
use uplc_kit::eval::{apply, evaluate_cases};
use uplc_kit::program::{read_program, with_programs, Checked};

const KIT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
const JUDGE: &str = env!("CARGO_BIN_EXE_uplc-judge");
const BASE: &str = "01010022337006eb4008cdc01bad00148001";

fn differential_dir() -> PathBuf {
    Path::new(KIT).join("differential")
}

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let p = std::env::temp_dir().join(format!("uplc-run-ci-dry-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Dir(p)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_exec(path: &Path, text: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// The real judge's `import`: textual program to hex.
fn import(uplc: &str, dir: &Path, name: &str) -> Checked {
    let src = dir.join(format!("{name}.uplc"));
    let out = dir.join(format!("{name}.hex"));
    std::fs::write(&src, uplc).unwrap();
    let st = Command::new(JUDGE)
        .args([
            "import",
            src.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(st.status.success(), "{st:?}");
    read_program(&std::fs::read(&out).unwrap(), &mainnet().unwrap()).unwrap()
}

/// A scenario: a divergence probe (or agreement program), what the fake
/// executable does with it, and the expectation listed for it.
struct Probe {
    row: u8,
    label: &'static str,
    program: String,
    /// The fake's body (shell builtins only: it runs with an empty
    /// environment); `{cpu}`/`{mem}` become our evaluator's budget.
    fake: &'static str,
    expect: &'static str,
    timeout: Duration,
}

const SECS: Duration = Duration::from_secs(10);

/// Generates the reports the stand-in judge prints: the real `run` on the
/// real program against that probe's fake executable.
fn generate_reports(probes: &[Probe], work: &Path, reports: &Path) {
    let costs = mainnet().unwrap();
    for p in probes {
        let checked = import(&p.program, work, p.label);
        let ours = evaluate_cases(&checked, None, &[vec![]], &costs, costs.eval_cap()).unwrap();
        let body = p
            .fake
            .replace("{cpu}", &ours[0].used.cpu.to_string())
            .replace("{mem}", &ours[0].used.mem.to_string());
        let exe = work.join(format!("fake-{}", p.label));
        let sha = write_exec(&exe, &format!("#!/bin/sh\n{body}\n"));
        let pin = Pin {
            sha256: sha,
            ..pinned()
        };
        let cases = vec![("probe".to_string(), vec![])];
        let report = run(&checked, None, &cases, &exe, &pin, &costs, p.timeout).unwrap();
        std::fs::write(
            reports.join(format!("{}.json", p.label)),
            report.to_string(),
        )
        .unwrap();
        std::fs::write(
            reports.join(format!("{}.exit", p.label)),
            exit_code(&report).to_string(),
        )
        .unwrap();
    }
}

/// A copy of differential/ holding the given probes and agreement programs,
/// a stand-in judge, and the fake for the script's direct runs. Returns
/// (script, stand-in judge, direct fake, its sha256).
fn layout(d: &Path, probes: &[Probe], agreement: &[Probe]) -> (PathBuf, PathBuf, PathBuf, String) {
    let copy = d.join("differential");
    for sub in ["divergence", "programs", "probes", "sample"] {
        std::fs::create_dir_all(copy.join(sub)).unwrap();
    }
    for f in [
        "run-ci.sh",
        "report.pl",
        "uplc.pin",
        "sample/base-case-a.uplc",
        "sample/base-case-e.uplc",
    ] {
        std::fs::copy(differential_dir().join(f), copy.join(f)).unwrap();
    }
    std::fs::write(
        copy.join("toy-cases.json"),
        r#"{"cases": [{"id": "probe", "args": []}]}"#,
    )
    .unwrap();
    let mut list = String::from("# test expectations\n\n");
    for p in probes {
        std::fs::write(
            copy.join(format!("divergence/{}.uplc", p.label)),
            &p.program,
        )
        .unwrap();
        list.push_str(&format!("{} {} {}\n", p.row, p.label, p.expect));
    }
    std::fs::write(copy.join("divergence-probes.txt"), list).unwrap();

    let work = d.join("work");
    let reports = d.join("reports");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&reports).unwrap();
    generate_reports(probes, &work, &reports);
    generate_reports(agreement, &work, &reports);
    for p in agreement {
        let checked = import(&p.program, &work, p.label);
        std::fs::write(
            copy.join(format!("programs/{}.flat.hex", p.label)),
            hex::encode(&checked.flat),
        )
        .unwrap();
    }

    let judge = d.join("stand-in-judge");
    write_exec(
        &judge,
        &format!(
            "#!/bin/sh\n\
             case \"$1\" in import) exec '{JUDGE}' \"$@\";; esac\n\
             prog=''\n\
             while [ $# -gt 0 ]; do case $1 in --program) prog=$2; shift;; esac; shift; done\n\
             label=$(basename \"$prog\" .hex); label=${{label%.flat}}\n\
             cat '{r}'/\"$label\".json; echo\n\
             exit $(cat '{r}'/\"$label\".exit)\n",
            r = reports.display()
        ),
    );
    // The script's direct runs, dispatched on the file name (builtins only).
    let direct = d.join("direct-uplc");
    let sha = write_exec(
        &direct,
        "#!/bin/sh\n\
         case \"$1\" in --version) echo 'fake uplc 0.0 for run-ci tests'; exit 0;; esac\n\
         case \"$3\" in\n\
         base-case-a.flat) echo '(con integer 5)'; echo 'CPU budget:    548004'; echo 'Memory budget: 2068'; exit 0;;\n\
         base-case-e.flat) echo 'An error has occurred:' >&2; echo 'CPU budget:    20844'; echo 'Memory budget: 132'; exit 1;;\n\
         *exit-3*) echo 'boom from the direct run' >&2; exit 3;;\n\
         esac\n\
         echo \"unexpected direct run: $*\" >&2; exit 9\n",
    );
    (copy.join("run-ci.sh"), judge, direct, sha)
}

struct Ran {
    code: i32,
    log: String,
    summary: Value,
    step_summary: String,
}

fn run_script(d: &Path, script: &Path, judge: &Path, direct: &Path, sha: &str) -> Ran {
    let step = d.join("step-summary.md");
    let _ = std::fs::remove_file(&step);
    let out = Command::new("bash")
        .arg(script)
        .args([direct.to_str().unwrap(), judge.to_str().unwrap()])
        .env("CB_UPLC_RUN_CI_TEST_SHA256", sha)
        .env("GITHUB_STEP_SUMMARY", &step)
        .output()
        .unwrap();
    let log = String::from_utf8(out.stdout).unwrap();
    let summary: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    for line in log.lines() {
        assert!(
            line.len() <= 320 || line.starts_with('{'),
            "long line: {line}"
        );
        assert!(
            line.bytes().all(|b| (0x20..=0x7e).contains(&b)),
            "not printable ASCII: {line:?}"
        );
    }
    Ran {
        code: out.status.code().unwrap(),
        log,
        summary,
        step_summary: std::fs::read_to_string(&step).unwrap_or_default(),
    }
}

/// The line that starts with `prefix`, or a panic showing the log.
fn line<'a>(log: &'a str, prefix: &str) -> &'a str {
    log.lines()
        .find(|l| l.starts_with(prefix))
        .unwrap_or_else(|| panic!("no line starting {prefix:?} in:\n{log}"))
}

const VALUE: &str = "(program 1.1.0 (con integer 7))";
const ERROR: &str = "(program 1.1.0 (error))";
const SLICE_2P64: &str = "(program 1.1.0 [[[(builtin sliceByteString) (con integer 18446744073709551616)] (con integer 1)] (con bytestring #0000)])";

fn ok_with(result: &'static str) -> &'static str {
    // Leaked: a scenario table of 'static strs.
    Box::leak(
        format!("echo '{result}'; echo 'CPU budget:    {{cpu}}'; echo 'Memory budget: {{mem}}'")
            .into_boxed_str(),
    )
}
const FAILED_EVALUATED: &str =
    "echo 'An error has occurred:' >&2; echo 'CPU budget:    1'; echo 'Memory budget: 1'; exit 1";

fn probe(
    row: u8,
    label: &'static str,
    program: &str,
    fake: &'static str,
    expect: &'static str,
) -> Probe {
    Probe {
        row,
        label,
        program: program.to_string(),
        fake,
        expect,
        timeout: SECS,
    }
}

#[test]
fn every_branch_of_the_divergence_probes_and_the_log() {
    let d = Dir::new("branches");
    let mut probes = vec![
        // Both fail: agree, as expected.
        probe(4, "4-both-fail", ERROR, FAILED_EVALUATED, "agree"),
        // Same value, same budget: agree, unknown (a warning).
        probe(
            5,
            "5-same-value",
            VALUE,
            ok_with("(con integer 7)"),
            "unknown",
        ),
        // Ours errors, Haskell returns a value, but rust-laxer was expected.
        probe(
            1,
            "1-stricter",
            ERROR,
            ok_with("(con integer 1)"),
            "rust-laxer",
        ),
        // Ours returns, Haskell fails.
        probe(1, "1-laxer", VALUE, FAILED_EVALUATED, "unknown"),
        // Both return, different values.
        probe(
            2,
            "2-mismatch",
            VALUE,
            ok_with("(con integer 8)"),
            "unknown",
        ),
        // Our evaluator panics (row 3's slice): reported as its outcome.
        probe(
            3,
            "3-panic",
            SLICE_2P64,
            ok_with("(con bytestring #)"),
            "unknown",
        ),
        // Haskell's output cannot be read: not compared, raw shown; an
        // expectation that cannot be checked is exit 2.
        probe(
            6,
            "6-unparsed",
            VALUE,
            "echo 'Result: 7 (format changed)'",
            "agree",
        ),
        // Haskell exits 3: infra in the judge; the script runs it directly.
        probe(6, "6-exit-3", VALUE, "echo 'boom' >&2; exit 3", "unknown"),
        // A timeout ends the divergence section.
        Probe {
            timeout: Duration::from_millis(500),
            ..probe(2, "2-hangs", VALUE, "while :; do :; done", "unknown")
        },
        probe(
            2,
            "2-after-timeout",
            VALUE,
            ok_with("(con integer 7)"),
            "agree",
        ),
    ];
    let agreement = vec![probe(1, "agrees", VALUE, ok_with("(con integer 7)"), "")];
    let (script, judge, direct, sha) = layout(&d.0, &probes, &agreement);
    let r = run_script(&d.0, &script, &judge, &direct, &sha);
    let log = &r.log;

    // 1. The executable, and its version.
    assert!(log.contains(&format!("  sha256: {sha}")), "{log}");
    assert!(log.contains("  --version: exit status 0"), "{log}");
    assert!(
        log.contains("    | fake uplc 0.0 for run-ci tests"),
        "{log}"
    );
    // 2. The raw sample: the command line, exit status and full output.
    assert!(log.contains(&format!(
        "    {} evaluate -i base-case-a.flat --if flat --counting --builtin-semantics-variant E",
        direct.display()
    )));
    assert!(log.contains("    | CPU budget:    548004"), "{log}");
    assert!(log.contains("    | An error has occurred:"), "{log}");
    assert!(log.contains("  exit status: 1\n"), "{log}");

    // 3. One line per probe, in the listed order.
    let order: Vec<&str> = log
        .lines()
        .filter_map(|l| l.strip_prefix("divergence row "))
        .map(|l| l.split(':').next().unwrap())
        .collect();
    let want: Vec<String> = probes
        .iter()
        .map(|p| format!("{} {}", p.row, p.label))
        .collect();
    assert_eq!(order, want);
    let probe_line = |label: &str| line(log, &format!("divergence row {}", label));
    assert!(probe_line("4 4-both-fail").contains(
        "rust error error-term | haskell failed (evaluated: cpu 1, mem 1) | observed agree | expect agree"
    ));
    assert!(probe_line("5 5-same-value").contains("haskell value (con integer 7) (cpu "));
    assert!(probe_line("5 5-same-value").ends_with("| observed agree | expect unknown"));
    assert!(probe_line("1 1-stricter").ends_with("| observed rust-stricter | expect rust-laxer"));
    assert!(probe_line("1 1-laxer").contains("rust value int 7 | haskell failed (evaluated"));
    assert!(probe_line("1 1-laxer").ends_with("| observed rust-laxer | expect unknown"));
    assert!(probe_line("2 2-mismatch")
        .contains("| observed mismatch | expect unknown | results differ"));
    assert!(probe_line("3 3-panic")
        .contains("rust error evaluator-panic | haskell value (con bytestring #)"));
    assert!(probe_line("3 3-panic").contains("| observed rust-stricter |"));
    assert!(probe_line("6 6-unparsed").contains("UNPARSED | observed not-compared | expect agree"));
    assert!(log.contains("    | Result: 7 (format changed)"), "{log}");
    assert!(probe_line("6 6-exit-3")
        .contains("haskell not compared (infra): the Haskell uplc exited with status 3"));
    assert!(log.contains("  exit status: 3\n"), "{log}");
    assert!(log.contains("    | boom from the direct run"), "{log}");
    assert!(probe_line("2 2-hangs").contains("timeout"), "{log}");
    assert!(probe_line("2 2-after-timeout").contains(
        "not run: an earlier divergence probe timed out | observed not-compared | expect agree"
    ));
    // A warning for every unknown, an error for every failed expectation.
    let warnings = log.lines().filter(|l| l.starts_with("::warning ")).count();
    assert_eq!(
        warnings,
        probes.iter().filter(|p| p.expect == "unknown").count()
    );
    assert!(line(log, "::error title=Divergence row 1::1-stricter")
        .contains("observed rust-stricter, expected rust-laxer"));
    assert!(
        line(log, "::error title=Divergence row 6::6-unparsed").contains("observed not-compared")
    );
    assert!(line(log, "::error title=Divergence row 2::2-after-timeout").contains("not-compared"));
    assert!(!log.contains("::error title=Divergence row 4"), "{log}");
    assert!(r.step_summary.contains("| 1 | 1-laxer | value int 7 | failed (evaluated: cpu 1, mem 1) | rust-laxer | unknown |"), "{}", r.step_summary);

    // 4. Agreement: the report line, then the case line.
    assert!(log.contains("-- programs/agrees.flat.hex\n{"), "{log}");
    assert!(log.contains("\n  case probe: agree\n"), "{log}");

    // The contradiction wins: exit 1.
    assert_eq!(r.code, 1, "{log}");
    assert_eq!(r.summary["exit"], 1);
    assert_eq!(r.summary["ok"], false);
    assert_eq!(
        (&r.summary["runs"], &r.summary["agreed"]),
        (&Value::from(1), &Value::from(1))
    );
    let div = &r.summary["divergence"];
    assert_eq!(div["probes"], 10);
    assert_eq!(div["unknown"], 6);
    assert_eq!(div["as_expected"], 1);
    assert_eq!(div["contradicted"], 1);
    assert_eq!(div["uncheckable"], 2);
    assert_eq!(div["stopped_early"], true);

    // Only an uncheckable expectation: exit 2.
    probes.retain(|p| p.label == "6-unparsed");
    let d2 = Dir::new("uncheckable");
    let (script, judge, direct, sha) = layout(&d2.0, &probes, &agreement);
    let r = run_script(&d2.0, &script, &judge, &direct, &sha);
    assert_eq!(
        (r.code, &r.summary["exit"]),
        (2, &Value::from(2)),
        "{}",
        r.log
    );
}

#[test]
fn unknown_expectations_never_fail_and_disagreements_do() {
    // Every probe "unknown", whatever it shows; the agreement run agrees: exit 0.
    let probes = vec![
        probe(
            4,
            "4-stricter",
            ERROR,
            ok_with("(con integer 1)"),
            "unknown",
        ),
        probe(3, "3-panic", SLICE_2P64, FAILED_EVALUATED, "unknown"),
        probe(6, "6-unparsed", VALUE, "echo nothing", "unknown"),
    ];
    let agree = vec![probe(1, "agrees", VALUE, ok_with("(con integer 7)"), "")];
    let d = Dir::new("unknown");
    let (script, judge, direct, sha) = layout(&d.0, &probes, &agree);
    let r = run_script(&d.0, &script, &judge, &direct, &sha);
    assert_eq!(
        (r.code, &r.summary["ok"]),
        (0, &Value::Bool(true)),
        "{}",
        r.log
    );
    assert_eq!(r.summary["divergence"]["unknown"], 3);
    assert!(line(&r.log, "divergence row 3 3-panic").contains("rust error evaluator-panic"));
    assert!(line(&r.log, "divergence row 3 3-panic").contains("| observed agree |"));

    // An agreement run that disagrees: exit 1, the case line and Haskell's output.
    let disagree = vec![probe(1, "differs", VALUE, ok_with("(con integer 8)"), "")];
    let d = Dir::new("disagree");
    let (script, judge, direct, sha) = layout(&d.0, &probes, &disagree);
    let r = run_script(&d.0, &script, &judge, &direct, &sha);
    assert_eq!(r.code, 1, "{}", r.log);
    line(&r.log, "  case probe: DISAGREE: results differ");
    assert!(r.log.contains("    | (con integer 8)"), "{}", r.log);
    assert!(line(
        &r.log,
        "::error title=Differential programs/differs.flat.hex::"
    )
    .contains("results differ"));
}

#[test]
fn the_sample_is_base_applied_to_toy_cases_a_and_e() {
    // sample/*.uplc must be the very programs the judge hands the executable.
    let d = Dir::new("sample");
    let costs = mainnet().unwrap();
    let base = read_program(BASE.as_bytes(), &costs).unwrap();
    for (case, args) in [
        (
            "a",
            vec![
                uplc_kit::data::int(&2.into()),
                uplc_kit::data::int(&3.into()),
            ],
        ),
        (
            "e",
            vec![uplc_kit::data::bytes(&[0]), uplc_kit::data::int(&1.into())],
        ),
    ] {
        let text = std::fs::read_to_string(
            differential_dir().join(format!("sample/base-case-{case}.uplc")),
        )
        .unwrap();
        let sample = import(&text, &d.0, case);
        let applied =
            with_programs(&[&base], move |ps| apply(&ps[0], &args).to_flat().unwrap()).unwrap();
        assert_eq!(sample.flat, applied, "case {case}");
    }
}

#[test]
fn the_divergence_list_matches_the_probe_files_rows_4_and_5_first() {
    let text = std::fs::read_to_string(differential_dir().join("divergence-probes.txt")).unwrap();
    let rows: Vec<(String, String, String)> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            assert_eq!(f.len(), 3, "{l}");
            (f[0].to_string(), f[1].to_string(), f[2].to_string())
        })
        .collect();
    let first: Vec<&str> = rows.iter().take(10).map(|r| r.0.as_str()).collect();
    assert!(first.iter().all(|r| *r == "4" || *r == "5"), "{first:?}");
    let mut files: Vec<String> = std::fs::read_dir(differential_dir().join("divergence"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    let mut listed: Vec<String> = rows.iter().map(|r| format!("{}.uplc", r.1)).collect();
    listed.sort();
    assert_eq!(files, listed);
    for (row, label, expect) in &rows {
        assert!(label.starts_with(&format!("{row}-")), "{label}");
        assert!(["unknown", "agree", "rust-stricter", "rust-laxer"].contains(&expect.as_str()));
    }
    // Every row of THREAT_MODEL's table has a probe on each side of its boundary.
    for row in 1..=6 {
        let r = row.to_string();
        assert!(
            rows.iter().any(|x| x.0 == r && !x.1.ends_with("-control")),
            "row {row}"
        );
        assert!(
            rows.iter().any(|x| x.0 == r && x.1.ends_with("-control")),
            "row {row}"
        );
    }
}

#[test]
fn a_broken_expectations_file_is_exit_2_before_anything_runs() {
    let d = Dir::new("broken");
    let probes = vec![probe(
        4,
        "4-x",
        VALUE,
        ok_with("(con integer 7)"),
        "unknown",
    )];
    let agree = vec![probe(1, "agrees", VALUE, ok_with("(con integer 7)"), "")];
    let (script, judge, direct, sha) = layout(&d.0, &probes, &agree);
    let list = script.with_file_name("divergence-probes.txt");
    let extra = script.with_file_name("divergence/4-y.uplc");
    let attempt = |text: &str, with_extra: bool| {
        std::fs::write(&list, text).unwrap();
        if with_extra {
            std::fs::write(&extra, VALUE).unwrap();
        } else {
            let _ = std::fs::remove_file(&extra);
        }
        let out = Command::new("bash")
            .arg(&script)
            .args([direct.to_str().unwrap(), judge.to_str().unwrap()])
            .env("CB_UPLC_RUN_CI_TEST_SHA256", &sha)
            .env_remove("GITHUB_STEP_SUMMARY")
            .output()
            .unwrap();
        let log = String::from_utf8(out.stdout).unwrap();
        assert_eq!(log.lines().count(), 1, "nothing else runs: {log}");
        let v: Value = serde_json::from_str(&log).unwrap();
        (
            out.status.code().unwrap(),
            v["detail"].as_str().unwrap().to_string(),
        )
    };
    for (text, extra, want) in [
        ("4 4-x maybe\n", false, "expects 'maybe'"),
        ("4 4-x\n", false, "expects ''"),
        ("4 4-x unknown extra\n", false, "more than 3 columns"),
        ("7 7-x unknown\n", false, "row 7 is not 1-6"),
        ("5 4-x unknown\n", false, "does not start with 5-"),
        ("4 4-x unknown\n4 4-x agree\n", false, "listed twice"),
        (
            "4 4-x unknown\n4 4-z unknown\n",
            false,
            "missing divergence/4-z.uplc",
        ),
        ("4 4-x unknown\n", true, "divergence/4-y.uplc is not listed"),
    ] {
        let (code, detail) = attempt(text, extra);
        assert_eq!(code, 2, "{text:?}: {detail}");
        assert!(detail.contains(want), "{text:?}: {detail}");
    }
    // The real pin's sha256 is never accepted as a stand-in's.
    std::fs::write(&list, "4 4-x unknown\n").unwrap();
    let _ = std::fs::remove_file(&extra);
    let out = Command::new("bash")
        .arg(&script)
        .args([direct.to_str().unwrap(), judge.to_str().unwrap()])
        .env("CB_UPLC_RUN_CI_TEST_SHA256", pinned().sha256)
        .env_remove("GITHUB_STEP_SUMMARY")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).contains("may not name the pinned executable"));
}

// ---- the wrapper run (Task 12) ----

#[test]
fn the_wrapper_run_is_the_baseline_inside_the_wrapper_on_wrapper_cases() {
    use uplc_kit::context::SpendContext;
    let d = Dir::new("wrapper");
    // Laid out as in a challenge: <d>/judge/differential, <d>/judge/wrapper,
    // <d>/baseline, and wrapper-cases beside the judge.
    let judge_dir = d.0.join("judge");
    let agree = vec![probe(1, "agrees", VALUE, ok_with("(con integer 7)"), "")];
    let (script, judge, direct, sha) = layout(&judge_dir, &[], &agree);
    let costs = mainnet().unwrap();
    let wrapper_hex = std::fs::read(Path::new(KIT).join("wrapper/wrapper.flat.hex")).unwrap();
    std::fs::create_dir_all(judge_dir.join("wrapper")).unwrap();
    std::fs::write(judge_dir.join("wrapper/wrapper.flat.hex"), &wrapper_hex).unwrap();
    std::fs::create_dir_all(d.0.join("baseline")).unwrap();
    std::fs::write(d.0.join("baseline/program.flat.hex"), format!("{BASE}\n")).unwrap();

    // A stand-in wrapper-cases: one context, and only for `--seed 1`.
    let ctx = SpendContext::minimal(
        Some(uplc_kit::data::int(&2.into())),
        uplc_kit::data::int(&3.into()),
    )
    .to_data();
    let cases_json = format!(
        r#"{{"cases": [{{"id": "w0", "args": [{{"cbor": "{}"}}]}}]}}"#,
        uplc_kit::data::to_cbor_hex(&ctx)
    );
    write_exec(
        &judge_dir.join("wrapper-cases"),
        &format!(
            "#!/bin/sh\n[ \"$*\" = '--seed 1' ] || {{ echo '{{\"error\": \"bad args\"}}'; exit 2; }}\n\
             echo '{cases_json}'\n"
        ),
    );
    // The report the stand-in judge prints for the program "program": the
    // real differential on BASE inside the real wrapper, against a fake that
    // agrees.
    let base = read_program(BASE.as_bytes(), &costs).unwrap();
    let w = read_program(&wrapper_hex, &costs).unwrap();
    let ours = evaluate_cases(
        &base,
        Some(&w),
        &[vec![ctx.clone()]],
        &costs,
        costs.eval_cap(),
    )
    .unwrap();
    let work = judge_dir.join("work");
    let fake = work.join("fake-wrapped");
    let fake_sha = write_exec(
        &fake,
        &format!(
            "#!/bin/sh\necho '(con unit ())'; echo 'CPU budget:    {}'; echo 'Memory budget: {}'\n",
            ours[0].used.cpu, ours[0].used.mem
        ),
    );
    let pin = Pin {
        sha256: fake_sha,
        ..pinned()
    };
    let report = run(
        &base,
        Some(&w),
        &[("w0".to_string(), vec![ctx])],
        &fake,
        &pin,
        &costs,
        SECS,
    )
    .unwrap();
    let reports = judge_dir.join("reports");
    std::fs::write(reports.join("program.json"), report.to_string()).unwrap();
    std::fs::write(reports.join("program.exit"), exit_code(&report).to_string()).unwrap();
    // A judge that logs its arguments, then is the stand-in.
    let logged = judge_dir.join("logging-judge");
    let args_log = d.0.join("judge-args.log");
    write_exec(
        &logged,
        &format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
            args_log.display(),
            judge.display()
        ),
    );

    let r = run_script(&d.0, &script, &logged, &direct, &sha);
    assert_eq!(r.code, 0, "{}", r.log);
    assert!(
        r.log.contains(
            "-- wrapper: baseline/program.flat.hex in wrapper/wrapper.flat.hex on wrapper-cases --seed 1\n{"
        ),
        "{}",
        r.log
    );
    line(&r.log, "  case w0: agree");
    assert_eq!(
        (&r.summary["runs"], &r.summary["agreed"]),
        (&Value::from(2), &Value::from(2))
    );
    let calls = std::fs::read_to_string(&args_log).unwrap();
    let call = calls
        .lines()
        .find(|l| l.contains("--wrapper"))
        .unwrap_or_else(|| panic!("{calls}"));
    let wc = judge_dir.join("differential/../wrapper/wrapper.flat.hex");
    let program = judge_dir.join("differential/../../baseline/program.flat.hex");
    assert!(call.starts_with("differential --raw --program "), "{call}");
    assert!(
        call.contains(&format!("--program {}", program.display())),
        "{call}"
    );
    assert!(
        call.contains(&format!("--wrapper {}", wc.display())),
        "{call}"
    );
    assert!(call.contains("/wc.json --uplc "), "{call}");

    // Without judge/wrapper/: skipped, not a failure; the rest is unchanged.
    std::fs::remove_dir_all(judge_dir.join("wrapper")).unwrap();
    let r = run_script(&d.0, &script, &logged, &direct, &sha);
    assert_eq!(r.code, 0, "{}", r.log);
    line(
        &r.log,
        "-- wrapper: not run: no judge/wrapper/wrapper.flat.hex",
    );
    assert_eq!(r.summary["runs"], 1);
    // wrapper-cases failing: infra, exit 2.
    std::fs::create_dir_all(judge_dir.join("wrapper")).unwrap();
    std::fs::write(judge_dir.join("wrapper/wrapper.flat.hex"), &wrapper_hex).unwrap();
    write_exec(
        &judge_dir.join("wrapper-cases"),
        "#!/bin/sh\necho '{\"error\": \"usage\"}'; exit 2\n",
    );
    let r = run_script(&d.0, &script, &logged, &direct, &sha);
    assert_eq!(r.code, 2, "{}", r.log);
    line(&r.log, "-- wrapper: wrapper-cases failed");
}
