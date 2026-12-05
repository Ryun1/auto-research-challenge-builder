//! Wall-clock limits for a judge process, and its one print path.
//!
//! The evaluation budget does not bound evaluation time: the `uplc` crate
//! copies a list at every `mkCons`, so a loop that conses onto a list until
//! the cap stops it takes about 19 s on an M-series Mac in release, against
//! about 0.1 s for other loops to the same cap (`harness/tests/time_limits.rs`
//! measures them). A thread cannot be killed, so when a limit trips the
//! watchdog prints the process's one JSON object and exits the process.
//!
//! Exactly one JSON object reaches stdout: every output goes through
//! [`emit_and_exit`], which holds a lock while it prints and exits. Whoever
//! takes the lock first prints and ends the process; anyone else blocks on
//! the lock until the process is gone.

use serde_json::Value;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The longest one case may run. The slowest legitimate case measured — a
/// loop consing onto a list until the evaluation cap stops it — took 19.3 s
/// (M-series Mac, release); CI runners are slower, so the limit is over 4×
/// that.
pub const CASE_WALL_LIMIT: Duration = Duration::from_secs(90);
/// The longest a whole `verify`, `bench` or `uplc-judge eval` may run. The
/// largest honest run is 3,201 cases; the slowest case that fits a mainnet
/// transaction (the same loop, stopped at the per-transaction limit) took
/// 0.198 s; 4 × 3,201 × 0.198 s = 2,535 s. It stays below `cb`'s own
/// one-hour limit on a verify or bench run, so the judge's message wins.
pub const TOTAL_WALL_LIMIT: Duration = Duration::from_secs(2_700);
/// How often the watchdog looks.
const POLL: Duration = Duration::from_millis(20);

/// The two limits a watchdog enforces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub case: Duration,
    pub total: Duration,
}

/// The limits every judge binary uses.
pub const LIMITS: Limits = Limits {
    case: CASE_WALL_LIMIT,
    total: TOTAL_WALL_LIMIT,
};

/// Which case is running, as the evaluation loop reports it.
#[derive(Debug, Default)]
pub struct Progress {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// Added to every index `begin` is given (a caller running several sets
    /// of cases numbers them as one sequence).
    base: usize,
    /// The case running and when it began.
    running: Option<(usize, Instant)>,
    /// The last case that began.
    last: Option<usize>,
}

impl Progress {
    pub fn new() -> Arc<Progress> {
        Arc::new(Progress::default())
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        // Nothing panics while holding the lock; a poisoned one is still sound.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// From now on, `begin(i)` records case `base + i`.
    pub fn set_base(&self, base: usize) {
        self.state().base = base;
    }

    /// Case `i` (plus the base) begins now.
    pub fn begin(&self, i: usize) {
        let mut s = self.state();
        let i = s.base.saturating_add(i);
        s.running = Some((i, Instant::now()));
        s.last = Some(i);
    }

    /// The running case has ended.
    pub fn end(&self) {
        self.state().running = None;
    }

    /// Whether a limit has tripped at `now`, for a run that started at `started`.
    pub fn tripped(&self, started: Instant, limits: Limits, now: Instant) -> Option<Trip> {
        let s = self.state();
        if let Some((i, since)) = s.running {
            if now.saturating_duration_since(since) > limits.case {
                return Some(Trip { case: Some(i) });
            }
        }
        (now.saturating_duration_since(started) > limits.total).then_some(Trip { case: s.last })
    }
}

/// A limit tripped while `case` was running, or was the last to begin
/// (`None`: before any case began).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trip {
    pub case: Option<usize>,
}

static PRINT: Mutex<()> = Mutex::new(());

/// Prints `v` on one line of stdout and exits the process with `code`.
/// The process's one print path: the first caller prints and exits; any
/// other caller blocks here until the process has exited.
pub fn emit_and_exit(code: u8, v: &Value) -> ! {
    let _only = PRINT.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = std::io::stdout().lock();
    // Nothing more can be done if stdout is gone; the exit code still says it.
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
    std::process::exit(code.into())
}

/// Starts the watchdog: from now, the whole run may take `limits.total`, and
/// each case `limits.case` from its `Progress::begin`. When either trips,
/// `on_trip` builds the exit code and object, and `emit_and_exit` prints it.
/// Err when its thread cannot start: the caller must not run unwatched.
pub fn watch(
    progress: Arc<Progress>,
    limits: Limits,
    on_trip: impl FnOnce(Trip) -> (u8, Value) + Send + 'static,
) -> Result<(), String> {
    let started = Instant::now();
    std::thread::Builder::new()
        .name("watchdog".into())
        .spawn(move || loop {
            std::thread::sleep(POLL);
            if let Some(trip) = progress.tripped(started, limits, Instant::now()) {
                let (code, v) = on_trip(trip);
                emit_and_exit(code, &v);
            }
        })
        .map(|_| ())
        .map_err(|e| format!("the judge could not start its watchdog: {e}"))
}

/// `limits`, or in a debug build (tests only) the limits in milliseconds
/// named by `UPLC_KIT_TEST_LIMITS_MS=<case>,<total>`. Release builds ignore
/// the variable.
pub fn limits_for_this_build(limits: Limits) -> Limits {
    if !cfg!(debug_assertions) {
        return limits;
    }
    let Ok(v) = std::env::var("UPLC_KIT_TEST_LIMITS_MS") else {
        return limits;
    };
    let ms: Vec<u64> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    match ms.as_slice() {
        [case, total] => Limits {
            case: Duration::from_millis(*case),
            total: Duration::from_millis(*total),
        },
        _ => limits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const L: Limits = Limits {
        case: Duration::from_secs(10),
        total: Duration::from_secs(100),
    };

    #[test]
    fn a_case_or_the_whole_run_over_its_limit_trips() {
        let p = Progress::new();
        let t0 = Instant::now();
        assert_eq!(p.tripped(t0, L, t0 + Duration::from_secs(50)), None);
        // Over the total before any case: no case to name.
        assert_eq!(
            p.tripped(t0, L, t0 + Duration::from_secs(101)),
            Some(Trip { case: None })
        );
        // Taken just before the case begins: `since + 10 s` is within its limit.
        let since = Instant::now();
        p.begin(3);
        assert_eq!(p.tripped(t0, L, since + Duration::from_secs(10)), None);
        assert_eq!(
            p.tripped(t0, L, since + Duration::from_secs(11)),
            Some(Trip { case: Some(3) })
        );
        // A case that ended does not trip; the total still names the last one.
        p.end();
        assert_eq!(p.tripped(t0, L, since + Duration::from_secs(11)), None);
        assert_eq!(
            p.tripped(t0, L, t0 + Duration::from_secs(101)),
            Some(Trip { case: Some(3) })
        );
        // A base numbers a second set of cases after the first.
        p.set_base(64);
        p.begin(2);
        assert_eq!(
            p.tripped(t0, L, Instant::now() + Duration::from_secs(11)),
            Some(Trip { case: Some(66) })
        );
    }

    #[test]
    fn the_limits_are_ordered_and_fit_under_cbs_hour() {
        const { assert!(CASE_WALL_LIMIT.as_secs() < TOTAL_WALL_LIMIT.as_secs()) };
        const { assert!(TOTAL_WALL_LIMIT.as_secs() < 3_600) };
        // 4 × 19.3 s (the slowest loop to the cap) and 4 × 3,201 × 0.198 s.
        const { assert!(CASE_WALL_LIMIT.as_millis() >= 4 * 19_300) };
        const { assert!(TOTAL_WALL_LIMIT.as_millis() >= 4 * 3_201 * 198) };
    }
}
