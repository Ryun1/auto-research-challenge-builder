//! A result with no other form, as at most 200 printable characters on one
//! line, without ever printing a large value.

use super::outcome::MAX_RESULT_BYTES;
use crate::data::PORTABLE_DATA_DEPTH;
use crate::text::published;
use std::panic::{self, AssertUnwindSafe};
use uplc::ast::{Constant, NamedDeBruijn, Term};
use uplc::PlutusData;

/// Error messages and term renderings are public: at most this many characters.
pub(super) const SHOWN_CHARS: usize = 200;

/// The start of `t` as `to_pretty` writes it on one line, at most
/// `SHOWN_CHARS` characters. `to_pretty` itself is not used on a whole
/// result: it indents every nested term on a new line, so a result nested
/// n deep renders as O(n²) characters (50,000 closures built at run time take
/// tens of seconds and gigabytes). This walk is iterative and stops as soon
/// as it has enough text; only single constants go through the crate's printer.
pub(super) fn render(t: &Term<NamedDeBruijn>) -> String {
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

/// One constant as `(con …)`. The crate's printer (`to_pretty`) sees it only
/// when [`constant_too_large`] says it is small: at most `MAX_RESULT_BYTES` of
/// counted size and, for Data, at most `PORTABLE_DATA_DEPTH` containers deep
/// (the printer builds every integer's decimal text and indents each Data
/// level, so its cost grows with the true size, not with the 200 characters
/// kept). Anything larger renders as fixed text naming its type and the
/// bound it passed, e.g. `(con (list data) <over 4096 bytes>)`.
fn render_constant(c: &Constant) -> String {
    match constant_too_large(c, MAX_RESULT_BYTES, PORTABLE_DATA_DEPTH) {
        None => printed(c, |c| format!("(con {})", one_line(&c.to_pretty()))),
        Some(TooLarge::NotPrintable) => format!("(con {} <not printable>)", type_name(c)),
        Some(TooLarge::Bytes) => format!("(con {} <over {MAX_RESULT_BYTES} bytes>)", type_name(c)),
        Some(TooLarge::Deep) => format!(
            "(con {} <over {PORTABLE_DATA_DEPTH} levels deep>)",
            type_name(c)
        ),
    }
}

/// `print(c)` — a call into the crate's printer — or, if it panics,
/// `(con <type> <not printable>)`.
fn printed(c: &Constant, print: impl FnOnce(&Constant) -> String) -> String {
    panic::catch_unwind(AssertUnwindSafe(|| print(c)))
        .unwrap_or_else(|_| format!("(con {} <not printable>)", type_name(c)))
}

/// `s` with every run of whitespace (space, tab, CR, LF) outside string
/// literals collapsed to one space. The printer breaks lines between a type
/// and its value; `published` would turn each break into `?`. Inside a
/// literal the printer writes only printable ASCII (`escape_default` on each
/// byte: `\"`, `\\`, `\n`, `\t`, `\xNN`), so a literal ends at the first `"`
/// not after a backslash, and its contents are kept as they are.
fn one_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let (mut in_string, mut escaped, mut space) = (false, false, false);
    for c in s.chars() {
        if in_string {
            out.push(c);
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        if matches!(c, ' ' | '\t' | '\r' | '\n') {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        if c == '"' {
            in_string = true;
        }
        out.push(c);
    }
    out
}

/// The constant's type, as the printer would write it. A type is part of the
/// program text (run-time constants only combine the program's types), so
/// it is short; `render` cuts the whole rendering to 200 characters anyway.
pub(super) fn type_name(c: &Constant) -> String {
    match c {
        Constant::Integer(_) => "integer".into(),
        Constant::ByteString(_) => "bytestring".into(),
        Constant::String(_) => "string".into(),
        Constant::Unit => "unit".into(),
        Constant::Bool(_) => "bool".into(),
        Constant::ProtoList(t, _) => format!("(list {t})"),
        Constant::ProtoPair(a, b, _, _) => format!("(pair {a} {b})"),
        Constant::Data(_) => "data".into(),
        Constant::Bls12_381G1Element(_) => "bls12_381_G1_element".into(),
        Constant::Bls12_381G2Element(_) => "bls12_381_G2_element".into(),
        Constant::Bls12_381MlResult(_) => "bls12_381_mlresult".into(),
        Constant::Value(_) => "value".into(),
    }
}

#[derive(Debug, PartialEq)]
enum TooLarge {
    Bytes,
    Deep,
    /// Holds a BLS12-381 Miller-loop result, which the printer cannot show
    /// (it panics).
    NotPrintable,
}

/// Whether `c` is too large to hand the crate's printer: its counted size
/// passes `max`, or Data inside it nests more than `max_depth` CBOR
/// containers (a constr counts 2, as `data::from_json` counts it).
///
/// Counted size: 1 per node, plus every integer's byte length (a constant
/// integer, a Data CBOR integer as 9, a Data bignum by its bytes), every
/// bytestring's and string's length, 576 per BLS element and 80 per Value
/// entry. The walk is iterative and stops as soon as the bound is passed:
/// children are pushed only when the running size, plus one for every node
/// already waiting, plus the children still stays within `max` (each waiting
/// node will count at least 1). So it visits at most `max + 1` nodes and its
/// stack never holds more than `max` entries: O(`max`) time and memory,
/// whatever the constant's true size (a list's length is read in O(1)).
fn constant_too_large(c: &Constant, max: usize, max_depth: usize) -> Option<TooLarge> {
    enum Node<'a> {
        C(&'a Constant),
        D(&'a PlutusData, usize),
    }
    let mut size = 0usize;
    let mut stack = vec![Node::C(c)];
    while let Some(node) = stack.pop() {
        let waiting = stack.len();
        // (payload size, number of children)
        let (payload, children) = match &node {
            Node::C(c) => match c {
                Constant::Integer(i) => ((i.bits() / 8 + 1) as usize, 0),
                Constant::ByteString(b) => (b.len(), 0),
                Constant::String(s) => (s.len(), 0),
                Constant::ProtoList(_, items) => (0, items.len()),
                Constant::ProtoPair(..) => (0, 2),
                Constant::Data(_) => (0, 1),
                Constant::Bls12_381MlResult(_) => return Some(TooLarge::NotPrintable),
                Constant::Bls12_381G1Element(_) | Constant::Bls12_381G2Element(_) => (576, 0),
                Constant::Value(v) => (v.total_size().saturating_mul(80), 0),
                Constant::Unit | Constant::Bool(_) => (0, 0),
            },
            Node::D(d, _) => match d {
                PlutusData::Constr(c) => (0, c.fields.len()),
                PlutusData::Map(pairs) => (0, pairs.len().saturating_mul(2)),
                PlutusData::Array(items) => (0, items.len()),
                PlutusData::BoundedBytes(b) => (b.len(), 0),
                PlutusData::BigInt(uplc::BigInt::Int(_)) => (9, 0),
                PlutusData::BigInt(uplc::BigInt::BigUInt(b) | uplc::BigInt::BigNInt(b)) => {
                    (b.len(), 0)
                }
            },
        };
        size = size.saturating_add(1).saturating_add(payload);
        if size.saturating_add(waiting).saturating_add(children) > max {
            return Some(TooLarge::Bytes);
        }
        match node {
            Node::C(c) => match c {
                Constant::ProtoList(_, items) => {
                    stack.extend(items.iter().rev().map(|i| Node::C(i.as_ref())))
                }
                Constant::ProtoPair(_, _, a, b) => {
                    stack.extend([Node::C(b.as_ref()), Node::C(a.as_ref())])
                }
                Constant::Data(d) => stack.push(Node::D(d, 0)),
                _ => {}
            },
            Node::D(d, depth) => {
                let depth = depth
                    + match d {
                        PlutusData::Constr(_) => 2,
                        PlutusData::Map(_) | PlutusData::Array(_) => 1,
                        _ => 0,
                    };
                if depth > max_depth {
                    return Some(TooLarge::Deep);
                }
                match d {
                    PlutusData::Constr(c) => {
                        stack.extend(c.fields.iter().map(|f| Node::D(f, depth)))
                    }
                    PlutusData::Map(pairs) => stack.extend(
                        pairs
                            .iter()
                            .flat_map(|(k, v)| [Node::D(k, depth), Node::D(v, depth)]),
                    ),
                    PlutusData::Array(items) => {
                        stack.extend(items.iter().map(|i| Node::D(i, depth)))
                    }
                    _ => {}
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::costs::mainnet;
    use crate::data;
    use crate::eval::outcome::converted;
    use crate::eval::testing::eval_src;
    use crate::eval::{run, Outcome};
    use num_bigint::BigInt;
    use std::rc::Rc;
    use uplc::ast::{DeBruijn, Program};

    #[test] // short results are comparable
    fn a_short_result_renders_on_one_line() {
        use uplc::ast::Type;
        let shown = render_constant(&Constant::String("hi there".into()));
        assert_eq!(shown, "(con string \"hi there\")");
        let list = Constant::ProtoList(
            Type::Integer,
            vec![
                Rc::new(Constant::Integer(2.into())),
                Rc::new(Constant::Integer(3.into())),
            ],
        );
        assert_eq!(render_constant(&list), "(con (list integer) [2, 3])");
        // Inside a literal nothing changes: escapes and runs of spaces stay.
        let tricky = Constant::String("a  \"b\n\\ c".into());
        assert_eq!(
            render_constant(&tricky),
            "(con string \"a  \\\"b\\n\\\\ c\")"
        );
        // A non-ASCII character is escaped by the printer, byte by byte.
        let e = render_constant(&Constant::String("caf\u{e9}".into()));
        assert_eq!(e, "(con string \"caf\\xc3\\xa9\")");
        // Through evaluation and `published`: one line, no `?`.
        for (src, want) in [
            ("(program 1.1.0 (con string \"hi\"))", "(con string \"hi\")"),
            (
                "(program 1.1.0 [[(force (builtin mkCons)) (con integer 2)] (con (list integer) [3])])",
                "(con (list integer) [2, 3])",
            ),
            ("(program 1.1.0 (con string \"caf\u{e9}\"))", "(con string \"caf\\xc3\\xa9\")"),
        ] {
            let e = eval_src(src);
            assert_eq!(e.outcome, Outcome::Other(want.into()), "{src}");
        }
        assert_eq!(one_line("a \n\t b\r\n"), "a b");
        // The printer cannot show an ML result: fixed text, no panic.
        let ml = Constant::Bls12_381MlResult(Box::default());
        assert_eq!(
            render_constant(&ml),
            "(con bls12_381_mlresult <not printable>)"
        );
    }

    /// `[mkCons (millerLoop (G1 hash) (G2 hash)) (con (list bls12_381_mlresult) [])]`:
    /// evaluates successfully on mainnet; the crate's printer cannot show the
    /// result.
    fn ml_result_list() -> Program<DeBruijn> {
        let src = "(program 1.1.0 (lam l [[(force (builtin mkCons)) \
            [[(builtin bls12_381_millerLoop) \
              [[(builtin bls12_381_G1_hashToGroup) (con bytestring #00)] (con bytestring #01)]] \
              [[(builtin bls12_381_G2_hashToGroup) (con bytestring #00)] (con bytestring #01)]]] l]))";
        let f = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
        let empty = Term::Constant(Rc::new(Constant::ProtoList(
            uplc::ast::Type::Bls12_381MlResult,
            vec![],
        )));
        Program {
            version: (1, 1, 0),
            term: Term::Apply {
                function: Rc::new(f.term),
                argument: Rc::new(empty),
            },
        }
    }

    #[test]
    fn a_result_the_printer_cannot_show_is_a_success_never_an_error() {
        let c = mainnet().unwrap();
        // The kit refuses the program at read time: no BLS type may appear
        // in a constant, even an empty list's.
        let flat = ml_result_list().to_flat().unwrap();
        let refused = crate::program::read_program(hex::encode(flat).as_bytes(), &c).unwrap_err();
        assert_eq!(refused.code, "decode");
        // Evaluated anyway (in memory, as `run` does for every case), it
        // succeeds; the crate's printer would panic on the result.
        let e = run(
            ml_result_list(),
            c.protocol_major,
            &c.plutus_v3,
            c.eval_cap(),
        );
        assert_eq!(
            e.outcome,
            Outcome::Other("(con (list bls12_381_mlresult) <not printable>)".into())
        );
        // An ML result inside a pair: fixed text, no printer.
        let pair = Constant::ProtoPair(
            uplc::ast::Type::Integer,
            uplc::ast::Type::Bls12_381MlResult,
            Rc::new(Constant::Integer(1.into())),
            Rc::new(Constant::Bls12_381MlResult(Box::default())),
        );
        assert_eq!(
            render_constant(&pair),
            "(con (pair integer bls12_381_mlresult) <not printable>)"
        );
        // It is the size walk that keeps the ML result from the printer,
        // not only the printer's catch.
        assert_eq!(
            constant_too_large(&pair, MAX_RESULT_BYTES, PORTABLE_DATA_DEPTH),
            Some(TooLarge::NotPrintable)
        );
        // Any other printer panic degrades to the same text.
        assert_eq!(
            printed(&Constant::Integer(1.into()), |_| panic!("printer")),
            "(con integer <not printable>)"
        );
        // A panic while converting a successful result is a success too.
        assert_eq!(
            converted(&Term::Constant(Rc::new(Constant::Unit)), |_| panic!(
                "convert"
            )),
            Outcome::Other("(con unit <not printable>)".into())
        );
        assert_eq!(
            converted(&Term::Error, |_| panic!("convert")),
            Outcome::Other("<not printable>".into())
        );
    }

    /// The longest run of decimal digits in `s`.
    fn longest_digit_run(s: &str) -> usize {
        s.split(|c: char| !c.is_ascii_digit())
            .map(str::len)
            .max()
            .unwrap_or(0)
    }

    #[test] // a result with many 400-digit integers
    fn a_large_constant_is_rendered_without_the_printer() {
        use pallas_primitives::conway::PlutusData as Pd;
        use uplc::ast::Type;
        // 400 references to one Data integer of 128 KiB, in a (list data).
        let big: BigInt = BigInt::from(1u8) << (8 * 128 * 1024);
        let d = Rc::new(Constant::Data(uplc::ast::Data::integer(big.clone())));
        assert!(matches!(
            &*d,
            Constant::Data(Pd::BigInt(uplc::BigInt::BigUInt(_)))
        ));
        let list = Constant::ProtoList(Type::Data, vec![d.clone(); 400]);
        let shown = render_constant(&list);
        assert_eq!(shown, "(con (list data) <over 4096 bytes>)");
        // Had the printer run, the integer's 315,653 digits would be in it.
        assert!(longest_digit_run(&shown) <= 4, "{shown}");
        // One such integer alone, inside Data or as a constant, and a negative one.
        assert_eq!(render_constant(&d), "(con data <over 4096 bytes>)");
        assert_eq!(
            render_constant(&Constant::Integer(big.clone())),
            "(con integer <over 4096 bytes>)"
        );
        let neg = Constant::Data(uplc::ast::Data::integer(-big));
        assert_eq!(render_constant(&neg), "(con data <over 4096 bytes>)");
        // A long list of small items stops at the bound, as do pairs and strings.
        let seven = Rc::new(Constant::Integer(7.into()));
        let many = Constant::ProtoList(Type::Integer, vec![seven; 1_000_000]);
        assert_eq!(
            render_constant(&many),
            "(con (list integer) <over 4096 bytes>)"
        );
        let s = Rc::new(Constant::String("9".repeat(5_000)));
        let pair = Constant::ProtoPair(Type::String, Type::String, s.clone(), s);
        let shown = render_constant(&pair);
        assert_eq!(shown, "(con (pair string string) <over 4096 bytes>)");
        // Data nested past the portable depth is named as such.
        let mut deep = uplc::ast::Data::integer(1.into());
        for _ in 0..300 {
            deep = uplc::ast::Data::list(vec![deep]);
        }
        let deep = Constant::Data(deep);
        assert_eq!(render_constant(&deep), "(con data <over 256 levels deep>)");
        // Small constants still go through the printer.
        let five = Rc::new(Constant::Data(data::int(&5.into())));
        let small = Constant::ProtoList(Type::Data, vec![five; 3]);
        assert_eq!(render_constant(&small), "(con (list data) [I 5, I 5, I 5])");
        assert!(render_constant(&small).contains('5'));
    }

    #[test]
    fn the_size_walk_counts_every_integer_by_its_length() {
        use uplc::ast::Type;
        let data_int = |bytes: u32| {
            Rc::new(Constant::Data(uplc::ast::Data::integer(
                BigInt::from(1u8) << (8 * bytes as usize),
            )))
        };
        // 1 node for the list, 1 for each item's Data, 1 for each integer
        // node plus its bytes: 2 items of 2,000-byte bignums (2,001 bytes
        // each) fit; 3 do not.
        let two = Constant::ProtoList(Type::Data, vec![data_int(2_000); 2]);
        assert_eq!(constant_too_large(&two, MAX_RESULT_BYTES, 256), None);
        let three = Constant::ProtoList(Type::Data, vec![data_int(2_000); 3]);
        assert_eq!(
            constant_too_large(&three, MAX_RESULT_BYTES, 256),
            Some(TooLarge::Bytes)
        );
        // Exactly at the bound is shown; one more is not.
        let b = |n: usize| Constant::ByteString(vec![0; n]);
        assert_eq!(constant_too_large(&b(4_095), 4_096, 256), None);
        assert_eq!(
            constant_too_large(&b(4_096), 4_096, 256),
            Some(TooLarge::Bytes)
        );
    }
}
