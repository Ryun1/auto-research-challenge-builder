//! What an evaluation produced, as plain owned data of bounded size, and its
//! JSON form.

use super::errors::ERROR_TERM;
use super::render::{render, type_name, SHOWN_CHARS};
use crate::data::PORTABLE_DATA_DEPTH;
use crate::text::published;
use num_bigint::BigInt;
use sha2::{Digest as _, Sha256};
use std::panic::{self, AssertUnwindSafe};
use uplc::ast::{Constant, NamedDeBruijn, Term};
use uplc::PlutusData;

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
    /// The evaluation failed. `code` names the kind of failure (see
    /// [`EVALUATION_ERROR_CODES`]; also "out-of-budget", "evaluator-panic"
    /// and the catch-all "evaluation-error"). `message` is fixed text chosen
    /// by the kind of error ("<code>: <text>", sometimes with a small
    /// number); it carries nothing from the program.
    Error {
        code: &'static str,
        message: String,
        budget_exceeded: bool,
    },
}

/// `convert(t)` for a successful result; if it panics, still a success:
/// `(con <type> <not printable>)` for a constant, `<not printable>` otherwise.
pub(super) fn converted(
    t: &Term<NamedDeBruijn>,
    convert: impl FnOnce(&Term<NamedDeBruijn>) -> Outcome,
) -> Outcome {
    panic::catch_unwind(AssertUnwindSafe(|| convert(t))).unwrap_or_else(|_| {
        Outcome::Other(match t {
            Term::Constant(c) => published(
                &format!("(con {} <not printable>)", type_name(c)),
                SHOWN_CHARS,
            ),
            _ => "<not printable>".into(),
        })
    })
}

pub(super) fn outcome_of(t: &Term<NamedDeBruijn>) -> Outcome {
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
            code: ERROR_TERM,
            message: format!("{ERROR_TERM}: the program evaluated (error)"),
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
            code,
            message,
            budget_exceeded,
        } => json!({ "error": message, "code": code, "budget_exceeded": budget_exceeded }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::costs::mainnet;
    use crate::data;
    use crate::eval::evaluate;
    use crate::eval::testing::*;
    use crate::program::Checked;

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

    #[test] // A huge result is reported as a digest, so the output stays bounded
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

    #[test] // The result printer's and the argument reader's depth limits agree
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
}
