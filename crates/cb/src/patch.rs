//! Patch-mode submissions: one `.patch` file with a header, notes and a diff.
//!
//! The file is `Key: value` header lines, one blank line, free notes, then the
//! diff from the first `diff --git ` line. Header text is untrusted input.

// Later tasks (diff parser, applier, gate) call into this module.
#![allow(dead_code)]

use serde_json::json;

/// Header value length limit, in characters.
const MAX_VALUE: usize = 200;
/// `Summary` length limit, in characters.
const MAX_SUMMARY: usize = 120;
/// How much of an unknown key to quote back in an error, in characters.
const MAX_QUOTED: usize = 40;
const DIFF_START: &str = "diff --git ";

#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    pub challenge: String,
    pub builds_on: String,
    pub summary: String,
    pub model: Option<String>,
    pub harness: Option<String>,
}

impl Header {
    pub fn json(&self) -> serde_json::Value {
        json!({
            "challenge": self.challenge,
            "builds_on": self.builds_on,
            "summary": self.summary,
            "model": self.model,
            "harness": self.harness,
        })
    }

    /// The header lines followed by the blank line that ends the header.
    pub fn render(&self) -> String {
        let mut out = format!(
            "Challenge: {}\nBuilds-on: {}\n",
            self.challenge, self.builds_on
        );
        if let Some(m) = &self.model {
            out += &format!("Model: {m}\n");
        }
        if let Some(h) = &self.harness {
            out += &format!("Harness: {h}\n");
        }
        out + &format!("Summary: {}\n\n", self.summary)
    }
}

/// True if `s` matches `[a-z0-9][a-z0-9-]{2,62}`.
pub fn is_id(s: &str) -> bool {
    let b = s.as_bytes();
    (3..=63).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// True if `id` starts with the lower-cased login followed by '-'.
pub fn id_belongs_to(id: &str, login: &str) -> bool {
    id.strip_prefix(login.to_lowercase().as_str())
        .is_some_and(|rest| rest.starts_with('-'))
}

/// Byte offset of the first line that starts with `diff --git `.
fn diff_offset(text: &str) -> Option<usize> {
    if text.starts_with(DIFF_START) {
        return Some(0);
    }
    text.find(&format!("\n{DIFF_START}")).map(|i| i + 1)
}

/// First `MAX_QUOTED` characters of untrusted text, for error messages.
fn quote(s: &str) -> String {
    s.chars().take(MAX_QUOTED).collect()
}

/// Splits a patch file into header, notes and the diff text (from the first "diff --git " line).
pub fn split(text: &str) -> Result<(Header, String, &str), Vec<String>> {
    let mut errors = Vec::new();
    let diff_at = diff_offset(text);
    if diff_at.is_none() {
        errors.push(format!(
            "no `{}` line: the file holds no diff",
            DIFF_START.trim_end()
        ));
    }
    let before = &text[..diff_at.unwrap_or(text.len())];

    // Header lines run up to the first blank line; the notes follow it.
    let mut seen: Vec<&str> = Vec::new();
    let mut fields: Vec<(&str, String)> = Vec::new();
    let mut notes = None;
    let mut offset = 0;
    for line in before.split_inclusive('\n') {
        offset += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        if line.trim().is_empty() {
            notes = Some(before[offset..].to_string());
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            errors.push(format!(
                "header line `{}` is not `Key: value`; the header ends with a blank line",
                quote(line)
            ));
            continue;
        };
        let key = match key {
            "Challenge" | "Builds-on" | "Summary" | "Model" | "Harness" => key,
            _ => {
                errors.push(format!("unknown header key `{}`", quote(key)));
                continue;
            }
        };
        if seen.contains(&key) {
            errors.push(format!("`{key}` given twice"));
            continue;
        }
        seen.push(key);
        let value = value.trim();
        let max = if key == "Summary" {
            MAX_SUMMARY
        } else {
            MAX_VALUE
        };
        let len = value.chars().count();
        if len == 0 || len > max {
            errors.push(format!("`{key}` must be 1-{max} characters, got {len}"));
        } else if value.chars().any(char::is_control) {
            errors.push(format!("`{key}` contains a control character"));
        } else if key == "Builds-on" && value != "baseline" && !is_id(value) {
            errors.push("`Builds-on` must be `baseline` or a submission id".to_string());
        } else {
            fields.push((key, value.to_string()));
        }
    }
    if notes.is_none() {
        errors.push("the header must end with a blank line before the notes and diff".into());
    }

    let get = |key: &str| {
        fields
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
    };
    for key in ["Challenge", "Summary"] {
        if !seen.contains(&key) {
            errors.push(format!("missing `{key}`"));
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let header = Header {
        challenge: get("Challenge").unwrap_or_default(),
        builds_on: get("Builds-on").unwrap_or_else(|| "baseline".into()),
        summary: get("Summary").unwrap_or_default(),
        model: get("Model"),
        harness: get("Harness"),
    };
    Ok((
        header,
        notes.unwrap_or_default(),
        &text[diff_at.unwrap_or(text.len())..],
    ))
}

/// The only file mode a patch may name.
const MODE: &str = "100644";
const NO_NEWLINE: &str = "\\ No newline at end of file";
/// Git extended headers and binary markers a patch may not use.
const REFUSED: [(&str, &str); 10] = [
    ("old mode ", "a mode change"),
    ("new mode ", "a mode change"),
    ("rename from ", "a rename"),
    ("rename to ", "a rename"),
    ("copy from ", "a copy"),
    ("copy to ", "a copy"),
    ("similarity index ", "a rename or copy"),
    ("dissimilarity index ", "a rename or copy"),
    ("GIT binary patch", "a binary patch"),
    ("Binary files ", "a binary patch"),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Add,
    Modify,
    Delete,
}

/// One hunk. Each line is its marker (' ', '+' or '-') and its bytes, which
/// keep the line ending unless a `\ No newline at end of file` stripped the `\n`.
#[derive(Debug)]
pub struct Hunk {
    pub old_start: usize,
    pub lines: Vec<(char, Vec<u8>)>,
}

#[derive(Debug)]
pub struct FileChange {
    pub path: String,
    pub kind: Kind,
    pub hunks: Vec<Hunk>,
}

#[derive(Debug)]
pub struct Patch {
    pub header: Header,
    pub notes: String,
    pub files: Vec<FileChange>,
}

/// Parses a whole patch file. Every problem found is reported, not just the first.
pub fn parse(bytes: &[u8]) -> Result<Patch, Vec<String>> {
    let line_of = |at: usize| bytes[..at].iter().filter(|b| **b == b'\n').count() + 1;
    let mut errors = Vec::new();
    if let Some(at) = bytes.iter().position(|b| *b == 0) {
        errors.push(format!(
            "line {}: the file contains a NUL byte",
            line_of(at)
        ));
    }
    match std::str::from_utf8(bytes) {
        Err(e) => errors.push(format!(
            "line {}: the file is not UTF-8",
            line_of(e.valid_up_to())
        )),
        Ok(_) if !errors.is_empty() => {}
        Ok(text) => {
            let head = split(text).map_err(|e| errors.extend(e)).ok();
            let files = match diff_offset(text) {
                Some(at) => parse_diff(&text[at..], line_of(at), &mut errors),
                None => Vec::new(),
            };
            if let (Some((header, notes, _)), true) = (head, errors.is_empty()) {
                return Ok(Patch {
                    header,
                    notes,
                    files,
                });
            }
        }
    }
    Err(errors)
}

/// Rule checks against a challenge: header names `slug`; every path is inside `editable`.
pub fn check(p: &Patch, slug: &str, editable: &[String]) -> Vec<String> {
    let mut errors = Vec::new();
    if p.header.challenge != slug {
        errors.push(format!(
            "`Challenge: {}` does not name this challenge, `{slug}`",
            quote(&p.header.challenge)
        ));
    }
    let roots: Vec<&str> = editable.iter().map(String::as_str).collect();
    for f in &p.files {
        if !crate::paths::within(&[f.path.as_str()], &roots) {
            errors.push(format!(
                "`{}` is outside the editable paths ({})",
                f.path,
                roots.join(", ")
            ));
        }
    }
    errors
}

/// Lines of the diff, with their 1-based line numbers in the whole file.
struct Cursor<'a> {
    lines: Vec<&'a str>,
    i: usize,
    first: usize,
}

impl<'a> Cursor<'a> {
    fn lineno(&self) -> usize {
        self.first + self.i
    }

    fn peek(&self) -> Option<&'a str> {
        self.lines.get(self.i).copied()
    }

    /// Takes the next line without its `\n`; fails at the end of the input
    /// and on a last line that has no `\n`.
    fn take(&mut self, wanted: &str) -> Result<(usize, &'a str), (usize, String)> {
        let n = self.lineno();
        let raw = self
            .peek()
            .ok_or_else(|| (n, format!("the diff ends where {wanted} was expected")))?;
        let line = raw
            .strip_suffix('\n')
            .ok_or_else(|| (n, "the file must end with a newline".to_string()))?;
        self.i += 1;
        Ok((n, line))
    }
}

/// Parses the diff (from its first `diff --git ` line, which is line `first`
/// of the file) into file changes, pushing every problem onto `errors`.
fn parse_diff(diff: &str, first: usize, errors: &mut Vec<String>) -> Vec<FileChange> {
    let mut c = Cursor {
        lines: diff.split_inclusive('\n').collect(),
        i: 0,
        first,
    };
    let mut files: Vec<FileChange> = Vec::new();
    while c.peek().is_some() {
        let start = c.lineno();
        match section(&mut c) {
            Ok(f) if files.iter().any(|g| g.path == f.path) => {
                errors.push(format!("line {start}: `{}` is listed twice", f.path));
            }
            Ok(f) => files.push(f),
            Err(e) => {
                errors.push(e);
                // Resynchronise at the next section: no hunk line starts with `diff --git `.
                c.i += 1;
                while c.peek().is_some_and(|l| !l.starts_with(DIFF_START)) {
                    c.i += 1;
                }
            }
        }
    }
    files
}

/// The path of a `diff --git a/<p> b/<p>` line (given without `diff --git `).
fn git_path(rest: &str) -> Result<String, String> {
    if rest.starts_with('"') {
        return Err(format!("quoted path `{}` is not allowed", quote(rest)));
    }
    let n = rest.len().saturating_sub(5) / 2;
    let a = rest.get(2..2 + n);
    let same = rest.len() == 2 * n + 5
        && rest.starts_with("a/")
        && rest.get(2 + n..5 + n) == Some(" b/")
        && a.is_some()
        && a == rest.get(5 + n..);
    match a {
        Some(p) if same && crate::paths::is_canonical(p) => Ok(p.to_string()),
        Some(p) if same => Err(format!(
            "path `{}` is not canonical (relative, `[A-Za-z0-9._-/]`, no `.` or `..`)",
            quote(p)
        )),
        _ => Err(format!(
            "expected `diff --git a/<path> b/<path>` with the same path twice, got `{}`",
            quote(rest)
        )),
    }
}

/// True if `s` is a non-empty run of ASCII hex digits.
fn is_hex(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A decimal number of ASCII digits only.
fn number(s: &str) -> Option<usize> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// `<start>[,<count>]`; the count defaults to 1.
fn range(s: &str) -> Option<(usize, usize)> {
    match s.split_once(',') {
        Some((start, count)) => Some((number(start)?, number(count)?)),
        None => Some((number(s)?, 1)),
    }
}

/// `@@ -<s>[,<n>] +<s>[,<n>] @@…` as (old start, old count, new start, new count).
fn hunk_header(line: &str) -> Option<(usize, usize, usize, usize)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, rest) = rest.split_once(" @@")?;
    if !(rest.is_empty() || rest.starts_with(' ')) {
        return None;
    }
    let ((os, oc), (ns, nc)) = (range(old)?, range(new)?);
    Some((os, oc, ns, nc))
}

/// One `diff --git` section: header lines, then one or more hunks.
fn section(c: &mut Cursor) -> Result<FileChange, String> {
    let (n, line) = c
        .take("`diff --git`")
        .map_err(|(n, e)| format!("line {n}: {e}"))?;
    let Some(rest) = line.strip_prefix(DIFF_START) else {
        return Err(format!(
            "line {n}: expected a `diff --git` line, got `{}`",
            quote(line)
        ));
    };
    let path = git_path(rest).map_err(|e| format!("line {n}: {e}"))?;
    let fail = |(n, e): (usize, String)| format!("line {n}: `{}`: {e}", quote(&path));

    // Extended headers, in git's order: file mode, then index.
    let mut kind = Kind::Modify;
    let mut stage = 0;
    let minus = loop {
        let (n, line) = c.take("a `--- ` line").map_err(fail)?;
        if let Some(m) = line.strip_prefix("--- ") {
            break m;
        }
        let mode = [
            ("new file mode ", Kind::Add),
            ("deleted file mode ", Kind::Delete),
        ]
        .into_iter()
        .find_map(|(prefix, k)| line.strip_prefix(prefix).map(|m| (m, k)));
        if let (Some((m, k)), 0) = (mode, stage) {
            if m != MODE {
                return Err(fail((
                    n,
                    format!("mode `{}` is not allowed, only {MODE}", quote(m)),
                )));
            }
            (kind, stage) = (k, 1);
            continue;
        }
        if let (Some(ix), 0 | 1) = (line.strip_prefix("index "), stage) {
            let (hashes, m) = ix.split_once(' ').unwrap_or((ix, MODE));
            if m != MODE {
                return Err(fail((
                    n,
                    format!("mode `{}` is not allowed, only {MODE}", quote(m)),
                )));
            }
            if !hashes
                .split_once("..")
                .is_some_and(|(a, b)| is_hex(a) && is_hex(b))
            {
                return Err(fail((n, format!("malformed index line `{}`", quote(line)))));
            }
            stage = 2;
            continue;
        }
        if let Some((_, what)) = REFUSED.iter().find(|(p, _)| line.starts_with(p)) {
            return Err(fail((n, format!("{what} is not allowed"))));
        }
        return Err(fail((
            n,
            format!("unexpected header line `{}`", quote(line)),
        )));
    };
    let n = c.lineno() - 1;
    let a = format!("a/{path}");
    let want_minus = if kind == Kind::Add { "/dev/null" } else { &a };
    if minus != want_minus {
        return Err(fail((n, format!("expected `--- {want_minus}`"))));
    }
    let (n, line) = c.take("a `+++ ` line").map_err(fail)?;
    let b = format!("b/{path}");
    let want_plus = if kind == Kind::Delete {
        "/dev/null"
    } else {
        &b
    };
    if line.strip_prefix("+++ ") != Some(want_plus) {
        return Err(fail((n, format!("expected `+++ {want_plus}`"))));
    }

    let mut hunks: Vec<Hunk> = Vec::new();
    // Old-side (start, end) of the previous hunk, and whether it ended without a newline.
    let mut prev: Option<(usize, usize)> = None;
    let mut ended = false;
    while c.peek().is_some_and(|l| l.starts_with("@@ ")) {
        let (n, line) = c.take("a hunk").map_err(fail)?;
        let bad = |e: &str| fail((n, e.to_string()));
        if ended {
            return Err(bad("a hunk follows one that ends at the end of the file"));
        }
        let (os, oc, ns, nc) = hunk_header(line).ok_or_else(|| bad("malformed hunk header"))?;
        if (oc, nc) == (0, 0) || (oc > 0 && os == 0) || (nc > 0 && ns == 0) {
            return Err(bad("hunk header has an impossible range"));
        }
        let whole = match kind {
            Kind::Add => (os, oc, ns) == (0, 0, 1),
            Kind::Delete => (os, ns, nc) == (1, 0, 0),
            Kind::Modify => true,
        };
        if !whole || (kind != Kind::Modify && !hunks.is_empty()) {
            return Err(bad(
                "an added or deleted file takes one hunk covering the whole file",
            ));
        }
        let begin = if oc == 0 { os.checked_add(1) } else { Some(os) };
        let end = begin
            .and_then(|b| b.checked_add(oc))
            .ok_or_else(|| bad("hunk range overflows"))?;
        if let Some((ps, pend)) = prev {
            if os <= ps || begin.unwrap_or(0) < pend {
                return Err(bad("hunks are out of ascending order or overlap"));
            }
        }
        prev = Some((os, end));

        // Body: exactly `oc` old-side and `nc` new-side lines.
        let (mut old, mut new) = (oc, nc);
        let (mut old_closed, mut new_closed) = (false, false);
        let mut lines: Vec<(char, Vec<u8>)> = Vec::new();
        while old > 0 || new > 0 {
            let (n, line) = c
                .take("a hunk line (the hunk is shorter than its header says)")
                .map_err(fail)?;
            let marker = line.bytes().next();
            let open_old = old > 0 && !old_closed;
            let open_new = new > 0 && !new_closed;
            match marker {
                Some(b' ') if open_old && open_new => (old, new) = (old - 1, new - 1),
                Some(b'-') if open_old => old -= 1,
                Some(b'+') if open_new => new -= 1,
                _ => {
                    return Err(fail((
                        n,
                        format!(
                            "line `{}` does not fit the hunk header's line counts",
                            quote(line)
                        ),
                    )))
                }
            }
            let marker = char::from(marker.unwrap_or(b' '));
            lines.push((marker, format!("{}\n", &line[1..]).into_bytes()));
            if c.peek().is_some_and(|l| l.starts_with('\\')) {
                let (n, l) = c.take(NO_NEWLINE).map_err(fail)?;
                if l != NO_NEWLINE {
                    return Err(fail((n, format!("unexpected line `{}`", quote(l)))));
                }
                if let Some((_, bytes)) = lines.last_mut() {
                    bytes.pop();
                }
                old_closed |= marker != '+';
                new_closed |= marker != '-';
                ended = true;
            }
        }
        hunks.push(Hunk {
            old_start: os,
            lines,
        });
    }
    if hunks.is_empty() {
        return Err(fail((
            c.lineno(),
            "no hunks: a file section needs at least one `@@` hunk".into(),
        )));
    }
    Ok(FileChange { path, kind, hunks })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = "Challenge: toy\nBuilds-on: baseline\nModel: m1\nSummary: lower the answer\n\nnotes here\n\ndiff --git a/answer b/answer\n--- a/answer\n+++ b/answer\n@@ -1 +1 @@\n-50\n+40\n";

    #[test]
    fn header_round_trip() {
        let (h, notes, diff) = split(OK).unwrap();
        assert_eq!(h.challenge, "toy");
        assert_eq!(h.builds_on, "baseline");
        assert_eq!(h.model.as_deref(), Some("m1"));
        assert_eq!(h.harness, None);
        assert_eq!(notes.trim(), "notes here");
        assert!(diff.starts_with("diff --git a/answer b/answer\n"));
        assert_eq!(split(&(h.render() + diff)).unwrap().0, h);
    }

    #[test]
    fn header_refusals() {
        let bad = |t: &str| split(t).unwrap_err().join("; ");
        assert!(bad(&OK.replace("Summary: lower the answer\n", "")).contains("Summary"));
        assert!(bad(&OK.replace("Model: m1", "Color: red")).contains("Color"));
        assert!(bad(&OK.replace("Model: m1", "Challenge: other")).contains("twice"));
        assert!(bad(&OK.replace("Builds-on: baseline", "Builds-on: ../x")).contains("Builds-on"));
        assert!(bad(&OK.replace("lower the answer", &"x".repeat(121))).contains("Summary"));
        assert!(bad(&OK.replace("m1", "a\u{7}b")).contains("control"));
        assert!(bad("Challenge: toy\nSummary: s\n\nno diff here\n").contains("diff"));
        assert!(bad(&OK.replace(
            "Summary: lower the answer\n\n",
            "Summary: lower the answer\n"
        ))
        .contains("blank line"));
    }

    #[test]
    fn odd_input_does_not_panic() {
        for t in [
            "",
            "\n",
            "\r\n",
            "diff --git ",
            "é",
            "é:é\n\ndiff --git x",
            "Challenge:\n\ndiff --git ",
            "\u{0}:\u{0}\ndiff --git ",
        ] {
            assert!(split(t).is_err(), "{t:?}");
        }
    }

    #[test]
    fn ids() {
        assert!(is_id("ryun1-unrolled-chains"));
        for bad in ["ab", "-abc", "Abc-x", "a_b-c", "a/b", &"a".repeat(64)] {
            assert!(!is_id(bad), "{bad}");
        }
        assert!(id_belongs_to("ryun1-fast", "Ryun1"));
        assert!(!id_belongs_to("ryun1fast", "ryun1"));
        assert!(!id_belongs_to("other-fast", "ryun1"));
    }

    fn with_diff(d: &str) -> Vec<u8> {
        format!("Challenge: toy\nSummary: s\n\n{d}").into_bytes()
    }
    const MODIFY: &str = "diff --git a/answer b/answer\nindex 1..2 100644\n--- a/answer\n+++ b/answer\n@@ -1 +1 @@\n-50\n+40\n";
    const ADD: &str = "diff --git a/src/new.ak b/src/new.ak\nnew file mode 100644\n--- /dev/null\n+++ b/src/new.ak\n@@ -0,0 +1,2 @@\n+a\n+b\n";
    const DEL: &str = "diff --git a/src/old.ak b/src/old.ak\ndeleted file mode 100644\n--- a/src/old.ak\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";

    #[test]
    fn parses_add_modify_delete() {
        let p = parse(&with_diff(&format!("{MODIFY}{ADD}{DEL}"))).unwrap();
        let kinds: Vec<_> = p.files.iter().map(|f| (f.path.as_str(), f.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("answer", Kind::Modify),
                ("src/new.ak", Kind::Add),
                ("src/old.ak", Kind::Delete)
            ]
        );
        assert!(check(&p, "toy", &["answer".into(), "src/".into()]).is_empty());
    }

    #[test]
    fn hostile_diffs_are_refused() {
        let cases: &[(&str, String)] = &[
            ("rename", "diff --git a/answer b/answer2\nsimilarity index 100%\nrename from answer\nrename to answer2\n".into()),
            ("mode change", "diff --git a/answer b/answer\nold mode 100644\nnew mode 100755\n".into()),
            ("exec add", MODIFY.replace("index 1..2 100644", "new file mode 100755")),
            ("symlink", "diff --git a/l b/l\nnew file mode 120000\n--- /dev/null\n+++ b/l\n@@ -0,0 +1 @@\n+../verifier/run\n\\ No newline at end of file\n".into()),
            ("binary", "diff --git a/answer b/answer\nGIT binary patch\nliteral 1\nIc${NkU\n".into()),
            ("dotdot", MODIFY.replace("answer", "../answer")),
            ("absolute", MODIFY.replace("a/answer", "a//etc/passwd").replace("b/answer", "b//etc/passwd")),
            ("quoted", MODIFY.replace("a/answer b/answer", "\"a/ans\\twer\" \"b/ans\\twer\"")),
            ("paths differ", MODIFY.replace("+++ b/answer", "+++ b/other")),
            ("twice", format!("{MODIFY}{MODIFY}")),
            ("count mismatch", MODIFY.replace("@@ -1 +1 @@", "@@ -1,3 +1 @@")),
            ("no hunks", "diff --git a/answer b/answer\nindex 1..2 100644\n".into()),
        ];
        for (name, d) in cases {
            assert!(parse(&with_diff(d)).is_err(), "{name} was accepted");
        }
    }

    #[test]
    fn check_enforces_slug_and_editable() {
        let p = parse(&with_diff(MODIFY)).unwrap();
        assert!(check(&p, "other", &["answer".into()])
            .iter()
            .any(|e| e.contains("Challenge")));
        assert!(check(&p, "toy", &["src/".into()])
            .iter()
            .any(|e| e.contains("answer")));
    }

    #[test] // Review Focus 4
    fn long_lines_parse_and_bad_bytes_are_refused() {
        let hex = "ab".repeat(16_384);
        let d = format!("diff --git a/program.flat.hex b/program.flat.hex\n--- a/program.flat.hex\n+++ b/program.flat.hex\n@@ -1 +1 @@\n-00\n+{hex}\n");
        assert_eq!(
            parse(&with_diff(&d)).unwrap().files[0].hunks[0].lines[1]
                .1
                .len(),
            32_769
        );
        let mut nul = with_diff(MODIFY);
        nul.push(0);
        assert!(parse(&nul).unwrap_err().join(" ").contains("NUL"));
        let mut bad = with_diff(MODIFY);
        bad.extend([0xff, 0xfe]);
        assert!(parse(&bad).unwrap_err().join(" ").contains("UTF-8"));
    }

    /// `git diff --cached` output: CRLF content, `\ No newline`, two hunks, add and delete.
    const REAL: &str = "diff --git a/crlf b/crlf\nindex 9d91271..1525a06 100644\n--- a/crlf\n+++ b/crlf\n@@ -1,2 +1,2 @@\n x\r\n-y\n\\ No newline at end of file\n+z\r\ndiff --git a/f b/f\nindex 27df8b9..f7fb2c6 100644\n--- a/f\n+++ b/f\n@@ -1,5 +1,5 @@\n a\n-b\n+B\n c\n d\n e\n@@ -8,4 +8,4 @@ g\n h\n i\n j\n-k\n+K\ndiff --git a/new b/new\nnew file mode 100644\nindex 0000000..5fe505c\n--- /dev/null\n+++ b/new\n@@ -0,0 +1,2 @@\n+n1\n+n2\n\\ No newline at end of file\ndiff --git a/old b/old\ndeleted file mode 100644\nindex 286c5f5..0000000\n--- a/old\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n";

    #[test]
    fn real_git_diff_keeps_line_bytes() {
        let p = parse(&with_diff(REAL)).unwrap();
        let line = |f: usize, h: usize| -> Vec<(char, &[u8])> {
            p.files[f].hunks[h]
                .lines
                .iter()
                .map(|(c, b)| (*c, b.as_slice()))
                .collect()
        };
        assert_eq!(
            line(0, 0),
            [(' ', &b"x\r\n"[..]), ('-', b"y"), ('+', b"z\r\n")]
        );
        assert_eq!(p.files[1].hunks.len(), 2);
        assert_eq!(p.files[1].hunks[1].old_start, 8);
        assert_eq!(line(2, 0), [('+', &b"n1\n"[..]), ('+', b"n2")]);
        assert_eq!(p.files[3].kind, Kind::Delete);
    }

    #[test]
    fn refusals_name_the_path_and_line() {
        let err = |d: &str| parse(&with_diff(d)).unwrap_err().join("; ");
        // The diff starts on line 4 of the file.
        let e = err(&MODIFY.replace("index 1..2 100644", "index 1..2 100755"));
        assert!(
            e.contains("line 5") && e.contains("answer") && e.contains("100755"),
            "{e}"
        );
        let e = err(&format!("{MODIFY}{MODIFY}"));
        assert!(e.contains("line 11") && e.contains("twice"), "{e}");
        let e = err(&MODIFY.replace("@@ -1 +1 @@", "@@ -1,3 +1 @@"));
        assert!(e.contains("answer") && e.contains("shorter"), "{e}");
        let e = err("diff --git a/answer b/answer\nGIT binary patch\nliteral 1\n");
        assert!(e.contains("line 5") && e.contains("binary"), "{e}");
        // Problems in several sections, and in the header, are all reported.
        let both = format!(
            "{}{}",
            MODIFY.replace("100644", "100755"),
            ADD.replace("--- /dev/null", "--- a/src/new.ak")
        );
        let all = parse(format!("Challenge: toy\nColor: red\nSummary: s\n\n{both}").as_bytes())
            .unwrap_err();
        assert_eq!(all.len(), 3, "{all:?}");
    }

    #[test]
    fn more_malformed_diffs_are_refused() {
        let hunks = "diff --git a/f b/f\n--- a/f\n+++ b/f\n";
        let cases: &[(&str, String)] = &[
            ("out of order", format!("{hunks}@@ -5 +5 @@\n-a\n+b\n@@ -1 +1 @@\n-a\n+b\n")),
            ("overlap", format!("{hunks}@@ -1,2 +1,2 @@\n a\n-a\n+b\n@@ -2 +2 @@\n-a\n+b\n")),
            ("after end of file", format!("{hunks}@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n@@ -5 +5 @@\n-a\n+b\n")),
            ("line after no newline", format!("{hunks}@@ -1,2 +1 @@\n-a\n\\ No newline at end of file\n-b\n+c\n")),
            ("too long", format!("{hunks}@@ -1 +1 @@\n-a\n+b\n+c\n")),
            ("bare line", format!("{hunks}@@ -1,2 +1,2 @@\n a\n\n")),
            ("plus sign", format!("{hunks}@@ -+1 +1 @@\n-a\n+b\n")),
            ("huge", format!("{hunks}@@ -18446744073709551615,0 +1 @@\n+b\n")),
            ("empty hunk", format!("{hunks}@@ -1,0 +1,0 @@\n")),
            ("no final newline", format!("{hunks}@@ -1 +1 @@\n-a\n+b")),
            ("crlf header", MODIFY.replace("+++ b/answer\n", "+++ b/answer\r\n")),
            ("trailing junk", format!("{MODIFY}junk\n")),
            ("context in add", ADD.replace("@@ -0,0 +1,2 @@\n+a", "@@ -1,1 +1,2 @@\n a")),
            ("partial delete", DEL.replace("@@ -1 +0,0 @@\n-x", "@@ -2 +1,0 @@\n-x")),
            ("delete without null", DEL.replace("+++ /dev/null", "+++ b/src/old.ak")),
            ("deleted mode 100755", DEL.replace("100644", "100755")),
            ("index after new mode twice", ADD.replace("new file mode 100644\n", "new file mode 100644\nnew file mode 100644\n")),
            ("copy", "diff --git a/a b/b\ncopy from a\ncopy to b\n".into()),
            ("gitlink", MODIFY.replace("100644", "160000")),
        ];
        for (name, d) in cases {
            assert!(parse(&with_diff(d)).is_err(), "{name} was accepted");
        }
        for d in [
            "@@",
            "diff --git a/",
            "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1",
            "diff --git a/é b/é\n",
        ] {
            assert!(parse(&with_diff(d)).is_err(), "{d:?}");
        }
    }
}
