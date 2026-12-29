//! What the tests of this module and its parts share.

use super::{evaluate, Evaluation};
use crate::costs::mainnet;
use crate::program::Checked;

pub(super) const BASE: &str = "01010022337006eb4008cdc01bad00148001";

pub(super) const FAST: &str = "01010022337006eb4008dd680081";

pub(super) const PARTIAL: &str = "01010022375a0041";

pub(super) const CONSTANT: &str = "01010022480001";

pub(super) fn script(hex_prog: &str) -> Checked {
    crate::program::read_program(hex_prog.as_bytes(), &mainnet().unwrap()).unwrap()
}

/// Evaluates textual UPLC with no arguments.
pub(super) fn eval_src(src: &str) -> Evaluation {
    let c = mainnet().unwrap();
    let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
    let s = script(&hex::encode(p.to_flat().unwrap()));
    evaluate(&s, &[], &c, c.eval_cap()).unwrap()
}

/// A term that builds 2^k copies of the byte `byte` by doubling.
pub(super) fn doubled(k: usize, byte: &str) -> String {
    let d = "(lam x [[(builtin appendByteString) x] x])";
    format!(
        "{}(con bytestring #{byte}){}",
        format!("[{d} ").repeat(k),
        "]".repeat(k)
    )
}
