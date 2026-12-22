//! The guarded twin run: calls the pinned evaluator accepts and the node
//! rejects ([`GUARDS`]) become `node-rejects`.

use super::errors::{ERROR_TERM, NODE_REJECTS};
use super::{run_with, Evaluation, Outcome};
use crate::costs::ExUnits;
use crate::program::Fault;
use std::panic::{self, AssertUnwindSafe};
use std::rc::Rc;
use uplc::ast::{DeBruijn, NamedDeBruijn, Program, Term};
use uplc::builtins::DefaultFunction;

/// A builtin the pinned evaluator accepts more of than the node does, and
/// the closed term that stands in for it in the guarded twin run: the same
/// call where the node accepts it, `(error)` where the node fails.
struct Guard {
    builtin: DefaultFunction,
    /// What the node rejects, for the `node-rejects` message (fixed text).
    rule: &'static str,
    /// A closed program whose term replaces every `(builtin …)` occurrence.
    term: &'static str,
}

/// The node's 64-bit signed `Int` range, as UPLC integer literals.
macro_rules! int_range_check {
    ($var:literal, $then:expr) => {
        concat!(
            "(force [[[(force (builtin ifThenElse)) [[(builtin lessThanEqualsInteger) ",
            "(con integer -9223372036854775808)] ",
            $var,
            "]] (delay (force [[[(force (builtin ifThenElse)) [[(builtin lessThanEqualsInteger) ",
            $var,
            "] (con integer 9223372036854775807)]] (delay ",
            $then,
            ")] (delay (error))]))] (delay (error))])"
        )
    };
}

/// One row per laxer edge the Haskell differential found. The first CI
/// run (run 47484665294 of PR #125 of `Ryun1/auto-research-challenge-builder`)
/// showed the node failing `sliceByteString` on a start or length in
/// [2^63, 2^64) or below -2^63, where the pinned crate clamps a negative to
/// 0 and accepts anything that fits a `usize`.
const GUARDS: &[Guard] = &[Guard {
    builtin: DefaultFunction::SliceByteString,
    rule: "sliceByteString with a start or a length outside [-2^63, 2^63 - 1]",
    term: concat!(
        "(program 1.1.0 (lam s (lam l (lam b ",
        int_range_check!(
            "s",
            int_range_check!("l", "[[[(builtin sliceByteString) s] l] b]")
        ),
        "))))"
    ),
}];

/// The guards whose builtin `t` contains, each once: an iterative
/// walk (a decoded program may nest some 32,000 terms deep).
fn guarded_builtins_in(t: &Term<DeBruijn>) -> Vec<&'static Guard> {
    let mut found: Vec<&'static Guard> = Vec::new();
    let mut todo = vec![t];
    while let Some(t) = todo.pop() {
        match t {
            Term::Builtin(b) => {
                if let Some(g) = GUARDS.iter().find(|g| g.builtin == *b) {
                    if !found.iter().any(|f| f.builtin == g.builtin) {
                        found.push(g);
                    }
                }
            }
            Term::Delay(b) | Term::Force(b) => todo.push(b),
            Term::Lambda { body, .. } => todo.push(body),
            Term::Apply { function, argument } => {
                todo.push(function);
                todo.push(argument);
            }
            Term::Constr { fields, .. } => todo.extend(fields.iter()),
            Term::Case { constr, branches } => {
                todo.push(constr);
                todo.extend(branches.iter());
            }
            Term::Var(_) | Term::Constant(_) | Term::Error => {}
        }
    }
    found
}

/// `t` with every guarded builtin replaced by its guard term. The guard
/// terms are closed, so no de Bruijn index needs shifting wherever they
/// land. Subterms without a guarded builtin are shared, not copied.
/// Recursive: it runs only on the guarded big-stack thread.
fn substituted(
    t: &Rc<Term<DeBruijn>>,
    guards: &[(DefaultFunction, Rc<Term<DeBruijn>>)],
) -> Option<Rc<Term<DeBruijn>>> {
    let sub = |x: &Rc<Term<DeBruijn>>| substituted(x, guards);
    let keep =
        |x: &Rc<Term<DeBruijn>>, new: Option<Rc<Term<DeBruijn>>>| new.unwrap_or_else(|| x.clone());
    let list = |xs: &Vec<Term<DeBruijn>>| -> Option<Vec<Term<DeBruijn>>> {
        let new: Vec<Option<Rc<Term<DeBruijn>>>> = xs
            .iter()
            .map(|x| substituted(&Rc::new(x.clone()), guards))
            .collect();
        if new.iter().all(Option::is_none) {
            return None;
        }
        Some(
            xs.iter()
                .zip(new)
                .map(|(x, n)| n.map_or_else(|| x.clone(), |n| n.as_ref().clone()))
                .collect(),
        )
    };
    let new = match t.as_ref() {
        Term::Builtin(b) => {
            return guards
                .iter()
                .find(|(g, _)| g == b)
                .map(|(_, term)| term.clone())
        }
        Term::Var(_) | Term::Constant(_) | Term::Error => return None,
        Term::Delay(b) => Term::Delay(sub(b)?),
        Term::Force(b) => Term::Force(sub(b)?),
        Term::Lambda {
            parameter_name,
            body,
        } => Term::Lambda {
            parameter_name: parameter_name.clone(),
            body: sub(body)?,
        },
        Term::Apply { function, argument } => {
            let (f, a) = (sub(function), sub(argument));
            if f.is_none() && a.is_none() {
                return None;
            }
            Term::Apply {
                function: keep(function, f),
                argument: keep(argument, a),
            }
        }
        Term::Constr { tag, fields } => Term::Constr {
            tag: *tag,
            fields: list(fields)?,
        },
        Term::Case { constr, branches } => {
            let (c, b) = (sub(constr), list(branches));
            if c.is_none() && b.is_none() {
                return None;
            }
            Term::Case {
                constr: keep(constr, c),
                branches: b.unwrap_or_else(|| branches.clone()),
            }
        }
    };
    Some(Rc::new(new))
}

/// A guarded twin program and the guards it uses.
type Twin = (Program<DeBruijn>, Vec<&'static Guard>);

/// The guarded twin of `p` and the guards it uses, or None when `p` holds
/// no guarded builtin (then no twin runs). Err: a guard term did not parse
/// (a judge fault).
fn twin_of(p: &Program<DeBruijn>) -> Result<Option<Twin>, Fault> {
    let used = guarded_builtins_in(&p.term);
    if used.is_empty() {
        return Ok(None);
    }
    let mut guards = Vec::with_capacity(used.len());
    for g in &used {
        let term = uplc::parser::program(g.term)
            .ok()
            .and_then(|q| q.to_debruijn().ok())
            .ok_or_else(|| {
                Fault::Guard(format!("the guard term for {} does not parse", g.builtin))
            })?
            .term;
        guards.push((g.builtin, Rc::new(term)));
    }
    let root = Rc::new(p.term.clone());
    let term = substituted(&root, &guards).map_or_else(|| p.term.clone(), |t| t.as_ref().clone());
    Ok(Some((
        Program {
            version: p.version,
            term,
        },
        used,
    )))
}

/// The guarded verdict of one case. When the unguarded run `e`
/// returned a value and `applied` holds a guarded builtin, the twin — every
/// such builtin replaced by its guard — runs under `twin_budget`
/// (`Costs::budgets`, which `costs::parse` keeps above what any twin of a
/// program within the cap can cost; see `GUARD_OVERHEAD`). If the twin
/// fails (a guard's `(error)`), the case's outcome is `node-rejects`; `used` always stays the unguarded run's. A twin that
/// panics, runs out of budget or fails in any other way is a judge `Fault`.
pub(super) fn guarded(
    applied: &Program<DeBruijn>,
    e: Evaluation,
    protocol: u16,
    params: &[i64],
    twin_budget: ExUnits,
) -> Result<Evaluation, Fault> {
    if matches!(e.outcome, Outcome::Error { .. }) {
        return Ok(e);
    }
    let Some((twin, used)) = twin_of(applied)? else {
        return Ok(e);
    };
    // Only error versus value matters here: the twin's result is never
    // converted (a huge integer's decimal text would cost as much again).
    let t = panic::catch_unwind(AssertUnwindSafe(|| {
        run_with(twin, protocol, params, twin_budget, not_converted)
    }))
    .map_err(|_| Fault::Guard("the guarded twin run panicked".into()))?;
    match t.outcome {
        Outcome::Error {
            code: ERROR_TERM, ..
        } => {
            let rules: Vec<&str> = used.iter().map(|g| g.rule).collect();
            Ok(Evaluation {
                outcome: Outcome::Error {
                    code: NODE_REJECTS,
                    message: format!(
                        "{NODE_REJECTS}: the program makes a call the node rejects ({})",
                        rules.join("; ")
                    ),
                    budget_exceeded: false,
                },
                used: e.used,
            })
        }
        Outcome::Error { code, .. } => Err(Fault::Guard(format!(
            "the guarded twin run failed with {code}, not at a guard"
        ))),
        _ => Ok(e),
    }
}

/// The outcome of a value the caller does not look at (the twin run's).
fn not_converted(_: &Term<NamedDeBruijn>) -> Outcome {
    Outcome::Other("<not converted>".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::costs::mainnet;
    use crate::eval::errors::EVALUATION_ERROR_CODES;
    use crate::eval::testing::*;
    use crate::eval::{evaluate, run};
    use crate::program::with_programs;
    use num_bigint::BigInt;

    /// The unguarded evaluation (what the judge returned before the guard).
    fn unguarded_src(src: &str) -> Evaluation {
        let c = mainnet().unwrap();
        let src = src.to_string();
        let params = c.plutus_v3.clone();
        let (protocol, cap) = (c.protocol_major, c.eval_cap());
        let p = uplc::parser::program(&src).unwrap().to_debruijn().unwrap();
        let s = script(&hex::encode(p.to_flat().unwrap()));
        with_programs(&[&s], move |ps| run(ps[0].clone(), protocol, &params, cap)).unwrap()
    }

    fn slice_src(start: &BigInt, len: &BigInt) -> String {
        format!(
            "(program 1.1.0 [[[(builtin sliceByteString) (con integer {start})] \
             (con integer {len})] (con bytestring #0102)])"
        )
    }

    #[test] // the guard sits exactly at the node's Int bounds
    fn slice_outside_the_nodes_int_range_is_node_rejects_and_inside_is_unchanged() {
        let max = BigInt::from(i64::MAX);
        let min = BigInt::from(i64::MIN);
        let one = BigInt::from(1u8);
        let zero = BigInt::from(0u8);
        let inside = [
            (max.clone(), one.clone()),
            (min.clone(), one.clone()),
            (zero.clone(), max.clone()),
            (zero.clone(), min.clone()),
            (one.clone(), one.clone()),
        ];
        for (start, len) in &inside {
            let src = slice_src(start, len);
            let (g, u) = (eval_src(&src), unguarded_src(&src));
            assert!(
                matches!(g.outcome, Outcome::Bytes(_)),
                "{src}: {:?}",
                g.outcome
            );
            assert_eq!(g.outcome, u.outcome, "{src}");
            assert_eq!(g.used, u.used, "{src}");
        }
        let outside = [
            (&max + 1, one.clone()),
            (&min - 1, one.clone()),
            (zero.clone(), &max + 1),
            (zero.clone(), &min - 1),
            // The run's other edges: 2^64 - 1 and -2^64 (both returned a
            // value before the guard; the node failed on all four).
            ((BigInt::from(1u8) << 64u32) - 1, one.clone()),
            (zero.clone(), (BigInt::from(1u8) << 64u32) - 1),
            (-(BigInt::from(1u8) << 64u32), one.clone()),
            (zero.clone(), -(BigInt::from(1u8) << 64u32)),
        ];
        for (start, len) in &outside {
            let src = slice_src(start, len);
            let (g, u) = (eval_src(&src), unguarded_src(&src));
            assert!(
                matches!(u.outcome, Outcome::Bytes(_)),
                "{src}: {:?}",
                u.outcome
            );
            let Outcome::Error {
                code,
                message,
                budget_exceeded,
            } = &g.outcome
            else {
                panic!("{src}: {:?}", g.outcome)
            };
            assert_eq!((*code, *budget_exceeded), (NODE_REJECTS, false), "{src}");
            assert!(message.contains("sliceByteString"), "{message}");
            assert_eq!(g.used, u.used, "cost comes from the unguarded run: {src}");
        }
        assert!(!EVALUATION_ERROR_CODES.contains(&NODE_REJECTS));
    }

    #[test] // no twin without the builtin, nor after an error
    fn the_twin_runs_only_for_a_value_from_a_program_holding_a_guarded_builtin() {
        let parse = |src: &str| uplc::parser::program(src).unwrap().to_debruijn().unwrap();
        // No sliceByteString anywhere: no twin, for the toy programs too.
        for hex_prog in [BASE, FAST, PARTIAL, CONSTANT] {
            let s = script(hex_prog);
            let none = with_programs(&[&s], |ps| twin_of(&ps[0]).unwrap().is_none()).unwrap();
            assert!(none, "{hex_prog}");
        }
        assert!(twin_of(&parse(
            "(program 1.1.0 [(builtin indexByteString) (con bytestring #00)])"
        ))
        .unwrap()
        .is_none());
        assert!(
            twin_of(&parse(&slice_src(&BigInt::from(0u8), &BigInt::from(1u8))))
                .unwrap()
                .is_some()
        );
        // The unguarded run errors: that error stands, no twin, no
        // node-rejects (the slice call in it would be rejected).
        let src = "(program 1.1.0 [(lam x (error)) [[[(builtin sliceByteString) \
                   (con integer 9223372036854775808)] (con integer 1)] (con bytestring #0102)]])";
        let g = eval_src(src);
        assert!(
            matches!(
                g.outcome,
                Outcome::Error {
                    code: "error-term",
                    ..
                }
            ),
            "{src}: {:?}",
            g.outcome
        );
        assert_eq!(g.used, unguarded_src(src).used);
    }

    #[test] // the guard term is closed, so it may land anywhere
    fn the_guard_holds_under_binders_passed_around_and_partially_applied() {
        let two63 = BigInt::from(1u8) << 63u32;
        // The builtin passed as a value, partially applied, then saturated
        // under two binders whose variables it receives.
        for (start, rejected) in [(BigInt::from(1u8), false), (two63, true)] {
            let src = format!(
                "(program 1.1.0 [[[(lam f [(lam g (lam x (lam y [[g x] y]))) \
                 [f (con integer {start})]]) (builtin sliceByteString)] (con integer 1)] \
                 (con bytestring #010203)])"
            );
            let (g, u) = (eval_src(&src), unguarded_src(&src));
            assert_eq!(g.used, u.used, "{src}");
            if rejected {
                assert!(
                    matches!(
                        g.outcome,
                        Outcome::Error {
                            code: NODE_REJECTS,
                            ..
                        }
                    ),
                    "{src}: {:?}",
                    g.outcome
                );
            } else {
                assert_eq!(g.outcome, Outcome::Bytes(vec![2]), "{src}");
                assert_eq!(g.outcome, u.outcome);
            }
        }
        // Inside a case branch over a constr, its arguments the variables of
        // the enclosing lambdas (de Bruijn indices left unshifted).
        for (start, rejected) in [(1i128, false), (-(1i128 << 63) - 1, true)] {
            let src = format!(
                "(program 1.1.0 [[(lam a (lam b (case (constr 0 a) \
                 (lam v [[[(builtin sliceByteString) v] b] (con bytestring #0a0b0c)])))) \
                 (con integer {start})] (con integer 2)])"
            );
            let (g, u) = (eval_src(&src), unguarded_src(&src));
            assert_eq!(g.used, u.used, "{src}");
            if rejected {
                assert!(
                    matches!(
                        g.outcome,
                        Outcome::Error {
                            code: NODE_REJECTS,
                            ..
                        }
                    ),
                    "{src}: {:?}",
                    g.outcome
                );
            } else {
                assert_eq!(g.outcome, Outcome::Bytes(vec![0x0b, 0x0c]), "{src}");
                assert_eq!(g.outcome, u.outcome);
            }
        }
    }

    #[test] // A guarded builtin returned unsaturated is a value, as on the node
    fn a_partially_applied_out_of_range_slice_returned_as_the_result_is_a_value() {
        // The node, too, returns the partial application: its arguments are
        // only converted when the call is saturated.
        for args in [
            "(con integer 9223372036854775808)",
            "(con integer 9223372036854775808)] (con integer 1)",
        ] {
            let open = "[".repeat(args.matches("(con").count());
            let src = format!("(program 1.1.0 {open}(builtin sliceByteString) {args}])");
            let (g, u) = (eval_src(&src), unguarded_src(&src));
            assert!(
                !matches!(g.outcome, Outcome::Error { .. }),
                "{src}: {:?}",
                g.outcome
            );
            assert_eq!((&g.outcome, g.used), (&u.outcome, u.used), "{src}");
        }
    }

    #[test] // The guard's substitution holds on a term nested near the reader's limit
    fn the_guard_holds_on_a_deeply_nested_term() {
        let c = mainnet().unwrap();
        let build = |start: &'static str| {
            std::thread::Builder::new()
                .stack_size(512 << 20)
                .spawn(move || {
                    let src = format!(
                        "(program 1.1.0 [[[(builtin sliceByteString) (con integer {start})] \
                         (con integer 1)] (con bytestring #0102)])"
                    );
                    let p = uplc::parser::program(&src).unwrap().to_debruijn().unwrap();
                    let mut t = p.term;
                    // 12,000 force/delay pairs: 24,000 levels, under the
                    // reader's 32,768.
                    for _ in 0..12_000 {
                        t = Term::Force(Rc::new(Term::Delay(Rc::new(t))));
                    }
                    let hex = hex::encode(
                        Program {
                            version: p.version,
                            term: t,
                        }
                        .to_flat()
                        .unwrap(),
                    );
                    script(&hex)
                })
                .unwrap()
                .join()
                .unwrap()
        };
        let inside = evaluate(&build("0"), &[], &c, c.eval_cap()).unwrap();
        assert_eq!(inside.outcome, Outcome::Bytes(vec![1]));
        let outside = evaluate(&build("9223372036854775808"), &[], &c, c.eval_cap()).unwrap();
        assert!(
            matches!(
                outside.outcome,
                Outcome::Error {
                    code: NODE_REJECTS,
                    ..
                }
            ),
            "{:?}",
            outside.outcome
        );
        assert_eq!(inside.used, outside.used);
    }

    #[test] // The twin's budget can never be what stops it
    fn the_guards_worst_overhead_is_within_its_bound() {
        // Derivation. A twin costs what the unguarded run cost (at most
        // eval_cap, or the twin would not run) plus the guard's own steps,
        // once per call of a guarded builtin. The cheapest call a program can
        // make is a variable bound to the partially applied builtin, applied
        // to one more argument: [f b]. So the worst ratio twin/unguarded is a
        // program made of nothing but such calls, (guarded call)/(plain call),
        // measured here as the cost of 10 extra calls in each run. It must be
        // within GUARD_OVERHEAD, for cpu and for mem: `costs::parse` refuses a
        // twin budget below twice that many times eval_cap.
        let c = mainnet().unwrap();
        let params = c.plutus_v3.clone();
        let (protocol, cap) = (c.protocol_major, c.eval_cap());
        let twin_budget = c.budgets.twin_budget;
        let costs = |calls: usize| {
            let src = format!(
                "(program 1.1.0 [(lam f {}(con bytestring #00){}) \
                 [[(builtin sliceByteString) (con integer 0)] (con integer 1)]])",
                "[f ".repeat(calls),
                "]".repeat(calls)
            );
            let p = uplc::parser::program(&src).unwrap().to_debruijn().unwrap();
            let s = script(&hex::encode(p.to_flat().unwrap()));
            let params = params.clone();
            with_programs(&[&s], move |ps| {
                let plain = run(ps[0].clone(), protocol, &params, cap).used;
                let (twin, _) = twin_of(&ps[0]).unwrap().unwrap();
                let twin = run(twin, protocol, &params, twin_budget).used;
                (plain, twin)
            })
            .unwrap()
        };
        let ((p1, t1), (p11, t11)) = (costs(1), costs(11));
        let ratio = |plain: i64, twin: i64| twin as f64 / plain as f64;
        let cpu = ratio(p11.cpu - p1.cpu, t11.cpu - t1.cpu);
        let mem = ratio(p11.mem - p1.mem, t11.mem - t1.mem);
        assert!(cpu > 1.0 && mem > 1.0, "{cpu} {mem}");
        let bound = crate::costs::GUARD_OVERHEAD as f64;
        assert!(cpu <= bound, "cpu ratio {cpu}");
        assert!(mem <= bound, "mem ratio {mem}");
        eprintln!("guard overhead: cpu x{cpu:.2}, mem x{mem:.2}");
    }
}
