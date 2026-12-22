//! The evaluation errors: their codes, which of them a harness may accept as
//! an expected error, and the fixed text each prints.

use uplc::machine::Error as MachineError;

/// The code of a program that evaluated `(error)`.
pub const ERROR_TERM: &str = "error-term";

/// The code of a case in which the evaluator panicked: the crate failed,
/// not the program. Never an expected error.
pub const EVALUATOR_PANIC: &str = "evaluator-panic";

/// The code of a case that went over its budget. Never an expected error.
pub const OUT_OF_BUDGET: &str = "out-of-budget";

/// The error code of a case the node would reject but the pinned evaluator
/// returned a value for. Never accepted as an expected error.
pub const NODE_REJECTS: &str = "node-rejects";

/// The error codes of genuine evaluation failures: what the program did
/// fails on the node too. A harness that expects "an error" accepts these
/// and only these.
///
/// The rule for the list: a code is on it only if the pinned evaluator
/// raises it exactly where the node's semantics fail, never at a limit of
/// the evaluator's own representation. Not in the list, so never accepted as
/// an expected error: "out-of-budget" (a budget overrun), "evaluator-panic"
/// (the crate failed, not the program), "evaluation-error" (an error kind
/// this list does not know), the machine's own internal states "never-done"
/// and "invalid-step-kind", "overflow" (the crate's own limits:
/// `constrData` on a tag outside 0..2^64, `expModInteger` on a base or
/// exponent outside ±2^8191; the CI Haskell differential, run 47484665294
/// of PR #125 of `Ryun1/auto-research-challenge-builder`, saw the node fail
/// there too, with its own error), and "node-rejects" (the guarded twin run
/// found a call the node rejects; see [`NODE_REJECTS`]).
pub const EVALUATION_ERROR_CODES: &[&str] = &[
    "open-term",
    ERROR_TERM,
    "force-non-delay",
    "apply-non-function",
    "case-non-constr",
    "missing-case-branch",
    "type-mismatch",
    "empty-list",
    "builtin-term-argument",
    "builtin-force-expected",
    "not-a-constant",
    "integer-to-bytestring",
    "replicate-byte",
    "utf8",
    "bytestring-out-of-bounds",
    "cons-not-a-byte",
    "divide-by-zero",
    "expmod-no-inverse",
    "ed25519-key-length",
    "ed25519-signature-length",
    "data-shape",
    "value-builtin",
    "builtin-not-available",
    "value-not-available",
    "outside-natural-bounds",
    "outside-byte-bounds",
    "read-bit-out-of-bounds",
    "write-bits-out-of-bounds",
    "empty-bytestring",
    "bls",
    "hash-to-curve-dst",
    "msm-scalar",
    "secp256k1",
];

/// Fixed text for an evaluator error, by kind. Never formats the error or
/// anything it carries (the crate's `Display` formats whole values and
/// bytestrings); a kind this list does not know is "evaluation-error".
/// The code and fixed message of an evaluation error: "<code>: <text>".
pub(super) fn error_message(e: &MachineError) -> (&'static str, String) {
    use MachineError as E;
    let fixed = match e {
        E::OutOfExError(_) => "out-of-budget: execution went over the budget",
        E::InvalidStepKind(n) => {
            return (
                "invalid-step-kind",
                format!("invalid-step-kind: step kind {n}"),
            )
        }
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
            return (
                "ed25519-key-length",
                format!("ed25519-key-length: a public key of {n} bytes"),
            )
        }
        E::UnexpectedEd25519SignatureLength(n) => {
            return (
                "ed25519-signature-length",
                format!("ed25519-signature-length: a signature of {n} bytes"),
            )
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
    let code = fixed.split(':').next().unwrap_or("evaluation-error");
    (code, fixed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::costs::ExUnits;
    use crate::eval::testing::{doubled, eval_src};
    use crate::eval::Outcome;
    use num_bigint::BigInt;
    use uplc::machine::cost_model::ExBudget;

    /// What indexByteString on an empty bytestring spends (measured in release).
    const EMPTY_INDEX_USED: ExUnits = ExUnits {
        cpu: 13_269,
        mem: 104,
    };

    #[test] // An evaluator error is fixed text: the crate's message is never built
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
                code: "apply-non-function",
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
                code: "bytestring-out-of-bounds",
                message: "bytestring-out-of-bounds: an index outside the bytestring".into(),
                budget_exceeded: false
            }
        );
        assert_eq!(e.used, EMPTY_INDEX_USED);
    }

    #[test]
    fn every_error_code_is_the_start_of_its_message() {
        for src in [
            "(program 1.1.0 (error))",
            "(program 1.1.0 [(builtin unIData) (con data (B #00))])",
            "(program 1.1.0 [[(builtin divideInteger) (con integer 1)] (con integer 0)])",
        ] {
            let Outcome::Error { code, message, .. } = eval_src(src).outcome else {
                panic!("{src}")
            };
            assert!(message.starts_with(&format!("{code}: ")), "{message}");
            assert!(EVALUATION_ERROR_CODES.contains(&code), "{code}");
        }
        // The constants other modules match on are the codes the machine's
        // errors map to.
        assert_eq!(
            error_message(&MachineError::EvaluationFailure).0,
            ERROR_TERM
        );
        let over = MachineError::OutOfExError(ExBudget { cpu: -1, mem: 0 });
        assert_eq!(error_message(&over).0, OUT_OF_BUDGET);
        for code in [
            OUT_OF_BUDGET,
            EVALUATOR_PANIC,
            "evaluation-error",
            "never-done",
            "invalid-step-kind",
            "overflow",
            NODE_REJECTS,
        ] {
            assert!(!EVALUATION_ERROR_CODES.contains(&code), "{code}");
        }
        // The crate's own limits raise "overflow": constrData
        // with a tag outside 0..2^64, expModInteger with a base outside
        // ±2^8191 (the node fails there too: the CI differential, PR #125
        // of Ryun1/auto-research-challenge-builder).
        for src in [
            "(program 1.1.0 [[(builtin constrData) (con integer -1)] (con (list data) [])])",
            "(program 1.1.0 [[(builtin constrData) (con integer 18446744073709551616)] (con (list data) [])])",
        ] {
            let Outcome::Error { code, .. } = eval_src(src).outcome else {
                panic!("{src}")
            };
            assert_eq!(code, "overflow", "{src}");
        }
        let base = BigInt::from(1u8) << 8192u32;
        let e = eval_src(&format!(
            "(program 1.1.0 [[[(builtin expModInteger) (con integer {base})] (con integer 1)] (con integer 7)])"
        ));
        assert!(
            matches!(
                e.outcome,
                Outcome::Error {
                    code: "overflow",
                    ..
                }
            ),
            "{:?}",
            e.outcome
        );
    }

    /// The rows of THREAT_MODEL.md's "Known divergences", as the judge
    /// behaves: each row's program and outcome. The node's side
    /// of every row was observed by the CI Haskell differential (run
    /// 47484665294 of PR #125 of `Ryun1/auto-research-challenge-builder`,
    /// Haskell uplc 1.65.0.0; probes in
    /// `differential/divergence/`): rows 1, 2, 6 and row 3 at 2^64 or more
    /// fail on both evaluators; rows 4 and 5 agree; row 3 below -2^63 or in
    /// [2^63, 2^64) returned a value here where the node failed, which the
    /// guard now turns into "node-rejects".
    #[test]
    fn the_documented_divergences_are_what_the_evaluator_does() {
        let code = |src: &str| match eval_src(src).outcome {
            Outcome::Error { code, .. } => code,
            other => panic!("{src}: {other:?}"),
        };
        let two64 = BigInt::from(1u8) << 64u32;
        let neg64 = -two64.clone();
        // Row 1: a constrData tag below 0 or of 2^64 or more is "overflow".
        for n in [&BigInt::from(-1), &two64] {
            assert_eq!(
                code(&format!(
                    "(program 1.1.0 [[(builtin constrData) (con integer {n})] (con (list data) [])])"
                )),
                "overflow",
                "{n}"
            );
        }
        // Row 3: a start or a length of 2^64 or more panics; below -2^63
        // (the crate clamps it to 0) it is "node-rejects", as the node fails
        // there; the guard's own bounds are tested in
        // `slice_outside_the_nodes_int_range_is_node_rejects_and_inside_is_unchanged`.
        assert_eq!(
            code(&format!(
                "(program 1.1.0 [[[(builtin sliceByteString) (con integer {two64})] \
                 (con integer 1)] (con bytestring #0000)])"
            )),
            "evaluator-panic"
        );
        assert_eq!(
            code(&format!(
                "(program 1.1.0 [[[(builtin sliceByteString) (con integer 0)] \
                 (con integer {neg64})] (con bytestring #0000)])"
            )),
            NODE_REJECTS
        );
        assert_eq!(
            code(&format!(
                "(program 1.1.0 [[[(builtin sliceByteString) (con integer 0)] \
                 (con integer {two64})] (con bytestring #0000)])"
            )),
            "evaluator-panic"
        );
        assert_eq!(
            code(&format!(
                "(program 1.1.0 [[[(builtin sliceByteString) (con integer {neg64})] \
                 (con integer 1)] (con bytestring #0000)])"
            )),
            NODE_REJECTS
        );
        // Row 4: a shift or rotation amount outside the signed 64-bit range
        // is an evaluation failure ("error-term"); just inside it is a value.
        let i64_over = BigInt::from(1u8) << 63u32;
        let i64_under = -(BigInt::from(1u8) << 63u32) - 1;
        for b in ["shiftByteString", "rotateByteString"] {
            for n in [&i64_over, &i64_under, &two64, &neg64] {
                assert_eq!(
                    code(&format!(
                        "(program 1.1.0 [[(builtin {b}) (con bytestring #00)] (con integer {n})])"
                    )),
                    "error-term",
                    "{b} {n}"
                );
            }
            for n in [i64::MAX, i64::MIN] {
                let inside = format!(
                    "(program 1.1.0 [[(builtin {b}) (con bytestring #00)] (con integer {n})])"
                );
                assert!(
                    matches!(eval_src(&inside).outcome, Outcome::Bytes(_)),
                    "{inside}"
                );
            }
        }
        // Row 2: a base or an exponent outside [-2^8191, 2^8191 - 1] is
        // "overflow" when the modulus is in [2, 2^8191 - 1]; modulus 1
        // returns 0 first, and a modulus outside [1, 2^8191 - 1] is row 5.
        let ub = (BigInt::from(1u8) << 8191u32) - 1;
        let lb = -(BigInt::from(1u8) << 8191u32);
        let expmod = |b: &BigInt, e: &BigInt, m: &BigInt| {
            format!(
                "(program 1.1.0 [[[(builtin expModInteger) (con integer {b})] \
                 (con integer {e})] (con integer {m})])"
            )
        };
        let (two, seven) = (BigInt::from(2u8), BigInt::from(7u8));
        for (b, e) in [
            (&ub + 1, BigInt::from(1u8)),
            (&lb - 1, BigInt::from(1u8)),
            (two.clone(), &ub + 1),
            (two.clone(), &lb - 1),
        ] {
            assert_eq!(code(&expmod(&b, &e, &seven)), "overflow", "{b} {e}");
        }
        assert_eq!(code(&expmod(&(&ub + 1), &two, &ub)), "overflow");
        assert_eq!(
            eval_src(&expmod(&(&ub + 1), &two, &BigInt::from(1u8))).outcome,
            Outcome::Int(BigInt::from(0u8))
        );
        assert!(matches!(
            eval_src(&expmod(&ub, &ub, &seven)).outcome,
            Outcome::Int(_)
        ));
        // Row 5: a modulus above 2^8191 - 1 is "outside-natural-bounds", an
        // accepted code (also raised for a modulus of 0 or less, where the
        // node fails too).
        let over = &ub + 1;
        assert_eq!(
            code(&expmod(&two, &BigInt::from(1u8), &over)),
            "outside-natural-bounds"
        );
        assert!(EVALUATION_ERROR_CODES.contains(&"outside-natural-bounds"));
        // Row 6: an indexByteString index outside the signed 128-bit range
        // [-2^127, 2^127 - 1] panics; at the range's ends it is the ordinary
        // out-of-bounds error.
        let i128_over = BigInt::from(1u8) << 127u32;
        let i128_under = -(BigInt::from(1u8) << 127u32) - 1;
        let index = |n: &BigInt| {
            format!("(program 1.1.0 [[(builtin indexByteString) (con bytestring #00)] (con integer {n})])")
        };
        for n in [&i128_over, &i128_under] {
            assert_eq!(code(&index(n)), "evaluator-panic", "{n}");
        }
        for n in [i128::MAX, i128::MIN] {
            assert_eq!(
                code(&index(&BigInt::from(n))),
                "bytestring-out-of-bounds",
                "{n}"
            );
        }
        assert!(EVALUATION_ERROR_CODES.contains(&"bytestring-out-of-bounds"));
        assert!(EVALUATION_ERROR_CODES.contains(&"error-term"));
    }
}
