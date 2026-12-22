//! A second, bounds-checked reading of the flat bytes that applies the
//! node's decoder rules the crate's decoder does not. It follows the same
//! grammar, holds no recursion over terms, and stops at the end of the term:
//! the filler and trailing bytes are left to the main decode.

use super::check::{builtin_allowed, builtin_refusal, MAX_TYPE_TAGS};
use super::Refusal;

/// The deepest term nesting the judge reads (the top term is depth 1): a
/// judge rule, stricter than the node. The 16,384-byte cap already implies it
/// (four bits per level at least: 2 × 16,384); the `wire` reading enforces it
/// anyway, in case the cap changes. Measured in a debug build on a 1 GiB
/// stack, decoding first overflows at about 168,000 nested `constr`s, the
/// drop and a trivial evaluation deeper still: this is under a quarter of
/// that. See `cost-model/NODE_LIMITS.md`.
pub const MAX_TERM_DEPTH: usize = 32_768;

/// The deepest nesting of arrays, maps and constructor fields inside one
/// `Data` constant the judge reads: a judge rule, stricter than the node.
/// Implied by the cap too (one byte per level at least); measured in a debug
/// build on a 1 GiB stack, decoding first overflows at about 104,000 nested
/// maps.
pub const MAX_DATA_DEPTH: usize = 16_384;

pub(super) fn check(bytes: &[u8]) -> Result<(), Refusal> {
    let mut r = Reader {
        buf: bytes,
        pos: 0,
        used: 0,
    };
    // The version: three naturals. Each must fit the crate's 64-bit word.
    for _ in 0..3 {
        r.word()?;
    }
    // Each entry carries the nesting depth of the term(s) it reads: the
    // depth the crate's decoder recurses to, and later the drop.
    enum Todo {
        Term(usize),
        /// The rest of a list of terms: a 1 bit then a term, or a 0 bit.
        List(usize),
    }
    let mut todo = vec![Todo::Term(1)];
    while let Some(next) = todo.pop() {
        match next {
            Todo::List(depth) => {
                if r.bit()? {
                    todo.push(Todo::List(depth));
                    todo.push(Todo::Term(depth));
                }
            }
            Todo::Term(depth) => {
                if depth > MAX_TERM_DEPTH {
                    return Err(Refusal::new(
                        "too-deep",
                        format!(
                            "terms are nested more than {MAX_TERM_DEPTH} deep (at byte {}); \
                             the judge reads no deeper",
                            r.pos
                        ),
                    ));
                }
                let inner = depth + 1;
                match r.bits(4)? {
                    // var: a de Bruijn index
                    0 => {
                        r.word()?;
                    }
                    // delay, lambda (a de Bruijn binder takes no bits), force
                    1 | 2 | 5 => todo.push(Todo::Term(inner)),
                    // apply
                    3 => {
                        todo.push(Todo::Term(inner));
                        todo.push(Todo::Term(inner));
                    }
                    4 => constant(&mut r)?,
                    // error
                    6 => {}
                    7 => {
                        let tag = r.bits(7)?;
                        if !builtin_allowed(tag) {
                            return Err(builtin_refusal(tag));
                        }
                    }
                    // constr: a tag, then its fields
                    8 => {
                        r.word()?;
                        todo.push(Todo::List(inner));
                    }
                    // case: the scrutinee, then its branches
                    9 => {
                        todo.push(Todo::List(inner));
                        todo.push(Todo::Term(inner));
                    }
                    t => return Err(r.malformed(format!("unknown term tag {t}"))),
                }
            }
        }
    }
    Ok(())
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    used: u32,
}

impl Reader<'_> {
    fn malformed(&self, what: impl AsRef<str>) -> Refusal {
        Refusal::new(
            "decode",
            format!("{} (at byte {})", what.as_ref(), self.pos),
        )
    }

    fn bit(&mut self) -> Result<bool, Refusal> {
        let Some(&byte) = self.buf.get(self.pos) else {
            return Err(self.malformed("the flat encoding ends early"));
        };
        let one = byte & (0x80 >> self.used) != 0;
        self.used += 1;
        if self.used == 8 {
            self.used = 0;
            self.pos += 1;
        }
        Ok(one)
    }

    /// Up to 8 bits, most significant first.
    fn bits(&mut self, n: u32) -> Result<u8, Refusal> {
        let mut v = 0u8;
        for _ in 0..n {
            v = (v << 1) | u8::from(self.bit()?);
        }
        Ok(v)
    }

    /// A natural in 7-bit groups, least significant first. The crate reads
    /// it into a 64-bit word: it silently drops bits past 64, and shifts a
    /// group past bit 63 out of range (a panic in a debug build). So a
    /// value that does not fit 64 bits is refused, and so is any group
    /// after the tenth, even a zero one.
    fn word(&mut self) -> Result<u64, Refusal> {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            if shift >= 64 {
                return Err(
                    self.malformed("a number in the flat encoding has more than ten 7-bit groups")
                );
            }
            let group = self.bits(8)?;
            let low = u64::from(group & 0x7f);
            if low != 0 {
                if (low << shift) >> shift != low {
                    return Err(
                        self.malformed("a number in the flat encoding does not fit 64 bits")
                    );
                }
                value |= low << shift;
            }
            if group & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
        }
    }

    /// An integer constant: zigzag in 7-bit groups, of any length.
    fn skip_integer(&mut self) -> Result<(), Refusal> {
        while self.bits(8)? & 0x80 != 0 {}
        Ok(())
    }

    /// A filler, then chunks of at most 255 bytes, each after its length,
    /// ending with an empty one.
    fn bytes(&mut self) -> Result<Vec<u8>, Refusal> {
        while !self.bit()? {}
        if self.used != 0 {
            return Err(self.malformed("a bytestring does not start on a byte boundary"));
        }
        let mut out = Vec::new();
        loop {
            let Some(&len) = self.buf.get(self.pos) else {
                return Err(self.malformed("the flat encoding ends early"));
            };
            self.pos += 1;
            if len == 0 {
                return Ok(out);
            }
            let end = self.pos + usize::from(len);
            let Some(chunk) = self.buf.get(self.pos..end) else {
                return Err(self.malformed("the flat encoding ends early"));
            };
            out.extend_from_slice(chunk);
            self.pos = end;
        }
    }
}

/// A constant's type, as the crate can read it.
enum Ty {
    Integer,
    Bytes,
    Text,
    Unit,
    Bool,
    Data,
    Value,
    List(Box<Ty>),
    Pair(Box<Ty>, Box<Ty>),
}

fn constant(r: &mut Reader) -> Result<(), Refusal> {
    let mut tags = Vec::new();
    let mut count = 0usize;
    while r.bit()? {
        let t = r.bits(4)?;
        count += 1;
        if count <= MAX_TYPE_TAGS {
            tags.push(t);
        }
    }
    if count > MAX_TYPE_TAGS {
        return Err(Refusal::new(
            "type-header",
            format!(
                "a constant's type header has {count} tags; the node allows at most \
                 {MAX_TYPE_TAGS} from protocol version 11"
            ),
        ));
    }
    let mut rest = &tags[..];
    let ty = parse_type(&mut rest).map_err(|why| r.malformed(why))?;
    if !rest.is_empty() {
        return Err(Refusal::new(
            "type-header",
            format!(
                "a constant's type header has {} tag(s) after its type ends; the node \
                 refuses them",
                rest.len()
            ),
        ));
    }
    value(r, &ty)
}

/// At most `MAX_TYPE_TAGS` tags, so the recursion is shallow.
fn parse_type(tags: &mut &[u8]) -> Result<Ty, String> {
    let Some((&t, rest)) = tags.split_first() else {
        return Err("a constant's type header ends early".into());
    };
    *tags = rest;
    Ok(match t {
        0 => Ty::Integer,
        1 => Ty::Bytes,
        2 => Ty::Text,
        3 => Ty::Unit,
        4 => Ty::Bool,
        8 => Ty::Data,
        13 => Ty::Value,
        7 => match *tags {
            [5, rest @ ..] => {
                *tags = rest;
                Ty::List(Box::new(parse_type(tags)?))
            }
            [7, 6, rest @ ..] => {
                *tags = rest;
                let a = parse_type(tags)?;
                let b = parse_type(tags)?;
                Ty::Pair(Box::new(a), Box::new(b))
            }
            _ => return Err("a constant's type applies something other than list or pair".into()),
        },
        9..=11 => return Err("a BLS12-381 constant cannot be flat-encoded".into()),
        12 => return Err("an array constant: the judge's evaluator cannot read it".into()),
        t => return Err(format!("type tag {t} cannot start a constant's type")),
    })
}

/// One value of type `ty`; recursion only as deep as the type.
fn value(r: &mut Reader, ty: &Ty) -> Result<(), Refusal> {
    match ty {
        Ty::Integer => r.skip_integer(),
        Ty::Bytes | Ty::Text => r.bytes().map(drop),
        Ty::Unit => Ok(()),
        Ty::Bool => r.bit().map(drop),
        Ty::Data => {
            let at = r.pos;
            let cbor = r.bytes()?;
            data_cbor(&cbor).map_err(|e| match e {
                DataError::TooDeep => Refusal::new(
                    "too-deep",
                    format!(
                        "the Data constant at byte {at} nests more than {MAX_DATA_DEPTH} \
                         arrays, maps or constructors; the judge reads no deeper"
                    ),
                ),
                DataError::Malformed(why) => Refusal::new(
                    "decode",
                    format!(
                        "the Data constant at byte {at} is refused by the node's decoder: {why}"
                    ),
                ),
            })
        }
        // [(currency, [(token, quantity)])]
        Ty::Value => {
            while r.bit()? {
                r.bytes()?;
                while r.bit()? {
                    r.bytes()?;
                    r.skip_integer()?;
                }
            }
            Ok(())
        }
        Ty::List(t) => {
            while r.bit()? {
                value(r, t)?;
            }
            Ok(())
        }
        Ty::Pair(a, b) => {
            value(r, a)?;
            value(r, b)
        }
    }
}

/// What is still open while reading Data CBOR.
enum Open {
    /// This many more items.
    Items(u64),
    /// Items until a break.
    Indef,
    /// Key–value pairs until a break; `half` while a key awaits its value.
    IndefMap { half: bool },
    /// The break closing an indefinite tag-102 array.
    Break,
}

enum Arg {
    Len(u64),
    Indef,
}

struct Cbor<'a> {
    b: &'a [u8],
    i: usize,
}

impl Cbor<'_> {
    fn next(&mut self) -> Result<u8, String> {
        let x = *self.b.get(self.i).ok_or("the CBOR ends early")?;
        self.i += 1;
        Ok(x)
    }

    fn peek(&self) -> Result<u8, String> {
        Ok(*self.b.get(self.i).ok_or("the CBOR ends early")?)
    }

    fn head(&mut self) -> Result<(u8, Arg), String> {
        let initial = self.next()?;
        let major = initial >> 5;
        let arg = match initial & 0x1f {
            n @ 0..=23 => Arg::Len(u64::from(n)),
            n @ 24..=27 => {
                let mut v = 0u64;
                for _ in 0..(1u32 << (n - 24)) {
                    v = (v << 8) | u64::from(self.next()?);
                }
                Arg::Len(v)
            }
            31 if matches!(major, 2 | 4 | 5) => Arg::Indef,
            _ => {
                return Err(format!(
                    "CBOR byte 0x{initial:02x} does not start Plutus Data"
                ))
            }
        };
        Ok((major, arg))
    }

    /// A leaf bytestring: definite, or indefinite with definite chunks;
    /// every chunk at most 64 bytes.
    fn bounded_bytes(&mut self, arg: Arg) -> Result<(), String> {
        match arg {
            Arg::Len(n) => self.chunk(n),
            Arg::Indef => {
                loop {
                    if self.peek()? == 0xff {
                        self.i += 1;
                        return Ok(());
                    }
                    match self.head()? {
                    (2, Arg::Len(n)) => self.chunk(n)?,
                    _ => return Err("an indefinite bytestring holds a chunk that is not a definite bytestring".into()),
                }
                }
            }
        }
    }

    fn chunk(&mut self, n: u64) -> Result<(), String> {
        if n > 64 {
            return Err(format!("a bytestring chunk of {n} bytes; the limit is 64"));
        }
        let end = self.i + n as usize;
        if end > self.b.len() {
            return Err("the CBOR ends early".into());
        }
        self.i = end;
        Ok(())
    }

    /// The fields of a constructor: an array, definite or not.
    fn fields(&mut self, open: &mut Vec<Open>) -> Result<(), String> {
        match self.head()? {
            (4, Arg::Len(n)) => open.push(Open::Items(n)),
            (4, Arg::Indef) => open.push(Open::Indef),
            _ => return Err("a constructor's fields are not an array".into()),
        }
        Ok(())
    }
}

enum DataError {
    /// Fixed text and numbers only.
    Malformed(String),
    TooDeep,
}

impl From<String> for DataError {
    fn from(why: String) -> Self {
        DataError::Malformed(why)
    }
}

/// The node's `decodeData` (PlutusCore/Data.hs): exactly one item is
/// read; bytes after it are ignored, as `deserialiseOrFail` ignores them.
/// Also the judge's depth rule: at most `MAX_DATA_DEPTH` open containers
/// (arrays, maps, constructor fields; the break that closes an indefinite
/// tag-102 array counts as one too, which errs strict).
fn data_cbor(b: &[u8]) -> Result<(), DataError> {
    let mut c = Cbor { b, i: 0 };
    let mut open = vec![Open::Items(1)];
    while let Some(top) = open.last_mut() {
        match top {
            Open::Items(0) => {
                open.pop();
                continue;
            }
            Open::Items(n) => *n -= 1,
            Open::Indef => {
                if c.peek()? == 0xff {
                    c.i += 1;
                    open.pop();
                    continue;
                }
            }
            Open::IndefMap { half } => {
                if !*half && c.peek()? == 0xff {
                    c.i += 1;
                    open.pop();
                    continue;
                }
                *half = !*half;
            }
            Open::Break => {
                if c.next()? != 0xff {
                    return Err(DataError::Malformed(
                        "a tag-102 constructor holds more than two items".into(),
                    ));
                }
                open.pop();
                continue;
            }
        }
        item(&mut c, &mut open)?;
        if open.len() - 1 > MAX_DATA_DEPTH {
            return Err(DataError::TooDeep);
        }
    }
    Ok(())
}

fn item(c: &mut Cbor, open: &mut Vec<Open>) -> Result<(), String> {
    let initial = c.peek()?;
    let (major, arg) = c.head()?;
    match (major, arg) {
        (0 | 1, Arg::Len(_)) => {}
        (2, arg) => c.bounded_bytes(arg)?,
        (4, Arg::Len(n)) => open.push(Open::Items(n)),
        (4, Arg::Indef) => open.push(Open::Indef),
        // n pairs are 2n items; a count that overflows cannot be present.
        (5, Arg::Len(n)) => open.push(Open::Items(
            n.checked_mul(2).ok_or("a map claims too many pairs")?,
        )),
        (5, Arg::Indef) => open.push(Open::IndefMap { half: false }),
        (6, Arg::Len(tag)) => match tag {
            // Bignums: cborg sees an integer only for the one-byte tags 0xc2 and 0xc3.
            2 | 3 if initial == 0xc0 | tag as u8 => match c.head()? {
                (2, arg) => c.bounded_bytes(arg)?,
                _ => return Err("a bignum does not hold a bytestring".into()),
            },
            2 | 3 => return Err(format!("bignum tag {tag} is not written in one byte")),
            121..=127 | 1280..=1400 => c.fields(open)?,
            102 => {
                match c.head()? {
                    (4, Arg::Len(2)) => {}
                    (4, Arg::Indef) => open.push(Open::Break),
                    (4, Arg::Len(n)) => {
                        return Err(format!("a tag-102 constructor holds {n} items, not 2"))
                    }
                    _ => return Err("a tag-102 constructor is not an array".into()),
                }
                match c.head()? {
                    (0, Arg::Len(_)) => {}
                    _ => {
                        return Err("a tag-102 constructor index is not an unsigned integer".into())
                    }
                }
                c.fields(open)?;
            }
            t => return Err(format!("CBOR tag {t} is not a Plutus Data tag")),
        },
        _ => return Err(format!("CBOR major type {major} is not Plutus Data")),
    }
    Ok(())
}
