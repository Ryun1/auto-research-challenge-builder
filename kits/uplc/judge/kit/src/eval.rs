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
//! - Data nested deeper than [`PORTABLE_DATA_DEPTH`] CBOR containers (counted
//!   on its CBOR, as `data::from_json` counts an argument) becomes
//!   `Outcome::Other`, so a Data outcome can be cloned, compared, encoded and
//!   dropped on any thread, and fed back as an argument;
//! - any other result is rendered in at most 200 characters, and an error is
//!   a fixed message chosen by the error's kind: the evaluator's own error
//!   text, which formats whole values and can quote the program's constants,
//!   is never built.

use crate::costs::{Costs, ExUnits};
use crate::data::PORTABLE_DATA_DEPTH;
use crate::program::{with_programs, Checked, Fault};
use crate::text::published;
use num_bigint::BigInt;
use pallas_primitives::conway::Language;
use sha2::{Digest as _, Sha256};
use std::panic::{self, AssertUnwindSafe};
use uplc::ast::{Constant, DeBruijn, NamedDeBruijn, Program, Term};
use uplc::machine::cost_model::ExBudget;
use uplc::machine::Error as MachineError;
use uplc::PlutusData;

/// Error messages and term renderings are public: at most this many characters.
const SHOWN_CHARS: usize = 200;
/// The largest result returned in full: a longer bytestring, an integer whose
/// magnitude needs more bytes, or Data with a longer CBOR becomes a digest.
pub const MAX_RESULT_BYTES: usize = 4096;

/// What an evaluation produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Int(BigInt),
    Bool(bool),
    Unit,
    Bytes(Vec<u8>),
    /// A Data result, nested at most `PORTABLE_DATA_DEPTH` containers deep,
    /// with CBOR of at most `MAX_RESULT_BYTES`.
    Data(PlutusData),
    /// A result too large to return: `kind` is "bytes", "int" or "data";
    /// `len` and `sha256` are of the bytestring, the integer's decimal text,
    /// or the Data's CBOR.
    Digest {
        kind: &'static str,
        len: u64,
        sha256: [u8; 32],
    },
    /// Any other result, rendered (at most 200 printable ASCII characters).
    /// Derived from the submitted program: untrusted text.
    Other(String),
    /// The evaluation failed. `message` is fixed text chosen by the kind of
    /// error ("<code>: <text>", sometimes with a small number); it carries
    /// nothing from the program.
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
/// case's `Outcome::Error { message: "evaluator-panic: the evaluator panicked",
/// budget_exceeded: false }`, charged the whole `cap` (what it spent is unknown); the other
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
                // The panic's own text can quote the program: it is not kept.
                one.unwrap_or_else(|_| Evaluation {
                    outcome: Outcome::Error {
                        message: "evaluator-panic: the evaluator panicked".into(),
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
            message: error_message(e),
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
            Constant::Integer(i) => int_outcome(i),
            Constant::Bool(b) => Outcome::Bool(*b),
            Constant::Unit => Outcome::Unit,
            Constant::ByteString(b) if b.len() > MAX_RESULT_BYTES => digest("bytes", b),
            Constant::ByteString(b) => Outcome::Bytes(b.clone()),
            Constant::Data(d) => data_outcome(d),
            _ => Outcome::Other(render(t)),
        },
        Term::Error => Outcome::Error {
            message: "error-term: the program evaluated (error)".into(),
            budget_exceeded: false,
        },
        _ => Outcome::Other(render(t)),
    }
}

fn digest(kind: &'static str, bytes: &[u8]) -> Outcome {
    Outcome::Digest {
        kind,
        len: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

fn int_outcome(i: &BigInt) -> Outcome {
    if i.magnitude().bits() > (MAX_RESULT_BYTES as u64) * 8 {
        digest("int", i.to_string().as_bytes())
    } else {
        Outcome::Int(i.clone())
    }
}

/// Hashes everything written to it and keeps the first `keep` bytes.
struct Tee {
    hasher: Sha256,
    len: u64,
    kept: Vec<u8>,
    keep: usize,
}

impl pallas_codec::minicbor::encode::Write for Tee {
    type Error = std::convert::Infallible;
    fn write_all(&mut self, buf: &[u8]) -> Result<(), Self::Error> {
        self.hasher.update(buf);
        self.len += buf.len() as u64;
        let room = self.keep.saturating_sub(self.kept.len());
        self.kept.extend_from_slice(&buf[..room.min(buf.len())]);
        Ok(())
    }
}

/// A Data result: encoded once, streamed through SHA-256, never held in full
/// if it is over the bound.
fn data_outcome(d: &PlutusData) -> Outcome {
    let mut tee = Tee {
        hasher: Sha256::new(),
        len: 0,
        kept: Vec::new(),
        keep: MAX_RESULT_BYTES + 1,
    };
    if pallas_codec::minicbor::Encoder::new(&mut tee)
        .encode(d)
        .is_err()
    {
        return Outcome::Other("(con data ...): could not be encoded".into());
    }
    if tee.len > MAX_RESULT_BYTES as u64 {
        return Outcome::Digest {
            kind: "data",
            len: tee.len,
            sha256: tee.hasher.finalize().into(),
        };
    }
    if crate::data::cbor_depth(&tee.kept).is_err() {
        return Outcome::Other(format!(
            "(con data ...): nested more than {PORTABLE_DATA_DEPTH} containers deep, not shown"
        ));
    }
    Outcome::Data(d.clone())
}

/// Fixed text for an evaluator error, by kind. Never formats the error or
/// anything it carries (the crate's `Display` formats whole values and
/// bytestrings); a kind this list does not know is "evaluation-error".
fn error_message(e: &MachineError) -> String {
    use MachineError as E;
    let fixed = match e {
        E::OutOfExError(_) => "out-of-budget: execution went over the budget",
        E::InvalidStepKind(n) => return format!("invalid-step-kind: step kind {n}"),
        E::OpenTermEvaluated(_) => "open-term: a free variable was evaluated",
        E::EvaluationFailure => "error-term: the program evaluated (error)",
        E::NonPolymorphicInstantiation(_) => "force-non-delay: forced a value that is not delayed",
        E::NonFunctionalApplication(..) => {
            "apply-non-function: applied an argument to a non-function"
        }
        E::NonConstrScrutinized(_) => "case-non-constr: case on a value that is not a constr",
        E::MissingCaseBranch(..) => "missing-case-branch: no case branch for the constr's tag",
        E::TypeMismatch(..) | E::ListTypeMismatch(_) | E::PairTypeMismatch(_) => {
            "type-mismatch: a builtin got an argument of the wrong type"
        }
        E::EmptyList(_) => "empty-list: a list builtin got an empty list",
        E::UnexpectedBuiltinTermArgument(_) => {
            "builtin-term-argument: a builtin got a term where it expected a value"
        }
        E::BuiltinTermArgumentExpected(_) => {
            "builtin-force-expected: a builtin was forced where it expected an argument"
        }
        E::NotAConstant(_) => "not-a-constant: a builtin got an argument that is not a constant",
        E::MachineNeverReachedDone => "never-done: the machine never reached a final state",
        E::IntegerToByteStringNegativeSize(_)
        | E::IntegerToByteStringNegativeInput(_)
        | E::IntegerToByteStringSizeTooBig(..)
        | E::IntegerToByteStringSizeTooSmall(..) => {
            "integer-to-bytestring: integerToByteString got an argument out of range"
        }
        E::ReplicateByteNegativeSize(_) | E::ReplicateByteSizeTooBig(..) => {
            "replicate-byte: replicateByte got a size out of range"
        }
        E::Utf8(_) => "utf8: decodeUtf8 got bytes that are not UTF-8",
        E::ByteStringOutOfBounds(..) => "bytestring-out-of-bounds: an index outside the bytestring",
        E::ByteStringConsNotAByte(_) => {
            "cons-not-a-byte: consByteString got a value outside 0..255"
        }
        E::DivideByZero(..) => "divide-by-zero: division by zero",
        E::ExpModIntegerNoInverse(..) => "expmod-no-inverse: expModInteger found no inverse",
        E::UnexpectedEd25519PublicKeyLength(n) => {
            return format!("ed25519-key-length: a public key of {n} bytes")
        }
        E::UnexpectedEd25519SignatureLength(n) => {
            return format!("ed25519-signature-length: a signature of {n} bytes")
        }
        E::DeserialisationError(..) => "data-shape: an unData builtin got another kind of Data",
        E::OverflowError => "overflow: a builtin overflowed",
        E::ValueBuiltin(_) => "value-builtin: a Value builtin failed",
        E::BuiltinNotAvailable(_) => "builtin-not-available: the builtin is not available",
        E::ValueConstantNotAvailable => "value-not-available: Value constants are not available",
        E::OutsideNaturalBounds(_) => "outside-natural-bounds: an integer outside the bounds",
        E::OutsideByteBounds(_) => "outside-byte-bounds: an integer outside 0..255",
        E::ReadBitOutOfBounds => "read-bit-out-of-bounds: readBit index out of range",
        E::WriteBitsOutOfBounds => "write-bits-out-of-bounds: writeBits index out of range",
        E::EmptyByteArray => "empty-bytestring: a builtin got an empty bytestring",
        E::Blst(_) => "bls: a BLS12-381 builtin failed",
        E::HashToCurveDstTooBig => "hash-to-curve-dst: the domain separation tag is too long",
        E::MsmScalarOutOfBounds => "msm-scalar: a multi-scalar multiplication scalar out of range",
        E::Secp256k1(_) => "secp256k1: a secp256k1 builtin failed",
        #[allow(unreachable_patterns)]
        _ => "evaluation-error: evaluation failed",
    };
    fixed.to_string()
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
        // (Item::Text pieces are fixed text or short names and numbers.)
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
    published(&out, SHOWN_CHARS)
}

/// One constant as `(con …)`, through the crate's printer only when it is
/// small: at most `MAX_RESULT_BYTES` of payload and, for Data, at most
/// `PORTABLE_DATA_DEPTH` deep (the printer indents each level, so its output
/// grows with depth squared).
fn render_constant(c: &Constant) -> String {
    let mut size = 0usize;
    let mut todo = vec![c];
    while let Some(c) = todo.pop() {
        size = size.saturating_add(match c {
            Constant::Integer(i) => (i.bits() / 8 + 1) as usize,
            Constant::ByteString(b) => b.len(),
            Constant::String(s) => s.len(),
            Constant::Data(d) if data_depth_over(d, PORTABLE_DATA_DEPTH) => usize::MAX,
            Constant::Data(d) => data_size(d, MAX_RESULT_BYTES),
            Constant::ProtoList(_, items) => {
                todo.extend(items.iter().map(|i| i.as_ref()));
                items.len()
            }
            Constant::ProtoPair(_, _, a, b) => {
                todo.extend([a.as_ref(), b.as_ref()]);
                1
            }
            _ => 1,
        });
        if size > MAX_RESULT_BYTES {
            return "(con ...): too large to show".into();
        }
    }
    format!("(con {})", c.to_pretty())
}

/// A rough size of `d` (nodes plus payload bytes), counted up to just past `max`.
fn data_size(d: &PlutusData, max: usize) -> usize {
    let mut size = 0usize;
    let mut todo = vec![d];
    while let Some(d) = todo.pop() {
        size += 1;
        match d {
            PlutusData::Constr(c) => todo.extend(c.fields.iter()),
            PlutusData::Map(pairs) => todo.extend(pairs.iter().flat_map(|(k, v)| [k, v])),
            PlutusData::Array(items) => todo.extend(items.iter()),
            PlutusData::BoundedBytes(b) => size += b.len(),
            PlutusData::BigInt(_) => size += 8,
        }
        if size > max {
            break;
        }
    }
    size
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

/// {"int": "5"} | {"bool": true} | {"unit": true} | {"bytes": hex} | {"cbor": hex}
/// | {"digest": {"kind": "bytes"|"int"|"data", "len": n, "sha256": hex}}
/// | {"term": <≤ 200 printable ASCII chars>} | {"error": <fixed text>, "budget_exceeded": bool}
pub fn outcome_json(o: &Outcome) -> serde_json::Value {
    use serde_json::json;
    match o {
        Outcome::Int(i) => json!({ "int": i.to_string() }),
        Outcome::Bool(b) => json!({ "bool": b }),
        Outcome::Unit => json!({ "unit": true }),
        Outcome::Bytes(b) => json!({ "bytes": hex::encode(b) }),
        Outcome::Data(d) => json!({ "cbor": crate::data::to_cbor_hex(d) }),
        Outcome::Digest { kind, len, sha256 } => {
            json!({ "digest": { "kind": kind, "len": len, "sha256": hex::encode(sha256) } })
        }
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
    /// What indexByteString on an empty bytestring spends (measured in release).
    const EMPTY_INDEX_USED: ExUnits = ExUnits {
        cpu: 13_269,
        mem: 104,
    };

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
        assert_eq!(shown.len(), 200);
        assert!(shown.ends_with("...") && shown.bytes().all(|b| (0x20..0x7f).contains(&b)));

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

    /// Evaluates textual UPLC with no arguments.
    fn eval_src(src: &str) -> Evaluation {
        let c = mainnet().unwrap();
        let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
        let s = script(&hex::encode(p.to_flat().unwrap()));
        evaluate(&s, &[], &c, c.eval_cap()).unwrap()
    }

    /// A term that builds 2^k copies of the byte `byte` by doubling.
    fn doubled(k: usize, byte: &str) -> String {
        let d = "(lam x [[(builtin appendByteString) x] x])";
        format!(
            "{}(con bytestring #{byte}){}",
            format!("[{d} ").repeat(k),
            "]".repeat(k)
        )
    }

    #[test] // Review fix 1: results are bounded
    fn large_results_come_back_as_digests() {
        use sha2::{Digest, Sha256};
        let prog = |t: &str| format!("(program 1.1.0 {t})");
        // 2^20 bytes.
        let e = eval_src(&prog(&doubled(20, "00")));
        let Outcome::Digest { kind, len, sha256 } = e.outcome.clone() else {
            panic!("{:?}", e.outcome)
        };
        assert_eq!((kind, len), ("bytes", 1 << 20));
        assert_eq!(sha256, <[u8; 32]>::from(Sha256::digest(vec![0u8; 1 << 20])));
        let j = outcome_json(&e.outcome);
        assert_eq!(j["digest"]["kind"], "bytes");
        assert_eq!(j["digest"]["len"], 1 << 20);
        assert_eq!(j["digest"]["sha256"].as_str().unwrap().len(), 64);
        // 4,096 bytes are returned in full; 4,097 are a digest.
        let e = eval_src(&prog(&doubled(12, "00")));
        assert_eq!(e.outcome, Outcome::Bytes(vec![0; 4096]));
        let e = eval_src(&prog(&format!(
            "[[(builtin appendByteString) {}] (con bytestring #00)]",
            doubled(12, "00")
        )));
        assert!(matches!(
            e.outcome,
            Outcome::Digest {
                kind: "bytes",
                len: 4097,
                ..
            }
        ));
        // The same big value compares equal; one byte different does not.
        let a = eval_src(&prog(&doubled(13, "00"))).outcome;
        let b = eval_src(&prog(&format!(
            "[(lam y {}) (con unit ())]",
            doubled(13, "00")
        )))
        .outcome;
        // The first byte 01 instead of 00, the same length.
        let one_byte_off = eval_src(&prog(&format!(
            "[[(builtin appendByteString) (con bytestring #01)] \
             [[[(builtin sliceByteString) (con integer 1)] (con integer 8191)] {}]]",
            doubled(13, "00")
        )))
        .outcome;
        assert!(matches!(a, Outcome::Digest { len: 8192, .. }));
        assert_eq!(a, b);
        assert!(matches!(one_byte_off, Outcome::Digest { len: 8192, .. }));
        assert_ne!(a, one_byte_off);

        // Integers: a magnitude of 4,096 bytes is returned; one bit more is a digest.
        let two = num_bigint::BigInt::from(2u8);
        let at = two.pow(32_767u32);
        let e = eval_src(&prog(&format!("(con integer {at})")));
        assert_eq!(e.outcome, Outcome::Int(at.clone()));
        let over = two.pow(32_768u32);
        let e = eval_src(&prog(&format!("(con integer -{over})")));
        let text = format!("-{over}");
        assert_eq!(
            e.outcome,
            Outcome::Digest {
                kind: "int",
                len: text.len() as u64,
                sha256: Sha256::digest(text.as_bytes()).into()
            }
        );
        // Data: CBOR over 4,096 bytes is a digest of the CBOR.
        let e = eval_src(&prog(&format!("(con data (B #{}))", "ab".repeat(5000))));
        let cbor = hex::decode(data::to_cbor_hex(&data::bytes(&[0xab; 5000]))).unwrap();
        assert_eq!(
            e.outcome,
            Outcome::Digest {
                kind: "data",
                len: cbor.len() as u64,
                sha256: Sha256::digest(&cbor).into()
            }
        );
        let e = eval_src(&prog(&format!("(con data (B #{}))", "ab".repeat(3000))));
        assert!(e.outcome == Outcome::Data(data::bytes(&[0xab; 3000])));
    }

    #[test] // Review fix 1(c): the two depth counters agree
    fn a_data_result_at_the_depth_limit_round_trips_as_an_argument() {
        let nested = |n: usize| {
            format!(
                "(program 1.1.0 (con data ({}I 0{})))",
                "List [".repeat(n),
                "]".repeat(n)
            )
        };
        let Outcome::Data(d) = eval_src(&nested(PORTABLE_DATA_DEPTH)).outcome else {
            panic!("not Data at the limit")
        };
        let back = data::from_json(&serde_json::json!({ "cbor": data::to_cbor_hex(&d) }));
        assert_eq!(back.unwrap(), d);
        let o = eval_src(&nested(PORTABLE_DATA_DEPTH + 1)).outcome;
        assert!(
            matches!(&o, Outcome::Other(s) if s.contains("not shown")),
            "{o:?}"
        );
        // A bignum's tag counts as a level, in both directions.
        let big = num_bigint::BigInt::from(2u8).pow(100u32);
        let with_big = |n: usize| {
            format!(
                "(program 1.1.0 (con data ({}I {big}{})))",
                "List [".repeat(n),
                "]".repeat(n)
            )
        };
        let Outcome::Data(d) = eval_src(&with_big(PORTABLE_DATA_DEPTH - 1)).outcome else {
            panic!("not Data")
        };
        assert!(data::from_json(&serde_json::json!({ "cbor": data::to_cbor_hex(&d) })).is_ok());
        assert!(matches!(
            eval_src(&with_big(PORTABLE_DATA_DEPTH)).outcome,
            Outcome::Other(_)
        ));
    }

    #[test] // Review fix 2: no evaluator error text is ever built
    fn error_messages_are_fixed_text() {
        // Applying an integer to an 8 MiB bytestring: the crate's Display
        // would format the whole bytestring.
        let e = eval_src(&format!(
            "(program 1.1.0 [(con integer 0) {}])",
            doubled(23, "41")
        ));
        assert_eq!(
            e.outcome,
            Outcome::Error {
                message: "apply-non-function: applied an argument to a non-function".into(),
                budget_exceeded: false
            }
        );
        // A string constant in the program never reaches the message.
        let e = eval_src(
            "(program 1.1.0 [(builtin unIData) [(builtin bData) [(builtin encodeUtf8) (con string \"<b>MARKER\")]]])",
        );
        let Outcome::Error { message, .. } = &e.outcome else {
            panic!("{:?}", e.outcome)
        };
        assert_eq!(
            message,
            "data-shape: an unData builtin got another kind of Data"
        );
        // indexByteString on an empty bytestring: the crate's Display
        // underflows (a panic in debug builds only). The outcome and the
        // budget are the same in every build profile.
        let e = eval_src(
            "(program 1.1.0 [[(builtin indexByteString) (con bytestring #)] (con integer 0)])",
        );
        assert_eq!(
            e.outcome,
            Outcome::Error {
                message: "bytestring-out-of-bounds: an index outside the bytestring".into(),
                budget_exceeded: false
            }
        );
        assert_eq!(e.used, EMPTY_INDEX_USED);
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
        // Deep Data never comes back as a deep value: a large one is a
        // digest, a small deep one is Other.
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
            matches!(&e.outcome, Outcome::Digest { kind: "data", .. }),
            "{:?}",
            e.outcome
        );
        let e = evaluate(
            &build_loop(wrap, "(con data (I 0))", 300),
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
