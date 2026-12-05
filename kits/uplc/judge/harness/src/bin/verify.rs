//! `verify`: checks `candidate/program.flat.hex` (relative to the working
//! directory) on the challenge's verify cases for the seed in `CB_SEED`.
//!
//! Prints exactly one JSON object on one line, on every path:
//! - exit 0: `{"ok": true, "detail": "38 cases passed: …", "cases": 38}`;
//! - exit 1, the candidate failed: `{"ok": false, "detail": "<class>[i]: …", "cases": n}`,
//!   `{"ok": false, "detail": "program refused (<code>): <detail>"}`, or
//!   `{"ok": false, "detail": "time limit exceeded at <class>[i]"}`;
//! - exit 2, not the candidate's fault: `{"ok": false, "infra": true, "detail": "…"}`
//!   (no or a bad `CB_SEED`, a missing file, a cost-model error, a case
//!   argument past a node limit, a judge fault).

use harness::{iface, label, quiet_panics, read_program_file, seed_from_env, FileError, CANDIDATE};
use serde_json::{json, Value};
use std::panic::{self, AssertUnwindSafe};
use uplc_kit::costs;
use uplc_kit::watchdog::{self, Progress};

fn infra(detail: impl Into<String>) -> (u8, Value) {
    (
        2,
        json!({"ok": false, "infra": true, "detail": detail.into()}),
    )
}

fn run() -> (u8, Value) {
    let seed = match seed_from_env() {
        Ok(s) => s,
        Err(e) => return infra(e),
    };
    let costs = match costs::mainnet() {
        Ok(c) => c,
        Err(e) => return infra(format!("cost model: {e}")),
    };
    let hex = match read_program_file(CANDIDATE) {
        Ok(h) => h,
        Err(FileError::Unreadable(e)) => return infra(e),
        Err(FileError::TooLarge(r)) => {
            let detail = format!("program refused ({}): {}", r.code, r.detail);
            return (1, json!({"ok": false, "detail": detail}));
        }
    };
    let cases = iface::verify_cases(seed);
    let labels: Vec<String> = (0..cases.len()).map(|i| label(&cases, i)).collect();
    let progress = Progress::new();
    let limits = watchdog::limits_for_this_build(watchdog::LIMITS);
    let watched = watchdog::watch(progress.clone(), limits, move |trip| {
        let detail = match trip.case.and_then(|i| labels.get(i)) {
            Some(l) => format!("time limit exceeded at {l}"),
            None => "time limit exceeded before the first case".into(),
        };
        (1, json!({"ok": false, "detail": detail}))
    });
    if let Err(e) = watched {
        return infra(e);
    }
    let v = harness::verify_watched(&hex, &cases, &costs, Some(progress));
    let code = if v["ok"] == true {
        0
    } else if v["infra"] == true {
        2
    } else {
        1
    };
    (code, v)
}

fn main() {
    quiet_panics("verify");
    let (code, v) = panic::catch_unwind(AssertUnwindSafe(run))
        .unwrap_or_else(|_| infra("the judge panicked (details on stderr)"));
    watchdog::emit_and_exit(code, &v)
}
