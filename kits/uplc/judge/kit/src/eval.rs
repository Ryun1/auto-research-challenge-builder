//! Evaluating a checked program on Data arguments under the pinned mainnet
//! cost model, with every outcome turned into data.
//!
//! A decoded program may nest some 32,000 terms deep, and decoding, applying,
//! converting, evaluating, rendering and dropping it all recurse once per
//! level; a decoded program is also not `Send`. So a decoded program never
//! exists outside [`with_programs`]: [`evaluate_cases`] makes one call, which
//! re-decodes the [`Checked`] bytes on a guarded big-stack thread, and runs
//! every case there. Each applied term and each result term is dropped there
//! too; only plain owned data (an [`Evaluation`]) comes back. Results are
//! bounded before they leave: a `Data` result nested deeper than
//! [`PORTABLE_DATA_DEPTH`] comes back as `Outcome::Other`, so it can be cloned,
//! compared, encoded and dropped on any thread.

use crate::costs::{Costs, ExUnits};
use crate::data::PORTABLE_DATA_DEPTH;
use crate::program::{with_programs, Checked, Fault};
use num_bigint::BigInt;
use pallas_primitives::conway::Language;
use std::panic::{self, AssertUnwindSafe};
use uplc::ast::{Constant, DeBruijn, NamedDeBruijn, Program, Term};
use uplc::machine::cost_model::ExBudget;
use uplc::machine::Error as MachineError;
use uplc::PlutusData;

/// Error messages and term renderings are public: at most this many characters.
const SHOWN_CHARS: usize = 200;

/// What an evaluation produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Int(BigInt),
    Bool(bool),
    Unit,
    Bytes(Vec<u8>),
    /// A Data result, nested at most `PORTABLE_DATA_DEPTH` containers deep.
    Data(PlutusData),
    /// Any other result, rendered (at most 200 characters, no control
    /// characters). Derived from the submitted program: untrusted text.
    Other(String),
    /// The evaluation failed. `message` is the first line of the evaluator's
    /// error (at most 200 characters, no control characters). It can quote
    /// the program's own constants: untrusted text.
    Error {
        message: String,
        budget_exceeded: bool,
    },
}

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

/// Evaluates every case — `[[p a1] a2] ...`, or `[[[wrapper p] a1] ...]` —
/// with `eval_as_with_protocol(PlutusV3, costs.protocol_major,
/// &costs.plutus_v3, Some(cap))`, in one [`with_programs`] call: the programs
/// are decoded once, and every term is built, run and dropped on that thread.
///
/// One `Evaluation` per case, in order. An evaluator panic in a case is that
/// case's `Outcome::Error { message: "evaluator panicked: …", budget_exceeded:
/// false }`, charged the whole `cap` (what it spent is unknown); the other
/// cases still run. `Err` is a judge-side `Fault` only.
pub fn evaluate_cases(
    program: &Checked,
    wrapper: Option<&Checked>,
    cases: &[Vec<PlutusData>],
    costs: &Costs,
    cap: ExUnits,
) -> Result<Vec<Evaluation>, Fault> {
    let cases = cases.to_vec();
    let params = costs.plutus_v3.clone();
    let protocol = costs.protocol_major;
    let wrapped = wrapper.is_some();
    let mut checked = vec![program];
    checked.extend(wrapper);
    with_programs(&checked, move |programs| {
        let p = &programs[0];
        cases
            .iter()
            .map(|args| {
                let one = panic::catch_unwind(AssertUnwindSafe(|| {
                    let applied = if wrapped {
                        apply_wrapped(&programs[1], p, args)
                    } else {
                        apply(p, args)
                    };
                    run(applied, protocol, &params, cap)
                }));
                one.unwrap_or_else(|payload| Evaluation {
                    outcome: Outcome::Error {
                        message: shown(&format!(
                            "evaluator panicked: {}",
                            panic_message(payload.as_ref())
                        )),
                        budget_exceeded: false,
                    },
                    used: cap,
                })
            })
            .collect()
    })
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

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "a panic without a message".to_string()
    }
}

/// The evaluation itself. Runs on the guarded thread; every term is dropped here.
fn run(p: Program<DeBruijn>, protocol: u16, params: &[i64], cap: ExUnits) -> Evaluation {
    let budget = ExBudget {
        cpu: cap.cpu,
        mem: cap.mem,
    };
    let p: Program<NamedDeBruijn> = p.into();
    let r = p.eval_as_with_protocol(&Language::PlutusV3, protocol, params, Some(&budget));
    let cost = r.cost();
    let outcome = match &r.result {
        Ok(t) => outcome_of(t),
        Err(e) => Outcome::Error {
            message: first_line(&e.to_string()),
            budget_exceeded: matches!(e, MachineError::OutOfExError(_)),
        },
    };
    Evaluation {
        outcome,
        used: ExUnits {
            cpu: cost.cpu,
            mem: cost.mem,
        },
    }
}

fn outcome_of(t: &Term<NamedDeBruijn>) -> Outcome {
    match t {
        Term::Constant(c) => match c.as_ref() {
            Constant::Integer(i) => Outcome::Int(i.clone()),
            Constant::Bool(b) => Outcome::Bool(*b),
            Constant::Unit => Outcome::Unit,
            Constant::ByteString(b) => Outcome::Bytes(b.clone()),
            Constant::Data(d) if data_depth_over(d, PORTABLE_DATA_DEPTH) => {
                Outcome::Other(format!(
                "(con data …): nested more than {PORTABLE_DATA_DEPTH} containers deep, not shown"
            ))
            }
            Constant::Data(d) => Outcome::Data(d.clone()),
            _ => Outcome::Other(render(t)),
        },
        Term::Error => Outcome::Error {
            message: "the program evaluated to (error)".into(),
            budget_exceeded: false,
        },
        _ => Outcome::Other(render(t)),
    }
}

/// The start of `t` as `to_pretty` writes it on one line, at most
/// `SHOWN_CHARS` characters. `to_pretty` itself is not used on a whole
/// result: it indents every nested term on a new line, so a result nested
/// n deep renders as O(n²) characters (50,000 closures built at run time take
/// tens of seconds and gigabytes). This walk is iterative and stops as soon
/// as it has enough text; only single constants go through the crate's printer.
fn render(t: &Term<NamedDeBruijn>) -> String {
    enum Item<'a> {
        Term(&'a Term<NamedDeBruijn>),
        Text(String),
    }
    let text = |s: &str| Item::Text(s.to_string());
    let limit = SHOWN_CHARS * 4 + 16;
    let mut out = String::new();
    let mut todo = vec![Item::Term(t)];
    while let Some(item) = todo.pop() {
        if out.len() > limit {
            break;
        }
        let t = match item {
            Item::Text(s) => {
                out.push_str(&s);
                continue;
            }
            Item::Term(t) => t,
        };
        // Pushes the parts of a term in reverse, so they pop in order.
        let mut parts: Vec<Item> = Vec::new();
        match t {
            Term::Var(name) => out.push_str(&format!("{}_{}", name.text, name.index)),
            Term::Delay(b) => parts.extend([text("(delay "), Item::Term(b), text(")")]),
            Term::Force(b) => parts.extend([text("(force "), Item::Term(b), text(")")]),
            Term::Lambda {
                parameter_name: p,
                body,
            } => parts.extend([
                text(&format!("(lam {}_{} ", p.text, p.index)),
                Item::Term(body),
                text(")"),
            ]),
            Term::Apply { function, argument } => parts.extend([
                text("["),
                Item::Term(function),
                text(" "),
                Item::Term(argument),
                text("]"),
            ]),
            Term::Constant(c) => out.push_str(&render_constant(c)),
            Term::Error => out.push_str("(error)"),
            Term::Builtin(b) => out.push_str(&format!("(builtin {b})")),
            Term::Constr { tag, fields } => {
                parts.push(text(&format!("(constr {tag}")));
                for f in fields {
                    parts.extend([text(" "), Item::Term(f)]);
                }
                parts.push(text(")"));
            }
            Term::Case { constr, branches } => {
                parts.extend([text("(case "), Item::Term(constr)]);
                for b in branches {
                    parts.extend([text(" "), Item::Term(b)]);
                }
                parts.push(text(")"));
            }
        }
        todo.extend(parts.into_iter().rev());
    }
    shown(&out)
}

/// One constant as `(con …)`; a constant holding Data nested deeper than
/// `PORTABLE_DATA_DEPTH` is not rendered (its rendering is quadratic too).
fn render_constant(c: &Constant) -> String {
    let mut todo = vec![c];
    while let Some(c) = todo.pop() {
        match c {
            Constant::Data(d) if data_depth_over(d, PORTABLE_DATA_DEPTH) => {
                return format!(
                "(con data …): nested more than {PORTABLE_DATA_DEPTH} containers deep, not shown"
            )
            }
            Constant::ProtoList(_, items) => todo.extend(items.iter().map(|i| i.as_ref())),
            Constant::ProtoPair(_, _, a, b) => todo.extend([a.as_ref(), b.as_ref()]),
            _ => {}
        }
    }
    format!("(con {})", c.to_pretty())
}

/// Whether `d` nests more than `max` CBOR containers deep.
/// Iterative: safe at any depth.
fn data_depth_over(d: &PlutusData, max: usize) -> bool {
    let mut todo = vec![(d, 0usize)];
    while let Some((d, depth)) = todo.pop() {
        let children: Vec<&PlutusData> = match d {
            PlutusData::Constr(c) => c.fields.iter().collect(),
            PlutusData::Map(pairs) => pairs.iter().flat_map(|(k, v)| [k, v]).collect(),
            PlutusData::Array(items) => items.iter().collect(),
            _ => continue,
        };
        // Counted as CBOR containers, as `data::from_json` counts them: a
        // constr is a tag around an array.
        let depth = depth
            + if matches!(d, PlutusData::Constr(_)) {
                2
            } else {
                1
            };
        if depth > max {
            return true;
        }
        todo.extend(children.into_iter().map(|c| (c, depth)));
    }
    false
}

/// The first line of `s`, made printable and short.
fn first_line(s: &str) -> String {
    shown(s.lines().next().unwrap_or(""))
}

/// `s` with control characters replaced by spaces and runs of whitespace
/// collapsed, cut to `SHOWN_CHARS` characters (the last one "…" if cut).
pub(crate) fn shown(s: &str) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut space = false;
    for c in s.chars() {
        let c = if c.is_control() || c.is_whitespace() {
            ' '
        } else {
            c
        };
        if c == ' ' && (space || count == 0) {
            continue;
        }
        space = c == ' ';
        if count == SHOWN_CHARS {
            out.pop();
            out.push('…');
            return out.trim_end().to_string();
        }
        out.push(c);
        count += 1;
    }
    out.trim_end().to_string()
}

/// {"int": "5"} | {"bool": true} | {"unit": true} | {"bytes": hex} | {"cbor": hex} | {"term": <first 200 chars of the result as to_pretty writes it, on one line>} | {"error": <first line, ≤ 200 chars>, "budget_exceeded": bool}
pub fn outcome_json(o: &Outcome) -> serde_json::Value {
    use serde_json::json;
    match o {
        Outcome::Int(i) => json!({ "int": i.to_string() }),
        Outcome::Bool(b) => json!({ "bool": b }),
        Outcome::Unit => json!({ "unit": true }),
        Outcome::Bytes(b) => json!({ "bytes": hex::encode(b) }),
        Outcome::Data(d) => json!({ "cbor": crate::data::to_cbor_hex(d) }),
        Outcome::Other(s) => json!({ "term": s }),
        Outcome::Error {
            message,
            budget_exceeded,
        } => json!({ "error": message, "budget_exceeded": budget_exceeded }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::costs::mainnet;
    use crate::data;
    use std::rc::Rc;

    const BASE: &str = "01010022337006eb4008cdc01bad00148001";
    const FAST: &str = "01010022337006eb4008dd680081";
    const PARTIAL: &str = "01010022375a0041";
    const CONSTANT: &str = "01010022480001";

    fn script(hex_prog: &str) -> Checked {
        crate::program::read_program(hex_prog.as_bytes(), &mainnet().unwrap()).unwrap()
    }

    fn run(hex_prog: &str, a: &str, b: &str) -> Evaluation {
        let c = mainnet().unwrap();
        let p = script(hex_prog);
        let i = |s: &str| data::int(&s.parse().unwrap());
        evaluate(&p, &[i(a), i(b)], &c, c.eval_cap()).unwrap()
    }

    #[test]
    fn the_toy_costs_what_the_spike_evaluator_measured() {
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
    fn results_of_every_kind_become_data() {
        let c = mainnet().unwrap();
        let eval_text = |src: &str| {
            let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
            let s = script(&hex::encode(p.to_flat().unwrap()));
            evaluate(&s, &[], &c, c.eval_cap()).unwrap().outcome
        };
        assert_eq!(
            eval_text("(program 1.1.0 (con bool True))"),
            Outcome::Bool(true)
        );
        assert_eq!(eval_text("(program 1.1.0 (con unit ()))"), Outcome::Unit);
        assert_eq!(
            eval_text("(program 1.1.0 (con bytestring #00ff))"),
            Outcome::Bytes(vec![0, 255])
        );
        assert_eq!(
            eval_text("(program 1.1.0 (con data (Constr 0 [])))"),
            Outcome::Data(data::constr(0, vec![]))
        );
        assert_eq!(
            eval_text("(program 1.1.0 (lam x x))"),
            Outcome::Other("(lam i_0 i_1)".into())
        );
        let e = eval_text("(program 1.1.0 (error))");
        assert!(
            matches!(
                e,
                Outcome::Error {
                    budget_exceeded: false,
                    ..
                }
            ),
            "{e:?}"
        );
        // A long string result is rendered short and printable.
        let long = format!("(program 1.1.0 (con string \"{}\\n\\t\"))", "x".repeat(500));
        let Outcome::Other(shown) = eval_text(&long) else {
            panic!("not Other")
        };
        assert_eq!(shown.chars().count(), 200);
        assert!(shown.ends_with('…') && !shown.chars().any(char::is_control));

        use serde_json::json;
        assert_eq!(outcome_json(&Outcome::Int(5.into())), json!({"int": "5"}));
        assert_eq!(outcome_json(&Outcome::Bool(true)), json!({"bool": true}));
        assert_eq!(outcome_json(&Outcome::Unit), json!({"unit": true}));
        assert_eq!(
            outcome_json(&Outcome::Bytes(vec![0, 255])),
            json!({"bytes": "00ff"})
        );
        assert_eq!(
            outcome_json(&Outcome::Data(data::constr(0, vec![]))),
            json!({"cbor": "d87980"})
        );
        assert_eq!(
            outcome_json(&Outcome::Other("(lam i_0 i_0)".into())),
            json!({"term": "(lam i_0 i_0)"})
        );
    }

    #[test]
    fn shown_text_is_short_and_printable() {
        assert_eq!(shown("a\u{1b}[31m\n\tb"), "a [31m b");
        assert_eq!(shown(&"é".repeat(300)).chars().count(), 200);
        assert_eq!(first_line("over budget\n  Mem 1"), "over budget");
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

    /// A loop that runs `n` times, `acc := wrap(acc)`, and returns acc.
    fn build_loop(wrap: &str, init: &str, n: u64) -> Checked {
        let src = format!(
            "(program 1.1.0 [[[(lam f [(lam x [f (lam v [[x x] v])]) (lam x [f (lam v [[x x] v])])]) \
             (lam rec (lam n (lam acc (force [[[(force (builtin ifThenElse)) \
             [[(builtin equalsInteger) n] (con integer 0)]] (delay acc)] \
             (delay [[rec [[(builtin subtractInteger) n] (con integer 1)]] {wrap}])]))))] \
             (con integer {n})] {init}])"
        );
        let p = uplc::parser::program(&src).unwrap().to_debruijn().unwrap();
        script(&hex::encode(p.to_flat().unwrap()))
    }

    #[test] // Review Focus 1, at run time
    fn results_built_deep_at_run_time_are_bounded() {
        let c = mainnet().unwrap();
        // ~50,000 closures nested inside one another: the most the mem cap allows.
        let p = build_loop("(lam y acc)", "(con integer 0)", 50_000);
        let started = std::time::Instant::now();
        let e = evaluate(&p, &[], &c, c.eval_cap()).unwrap();
        // Rendered without the crate's quadratic pretty-printer.
        assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
        assert!(
            matches!(&e.outcome, Outcome::Other(s) if s.starts_with("(lam")),
            "{:?}",
            e.outcome
        );
        assert!(e.used.mem <= c.eval_cap().mem, "{:?}", e.used);
        // Deep Data comes back as Other, never as a deep value.
        let wrap = "[[(builtin constrData) (con integer 0)] [[(force (builtin mkCons)) acc] (con (list data) [])]]";
        // (Building Data n deep costs the evaluator O(n²) time, as it clones
        // the value at each step, so this stays at 2,000.)
        let e = evaluate(
            &build_loop(wrap, "(con data (I 0))", 2_000),
            &[],
            &c,
            c.eval_cap(),
        )
        .unwrap();
        assert!(
            matches!(&e.outcome, Outcome::Other(s) if s.contains("not shown")),
            "{:?}",
            e.outcome
        );
        // Shallow enough, it is Data: 127 constrs is 254 CBOR containers.
        let e = evaluate(
            &build_loop(wrap, "(con data (I 0))", 127),
            &[],
            &c,
            c.eval_cap(),
        )
        .unwrap();
        assert!(matches!(e.outcome, Outcome::Data(_)), "{:?}", e.outcome);
        let e = evaluate(
            &build_loop(wrap, "(con data (I 0))", 129),
            &[],
            &c,
            c.eval_cap(),
        )
        .unwrap();
        assert!(matches!(e.outcome, Outcome::Other(_)), "{:?}", e.outcome);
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
            assert!(p.script_bytes <= c.max_script_bytes);
            assert_eq!(
                evaluate(&p, &[], &c, c.eval_cap()).unwrap().outcome,
                Outcome::Int(1.into())
            );
        });
    }
}
