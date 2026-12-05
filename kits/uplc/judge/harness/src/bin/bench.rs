//! `bench`: scores `candidate/program.flat.hex` against
//! `reference/program.flat.hex` (relative to the working directory) on the
//! workload for the seed in `CB_SEED`.
//!
//! Prints exactly one JSON object on one line, on every path:
//! - exit 0: `{"metrics": {…}, "n": n, "reference": {…}}` (see `harness::bench`),
//!   with `fidelity_wrapper_fee` and `fidelity_wrapper_exec_fee` in `metrics`
//!   (see `harness::wrapper_metric`): the candidate run inside
//!   `judge/wrapper/wrapper.flat.hex` on `iface::wrapper_cases`, after the
//!   score is known, in a third time-limit phase of its own. A wrapper that is
//!   missing, refused, fails or trips its limit gives both `null` and
//!   `fidelity_wrapper_error`, still exit 0: it never changes the score;
//! - exit 1, the candidate's fault: `{"error": "…"}` (refused, missing or
//!   unreadable — `"cannot read candidate/program.flat.hex"` —, a wrong
//!   workload result, or `"time limit exceeded at workload[i]"`);
//! - exit 2, not the candidate's fault: `{"error": "…", "infra": true}` (no or
//!   a bad `CB_SEED`, a cost-model error, the reference missing,
//!   refused, wrong or past a time limit, a judge fault).

use harness::{
    bench_phase_limits, bench_watched, iface, labels, quiet_panics, read_program_file,
    seed_from_env, wrapper_metric_watched, wrapper_phase_limits, wrapper_unavailable, Failure,
    FileError, CANDIDATE, REFERENCE,
};
use serde_json::{json, Map, Value};
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use uplc_kit::costs;
use uplc_kit::watchdog::{self, Progress};

fn infra(error: impl Into<String>) -> (u8, Value) {
    (2, json!({"error": error.into(), "infra": true}))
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
    let candidate = match read_program_file(CANDIDATE) {
        Ok(h) => h,
        // A missing or unreadable candidate is the candidate's failure; the
        // OS error text is not published.
        Err(FileError::Unreadable(_)) => {
            return (1, json!({"error": format!("cannot read {CANDIDATE}")}))
        }
        Err(FileError::TooLarge(r)) => {
            let error = format!("program refused ({}): {}", r.code, r.detail);
            return (1, json!({"error": error}));
        }
    };
    let reference = match read_program_file(REFERENCE) {
        Ok(h) => h,
        Err(FileError::Unreadable(e)) => return infra(e),
        Err(FileError::TooLarge(r)) => return infra(format!("the reference: {}", r.detail)),
    };
    let workload = iface::workload(seed);
    let n = workload.len();
    let labels = labels(&workload);
    let progress = Progress::new();
    let limits = watchdog::limits_for_this_build(bench_phase_limits(&workload));
    let wrapper_cases = iface::wrapper_cases(seed);
    // The score, once known: from then on a trip only loses the wrapper fee.
    let scored: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let stash = scored.clone();
    // The reference runs cases 0..n in the first phase, then the candidate
    // n..2n in a second phase with its own limits (see `bench_watched`), then
    // the wrapper's cases 2n.. in a third.
    let watched = watchdog::watch(progress.clone(), limits, move |trip| {
        if let Some(mut v) = stash.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let at = match trip.case {
                Some(i) if i >= 2 * n => format!("wrapper case {}", i - 2 * n),
                _ => "the end of the candidate's run".into(),
            };
            with_wrapper(
                &mut v,
                wrapper_unavailable(format!("time limit exceeded at {at}")),
            );
            return (0, v);
        }
        match trip.case {
            Some(i) if i >= n => match labels.get(i - n) {
                Some(l) => (1, json!({"error": format!("time limit exceeded at {l}")})),
                None => infra("time limit exceeded"),
            },
            Some(i) => infra(format!(
                "the reference: time limit exceeded at {}",
                labels.get(i).map_or("its workload", String::as_str)
            )),
            None => infra("time limit exceeded before the first case"),
        }
    });
    if let Err(e) = watched {
        return infra(e);
    }
    let mut v = match bench_watched(
        &candidate,
        &reference,
        &workload,
        &costs,
        Some(progress.clone()),
    ) {
        Ok(v) => v,
        Err(Failure::Candidate(e)) => return (1, json!({"error": e})),
        Err(Failure::Infra(e)) => return infra(e),
    };
    *scored.lock().unwrap_or_else(|e| e.into_inner()) = Some(v.clone());
    let wrapper_limits = watchdog::limits_for_this_build(wrapper_phase_limits(&wrapper_cases));
    progress.new_phase(2 * n, wrapper_limits, Instant::now());
    let m = match read_program_file(iface::WRAPPER) {
        Ok(w) => wrapper_metric_watched(&candidate, &w, &wrapper_cases, &costs, Some(progress)),
        // The OS error text is not published; the path is the judge's own.
        Err(FileError::Unreadable(_)) => {
            wrapper_unavailable(format!("cannot read {}", iface::WRAPPER))
        }
        Err(FileError::TooLarge(r)) => wrapper_unavailable(format!(
            "the wrapper: program refused ({}): {}",
            r.code, r.detail
        )),
    };
    with_wrapper(&mut v, m);
    (0, v)
}

/// Adds the wrapper's keys to the score's `metrics`.
fn with_wrapper(v: &mut Value, wrapper: Map<String, Value>) {
    if let Some(metrics) = v.get_mut("metrics").and_then(Value::as_object_mut) {
        metrics.extend(wrapper);
    }
}

fn main() {
    quiet_panics("bench");
    let (code, v) = panic::catch_unwind(AssertUnwindSafe(run))
        .unwrap_or_else(|_| infra("the judge panicked (details on stderr)"));
    watchdog::emit_and_exit(code, &v)
}
