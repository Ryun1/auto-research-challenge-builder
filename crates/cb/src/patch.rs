//! Patch-mode submissions: one `.patch` file with a header, notes and a diff.
//!
//! The file is `Key: value` header lines, one blank line, free notes, then the
//! diff from the first `diff --git ` line. Header text is untrusted input.

use crate::challenge::Spec;
use serde_json::json;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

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

/// Names that stand for something in `--from` and `Builds-on`, so no submission may take them.
pub fn is_reserved(s: &str) -> bool {
    matches!(s, "baseline" | "record")
}

/// True if `s` matches `[a-z0-9][a-z0-9-]{2,62}`.
pub fn is_id(s: &str) -> bool {
    let b = s.as_bytes();
    !is_reserved(s)
        && (3..=63).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// True for a character that is invisible or reorders text: a control character (category
/// Cc), a bidi or zero-width format character, a line or paragraph separator, or a tag
/// character (U+E0000–U+E007F). Header values may not contain one; text shown from an entry
/// written by other means has them dropped.
pub fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}'
                | '\u{FEFF}'
                | '\u{2028}'
                | '\u{2029}'
                // Tag characters: invisible, and able to carry hidden ASCII text.
                | '\u{E0000}'..='\u{E007F}'
        )
}

/// `s` without the characters `is_invisible` matches.
pub fn strip_invisible(s: &str) -> String {
    s.chars().filter(|c| !is_invisible(*c)).collect()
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

/// First `MAX_QUOTED` characters of untrusted text, for error messages. Each character
/// `is_invisible` matches is shown as `U+XXXX`, never raw (Ruling 16).
fn quote(s: &str) -> String {
    s.chars()
        .take(MAX_QUOTED)
        .map(|c| {
            if is_invisible(c) {
                format!("U+{:04X}", c as u32)
            } else {
                c.to_string()
            }
        })
        .collect()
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
        } else if let Some(c) = value.chars().find(|c| is_invisible(*c)) {
            // The code point, never the character itself.
            errors.push(format!(
                "`{key}` contains an invisible or control character, U+{:04X}",
                c as u32
            ));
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
            if let (Some((header, _, _)), true) = (head, errors.is_empty()) {
                return Ok(Patch { header, files });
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
        if has_dot_git(&f.path) {
            errors.push(format!(
                "`{}` has a `.git` component, which is not allowed",
                f.path
            ));
        }
    }
    errors
}

// ---- applying ----

/// Mode of every file a patch writes.
const FILE_MODE: u32 = 0o644;

/// Copies `base` to `out` (must not exist) and applies `p`. Exact: no fuzz, no offsets.
/// On error `out` is removed.
pub fn apply(p: &Patch, base: &Path, out: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(out).is_ok() {
        return Err(format!("{}: already exists", out.display()));
    }
    let run = || {
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        copy_tree(base, out, "")?;
        p.files.iter().try_for_each(|f| apply_file(f, out))
    };
    run().inspect_err(|_| {
        let _ = std::fs::remove_dir_all(out);
    })
}

/// Copies the directory `from` to the new directory `to`; `rel` names `from`
/// in errors. Only directories and regular files are allowed.
pub(crate) fn copy_tree(from: &Path, to: &Path, rel: &str) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(from).map_err(|e| format!("{}: {e}", from.display()))?;
    if !meta.is_dir() {
        return Err(format!("{}: not a directory", from.display()));
    }
    std::fs::create_dir(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| format!("{}: {e}", from.display()))?;
        let name = entry.file_name();
        let rel = join(rel, &name.to_string_lossy());
        let kind = entry.file_type().map_err(|e| format!("`{rel}`: {e}"))?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &to.join(&name), &rel)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to.join(&name)).map_err(|e| format!("`{rel}`: {e}"))?;
        } else {
            return Err(format!(
                "`{rel}` in the base is a symlink or special file; only regular files are allowed"
            ));
        }
    }
    Ok(())
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// What sits at `name` in `dir`, matching the name byte for byte (so a
/// case-insensitive filesystem cannot stand `A` in for `a`). `None` if absent.
fn entry_kind(dir: &Path, name: &str) -> Result<Option<std::fs::FileType>, String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        if entry.file_name().as_encoded_bytes() == name.as_bytes() {
            return entry
                .file_type()
                .map(Some)
                .map_err(|e| format!("`{name}`: {e}"));
        }
    }
    Ok(None)
}

/// Applies one file change inside `out`. The path is canonical (the parser
/// checks), so it has no `.`, `..` or empty components.
fn apply_file(f: &FileChange, out: &Path) -> Result<(), String> {
    let path = &f.path;
    let comps: Vec<&str> = path.split('/').collect();
    let Some((name, dirs)) = comps.split_last() else {
        return Err(format!("`{path}`: empty path"));
    };
    // Walk (and for an add, create) the parent directories.
    let mut dir = out.to_path_buf();
    let mut rel = String::new();
    for c in dirs {
        rel = join(&rel, c);
        match entry_kind(&dir, c)? {
            Some(k) if k.is_dir() => {}
            Some(_) => {
                return Err(format!(
                    "`{path}`: `{rel}` is not a directory in the base or patched tree"
                ))
            }
            None if f.kind == Kind::Add => {
                // create_dir fails if any entry (whatever its case) is already there.
                std::fs::create_dir(dir.join(c))
                    .map_err(|e| format!("`{path}`: cannot create directory `{rel}`: {e}"))?;
            }
            None => return Err(format!("`{path}` does not exist in the base")),
        }
        dir.push(c);
    }
    let file = dir.join(name);
    let old = match (f.kind, entry_kind(&dir, name)?) {
        (Kind::Add, None) => Vec::new(),
        (Kind::Add, Some(_)) => {
            return Err(format!("`{path}` already exists; an add needs it absent"))
        }
        (_, Some(k)) if k.is_file() => {
            std::fs::read(&file).map_err(|e| format!("`{path}`: {e}"))?
        }
        (_, Some(_)) => return Err(format!("`{path}` is not a regular file in the base")),
        (_, None) => return Err(format!("`{path}` does not exist in the base")),
    };
    let new = patched(&old, &f.hunks).map_err(|e| format!("`{path}`: {e}"))?;
    if f.kind == Kind::Delete {
        if !new.is_empty() {
            return Err(format!("`{path}`: the delete does not remove every line"));
        }
        std::fs::remove_file(&file).map_err(|e| format!("`{path}`: {e}"))?;
        prune(out, &dir);
        return Ok(());
    }
    if f.kind == Kind::Modify {
        std::fs::remove_file(&file).map_err(|e| format!("`{path}`: {e}"))?;
    }
    write_new(&file, &new).map_err(|e| format!("`{path}`: {e}"))
}

/// Creates `file`, which must not exist (a symlink there is not followed), mode 0644.
fn write_new(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut w = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_MODE)
        .open(file)?;
    w.write_all(bytes)?;
    // The umask may have narrowed the mode.
    w.set_permissions(std::fs::Permissions::from_mode(FILE_MODE))
}

/// Removes `dir` and its parents up to (not including) `root` while they are empty.
fn prune(root: &Path, dir: &Path) {
    let mut dir = dir.to_path_buf();
    while dir != root && dir.starts_with(root) && std::fs::remove_dir(&dir).is_ok() {
        dir.pop();
    }
}

/// `old` with the hunks applied. Each hunk's context and removed lines must
/// equal `old`'s lines at its `old_start` byte for byte.
fn patched(old: &[u8], hunks: &[Hunk]) -> Result<Vec<u8>, String> {
    let lines: Vec<&[u8]> = old.split_inclusive(|b| *b == b'\n').collect();
    let mut out = Vec::with_capacity(old.len());
    let mut at = 0; // index of the next unconsumed line of `old`
    for h in hunks {
        let old_count = h.lines.iter().filter(|(m, _)| *m != '+').count();
        // A zero-length old range at `s` inserts after line `s`.
        let start = if old_count == 0 {
            h.old_start
        } else {
            h.old_start.saturating_sub(1)
        };
        if start < at || start > lines.len() {
            return Err(format!(
                "hunk at line {} is outside the file ({} lines)",
                h.old_start,
                lines.len()
            ));
        }
        out.extend(lines[at..start].concat());
        at = start;
        let mut open = true; // the new side has not yet ended without a newline
        for (marker, bytes) in &h.lines {
            if *marker != '+' {
                if lines.get(at) != Some(&bytes.as_slice()) {
                    return Err(format!(
                        "hunk at line {}: line {} does not match the base",
                        h.old_start,
                        at + 1
                    ));
                }
                at += 1;
            }
            if *marker != '-' {
                out.extend(bytes);
                open = bytes.ends_with(b"\n");
            }
        }
        if !open && at != lines.len() {
            return Err(format!(
                "hunk at line {} ends the file without a newline, but the file goes on",
                h.old_start
            ));
        }
    }
    out.extend(lines[at..].concat());
    Ok(out)
}

// ---- tree identity ----

/// Regular files under `dir`, as (path relative to `dir`, size), sorted by path.
/// Errors on a symlink, special file or a name that is not UTF-8.
fn files(dir: &Path) -> Result<Vec<(String, u64)>, String> {
    fn walk(dir: &Path, rel: &str, acc: &mut Vec<(String, u64)>) -> Result<(), String> {
        for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
            let name = entry.file_name();
            let rel = join(rel, &name.to_string_lossy());
            let Some(_) = name.to_str() else {
                return Err(format!("`{rel}`: the name is not UTF-8"));
            };
            let meta =
                std::fs::symlink_metadata(entry.path()).map_err(|e| format!("`{rel}`: {e}"))?;
            if meta.is_dir() {
                walk(&entry.path(), &rel, acc)?;
            } else if meta.is_file() {
                acc.push((rel, meta.len()));
            } else {
                return Err(format!(
                    "`{rel}` is a symlink or special file; only regular files are allowed"
                ));
            }
        }
        Ok(())
    }
    let mut acc = Vec::new();
    walk(dir, "", &mut acc)?;
    acc.sort();
    Ok(acc)
}

/// An empty bare SHA-1 repository under the scratch root, used only as the object database
/// `tree_id` hashes against (nothing is ever written to it). Naming it with `--git-dir` means
/// an enclosing repository, SHA-256 or not, cannot change the ids. Removed when dropped, so no
/// command leaves one behind in `$TMPDIR`.
struct ObjectDb(PathBuf);

impl Drop for ObjectDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn object_db() -> Result<ObjectDb, String> {
    let dir = crate::paths::scratch("objdb");
    let dir = std::path::absolute(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let db = ObjectDb(dir);
    let out = std::process::Command::new("git")
        .args(["init", "--bare", "-q", "--object-format=sha1"])
        .arg(&db.0)
        .current_dir(&db.0)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git init --bare: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(db)
}

/// Runs `git --git-dir <db> args` in `db` with `input` on stdin.
fn git_stdin(db: &Path, args: &[&str], input: &[u8]) -> Result<Vec<u8>, String> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("git")
        .arg("--git-dir")
        .arg(db)
        .args(args)
        .current_dir(db)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("git: no stdin")?;
    // Write from another thread so a full stdout pipe cannot deadlock us.
    let out = std::thread::scope(|s| {
        let writer = s.spawn(move || stdin.write_all(input));
        let out = child.wait_with_output();
        let _ = writer.join();
        out
    })
    .map_err(|e| format!("git: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!(
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Identity of a tree's contents: git blob id of each regular file, then the git blob id of the
/// "<blob> <path>\n" listing sorted by path. Ids are SHA-1 whatever repository encloses `dir`.
/// Errors on a symlink or other non-regular entry.
pub fn tree_id(dir: &Path) -> Result<String, String> {
    let files = files(dir)?;
    let db = object_db()?;
    let db = &db.0;
    if let Some((p, _)) = files.iter().find(|(p, _)| p.contains('\n')) {
        return Err(format!("`{}`: a newline in a file name", p.escape_debug()));
    }
    let blobs = if files.is_empty() {
        String::new()
    } else {
        // Absolute paths: git resolves relative ones from its own directory, not ours.
        let abs = std::path::absolute(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let abs = abs
            .to_str()
            .filter(|a| !a.contains('\n'))
            .ok_or_else(|| format!("{}: not a usable directory name", dir.display()))?;
        let paths: String = files.iter().map(|(p, _)| format!("{abs}/{p}\n")).collect();
        let out = git_stdin(
            db,
            &["hash-object", "--no-filters", "--stdin-paths"],
            paths.as_bytes(),
        )?;
        String::from_utf8_lossy(&out).into_owned()
    };
    let blobs: Vec<&str> = blobs.lines().collect();
    if blobs.len() != files.len() {
        return Err(format!(
            "git hash-object returned {} ids for {} files",
            blobs.len(),
            files.len()
        ));
    }
    let listing: String = blobs
        .iter()
        .zip(&files)
        .map(|(b, (p, _))| format!("{b} {p}\n"))
        .collect();
    let id = git_stdin(db, &["hash-object", "--stdin"], listing.as_bytes())?;
    Ok(String::from_utf8_lossy(&id).trim().to_string())
}

/// Total size of the regular files under `dir`. Errors on a symlink or other non-regular entry.
pub fn tree_bytes(dir: &Path) -> Result<u64, String> {
    Ok(files(dir)?.iter().map(|(_, n)| n).sum())
}

/// parse + check + apply + size and symlink checks, then the Haskell source policy if the
/// challenge has `[haskell]`, for a challenge directory. `out` receives the patched tree; on
/// error it is removed. Every patch becomes a tree through here, so none skips the policy.
pub fn materialise(
    challenge_dir: &Path,
    spec: &Spec,
    bytes: &[u8],
    out: &Path,
) -> Result<Patch, Vec<String>> {
    let Some(sub) = spec.patch_mode() else {
        return Err(vec!["not a patch-mode challenge (no [submissions])".into()]);
    };
    if bytes.len() as u64 > sub.max_patch_bytes {
        return Err(vec![format!(
            "the patch is {} bytes, over max_patch_bytes ({})",
            bytes.len(),
            sub.max_patch_bytes
        )]);
    }
    let p = parse(bytes)?;
    let errors = check(&p, &spec.challenge.slug, &sub.editable);
    if !errors.is_empty() {
        return Err(errors);
    }
    let base: PathBuf = challenge_dir.join(&sub.base);
    apply(&p, &base, out).map_err(|e| vec![e])?;
    let limits = || -> Result<(), String> {
        let size = tree_bytes(out)?;
        if size > sub.max_tree_bytes {
            return Err(format!(
                "the patched tree is {size} bytes, over max_tree_bytes ({})",
                sub.max_tree_bytes
            ));
        }
        if tree_id(out)? == tree_id(&base)? {
            return Err(format!(
                "the patch leaves the tree identical to {}",
                sub.base
            ));
        }
        Ok(())
    };
    // Any error from the check is a refusal. Its text quotes the patch, so it is escaped here:
    // not every caller escapes.
    let policy = || match &spec.haskell {
        Some(hs) => crate::haskellpolicy::check(&base, out, &hs.src).map_err(|errs| {
            errs.iter()
                .map(|e| format!("haskell policy: {}", crate::pipeline::esc(e)))
                .collect::<Vec<_>>()
        }),
        None => Ok(()),
    };
    limits()
        .map_err(|e| vec![e])
        .and_then(|()| policy())
        .map(|()| p)
        .inspect_err(|_| {
            let _ = std::fs::remove_dir_all(out);
        })
}

// ---- writing ----

/// Regular files under a tree (`what` names it in errors), as (path, size) sorted by path.
/// Errors on a symlink, special file, a name that is not UTF-8 or a `.git` component; links
/// are never followed and a `.git` directory is not entered.
pub(crate) fn tree_files(dir: &Path, what: &str) -> Result<Vec<(String, u64)>, String> {
    fn walk(dir: &Path, rel: &str, what: &str, acc: &mut Vec<(String, u64)>) -> Result<(), String> {
        for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
            let name = entry.file_name();
            let rel = join(rel, &name.to_string_lossy());
            let shown = crate::pipeline::esc(&rel);
            if name.to_str().is_none() {
                return Err(format!("`{shown}` in the {what}: the name is not UTF-8"));
            }
            if has_dot_git(&rel) {
                return Err(format!(
                    "`{shown}` in the {what} has a `.git` component, which is not allowed"
                ));
            }
            let meta =
                std::fs::symlink_metadata(entry.path()).map_err(|e| format!("`{shown}`: {e}"))?;
            if meta.is_dir() {
                walk(&entry.path(), &rel, what, acc)?;
            } else if meta.is_file() {
                acc.push((rel, meta.len()));
            } else {
                return Err(format!(
                    "`{shown}` in the {what} is a symlink or special file; only regular files are allowed"
                ));
            }
        }
        Ok(())
    }
    let mut acc = Vec::new();
    walk(dir, "", what, &mut acc)?;
    acc.sort();
    Ok(acc)
}

/// `diff -u` of `old` and `new` labelled `labels`: exit status 1 (they differ) is success.
/// Run without a shell, in the C locale (so `\ No newline at end of file` is not
/// translated), with CI credentials removed from the environment.
fn unified(old: &Path, new: &Path, labels: [&str; 2]) -> Result<String, String> {
    unified_with("diff", old, new, labels)
}

/// [`unified`] with the program to run as a parameter, so tests can name one that is missing.
fn unified_with(
    program: &str,
    old: &Path,
    new: &Path,
    labels: [&str; 2],
) -> Result<String, String> {
    let mut c = std::process::Command::new(program);
    c.args(["-u", "-a", "-L", labels[0], "-L", labels[1], "--"])
        .arg(old)
        .arg(new)
        .env("LC_ALL", "C");
    for (k, _) in std::env::vars_os() {
        if crate::preflight::secret_var(&k.to_string_lossy()) {
            c.env_remove(k);
        }
    }
    let out = c
        .output()
        .map_err(|e| format!("could not run `{program}` (is it installed and on PATH?): {e}"))?;
    match out.status.code() {
        Some(1) => {}
        Some(0) => return Err(format!("diff found no difference for `{}`", labels[1])),
        _ => {
            return Err(format!(
                "diff failed for `{}`: {}",
                labels[1],
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }
    let text = String::from_utf8(out.stdout).map_err(|_| "diff output is not UTF-8".to_string())?;
    let want = format!("--- {}\n+++ {}\n@@ ", labels[0], labels[1]);
    if !text.starts_with(&want) {
        return Err(format!("unexpected diff output for `{}`", labels[1]));
    }
    Ok(text)
}

/// The text of a patch file turning `base` into `work`, restricted to `editable`: the
/// header, the notes, then per changed file (sorted by path) a `diff --git` section made
/// from `diff -u`. The result is checked with [`parse`] before it is returned.
pub fn write(
    header: &Header,
    notes: &str,
    base: &Path,
    work: &Path,
    editable: &[String],
) -> Result<String, String> {
    if notes.split('\n').any(|l| l.starts_with(DIFF_START)) {
        return Err(format!(
            "the notes have a line starting `{}`, which would start the diff",
            DIFF_START.trim_end()
        ));
    }
    let old: std::collections::BTreeMap<String, u64> =
        tree_files(base, "base")?.into_iter().collect();
    let new: std::collections::BTreeMap<String, u64> =
        tree_files(work, "work tree")?.into_iter().collect();
    let all: std::collections::BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    let read = |dir: &Path, p: &str| {
        std::fs::read(dir.join(p)).map_err(|e| format!("`{}`: {e}", crate::pipeline::esc(p)))
    };
    let mut changed: Vec<(&str, Kind)> = Vec::new();
    for p in all {
        let kind = match (old.get(p), new.get(p)) {
            (Some(_), None) => Kind::Delete,
            (None, Some(_)) => Kind::Add,
            (Some(a), Some(b)) if a == b && read(base, p)? == read(work, p)? => continue,
            _ => Kind::Modify,
        };
        changed.push((p, kind));
    }
    if changed.is_empty() {
        return Err(format!(
            "no changes: the work tree is identical to {}",
            base.display()
        ));
    }

    let bad_names: Vec<String> = changed
        .iter()
        .filter(|(p, _)| !crate::paths::is_canonical(p))
        .map(|(p, _)| format!("`{}`", crate::pipeline::esc(p)))
        .collect();
    if !bad_names.is_empty() {
        return Err(format!(
            "these changed files have names a patch cannot carry (only `[A-Za-z0-9._-/]`): {}",
            bad_names.join(", ")
        ));
    }

    let roots: Vec<&str> = editable.iter().map(String::as_str).collect();
    let outside: Vec<String> = changed
        .iter()
        .filter(|(p, _)| !crate::paths::within(&[p], &roots))
        .map(|(p, _)| format!("`{}`", crate::pipeline::esc(p)))
        .collect();
    if !outside.is_empty() {
        return Err(format!(
            "these files differ from {} but are outside the editable paths ({}): {}",
            base.display(),
            roots.join(", "),
            outside.join(", ")
        ));
    }

    let mut errors = Vec::new();
    let mut diff = String::new();
    for (p, kind) in changed {
        let shown = crate::pipeline::esc(p);
        let sides = [(kind != Kind::Add, base), (kind != Kind::Delete, work)];
        let mut bad = false;
        for (_, dir) in sides.iter().filter(|(present, _)| *present) {
            let bytes = read(dir, p)?;
            if bytes.contains(&0) {
                errors.push(format!(
                    "`{shown}` contains a NUL byte; a patch carries text only"
                ));
                bad = true;
            } else if std::str::from_utf8(&bytes).is_err() {
                errors.push(format!("`{shown}` is not UTF-8; a patch carries text only"));
                bad = true;
            } else if kind != Kind::Modify && bytes.is_empty() {
                errors.push(format!(
                    "`{shown}` is an empty file being {}; a patch cannot carry that (diff gives no hunk), so give it content or leave it out",
                    if kind == Kind::Add { "added" } else { "deleted" }
                ));
                bad = true;
            }
        }
        if bad {
            continue;
        }
        let (a, b) = (format!("a/{p}"), format!("b/{p}"));
        let null = Path::new("/dev/null");
        let (old_file, new_file) = (base.join(p), work.join(p));
        let (from, to, mode) = match kind {
            Kind::Add => (null, new_file.as_path(), "new file mode 100644\n"),
            Kind::Delete => (old_file.as_path(), null, "deleted file mode 100644\n"),
            Kind::Modify => (old_file.as_path(), new_file.as_path(), ""),
        };
        let labels = [
            if kind == Kind::Add { "/dev/null" } else { &a },
            if kind == Kind::Delete {
                "/dev/null"
            } else {
                &b
            },
        ];
        match unified(from, to, labels) {
            Ok(d) => diff += &format!("{DIFF_START}{a} {b}\n{mode}{d}"),
            Err(e) => errors.push(e),
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    let notes = notes.trim_end_matches(['\n', '\r']);
    let notes = if notes.trim().is_empty() {
        String::new()
    } else {
        format!("{notes}\n\n")
    };
    let text = format!("{}{notes}{diff}", header.render());
    parse(text.as_bytes()).map_err(|e| format!("the patch would be refused: {}", e.join("; ")))?;
    Ok(text)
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
    let mut seen: HashSet<String> = HashSet::new();
    while c.peek().is_some() {
        let (start, at) = (c.lineno(), c.i);
        match section(&mut c) {
            Ok(f) if !seen.insert(f.path.clone()) => {
                errors.push(format!("line {start}: `{}` is listed twice", f.path));
            }
            Ok(f) => files.push(f),
            Err(e) => {
                errors.push(e);
                // Resynchronise at the next section start after this one's first
                // line. Rewind first: a short hunk may have consumed that start.
                c.i = at + 1;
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
        Some(p) if same && has_dot_git(p) => Err(format!(
            "path `{}` has a `.git` component, which is not allowed",
            quote(p)
        )),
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

/// True if a component of `path` is `.git` in any letter case.
fn has_dot_git(path: &str) -> bool {
    path.split('/').any(|c| c.eq_ignore_ascii_case(".git"))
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
pub(crate) mod tests {
    use super::*;
    use crate::challenge::Spec;
    use crate::paths;
    use std::path::PathBuf;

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

    /// Every character `is_invisible` must cover.
    pub(crate) const INVISIBLE: [char; 34] = [
        '\u{0}',
        '\u{7}',
        '\u{1b}',
        '\u{7f}',
        '\u{9f}',
        '\u{061C}',
        '\u{180E}',
        '\u{200B}',
        '\u{200C}',
        '\u{200D}',
        '\u{200E}',
        '\u{200F}',
        '\u{202A}',
        '\u{202B}',
        '\u{202C}',
        '\u{202D}',
        '\u{202E}',
        '\u{2060}',
        '\u{2061}',
        '\u{2062}',
        '\u{2063}',
        '\u{2064}',
        '\u{2065}',
        '\u{2066}',
        '\u{2067}',
        '\u{2068}',
        '\u{2069}',
        '\u{FEFF}',
        '\u{2028}',
        '\u{2029}',
        '\u{E0000}',
        '\u{E0001}',
        '\u{E0020}',
        '\u{E007F}',
    ];

    #[test]
    fn the_invisible_predicate_covers_controls_bidi_and_zero_width() {
        for c in INVISIBLE {
            assert!(is_invisible(c), "U+{:04X}", c as u32);
        }
        for c in [
            'a',
            ' ',
            'é',
            '\u{200A}',
            '\u{2070}',
            '\u{2027}',
            '\u{FEFE}',
            '—',
            '\u{E0080}',
            '\u{DFFFF}',
        ] {
            assert!(!is_invisible(c), "U+{:04X}", c as u32);
        }
        let s: String = INVISIBLE.iter().collect();
        assert_eq!(strip_invisible(&format!("a{s}b")), "ab");
    }

    #[test]
    fn a_header_value_with_an_invisible_character_is_refused_by_code_point() {
        let e = split(&OK.replace("lower the answer", "lower \u{202E}rewsna eht"))
            .unwrap_err()
            .join("; ");
        assert!(e.contains("`Summary`") && e.contains("U+202E"), "{e}");
        assert!(!e.contains('\u{202E}'), "{e}");
        for c in INVISIBLE.iter().filter(|c| !c.is_whitespace()) {
            let e = split(&OK.replace("m1", &format!("m{c}1")))
                .unwrap_err()
                .join("; ");
            assert!(e.contains(&format!("U+{:04X}", *c as u32)), "{e}");
            assert!(!e.contains(*c), "{e}");
        }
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
            ("crlf diff line", MODIFY.replace("diff --git a/answer b/answer\n", "diff --git a/answer b/answer\r\n")),
            ("crlf old name", MODIFY.replace("--- a/answer\n", "--- a/answer\r\n")),
            ("crlf index", MODIFY.replace("index 1..2 100644\n", "index 1..2 100644\r\n")),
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

    /// A scratch directory holding `files`.
    fn tree(files: &[(&str, &[u8])]) -> PathBuf {
        let dir = paths::scratch("tree");
        for (path, bytes) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A patch-mode challenge `toy` (directory `<scratch>/toy`) with `baseline/answer` =
    /// "50\n", editable = ["answer"], max_patch_bytes = 400, max_tree_bytes = 8.
    pub(crate) fn toy_challenge() -> (PathBuf, Spec) {
        let text = r#"[challenge]
slug = "toy"
family = "resource"
direction = "minimise"
status = "open"
runner = "ubuntu-24.04"
[submissions]
mode = "patch"
base = "baseline"
editable = ["answer"]
max_patch_bytes = 400
max_tree_bytes = 8
[commands]
setup = "./setup.sh"
verify = "./verifier/run"
score = "./bench/run"
[objective]
expr = "answer"
min_improvement_bips = 100
"#;
        let dir = paths::scratch("toy-challenge").join("toy");
        std::fs::create_dir_all(dir.join("baseline")).unwrap();
        std::fs::write(dir.join("baseline/answer"), b"50\n").unwrap();
        std::fs::write(dir.join("challenge.toml"), text).unwrap();
        (dir, Spec::parse(text).unwrap())
    }

    #[test]
    fn apply_modify_add_delete() {
        let base = tree(&[("answer", b"50\n"), ("src/old.ak", b"x\n")]);
        let p = parse(&with_diff(&format!("{MODIFY}{ADD}{DEL}"))).unwrap();
        let out = paths::scratch("applied");
        apply(&p, &base, &out).unwrap();
        assert_eq!(std::fs::read(out.join("answer")).unwrap(), b"40\n");
        assert_eq!(std::fs::read(out.join("src/new.ak")).unwrap(), b"a\nb\n");
        assert!(!out.join("src/old.ak").exists());
        assert_eq!(std::fs::read(base.join("answer")).unwrap(), b"50\n"); // base untouched
    }

    #[test]
    fn apply_is_exact() {
        let base = tree(&[("answer", b"51\n")]);
        let p = parse(&with_diff(MODIFY)).unwrap(); // expects "50"
        assert!(apply(&p, &base, &paths::scratch("a"))
            .unwrap_err()
            .contains("answer"));
        let p = parse(&with_diff(
            &MODIFY
                .replace("a/answer", "a/nope")
                .replace("b/answer", "b/nope"),
        ))
        .unwrap();
        assert!(apply(&p, &base, &paths::scratch("b")).is_err()); // modify of a missing file
    }

    #[test] // Review Focus 1
    fn no_trailing_newline_and_crlf_are_byte_exact() {
        let base = tree(&[
            ("program.flat.hex", b"00ff"),
            ("src/a.ak", b"one\r\ntwo\r\n"),
        ]);
        let d = "diff --git a/program.flat.hex b/program.flat.hex\n--- a/program.flat.hex\n+++ b/program.flat.hex\n@@ -1 +1 @@\n-00ff\n\\ No newline at end of file\n+11ee\n\\ No newline at end of file\n\
                 diff --git a/src/a.ak b/src/a.ak\n--- a/src/a.ak\n+++ b/src/a.ak\n@@ -1,2 +1,2 @@\n one\r\n-two\r\n+2\r\n";
        let out = paths::scratch("nl");
        apply(&parse(&with_diff(d)).unwrap(), &base, &out).unwrap();
        assert_eq!(
            std::fs::read(out.join("program.flat.hex")).unwrap(),
            b"11ee"
        );
        assert_eq!(
            std::fs::read(out.join("src/a.ak")).unwrap(),
            b"one\r\n2\r\n"
        );
    }

    #[test]
    fn tree_id_tracks_content_and_paths() {
        let a = tree(&[("x", b"1\n"), ("d/y", b"2\n")]);
        let b = tree(&[("d/y", b"2\n"), ("x", b"1\n")]);
        let c = tree(&[("x", b"1\n"), ("d/z", b"2\n")]);
        assert_eq!(tree_id(&a).unwrap(), tree_id(&b).unwrap());
        assert_ne!(tree_id(&a).unwrap(), tree_id(&c).unwrap());
    }

    #[test]
    fn tree_id_has_a_golden_value_even_inside_a_sha256_repository() {
        let a = tree(&[("x", b"1\n"), ("d/y", b"2\n")]);
        assert_eq!(
            tree_id(&a).unwrap(),
            "029041b738b7252c038ff077a47cdab36df74010"
        );
        let repo = paths::scratch("sha256-repo");
        std::fs::create_dir_all(repo.join("t/d")).unwrap();
        crate::pipeline::tests::sh(&repo, "git init -q --object-format=sha256");
        std::fs::write(repo.join("t/x"), "1\n").unwrap();
        std::fs::write(repo.join("t/d/y"), "2\n").unwrap();
        assert_eq!(
            tree_id(&repo.join("t")).unwrap(),
            "029041b738b7252c038ff077a47cdab36df74010"
        );
    }

    #[test] // Ruling 16
    fn malformed_header_lines_never_quote_invisible_characters() {
        let bad = |t: &str| split(t).unwrap_err().join("; ");
        let e = bad(&OK.replace("Model: m1", "Mo\u{202E}del: m1"));
        assert!(
            e.contains("unknown header key") && e.contains("U+202E") && !e.contains('\u{202E}'),
            "{e}"
        );
        let e = bad(&OK.replace("Model: m1", "no colon \u{200B} here"));
        assert!(
            e.contains("not `Key: value`") && e.contains("U+200B") && !e.contains('\u{200B}'),
            "{e}"
        );
    }

    #[test]
    fn tree_id_works_inside_a_git_work_tree() {
        let a = tree(&[("x", b"1\n"), ("d/y", b"2\n")]);
        let repo = paths::scratch("tree-in-repo");
        std::fs::create_dir_all(repo.join("sub/d")).unwrap();
        std::fs::write(repo.join("sub/x"), b"1\n").unwrap();
        std::fs::write(repo.join("sub/d/y"), b"2\n").unwrap();
        crate::pipeline::tests::sh(&repo, "git init -q");
        assert_eq!(tree_id(&repo.join("sub")).unwrap(), tree_id(&a).unwrap());
    }

    #[test]
    fn materialise_enforces_limits_and_change() {
        let (dir, spec) = toy_challenge();
        assert!(materialise(&dir, &spec, &with_diff(MODIFY), &paths::scratch("m1")).is_ok());
        let big = with_diff(&MODIFY.replace("+40", "+123456789"));
        assert!(materialise(&dir, &spec, &big, &paths::scratch("m2"))
            .unwrap_err()
            .join(" ")
            .contains("max_tree_bytes"));
        let long = [with_diff(MODIFY), vec![b'\n'; 400]].concat();
        assert!(materialise(&dir, &spec, &long, &paths::scratch("m3"))
            .unwrap_err()
            .join(" ")
            .contains("max_patch_bytes"));
        let noop = with_diff(&MODIFY.replace("+40", "+50"));
        assert!(materialise(&dir, &spec, &noop, &paths::scratch("m4"))
            .unwrap_err()
            .join(" ")
            .contains("baseline"));
    }

    #[test]
    fn materialise_applies_the_haskell_policy() {
        let (dir, _) = toy_challenge();
        let toml = dir.join("challenge.toml");
        let text = std::fs::read_to_string(&toml)
            .unwrap()
            .replace("editable = [\"answer\"]", "editable = [\"src/\"]")
            .replace("max_tree_bytes = 8", "max_tree_bytes = 4096")
            .replace("[commands]", "[haskell]\nsrc = [\"src\"]\n[commands]");
        let spec = Spec::parse(&text).unwrap();
        std::fs::create_dir_all(dir.join("baseline/src")).unwrap();
        std::fs::write(dir.join("baseline/src/M.hs"), "module M where\nx = 1\n").unwrap();
        let add = |line: &str| {
            with_diff(&format!(
                "diff --git a/src/M.hs b/src/M.hs\n--- a/src/M.hs\n+++ b/src/M.hs\n@@ -1,2 +1,3 @@\n module M where\n+{line}\n x = 1\n"
            ))
        };

        let out = paths::scratch("hs1");
        let e = materialise(&dir, &spec, &add("import System.IO.Unsafe"), &out).unwrap_err();
        assert!(
            !e.is_empty() && e.iter().all(|e| e.starts_with("haskell policy: ")),
            "{e:?}"
        );
        assert!(e.join(" ").contains("System.IO.Unsafe"), "{e:?}");
        assert!(!out.exists());

        // A pragma is quoted back in the error: its control characters are escaped.
        let out = paths::scratch("hs2");
        let e = materialise(&dir, &spec, &add("{-# ANN \u{1b}[2J #-}"), &out).unwrap_err();
        assert!(e.join(" ").contains("\\u{1b}"), "{e:?}");
        assert!(!e.join(" ").contains('\u{1b}'), "{e:?}");

        let out = paths::scratch("hs3");
        materialise(&dir, &spec, &add("{-# INLINE x #-}"), &out).unwrap();
        assert!(out.join("src/M.hs").is_file());
    }

    /// The policy freezes the file set and everything outside `src`, also where
    /// the challenge's `editable` would let the patch through.
    #[test]
    fn materialise_holds_a_patch_to_the_haskell_file_set() {
        let (dir, _) = toy_challenge();
        let text = std::fs::read_to_string(dir.join("challenge.toml"))
            .unwrap()
            .replace(
                "editable = [\"answer\"]",
                "editable = [\"answer\", \"src/\"]",
            )
            .replace("max_tree_bytes = 8", "max_tree_bytes = 4096");
        let haskell = text.replace("[commands]", "[haskell]\nsrc = [\"src\"]\n[commands]");
        let (plain, haskell) = (Spec::parse(&text).unwrap(), Spec::parse(&haskell).unwrap());
        std::fs::create_dir_all(dir.join("baseline/src")).unwrap();
        std::fs::write(dir.join("baseline/src/M.hs"), "module M where\nx = 1\n").unwrap();
        let add = "diff --git a/src/N.hs b/src/N.hs\nnew file mode 100644\n--- /dev/null\n+++ b/src/N.hs\n@@ -0,0 +1 @@\n+module N where\n";
        let delete = "diff --git a/src/M.hs b/src/M.hs\ndeleted file mode 100644\n--- a/src/M.hs\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-module M where\n-x = 1\n";
        for (name, diff, why) in [
            ("add", add, "src/N.hs: new file (the file set is frozen)"),
            (
                "delete",
                delete,
                "src/M.hs: deleted (the file set is frozen)",
            ),
            ("outside", MODIFY, "answer: only src/ may change"),
        ] {
            // The control: without [haskell] the same patch is a tree.
            let out = paths::scratch(&format!("hs-set-{name}-plain"));
            materialise(&dir, &plain, &with_diff(diff), &out).unwrap();
            let out = paths::scratch(&format!("hs-set-{name}"));
            let e = materialise(&dir, &haskell, &with_diff(diff), &out).unwrap_err();
            assert_eq!(e, [format!("haskell policy: {why}")], "{name}");
            assert!(!out.exists(), "{name}");
        }
    }

    #[test]
    fn check_refuses_dot_git() {
        // `parse` refuses these paths; `check` refuses them too, as a second line.
        for path in [".git/config", "src/.GIT/hooks/pre-commit", ".git"] {
            let mut p = parse(&with_diff(ADD)).unwrap();
            p.files[0].path = path.into();
            let e = check(&p, "toy", &["src/".into(), ".git".into(), ".GIT".into()]).join("; ");
            assert!(e.contains(path) && e.contains(".git"), "{path}: {e}");
        }
        let p = parse(&with_diff(&ADD.replace("src/new.ak", "src/.gitignore"))).unwrap();
        assert!(check(&p, "toy", &["src/".into()]).is_empty());
    }

    #[test]
    fn parse_refuses_dot_git_components() {
        for path in ["src/.git/config", ".Git/hooks/x", ".git", "src/.GIT"] {
            let e = parse(&with_diff(&ADD.replace("src/new.ak", path)))
                .unwrap_err()
                .join("; ");
            assert!(e.contains(path) && e.contains(".git"), "{path}: {e}");
        }
        for path in ["src/.gitignore", "src/x.git", ".github/x"] {
            assert!(
                parse(&with_diff(&ADD.replace("src/new.ak", path))).is_ok(),
                "{path}"
            );
        }
    }

    #[test]
    fn a_short_hunk_does_not_hide_the_next_section() {
        // The first hunk's header promises 3 old lines, so its body runs into the
        // next `diff --git` line; that section's own error must still be reported.
        let d = format!(
            "{}{}",
            MODIFY.replace("@@ -1 +1 @@", "@@ -1,3 +1 @@"),
            ADD.replace("100644", "100755")
        );
        let e = parse(&with_diff(&d)).unwrap_err();
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e[0].contains("answer"), "{e:?}");
        assert!(
            e[1].contains("src/new.ak") && e[1].contains("100755"),
            "{e:?}"
        );
    }

    /// `apply` refuses, naming the path, and leaves no output tree behind.
    fn refused(files: &[(&str, &[u8])], d: &str, path: &str) {
        let base = tree(files);
        let out = paths::scratch("refused");
        let e = apply(&parse(&with_diff(d)).unwrap(), &base, &out).unwrap_err();
        assert!(e.contains(path), "{e}");
        assert!(!out.exists());
    }

    #[test]
    fn add_over_a_file_or_directory_is_refused() {
        let add = |p: &str| ADD.replace("src/new.ak", p);
        // `x/y` where `x` is a file in the base.
        refused(&[("x", b"1\n")], &add("x/y"), "x/y");
        // A path that is a directory in the base.
        refused(&[("x/y", b"1\n")], &add("x"), "`x`");
        // A file that already exists.
        refused(&[("src/new.ak", b"a\nb\n")], ADD, "src/new.ak");
        // `x` and `x/y` in one patch, in either order.
        refused(&[], &format!("{}{}", add("x"), add("x/y")), "x/y");
        refused(&[], &format!("{}{}", add("x/y"), add("x")), "`x`");
        // Modify and delete need a regular file.
        refused(&[("answer/f", b"50\n")], MODIFY, "answer");
        refused(&[("src", b"x\n")], DEL, "src/old.ak");
    }

    #[test]
    fn case_collisions_are_refused_or_kept_apart() {
        // On a case-insensitive filesystem `A` and `a` are one file: refused.
        // On a case-sensitive one they are two files, both written.
        let base = tree(&[]);
        let out = paths::scratch("case");
        let d = format!(
            "{}{}",
            ADD.replace("src/new.ak", "A"),
            ADD.replace("src/new.ak", "a")
        );
        match apply(&parse(&with_diff(&d)).unwrap(), &base, &out) {
            Err(e) => assert!(e.contains("`a`"), "{e}"),
            Ok(()) => assert!(out.join("A").is_file() && out.join("a").is_file()),
        }
        // A modify must name the file exactly as it is in the base.
        refused(&[("Answer", b"50\n")], MODIFY, "answer");
    }

    #[test]
    fn delete_must_remove_every_line_and_prunes_empty_dirs() {
        refused(&[("src/old.ak", b"x\ny\n")], DEL, "src/old.ak");
        let base = tree(&[("answer", b"50\n"), ("src/old.ak", b"x\n")]);
        let out = paths::scratch("prune");
        apply(&parse(&with_diff(DEL)).unwrap(), &base, &out).unwrap();
        assert!(!out.join("src").exists());
        assert!(out.join("answer").is_file());
    }

    #[test]
    fn hunks_apply_at_their_lines_only() {
        let base = tree(&[("f", b"a\nb\nc\nd\ne\n")]);
        let d = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -2 +2 @@\n-b\n+B\n@@ -4,0 +5 @@\n+d2\n";
        let out = paths::scratch("hunks");
        apply(&parse(&with_diff(d)).unwrap(), &base, &out).unwrap();
        assert_eq!(
            std::fs::read(out.join("f")).unwrap(),
            b"a\nB\nc\nd\nd2\ne\n"
        );
        // The same change one line off does not apply: no offsets, no fuzz.
        refused(&[("f", b"z\na\nb\nc\nd\ne\n")], d, "`f`");
        // A new last line without a newline must really end the file.
        let d = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+A\n\\ No newline at end of file\n";
        refused(&[("f", b"a\nb\n")], d, "`f`");
        // A hunk past the end of the file.
        refused(
            &[("f", b"a\n")],
            "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -3 +3 @@\n-a\n+b\n",
            "`f`",
        );
    }

    #[test]
    fn base_with_a_symlink_is_refused() {
        let base = tree(&[("answer", b"50\n")]);
        std::os::unix::fs::symlink("/etc/passwd", base.join("link")).unwrap();
        assert!(tree_id(&base).unwrap_err().contains("link"));
        assert!(tree_bytes(&base).unwrap_err().contains("link"));
        let out = paths::scratch("sym");
        let e = apply(&parse(&with_diff(MODIFY)).unwrap(), &base, &out).unwrap_err();
        assert!(e.contains("link"), "{e}");
        // `out` must not exist already.
        let out = tree(&[]);
        let base = tree(&[("answer", b"50\n")]);
        assert!(apply(&parse(&with_diff(MODIFY)).unwrap(), &base, &out).is_err());
    }

    #[test]
    fn tree_bytes_sums_files() {
        assert_eq!(
            tree_bytes(&tree(&[("x", b"12"), ("d/y", b"345")])).unwrap(),
            5
        );
        assert_eq!(tree_bytes(&tree(&[])).unwrap(), 0);
        assert!(tree_id(&tree(&[])).is_ok());
    }

    // ---- write ----

    fn hdr() -> Header {
        Header {
            challenge: "toy".into(),
            builds_on: "baseline".into(),
            summary: "s".into(),
            model: None,
            harness: None,
        }
    }

    fn ed(roots: &[&str]) -> Vec<String> {
        roots.iter().map(|r| r.to_string()).collect()
    }

    /// `write` from `base` to `work`; the result parses and applies back to `work` exactly.
    fn round_trip(base: &[(&str, &[u8])], work: &[(&str, &[u8])]) -> String {
        let (b, w) = (tree(base), tree(work));
        let text =
            write(&hdr(), "", &b, &w, &ed(&["answer", "src/"])).unwrap_or_else(|e| panic!("{e}"));
        let p = parse(text.as_bytes()).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
        let out = paths::scratch("written");
        apply(&p, &b, &out).unwrap();
        assert_eq!(tree_id(&out).unwrap(), tree_id(&w).unwrap(), "{text}");
        text
    }

    #[test]
    fn write_round_trips_every_kind_of_change() {
        let t = round_trip(&[("answer", b"50\n")], &[("answer", b"30")]);
        assert!(t.ends_with("+30\n\\ No newline at end of file\n"), "{t}");
        round_trip(&[("answer", b"50")], &[("answer", b"50\n")]);
        round_trip(&[("answer", b"50\n")], &[("answer", b"")]);
        round_trip(&[("answer", b"")], &[("answer", b"1\n2")]);
        let t = round_trip(
            &[
                ("answer", b"50\n"),
                ("src/old.ak", b"x\ny\n"),
                ("src/same", b"s\n"),
            ],
            &[
                ("answer", b"1\n2\r\n3\n4\n5\n6\n7\n50\n"),
                ("src/new/deep.ak", b"a"),
                ("src/same", b"s\n"),
            ],
        );
        assert!(t.contains("diff --git a/src/new/deep.ak b/src/new/deep.ak\nnew file mode 100644\n--- /dev/null\n+++ b/src/new/deep.ak\n@@ -0,0 +1 @@\n"), "{t}");
        assert!(t.contains("diff --git a/src/old.ak b/src/old.ak\ndeleted file mode 100644\n--- a/src/old.ak\n+++ /dev/null\n@@ -1,2 +0,0 @@\n"), "{t}");
        assert!(!t.contains("src/same"));
        // Sorted by path; no timestamps on the label lines.
        let order: Vec<&str> = t.lines().filter(|l| l.starts_with("diff --git")).collect();
        assert_eq!(order.len(), 3);
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
        assert!(t
            .lines()
            .filter(|l| l.starts_with("--- ") || l.starts_with("+++ "))
            .all(|l| !l.contains('\t')));
    }

    #[test]
    fn write_puts_header_and_notes_first() {
        let (b, w) = (tree(&[("answer", b"50\n")]), tree(&[("answer", b"40\n")]));
        let h = Header {
            model: Some("m1".into()),
            harness: Some("h1".into()),
            ..hdr()
        };
        let t = write(&h, "why\nbecause", &b, &w, &ed(&["answer"])).unwrap();
        assert!(t.starts_with("Challenge: toy\nBuilds-on: baseline\nModel: m1\nHarness: h1\nSummary: s\n\nwhy\nbecause\n\ndiff --git a/answer b/answer\n"), "{t}");
        let p = parse(t.as_bytes()).unwrap();
        assert_eq!(p.header, h);
        // Notes may not start the diff early; a bad header value is refused up front.
        assert!(
            write(&hdr(), "x\ndiff --git a/b b/b\n", &b, &w, &ed(&["answer"]))
                .unwrap_err()
                .contains("diff --git")
        );
        let long = Header {
            summary: "s".repeat(121),
            ..hdr()
        };
        assert!(write(&long, "", &b, &w, &ed(&["answer"]))
            .unwrap_err()
            .contains("Summary"));
    }

    #[test]
    fn write_refuses_what_a_patch_cannot_carry() {
        let e = |base: &[(&str, &[u8])], work: &[(&str, &[u8])]| {
            write(
                &hdr(),
                "",
                &tree(base),
                &tree(work),
                &ed(&["answer", "src/"]),
            )
            .unwrap_err()
        };
        // An empty file cannot be added or deleted: `diff -u` gives no hunk.
        assert!(e(&[("answer", b"1\n")], &[("answer", b"1\n"), ("src/e", b"")]).contains("src/e"));
        assert!(e(&[("answer", b"1\n"), ("src/e", b"")], &[("answer", b"1\n")]).contains("src/e"));
        // Not UTF-8, NUL bytes, names the parser would refuse.
        assert!(e(&[("answer", b"1\n")], &[("answer", b"\xff\n")]).contains("UTF-8"));
        assert!(e(&[("answer", b"1\n")], &[("answer", b"a\0b\n")]).contains("NUL"));
        assert!(e(
            &[("answer", b"1\n")],
            &[("answer", b"1\n"), ("src/a b", b"x\n")]
        )
        .contains("names a patch cannot carry (only `[A-Za-z0-9._-/]`): `src/a b`"));
        // Outside editable: every such file is listed, unchanged ones are fine.
        let msg = e(
            &[("answer", b"1\n"), ("keep", b"k\n"), ("gone", b"g\n")],
            &[("answer", b"2\n"), ("keep", b"k\n"), ("stray", b"x\n")],
        );
        assert!(
            msg.contains("gone") && msg.contains("stray") && !msg.contains("keep"),
            "{msg}"
        );
        // Nothing changed.
        assert!(e(&[("answer", b"1\n")], &[("answer", b"1\n")]).contains("no changes"));
    }

    #[test]
    fn write_refuses_links_special_files_and_dot_git() {
        let base = tree(&[("answer", b"1\n")]);
        let w = tree(&[("answer", b"2\n")]);
        std::os::unix::fs::symlink("/etc/passwd", w.join("src")).unwrap();
        let e = write(&hdr(), "", &base, &w, &ed(&["answer", "src/"])).unwrap_err();
        assert!(e.contains("src") && e.contains("symlink"), "{e}");
        let w = tree(&[("answer", b"2\n"), ("src/.GIT/config", b"x\n")]);
        let e = write(&hdr(), "", &base, &w, &ed(&["answer", "src/"])).unwrap_err();
        assert!(e.contains(".GIT"), "{e}");
        let w = tree(&[("answer", b"2\n")]);
        let ok = std::process::Command::new("mkfifo")
            .arg(w.join("fifo"))
            .status()
            .unwrap();
        assert!(ok.success());
        assert!(write(&hdr(), "", &base, &w, &ed(&["answer", "src/"]))
            .unwrap_err()
            .contains("fifo"));
    }

    #[test]
    fn unified_handles_every_diff_exit_status() {
        let t = tree(&[("a", b"1\n"), ("b", b"2\n"), ("same", b"1\n")]);
        let labels = ["a/x", "b/x"];
        // 1: they differ.
        let d = unified(&t.join("a"), &t.join("b"), labels).unwrap();
        assert_eq!(d, "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-1\n+2\n");
        // 0: identical files are an error, not an empty section.
        let e = unified(&t.join("a"), &t.join("same"), labels).unwrap_err();
        assert_eq!(e, "diff found no difference for `b/x`");
        // 2: trouble, with diff's stderr.
        let e = unified(&t.join("a"), &t.join("missing"), labels).unwrap_err();
        assert!(
            e.starts_with("diff failed for `b/x`: ") && e.contains("missing"),
            "{e}"
        );
        // diff cannot be started at all.
        let e = unified_with("cb-no-such-diff", &t.join("a"), &t.join("b"), labels).unwrap_err();
        assert!(
            e.starts_with("could not run `cb-no-such-diff` (is it installed and on PATH?): "),
            "{e}"
        );
    }
}
