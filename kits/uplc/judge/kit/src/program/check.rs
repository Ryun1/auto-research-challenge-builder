//! The node's static checks on a decoded program, and on a Data argument.

use super::Refusal;
use uplc::ast::{Constant, DeBruijn, Program, Term, Type};
use uplc::PlutusData;

/// The most fields a `constr` may have from protocol version 11.
pub const MAX_CONSTR_FIELDS: usize = 1024;

/// The most type tags a constant's type may have from protocol version 11.
pub const MAX_TYPE_TAGS: usize = 32;

/// Integers lie in [−2^262143, 2^262143 − 1].
pub const INTEGER_BOUND_BITS: u32 = 262_143;

/// The longest bytestring a builtin accepts.
pub const MAX_BYTESTRING: usize = 65_536;

/// Version 1.0.0 or 1.1.0 ("version"); constr/case in a 1.0.0 program ("constr-case-in-1.0.0"); builtin tag outside 0..=88 ∪ 92..=100 ("builtin");
/// constr with more than MAX_CONSTR_FIELDS fields ("constr-fields"); a constant whose type header exceeds MAX_TYPE_TAGS ("type-header");
/// any integer constant outside [−2^262143, 2^262143 − 1] ("integer-bound"), any bytestring constant over 65,536 bytes ("bytestring-bound"), Data constants included.
///
/// Also a variable not bound by an enclosing lambda ("free-variable"),
/// outside `constr` and `case` as the node's `checkScope` looks. The walk uses
/// an explicit stack, so any depth is safe on any thread.
pub fn check_program(p: &Program<DeBruijn>) -> Result<(), Refusal> {
    let (major, minor, patch) = p.version;
    if p.version != (1, 0, 0) && p.version != (1, 1, 0) {
        return Err(Refusal::new(
            "version",
            format!("program version {major}.{minor}.{patch}: Plutus V3 accepts 1.0.0 and 1.1.0"),
        ));
    }
    let before_constr = p.version == (1, 0, 0);
    let constr_case = |what: &str| {
        Refusal::new(
            "constr-case-in-1.0.0",
            format!("'{what}' needs program version 1.1.0; this program is 1.0.0"),
        )
    };
    // (term, lambdas around it, whether the node's scope check reaches it)
    let mut todo: Vec<(&Term<DeBruijn>, usize, bool)> = vec![(&p.term, 0, true)];
    while let Some((term, depth, scoped)) = todo.pop() {
        match term {
            Term::Var(v) => {
                let i = v.inner();
                if scoped && (i == 0 || i > depth) {
                    return Err(Refusal::new(
                        "free-variable",
                        format!(
                            "variable index {i} under {depth} lambda(s) is free: the node \
                             refuses a script with a free variable"
                        ),
                    ));
                }
            }
            Term::Delay(t) | Term::Force(t) => todo.push((t.as_ref(), depth, scoped)),
            Term::Lambda { body, .. } => todo.push((body.as_ref(), depth + 1, scoped)),
            Term::Apply { function, argument } => {
                todo.push((argument.as_ref(), depth, scoped));
                todo.push((function.as_ref(), depth, scoped));
            }
            Term::Constant(c) => check_constant(c)?,
            Term::Error => {}
            Term::Builtin(f) => {
                let tag = *f as u8;
                if !builtin_allowed(tag) {
                    return Err(builtin_refusal(tag));
                }
            }
            Term::Constr { fields, .. } => {
                if before_constr {
                    return Err(constr_case("constr"));
                }
                if fields.len() > MAX_CONSTR_FIELDS {
                    return Err(Refusal::new(
                        "constr-fields",
                        format!(
                            "a constr has {} fields; the node allows at most {MAX_CONSTR_FIELDS} \
                             from protocol version 11",
                            fields.len()
                        ),
                    ));
                }
                todo.extend(fields.iter().rev().map(|f| (f, depth, false)));
            }
            Term::Case { constr, branches } => {
                if before_constr {
                    return Err(constr_case("case"));
                }
                todo.extend(branches.iter().rev().map(|b| (b, depth, false)));
                todo.push((constr.as_ref(), depth, false));
            }
        }
    }
    Ok(())
}

/// Builtin tags (the node's flat numbering) the judge accepts: every PlutusV3
/// builtin at protocol version 11 except the three array builtins (89–91),
/// which the `uplc` crate cannot run.
pub fn builtin_allowed(tag: u8) -> bool {
    tag <= 88 || (92..=100).contains(&tag)
}

pub(super) fn builtin_refusal(tag: u8) -> Refusal {
    let why = if (89..=91).contains(&tag) {
        "an array builtin, which the judge's evaluator cannot run"
    } else {
        "no such builtin at protocol version 11"
    };
    Refusal::new("builtin", format!("builtin tag {tag} is refused: {why}"))
}

/// The type-header size and the bounds of one constant, without recursion.
fn check_constant(c: &Constant) -> Result<(), Refusal> {
    if header_tags(c) > MAX_TYPE_TAGS {
        return Err(Refusal::new(
            "type-header",
            format!(
                "a constant's type has more than {MAX_TYPE_TAGS} type tags; the node allows at \
                 most {MAX_TYPE_TAGS} from protocol version 11"
            ),
        ));
    }
    let mut todo = vec![c];
    while let Some(c) = todo.pop() {
        match c {
            Constant::Integer(i) => check_integer(i)?,
            Constant::ByteString(b) => check_bytestring(b.len())?,
            Constant::ProtoList(_, items) => todo.extend(items.iter().map(|x| x.as_ref())),
            Constant::ProtoPair(_, _, a, b) => {
                todo.push(a.as_ref());
                todo.push(b.as_ref());
            }
            Constant::Data(d) => check_data(d)?,
            _ => {}
        }
    }
    Ok(())
}

/// The node's `defaultUniSize` of a constant's type: its number of flat type
/// tags. Stops counting once past `MAX_TYPE_TAGS`.
fn header_tags(c: &Constant) -> usize {
    let (mut n, mut todo): (usize, Vec<&Type>) = match c {
        Constant::ProtoList(t, _) => (2, vec![t]),
        Constant::ProtoPair(a, b, _, _) => (3, vec![a, b]),
        _ => (1, vec![]),
    };
    while let Some(t) = todo.pop() {
        if n > MAX_TYPE_TAGS {
            break;
        }
        match t {
            Type::List(a) => {
                n += 2;
                todo.push(a);
            }
            Type::Pair(a, b) => {
                n += 3;
                todo.push(a);
                todo.push(b);
            }
            _ => n += 1,
        }
    }
    n
}

fn check_integer(i: &num_bigint::BigInt) -> Result<(), Refusal> {
    let magnitude = i.magnitude();
    let bits = magnitude.bits();
    let limit = u64::from(INTEGER_BOUND_BITS);
    let inside = match i.sign() {
        // −2^262143 itself is inside: 262,144 bits, all but the top one zero.
        num_bigint::Sign::Minus => {
            bits <= limit || (bits == limit + 1 && magnitude.trailing_zeros() == Some(limit))
        }
        _ => bits <= limit,
    };
    if inside {
        Ok(())
    } else {
        Err(integer_refusal(bits))
    }
}

fn integer_refusal(bits: u64) -> Refusal {
    Refusal::new(
        "integer-bound",
        format!("an integer of {bits} bits is outside the node's bounds [-2^262143, 2^262143 - 1]"),
    )
}

fn check_bytestring(len: usize) -> Result<(), Refusal> {
    if len > MAX_BYTESTRING {
        return Err(Refusal::new(
            "bytestring-bound",
            format!(
                "a bytestring of {len} bytes is longer than the node's bound of {MAX_BYTESTRING}"
            ),
        ));
    }
    Ok(())
}

/// The same integer and bytestring bounds over a Data value (used on evaluation arguments).
pub fn check_data(d: &PlutusData) -> Result<(), Refusal> {
    let mut todo = vec![d];
    while let Some(d) = todo.pop() {
        match d {
            PlutusData::Constr(c) => todo.extend(c.fields.iter()),
            PlutusData::Map(pairs) => {
                for (k, v) in pairs.iter() {
                    todo.push(k);
                    todo.push(v);
                }
            }
            PlutusData::Array(items) => todo.extend(items.iter()),
            // A CBOR integer: at most 65 bits.
            PlutusData::BigInt(uplc::BigInt::Int(_)) => {}
            // BigUInt n is n and BigNInt n is −1 − n: both inside the bounds
            // exactly when n < 2^262143.
            PlutusData::BigInt(uplc::BigInt::BigUInt(n) | uplc::BigInt::BigNInt(n)) => {
                let bits = big_endian_bits(n);
                if bits > u64::from(INTEGER_BOUND_BITS) {
                    return Err(integer_refusal(bits));
                }
            }
            PlutusData::BoundedBytes(b) => check_bytestring(b.len())?,
        }
    }
    Ok(())
}

/// The bit length of an unsigned big-endian magnitude.
fn big_endian_bits(be: &[u8]) -> u64 {
    match be.iter().position(|&b| b != 0) {
        None => 0,
        Some(i) => (be.len() - i - 1) as u64 * 8 + u64::from(8 - be[i].leading_zeros()),
    }
}
