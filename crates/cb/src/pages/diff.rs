//! A submission page's author notes and diff (`#notes`, `#diff`): a landed patch file or an
//! in-place commit's `git diff`, rendered on the server as text, with no script, readable with
//! no stylesheet (`<details open>` per file, `<pre>` text, cut notices as sentences).
//!
//! A patch file is the most hostile input on the site: its notes and every diff line are
//! written by a participant. Every character goes in through `html::visible` (escaped;
//! invisible, bidi and control characters shown as `U+XXXX` marks). A file path from a
//! `diff --git` line is text only: never a link, an id or a class. Each file's anchor is its
//! position, `f<i>`, linked through `Href::fragment_id`; the only other link is the raw patch,
//! `Href::internal`.
//!
//! Bounds. One pass over the lines, so time is linear in the input. Every line is classified
//! and counted, but only the first `MAX_RENDERED_LINES` are rendered, each cut at
//! `MAX_LINE_CHARS` characters (at a character boundary). The HTML is capped too:
//! `NOTES_BYTES`, `LIST_BYTES` and `BODY_BYTES` (rendering stops at the first line, file or
//! list entry past its budget, so each overshoots by at most one item). Since `visible` makes at
//! most 46 bytes per character, the notes and diff of one page stay under about 1.81 MB
//! whatever the input. A cut is always said in the page text.
//!
//! A `\r` is never dropped from a changed or context line: it is file content, and `visible`
//! marks it, so `-y` and `+y\r` read differently. A file with any such line says
//! `CRLF line endings in this change` in its summary. Only header and `@@` lines lose a
//! trailing `\r` (for parsing).
//!
//! The +n/−n counts are of the whole file, lines not rendered included: every `+` and `-`
//! line inside a hunk, never a `+++`/`---` file header. A hunk's lines are told apart by
//! position, using its `@@ -a,b +c,d @@` counts, so an added line whose text starts with `++`
//! is an added line. This matches `git diff --numstat` for a diff git wrote.

use std::borrow::Cow;

use super::html::{a, el, text, visible, Href, Html};

/// Lines of a diff rendered on a page (the rest are counted, not shown).
pub(crate) const MAX_RENDERED_LINES: usize = 4000;
/// Characters of one notes or diff line rendered; the rest are counted and said.
pub(crate) const MAX_LINE_CHARS: usize = 1000;
/// Characters of a file path shown in the file list and a file's summary.
const MAX_PATH_CHARS: usize = 200;
/// Files named in the file list.
pub(crate) const MAX_LISTED_FILES: usize = 200;
/// Lines of notes rendered.
const MAX_NOTES_LINES: usize = 200;
/// HTML bytes of the notes' `<pre>` (one more line may overshoot it).
const NOTES_BYTES: usize = 200_000;
/// HTML bytes of the file list (one more entry may overshoot it).
const LIST_BYTES: usize = 300_000;
/// HTML bytes of the per-file sections (one more line or summary may overshoot it).
/// `MAX_RENDERED_LINES` × `MAX_LINE_CHARS` is 4 M characters, up to 46 bytes each once
/// marked: this cap is what keeps a page near 2 MB.
const BODY_BYTES: usize = 1_200_000;

const DIFF_GIT: &str = "diff --git ";

/// Lines split on `\n`, every other character kept (a `\r` is shown as a mark). A final
/// newline ends the last line rather than starting one.
fn lines(s: &str) -> impl Iterator<Item = &str> {
    s.split_terminator('\n')
}

/// The marker `pages::cap_patch` appends to a text it cut: the whole text then ends with
/// `\n[diff cut at <MAX_PATCH KiB> KiB of <n> KiB]\n`, `n` ≥ that size, after at most
/// `MAX_PATCH` bytes that end a line (or are one line of nearly `MAX_PATCH` bytes). Only that
/// exact final line counts; the same words anywhere else are content.
fn was_cut(text: &str) -> bool {
    let cap = super::MAX_PATCH / 1024;
    let Some(rest) = text.strip_suffix(" KiB]\n") else {
        return false;
    };
    let Some((head, total)) = rest.rsplit_once(" KiB of ") else {
        return false;
    };
    let Some(kept) = head.strip_suffix(&format!("\n[diff cut at {cap}")) else {
        return false;
    };
    !total.is_empty()
        && total.bytes().all(|b| b.is_ascii_digit())
        && total.parse::<usize>().is_ok_and(|n| n >= cap)
        && kept.len() <= super::MAX_PATCH
        // `cap_patch` cuts after a whole line, or (no newline at all) at a character boundary
        // within 4 bytes of the cap.
        && (kept.ends_with('\n') || (!kept.contains('\n') && kept.len() + 4 > super::MAX_PATCH))
}

/// `n` and a noun, singular for one.
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// One line through `visible`, cut after `max` characters (never inside one), followed by
/// `<span class="cut">… <n> more characters in the raw patch</span>` when cut.
fn line_html(line: &str, max: usize) -> Html {
    let Some((at, _)) = line.char_indices().nth(max) else {
        return visible(line);
    };
    let mut h = visible(&line[..at]);
    let more = line[at..].chars().count();
    h.push(el(
        "span",
        &[("class", "cut")],
        text(&format!(
            "… {} in the raw patch",
            count(more, "more character", "more characters")
        )),
    ));
    h
}

fn cut_note(sentence: &str) -> Html {
    el("p", &[("class", "cut")], text(sentence))
}

/// A landed patch file: (notes, diff). Notes are the text between the header's blank line and
/// the diff (`patch::split`). If split fails, notes are empty and the whole text is rendered as
/// a diff.
pub(crate) fn render_patch_file(text: &str) -> (Html, Html) {
    // A header split accepts has at most five lines (one per key) before its blank line:
    // anything else is refused without handing `split` a long run of header errors.
    let short_header = lines(text).take(6).any(|l| l.trim().is_empty());
    match short_header.then(|| crate::patch::split(text)) {
        Some(Ok((_, notes, diff))) => (render_notes(&notes), render_diff(diff)),
        _ => (Html::default(), render_diff(text)),
    }
}

/// The author's notes as preformatted plain text, `<pre class="notes">` of `visible` lines
/// (no Markdown, no links), at most `MAX_NOTES_LINES` lines and about `NOTES_BYTES`, each line
/// cut at `MAX_LINE_CHARS`. Empty or whitespace-only notes give empty `Html`.
pub(crate) fn render_notes(notes: &str) -> Html {
    let notes = notes.trim_start_matches(['\n', '\r']).trim_end();
    if notes.is_empty() {
        return Html::default();
    }
    let mut body = Html::default();
    let (mut shown, mut total) = (0, 0);
    for l in lines(notes) {
        total += 1;
        if shown < MAX_NOTES_LINES && body.as_str().len() < NOTES_BYTES {
            if shown > 0 {
                body.push(text("\n"));
            }
            body.push(line_html(l, MAX_LINE_CHARS));
            shown += 1;
        }
    }
    let mut out = el("pre", &[("class", "notes")], body);
    if shown < total {
        out.push(cut_note(&format!(
            "Showing the first {} of the notes. The rest is in the raw patch.",
            count(shown, "line", "lines")
        )));
    }
    out
}

/// What a diff line is, for its class.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Add,
    Del,
    Ctx,
    Hunk,
    Meta,
    /// A binary marker: this sentence is shown instead of the line.
    Note(&'static str),
    /// A binary payload line: neither shown nor counted.
    Skip,
}

impl Kind {
    fn class(self) -> &'static str {
        match self {
            Kind::Add => "dl dl-add",
            Kind::Del => "dl dl-del",
            Kind::Ctx => "dl dl-ctx",
            Kind::Hunk => "dl dl-hunk",
            Kind::Meta | Kind::Note(_) | Kind::Skip => "dl dl-meta",
        }
    }
}

/// Where the scan is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    /// Between hunks: headers and other meta lines.
    Out,
    /// In a hunk with this many old and new lines still to come.
    Hunk { old: usize, new: usize },
    /// In a hunk whose header has no counts this scan can read: lines are told by their
    /// first character until one is not `+`, `-`, ` ` or `\`.
    Loose,
    /// After `GIT binary patch`: the payload, up to the next `diff --git` line.
    Binary,
}

/// One file of the diff, from its `diff --git` line (`header` is the rest of that line), or the
/// lines before the first such line (`header` None).
#[derive(Debug)]
struct File<'a> {
    header: Option<&'a str>,
    add: usize,
    del: usize,
    binary: bool,
    /// A changed or context line of it ends in `\r`.
    crlf: bool,
    /// Its section is on the page (it started before a cap was reached).
    shown: bool,
}

struct Scan<'a> {
    state: State,
    files: Vec<File<'a>>,
}

/// `(old, new)` line counts of `@@ -a[,b] +c[,d] @@…` (a missing count is 1), None when the
/// header is not in that form.
fn hunk_counts(line: &str) -> Option<(usize, usize)> {
    fn one(r: &str) -> Option<usize> {
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        match r.split_once(',') {
            Some((start, n)) if digits(start) && digits(n) => n.parse().ok(),
            None if digits(r) => Some(1),
            _ => None,
        }
    }
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    Some((one(old)?, one(new)?))
}

impl<'a> Scan<'a> {
    fn new() -> Self {
        Scan {
            state: State::Out,
            files: Vec::new(),
        }
    }

    /// Classifies `l` (and counts it in its file), moving the scan on.
    fn line(&mut self, l: &'a str) -> Kind {
        match self.state {
            State::Binary if !l.starts_with(DIFF_GIT) => return Kind::Skip,
            State::Hunk { .. } | State::Loose => {
                if let Some(k) = self.hunk_line(l) {
                    return k;
                }
            }
            _ => {}
        }
        self.state = State::Out;
        if let Some(rest) = l.strip_prefix(DIFF_GIT) {
            self.files.push(File {
                header: Some(rest),
                add: 0,
                del: 0,
                binary: false,
                crlf: false,
                shown: false,
            });
            return Kind::Meta;
        }
        if self.files.is_empty() {
            self.files.push(File {
                header: None,
                add: 0,
                del: 0,
                binary: false,
                crlf: false,
                shown: false,
            });
        }
        let file = self.files.last_mut();
        if l.starts_with("@@ ") {
            self.state = match hunk_counts(l) {
                Some((0, 0)) => State::Out,
                Some((old, new)) => State::Hunk { old, new },
                None => State::Loose,
            };
            Kind::Hunk
        } else if l.starts_with("GIT binary patch") {
            file.into_iter().for_each(|f| f.binary = true);
            self.state = State::Binary;
            Kind::Note("Binary patch: not shown. It is in the raw patch.")
        } else if l.starts_with("Binary files ") && l.ends_with(" differ") {
            file.into_iter().for_each(|f| f.binary = true);
            Kind::Note("Binary files differ: not shown.")
        } else {
            Kind::Meta
        }
    }

    /// `l` as a line of the current hunk, or None when it ends the hunk.
    fn hunk_line(&mut self, l: &str) -> Option<Kind> {
        let k = match l.as_bytes().first() {
            Some(b'+') => Kind::Add,
            Some(b'-') => Kind::Del,
            // An empty line is a context line whose space was stripped.
            Some(b' ') | None => Kind::Ctx,
            Some(b'\\') => Kind::Meta,
            _ => return None,
        };
        if let State::Hunk { old, new } = &mut self.state {
            match k {
                Kind::Add => *new = new.saturating_sub(1),
                Kind::Del => *old = old.saturating_sub(1),
                Kind::Ctx => {
                    *old = old.saturating_sub(1);
                    *new = new.saturating_sub(1);
                }
                _ => {}
            }
            if *old == 0 && *new == 0 {
                self.state = State::Out;
            }
        }
        if let Some(f) = self.files.last_mut() {
            match k {
                Kind::Add => f.add += 1,
                Kind::Del => f.del += 1,
                _ => {}
            }
        }
        Some(k)
    }
}

/// The path to show for a `diff --git` line's rest: `P` from `a/P b/P`; a C-quoted
/// `"a/…" "b/…"` as its first quoted name without `a/` (escapes shown as written); anything
/// else (a rename, a path with ` b/` in it) whole.
fn shown_path(rest: &str) -> Cow<'_, str> {
    let b = rest.as_bytes();
    if rest.starts_with("\"a/") {
        let mut i = 1;
        while i < b.len() {
            match b[i] {
                b'\\' => i += 2,
                b'"' => {
                    if let Some(inner) = rest.get(3..i) {
                        return Cow::Owned(format!("\"{inner}\""));
                    }
                    break;
                }
                _ => i += 1,
            }
        }
        return Cow::Borrowed(rest);
    }
    if b.len() >= 5 && (b.len() - 5).is_multiple_of(2) && rest.starts_with("a/") {
        let p = (b.len() - 5) / 2;
        if &b[2 + p..5 + p] == b" b/" && b[2..2 + p] == b[5 + p..] {
            if let Some(s) = rest.get(2..2 + p) {
                return Cow::Borrowed(s);
            }
        }
    }
    Cow::Borrowed(rest)
}

/// A file's name as text, cut at `MAX_PATH_CHARS`.
fn path_html(f: &File) -> Html {
    let name = match f.header {
        Some(rest) => line_html(&shown_path(rest), MAX_PATH_CHARS),
        None => text("(lines before the first file header)"),
    };
    el("span", &[("class", "diff-name")], name)
}

/// `+n −n` (or `binary`) for a file.
fn stat_html(f: &File) -> Html {
    let mut s = el(
        "span",
        &[("class", "diff-add")],
        text(&format!("+{}", f.add)),
    );
    s.push(text(" "));
    s.push(el(
        "span",
        &[("class", "diff-del")],
        text(&format!("\u{2212}{}", f.del)),
    ));
    if f.binary {
        s.push(text(" "));
        s.push(el("span", &[("class", "diff-bin")], text("binary")));
    }
    el("span", &[("class", "diff-stat")], s)
}

fn anchor(i: usize) -> String {
    format!("f{i}")
}

/// File `i`'s section: `<details open id="f<i>" class="diff-file">`, its name and counts in the
/// `<summary>`, its rendered lines in `<pre class="diff">`.
fn section(i: usize, f: &File, pre: Html) -> Html {
    let mut summary = path_html(f);
    summary.push(text(" "));
    summary.push(stat_html(f));
    if f.crlf {
        summary.push(text(" (CRLF line endings in this change)"));
    }
    let mut body = el("summary", &[], summary);
    body.push(el("pre", &[("class", "diff")], pre));
    el(
        "details",
        &[("open", ""), ("id", &anchor(i)), ("class", "diff-file")],
        body,
    )
}

/// A unified git diff: a total line and a file list (path, +n, −n, linked to `#f<i>`), then
/// per file a `<details open id="f<i>">` with a `<summary>` and a `<pre class="diff">` of
/// lines, each `<span class="dl dl-add|dl-del|dl-hunk|dl-meta|dl-ctx">`, separated by `\n`.
pub(crate) fn render_diff(diff: &str) -> Html {
    let mut scan = Scan::new();
    let mut sections = Html::default();
    let mut pre = Html::default();
    let mut open: Option<usize> = None;
    let (mut rendered, mut cut) = (0, false);
    for l in lines(diff) {
        let before = scan.files.len();
        // Headers parse without a trailing `\r`; a changed or context line keeps it (content).
        let kind = scan.line(l.strip_suffix('\r').unwrap_or(l));
        if kind == Kind::Skip {
            continue;
        }
        let content = matches!(kind, Kind::Add | Kind::Del | Kind::Ctx);
        let l = if content {
            l
        } else {
            l.strip_suffix('\r').unwrap_or(l)
        };
        if content && l.ends_with('\r') {
            if let Some(f) = scan.files.last_mut() {
                f.crlf = true;
            }
        }
        if scan.files.len() != before {
            if let Some(i) = open.take() {
                sections.push(section(i, &scan.files[i], std::mem::take(&mut pre)));
            }
            // A file whose first line would not be rendered gets no section.
            cut |= rendered >= MAX_RENDERED_LINES || sections.as_str().len() >= BODY_BYTES;
            if !cut {
                let i = scan.files.len() - 1;
                scan.files[i].shown = true;
                open = Some(i);
            }
        }
        if cut {
            continue;
        }
        if rendered >= MAX_RENDERED_LINES
            || sections.as_str().len() + pre.as_str().len() >= BODY_BYTES
        {
            cut = true;
            continue;
        }
        if !pre.is_empty() {
            pre.push(text("\n"));
        }
        let body = match kind {
            Kind::Note(sentence) => text(sentence),
            _ => line_html(l, MAX_LINE_CHARS),
        };
        pre.push(el("span", &[("class", kind.class())], body));
        rendered += 1;
    }
    if let Some(i) = open {
        sections.push(section(i, &scan.files[i], pre));
    }
    let files = &scan.files;
    if files.is_empty() {
        return el("p", &[("class", "empty")], text("The patch holds no diff."));
    }

    let (add, del) = files
        .iter()
        .fold((0, 0), |(a, d), f| (a + f.add, d + f.del));
    let mut out = el(
        "p",
        &[("class", "diff-total")],
        text(&format!(
            "{}: +{add} \u{2212}{del} lines, counted over {}.",
            count(files.len(), "file", "files"),
            if was_cut(diff) {
                format!(
                    "the first {} KiB; the patch was cut",
                    super::MAX_PATCH / 1024
                )
            } else {
                "the whole patch".to_string()
            }
        )),
    );
    let mut list = Html::default();
    let mut listed = 0;
    for (i, f) in files.iter().enumerate().take(MAX_LISTED_FILES) {
        if list.as_str().len() >= LIST_BYTES {
            break;
        }
        let href = if f.shown {
            Href::fragment_id(&anchor(i))
        } else {
            None
        };
        let mut item = a(href.as_ref(), path_html(f));
        item.push(text(" "));
        item.push(stat_html(f));
        if !f.shown {
            item.push(text(" (not shown)"));
        }
        list.push(el("li", &[], item));
        listed += 1;
    }
    out.push(el("ul", &[("class", "diff-files")], list));
    if listed < files.len() {
        out.push(cut_note(&format!(
            "Listing the first {listed} of {} files. The rest are in the raw patch.",
            files.len()
        )));
    }
    out.push(sections);
    if cut {
        out.push(cut_note(&format!(
            "Showing the first {}. The rest is in the raw patch.",
            count(rendered, "line", "lines")
        )));
    }
    out
}

/// A submission page's `#notes` (patch files only, when they have notes) and `#diff`. `raw` is
/// the attempt's `diff` path, linked as `Raw patch` from a page `depth` directories down;
/// `patches` the (path, text) pairs `pages::write` wrote, where the text is found; `patch_file`
/// says the text is a patch file (header, notes, diff) rather than a bare `git diff`;
/// `missing` is said when there is no raw patch (nothing when empty).
pub(crate) fn change_sections(
    raw: Option<&str>,
    patches: &[(String, String)],
    patch_file: bool,
    missing: &str,
    depth: usize,
) -> Html {
    let href = raw.and_then(|d| Href::internal(d, depth));
    let body = href.as_ref().and(raw).and_then(|d| {
        patches
            .iter()
            .find(|(p, _)| p == d)
            .map(|(_, t)| t.as_str())
    });
    let (notes, diff) = match body {
        Some(t) if patch_file => render_patch_file(t),
        Some(t) => (Html::default(), render_diff(t)),
        None => (Html::default(), Html::default()),
    };
    let mut out = Html::default();
    if !notes.is_empty() {
        let mut n = el("h2", &[], text("Notes from the author"));
        n.push(notes);
        out.push(el("section", &[("id", "notes")], n));
    }
    let mut d = el("h2", &[], text("The change"));
    match &href {
        Some(h) => d.push(el("p", &[("class", "raw")], a(Some(h), text("Raw patch")))),
        None if !missing.is_empty() => d.push(el("p", &[("class", "empty")], text(missing))),
        None => {}
    }
    d.push(diff);
    out.push(el("section", &[("id", "diff")], d));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::html;
    use crate::pages::layout::{check_links, fixture_site, walk_html};

    #[test]
    fn diffs_render_by_file_and_line() {
        let d = "diff --git a/program.flat.hex b/program.flat.hex\n--- a/program.flat.hex\n+++ b/program.flat.hex\n@@ -1,2 +1,2 @@\n-aa\n+bb\n ctx\n";
        let h = render_diff(d);
        assert!(h.as_str().contains("<span class=\"dl dl-del\">-aa</span>"));
        assert!(h.as_str().contains("<span class=\"dl dl-add\">+bb</span>"));
        assert!(
            h.as_str().contains("program.flat.hex")
                && h.as_str().contains("+1")
                && h.as_str().contains("−1")
        );
        let long = format!("diff --git a/x b/x\n@@ -1 +1 @@\n+{}\n", "C".repeat(5000));
        assert!(render_diff(&long)
            .as_str()
            .contains("4001 more characters in the raw patch"));
        let many: String = std::iter::once("diff --git a/x b/x\n@@ -1 +1 @@\n".to_string())
            .chain((0..5000).map(|i| format!("+{i}\n")))
            .collect();
        assert!(render_diff(&many)
            .as_str()
            .contains("Showing the first 4000 lines."));
        assert_eq!(html::dropped_attrs(), 0);
    }

    #[test]
    fn the_hostile_submission_is_inert_on_every_page() {
        let (out, _) = fixture_site("hostile");
        for f in walk_html(&out) {
            let t = std::fs::read_to_string(&f).unwrap();
            let name = f.display().to_string();
            assert!(!t.contains("<img"), "{name}");
            assert!(!t.contains("<b>m</b>"), "{name}");
            assert!(!t.contains("<script>alert"), "{name}");
            assert!(
                !t.contains('\u{202E}') && !t.contains('\u{202C}'),
                "{name}: raw bidi control"
            );
            assert!(
                !t.to_lowercase().contains("href=\"javascript")
                    && !t.to_lowercase().contains("src=\"javascript"),
                "{name}"
            );
            assert!(
                t.matches("<script").count()
                    == t.matches("<script src=\"").count()
                        + t.matches("<script id=\"site-data\" type=\"application/json\">")
                            .count(),
                "{name}: inline script"
            );
        }
        let m = std::fs::read_to_string(out.join("aiken-lms/s/mallory-xss.html")).unwrap();
        assert!(m.contains("&lt;/pre&gt;&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(m.contains("<span class=\"inv\" title=\"U+202E\">U+202E</span>"));
        assert!(
            m.contains(&"B".repeat(1000)) && m.contains("2000 more characters in the raw patch")
        );
        assert!(m.contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert_eq!(
            check_links(&out, "https://ryun1.github.io/cardano-pq-challenges"),
            Vec::<String>::new()
        );
        assert_eq!(html::dropped_attrs(), 0);
    }

    /// `render_diff`, asserting nothing was dropped and the output stays under `max` bytes.
    fn bounded(diff: &str, max: usize) -> String {
        let h = render_diff(diff).as_str().to_string();
        assert_eq!(html::dropped_attrs(), 0);
        assert!(h.len() < max, "{} bytes", h.len());
        h
    }

    /// The (path, +, −) of each file the list names, read back from the HTML.
    fn listed(h: &str) -> Vec<(String, usize, usize)> {
        let list = &h[h.find("<ul class=\"diff-files\">").unwrap()..];
        let list = &list[..list.find("</ul>").unwrap()];
        list.split("<li>")
            .skip(1)
            .map(|li| {
                let name = li.split("<span class=\"diff-name\">").nth(1).unwrap();
                let name = name[..name.find("</span>").unwrap()].to_string();
                let num = |cls: &str, sign: &str| -> usize {
                    let at = li.find(cls).unwrap() + cls.len();
                    let rest = li[at..].strip_prefix(sign).unwrap();
                    rest[..rest.find('<').unwrap()].parse().unwrap()
                };
                (
                    name,
                    num("<span class=\"diff-add\">", "+"),
                    num("<span class=\"diff-del\">", "\u{2212}"),
                )
            })
            .collect()
    }

    /// Worst case of one page's notes and diff: under this many bytes whatever the input.
    const PAGE_BOUND: usize = 1_900_000;

    #[test]
    fn rendering_is_bounded_on_hostile_input() {
        // A single 10 MB line, as a hunk line and as a meta line.
        let big = "C".repeat(10_000_000);
        let h = bounded(
            &format!("diff --git a/x b/x\n@@ -1 +1 @@\n+{big}\n"),
            10_000,
        );
        assert!(h.contains(&format!(
            "{} more characters in the raw patch",
            10_000_001 - 1000
        )));
        assert!(listed(&h) == [("x".to_string(), 1, 0)]);
        bounded(&big, 10_000);
        // The worst character for `visible` (46 bytes each), 10 MB of it on one line.
        let ctl = "\u{1}".repeat(10_000_000);
        let h = bounded(
            &format!("diff --git a/x b/x\n@@ -1 +1 @@\n+{ctl}\n"),
            60_000,
        );
        assert!(h.contains("<span class=\"inv\" title=\"U+0001\">U+0001</span>"));
        // 1,000,000 short lines: counted, 4000 shown.
        let mut d = String::from("diff --git a/x b/x\n@@ -1,0 +1,1000000 @@\n");
        for _ in 0..1_000_000 {
            d.push_str("+x\n");
        }
        let h = bounded(&d, 400_000);
        assert!(listed(&h) == [("x".to_string(), 1_000_000, 0)]);
        assert!(h.contains("Showing the first 4000 lines. The rest is in the raw patch."));
        assert_eq!(h.matches("<span class=\"dl ").count(), MAX_RENDERED_LINES);
        // 100,000 file headers: the list stops at MAX_LISTED_FILES and says so.
        let d: String = (0..100_000)
            .map(|i| format!("diff --git a/f{i} b/f{i}\n"))
            .collect();
        let h = bounded(&d, PAGE_BOUND);
        assert_eq!(listed(&h).len(), MAX_LISTED_FILES);
        assert!(h.contains("Listing the first 200 of 100000 files. The rest are in the raw patch."));
        assert!(h.contains("100000 files: +0 \u{2212}0 lines, counted over the whole patch."));
        assert!(h.contains("id=\"f3999\"") && !h.contains("id=\"f4000\""));
        assert!(h.contains("Showing the first 4000 lines."));
        // The same with 300-character paths of control characters: the byte budgets cut it.
        let p = "\u{1}".repeat(300);
        let paths: String = (0..100_000)
            .map(|_| format!("diff --git a/{p} b/{p}\n"))
            .collect();
        let h = bounded(&paths, PAGE_BOUND);
        assert!(h.contains("Listing the first ") && h.contains("Showing the first "));
        // 4000 lines of 1000 control characters: the body budget stops it before the line cap.
        let line = "\u{1}".repeat(2000);
        let mut d = String::from("diff --git a/x b/x\n@@ -1,0 +1,4000 @@\n");
        for _ in 0..4000 {
            d.push_str(&format!("+{line}\n"));
        }
        let h = bounded(&d, 1_300_000);
        assert!(h.contains("Showing the first ") && !h.contains("Showing the first 4000 lines"));
        assert!(listed(&h) == [("x".to_string(), 4000, 0)]);
        // The worst notes with either worst diff in one patch file stay under the page bound.
        let notes: String = (0..1000).map(|_| format!("{line}\n")).collect();
        for diff in [&d, &paths] {
            let file = format!("Challenge: t\nSummary: s\n\n{notes}\n{diff}");
            let (n, h) = render_patch_file(&file);
            // Each line is 1000 marks of 46 bytes: the byte budget stops the notes at 5 lines.
            assert!(n
                .as_str()
                .contains("Showing the first 5 lines of the notes. The rest is in the raw patch."));
            let total = n.as_str().len() + h.as_str().len();
            assert!(total < PAGE_BOUND, "{total}");
        }
        // A patch file with a million header-like lines and no blank line: one diff, bounded.
        let junk: String = (0..1_000_000).map(|_| "K: v\n").collect();
        let (n, h) = render_patch_file(&junk);
        assert!(n.is_empty() && h.as_str().len() < 400_000);
        assert_eq!(html::dropped_attrs(), 0);
    }

    #[test]
    fn a_long_line_is_cut_at_a_character_and_counted() {
        let crabs = "\u{1F980}".repeat(1500);
        let h = render_diff(&format!("diff --git a/x b/x\n@@ -1 +1 @@\n+{crabs}\n"));
        let kept = format!("+{}", "\u{1F980}".repeat(999));
        assert!(h.as_str().contains(&format!(
            "<span class=\"dl dl-add\">{kept}<span class=\"cut\">… 501 more characters in the raw patch</span></span>"
        )));
        let one = format!("diff --git a/x b/x\n@@ -1 +1 @@\n+{}\n", "é".repeat(1000));
        assert!(render_diff(&one)
            .as_str()
            .contains("… 1 more character in the raw patch"));
        let exact = format!("diff --git a/x b/x\n@@ -1 +1 @@\n+{}\n", "é".repeat(999));
        assert!(!render_diff(&exact).as_str().contains("class=\"cut\""));
    }

    #[test]
    fn odd_diffs_still_read_as_lines() {
        // No `diff --git` header at all.
        let h = render_diff("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n");
        assert!(h.as_str().contains("(lines before the first file header)"));
        assert!(h
            .as_str()
            .contains("<span class=\"dl dl-meta\">+++ b/x</span>"));
        assert!(h.as_str().contains("<span class=\"dl dl-add\">+b</span>"));
        assert_eq!(
            listed(h.as_str()),
            [("(lines before the first file header)".to_string(), 1, 1)]
        );
        // A header or `@@` line loses a trailing \r; a changed line keeps every \r, marked.
        let h = render_diff("diff --git a/x b/x\r\n@@ -1 +1 @@\r\n-a\r\n+b\rc\r\n");
        let cr = "<span class=\"inv\" title=\"U+000D\">U+000D</span>";
        assert!(h
            .as_str()
            .contains(&format!("<span class=\"dl dl-del\">-a{cr}</span>")));
        assert!(h
            .as_str()
            .contains(&format!("<span class=\"dl dl-add\">+b{cr}c{cr}</span>")));
        assert!(h
            .as_str()
            .contains("<span class=\"dl dl-hunk\">@@ -1 +1 @@</span>"));
        assert_eq!(listed(h.as_str()), [("x".to_string(), 1, 1)]);
        // 3 marks, title and text each.
        assert_eq!(h.as_str().matches("U+000D").count(), 6);
        // `\ No newline at end of file`, inside and after a hunk.
        let h = render_diff("diff --git a/x b/x\n@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n\\ No newline at end of file\n");
        assert_eq!(
            h.as_str()
                .matches("<span class=\"dl dl-meta\">\\ No newline at end of file</span>")
                .count(),
            2
        );
        assert_eq!(listed(h.as_str()), [("x".to_string(), 1, 1)]);
        // A rename and a mode change: no hunks, +0 −0, every header line shown.
        let h = render_diff("diff --git a/old b/new\nsimilarity index 100%\nrename from old\nrename to new\ndiff --git a/m b/m\nold mode 100644\nnew mode 100755\n");
        assert_eq!(
            listed(h.as_str()),
            [("a/old b/new".to_string(), 0, 0), ("m".to_string(), 0, 0)]
        );
        assert!(h
            .as_str()
            .contains("<span class=\"dl dl-meta\">rename to new</span>"));
        assert!(h
            .as_str()
            .contains("<span class=\"dl dl-meta\">new mode 100755</span>"));
        // Nothing at all.
        assert_eq!(
            render_diff("").as_str(),
            "<p class=\"empty\">The patch holds no diff.</p>"
        );
        // A hunk header with no readable counts: lines go by their first character.
        let h = render_diff("diff --git a/x b/x\n@@ -a,b +c @@\n+n\n-o\n ctx\nindex 1..2\n");
        assert_eq!(listed(h.as_str()), [("x".to_string(), 1, 1)]);
        assert!(h
            .as_str()
            .contains("<span class=\"dl dl-meta\">index 1..2</span>"));
    }

    #[test]
    fn binary_patches_show_a_note_never_the_payload() {
        let d = "diff --git a/img b/img\nindex 1..2\nGIT binary patch\nliteral 5\nzcmZ?wbaGqPAYPAYLOAD\n\nliteral 0\nHcmV?d00001\n\ndiff --git a/t b/t\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/p b/p\nBinary files a/p and b/p differ\n";
        let h = render_diff(d);
        let h = h.as_str();
        assert!(!h.contains("PAYLOAD") && !h.contains("literal 5") && !h.contains("HcmV"));
        assert!(h.contains(
            "<span class=\"dl dl-meta\">Binary patch: not shown. It is in the raw patch.</span>"
        ));
        assert!(h.contains("<span class=\"dl dl-meta\">Binary files differ: not shown.</span>"));
        assert_eq!(
            h.matches("<span class=\"diff-bin\">binary</span>").count(),
            4
        ); // list + summary, twice
        assert_eq!(
            listed(h),
            [
                ("img".to_string(), 0, 0),
                ("t".to_string(), 1, 1),
                ("p".to_string(), 0, 0)
            ]
        );
    }

    #[test]
    fn header_shaped_lines_inside_a_hunk_are_counted_by_position() {
        let d = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n--- a/old\n---x\n ctx\n+++ b/new\n++y\ndiff --git a/z b/z\n--- a/z\n+++ b/z\n@@ -0,0 +1 @@\n+++\n";
        let h = render_diff(d);
        let h = h.as_str();
        assert!(h.contains("<span class=\"dl dl-del\">--- a/old</span>"));
        assert!(h.contains("<span class=\"dl dl-add\">+++ b/new</span>"));
        assert!(h.contains("<span class=\"dl dl-add\">++y</span>"));
        assert!(h.contains("<span class=\"dl dl-meta\">+++ b/x</span>"));
        assert!(h.contains("<span class=\"dl dl-add\">+++</span>"));
        assert_eq!(
            listed(h),
            [("x".to_string(), 2, 2), ("z".to_string(), 1, 0)]
        );
    }

    #[test]
    fn counts_match_git_numstat_and_cover_lines_not_shown() {
        let dir = crate::paths::scratch("diff-numstat");
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        let w = |p: &str, s: &str| std::fs::write(dir.join(p), s).unwrap();
        w("a/one.txt", "keep\n--- gone\n-- also gone\nkeep\n+ old\n");
        w(
            "b/one.txt",
            "keep\n+++ added\n++ added too\nkeep\n+ new\nextra\n",
        );
        w(
            "a/two.txt",
            &(0..50).map(|i| format!("{i}\n")).collect::<String>(),
        );
        w(
            "b/two.txt",
            &(0..50)
                .filter(|i| i % 7 != 0)
                .map(|i| format!("{i}\n"))
                .collect::<String>(),
        );
        let big: String = (0..5000).map(|i| format!("line {i}\n")).collect();
        w("b/big.txt", &big);
        w("a/big.txt", "");
        let git = |args: &[&str]| {
            let o = std::process::Command::new("git")
                .current_dir(&dir)
                .args([
                    "-c",
                    "core.quotepath=false",
                    "diff",
                    "--no-index",
                    "--no-color",
                ])
                .args(args)
                .args(["a", "b"])
                .output()
                .unwrap();
            String::from_utf8(o.stdout).unwrap()
        };
        let diff = git(&[]);
        let numstat: Vec<(String, usize, usize)> = git(&["--numstat"])
            .lines()
            .map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                // `a/one.txt => b/one.txt` style names: keep the file name.
                let name = f[2]
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .trim_end_matches('}')
                    .to_string();
                (name, f[0].parse().unwrap(), f[1].parse().unwrap())
            })
            .collect();
        assert_eq!(numstat.len(), 3, "{numstat:?}");
        let h = render_diff(&diff);
        let mine: Vec<(String, usize, usize)> = listed(h.as_str())
            .into_iter()
            .map(|(n, a, d)| (n.rsplit('/').next().unwrap().to_string(), a, d))
            .collect();
        assert_eq!(mine, numstat);
        assert!(h.as_str().contains("Showing the first 4000 lines."));
        assert!(mine.iter().any(|(n, a, _)| n == "big.txt" && *a == 5000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hostile_paths_are_text_never_an_id_class_or_link() {
        let long = "p".repeat(100_000);
        let paths = [
            "x\"y z".to_string(),
            "tab\there".to_string(),
            "bidi\u{202E}gnp.exe\u{202C} zw\u{200B}j ctl\u{7}".to_string(),
            "<script>alert(1)</script>\" onmouseover=\"x".to_string(),
            long.clone(),
        ];
        let mut d: String = paths
            .iter()
            .map(|p| format!("diff --git a/{p} b/{p}\n@@ -0,0 +1 @@\n+1\n"))
            .collect();
        d.push_str("diff --git \"a/q\\\"t\\tu\" \"b/q\\\"t\\tu\"\n@@ -0,0 +1 @@\n+1\n");
        let h = render_diff(&d);
        let h = h.as_str();
        assert_eq!(html::dropped_attrs(), 0);
        for c in ['\u{202E}', '\u{202C}', '\u{200B}', '\u{7}'] {
            assert!(!h.contains(c), "{c:?}");
        }
        assert!(h.contains("<span class=\"inv\" title=\"U+202E\">U+202E</span>"));
        assert!(!h.contains("<script") && h.contains("&lt;script&gt;"));
        assert!(h.contains("<span class=\"diff-name\">x&quot;y z</span>"));
        assert!(h.contains("<span class=\"diff-name\">tab\there</span>"));
        assert!(h.contains("<span class=\"diff-name\">&quot;q\\&quot;t\\tu&quot;</span>"));
        assert!(h.contains(&format!(
            "{} more characters in the raw patch",
            100_000 - MAX_PATH_CHARS
        )));
        assert!(!h.contains(&"p".repeat(MAX_LINE_CHARS + 1)));
        // Every id is positional, every link a fragment to one, every class one of ours.
        let ids: Vec<&str> = h
            .split(" id=\"")
            .skip(1)
            .map(|r| &r[..r.find('"').unwrap()])
            .collect();
        assert_eq!(ids, (0..6).map(|i| format!("f{i}")).collect::<Vec<_>>());
        let hrefs: Vec<&str> = h
            .split("href=\"")
            .skip(1)
            .map(|r| &r[..r.find('"').unwrap()])
            .collect();
        assert_eq!(hrefs, (0..6).map(|i| format!("#f{i}")).collect::<Vec<_>>());
        let ours = [
            "diff-total",
            "diff-files",
            "diff-name",
            "diff-stat",
            "diff-add",
            "diff-del",
            "diff-file",
            "diff",
            "dl dl-add",
            "dl dl-meta",
            "dl dl-hunk",
            "inv",
            "cut",
        ];
        for class in h
            .split("class=\"")
            .skip(1)
            .map(|r| &r[..r.find('"').unwrap()])
        {
            assert!(ours.contains(&class), "{class}");
        }
    }

    #[test]
    fn notes_are_plain_capped_text() {
        assert!(render_notes("").is_empty() && render_notes(" \n\t\r\n  \n").is_empty());
        let n = render_notes("\n**bold** [x](https://example.com) <b>m</b>\n\tindented\n\n");
        assert_eq!(
            n.as_str(),
            "<pre class=\"notes\">**bold** [x](https://example.com) &lt;b&gt;m&lt;/b&gt;\n\tindented</pre>"
        );
        let many: String = (0..300).map(|i| format!("{i}\n")).collect();
        let n = render_notes(&many);
        assert!(n.as_str().contains("\n199</pre>") && !n.as_str().contains("\n200\n"));
        assert!(n.as_str().contains("<p class=\"cut\">Showing the first 200 lines of the notes. The rest is in the raw patch.</p>"));
        let wide = render_notes(&"\u{1}".repeat(2000));
        assert!(wide
            .as_str()
            .contains("… 1000 more characters in the raw patch"));
        // A file split accepts: its notes; one it refuses: no notes, the whole text as a diff.
        let file = "Challenge: t\nSummary: s\n\nWhy it works.\n\ndiff --git a/x b/x\n@@ -1 +1 @@\n-a\n+b\n";
        let (n, d) = render_patch_file(file);
        assert_eq!(n.as_str(), "<pre class=\"notes\">Why it works.</pre>");
        assert!(!d.as_str().contains("Summary: s") && d.as_str().contains("dl-add"));
        let (n, d) = render_patch_file(&file.replace("Challenge: t\n", "Bogus: t\n"));
        assert!(
            n.is_empty() && d.as_str().contains("Bogus: t") && d.as_str().contains("Why it works.")
        );
        let (n, _) = render_patch_file("Challenge: t\nSummary: s\n\n  \n\ndiff --git a/x b/x\n");
        assert!(n.is_empty());
        assert_eq!(html::dropped_attrs(), 0);
    }

    #[test]
    fn the_sections_link_the_raw_patch_only_when_it_was_written() {
        let patches = vec![(
            "diffs/t/a-x.patch".to_string(),
            "Challenge: t\nSummary: s\n\nNote.\n\ndiff --git a/x b/x\n@@ -1 +1 @@\n-a\n+b\n"
                .to_string(),
        )];
        let h = change_sections(
            Some("diffs/t/a-x.patch"),
            &patches,
            true,
            "No patch file on main.",
            2,
        );
        let h = h.as_str();
        let (notes, diff) = (
            h.find("<section id=\"notes\">").unwrap(),
            h.find("<section id=\"diff\">").unwrap(),
        );
        assert!(notes < diff && h.contains("<h2>Notes from the author</h2>"));
        assert!(
            h.contains("<a href=\"../../diffs/t/a-x.patch\">Raw patch</a>") && h.contains("dl-add")
        );
        // A bare git diff (in place): no notes section even if the text looks like a header.
        let h = change_sections(Some("diffs/t/a-x.patch"), &patches, false, "", 2);
        assert!(!h.as_str().contains("id=\"notes\"") && h.as_str().contains("Note."));
        // No diff written: no link, the missing sentence, no notes.
        let h = change_sections(None, &patches, true, "No patch file on main.", 2);
        assert_eq!(
            h.as_str(),
            "<section id=\"diff\"><h2>The change</h2><p class=\"empty\">No patch file on main.</p></section>"
        );
        assert_eq!(html::dropped_attrs(), 0);
    }

    #[test]
    fn a_carriage_return_in_a_changed_line_is_shown_and_the_file_is_tagged() {
        let tag = "(CRLF line endings in this change)";
        let cr = "<span class=\"inv\" title=\"U+000D\">U+000D</span>";
        let h = render_diff(
            "diff --git a/x b/x\n@@ -1 +1 @@\n-y\n+y\r\ndiff --git a/z b/z\n@@ -1 +1 @@\n-a\n+b\n",
        );
        let h = h.as_str();
        assert!(h.contains("<span class=\"dl dl-del\">-y</span>"));
        assert!(h.contains(&format!("<span class=\"dl dl-add\">+y{cr}</span>")));
        assert_eq!(h.matches(tag).count(), 1);
        let x = h.find("id=\"f0\"").unwrap();
        let z = h.find("id=\"f1\"").unwrap();
        assert!(h[x..z].contains(tag) && !h[z..].contains(tag));
        // A context line's \r is content too; a whole CRLF file is marked line by line.
        let h = render_diff(
            "diff --git a/w b/w\r\n--- a/w\r\n+++ b/w\r\n@@ -1,2 +1,2 @@\r\n k\r\n-a\r\n+b\r\n",
        );
        let h = h.as_str();
        assert!(h.contains(&format!("<span class=\"dl dl-ctx\"> k{cr}</span>")));
        assert!(h.contains("<span class=\"dl dl-meta\">+++ b/w</span>") && h.contains(tag));
        assert_eq!(listed(h), [("w".to_string(), 1, 1)]);
        assert!(!render_diff("diff --git a/x b/x\n@@ -1 +1 @@\n-a\n+b\n")
            .as_str()
            .contains(tag));
        assert_eq!(html::dropped_attrs(), 0);
    }

    #[test]
    fn absurd_hunk_counts_stay_in_their_own_file() {
        let d = format!(
            "diff --git a/a b/a\n@@ -1,99999999999999999999 +1 @@\n-x\n+y\n+z\n\
             diff --git a/b b/b\n@@ -1,{max} +1,{max} @@\n-p\n ctx\n\
             diff --git a/c b/c\n@@ -1,500 +1,500 @@\n+only\n\
             diff --git a/d b/d\n@@ -1 +1 @@\n-1\n+2\n",
            max = usize::MAX
        );
        let h = render_diff(&d);
        assert_eq!(
            listed(h.as_str()),
            [
                ("a".to_string(), 2, 1),
                ("b".to_string(), 0, 1),
                ("c".to_string(), 1, 0),
                ("d".to_string(), 1, 1)
            ]
        );
    }

    #[test]
    fn counts_say_when_the_patch_was_cut() {
        let cap = super::super::MAX_PATCH / 1024;
        let body = "diff --git a/x b/x\n@@ -1 +1 @@\n-a\n+b\n";
        let cut = format!("{body}\n[diff cut at {cap} KiB of 900 KiB]\n");
        let said = format!("counted over the first {cap} KiB; the patch was cut.");
        assert!(render_diff(&cut).as_str().contains(&said));
        // The same words anywhere but the exact final line are content.
        for text in [
            format!("{body}\n[diff cut at {cap} KiB of 900 KiB]\n+more\n"),
            format!("{body}\n[diff cut at {cap} KiB of 900 KiB]"),
            format!("{body}\n[diff cut at {cap} KiB of 3 KiB]\n"),
            format!("{body}\n[diff cut at 1 KiB of 900 KiB]\n"),
            format!("{body}\n[diff cut at {cap} KiB of 9x KiB]\n"),
            format!("{body}[diff cut at {cap} KiB of 900 KiB]\n"),
        ] {
            let h = render_diff(&text);
            assert!(!h.as_str().contains("the patch was cut"), "{text:?}");
            assert!(
                h.as_str().contains("counted over the whole patch."),
                "{text:?}"
            );
        }
        // A single line longer than the cap is cut mid-line, and that counts too.
        let one = format!(
            "{}\n[diff cut at {cap} KiB of 900 KiB]\n",
            "+".repeat(super::super::MAX_PATCH - 2)
        );
        assert!(render_diff(&one).as_str().contains(&said));
        // The exact marker after more than the cap of text is content: `cap_patch` never keeps
        // more than the cap.
        let long = format!(
            "diff --git a/x b/x\n@@ -0,0 +1 @@\n{}\n[diff cut at {cap} KiB of 900 KiB]\n",
            "+".repeat(super::super::MAX_PATCH + 10)
        );
        assert!(!render_diff(&long).as_str().contains("the patch was cut"));
        // What `cap_patch` really produces, for many lines and for one long line.
        let many: String = std::iter::once("diff --git a/x b/x\n@@ -0,0 +1,90000 @@\n".to_string())
            .chain((0..90_000).map(|i| format!("+line {i}\n")))
            .collect();
        let huge = format!(
            "diff --git a/x b/x\n@@ -0,0 +1 @@\n+{}\n",
            "é".repeat(400_000)
        );
        for text in [many, huge] {
            let capped = super::super::cap_patch(text);
            assert!(render_diff(&capped).as_str().contains(&said));
        }
        // A patch file whose diff was cut says so too (the marker ends the whole text).
        let file = format!("Challenge: t\nSummary: s\n\nNotes.\n\n{cut}");
        assert!(render_patch_file(&file).1.as_str().contains(&said));
    }
}
