//! Reading a submitted program: hex text to flat bytes to a decoded Plutus V3
//! program that passes the static checks the Cardano node makes at protocol
//! version 11, or a precise refusal.
//!
//! The rules, and the plutus 1.65.0.0 source lines they come from, are in
//! `cost-model/NODE_LIMITS.md`. In short, the `uplc` crate's decoder accepts
//! programs the node refuses, so the judge adds the node's checks:
//! - before the crate decodes anything, a hand-written, bounds-checked reading
//!   of the flat bytes (module `wire`) refuses builtin tags the node or the
//!   evaluator lacks, numbers that do not fit 64 bits, constant type headers
//!   that are too long or have tags left over, and `Data` constants whose CBOR
//!   the node's `Data` decoder refuses;
//! - after decoding, `check_program` (module `check`) checks the version,
//!   `constr`/`case` in 1.0.0, the builtin allowlist, `constr` widths, type
//!   headers, free variables and the integer and bytestring bounds of every
//!   constant.
//!
//! The crate's decoder indexes its buffer without bounds checks and recurses
//! once per nested term, and dropping a decoded tree recurses too. So the
//! crate only ever decodes inside [`guarded`] (a thread with a 1 GiB stack,
//! under `catch_unwind`), the `wire` reading first refuses programs nested
//! deeper than [`MAX_TERM_DEPTH`] terms or [`MAX_DATA_DEPTH`] Data containers,
//! and no decoded tree ever leaves the guarded thread: [`Checked`] holds the
//! bytes, and [`with_programs`] re-decodes them on a guarded thread, runs the
//! caller's closure there and drops the trees there.
//!
//! A refusal's detail is public. It is built only from fixed text in this
//! module, numbers and single bytes shown as hex: never from text a crate error,
//! a pretty-printer or a panic produced, which can quote the submission.

mod check;
mod guarded;
#[cfg(test)]
mod tests;
mod wire;

pub use check::{
    check_data, check_program, INTEGER_BOUND_BITS, MAX_BYTESTRING, MAX_CONSTR_FIELDS, MAX_TYPE_TAGS,
};
pub use guarded::guarded;
pub use wire::{MAX_DATA_DEPTH, MAX_TERM_DEPTH};

use crate::costs::Costs;
use pallas_codec::flat::de::{Decoder, Error as FlatError};
use pallas_codec::flat::filler::Filler;
use uplc::ast::{DeBruijn, Program, Term};

/// Refusal details are public: at most this many characters.
const DETAIL_CHARS: usize = 200;

/// Why a program is refused: a stable code and a short, printable detail.
///
/// Details appear next to a stranger's submission in public, so they never
/// hold control characters, are at most 200 characters long, and are built
/// only from fixed text, numbers and single bytes shown as hex.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub code: &'static str,
    pub detail: String,
}

impl Refusal {
    fn new(code: &'static str, detail: impl AsRef<str>) -> Refusal {
        Refusal {
            code,
            detail: printable(detail.as_ref()),
        }
    }
}

/// `s` as published text (`text::published`), cut to `DETAIL_CHARS`.
fn printable(s: &str) -> String {
    crate::text::published(s, DETAIL_CHARS)
}

/// A program that passed every check. Holds bytes, not a tree: cheap to clone, Send, safe to drop anywhere.
/// Only [`read_program`] makes one.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    flat: Vec<u8>,
    version: (usize, usize, usize),
}

impl Checked {
    /// The bare flat bytes the hex text holds.
    pub fn flat(&self) -> &[u8] {
        &self.flat
    }

    /// The program's size: how many bytes of flat it is.
    pub fn script_bytes(&self) -> usize {
        self.flat.len()
    }

    /// The program's version (1.0.0 or 1.1.0).
    pub fn version(&self) -> (usize, usize, usize) {
        self.version
    }

    /// `flat` as a program that passed, though nothing checked it: for tests
    /// of what happens when one did not.
    #[cfg(test)]
    pub(crate) fn unchecked(flat: Vec<u8>, version: (usize, usize, usize)) -> Checked {
        Checked { flat, version }
    }
}

/// A judge-side failure — never the submission's fault.
#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// The guarded thread could not be started.
    Spawn(String),
    /// Code on the guarded thread panicked: the panic's first line, at most
    /// 200 printable characters. It may quote a submission: never publish it.
    Panicked(String),
    /// `eval::evaluate_cases` was given more than `eval::MAX_CASES` cases
    /// (`n` of them): the caller's error. Numbers only: safe to publish.
    TooManyCases { n: usize, max: usize },
    /// The guarded twin run (`eval`'s GUARDS) did something other than return a
    /// value or fail at a guard: it panicked, ran out of its budget, failed
    /// elsewhere, or a guard term did not parse. Fixed text only.
    Guard(String),
}

/// Hex text → bytes. Accepts [0-9a-fA-F] and ASCII space, \t, \n, \r anywhere; refuses a UTF-8 BOM ("bom"), any other byte ("hex", detail names the byte offset and the byte as 0xNN), an odd digit count ("hex") and no digits ("empty").
pub fn parse_hex(text: &[u8]) -> Result<Vec<u8>, Refusal> {
    if text.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Err(Refusal::new(
            "bom",
            "the file starts with a UTF-8 byte-order mark (bytes EF BB BF); save it without one",
        ));
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let mut high: Option<u8> = None;
    let mut digits = 0usize;
    for (offset, &b) in text.iter().enumerate() {
        let nibble = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            b' ' | b'\t' | b'\n' | b'\r' => continue,
            _ => {
                return Err(Refusal::new(
                    "hex",
                    format!("byte 0x{b:02x} at offset {offset} is not a hex digit or whitespace"),
                ))
            }
        };
        digits += 1;
        match high.take() {
            None => high = Some(nibble),
            Some(h) => out.push((h << 4) | nibble),
        }
    }
    if digits == 0 {
        return Err(Refusal::new("empty", "the file holds no hex digits"));
    }
    if high.is_some() {
        return Err(Refusal::new(
            "hex",
            format!("the file holds an odd number of hex digits ({digits})"),
        ));
    }
    Ok(out)
}

/// The refusal code of a failure of the judge itself while reading a
/// program (a panic, or no thread): never the program's fault. Callers
/// turn it into an infrastructure failure.
pub const JUDGE_FAULT: &str = "judge-fault";

/// The refusal code of a program over the size cap, or of a program file
/// over [`MAX_PROGRAM_FILE`].
pub const TOO_LARGE: &str = "too-large";

/// A program file larger than this cannot hold 16,384 bytes of flat in any
/// sane layout; it is refused without being read in full.
pub const MAX_PROGRAM_FILE: u64 = 1 << 20;

/// The refusal of a program file over [`MAX_PROGRAM_FILE`] bytes, for a
/// program cap of `max_script_bytes` bytes of flat.
pub fn file_too_large(max_script_bytes: usize) -> Refusal {
    Refusal::new(
        TOO_LARGE,
        format!(
            "the file is over {MAX_PROGRAM_FILE} bytes; a program is at most {max_script_bytes} bytes of flat"
        ),
    )
}

/// parse_hex, then in order: CBOR bytestring header (first byte 0x40..=0x5f: "cbor-wrapped", pointing at `uplc-judge import`), size cap
/// (> max_script_bytes: "too-large", checked before decoding), decode ("decode"), bytes left after the flat filler ("trailing-bytes"), check_program.
///
/// Before the crate decodes, the `wire` reading refuses what the node's
/// decoder refuses and the crate's does not ("builtin", "type-header" or
/// "decode") and programs nested too deep ("too-deep"). A failure of the
/// judge itself (a panic, or no thread) is "judge-fault". Everything after
/// the size cap runs on a guarded thread, and the decoded tree is dropped there.
pub fn read_program(text: &[u8], costs: &Costs) -> Result<Checked, Refusal> {
    let flat = parse_hex(text)?;
    if let Some(&b) = flat.first().filter(|b| (0x40..=0x5f).contains(*b)) {
        return Err(Refusal::new(
            "cbor-wrapped",
            format!(
                "the first byte, 0x{b:02x}, is a CBOR bytestring header: the file must hold bare \
                 flat; convert it with `uplc-judge import`"
            ),
        ));
    }
    if flat.len() > costs.max_script_bytes {
        return Err(Refusal::new(
            TOO_LARGE,
            format!(
                "the program is {} bytes of flat; the cap is {} bytes",
                flat.len(),
                costs.max_script_bytes
            ),
        ));
    }
    let bytes = flat.clone();
    // The tree is dropped inside the closure; only the version leaves.
    match guarded(move || decode_and_check(&bytes).map(|p| p.version)) {
        Err(fault) => Err(fault_refusal(&fault)),
        Ok(Err(refusal)) => Err(refusal),
        Ok(Ok(version)) => Ok(Checked { flat, version }),
    }
}

/// A judge failure as a refusal. The panic message is not used: it can quote
/// the submission (it goes to stderr through the panic hook).
fn fault_refusal(fault: &Fault) -> Refusal {
    let (what, phase) = match fault {
        Fault::Spawn(_) => ("the judge could not start its decoding thread", "reading"),
        Fault::Panicked(_) => ("the judge's decoder panicked", "reading"),
        Fault::TooManyCases { .. } => ("the judge was given too many cases", "reading"),
        // Raised while evaluating, never while reading: named for completeness.
        Fault::Guard(_) => ("the judge's guarded twin run failed", "evaluating"),
    };
    Refusal::new(
        JUDGE_FAULT,
        format!("{what} while {phase} this program: a failure of the judge, not of the submission"),
    )
}

/// Re-decodes each program on one guarded (big-stack) thread, runs `f` there, and drops the trees there.
/// `f` gets the programs in the order given. A panic inside `f` is Err(Fault::Panicked(first line, ≤ 200 printable chars)).
///
/// Each program is read again with every check `read_program` makes, so a
/// `Checked` that does not pass (only a test can build one) is a
/// `Fault::Panicked`, never an overflow.
pub fn with_programs<R: Send + 'static>(
    cs: &[&Checked],
    f: impl FnOnce(&[Program<DeBruijn>]) -> R + Send + 'static,
) -> Result<R, Fault> {
    let flats: Vec<Vec<u8>> = cs.iter().map(|c| c.flat.clone()).collect();
    guarded(move || {
        let programs: Vec<Program<DeBruijn>> = flats
            .iter()
            .enumerate()
            .map(|(i, flat)| match decode_and_check(flat) {
                Ok(p) => p,
                Err(r) => panic!(
                    "with_programs: Checked program {i} does not pass ({})",
                    r.code
                ),
            })
            .collect();
        f(&programs)
    })
}

/// Everything after the size cap. Runs on the guarded thread.
fn decode_and_check(bytes: &[u8]) -> Result<Program<DeBruijn>, Refusal> {
    wire::check(bytes)?;
    let mut d = Decoder::new(bytes);
    // Not `Program::decode`: it goes through `Term::decode_debug`, whose error
    // quotes every constant read so far, and whose frames are larger.
    let program = decode_program(&mut d).map_err(|e| crate_refusal(&e, d.pos))?;
    d.decode::<Filler>().map_err(|e| crate_refusal(&e, d.pos))?;
    if d.pos != bytes.len() || d.used_bits != 0 {
        let extra = bytes.len().saturating_sub(d.pos);
        return Err(Refusal::new(
            "trailing-bytes",
            format!("{extra} byte(s) follow the end of the program; the node refuses them"),
        ));
    }
    check_program(&program)?;
    Ok(program)
}

fn decode_program(d: &mut Decoder) -> Result<Program<DeBruijn>, FlatError> {
    let version = (d.decode()?, d.decode()?, d.decode()?);
    let term = d.decode::<Term<DeBruijn>>()?;
    Ok(Program { version, term })
}

/// A crate decode error as a fixed classification and a position: the
/// error's own text can quote the submission.
fn crate_refusal(e: &FlatError, pos: usize) -> Refusal {
    let what = match e {
        FlatError::EndOfBuffer | FlatError::NotEnoughBytes(_) | FlatError::NotEnoughBits(_) => {
            "the flat encoding ends early".to_string()
        }
        FlatError::BufferNotByteAligned => {
            "a bytestring does not start on a byte boundary".to_string()
        }
        FlatError::DecodeUtf8(_) => "a string constant is not valid UTF-8".to_string(),
        FlatError::DecodeChar(_) => "a character is not a Unicode scalar value".to_string(),
        FlatError::UnknownTermConstructor(tag, ..) => format!("unknown term tag {tag}"),
        FlatError::IncorrectNumBits | FlatError::Message(_) => {
            "the evaluator's decoder refuses a constant (for example a Value that is not \
             canonical, or Data it cannot read)"
                .to_string()
        }
    };
    Refusal::new("decode", format!("{what} (near byte {pos})"))
}
