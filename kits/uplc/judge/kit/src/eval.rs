//! Evaluating a checked program on Data arguments under the pinned mainnet
//! cost model, with every outcome turned into data.
//!
//! A decoded program may nest some 32,000 terms deep, and decoding, applying,
//! converting, evaluating, rendering and dropping it all recurse once per
//! level; a decoded program is also not `Send`. So a decoded program never
//! exists outside [`with_programs`]: [`evaluate_cases`] makes one call, which
//! re-decodes the [`Checked`] bytes on a guarded big-stack thread, and runs
//! every case there. Each applied term and each result term is dropped there
//! too; only plain owned data (an [`Evaluation`]) comes back.
//!
//! Every result is bounded before it leaves the closure:
//! - a bytestring longer than [`MAX_RESULT_BYTES`] (4,096) bytes, an integer
//!   whose magnitude needs more than 4,096 bytes, or Data whose CBOR is longer
//!   than 4,096 bytes becomes [`Outcome::Digest`]: the length and SHA-256 of
//!   the bytes the full form would print (the bytestring, the integer's
//!   decimal text, the Data's CBOR). Equal values give equal digests, and a
//!   value at or under the bound is never a digest;
//! - Data nested deeper than [`crate::data::PORTABLE_DATA_DEPTH`] CBOR containers (counted
//!   on its CBOR, as `data::from_json` counts an argument) becomes
//!   `Outcome::Other`, so a Data outcome can be cloned, compared, encoded and
//!   dropped on any thread, and fed back as an argument;
//! - any other result is rendered in at most 200 characters, and an error is
//!   a fixed message chosen by the error's kind: the evaluator's own error
//!   text, which formats whole values and can quote the program's constants,
//!   is never built.
//!
//! This file applies the programs and runs the cases. Its parts: `outcome`
//! (a result as bounded data), `render` (a result with no other form),
//! `errors` (the codes and their fixed texts) and `guard` (the second run of
//! a program holding a builtin the node is stricter about).

mod errors;
mod guard;
mod outcome;
mod render;
#[cfg(test)]
mod testing;

pub use errors::{
    ERROR_TERM, EVALUATION_ERROR_CODES, EVALUATOR_PANIC, NODE_REJECTS, OUT_OF_BUDGET,
};
pub use outcome::{outcome_json, Outcome, MAX_RESULT_BYTES};

use crate::costs::{Costs, ExUnits};
use crate::program::{with_programs, Checked, Fault};
use crate::watchdog::Progress;
use errors::error_message;
use guard::guarded;
use outcome::{converted, outcome_of};
use pallas_primitives::conway::Language;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use uplc::ast::{DeBruijn, NamedDeBruijn, Program, Term};
use uplc::machine::cost_model::ExBudget;
use uplc::machine::Error as MachineError;
use uplc::PlutusData;

/// An outcome and the execution units the run consumed.
#[derive(Debug, Clone)]
pub struct Evaluation {
    pub outcome: Outcome,
    pub used: ExUnits,
}

/// [[program a1] a2] ...; the result's version is the program's.
///
/// Builds new application nodes over shared (`Rc`) subterms: no recursion.
/// Call it inside [`with_programs`].
pub fn apply(p: &Program<DeBruijn>, args: &[PlutusData]) -> Program<DeBruijn> {
    args.iter()
        .fold(p.clone(), |acc, a| acc.apply_data(a.clone()))
}

/// [[[wrapper program] a1] ...]; version = the higher of the two.
/// Call it inside [`with_programs`].
pub fn apply_wrapped(
    wrapper: &Program<DeBruijn>,
    p: &Program<DeBruijn>,
    args: &[PlutusData],
) -> Program<DeBruijn> {
    let mut inner = wrapper.apply(p);
    inner.version = wrapper.version.max(p.version);
    apply(&inner, args)
}

/// The most cases one [`evaluate_cases`] call takes; more is a
/// [`Fault::TooManyCases`], refused before anything is copied or decoded.
pub const MAX_CASES: usize = 100_000;

/// Evaluates every case — `[[p a1] a2] ...`, or `[[[wrapper p] a1] ...]` —
/// with `eval_as_with_protocol(PlutusV3, costs.protocol_major,
/// &costs.plutus_v3, Some(cap))`, in one [`with_programs`] call: the programs
/// are decoded once, and every term is built, run and dropped on that thread.
///
/// One `Evaluation` per case, in order. An evaluator panic in a case is that
/// case's `Outcome::Error { message: "evaluator-panic: the evaluator panicked",
/// budget_exceeded: false }`, charged the whole `cap` (what it spent is unknown); the other
/// cases still run. `Err` is a judge-side `Fault` only, or more than
/// [`MAX_CASES`] cases.
pub fn evaluate_cases(
    program: &Checked,
    wrapper: Option<&Checked>,
    cases: &[Vec<PlutusData>],
    costs: &Costs,
    cap: ExUnits,
) -> Result<Vec<Evaluation>, Fault> {
    evaluate_cases_watched(program, wrapper, cases, costs, cap, None, |_, _| true)
}

/// [`evaluate_cases`], reporting each case to `progress` (`begin(i)` before
/// it runs, `end()` after) so a [`crate::watchdog`] can see it, and asking
/// `keep_going(i, &evaluation)` after each case: `false` stops there, and the
/// result holds cases `0..=i`.
pub fn evaluate_cases_watched(
    program: &Checked,
    wrapper: Option<&Checked>,
    cases: &[Vec<PlutusData>],
    costs: &Costs,
    cap: ExUnits,
    progress: Option<Arc<Progress>>,
    mut keep_going: impl FnMut(usize, &Evaluation) -> bool + Send + 'static,
) -> Result<Vec<Evaluation>, Fault> {
    if cases.len() > MAX_CASES {
        return Err(Fault::TooManyCases {
            n: cases.len(),
            max: MAX_CASES,
        });
    }
    let cases = cases.to_vec();
    let params = costs.plutus_v3.clone();
    let protocol = costs.protocol_major;
    let twin_budget = costs.budgets.twin_budget;
    let wrapped = wrapper.is_some();
    let mut checked = vec![program];
    checked.extend(wrapper);
    with_programs(&checked, move |programs| {
        let p = &programs[0];
        let mut out = Vec::with_capacity(cases.len());
        for (i, args) in cases.iter().enumerate() {
            if let Some(progress) = &progress {
                progress.begin(i);
            }
            let one = panic::catch_unwind(AssertUnwindSafe(|| {
                let applied = if wrapped {
                    apply_wrapped(&programs[1], p, args)
                } else {
                    apply(p, args)
                };
                // A shallow copy (shared `Rc` subterms) for the guarded twin.
                let e = run(applied.clone(), protocol, &params, cap);
                (applied, e)
            }));
            // The panic's own text can quote the program: it is not kept.
            let e = match one {
                // The twin's time is inside this case's progress window, so
                // it counts toward the program's time limit.
                Ok((applied, e)) => match guarded(&applied, e, protocol, &params, twin_budget) {
                    Ok(e) => e,
                    Err(fault) => {
                        if let Some(progress) = &progress {
                            progress.end();
                        }
                        return Err(fault);
                    }
                },
                Err(_) => Evaluation {
                    outcome: Outcome::Error {
                        code: EVALUATOR_PANIC,
                        message: format!("{EVALUATOR_PANIC}: the evaluator panicked"),
                        budget_exceeded: false,
                    },
                    used: cap,
                },
            };
            if let Some(progress) = &progress {
                progress.end();
            }
            let go_on = keep_going(i, &e);
            out.push(e);
            if !go_on {
                break;
            }
        }
        Ok(out)
    })
    .and_then(|r| r)
}

/// `evaluate_cases` for one case without a wrapper.
pub fn evaluate(
    program: &Checked,
    args: &[PlutusData],
    costs: &Costs,
    cap: ExUnits,
) -> Result<Evaluation, Fault> {
    let mut all = evaluate_cases(program, None, &[args.to_vec()], costs, cap)?;
    Ok(all.remove(0))
}

/// The evaluation itself. Runs on the guarded thread; every term is dropped here.
fn run(p: Program<DeBruijn>, protocol: u16, params: &[i64], cap: ExUnits) -> Evaluation {
    run_with(p, protocol, params, cap, outcome_of)
}

/// [`run`], with a successful result turned into an outcome by `convert`.
fn run_with(
    p: Program<DeBruijn>,
    protocol: u16,
    params: &[i64],
    cap: ExUnits,
    convert: fn(&Term<NamedDeBruijn>) -> Outcome,
) -> Evaluation {
    let budget = ExBudget {
        cpu: cap.cpu,
        mem: cap.mem,
    };
    let p: Program<NamedDeBruijn> = p.into();
    let r = p.eval_as_with_protocol(&Language::PlutusV3, protocol, params, Some(&budget));
    // Not r.cost(): a step costed near i64::MAX (dropList's literally-costed
    // count) leaves `remaining` so far below zero that initial - remaining
    // overflows (a panic in a debug build, a negative cost in release). It
    // is past the cap either way: i64::MAX.
    let spent = |initial: i64, remaining: i64| initial.checked_sub(remaining).unwrap_or(i64::MAX);
    let cpu = spent(r.initial_budget.cpu, r.remaining_budget.cpu);
    let mem = spent(r.initial_budget.mem, r.remaining_budget.mem);
    // Converting a successful result is separate from evaluating: a failure
    // while converting or rendering it can never turn it into an error.
    let outcome = match &r.result {
        Ok(t) => converted(t, convert),
        Err(e) => {
            let (code, message) = error_message(e);
            Outcome::Error {
                code,
                message,
                budget_exceeded: matches!(e, MachineError::OutOfExError(_)),
            }
        }
    };
    Evaluation {
        outcome,
        used: ExUnits { cpu, mem },
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use crate::costs::mainnet;
    use crate::data;
    use std::rc::Rc;
    use uplc::ast::Constant;

    fn run(hex_prog: &str, a: &str, b: &str) -> Evaluation {
        let c = mainnet().unwrap();
        let p = script(hex_prog);
        let i = |s: &str| data::int(&s.parse().unwrap());
        evaluate(&p, &[i(a), i(b)], &c, c.eval_cap()).unwrap()
    }

    #[test]
    // The toy's budget as a separate evaluator on uplc 1.1.24 (protocol 11,
    // the same 350 parameters) measured it before the kit was written: this
    // judge counts the same steps.
    fn the_toy_costs_what_a_separate_uplc_1_1_24_evaluator_measured() {
        let e = run(BASE, "2", "3");
        assert_eq!(
            (e.outcome.clone(), e.used),
            (
                Outcome::Int(5.into()),
                ExUnits {
                    cpu: 548_004,
                    mem: 2_068
                }
            )
        );
        let e = run(BASE, "-7", "0");
        assert_eq!(
            (e.outcome, e.used),
            (
                Outcome::Int((-7).into()),
                ExUnits {
                    cpu: 548_004,
                    mem: 2_068
                }
            )
        );
        let e = run(BASE, "123456789012345678901234567890", "1");
        assert_eq!(
            e.outcome,
            Outcome::Int("123456789012345678901234567891".parse().unwrap())
        );
        assert_eq!(
            e.used,
            ExUnits {
                cpu: 548_424,
                mem: 2_069
            }
        );
        assert_eq!(
            run(FAST, "2", "3").used,
            ExUnits {
                cpu: 382_796,
                mem: 1_666
            }
        );
        let e = run(PARTIAL, "2", "3");
        assert_eq!(
            (e.outcome, e.used),
            (
                Outcome::Int(2.into()),
                ExUnits {
                    cpu: 164_844,
                    mem: 1_032
                }
            )
        );
        let e = run(CONSTANT, "2", "3");
        assert_eq!(
            (e.outcome, e.used),
            (
                Outcome::Int(0.into()),
                ExUnits {
                    cpu: 112_100,
                    mem: 800
                }
            )
        );
    }

    #[test]
    fn a_failing_case_reports_an_error_and_what_it_spent() {
        let c = mainnet().unwrap();
        let p = script(BASE);
        let e = evaluate(
            &p,
            &[data::bytes(&[0]), data::int(&1.into())],
            &c,
            c.eval_cap(),
        )
        .unwrap();
        assert!(
            matches!(
                e.outcome,
                Outcome::Error {
                    budget_exceeded: false,
                    ..
                }
            ),
            "{:?}",
            e.outcome
        );
        assert_eq!(
            e.used,
            ExUnits {
                cpu: 20_844,
                mem: 132
            }
        );
        let j = outcome_json(&e.outcome);
        assert_eq!(j["budget_exceeded"], false);
        let message = j["error"].as_str().unwrap();
        assert!(!message.is_empty() && message.chars().count() <= 200);
        assert!(!message.chars().any(char::is_control));
    }

    #[test]
    fn the_cap_stops_evaluation() {
        let c = mainnet().unwrap();
        let p = script(BASE);
        let e = evaluate(
            &p,
            &[data::int(&2.into()), data::int(&3.into())],
            &c,
            ExUnits {
                cpu: 500_000,
                mem: 165_000_000,
            },
        )
        .unwrap();
        assert!(
            matches!(
                e.outcome,
                Outcome::Error {
                    budget_exceeded: true,
                    ..
                }
            ),
            "{:?}",
            e.outcome
        );
        assert!(e.used.cpu > 500_000, "{:?}", e.used);
    }

    /// [(lam x [x x]) (lam x [x x])] in flat: loops forever.
    fn omega() -> String {
        let w = Term::<DeBruijn>::Lambda {
            parameter_name: Rc::new(DeBruijn::new(0)),
            body: Rc::new(Term::Apply {
                function: Rc::new(Term::Var(Rc::new(DeBruijn::new(1)))),
                argument: Rc::new(Term::Var(Rc::new(DeBruijn::new(1)))),
            }),
        };
        let p = Program {
            version: (1, 1, 0),
            term: Term::Apply {
                function: Rc::new(w.clone()),
                argument: Rc::new(w),
            },
        };
        hex::encode(p.to_flat().unwrap())
    }

    #[test]
    fn an_infinite_loop_runs_out_of_budget_promptly() {
        let c = mainnet().unwrap();
        let p = script(&omega());
        let started = std::time::Instant::now();
        let e = evaluate(&p, &[], &c, c.eval_cap()).unwrap();
        let took = started.elapsed();
        assert!(
            matches!(
                e.outcome,
                Outcome::Error {
                    budget_exceeded: true,
                    ..
                }
            ),
            "{:?}",
            e.outcome
        );
        // It stopped at the cap: one of the two limits is (just) exceeded.
        let cap = c.eval_cap();
        assert!(e.used.cpu > cap.cpu || e.used.mem > cap.mem, "{:?}", e.used);
        assert!(took.as_secs() < 60, "took {took:?}");
        // The same loop applied to arguments, and a lower cap, also stop.
        let e = evaluate(
            &p,
            &[data::int(&1.into())],
            &c,
            ExUnits {
                cpu: 1_000_000,
                mem: 1_000_000,
            },
        )
        .unwrap();
        assert!(matches!(
            e.outcome,
            Outcome::Error {
                budget_exceeded: true,
                ..
            }
        ));
    }

    #[test]
    fn a_wrapper_is_applied_outside_the_program() {
        let c = mainnet().unwrap();
        // λf. [f (I 2) (I 3)]: the arguments come from the wrapper.
        let w =
            uplc::parser::program("(program 1.0.0 (lam f [f (con data (I 2)) (con data (I 3))]))")
                .unwrap()
                .to_debruijn()
                .unwrap();
        let w = script(&hex::encode(w.to_flat().unwrap()));
        let p = script(BASE);
        let cases = vec![vec![], vec![data::int(&9.into())]];
        let e = evaluate_cases(&p, Some(&w), &cases, &c, c.eval_cap()).unwrap();
        assert_eq!(e[0].outcome, Outcome::Int(5.into()));
        // The wrapper's own lambda and application cost a little more.
        assert!(e[0].used.cpu > 548_004, "{:?}", e[0].used);
        // An extra argument applied to the integer 5 fails; the case before is unaffected.
        assert!(matches!(
            e[1].outcome,
            Outcome::Error {
                budget_exceeded: false,
                ..
            }
        ));
        // apply_wrapped keeps the higher version.
        let versions = with_programs(&[&w, &p], |ps| {
            let (w, p) = (&ps[0], &ps[1]);
            (
                apply_wrapped(w, p, &[]).version,
                apply_wrapped(p, w, &[]).version,
                apply(w, &[data::int(&1.into())]).version,
            )
        })
        .unwrap();
        assert_eq!(versions, ((1, 1, 0), (1, 1, 0), (1, 0, 0)));
    }

    #[test]
    fn many_cases_run_in_one_call_in_order() {
        let c = mainnet().unwrap();
        let p = script(BASE);
        let i = |n: i64| data::int(&n.into());
        let cases: Vec<Vec<PlutusData>> = (0..50)
            .map(|n| {
                if n % 7 == 3 {
                    vec![data::bytes(&[0]), i(1)]
                } else {
                    vec![i(n), i(1)]
                }
            })
            .collect();
        let all = evaluate_cases(&p, None, &cases, &c, c.eval_cap()).unwrap();
        assert_eq!(all.len(), 50);
        for (n, e) in all.iter().enumerate() {
            if n % 7 == 3 {
                assert_eq!(
                    e.used,
                    ExUnits {
                        cpu: 20_844,
                        mem: 132
                    }
                );
            } else {
                assert_eq!(e.outcome, Outcome::Int((n as i64 + 1).into()));
            }
        }
        assert!(evaluate_cases(&p, None, &[], &c, c.eval_cap())
            .unwrap()
            .is_empty());
    }

    /// `depth` Force around `depth` Delay around (con integer 1).
    fn nested_force_delay(depth: usize) -> Program<DeBruijn> {
        let mut t = Term::Constant(Rc::new(Constant::Integer(1.into())));
        for _ in 0..depth {
            t = Term::Delay(Rc::new(t));
        }
        for _ in 0..depth {
            t = Term::Force(Rc::new(t));
        }
        Program {
            version: (1, 1, 0),
            term: t,
        }
    }

    /// Runs `f` on a thread with a 1 GiB stack: building, encoding and
    /// dropping a deep term recurse.
    fn on_big_stack(f: impl FnOnce() + Send + 'static) {
        std::thread::Builder::new()
            .stack_size(1 << 30)
            .spawn(f)
            .unwrap()
            .join()
            .unwrap();
    }

    #[test] // Review Focus 1
    fn deeply_nested_terms_do_not_overflow_the_stack() {
        // 15,000 Delay around (con integer 1), inside 15,000 Force: 30,000
        // four-bit tags, under the 16,384-byte cap. Building, encoding and
        // dropping the term recurse too, so the whole body runs on a big stack.
        on_big_stack(|| {
            let c = mainnet().unwrap();
            let hexp = hex::encode(nested_force_delay(15_000).to_flat().unwrap());
            let p = script(&hexp);
            assert!(p.script_bytes() <= c.max_script_bytes);
            assert_eq!(
                evaluate(&p, &[], &c, c.eval_cap()).unwrap().outcome,
                Outcome::Int(1.into())
            );
        });
    }

    #[test]
    fn more_than_max_cases_is_a_fault_and_keep_going_stops_early() {
        let c = mainnet().unwrap();
        let p = script(BASE);
        let one = vec![data::int(&2.into()), data::int(&3.into())];
        let too_many = vec![one.clone(); MAX_CASES + 1];
        assert_eq!(
            evaluate_cases(&p, None, &too_many, &c, c.eval_cap()).unwrap_err(),
            Fault::TooManyCases {
                n: 100_001,
                max: 100_000
            }
        );
        // Progress sees every case; keep_going stops after case 2.
        let progress = Progress::new();
        let big = crate::watchdog::Limits {
            case: std::time::Duration::from_secs(1_000),
            total: std::time::Duration::from_secs(1_000),
        };
        progress.new_phase(10, big, std::time::Instant::now());
        let r = evaluate_cases_watched(
            &p,
            None,
            &vec![one; 5],
            &c,
            c.eval_cap(),
            Some(progress.clone()),
            |i, e| {
                assert_eq!(e.outcome, Outcome::Int(5.into()));
                i < 2
            },
        )
        .unwrap();
        assert_eq!(r.len(), 3);
        // Nothing is running; the last case to begin was 10 + 2.
        assert_eq!(
            progress.tripped(std::time::Instant::now() + std::time::Duration::from_secs(1_001)),
            Some(crate::watchdog::Trip { case: Some(12) })
        );
    }

    #[test]
    fn an_evaluator_panic_keeps_its_own_code() {
        let c = mainnet().unwrap();
        // sliceByteString with a start of 2^64 panics inside the crate
        // (measured in release and debug); the node returns an empty bytestring.
        let src =
            "(program 1.1.0 [[[(builtin sliceByteString) (con integer 18446744073709551616)] \
                   (con integer 1)] (con bytestring #0000)])";
        let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
        let p = script(&hex::encode(p.to_flat().unwrap()));
        let e = evaluate(&p, &[], &c, c.eval_cap()).unwrap();
        assert_eq!(
            e.outcome,
            Outcome::Error {
                code: "evaluator-panic",
                message: "evaluator-panic: the evaluator panicked".into(),
                budget_exceeded: false
            }
        );
        assert!(!EVALUATION_ERROR_CODES.contains(&"evaluator-panic"));
    }

    #[test] // dropList at a count near 2^63 (divergence row 14)
    fn a_step_costed_past_i64_max_reports_i64_max_not_a_negative_cost() {
        for n in [
            "9223372036854775807",
            "-9223372036854775809",
            "18446744073709551616",
        ] {
            let src = format!(
                "(program 1.1.0 [(force (builtin nullList)) [[(force (builtin dropList)) \
                 (con integer {n})] (con (list integer) [1, 2, 3])]])"
            );
            let e = eval_src(&src);
            assert!(
                matches!(
                    e.outcome,
                    Outcome::Error {
                        budget_exceeded: true,
                        ..
                    }
                ),
                "{n}: {:?}",
                e.outcome
            );
            assert_eq!(e.used.cpu, i64::MAX, "{n}");
            assert!(e.used.mem >= 0, "{n}: {:?}", e.used);
        }
        // A small count still costs what it costs.
        let e = eval_src(
            "(program 1.1.0 [(force (builtin nullList)) [[(force (builtin dropList)) \
             (con integer 1)] (con (list integer) [1, 2, 3])]])",
        );
        assert_eq!((e.used.cpu, e.used.mem), (337_201, 1_036));
    }
}
