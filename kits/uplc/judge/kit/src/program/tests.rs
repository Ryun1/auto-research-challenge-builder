//! The reader's tests: hand-written flat bytes and hex text in, a program or
//! a refusal out.

use super::check::builtin_allowed;
use super::*;
use crate::costs::mainnet;
use crate::data;
use rand_core::{RngCore, SeedableRng};
use std::rc::Rc;
use uplc::ast::{Constant, Term, Type};
use uplc::builtins::DefaultFunction;

const BASE: &str = "01010022337006eb4008cdc01bad00148001";

/// A Value entry: a currency and its (token, quantity) pairs.
type ValueEntry = (Vec<u8>, Vec<(Vec<u8>, num_bigint::BigInt)>);

fn read(hex_text: &str) -> Result<Checked, Refusal> {
    read_program(hex_text.as_bytes(), &mainnet().unwrap())
}

fn encode(version: (usize, usize, usize), term: Term<DeBruijn>) -> String {
    hex::encode(Program::<DeBruijn> { version, term }.to_flat().unwrap())
}

/// `λx. x`: closed, and valid in both versions.
fn toy_term() -> Term<DeBruijn> {
    Term::Lambda {
        parameter_name: DeBruijn::new(0).into(),
        body: Term::Var(DeBruijn::new(1).into()).into(),
    }
}

/// An empty list whose type is `k` nested lists of integer: 2k + 1 type tags.
fn nested_list_constant(k: usize) -> Term<DeBruijn> {
    let mut t = Type::Integer;
    for _ in 1..k {
        t = Type::List(Rc::new(t));
    }
    Term::Constant(Constant::ProtoList(t, vec![]).into())
}

/// Writes flat by hand, for inputs the crate's encoder cannot produce.
struct Bits {
    out: Vec<u8>,
    n: usize,
}

impl Bits {
    fn program(v: (u64, u64, u64)) -> Bits {
        let mut b = Bits { out: vec![], n: 0 };
        b.word(v.0);
        b.word(v.1);
        b.word(v.2);
        b
    }
    fn bit(&mut self, one: bool) {
        if self.n.is_multiple_of(8) {
            self.out.push(0);
        }
        if one {
            *self.out.last_mut().unwrap() |= 0x80 >> (self.n % 8);
        }
        self.n += 1;
    }
    fn put(&mut self, width: u32, v: u64) {
        for i in (0..width).rev() {
            self.bit((v >> i) & 1 == 1);
        }
    }
    fn word(&mut self, mut v: u64) {
        loop {
            let low = v & 0x7f;
            v >>= 7;
            if v == 0 {
                self.put(8, low);
                return;
            }
            self.put(8, low | 0x80);
        }
    }
    fn filler(&mut self) {
        let k = 8 - (self.n % 8);
        self.put(k as u32, 1);
    }
    fn bytes(&mut self, b: &[u8]) {
        self.filler();
        for chunk in b.chunks(255) {
            self.put(8, chunk.len() as u64);
            for &x in chunk {
                self.put(8, x as u64);
            }
        }
        self.put(8, 0);
    }
    fn tag(&mut self, t: u64) {
        self.put(4, t);
    }
    fn type_tags(&mut self, tags: &[u64]) {
        for &t in tags {
            self.bit(true);
            self.put(4, t);
        }
        self.bit(false);
    }
    fn data_constant(&mut self, cbor: &[u8]) {
        self.tag(4);
        self.type_tags(&[8]);
        self.bytes(cbor);
    }
    /// A big integer: zigzag, then 7-bit groups.
    fn bigint(&mut self, n: &num_bigint::BigInt) {
        let z: num_bigint::BigUint = if n.sign() == num_bigint::Sign::Minus {
            (n.magnitude() << 1u8) - 1u8
        } else {
            n.magnitude() << 1u8
        };
        let mut groups = z.to_radix_le(128);
        if groups.is_empty() {
            groups.push(0);
        }
        let last = groups.len() - 1;
        for (i, g) in groups.into_iter().enumerate() {
            self.put(8, u64::from(g) | if i < last { 0x80 } else { 0 });
        }
    }
    fn value_constant(&mut self, entries: &[ValueEntry]) {
        self.tag(4);
        self.type_tags(&[13]);
        for (currency, tokens) in entries {
            self.bit(true);
            self.bytes(currency);
            for (token, q) in tokens {
                self.bit(true);
                self.bytes(token);
                self.bigint(q);
            }
            self.bit(false);
        }
        self.bit(false);
    }
    fn finish(mut self) -> String {
        self.filler();
        hex::encode(self.out)
    }
}

// ---- the brief's tests ----

#[test]
fn the_toy_reads_and_round_trips() {
    let c = read_program(BASE.as_bytes(), &mainnet().unwrap()).unwrap();
    assert_eq!((c.script_bytes, c.version), (18, (1, 1, 0)));
    let flat = with_programs(&[&c], |ps| hex::encode(ps[0].to_flat().unwrap())).unwrap();
    assert_eq!(flat, BASE);
}

#[test] // Review Focus 2
fn hex_layout_does_not_matter_but_foreign_bytes_do() {
    let costs = mainnet().unwrap();
    let want = hex::decode(BASE).unwrap();
    for t in [
        BASE.to_uppercase(),
        format!("{BASE}\n"),
        "0101 0022\r\n337006eb\n4008cdc01bad00148001\r\n".to_string(),
        format!(
            "\t{}\n\n",
            BASE.as_bytes()
                .chunks(8)
                .map(|c| std::str::from_utf8(c).unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        ),
    ] {
        assert_eq!(
            read_program(t.as_bytes(), &costs).unwrap().flat,
            want,
            "{t:?}"
        );
    }
    let code = |t: &[u8]| read_program(t, &costs).unwrap_err().code;
    assert_eq!(
        code(&[b"\xef\xbb\xbf".as_slice(), BASE.as_bytes()].concat()),
        "bom"
    );
    assert_eq!(code(format!("{BASE}0").as_bytes()), "hex");
    let e = read_program(format!("0101g{}", &BASE[5..]).as_bytes(), &costs).unwrap_err();
    assert_eq!(e.code, "hex");
    assert!(
        e.detail.contains("offset 4") && e.detail.contains("0x67"),
        "{}",
        e.detail
    );
    assert_eq!(code(b" \r\n"), "empty");
    assert_eq!(
        code(b"5201010022337006eb4008cdc01bad00148001"),
        "cbor-wrapped"
    );
}

#[test]
fn the_size_cap_comes_before_decoding_and_trailing_bytes_are_refused() {
    let costs = mainnet().unwrap();
    let e = read_program("00".repeat(16_385).as_bytes(), &costs).unwrap_err();
    assert_eq!(e.code, "too-large");
    assert!(e.detail.contains("16385") && e.detail.contains("16384"));
    assert_ne!(
        read_program("00".repeat(16_384).as_bytes(), &costs)
            .unwrap_err()
            .code,
        "too-large"
    );
    assert_eq!(
        read_program(format!("{BASE}00").as_bytes(), &costs)
            .unwrap_err()
            .code,
        "trailing-bytes"
    );
}

#[test]
fn versions_and_constr_in_1_0_0() {
    assert!(read(&encode((1, 0, 0), toy_term())).is_ok());
    assert_eq!(
        read(&encode((1, 2, 0), toy_term())).unwrap_err().code,
        "version"
    );
    assert_eq!(
        read(&encode((2, 0, 0), toy_term())).unwrap_err().code,
        "version"
    );
    assert_eq!(
        read(&encode(
            (1, 0, 0),
            Term::Constr {
                tag: 0,
                fields: vec![]
            }
        ))
        .unwrap_err()
        .code,
        "constr-case-in-1.0.0"
    );
}

#[test]
fn builtins_outside_the_pv11_allowlist_are_refused() {
    let known: Vec<u8> = (0..=255u8)
        .filter(|t| DefaultFunction::try_from(*t).is_ok())
        .collect();
    // the crate cannot decode 89–91 (arrays) or anything past 100
    assert_eq!(known, (0..=88).chain(92..=100).collect::<Vec<u8>>());
    for t in 0..=255u8 {
        assert_eq!(
            builtin_allowed(t),
            t <= 88 || (92..=100).contains(&t),
            "{t}"
        );
    }
    for t in known {
        let f = DefaultFunction::try_from(t).unwrap();
        assert!(read(&encode((1, 1, 0), Term::Builtin(f))).is_ok(), "{t}");
    }
}

#[test]
fn constr_fields_and_type_headers() {
    let constr = |n| Term::Constr {
        tag: 0,
        fields: vec![Term::Constant(Constant::Unit.into()); n],
    };
    assert!(read(&encode((1, 1, 0), constr(1024))).is_ok());
    assert_eq!(
        read(&encode((1, 1, 0), constr(1025))).unwrap_err().code,
        "constr-fields"
    );
    // k nested lists of integer: 2k + 1 flat type tags. Values as settled in Step 1 (NODE_LIMITS.md).
    assert!(read(&encode((1, 1, 0), nested_list_constant(15))).is_ok());
    assert_eq!(
        read(&encode((1, 1, 0), nested_list_constant(16)))
            .unwrap_err()
            .code,
        "type-header"
    );
}

#[test]
fn argument_bounds() {
    let two = num_bigint::BigInt::from(2u8);
    let max = two.pow(262_143u32) - 1;
    assert!(check_data(&data::int(&max)).is_ok());
    assert_eq!(
        check_data(&data::int(&(&max + 1))).unwrap_err().code,
        "integer-bound"
    );
    assert!(check_data(&data::int(&-(&max + 1u8))).is_ok());
    assert_eq!(
        check_data(&data::int(&(-(&max + 1u8) - 1u8)))
            .unwrap_err()
            .code,
        "integer-bound"
    );
    assert!(check_data(&data::bytes(&vec![0; 65_536])).is_ok());
    assert_eq!(
        check_data(&data::list(vec![data::bytes(&vec![0; 65_537])]))
            .unwrap_err()
            .code,
        "bytestring-bound"
    );
}

#[test] // Review Focus 1
fn no_input_panics_the_reader() {
    let costs = mainnet().unwrap();
    let flat = hex::decode(BASE).unwrap();
    let mut inputs: Vec<Vec<u8>> = (0..flat.len()).map(|n| flat[..n].to_vec()).collect();
    for i in 0..flat.len() * 8 {
        let mut f = flat.clone();
        f[i / 8] ^= 0x80 >> (i % 8);
        inputs.push(f);
    }
    let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(7);
    for _ in 0..1000 {
        let n = 1 + (rng.next_u32() % 64) as usize;
        let mut b = vec![0u8; n];
        rng.fill_bytes(&mut b);
        inputs.push(b);
    }
    for b in inputs {
        match read_program(hex::encode(&b).as_bytes(), &costs) {
            Ok(_) => {}
            Err(r) => assert!(r.code != "panic" || r.detail.contains("panicked"), "{r:?}"),
        }
    }
}

// ---- further pins ----

#[test]
fn the_crates_builtin_numbering_is_the_nodes() {
    // Builtins_1.65.hs:2603-2616 (encode) and :2707-2721 (decode).
    assert_eq!(DefaultFunction::AddInteger as u8, 0);
    assert_eq!(DefaultFunction::DropList as u8, 88);
    assert_eq!(DefaultFunction::Bls12_381_G1_MultiScalarMul as u8, 92);
    assert_eq!(DefaultFunction::ScaleValue as u8, 100);
    for t in [89, 90, 91, 101] {
        assert!(DefaultFunction::try_from(t).is_err(), "{t}");
    }
    // Every 7-bit tag in a hand-written program: allowed tags read, the rest are refused
    // as "builtin" (89-91 and 101-127) before the crate's decoder sees them.
    for t in 0..=127u64 {
        let mut b = Bits::program((1, 1, 0));
        b.tag(7);
        b.put(7, t);
        let got = read(&b.finish());
        if t <= 88 || (92..=100).contains(&t) {
            assert!(got.is_ok(), "{t}: {got:?}");
        } else {
            assert_eq!(got.unwrap_err().code, "builtin", "{t}");
        }
    }
}

#[test]
fn a_version_word_that_only_wraps_to_1_is_refused() {
    // 1 + 2·2^63 = 2^64 + 1: the crate's 64-bit word decoder would read 1.
    let mut b = Bits { out: vec![], n: 0 };
    b.put(8, 0x81);
    for _ in 0..8 {
        b.put(8, 0x80);
    }
    b.put(8, 0x02);
    b.word(1);
    b.word(0);
    b.tag(6); // error
    let e = read(&b.finish()).unwrap_err();
    assert_eq!(e.code, "decode", "{e:?}");
}

#[test]
fn leftover_type_tags_are_refused() {
    // [7, 5, 0] is a list of integers; a fourth tag is left over, which the node refuses
    // (Universe/Core.hs:481) but the crate ignores.
    for (tags, ok) in [(&[7u64, 5, 0][..], true), (&[7, 5, 0, 0][..], false)] {
        let mut b = Bits::program((1, 1, 0));
        b.tag(4);
        b.type_tags(tags);
        b.bit(false); // the empty list
        let got = read(&b.finish());
        if ok {
            assert!(got.is_ok(), "{got:?}");
        } else {
            assert_eq!(got.unwrap_err().code, "type-header");
        }
    }
    // A 20,000-tag header is refused without building the type.
    let mut b = Bits::program((1, 1, 0));
    b.tag(4);
    let mut tags = vec![];
    for _ in 0..10_000 {
        tags.extend([7, 5]);
    }
    tags.push(0);
    b.type_tags(&tags);
    b.bit(false);
    let e = read(&b.finish()).unwrap_err();
    assert_eq!(e.code, "type-header");
    assert!(e.detail.contains("20001"), "{}", e.detail);
}

fn data_program(cbor: &[u8]) -> Result<Checked, Refusal> {
    let mut b = Bits::program((1, 1, 0));
    b.data_constant(cbor);
    read(&b.finish())
}

#[test]
fn data_constants_are_read_as_the_node_reads_them() {
    let ok = |cbor: &[u8]| assert!(data_program(cbor).is_ok(), "{}", hex::encode(cbor));
    let refused = |cbor: &[u8]| {
        let e = data_program(cbor).unwrap_err();
        assert_eq!(e.code, "decode", "{}: {e:?}", hex::encode(cbor));
    };
    let b64 = [0xab; 64];
    let b65 = [0xab; 65];
    // A leaf bytestring: at most 64 bytes on the wire (Data.hs:261-265) ...
    ok(&[&[0x58, 64][..], &b64].concat());
    refused(&[&[0x58, 65][..], &b65].concat());
    // ... so longer ones are chunked; every chunk ≤ 64.
    ok(&[&[0x5f, 0x58, 64][..], &b64, &[0x41, 0xab, 0xff]].concat());
    refused(&[&[0x5f, 0x58, 65][..], &b65, &[0xff]].concat());
    // Bignums carry bounded bytes too, and only tags 2 and 3 in the initial byte.
    ok(&[0xc2, 0x41, 0x01]);
    ok(&[0xc3, 0x41, 0x01]);
    refused(&[&[0xc2, 0x58, 65][..], &b65].concat());
    refused(&[0xd8, 0x02, 0x41, 0x01]);
    // Constructor tags.
    ok(&[0xd8, 0x79, 0x80]); // 121 []
    ok(&[0xd9, 0x05, 0x00, 0x80]); // 1280 []
    ok(&[0xd9, 0x05, 0x78, 0x80]); // 1400 []
    refused(&[0xd9, 0x05, 0x79, 0x80]); // 1401
    refused(&[0xd8, 0x78, 0x80]); // 120
    ok(&[0xd8, 0x66, 0x82, 0x18, 0x80, 0x80]); // 102 [128, []]
    ok(&[0xd8, 0x66, 0x9f, 0x18, 0x80, 0x80, 0xff]); // 102 [_ 128, []]
    refused(&[0xd8, 0x66, 0x83, 0x18, 0x80, 0x80, 0x00]); // three items
    refused(&[0xd8, 0x66, 0x9f, 0x18, 0x80, 0x80, 0x00, 0xff]); // three items
    refused(&[0xd8, 0x66, 0x82, 0x20, 0x80]); // negative index
                                              // Maps and lists, definite and indefinite; text and floats are not Data.
    ok(&[0xa1, 0x01, 0x02]);
    ok(&[0xbf, 0x01, 0x02, 0xff]);
    refused(&[0xbf, 0x01, 0xff]);
    ok(&[0x9f, 0x01, 0x02, 0xff]);
    refused(&[0x61, 0x61]);
    refused(&[0xf9, 0x00, 0x00]);
    // Enormous claimed lengths fail on the missing bytes, without allocating.
    refused(&[0x9b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
    refused(&[0xbb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
    refused(&[0x5b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
    refused(&[]);
    // Bytes after the one Data item are ignored by the node's deserialiseOrFail.
    ok(&[0x01, 0x02]);
}

#[test]
fn free_variables_are_refused() {
    let lam = |body: Term<DeBruijn>| Term::Lambda {
        parameter_name: DeBruijn::new(0).into(),
        body: body.into(),
    };
    let var = |i: usize| Term::Var(DeBruijn::new(i).into());
    assert!(read(&encode((1, 1, 0), lam(lam(var(2))))).is_ok());
    // Never evaluated, so the crate would run it; the node's checkScope refuses it.
    let never = lam(Term::Delay(var(2).into()));
    assert_eq!(
        read(&encode((1, 1, 0), never)).unwrap_err().code,
        "free-variable"
    );
    assert_eq!(
        read(&encode((1, 1, 0), lam(var(0)))).unwrap_err().code,
        "free-variable"
    );
    // checkScope does not look inside constr or case (Scope.hs:55).
    let inside = Term::Constr {
        tag: 0,
        fields: vec![var(7)],
    };
    assert!(read(&encode((1, 1, 0), inside)).is_ok());
}

#[test]
fn constants_in_a_program_are_bounded() {
    let p = |c: Constant| Program::<DeBruijn> {
        version: (1, 1, 0),
        term: Term::Constant(c.into()),
    };
    let big = num_bigint::BigInt::from(2u8).pow(262_143u32);
    let code = |c| check_program(&p(c)).unwrap_err().code;
    assert!(check_program(&p(Constant::Integer(&big - 1))).is_ok());
    assert!(check_program(&p(Constant::Integer(-big.clone()))).is_ok());
    assert_eq!(code(Constant::Integer(big.clone())), "integer-bound");
    assert_eq!(code(Constant::Integer(-big.clone() - 1)), "integer-bound");
    assert_eq!(
        code(Constant::ByteString(vec![0; 65_537])),
        "bytestring-bound"
    );
    let list = Constant::ProtoList(
        Type::Integer,
        vec![
            Constant::Integer(1.into()).into(),
            Constant::Integer(big.clone()).into(),
        ],
    );
    assert_eq!(code(list), "integer-bound");
    let data = Constant::Data(data::constr(3, vec![data::int(&big)]));
    assert_eq!(code(data), "integer-bound");
}

#[test]
fn guarded_returns_values_and_panic_messages() {
    assert_eq!(guarded(|| 5), Ok(5));
    let e = guarded(|| -> u8 { panic!("boom {}\nsecond line", 7) }).unwrap_err();
    assert_eq!(e, Fault::Panicked("boom 7".into()));
    let long = guarded(|| -> u8 { panic!("{}", "x".repeat(500)) }).unwrap_err();
    let Fault::Panicked(m) = long else {
        panic!("{long:?}")
    };
    assert_eq!(m.chars().count(), 200);
}

#[test]
fn with_programs_decodes_on_the_guarded_thread_in_order() {
    let fast = "01010022337006eb4008dd680081";
    let a = read(BASE).unwrap();
    let b = read(fast).unwrap();
    let back = with_programs(&[&b, &a], |ps| {
        ps.iter()
            .map(|p| hex::encode(p.to_flat().unwrap()))
            .collect::<Vec<_>>()
    });
    assert_eq!(back, Ok(vec![fast.to_string(), BASE.to_string()]));
    // A panic inside `f` is a fault, first line only.
    let e = with_programs(&[&a], |_| -> u8 { panic!("inside f\nmore") });
    assert_eq!(e, Err(Fault::Panicked("inside f".into())));
    // A hand-built Checked that does not pass is a fault, not an overflow or UB.
    let bad = Checked {
        flat: vec![0x01, 0x01, 0x00, 0xf0],
        script_bytes: 4,
        version: (1, 1, 0),
    };
    assert!(matches!(
        with_programs(&[&bad], |_| ()),
        Err(Fault::Panicked(_))
    ));
    // A deep accepted program can be read, used and dropped anywhere: Checked is bytes.
    let mut deep = Bits::program((1, 1, 0));
    for _ in 0..32_000 {
        deep.tag(1);
    }
    deep.tag(6);
    let c = read(&deep.finish()).unwrap();
    let cloned = c.clone();
    assert_eq!(with_programs(&[&cloned], |ps| ps.len()), Ok(1));
    drop(c);
}

#[test]
fn a_judge_fault_is_not_blamed_on_the_submission_and_quotes_nothing() {
    for f in [
        Fault::Panicked(format!("{MARKER} @someone")),
        Fault::Spawn(MARKER.into()),
        Fault::Guard(MARKER.into()),
    ] {
        let r = fault_refusal(&f);
        let phase = if matches!(f, Fault::Guard(_)) {
            "while evaluating this program"
        } else {
            "while reading this program"
        };
        assert!(r.detail.contains(phase), "{}", r.detail);
        assert_eq!(r.code, "judge-fault");
        assert!(r.detail.contains("not of the submission"), "{}", r.detail);
        assert!(!r.detail.contains(MARKER), "{}", r.detail);
    }
}

/// A distinctive ASCII payload a submission might try to get published.
const MARKER: &str = "QZX-MARKER-@someone-https://x.test/<b>";

/// Strings, bytestrings, Data and a Value, each carrying `MARKER`.
fn marked_program() -> Vec<u8> {
    let m = MARKER.as_bytes();
    let mut b = Bits::program((1, 1, 0));
    for _ in 0..4 {
        b.tag(3);
    }
    b.tag(4);
    b.type_tags(&[2]);
    b.bytes(m);
    b.tag(4);
    b.type_tags(&[1]);
    b.bytes(m);
    b.data_constant(&[&[0x58, m.len() as u8][..], m].concat());
    b.value_constant(&[(m[..32].to_vec(), vec![(m[..32].to_vec(), 1i64.into())])]);
    b.tag(4);
    b.type_tags(&[7, 5, 2]);
    b.bit(true);
    b.bytes(m);
    b.bit(false);
    b.filler();
    b.out
}

#[test]
fn refusal_details_are_short_and_printable() {
    let costs = mainnet().unwrap();
    let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(11);
    let marked = marked_program();
    assert!(read(&hex::encode(&marked)).is_ok());
    let mut inputs: Vec<Vec<u8>> = vec![
        b"zz".repeat(5000),
        b"\x07\x1b[31m".to_vec(),
        hex::encode([0x01, 0x01, 0x00, 0xf0]).into_bytes(), // unknown term tag
        MARKER.as_bytes().to_vec(),
    ];
    let hexed = |b: &[u8]| hex::encode(b).into_bytes();
    for n in 0..marked.len() {
        inputs.push(hexed(&marked[..n]));
    }
    for i in 0..marked.len() * 8 {
        let mut f = marked.clone();
        f[i / 8] ^= 0x80 >> (i % 8);
        inputs.push(hexed(&f));
    }
    for _ in 0..3000 {
        let mut f = marked.clone();
        for _ in 0..1 + rng.next_u32() % 4 {
            let at = rng.next_u32() as usize % f.len();
            f[at] = rng.next_u32() as u8;
        }
        inputs.push(hexed(&f));
        let n = 3 + (rng.next_u32() % 254) as usize;
        let mut b = vec![0u8; n];
        rng.fill_bytes(&mut b);
        if rng.next_u32() % 2 == 0 {
            b[..3].copy_from_slice(&[1, 1, 0]); // past the version, into the term
        }
        inputs.push(hexed(&b));
    }
    for t in inputs {
        if let Err(r) = read_program(&t, &costs) {
            assert_ne!(r.code, "judge-fault", "{r:?}");
            assert!(r.detail.chars().count() <= 200, "{r:?}");
            assert!(!r.detail.chars().any(char::is_control), "{r:?}");
            for needle in ["QZX", "MARKER", "@someone", "x.test", "<b>"] {
                assert!(!r.detail.contains(needle), "{r:?}");
            }
        }
    }
}

#[test] // Review finding 1
fn refusal_details_never_quote_the_submission() {
    let m = MARKER.as_bytes();
    let check = |b: Bits, code: &str| {
        let r = read(&b.finish()).unwrap_err();
        assert_eq!(r.code, code, "{r:?}");
        assert!(
            !r.detail.contains("MARKER") && !r.detail.contains("@someone"),
            "{r:?}"
        );
    };
    // [(con string "<marker>") (con string <invalid UTF-8>)]: the wire passes it,
    // the crate refuses the second string.
    let mut b = Bits::program((1, 1, 0));
    b.tag(3);
    b.tag(4);
    b.type_tags(&[2]);
    b.bytes(m);
    b.tag(4);
    b.type_tags(&[2]);
    b.bytes(&[0xff, 0xfe]);
    check(b, "decode");
    // A Data constant with the marker, then a shape only pallas refuses: an
    // indefinite tag-102 array inside a definite one (the node accepts it).
    let mut b = Bits::program((1, 1, 0));
    b.tag(3);
    b.tag(4);
    b.type_tags(&[2]);
    b.bytes(m);
    let cbor = [
        &[0x83, 0x58, m.len() as u8][..],
        m,
        &[0xd8, 0x66, 0x9f, 0x00, 0x80, 0xff, 0x01],
    ]
    .concat();
    b.data_constant(&cbor);
    check(b, "decode");
    // A Value constant with the marker as a token name, then a zero quantity.
    let mut b = Bits::program((1, 1, 0));
    b.value_constant(&[(vec![1], vec![(m[..32].to_vec(), 0i64.into())])]);
    check(b, "decode");
}

#[test] // NODE_LIMITS rule: Value.hs:73-95, :123-145, :556-606
fn value_constants_are_refused_where_the_node_refuses_them() {
    use num_bigint::BigInt;
    let read_value = |entries: &[ValueEntry]| {
        let mut b = Bits::program((1, 1, 0));
        b.value_constant(entries);
        read(&b.finish())
    };
    let big = BigInt::from(2u8).pow(127);
    let k = |n: usize| vec![7u8; n];
    let ok = [
        (k(32), vec![(k(32), &big - 1u8)]),
        (k(33)[..0].to_vec(), vec![(vec![1], -big.clone())]),
    ];
    // Ascending currencies: [] < [7; 32].
    let mut sorted = ok.to_vec();
    sorted.reverse();
    assert!(read_value(&sorted).is_ok());
    assert!(read_value(&[]).is_ok());
    for (why, entries) in [
        (
            "currency over 32 bytes",
            vec![(k(33), vec![(vec![1], BigInt::from(1))])],
        ),
        (
            "token over 32 bytes",
            vec![(vec![1], vec![(k(33), BigInt::from(1))])],
        ),
        (
            "quantity 2^127",
            vec![(vec![1], vec![(vec![1], big.clone())])],
        ),
        (
            "quantity -2^127 - 1",
            vec![(vec![1], vec![(vec![1], -big.clone() - 1u8)])],
        ),
        (
            "zero quantity",
            vec![(vec![1], vec![(vec![1], BigInt::from(0))])],
        ),
        ("empty inner map", vec![(vec![1], vec![])]),
        (
            "currencies not ascending",
            vec![
                (vec![2], vec![(vec![1], 1.into())]),
                (vec![1], vec![(vec![1], 1.into())]),
            ],
        ),
        (
            "tokens not ascending",
            vec![(vec![1], vec![(vec![2], 1.into()), (vec![2], 1.into())])],
        ),
    ] {
        let r = read_value(&entries).unwrap_err();
        assert_eq!(r.code, "decode", "{why}: {r:?}");
    }
}

#[test] // m1
fn an_eleventh_group_in_a_natural_is_refused_before_the_crate_sees_it() {
    // 1 with nine zero groups after it: the crate would shift a group by 70 (a debug panic).
    let mut b = Bits { out: vec![], n: 0 };
    b.put(8, 0x81);
    for _ in 0..9 {
        b.put(8, 0x80);
    }
    b.put(8, 0x00);
    b.word(1);
    b.word(0);
    b.tag(6);
    let r = read(&b.finish()).unwrap_err();
    assert_eq!(r.code, "decode", "{r:?}");
    assert!(r.detail.contains("ten"), "{r:?}");
    // Ten groups, the last at bit 63, still read.
    let mut b = Bits { out: vec![], n: 0 };
    b.put(8, 0x81);
    for _ in 0..8 {
        b.put(8, 0x80);
    }
    b.put(8, 0x00);
    b.word(1);
    b.word(0);
    b.tag(6);
    assert!(read(&b.finish()).is_ok());
}

/// Nesting tests build, read and drop deep programs: all of it on the big stack.
fn on_big_stack(f: impl FnOnce() + Send + 'static) {
    guarded(f).unwrap();
}

#[test] // Review Focus 1
fn pathological_nesting_reads_or_is_refused_without_overflow() {
    on_big_stack(|| {
        let cap = mainnet().unwrap().max_script_bytes;
        let fits = |b: &Bits| b.out.len() < cap;
        // Delays: four bits each, as many as the cap allows.
        let mut b = Bits::program((1, 1, 0));
        while b.out.len() < cap - 1 {
            b.tag(1);
        }
        b.tag(6);
        let n_delays = b.n / 4;
        assert!(n_delays > 32_000, "{n_delays}");
        assert!(read(&b.finish()).is_ok());
        // Lambdas around a variable bound by the outermost.
        let mut b = Bits::program((1, 1, 0));
        let mut depth = 0u64;
        while b.out.len() < cap - 8 {
            b.tag(2);
            depth += 1;
        }
        b.tag(0);
        b.word(depth);
        assert!(fits(&b));
        assert!(read(&b.finish()).is_ok());
        // Left- and right-nested applications of `error`.
        for left in [true, false] {
            let mut b = Bits::program((1, 1, 0));
            let mut k = 0;
            while b.out.len() < cap / 2 - 4 {
                b.tag(3);
                if !left {
                    b.tag(6);
                }
                k += 1;
            }
            b.tag(6);
            if left {
                for _ in 0..k {
                    b.tag(6);
                }
            }
            assert!(fits(&b));
            assert!(read(&b.finish()).is_ok(), "left {left}");
        }
        // Case nested in the scrutinee, each with no branches.
        let mut b = Bits::program((1, 1, 0));
        let k = ((cap - 8) * 8 - 32) / 5; // four bits for the tag, one for the empty list
        for _ in 0..k {
            b.tag(9);
        }
        b.tag(6);
        for _ in 0..k {
            b.bit(false);
        }
        assert!(fits(&b));
        assert!(read(&b.finish()).is_ok());
        // Nested constr, each with one field.
        let mut b = Bits::program((1, 1, 0));
        let k = ((cap - 8) * 8 - 32) / 14; // tag, index 0, one field, and the list's end
        for _ in 0..k {
            b.tag(8);
            b.word(0);
            b.bit(true);
        }
        b.tag(6);
        for _ in 0..k {
            b.bit(false);
        }
        assert!(fits(&b));
        assert!(read(&b.finish()).is_ok());
        // Data nested 16,000 lists deep inside one constant.
        let mut cbor = vec![0x81; 16_000];
        cbor.push(0x80);
        let got = data_program(&cbor);
        assert!(got.is_ok(), "{got:?}");
        // A list constant of lists of lists, within the header bound.
        let mut b = Bits::program((1, 1, 0));
        b.tag(4);
        b.type_tags(&[7, 5, 7, 5, 7, 5, 0]);
        for _ in 0..2000 {
            b.bit(true);
            b.bit(true);
            b.bit(true);
            b.put(8, 2); // zigzag 1
            b.bit(false);
            b.bit(false);
        }
        b.bit(false);
        assert!(read(&b.finish()).is_ok());
        // Over the cap: refused before decoding.
        let mut b = Bits::program((1, 1, 0));
        for _ in 0..200_000 {
            b.tag(1);
        }
        b.tag(6);
        assert_eq!(read(&b.finish()).unwrap_err().code, "too-large");
    });
}

#[test]
fn the_depth_limits_are_implied_by_the_cap() {
    let cap = mainnet().unwrap().max_script_bytes;
    // At least four bits per term level, at least one byte per Data level.
    assert!(cap * 8 / 4 <= MAX_TERM_DEPTH);
    assert!(cap <= MAX_DATA_DEPTH);
}

fn delays(n: usize) -> Vec<u8> {
    let mut b = Bits::program((1, 1, 0));
    for _ in 0..n {
        b.tag(1);
    }
    b.tag(6);
    b.filler();
    b.out
}

fn nested_maps(n: usize) -> Vec<u8> {
    let mut cbor = vec![];
    for _ in 0..n {
        cbor.extend([0xa1, 0x00]);
    }
    cbor.push(0x00);
    cbor
}

#[test]
fn the_wire_refuses_programs_nested_past_the_limits() {
    // Past the cap, so straight into the wire reading (iterative: any thread).
    let code = |b: &[u8]| wire::check(b).map_err(|r| r.code);
    // The top term is depth 1: MAX_TERM_DEPTH - 1 delays around `error` is the limit.
    assert_eq!(code(&delays(MAX_TERM_DEPTH - 1)), Ok(()));
    assert_eq!(code(&delays(MAX_TERM_DEPTH)), Err("too-deep"));
    let data = |n: usize| {
        let mut b = Bits::program((1, 1, 0));
        b.data_constant(&nested_maps(n));
        b.filler();
        b.out
    };
    assert_eq!(code(&data(MAX_DATA_DEPTH)), Ok(()));
    assert_eq!(code(&data(MAX_DATA_DEPTH + 1)), Err("too-deep"));
}

#[test]
fn the_crate_has_stack_to_spare_at_twice_the_limits() {
    // Bypassing the wire reading: decode, evaluate and drop terms nested twice
    // MAX_TERM_DEPTH (delays, and constr, the deepest frames measured), and Data nested
    // twice MAX_DATA_DEPTH (maps, the deepest measured), all on one guarded thread.
    use uplc::ast::NamedDeBruijn;
    use uplc::machine::cost_model::ExBudget;
    let r = guarded(|| {
        let costs = mainnet().unwrap();
        let budget = ExBudget {
            mem: 165_000_000,
            cpu: 100_000_000_000,
        };
        let run = |p: Program<DeBruijn>| {
            Program::<NamedDeBruijn>::from(p).eval_as_with_protocol(
                &uplc::Language::PlutusV3,
                11,
                &costs.plutus_v3,
                Some(&budget),
            )
        };
        let n = 2 * MAX_TERM_DEPTH;
        let mut constrs = Bits::program((1, 1, 0));
        for _ in 0..n {
            constrs.tag(8);
            constrs.word(0);
            constrs.bit(true);
        }
        constrs.tag(6);
        for _ in 0..n {
            constrs.bit(false);
        }
        constrs.filler();
        for bytes in [delays(n), constrs.out] {
            let mut d = Decoder::new(&bytes);
            let p = decode_program(&mut d).unwrap();
            let again = p.clone();
            drop(run(p));
            drop(again);
        }
        let d = uplc::plutus_data(&nested_maps(2 * MAX_DATA_DEPTH)).unwrap();
        let p = Program::<DeBruijn> {
            version: (1, 1, 0),
            term: Term::Constant(Constant::Data(d).into()),
        };
        drop(run(p));
    });
    assert_eq!(r, Ok(()));
}
