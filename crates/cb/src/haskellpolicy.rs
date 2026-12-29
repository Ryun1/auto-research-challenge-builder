//! Source policy for Haskell candidates (issue #51), diffed against the baseline.
//!
//! An allowlist, not a denylist. GHC pragma names are case-insensitive and
//! `{-#ANN` needs no space, so plain substring bans miss them. This module lexes
//! the source the way GHC does (comments, strings and char literals are not code),
//! then checks, per file against the same baseline file:
//!
//! - **Pragmas.** Optimisation and declaration pragmas (`INLINE`, `UNPACK`, ...)
//!   are fine anywhere. `LANGUAGE` extensions must be on a safe list or already
//!   on in that baseline file, and a few are never allowed (`MagicHash`, TH,
//!   FFI, ...). Every other pragma (`OPTIONS_GHC`, `ANN`, `RULES`, `INCLUDE`, ...)
//!   must appear verbatim in that baseline file.
//! - **CPP.** Directive lines must each appear in that baseline file.
//! - **Imports.** A module must be package-local, on a safe list, or imported
//!   by the baseline. Modules that reach memory, IO or GHC internals must match
//!   a baseline import declaration exactly (same import list). Some are never
//!   allowed (`GHC.Exts`, `GHC.Prim`, `System.IO`, ...).
//! - **Tokens.** No `foreign` declarations. Identifiers containing `unsafe`
//!   (any case), `runRW#` or a friend of it are counted, each spelling on its
//!   own, and may not exceed the baseline's counts.
//! - **Text.** A changed file may not hold text that GHC, or cpp before it, could
//!   split into code and comments differently from this module (`lex`,
//!   `cpp_unsure`): non-ASCII characters in code, mostly.
//! - **Files.** Only `src/` may differ from the baseline, and `src/` has the
//!   same file set (the cabal file is frozen, so a new module couldn't build).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Pragmas that only steer optimisation or declare things. Safe anywhere.
const SAFE_PRAGMAS: &[&str] = &[
    "INLINE",
    "INLINABLE",
    "INLINEABLE",
    "NOINLINE",
    "OPAQUE",
    "SPECIALISE",
    "SPECIALIZE",
    "UNPACK",
    "NOUNPACK",
    "COMPLETE",
    "MINIMAL",
    "OVERLAPPING",
    "OVERLAPPABLE",
    "OVERLAPS",
    "INCOHERENT",
    "DEPRECATED",
    "WARNING",
    "SCC",
];

/// Extensions with no route to memory, IO or compile-time code execution.
const SAFE_EXTENSIONS: &[&str] = &[
    "AllowAmbiguousTypes",
    "BangPatterns",
    "BinaryLiterals",
    "BlockArguments",
    "ConstraintKinds",
    "DataKinds",
    "DefaultSignatures",
    "DeriveAnyClass",
    "DeriveFoldable",
    "DeriveFunctor",
    "DeriveGeneric",
    "DeriveTraversable",
    "DerivingStrategies",
    "DerivingVia",
    "DuplicateRecordFields",
    "EmptyCase",
    "ExistentialQuantification",
    "FlexibleContexts",
    "FlexibleInstances",
    "FunctionalDependencies",
    "GADTs",
    "GeneralizedNewtypeDeriving",
    "InstanceSigs",
    "KindSignatures",
    "LambdaCase",
    "MultiParamTypeClasses",
    "MultiWayIf",
    "NamedFieldPuns",
    "NoStarIsType",
    "NumericUnderscores",
    "OverloadedRecordDot",
    "OverloadedStrings",
    "PatternGuards",
    "PatternSynonyms",
    "PolyKinds",
    "RankNTypes",
    "RecordWildCards",
    "ScopedTypeVariables",
    "StandaloneDeriving",
    "Strict",
    "StrictData",
    "TupleSections",
    "TypeApplications",
    "TypeData",
    "TypeFamilies",
    "TypeOperators",
    "UndecidableInstances",
    "ViewPatterns",
];

/// Raw memory and primops: allowed only in a file whose baseline already
/// enables them (e.g. cardano-ledger-core's Coin.hs uses UnboxedTuples).
const BASELINE_ONLY_EXTENSIONS: &[&str] = &[
    "MagicHash",
    "UnboxedTuples",
    "UnboxedSums",
    "UnliftedNewtypes",
    "UnliftedDatatypes",
];

/// Never allowed, even if the baseline file has them: compile-time code
/// (TH), FFI, and Safe Haskell escape hatches.
const BANNED_EXTENSIONS: &[&str] = &[
    "TemplateHaskell",
    "TemplateHaskellQuotes",
    "QuasiQuotes",
    "UnliftedFFITypes",
    "GHCForeignImportPrim",
    "ForeignFunctionInterface",
    "CApiFFI",
    "InterruptibleFFI",
    "StaticPointers",
    "PackageImports",
    "Unsafe",
    "Trustworthy",
];

/// Modules that reach primops, raw memory, IO or processes: allowed only as
/// an exact copy of an import declaration in the same baseline file (upstream
/// has e.g. `import GHC.Base (Type)` and `import Debug.Trace (trace)`).
const BANNED_MODULES: &[&str] = &[
    "GHC.Exts",
    "GHC.Prim",
    "GHC.Base",
    "GHC.Magic",
    "GHC.ST",
    "GHC.IO",
    "GHC.IORef",
    "GHC.Conc",
    "GHC.Ptr",
    "GHC.ForeignPtr",
    "GHC.Weak",
    "GHC.Stable",
    "GHC.StableName",
    "System.IO",
    "System.Process",
    "System.Environment",
    "System.Exit",
    "System.Posix",
    "System.Mem",
    "Data.IORef",
    "Debug.Trace",
    "Language.Haskell.TH",
    "Control.Concurrent",
    "Codec.CBOR.Magic",
];

/// Prefixes (whole module-name segments) that reach memory, IO or GHC
/// internals: allowed only as an exact copy of a baseline import declaration.
const SENSITIVE_PREFIXES: &[&str] = &[
    "GHC",
    "Foreign",
    "System",
    "Unsafe",
    "Data.Primitive",
    "Control.Monad.ST",
    "Control.Exception",
    "Data.Array",
    "Codec.CBOR.Read",
    "Codec.CBOR.ByteArray",
];

/// Plain pure modules a candidate may import even if the baseline doesn't.
const SAFE_MODULES: &[&str] = &[
    "Control.Applicative",
    "Control.Monad",
    "Data.Bits",
    "Data.Bool",
    "Data.Char",
    "Data.Coerce",
    "Data.Either",
    "Data.Foldable",
    "Data.Function",
    "Data.Functor",
    "Data.Int",
    "Data.Kind",
    "Data.List",
    "Data.List.NonEmpty",
    "Data.Maybe",
    "Data.Monoid",
    "Data.Ord",
    "Data.Proxy",
    "Data.Ratio",
    "Data.Semigroup",
    "Data.Traversable",
    "Data.Tuple",
    "Data.Void",
    "Data.Word",
    "Numeric.Natural",
];

/// Identifiers counted against the baseline (besides anything containing "unsafe").
const COUNTED: &[&str] = &[
    "runRW#",
    "realWorld#",
    "accursedUnutterablePerformIO",
    "inlinePerformIO",
];

/// A lexed source file.
#[derive(Debug, Default, PartialEq)]
pub struct Lexed {
    /// The code with comments, pragmas, strings and char literals blanked
    /// (newlines kept).
    pub code: String,
    /// Each `{-# ... #-}` pragma body, whitespace-normalised.
    pub pragmas: Vec<String>,
    /// Ended inside a string, comment or pragma, or a string GHC would
    /// reject: the split above can't be trusted, so the file is refused.
    pub malformed: bool,
    /// The first place where GHC may split the text differently (see `lex`).
    /// A changed file with one is refused.
    pub unsure: Option<String>,
    /// Where each line after the first starts: in code (0), that deep in nested
    /// comments, or `IN_PRAGMA`. A line that starts in a string counts as code:
    /// only a string gap has those, and a CPP file can't.
    pub lines: Vec<usize>,
}

const IN_PRAGMA: usize = usize::MAX;

/// GHC's `$symbol`: the ASCII ones, and the operators `×` and `⭒` of
/// cardano-ledger. Those two are symbols (Unicode categories Sm and So) in every
/// GHC. Add a character here only if the same is true of it.
fn is_symbol(c: char) -> bool {
    "!#$%&*+./<=>?@\\^|-~:×⭒".contains(c)
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '\''
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Splits Haskell source into code and pragmas, the way GHC's lexer sees it.
///
/// Where this lexer can't be sure of GHC's reading it says so in `unsure`
/// instead of guessing. Read from the start of the file, both lexers are in the
/// same state (code, comment, string, literal or pragma) at every character up
/// to the first one refused, so in a file with no refusal they agree throughout.
/// Checked against compiler/GHC/Parser/Lexer.x of GHC 9.6.7:
///
/// - `adjustChar` turns a non-ASCII character into a class (symbol, letter,
///   space, ...). A symbol makes `--` part of an operator, a letter extends an
///   identifier. So: no non-ASCII in code, nor right after a run of dashes.
///   Comments, strings and literals only look for ASCII delimiters. The two
///   exceptions, in `is_symbol`, have a known class, so they are lexed as it.
/// - The longest token wins, and extensions add tokens ending in a symbol
///   (`x#`, `(#`, `[|`), so where an operator starts depends on them. So: no
///   `--` next to another symbol character. A run of dashes on its own is a
///   comment under every extension.
/// - A prime belongs to an identifier, not to a number: `1'a'` is two tokens.
///   So: no prime right after a number or after `#` (labels, `#a'`).
/// - A pragma's body is ordinary tokens to GHC, or a nested comment if GHC
///   ignores the pragma there. So: a body in which `#-}` could end neither, or
///   end them somewhere else, is refused (`pragma_unsure`).
pub fn lex(src: &str) -> Lexed {
    let b: Vec<char> = src.chars().collect();
    let mut out = Lexed::default();
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    let unsure = |out: &mut Lexed, at: usize, why: &str| {
        if out.unsure.is_none() {
            let line = 1 + b[..at].iter().filter(|&&c| c == '\n').count();
            out.unsure = Some(format!("line {line}: {why}"));
        }
    };
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let at = |k: usize| b.get(i + k).copied();
        // {-# pragma #-} (not nested)
        if c == '{' && at(1) == Some('-') && at(2) == Some('#') {
            let start = i + 3;
            let mut j = start;
            while j + 2 < b.len() && !(b[j] == '#' && b[j + 1] == '-' && b[j + 2] == '}') {
                j += 1;
            }
            if j + 2 >= b.len() {
                out.malformed = true;
                j = b.len();
            }
            let end = j;
            let body: String = b[start.min(end)..end].iter().collect();
            if let Some(why) = pragma_unsure(&body) {
                unsure(&mut out, i, why);
            }
            out.pragmas.push(norm(&body));
            let stop = (j + 3).min(b.len());
            out.code.extend(b[i..stop].iter().map(|&c| blank(c)));
            mark_lines(&mut out, &b[i..stop], IN_PRAGMA);
            i = stop;
            continue;
        }
        // {- nested comment -}
        if c == '{' && at(1) == Some('-') {
            let mut depth = 0;
            while i < b.len() {
                if b[i] == '{' && b.get(i + 1) == Some(&'-') {
                    depth += 1;
                    out.code.push_str("  ");
                    i += 2;
                } else if b[i] == '-' && b.get(i + 1) == Some(&'}') {
                    depth -= 1;
                    out.code.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    out.code.push(blank(b[i]));
                    if b[i] == '\n' {
                        out.lines.push(depth);
                    }
                    i += 1;
                }
            }
            if depth > 0 {
                out.malformed = true;
            }
            continue;
        }
        // A run of symbol characters: an operator, or a -- line comment if it
        // is 2+ dashes and nothing else.
        if is_symbol(c) {
            let end = run(&b, i, is_symbol);
            let op: String = b[i..end].iter().collect();
            if op.len() > 1 && op.chars().all(|c| c == '-') {
                if b.get(end).is_some_and(|c| !c.is_ascii()) {
                    unsure(&mut out, i, "non-ASCII character right after --");
                }
                while i < b.len() && b[i] != '\n' {
                    out.code.push(' ');
                    i += 1;
                }
                continue;
            }
            if op.contains("--") {
                unsure(&mut out, i, "-- next to another symbol character");
            }
            if op.ends_with('#') && b.get(end) == Some(&'\'') {
                unsure(&mut out, i, "' right after #");
            }
            out.code.push_str(&op);
            i = end;
            continue;
        }
        // "string" (escapes and gaps)
        if c == '"' {
            let start = i;
            out.code.push(' ');
            i += 1;
            while i < b.len() && b[i] != '"' {
                if b[i] == '\n' {
                    out.malformed = true; // GHC: lexical error
                }
                if b[i] != '\\' {
                    out.code.push(blank(b[i]));
                    i += 1;
                    continue;
                }
                match b.get(i + 1) {
                    // String gap: \ whitespace... \
                    Some(w) if w.is_whitespace() => {
                        out.code.push(' ');
                        i += 1;
                        while i < b.len() && b[i].is_whitespace() {
                            out.code.push(blank(b[i]));
                            i += 1;
                        }
                        if b.get(i) == Some(&'\\') {
                            out.code.push(' ');
                            i += 1;
                        } else {
                            out.malformed = true;
                        }
                    }
                    // \^X: X may be \ (control-backslash)
                    Some('^') => {
                        let stop = (i + 3).min(b.len());
                        out.code.extend(b[i..stop].iter().map(|&c| blank(c)));
                        i = stop;
                    }
                    // \" \\ \n \x41 \NUL ...: the rest of a long escape is
                    // alphanumeric, so consuming two chars is enough.
                    _ => {
                        let stop = (i + 2).min(b.len());
                        out.code.extend(b[i..stop].iter().map(|&c| blank(c)));
                        i = stop;
                    }
                }
            }
            if i < b.len() {
                out.code.push(' ');
                i += 1;
            } else {
                out.malformed = true;
            }
            mark_lines(&mut out, &b[start..i], 0);
            continue;
        }
        // Identifier (with its primes) or number (which has none).
        if is_ident(c) && c != '\'' {
            let end = if c.is_ascii_digit() {
                run(&b, i, |c| is_ident(c) && c != '\'')
            } else {
                run(&b, i, is_ident)
            };
            if let Some(k) = (i..end).find(|&k| !b[k].is_ascii()) {
                unsure(&mut out, k, &non_ascii(b[k]));
            }
            if c.is_ascii_digit() && b.get(end) == Some(&'\'') {
                unsure(&mut out, i, "' right after a number");
            }
            out.code.extend(&b[i..end]);
            i = end;
            continue;
        }
        // 'c' char literal, or the quote of a promoted 'Constructor. Never a
        // prime: those went with their identifier.
        if c == '\'' {
            // ''T, a Template Haskell name: GHC takes both quotes as one token.
            if at(1) == Some('\'') {
                out.code.push_str("''");
                i += 2;
                continue;
            }
            let end = if at(1) == Some('\n') && at(2) == Some('\'') {
                out.malformed = true; // GHC: lexical error
                None
            } else if at(1) == Some('\\') {
                // The escaped char (at i+2, maybe ' or \, or ^X) is never the end.
                let from = if at(2) == Some('^') { i + 4 } else { i + 3 };
                let end = (from..b.len().min(i + 12)).find(|&k| b[k] == '\'');
                if end.is_none() {
                    unsure(&mut out, i, "character literal not understood");
                }
                end
            } else if at(2) == Some('\'') {
                Some(i + 2)
            } else {
                None
            };
            if let Some(e) = end {
                out.code.extend(b[i..=e].iter().map(|&c| blank(c)));
                mark_lines(&mut out, &b[i..=e], 0);
                i = e + 1;
                continue;
            }
        }
        if !c.is_ascii() {
            unsure(&mut out, i, &non_ascii(c));
        }
        if c == '\n' {
            out.lines.push(0);
        }
        out.code.push(c);
        i += 1;
    }
    out
}

/// Records in `lines` the lines that start in `text`.
fn mark_lines(out: &mut Lexed, text: &[char], start: usize) {
    let n = text.iter().filter(|&&c| c == '\n').count();
    out.lines.extend(std::iter::repeat_n(start, n));
}

fn non_ascii(c: char) -> String {
    format!("non-ASCII character {c:?} in code")
}

/// End of the run of characters from `i` on that satisfy `f`.
fn run(b: &[char], i: usize, f: impl Fn(char) -> bool) -> usize {
    (i..b.len()).find(|&k| !f(b[k])).unwrap_or(b.len())
}

/// Why GHC might not end the pragma with this body at the first `#-}`. It reads
/// the body as tokens (comments, strings and all), as plain text (`OPTIONS_GHC`)
/// or as a nested comment (a pragma it doesn't know or doesn't expect there), so
/// all three have to end in the same place. Non-ASCII letters are refused too:
/// `ı` upper-cases to `I`, so the pragma's name could be one GHC doesn't know.
fn pragma_unsure(body: &str) -> Option<&'static str> {
    if !body.is_ascii() {
        return Some("non-ASCII character in a pragma");
    }
    // `--` is a comment only where the body is tokens, which OPTIONS never is.
    let options = pragma_parts(body.trim_start()).0.starts_with("OPTIONS");
    if body.contains("{-") || body.contains("-}") || (body.contains("--") && !options) {
        return Some("{-, -} or -- in a pragma");
    }
    // `x#-}` can be the tokens `x#`, `-`, `}`, and `+#-}` is `+#-`, `}`.
    if !body.ends_with(|c: char| c.is_ascii_whitespace()) {
        return Some("no space before #-}");
    }
    let l = lex(body);
    if l.malformed || l.unsure.is_some() {
        return Some("string or literal in a pragma not understood");
    }
    None
}

/// Why the C preprocessor could change how a CPP file splits into code and
/// comments. GHC lexes cpp's output, `lex` the source. If every directive line
/// starts and ends in code, then so does each stretch between directives, and
/// it reads the same whichever of them cpp keeps. The rest of what cpp rewrites
/// is refused too: it joins lines at a backslash, removes `/* */` (gluing the
/// tokens around it) and replaces macros. A file that defines or undefines a name
/// itself is refused for that directive. Well-known names are refused wherever
/// they are (`is_macro`), and any other name where it matters (`name_unsure`).
/// So a name given with `-D`, on the command line or in a cabal file, is covered
/// if it is longer than one letter and stands for an unsigned number, a name,
/// nothing, or a string with no quote, backslash, comment or pragma mark in it.
/// A challenge's build must not define any of these, which are not covered:
///
/// - A name of one letter, a macro that takes arguments, or one that stands for
///   anything else. A string with `{-` in it opens a comment inside a comment.
/// - Two names that both stand for nothing. `name_unsure` takes them away together
///   only if there is no space between them, and `foo bar#!` at the start of a line
///   would become ` #!`, a line that GHC skips.
/// - A name that stands for one the pragma, import or token checks refuse, such as
///   `unsafePerformIO`. They see the name in the file, not what it stands for.
///
/// CPP turned on outside the file can't be seen here. Only the file's own pragmas
/// are looked at, so a challenge must not enable CPP in a cabal file.
fn cpp_unsure(raw: &str, l: &Lexed) -> Option<String> {
    // LANGUAGE CPP, or OPTIONS_GHC with -cpp or -XCPP.
    let on = |p: &String| {
        let (name, args) = pragma_parts(p);
        (name == "LANGUAGE" || name.starts_with("OPTIONS"))
            && args.to_ascii_lowercase().contains("cpp")
    };
    if !l.pragmas.iter().any(on) {
        return None;
    }
    for (n, (ln, code)) in raw.split('\n').zip(l.code.split('\n')).enumerate() {
        let why = if ln.trim_end().ends_with('\\') {
            "backslash at the end of a line in a CPP file"
        } else if ln.contains("/*") {
            "/* in a CPP file"
        } else if ln.trim_start().starts_with("%:") {
            "%: at the start of a line in a CPP file"
        } else if let Some(d) = cpp_lines(ln).first() {
            let name = d[1..].trim_start();
            let name = name.split(|c: char| !c.is_ascii_alphabetic()).next();
            let alone = lex(ln);
            if !code.trim_start().starts_with('#') {
                "CPP directive inside a comment, string or pragma"
            } else if alone.malformed || alone.unsure.is_some() {
                "CPP directive with an open comment, string or pragma"
            } else if ![
                "if", "ifdef", "ifndef", "elif", "else", "endif", "error", "warning",
            ]
            .contains(&name.unwrap_or(""))
            {
                "CPP directive other than a conditional"
            } else {
                continue;
            }
        } else if ln
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .any(is_macro)
        {
            "CPP macro outside a directive"
        } else {
            let start = if n == 0 { 0 } else { l.lines[n - 1] };
            match name_unsure(ln, start) {
                Some(why) => return Some(format!("line {}: {why}", n + 1)),
                None => continue,
            }
        };
        return Some(format!("line {}: {why}", n + 1));
    }
    None
}

/// Why the rest of a CPP file's line could read differently if cpp replaced one
/// of its names, whatever the name. `start` is where the line starts, as in
/// `Lexed::lines`. The line is read again with each name replaced:
///
/// - by a number (`)` here, which ends a token and takes no prime either): the
///   prime of `go'` then starts a token, and in `go' '"'` that is the character
///   `' '`. Most primed names read the same either way.
/// - by a string: the same, and in a string it ends that string, so a backslash
///   before it (`"\nfoo"`, the name `nfoo`) escapes its quote.
/// - by nothing: what is around it joins, `-foo-` to `--` or `{foo-` to `{-`. A
///   line that then starts with `#` can be one that GHC skips (`#!`, `# 1 "f"`),
///   so it must not open or close a comment. Names with no space between them are
///   also taken away together: `--foo-bar|` needs both gone to be an operator.
///
/// Names of one letter are left out: `go' c = c == '\n'` would be refused for `n`.
fn name_unsure(line: &str, start: usize) -> Option<String> {
    // Reading a line once per name is quadratic. The longest line in cardano-ledger's
    // and plutus-core's CPP files has 217 bytes.
    if line.len() > 300 {
        return Some("over 300 bytes long in a CPP file".into());
    }
    let prefix = match start {
        0 => String::new(),
        IN_PRAGMA => "{-# ".into(),
        // A line can't close more comments than it has characters.
        depth => "{-".repeat(depth.min(line.len() + 1)),
    };
    // The line's code, with `skip` characters left out at each of `cuts`. A quote
    // mark that is a token here and half of `' '` there hides nothing, so those
    // count as blank.
    let read = |line: &str, cuts: &[usize], skip: &[usize]| {
        let l = lex(&format!("{prefix}{line}\n"));
        let mut code: Vec<char> = l.code.replace('\'', " ").chars().collect();
        for (at, n) in cuts.iter().zip(skip).rev() {
            code.drain(prefix.len() + at..prefix.len() + at + n);
        }
        let end = l.lines.last().copied();
        (code, end, l.pragmas.len(), l.malformed, l.unsure.is_some())
    };
    let differs = |names: &[(usize, usize)], value: &str| {
        let (mut new, mut done) = (String::new(), 0);
        let (mut old_cuts, mut new_cuts) = (Vec::new(), Vec::new());
        for &(from, to) in names {
            new.push_str(&line[done..from]);
            old_cuts.push(line[..from].chars().count());
            new_cuts.push(new.chars().count());
            new.push_str(value);
            done = to;
        }
        new.push_str(&line[done..]);
        let sizes: Vec<usize> = names.iter().map(|(from, to)| to - from).collect();
        let was = read(line, &old_cuts, &sizes);
        let now = read(&new, &new_cuts, &vec![value.len(); names.len()]);
        let hash_first = new.strip_prefix(' ').unwrap_or(&new).starts_with('#')
            && line[..names[0].0].trim().is_empty();
        was != now || (hash_first && was.1 != Some(start))
    };
    let names = cpp_names(line);
    for (k, &(from, to)) in names.iter().enumerate() {
        // `--foo-bar|` takes two names away to be an operator.
        let word = line[from..].find(char::is_whitespace);
        let word = word.map_or(line.len(), |n| from + n);
        let chain = names[k..].iter().take_while(|n| n.0 < word).count();
        if differs(&names[k..=k], ")")
            || differs(&names[k..=k], "\"s\"")
            || differs(&names[k..=k], "")
            || (chain > 1 && differs(&names[k..k + chain], ""))
        {
            let name = &line[from..to];
            return Some(format!("reads differently if {name:?} is a CPP macro"));
        }
    }
    None
}

/// The names in a line that cpp replaces if they are macros, as byte ranges:
/// those outside its quotes. A `'` or `"` opens a quote up to the next one or the
/// end of the line, so `go'` opens one too. A backslash hides a quote after it.
fn cpp_names(line: &str) -> Vec<(usize, usize)> {
    let b = line.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out = Vec::new();
    let mut quote = None;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let from = i;
        i += 1;
        if c == b'\\' {
            if b.get(i).is_some_and(|c| b"\\'\"".contains(c)) {
                i += 1;
            }
        } else if c == b'\'' || c == b'"' {
            if quote.is_none() {
                quote = Some(c);
            } else if quote == Some(c) {
                quote = None;
            }
        } else if word(c) && !c.is_ascii_digit() {
            while i < b.len() && word(b[i]) {
                i += 1;
            }
            if quote.is_none() && i - from > 1 {
                out.push((from, i));
            }
        }
    }
    out
}

/// A word (letters, digits, `_`) that cpp, GHC, cabal or a build defines as a macro:
/// - cpp: `__LINE__`, `__STDC_VERSION__`, `__has_include`, `_STDC_PREDEF_H`, ...
/// - GHC: `__GLASGOW_HASKELL__`, `__SSE2__`, `linux_HOST_OS`, ...
/// - cabal: `VERSION_base`, `MIN_VERSION_base`, `CURRENT_PACKAGE_KEY`, ...
/// - a build, by custom: `PROFILING`.
///
/// Not every one there is: `name_unsure` looks at the names that aren't here.
fn is_macro(w: &str) -> bool {
    let w = w.trim_start_matches(|c: char| c.is_ascii_digit());
    let starts = [
        "_Pragma",
        "_STDC_",
        "__has_",
        "__is_",
        "VERSION_",
        "MIN_VERSION_",
        "TOOL_VERSION_",
        "MIN_TOOL_VERSION_",
        "CURRENT_PACKAGE_",
        "CURRENT_COMPONENT_",
    ];
    let ends = ["_HOST_OS", "_HOST_ARCH", "_BUILD_OS", "_BUILD_ARCH"];
    let capitals = |r: &str| {
        r.contains(|c: char| c.is_ascii_uppercase())
            && !r.contains(|c: char| c.is_ascii_lowercase())
    };
    w == "PROFILING"
        || starts.iter().any(|s| w.starts_with(s))
        || ends.iter().any(|s| w.ends_with(s))
        || w.strip_prefix("__").is_some_and(capitals)
}

/// Pragma name (upper-cased) and its argument text.
fn pragma_parts(p: &str) -> (String, &str) {
    let name: String = p
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (name.to_uppercase(), p[name.len()..].trim())
}

/// Extensions named by the file's LANGUAGE pragmas (as written, minus "No").
fn extensions(l: &Lexed) -> Vec<String> {
    l.pragmas
        .iter()
        .map(|p| pragma_parts(p))
        .filter(|(n, _)| n == "LANGUAGE")
        .flat_map(|(_, args)| {
            args.split(',')
                .map(|e| e.trim().to_string())
                .filter(|e| !e.is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Possible CPP directive lines, from the RAW source: CPP runs before GHC
/// lexes, so a directive inside a `{- -}` comment or a string gap still runs.
/// Any line whose first non-blank char is `#` (except a `#-}` pragma closer),
/// whitespace-normalised.
fn cpp_lines(raw: &str) -> Vec<String> {
    raw.split(['\n', '\r'])
        .map(str::trim_start)
        .filter(|ln| ln.starts_with('#') && !ln.starts_with("#-}"))
        .map(norm)
        .collect()
}

/// Import declarations: (module, whole declaration normalised).
fn imports(l: &Lexed) -> Vec<(String, String)> {
    // Every `import` keyword, wherever it is: after `;` or `{`, or in an
    // indented or explicit-brace module body, not just at column 0. It's a
    // reserved word, so outside comments and strings it always starts an
    // import (or a `foreign import`, refused separately). A declaration runs
    // to `;`, `}`, or a line indented no deeper than the keyword (layout).
    // Tabs count as one column here and as more for GHC, so this can stop
    // early or run on into the next declaration. Both only make the text fail
    // to match, and the next `import` is still looked at: the scan goes on from
    // the keyword, not from the end of the declaration.
    const KEYWORD: [char; 6] = ['i', 'm', 'p', 'o', 'r', 't'];
    let b: Vec<char> = l.code.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 6 <= b.len() {
        let is_kw = b[i..i + 6] == KEYWORD
            && (i == 0 || !(is_ident(b[i - 1]) || b[i - 1] == '.'))
            && b.get(i + 6).is_none_or(|&c| !is_ident(c));
        if !is_kw {
            i += 1;
            continue;
        }
        let col = i - b[..i].iter().rposition(|&c| c == '\n').map_or(0, |n| n + 1);
        let mut j = i;
        while j < b.len() && b[j] != ';' && b[j] != '}' {
            if b[j] == '\n' {
                // Next non-blank line: a continuation only if indented deeper.
                let mut k = j + 1;
                let mut ind = 0;
                loop {
                    match b.get(k) {
                        Some(' ') | Some('\t') => ind += 1,
                        Some('\n') => ind = 0,
                        _ => break,
                    }
                    k += 1;
                }
                if k >= b.len() || ind <= col {
                    break;
                }
            }
            j += 1;
        }
        let decl = norm(&b[i..j].iter().collect::<String>());
        let module = decl
            .split(|c: char| c.is_whitespace() || c == '(')
            .filter(|w| !w.is_empty())
            .skip(1)
            .find(|w| *w != "qualified" && *w != "safe")
            .unwrap_or("")
            .to_string();
        out.push((module, decl));
        i += 6;
    }
    out
}

/// Module name as a list of segments starts with `prefix`'s segments.
fn has_prefix(module: &str, prefix: &str) -> bool {
    module == prefix || module.starts_with(&format!("{prefix}."))
}

/// Counted identifiers: COUNTED ones and any containing "unsafe" (any case).
fn counted(code: &str) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    let b: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < b.len() {
        if is_ident(b[i]) || b[i] == '#' || b[i] == '.' {
            let s = i;
            while i < b.len() && (is_ident(b[i]) || b[i] == '#' || b[i] == '.') {
                i += 1;
            }
            let w: String = b[s..i].iter().collect();
            // Qualified names count by their last segment. After a segment that
            // is no module name the dot is an operator (`unsafeF.g`), so that
            // segment is a name of its own.
            let segs: Vec<&str> = w.split('.').collect();
            for (k, seg) in segs.iter().enumerate() {
                if k + 1 < segs.len() && seg.starts_with(|c: char| c.is_ascii_uppercase()) {
                    continue;
                }
                // `contains`: a number or `x#` can be glued to the name.
                if seg.to_lowercase().contains("unsafe") || COUNTED.iter().any(|c| seg.contains(c))
                {
                    *m.entry(seg.to_string()).or_insert(0) += 1;
                }
            }
        } else {
            i += 1;
        }
    }
    m
}

/// Has a `foreign` declaration (`foreign import` / `foreign export`).
fn has_foreign(code: &str) -> bool {
    let words: Vec<&str> = code
        .split(|c: char| !(is_ident(c) || c == '#'))
        .filter(|w| !w.is_empty())
        .collect();
    words
        .windows(2)
        .any(|w| w[0] == "foreign" && (w[1] == "import" || w[1] == "export"))
}

/// Checks one candidate file against its baseline counterpart.
/// `local` = modules defined by the package itself.
pub fn check_file(
    base: &str,
    cand: &str,
    local: &BTreeSet<String>,
    base_imports: &BTreeSet<String>,
    base_decls: &BTreeSet<String>,
) -> Vec<String> {
    let (lb, lc) = (lex(base), lex(cand));
    let mut errs = Vec::new();
    if lc.malformed {
        errs.push("unterminated or malformed string, comment or pragma".into());
    }
    // The same text as the baseline can hide nothing new. Anything else has to
    // be text that this policy and GHC split the same way.
    if cand != base {
        errs.extend(lc.unsure.clone());
        errs.extend(cpp_unsure(cand, &lc));
        if cand.contains(|c: char| c.is_ascii_control() && !"\n\r\t\x0b\x0c".contains(c)) {
            errs.push("control character".into());
        }
    }
    // cpp and GHC may see line breaks Rust's lines() doesn't: refuse them.
    if cand.contains(['\x0b', '\x0c']) || cand.replace("\r\n", "").contains('\r') {
        errs.push("lone CR, vertical tab or form feed".into());
    }

    // Pragmas.
    let base_exts: BTreeSet<String> = extensions(&lb).into_iter().collect();
    let mut base_other: Vec<String> = lb
        .pragmas
        .iter()
        .filter(|p| {
            let (n, _) = pragma_parts(p);
            n != "LANGUAGE" && !SAFE_PRAGMAS.contains(&n.as_str())
        })
        .cloned()
        .collect();
    for p in &lc.pragmas {
        let (name, _) = pragma_parts(p);
        if name == "LANGUAGE" || SAFE_PRAGMAS.contains(&name.as_str()) {
            continue;
        }
        match base_other.iter().position(|q| q == p) {
            Some(k) => {
                base_other.remove(k);
            }
            None => errs.push(format!("pragma {{-# {p} #-}} is not in the baseline file")),
        }
    }
    for e in extensions(&lc) {
        let bare = e.strip_prefix("No").unwrap_or(&e);
        let is = |list: &[&str]| list.iter().any(|b| b.eq_ignore_ascii_case(bare));
        if is(BANNED_EXTENSIONS) {
            errs.push(format!("extension {e} is not allowed"));
        } else if is(BASELINE_ONLY_EXTENSIONS) {
            if !base_exts.contains(&e) {
                errs.push(format!(
                    "extension {e} is only allowed where the baseline file has it"
                ));
            }
        } else if !SAFE_EXTENSIONS.contains(&e.as_str()) && !base_exts.contains(&e) {
            errs.push(format!(
                "extension {e} is not on the safe list or in the baseline file"
            ));
        }
    }

    // CPP directives.
    let mut base_cpp = cpp_lines(base);
    for d in cpp_lines(cand) {
        match base_cpp.iter().position(|q| *q == d) {
            Some(k) => {
                base_cpp.remove(k);
            }
            None => errs.push(format!("CPP directive {d:?} is not in the baseline file")),
        }
    }

    // Imports.
    let same_file: BTreeSet<String> = imports(&lb).into_iter().map(|(_, d)| d).collect();
    for (m, decl) in imports(&lc) {
        if !m.starts_with(|c: char| c.is_ascii_uppercase()) {
            errs.push(format!("import not understood: {decl:?}"));
        } else if BANNED_MODULES.iter().any(|b| has_prefix(&m, b)) {
            if !same_file.contains(&decl) {
                errs.push(format!(
                    "import of {m} is only allowed as an exact copy of this baseline file's: {decl:?}"
                ));
            }
        } else if local.contains(&m) || SAFE_MODULES.contains(&m.as_str()) {
        } else if SENSITIVE_PREFIXES.iter().any(|p| has_prefix(&m, p))
            || m.ends_with(".Internal")
            || m.ends_with(".Unsafe")
            || m.contains(".Internal.")
        {
            if !base_decls.contains(&decl) {
                errs.push(format!(
                    "import of {m} must match a baseline import exactly: {decl:?}"
                ));
            }
        } else if !base_imports.contains(&m) {
            errs.push(format!(
                "import of {m}: not imported by the baseline, not package-local, not on the safe list"
            ));
        }
    }

    // Tokens.
    if has_foreign(&lc.code) {
        errs.push("foreign declaration".into());
    }
    let (cb, cc) = (counted(&lb.code), counted(&lc.code));
    for (k, n) in &cc {
        let was = cb.get(k).copied().unwrap_or(0);
        if *n > was {
            errs.push(format!("{k}: {n} uses > baseline {was}"));
        }
    }
    errs
}

fn walk(root: &Path) -> Result<BTreeMap<PathBuf, PathBuf>, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))? {
            let e = e.map_err(|e| e.to_string())?;
            let p = e.path();
            let ft = e.file_type().map_err(|e| e.to_string())?;
            let rel = p.strip_prefix(root).unwrap_or(&p).to_path_buf();
            if ft.is_dir() {
                stack.push(p);
            } else {
                out.insert(rel, p);
            }
        }
    }
    Ok(out)
}

fn module_name(rel_to_src: &Path) -> Option<String> {
    let s = rel_to_src.to_str()?.strip_suffix(".hs")?;
    Some(s.replace('/', "."))
}

/// Checks a candidate tree against the baseline tree. `srcs` are the source
/// directories (relative), the only parts that may change; each is a module
/// root.
pub fn check(base: &Path, cand: &Path, srcs: &[String]) -> Result<(), Vec<String>> {
    let fb = walk(base).map_err(|e| vec![e])?;
    let fc = walk(cand).map_err(|e| vec![e])?;
    let mut errs = Vec::new();
    let src_of = |r: &Path| srcs.iter().find(|s| r.starts_with(s.as_str())).cloned();
    let in_src = |r: &Path| src_of(r).is_some();
    let src = srcs.join(", ");
    for (rel, p) in &fc {
        if p.is_symlink() {
            errs.push(format!("{}: symlink", rel.display()));
        } else if !fb.contains_key(rel) {
            errs.push(format!(
                "{}: new file (the file set is frozen)",
                rel.display()
            ));
        } else if !in_src(rel) && std::fs::read(p).ok() != std::fs::read(&fb[rel]).ok() {
            errs.push(format!("{}: only {src}/ may change", rel.display()));
        }
    }
    for rel in fb.keys().filter(|r| !fc.contains_key(*r)) {
        errs.push(format!(
            "{}: deleted (the file set is frozen)",
            rel.display()
        ));
    }
    // Baseline import facts, package-wide.
    let read = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
    let mut local = BTreeSet::new();
    let mut base_imports = BTreeSet::new();
    let mut base_decls = BTreeSet::new();
    for (rel, p) in fb.iter().filter(|(r, _)| in_src(r)) {
        if let Some(m) = src_of(rel)
            .and_then(|s| rel.strip_prefix(&s).ok().map(Path::to_path_buf))
            .and_then(|r| module_name(&r))
        {
            local.insert(m);
        }
        for (m, d) in imports(&lex(&read(p))) {
            base_imports.insert(m);
            base_decls.insert(d);
        }
    }
    for (rel, p) in fc.iter().filter(|(r, _)| in_src(r) && fb.contains_key(*r)) {
        if p.extension().is_none_or(|x| x != "hs") {
            if std::fs::read(p).ok() != std::fs::read(&fb[rel]).ok() {
                errs.push(format!("{}: only .hs files may change", rel.display()));
            }
            continue;
        }
        let Ok(c) = std::fs::read_to_string(p) else {
            errs.push(format!("{}: not UTF-8", rel.display()));
            continue;
        };
        errs.extend(
            check_file(&read(&fb[rel]), &c, &local, &base_imports, &base_decls)
                .into_iter()
                .map(|e| format!("{}: {e}", rel.display())),
        );
    }
    errs.sort();
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"{-# LANGUAGE BangPatterns #-}
{-# LANGUAGE CPP #-}
{-# OPTIONS_GHC -Wno-orphans #-}
module M (f) where

import Data.Primitive.ByteArray (ByteArray)
import qualified Data.Map.Strict as Map
import Cardano.Ledger.Binary.Other (g)

#if MIN_VERSION_base(4,18,0)
x = 1
#endif

f :: Int -> Int
f !x = unsafeDeserialize x -- unsafe in a comment
{-# INLINE f #-}
"#;

    fn errs(cand: &str) -> Vec<String> {
        let base_lex = lex(BASE);
        let ims = imports(&base_lex);
        let local: BTreeSet<String> = ["M".into(), "Cardano.Ledger.Binary.Other".into()].into();
        check_file(
            BASE,
            cand,
            &local,
            &ims.iter().map(|(m, _)| m.clone()).collect(),
            &ims.iter().map(|(_, d)| d.clone()).collect(),
        )
    }

    fn with(extra_head: &str, extra_tail: &str) -> String {
        format!("{extra_head}{BASE}{extra_tail}")
    }

    #[test]
    fn baseline_passes_itself() {
        assert!(errs(BASE).is_empty(), "{:?}", errs(BASE));
    }

    #[test]
    fn pragma_spellings_issue_51() {
        // Lower-case, condensed and odd-spacing spellings of banned pragmas.
        for p in [
            "{-# options_ghc -F -pgmF ./pp.sh #-}\n",
            "{-#OPTIONS_GHC -F -pgmF ./pp.sh #-}\n",
            "{-#ANN module (\"x\" :: String) #-}\n",
            "{-# ann module () #-}\n",
            "{-#  OPTIONS  -cpp #-}\n",
            "{-# INCLUDE \"x.h\" #-}\n",
            "{-# RULES \"r\" forall x. f x = x #-}\n",
        ] {
            assert!(!errs(&with(p, "")).is_empty(), "{p}");
        }
        // The baseline's own OPTIONS_GHC, re-spaced, is still fine.
        let respaced = BASE.replace(
            "{-# OPTIONS_GHC -Wno-orphans #-}",
            "{-#OPTIONS_GHC   -Wno-orphans #-}",
        );
        assert!(errs(&respaced).is_empty(), "{:?}", errs(&respaced));
    }

    #[test]
    fn extension_rules() {
        for (p, bad) in [
            ("{-# LANGUAGE MagicHash, UnboxedTuples #-}\n", true),
            ("{-# language MagicHash #-}\n", true),
            ("{-# LANGUAGE TemplateHaskell #-}\n", true),
            ("{-# LANGUAGE ForeignFunctionInterface #-}\n", true),
            ("{-# LANGUAGE PackageImports #-}\n", true),
            ("{-# LANGUAGE Arrows #-}\n", true), // not listed, not in baseline
            ("{-# LANGUAGE ScopedTypeVariables, LambdaCase #-}\n", false),
        ] {
            assert_eq!(
                !errs(&with(p, "")).is_empty(),
                bad,
                "{p}: {:?}",
                errs(&with(p, ""))
            );
        }
    }

    #[test]
    fn cpp_lines_must_be_in_baseline() {
        assert!(!errs(&with("", "#include \"/etc/passwd\"\n")).is_empty());
        assert!(!errs(&with("", "# include \"x\"\n")).is_empty());
        assert!(!errs(&with("", "#define X 1\n")).is_empty());
        // Hidden from the Haskell lexer, not from CPP.
        assert!(!errs(&with("", "{-\n#include \"/etc/passwd\"\n-}\n")).is_empty());
        assert!(!errs(&with("", "s = \"a\\\n#include \"x\"\n\\b\"\n")).is_empty());
        assert!(!errs(&with("", "  #include \"x\"\n")).is_empty());
        assert!(!errs(&with("", "x = 1\r#include \"x\"\n")).is_empty());
        assert!(!errs(&with("", "x = 1\x0c\n")).is_empty());
        assert!(errs(&BASE.replace('\n', "\r\n")).is_empty());
        // A pragma closer on its own line is not a directive.
        assert!(errs(&with("", "{-# INLINE g\n  #-}\n")).is_empty());
    }

    #[test]
    fn import_rules() {
        for (imp, bad) in [
            ("import GHC.Exts\n", true),
            ("import GHC.Exts (Int (I#))\n", true),
            ("import qualified GHC.Prim as P\n", true),
            ("import System.IO.Unsafe (unsafePerformIO)\n", true),
            ("import Codec.CBOR.Magic (grabWord8)\n", true),
            ("import Data.ByteString.Internal (toForeignPtr)\n", true),
            ("import Foreign.Ptr (Ptr)\n", true),
            ("import Data.Primitive.Ptr (readOffPtr)\n", true),
            // Unrestricted form of a baseline import that was restricted.
            ("import Data.Primitive.ByteArray\n", true),
            ("import Data.Text (Text)\n", true), // not in baseline
            ("import Data.Primitive.ByteArray (ByteArray)\n", false),
            ("import qualified Data.Map.Strict as M2\n", false),
            ("import Data.Bits (shiftL, (.|.))\n", false),
            ("import Cardano.Ledger.Binary.Other\n", false),
        ] {
            let src = BASE.replacen("\nf ::", &format!("\n{imp}\nf ::"), 1);
            // Imports must come before decls in real code; here we only lex.
            assert_eq!(!errs(&src).is_empty(), bad, "{imp}: {:?}", errs(&src));
        }
    }

    #[test]
    fn banned_but_in_the_same_baseline_file() {
        let base = "{-# LANGUAGE UnboxedTuples #-}\nmodule M where\nimport GHC.Base (Type)\nimport Debug.Trace (trace)\n";
        let none = BTreeSet::new();
        let ck = |cand: &str| check_file(base, cand, &none, &none, &none);
        assert!(ck(base).is_empty(), "{:?}", ck(base));
        // Wider import list, or the extension's partner: refused.
        assert!(!ck(&base.replace("GHC.Base (Type)", "GHC.Base")).is_empty());
        assert!(!ck(&base.replace("(trace)", "(trace, traceIO)")).is_empty());
        assert!(!ck(&base.replace("UnboxedTuples", "UnboxedTuples, MagicHash")).is_empty());
        // Another file (no such baseline lines): refused.
        let other = check_file("module N where\n", base, &none, &none, &none);
        assert_eq!(other.len(), 3, "{other:?}");
    }

    #[test]
    fn imports_anywhere() {
        // Semicolons, explicit braces, an indented body, a split declaration.
        for src in [
            "module M where\nimport Data.List; import GHC.Exts\n",
            "module M where { import Data.List ; import GHC.Exts }\n",
            "module M where\n  import Data.List\n  import GHC.Exts\n",
            "module M where\nimport\n  GHC.Exts\n",
            "module M where\n    import Data.List\n\timport GHC.Exts\n",
        ] {
            let ms: Vec<String> = imports(&lex(src)).into_iter().map(|(m, _)| m).collect();
            assert!(ms.contains(&"GHC.Exts".to_string()), "{src:?}: {ms:?}");
            assert!(
                !errs(&with("", &src.replace("module M where", ""))).is_empty(),
                "{src:?}"
            );
        }
        // Not keywords: identifiers containing it, qualified names.
        assert!(imports(&lex("x = importer + M.import' + reimport\n")).is_empty());
        // A tab-indented continuation is cut short: the bare import can't
        // match the baseline's restricted one.
        let base = "module M where\n    import GHC.Base (Type)\n";
        let none = BTreeSet::new();
        let cand = "module M where\n    import GHC.Base\n\t(Type)\n";
        assert!(!check_file(base, cand, &none, &none, &none).is_empty());
    }

    #[test]
    fn tokens() {
        assert!(!errs(&with("", "g = unsafePerformIO x\n")).is_empty());
        assert!(!errs(&with("", "g = UNSAFEcoerce x\n")).is_empty());
        assert!(!errs(&with("", "g = runRW# x\n")).is_empty());
        // One more use of an identifier the baseline already uses once.
        assert!(!errs(&with("", "g = unsafeDeserialize y\n")).is_empty());
        assert!(!errs(&with("", "foreign import ccall \"getpid\" p :: Int\n")).is_empty());
        // In comments and strings it's fine.
        assert!(errs(&with("", "-- unsafePerformIO\ng = \"unsafePerformIO\"\n{- runRW# {- nested -} foreign import -}\n")).is_empty());
    }

    #[test]
    fn string_gaps_and_escapes_dont_desync() {
        // GHC ends each string at the last quote; code after it is code.
        for src in [
            "s = \"a\\   \\\"\nimport GHC.Exts\n",
            "s = \"a\\\n   \\\"\nimport GHC.Exts\n",
            "s = \"\\^\\\"\nimport GHC.Exts\n",
            "s = \"\\\\\"\nimport GHC.Exts\n",
            "c = '\\''\nimport GHC.Exts\n",
            "c = '\\^\\'\nimport GHC.Exts\n",
        ] {
            let l = lex(src);
            assert!(!l.malformed, "{src:?}");
            let ms: Vec<String> = imports(&l).into_iter().map(|(m, _)| m).collect();
            assert_eq!(ms, ["GHC.Exts"], "{src:?}");
        }
        for bad in [
            "s = \"abc\n",
            "{- open\n",
            "{-# OPTIONS_GHC\n",
            "s = \"a\\  x\"\n",
            "s = \"a\nb\"\n",
            "c = '\n'\n",
        ] {
            assert!(lex(bad).malformed, "{bad:?}");
            assert!(!errs(&with("", bad)).is_empty(), "{bad:?}");
        }
    }

    #[test]
    fn lexer() {
        let l = lex("a --> b -- c\nx = 'a' : y' : '\\n' : z''\n{- {-# not a pragma #-} -}\ns = \"{-# ANN #-}\"\n");
        assert!(l.pragmas.is_empty(), "{:?}", l.pragmas);
        assert!(l.code.contains("a --> b"));
        assert!(!l.code.contains(" c"));
        assert!(l.code.contains("y'"));
        assert_eq!(l.code.lines().count(), 4);
    }

    /// Text that this lexer and GHC could split differently, most of it with an
    /// import or a pragma where one of them sees a comment or a string.
    #[test]
    fn text_ghc_may_read_differently_is_refused() {
        let imp = "import System.IO.Unsafe";
        let ann = "{-# ANN y (unsafePerformIO z) #-}";
        for (src, why) in [
            // A non-ASCII symbol makes the dashes an operator.
            (
                format!("import Data.List hiding ((--→)); {imp}\n"),
                "right after --",
            ),
            (
                format!("import Data.List hiding ((→--)); {imp}\n"),
                "non-ASCII character '→'",
            ),
            (format!("y = () --→ 1; {ann}\n"), "right after --"),
            (format!("y = () →-- 1; {ann}\n"), "non-ASCII character '→'"),
            (format!("y = () ×-- 1; {ann}\n"), "next to another symbol"),
            (format!("y = () --× 1; {ann}\n"), "next to another symbol"),
            // Letters, spaces and a byte order mark in code.
            ("é = 1\n".into(), "non-ASCII character 'é'"),
            ("xé' = 1\n".into(), "non-ASCII character 'é'"),
            ("x =\u{a0}1\n".into(), "non-ASCII character"),
            ("\u{feff}x = 1\n".into(), "non-ASCII character"),
            // `x#` and `(#` are tokens with MagicHash and UnboxedTuples, which
            // makes these dashes a comment and the {- in it text.
            (format!("a = x#-- {{-\n{imp} -- -}}\n"), "next to another"),
            (format!("a = (#-- {{-\n1, 2 #)\n{imp} -- -}}\n"), "next to"),
            // '"' is a character here: a number has no primes.
            (
                format!("a = f 1'\"'; {imp} --\"\n"),
                "' right after a number",
            ),
            (
                format!("a = f 0x1f'\"'; {imp} --\"\n"),
                "' right after a num",
            ),
            (format!("a = f #'\"'; {imp} --\"\n"), "' right after #"),
            // A pragma that doesn't end where it seems to.
            (
                format!("{{-# DEPRECATED a \"x #-}} -- \" #-}}; {imp}\n"),
                "literal in a pragma",
            ),
            (
                format!("{{-# INLINE a -- #-}} {{-\n #-}}\n{imp} -- -}}\n"),
                "in a pragma",
            ),
            (
                format!("{{-# LANGUAGE BangPatterns {{- #-}} \" -}}; {imp} --\"\n"),
                "in a pragma",
            ),
            (format!("{{-# ınline -}}; {imp} -- #-}}\n"), "in a pragma"),
            (format!("{{-# ſcc -}}; {imp} -- #-}}\n"), "in a pragma"),
            (format!("{{-#-}}; {imp} -- #-}}\n"), "in a pragma"),
            ("{-# INLINE a#-}\n".into(), "no space before #-}"),
            ("x = 1 -- \x01\n".into(), "control character"),
            ("x = 1 -- \0\n".into(), "control character"),
        ] {
            let e = errs(&with("", &src));
            assert!(e.iter().any(|e| e.contains(why)), "{src:?}: {e:?}");
        }
    }

    /// Where the policy can tell what GHC does, it reads on the same way.
    #[test]
    fn code_after_a_literal_is_seen() {
        for src in [
            "a = f 'a''\"'; import System.IO.Unsafe --\"\n",
            "a = f x' '\"'; import System.IO.Unsafe --\"\n",
            "a = f ''T '\"'; import System.IO.Unsafe --\"\n",
            "a = f '\\'''\"'; import System.IO.Unsafe --\"\n",
        ] {
            let l = lex(src);
            assert!(l.unsure.is_none() && !l.malformed, "{src:?}: {l:?}");
            assert!(l.code.contains("import System.IO.Unsafe"), "{src:?}");
        }
        // Longer than any escape needs to be: not followed to its end.
        assert!(lex("a = '\\x0000000000041''\"'\n").unsure.is_some());
    }

    #[test]
    fn non_ascii_outside_code_is_fine() {
        for src in [
            "-- → --→ é\n",
            "--- →\n",
            "{- --→ {- → -} é -}\n",
            "s = \"→ --→ é\"\n",
            "c = '→'\n",
            "c = ['é', '→']\n",
            // cardano-ledger's own operators.
            "x = a × b ⭒ (×) c\n",
        ] {
            assert!(
                errs(&with("", src)).is_empty(),
                "{:?}",
                errs(&with("", src))
            );
        }
    }

    /// These refusals are for changed files: a baseline may hold such text.
    #[test]
    fn an_unchanged_file_is_not_refused_for_its_characters() {
        let none = BTreeSet::new();
        let base = "module M where\né = 1\n";
        assert!(check_file(base, base, &none, &none, &none).is_empty());
        let cand = "module M where\né = 2\n";
        let e = check_file(base, cand, &none, &none, &none);
        assert_eq!(e, ["line 2: non-ASCII character 'é' in code"]);
    }

    /// GHC lexes what cpp makes of the file. BASE has CPP on.
    #[test]
    fn text_cpp_may_rewrite_is_refused() {
        let (open, close) = ("#if MIN_VERSION_base(4,18,0)", "#endif");
        let moved = BASE.replace(&format!("{open}\nx = 1\n{close}\n"), "");
        assert_ne!(moved, BASE);
        assert!(errs(&moved).is_empty(), "{:?}", errs(&moved));
        let imp = "import System.IO.Unsafe";
        for (tail, why) in [
            // The baseline's directives, moved: {- is only there if the
            // condition holds.
            (
                format!("{open}\n{{-\n{close}\n{imp} {{- -}} -- -}}\n"),
                "directive inside",
            ),
            (format!("{{- a\n{open}\n-}}\n{close}\n"), "directive inside"),
            (
                format!("s = \"a\\\n{open}\n  \\b\"\n{close}\n"),
                "backslash at the end",
            ),
            // cpp joins lines at a backslash, and drops /* */.
            (format!("a = 1 -- \\\n {{-\n{imp} -- -}}\n"), "backslash at"),
            (
                format!("a = 1 -- \\  \n {{-\n{imp} -- -}}\n"),
                "backslash at",
            ),
            (
                format!("a = 1 -- /*\n{{-\n*/\n{imp} -- -}}\n"),
                "/* in a CPP",
            ),
            ("im/**/port System.IO.Unsafe\n".into(), "/* in a CPP"),
            ("%:if 0\n".into(), "%: at the start"),
            // Arguments are moved and repeated.
            (
                "a = MIN_VERSION_base({-, 1, -})\n".into(),
                "macro outside a directive",
            ),
            // A name with a prime here, a number and a character after cpp.
            (
                format!("a = f __LINE__'\"'; {imp} --\"\n"),
                "macro outside a directive",
            ),
        ] {
            let e = errs(&format!("{moved}{tail}"));
            assert!(e.iter().any(|e| e.contains(why)), "{tail:?}: {e:?}");
        }
        // Names that cpp, GHC or cabal define, wherever they are.
        for name in [
            "__GLASGOW_HASKELL__",
            "__FILE__",
            "__STDC_VERSION__",
            "__SSE2__",
            "_STDC_PREDEF_H",
            "PROFILING",
            "linux_HOST_OS",
            "x86_64_BUILD_ARCH",
            "VERSION_base",
            "TOOL_VERSION_ghc",
            "CURRENT_PACKAGE_KEY",
            "1__LINE__",
        ] {
            for tail in [format!("a = {name}\n"), format!("-- \"{name}\"\n")] {
                let e = errs(&format!("{moved}{tail}"));
                let n = moved.lines().count() + 1;
                let why = format!("line {n}: CPP macro outside a directive");
                assert!(e.contains(&why), "{tail:?}: {e:?}");
            }
        }
        // On no list: refused where the line would read differently if cpp
        // replaced the name with a number, a string or nothing.
        for (tail, name) in [
            // A prime that could open a character instead.
            (format!("a = f go'\"'; {imp} --\"\n"), "go"),
            (format!("a = go' '\"'; {imp} --\"\n"), "go"),
            (format!("a = go'\\\"'; {imp} --\"\n"), "go"),
            // Nothing in the name's place joins what is around it.
            (format!("a = b -foo- c\n{imp}\n"), "foo"),
            (format!("a = b |foo-- {{-\n{imp} -- -}}\n"), "foo"),
            (format!("a = b --foo| c; {imp}\n"), "foo"),
            (format!("a = b --foo-bar| c; {imp}\n"), "foo"),
            (format!("{{- {{foo-\n{imp} -}}\n"), "foo"),
            (format!("{{- -foo}} {imp} -}}\n"), "foo"),
            (format!("{{-foo# ANN y ({imp}) #-}}\n"), "foo"),
            (format!("foo#! {{-\n{imp} -- -}}\n"), "foo"),
            ("{-# INLINE b -foo- #-}\n".into(), "foo"),
            // cpp is outside its quotes here: the first ' is a quote to it.
            (format!("a = f' (b '\"' \"\\nfoo\"); {imp} --\"\n"), "nfoo"),
        ] {
            let e = errs(&format!("{moved}{tail}"));
            let n = moved.lines().count() + 1;
            let why = format!("line {n}: reads differently if {name:?} is a CPP macro");
            assert!(e.contains(&why), "{tail:?}: {e:?}");
        }
        for tail in [
            "x' = go' y' (z'' 1) + foldl' f' [a', b'] x'.y'\n",
            "go' c = c == 'a' || c == '\\n' || x' 'a' c'\n",
            "a = \"it's \\nfoo\" ++ show go' ++ \"\\tbar\"\n",
            "type T' = P '[Foo, 'Bar] 'Baz\n",
            "a = b-c-1 + -foo + (n - k) {- well-known-name's {foo} -}\n",
            "a = R {foo = b-c} -- foo-bar--baz 'x'\n",
        ] {
            let e = errs(&format!("{moved}{tail}"));
            assert!(e.is_empty(), "{tail:?}: {e:?}");
        }
        let e = errs(&format!("{moved}a = b{}\n", " ".repeat(300)));
        let why = "over 300 bytes long in a CPP file";
        assert!(e.iter().any(|x| x.ends_with(why)), "{e:?}");
        // Not macros: other names with underscores.
        for name in [
            "_x",
            "__x__",
            "x__LINE__",
            "LINE__",
            "aVERSION_b",
            "HOST_OS",
        ] {
            let e = errs(&format!("{moved}a = {name}\n"));
            assert!(e.is_empty(), "{name}: {e:?}");
        }
        // Fine without CPP.
        let none = BTreeSet::new();
        let cand = "module M where\ns = \"→\\\n  \\→\" -- /*\n";
        let e = check_file("module M where\n", cand, &none, &none, &none);
        assert!(e.is_empty(), "{e:?}");
        // A directive the baseline has, but that defines or opens something.
        // With the error for the unchanged file, and the one a change adds.
        let open = "unterminated or malformed string, comment or pragma";
        let other = "line 3: CPP directive other than a conditional";
        for (d, unchanged, changed) in [
            ("#define F(x) x", None, other),
            ("#define F 1", None, other),
            ("#undef F", None, other),
            ("#include \"x.h\"", None, other),
            (
                "#endif {-",
                Some(open),
                "line 3: CPP directive with an open comment, string or pragma",
            ),
        ] {
            let base = format!("{{-# LANGUAGE CPP #-}}\nmodule M where\n{d}\n");
            let ck = |cand: &str| check_file(&base, cand, &none, &none, &none);
            let mut want = Vec::from_iter(unchanged);
            assert_eq!(ck(&base), want, "{d}");
            want.push(changed);
            assert_eq!(ck(&format!("{base}x = F\n")), want, "{d}");
        }
    }

    /// GHC reads an OPTIONS pragma as plain text, so `--` starts no comment in it.
    #[test]
    fn dashes_in_an_options_pragma_are_fine() {
        assert_eq!(lex("{-# OPTIONS_GHC -Wall --x #-}\n").unsure, None);
        let why = Some("line 1: {-, -} or -- in a pragma".to_string());
        assert_eq!(lex("{-# INLINE x --x #-}\n").unsure, why);
        // Still one of the baseline's own.
        let none = BTreeSet::new();
        let base = "{-# OPTIONS_GHC -Wall --x #-}\nmodule M where\n";
        let ck = |cand: &str| check_file(base, cand, &none, &none, &none);
        assert!(ck(&format!("{base}x = 1\n")).is_empty());
        assert!(!ck(&format!("{}x = 1\n", base.replace("--x", "--y"))).is_empty());
    }

    /// Only LANGUAGE and OPTIONS pragmas turn CPP on, whatever others mention.
    #[test]
    fn a_pragma_that_only_mentions_cpp_does_not_turn_it_on() {
        let none = BTreeSet::new();
        for (pragma, on) in [
            ("{-# INLINE cppPrices #-}", false),
            ("{-# COMPLETE CPP #-}", false),
            ("{-# LANGUAGE CPP #-}", true),
            ("{-# OPTIONS_GHC -cpp #-}", true),
        ] {
            let base = format!("{pragma}\nmodule M where\n");
            let e = check_file(&base, &format!("{base}x = 1 -- /*\n"), &none, &none, &none);
            let want: &[&str] = if on {
                &["line 3: /* in a CPP file"]
            } else {
                &[]
            };
            assert_eq!(e, want, "{pragma}");
        }
    }

    #[test]
    fn names_next_to_a_dot_or_a_number_are_counted() {
        for (src, name) in [
            ("g = (unsafePerformIO.f) x\n", "unsafePerformIO"),
            ("g = (f.unsafePerformIO.f) x\n", "unsafePerformIO"),
            ("g = f x#runRW# k\n", "x#runRW#"),
            ("g = f 1runRW# k\n", "1runRW#"),
        ] {
            let e = errs(&with("", src));
            assert_eq!(e, [format!("{name}: 1 uses > baseline 0")], "{src}");
        }
        // A module's name is still not a use.
        let c = counted("a = Data.ByteString.Unsafe.length b\n");
        assert!(c.is_empty(), "{c:?}");
    }

    /// The same column to GHC, not to a lexer that counts a tab as one.
    #[test]
    fn an_import_after_a_tab_indented_one_is_seen() {
        let src = "module M where\n\timport Data.List\n        import System.IO.Unsafe\n";
        let ms: Vec<String> = imports(&lex(src)).into_iter().map(|(m, _)| m).collect();
        assert_eq!(ms, ["Data.List", "System.IO.Unsafe"]);
        let none = BTreeSet::new();
        assert!(!check_file("module M where\n", src, &none, &none, &none).is_empty());
    }

    /// [haskell] src from the real challenge.toml.
    fn ledger_srcs() -> Vec<String> {
        let ch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges/ledger-cbor");
        crate::challenge::Spec::load(&ch)
            .unwrap()
            .haskell
            .unwrap()
            .src
    }

    #[test]
    fn ledger_packages_txt_matches_challenge_toml() {
        let ch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges/ledger-cbor");
        let Ok(txt) = std::fs::read_to_string(ch.join("packages.txt")) else {
            return;
        };
        let from_txt: Vec<String> = txt
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .map(|l| format!("{}/src", l.split_whitespace().next().unwrap()))
            .collect();
        assert_eq!(from_txt, ledger_srcs());
    }

    #[test]
    fn real_baseline_is_clean() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges/ledger-cbor/baseline");
        if dir.is_dir() {
            assert_eq!(check(&dir, &dir, &ledger_srcs()), Ok(()));
        }
    }

    /// The record is a legal submission, and every file of the baseline can be
    /// edited: none holds text that a changed file is refused for.
    #[test]
    fn real_record_is_clean_and_every_baseline_file_editable() {
        let ch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges/ledger-cbor");
        if !ch.is_dir() {
            return;
        }
        let base = ch.join("baseline");
        assert_eq!(check(&base, &ch.join("candidate"), &ledger_srcs()), Ok(()));
        for (rel, p) in walk(&base).unwrap() {
            let src = std::fs::read_to_string(&p).unwrap();
            let l = lex(&src);
            assert_eq!(l.unsure, None, "{}", rel.display());
            assert_eq!(cpp_unsure(&src, &l), None, "{}", rel.display());
        }
    }

    /// The real ledger-cbor tree: broken variants are clean (they must reach
    /// the verifier), and issue #51's exploits on a real file are refused.
    #[test]
    fn real_variants_and_exploits() {
        let ch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges/ledger-cbor");
        if !ch.is_dir() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("cb-hs-{}", std::process::id()));
        let fresh = |overlay: Option<&Path>| {
            let _ = std::fs::remove_dir_all(&tmp);
            std::fs::create_dir_all(&tmp).unwrap();
            for from in std::iter::once(ch.join("baseline")).chain(overlay.map(Path::to_path_buf)) {
                assert!(std::process::Command::new("cp")
                    .arg("-R")
                    .arg(from.join("."))
                    .arg(&tmp)
                    .status()
                    .unwrap()
                    .success());
            }
        };
        for v in std::fs::read_dir(ch.join("preflight/broken"))
            .unwrap()
            .flatten()
        {
            fresh(Some(&v.path()));
            assert_eq!(
                check(&ch.join("baseline"), &tmp, &ledger_srcs()),
                Ok(()),
                "{:?}",
                v.path()
            );
        }
        let file = tmp.join("cardano-ledger-binary/src/Cardano/Ledger/Binary/Decoding/Sized.hs");
        for (head, body) in [
            ("{-# options_ghc -F -pgmF ./pp.sh #-}\n", ""),
            ("{-#ANN module () #-}\n", ""),
            (
                "{-# options_ghc -cpp #-}\n",
                "\n# include \"/etc/passwd\"\n",
            ),
            (
                "{-# language MagicHash, UnboxedTuples #-}\n",
                "\nimport GHC.Exts\nimport GHC.ST\n",
            ),
        ] {
            fresh(None);
            let src = std::fs::read_to_string(&file).unwrap();
            let src = src.replacen("\nimport ", &format!("{body}\nimport "), 1);
            std::fs::write(&file, format!("{head}{src}")).unwrap();
            assert!(
                check(&ch.join("baseline"), &tmp, &ledger_srcs()).is_err(),
                "{head}{body}"
            );
        }
        // Outside src/, and new files.
        fresh(None);
        std::fs::write(tmp.join("cardano-ledger-core/x.cabal"), "x").unwrap();
        std::fs::write(
            tmp.join("cardano-ledger-binary/src/New.hs"),
            "module New where\n",
        )
        .unwrap();
        assert_eq!(
            check(&ch.join("baseline"), &tmp, &ledger_srcs())
                .unwrap_err()
                .len(),
            2
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
