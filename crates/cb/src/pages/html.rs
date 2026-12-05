//! The one way the site turns text into markup and strings into links.
//!
//! Every page shows text written by strangers (a submission's summary, model, harness, id,
//! login, notes and diff), so rendering code never builds markup, CSS, script data or a URL
//! from a `String`. Everything here is an allowlist:
//!
//! - [`Html`] is markup that is always complete: it never ends inside a tag, an attribute
//!   value, a comment, a `<script>` or a `<style>`, so joining `Html` values can only place
//!   text in element content. Its field is private and it has no `From`, `FromStr`, `Deref`,
//!   `Extend` or `FromIterator`. It is made only by:
//!   - [`lit`]: a `&'static str` written in `cb`'s source, checked on every call by a strict
//!     scanner: only allowlisted tags and attributes, every value double-quoted and passing
//!     its attribute's value rule, nothing left open. Minting a `&'static str` at run time
//!     (leaking a `Box`, `String` or `Vec`, a lazily-initialised static, `include_str!`) to get
//!     one into `lit` is forbidden; a test greps the `pages` sources for it, and the scanner
//!     refuses incomplete or non-allowlisted markup whatever its origin.
//!   - [`text`] (cb's own words), [`untrusted`] / [`untrusted_plain`] (submission text) and
//!     [`visible`] (notes and diff lines): escaping.
//!   - [`el`]: an element whose tag and attribute names are on the allowlists below and whose
//!     values are escaped and double-quoted.
//!   - [`a`] / [`a_attrs`], [`script`], [`link`], [`blank_icon`]: the only elements that carry
//!     a URL, each taking an [`Href`] of the kind it needs.
//!   - [`csp_meta`] (the page's Content-Security-Policy, one fixed string) and
//!     [`json_script`] (the one inline `<script>`, JSON data with `<`, `>`, `&` escaped, of a
//!     type no browser runs). Any other data a script needs goes in `data-*` attributes
//!     through `el`; never an inline script, a `<style>` or an inline `style=`, which the
//!     policy would refuse anyway. The accent colours are a generated style sheet,
//!     [`accent_css`] (numbers in, fixed CSS around them), linked like `style.css`.
//! - [`Href`] is a URL that passed an allowlist and remembers its kind: an `asset` (a file
//!   `cb` ships under `assets/`, named in its source), a relative `internal` path of
//!   `[a-z0-9._/-]`, a GitHub pull request, commit, user, blob or `site.toml` link, a page
//!   under `--base-url`, or a static `#fragment`. Only an asset can be loaded as a script, a
//!   style sheet or a font; any kind can be a link (`<a>`); `internal` and `absolute` can be a
//!   `<link rel="alternate">`.
//!
//! Every check that depends only on names written in `cb`'s source (tags, attribute names,
//! which attribute goes on which tag, which `Href` kind goes where, `lit`'s text) is an
//! `assert!`, on in every build profile. Data never panics: the `Href` builders, `ident` and
//! `Href::fragment_id` return an `Option`, and the module's one deliberate drop is an
//! attribute whose VALUE fails its rule (`id`, `class`, `name`, `for`, `headers`, `lang`,
//! `role`, the `aria-` id references: `[A-Za-z0-9_ -]+`; `fill`/`stroke`: a colour;
//! enumerated ones like `type`; numeric ones): `el` and `a_attrs` leave that attribute out and
//! keep the element and its other attributes, because the value can be data. Tests count the
//! drops with `dropped_attrs()`. Those values must never hold submission text; check a
//! value derived from data (e.g. an anchor from a submission id) with [`ident`] first.
//!
//! Attribute values have whitespace controls turned into spaces and other invisible
//! characters dropped, then `& < > " '` escaped.

use super::config::Rgb;
use crate::patch::{is_invisible, strip_invisible};
use serde_json::Value;
use std::fmt;

/// Markup. Only this module's functions make one; there is no `From<String>`.
#[derive(Clone, Default, Debug, PartialEq)]
pub(crate) struct Html(String);

impl Html {
    #[allow(dead_code)] // wired in Tasks 7-11 (page tests read it)
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn push(&mut self, h: Html) {
        self.0.push_str(&h.0);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn concat(parts: impl IntoIterator<Item = Html>) -> Html {
        let mut out = Html::default();
        for p in parts {
            out.push(p);
        }
        out
    }
}

impl fmt::Display for Html {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Fixed markup written in `cb`'s source: a `&'static str` only, and complete (see
/// [`scan`]). Panics, in every build, on anything else: a programming error, never data.
pub(crate) fn lit(s: &'static str) -> Html {
    if let Err(e) = scan(s) {
        panic!("lit: {e}: {s:?}");
    }
    Html(s.to_string())
}

fn escape_into(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&#39;"),
        c => out.push(c),
    }
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        escape_into(&mut out, c);
    }
    out
}

/// Whitespace controls (`\n`, `\r`, `\t`, U+0085, U+2028, U+2029) as one space each, then
/// every other `patch::is_invisible` character dropped.
fn spaced(s: &str) -> String {
    let mapped: String = s
        .chars()
        .map(|c| match c {
            '\n' | '\r' | '\t' | '\u{85}' | '\u{2028}' | '\u{2029}' => ' ',
            c => c,
        })
        .collect();
    strip_invisible(&mapped)
}

/// Escapes `& < > " '` (trusted text: `cb`'s own words, maintainer files).
pub(crate) fn text(s: &str) -> Html {
    Html(escape(s))
}

/// Submission text in page content: whitespace controls as spaces, invisible characters
/// dropped, escaped, then `<bdi>…</bdi>` (in that order, so the text can neither reorder what
/// follows it nor close the `<bdi>`).
pub(crate) fn untrusted(s: &str) -> Html {
    Html(format!("<bdi>{}</bdi>", escape(&spaced(s))))
}

/// `untrusted` without the `<bdi>`, for elements whose content is text only (`<title>`,
/// `<option>`, an SVG `<title>`), where a tag would show as text.
pub(crate) fn untrusted_plain(s: &str) -> Html {
    Html(escape(&spaced(s)))
}

/// One line of notes or a diff: escaped; a tab stays a tab (whitespace inside `<pre>`); each
/// other `patch::is_invisible` character is shown as
/// `<span class="inv" title="U+XXXX">U+XXXX</span>` instead of itself. Callers split lines
/// first: a `\n` is a debug-build panic and is marked in a release build. Every marked
/// character is at most U+FEFF, so the marker is always 46 bytes: the output is at most 46
/// times the input's size (one-byte control characters such as U+0000 are the worst case).
pub(crate) fn visible(s: &str) -> Html {
    debug_assert!(!s.contains('\n'), "visible: one line at a time");
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c != '\t' && is_invisible(c) {
            let code = format!("U+{:04X}", u32::from(c));
            out.push_str(&format!(
                "<span class=\"inv\" title=\"{code}\">{code}</span>"
            ));
        } else {
            escape_into(&mut out, c);
        }
    }
    Html(out)
}

/// Tags `el` and `lit` accept. `script`, `style` and `link` are made only by their typed
/// builders; anything that loads, embeds, submits or runs something is absent. Adding a name
/// is a one-line, reviewed change.
const TAGS: [&str; 84] = [
    // document
    "html",
    "head",
    "body",
    "title",
    "meta",
    // sections
    "header",
    "nav",
    "main",
    "footer",
    "section",
    "article",
    "aside",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "p",
    "hr",
    "br",
    "wbr",
    "figure",
    "figcaption",
    "blockquote",
    // lists and tables
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "table",
    "caption",
    "colgroup",
    "col",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
    // phrasing
    "a",
    "span",
    "pre",
    "code",
    "kbd",
    "samp",
    "em",
    "strong",
    "b",
    "i",
    "small",
    "sub",
    "sup",
    "abbr",
    "time",
    "bdi",
    "mark",
    "del",
    "ins",
    "s",
    "q",
    // interactive (scripts wire them; nothing submits)
    "details",
    "summary",
    "button",
    "label",
    "select",
    "option",
    "optgroup",
    "form",
    "input",
    // SVG charts
    "svg",
    "g",
    "path",
    "line",
    "polyline",
    "polygon",
    "rect",
    "circle",
    "ellipse",
    "text",
    "tspan",
    "desc",
];
/// The SVG tags (and `title`, which SVG shares with HTML): where `On::Svg` attributes go.
const SVG: [&str; 13] = [
    "svg", "g", "path", "line", "polyline", "polygon", "rect", "circle", "ellipse", "text",
    "tspan", "desc", "title",
];

/// Elements with no end tag.
const VOID: [&str; 6] = ["meta", "hr", "br", "wbr", "col", "input"];

/// Whether `<tag/>` closes the element: a void element, or an SVG one other than `title`
/// (which outside `<svg>` is HTML's `<title>`, whose `/>` is ignored).
fn self_closes(tag: &str) -> bool {
    VOID.contains(&tag) || (SVG.contains(&tag) && tag != "title")
}

fn tag_allowed(tag: &str) -> bool {
    TAGS.contains(&tag)
}

/// What an attribute's value may be.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Val {
    /// Anything: escaped. Never a URL, code or CSS, because no such attribute is listed.
    Any,
    /// `[A-Za-z0-9_ -]+`: ids, classes and id references. Never submission text.
    Ident,
    /// `[A-Za-z0-9 .,%-]*`: numbers, lengths, lists of numbers, keywords, SVG path data.
    Plain,
    /// `Plain` plus `(` `)`: SVG `transform`.
    Transform,
    /// A colour: `none`, `currentColor`, a keyword, `#hex` or `var(--name)`; never `url(`.
    Paint,
    /// Exactly one of these.
    OneOf(&'static [&'static str]),
}

/// Which tags an attribute is allowed on.
#[derive(Clone, Copy, Debug)]
enum On {
    Any,
    Svg,
    Tags(&'static [&'static str]),
}

const FLAG: Val = Val::OneOf(&[""]);

/// Attributes `el` and `lit` accept, besides `data-*` (any value) and `aria-*` (any value,
/// except the id references below, which are `Ident`). No URL-bearing attribute, no event
/// handler, no `style`. Adding a name is a one-line, reviewed change.
const ATTRS: [(&str, On, Val); 67] = [
    // global
    ("id", On::Any, Val::Ident),
    ("class", On::Any, Val::Ident),
    ("title", On::Any, Val::Any),
    ("lang", On::Any, Val::Ident),
    ("dir", On::Any, Val::OneOf(&["ltr", "rtl", "auto"])),
    ("hidden", On::Any, FLAG),
    ("tabindex", On::Any, Val::OneOf(&["0", "-1"])),
    ("role", On::Any, Val::Ident),
    ("translate", On::Any, Val::OneOf(&["yes", "no"])),
    // document
    ("charset", On::Tags(&["meta"]), Val::OneOf(&["utf-8"])),
    ("name", On::Tags(&["meta", "select", "input"]), Val::Ident),
    ("content", On::Tags(&["meta"]), Val::Any),
    // phrasing and tables
    ("datetime", On::Tags(&["time", "del", "ins"]), Val::Any),
    (
        "scope",
        On::Tags(&["th"]),
        Val::OneOf(&["row", "col", "rowgroup", "colgroup"]),
    ),
    ("colspan", On::Tags(&["th", "td"]), Val::Plain),
    ("rowspan", On::Tags(&["th", "td"]), Val::Plain),
    ("headers", On::Tags(&["th", "td"]), Val::Ident),
    ("span", On::Tags(&["col", "colgroup"]), Val::Plain),
    ("start", On::Tags(&["ol"]), Val::Plain),
    ("reversed", On::Tags(&["ol"]), FLAG),
    ("value", On::Tags(&["option", "li", "input"]), Val::Any),
    ("selected", On::Tags(&["option"]), FLAG),
    ("open", On::Tags(&["details"]), FLAG),
    ("type", On::Tags(&["button"]), Val::OneOf(&["button"])),
    (
        "type",
        On::Tags(&["input"]),
        Val::OneOf(&["search", "text", "checkbox", "radio"]),
    ),
    ("checked", On::Tags(&["input"]), FLAG),
    ("placeholder", On::Tags(&["input"]), Val::Any),
    (
        "autocomplete",
        On::Tags(&["input"]),
        Val::OneOf(&["on", "off"]),
    ),
    ("label", On::Tags(&["optgroup"]), Val::Any),
    (
        "disabled",
        On::Tags(&["button", "select", "option", "optgroup", "input"]),
        FLAG,
    ),
    ("for", On::Tags(&["label"]), Val::Ident),
    // SVG
    ("viewBox", On::Tags(&["svg"]), Val::Plain),
    ("preserveAspectRatio", On::Tags(&["svg"]), Val::Plain),
    (
        "focusable",
        On::Tags(&["svg"]),
        Val::OneOf(&["true", "false"]),
    ),
    ("width", On::Svg, Val::Plain),
    ("height", On::Svg, Val::Plain),
    ("x", On::Svg, Val::Plain),
    ("y", On::Svg, Val::Plain),
    ("x1", On::Svg, Val::Plain),
    ("y1", On::Svg, Val::Plain),
    ("x2", On::Svg, Val::Plain),
    ("y2", On::Svg, Val::Plain),
    ("cx", On::Svg, Val::Plain),
    ("cy", On::Svg, Val::Plain),
    ("r", On::Svg, Val::Plain),
    ("rx", On::Svg, Val::Plain),
    ("ry", On::Svg, Val::Plain),
    ("dx", On::Svg, Val::Plain),
    ("dy", On::Svg, Val::Plain),
    ("d", On::Svg, Val::Plain),
    ("pathLength", On::Svg, Val::Plain),
    ("points", On::Svg, Val::Plain),
    ("transform", On::Svg, Val::Transform),
    ("fill", On::Svg, Val::Paint),
    ("stroke", On::Svg, Val::Paint),
    ("opacity", On::Svg, Val::Plain),
    ("fill-opacity", On::Svg, Val::Plain),
    ("stroke-opacity", On::Svg, Val::Plain),
    ("stroke-width", On::Svg, Val::Plain),
    ("stroke-dasharray", On::Svg, Val::Plain),
    ("stroke-linecap", On::Svg, Val::Plain),
    ("stroke-linejoin", On::Svg, Val::Plain),
    ("vector-effect", On::Svg, Val::Plain),
    ("shape-rendering", On::Svg, Val::Plain),
    ("text-anchor", On::Svg, Val::Plain),
    ("dominant-baseline", On::Svg, Val::Plain),
    ("font-size", On::Svg, Val::Plain),
];

/// `aria-*` attributes whose value is an id reference.
const ARIA_IDREFS: [&str; 5] = [
    "aria-controls",
    "aria-labelledby",
    "aria-describedby",
    "aria-owns",
    "aria-activedescendant",
];

/// The value rule for `name` on `tag`, or None if the attribute is not allowed there.
fn attr_rule(tag: &str, name: &str) -> Option<Val> {
    let suffix_ok = |rest: &str| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if let Some(rest) = name.strip_prefix("data-") {
        return suffix_ok(rest).then_some(Val::Any);
    }
    if let Some(rest) = name.strip_prefix("aria-") {
        let idref = ARIA_IDREFS.contains(&name);
        return suffix_ok(rest).then_some(if idref { Val::Ident } else { Val::Any });
    }
    ATTRS.iter().find_map(|(n, on, val)| {
        let here = match on {
            On::Any => true,
            On::Svg => SVG.contains(&tag),
            On::Tags(tags) => tags.contains(&tag),
        };
        (*n == name && here).then_some(*val)
    })
}

/// `[A-Za-z0-9_ -]+`
fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b' ' | b'-'))
}

/// `s` if it may be the value of an `id`, `class`, `for` or other id reference:
/// `[A-Za-z0-9_ -]+`. For values derived from data (a submission id is `[a-z0-9-]`).
pub(crate) fn ident(s: &str) -> Option<&str> {
    is_ident(s).then_some(s)
}

fn is_paint(s: &str) -> bool {
    let hex =
        |h: &str| matches!(h.len(), 3 | 4 | 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit());
    match s {
        "none" | "currentColor" | "transparent" => true,
        _ if s.starts_with('#') => hex(&s[1..]),
        _ if s.starts_with("var(--") => s[6..].strip_suffix(')').is_some_and(|n| {
            !n.is_empty()
                && n.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        }),
        _ => (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase()),
    }
}

fn value_ok(rule: Val, v: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'.' | b',' | b'%' | b'-');
    match rule {
        Val::Any => true,
        Val::Ident => is_ident(v),
        Val::Plain => v.bytes().all(plain),
        Val::Transform => {
            v.bytes().all(|b| plain(b) || matches!(b, b'(' | b')'))
                && !v.to_ascii_lowercase().contains("url")
        }
        Val::Paint => is_paint(v),
        Val::OneOf(set) => set.contains(&v),
    }
}

/// A name at the start of `s`: an ASCII letter, then ASCII letters, digits and `-`.
fn name_at(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    if !b.first().is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let n = b
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == b'-')
        .count();
    Some(&s[..n])
}

/// `lit`'s scanner: `s` is text and complete tags only. Text may hold `>` and `&` but no `<`
/// that does not start a tag. A start tag is an allowlisted name, then attributes separated
/// by spaces or newlines, each allowlisted on that tag, either bare (a flag) or `="value"`
/// with a value that passes its rule and holds no `<`; then `>`, or `/>` on a void or SVG
/// element. No name twice. An end tag is `</name>`. The only `<!` allowed is one
/// `<!doctype html>` (any case) at the very start: no comments, no CDATA, no processing
/// instructions. Anything else (including the end of `s` inside a tag) is refused. Every
/// index it slices at is just after an ASCII byte it matched, so it never splits a character.
fn scan(s: &str) -> Result<(), String> {
    const DOCTYPE: &[u8] = b"<!doctype html>";
    let mut i = 0;
    if s.as_bytes()
        .get(..DOCTYPE.len())
        .is_some_and(|b| b.eq_ignore_ascii_case(DOCTYPE))
    {
        i = DOCTYPE.len();
    }
    while let Some(off) = s[i..].find('<') {
        i += off;
        let rest = &s[i..];
        if rest.starts_with("<!") {
            return Err("`<!` (a comment, CDATA or a second doctype)".to_string());
        }
        if let Some(body) = rest.strip_prefix("</") {
            let name = name_at(body).ok_or("a `</` that is not an end tag")?;
            if !tag_allowed(name) {
                return Err(format!("tag </{name}>"));
            }
            if !body[name.len()..].starts_with('>') {
                return Err(format!("end tag </{name} not closed by >"));
            }
            i += 2 + name.len() + 1;
            continue;
        }
        let tag = name_at(&rest[1..]).ok_or("a `<` that does not start a tag: write &lt;")?;
        if !tag_allowed(tag) {
            return Err(format!("tag <{tag}>"));
        }
        let mut j = i + 1 + tag.len();
        let mut seen: Vec<&str> = Vec::new();
        loop {
            let ws = s[j..]
                .bytes()
                .take_while(|b| matches!(b, b' ' | b'\n'))
                .count();
            j += ws;
            let at = &s[j..];
            if at.is_empty() {
                return Err(format!("ends inside <{tag}>"));
            }
            if at.starts_with('>') {
                j += 1;
                break;
            }
            if at.starts_with("/>") {
                if !self_closes(tag) {
                    return Err(format!("<{tag}/> does not close <{tag}>"));
                }
                j += 2;
                break;
            }
            if ws == 0 {
                return Err(format!("attributes of <{tag}> not separated by a space"));
            }
            let name = name_at(at).ok_or_else(|| format!("bad attribute in <{tag}>"))?;
            if seen.contains(&name) {
                return Err(format!("attribute {name:?} twice"));
            }
            seen.push(name);
            j += name.len();
            let value = if let Some(v) = s[j..].strip_prefix("=\"") {
                let end = v.find('"').ok_or("ends inside an attribute value")?;
                let value = &v[..end];
                if value.contains('<') {
                    return Err(format!("`<` in the value of {name:?}"));
                }
                j += 2 + end + 1;
                value
            } else if s[j..].starts_with('=') {
                return Err(format!("{name:?}: values are double-quoted"));
            } else {
                ""
            };
            let rule =
                attr_rule(tag, name).ok_or_else(|| format!("attribute {name:?} on <{tag}>"))?;
            if !value_ok(rule, value) {
                return Err(format!(
                    "value {value:?} for {name:?} on <{tag}> ({rule:?})"
                ));
            }
        }
        i = j;
    }
    Ok(())
}

/// ` name="value"` for each attribute, after checking it on `tag` (panics on a refusal).
fn attrs_markup(tag: &str, attrs: &[(&'static str, &str)]) -> String {
    let mut out = String::new();
    for (k, (name, value)) in attrs.iter().enumerate() {
        let rule = attr_rule(tag, name);
        assert!(rule.is_some(), "el: attribute {name:?} on <{tag}>");
        assert!(
            !attrs[..k].iter().any(|(n, _)| n == name),
            "el: attribute {name:?} twice on <{tag}>"
        );
        if rule.is_some_and(|r| value_ok(r, value)) {
            out.push_str(&format!(" {name}=\"{}\"", escape(&spaced(value))));
        } else {
            DROPPED.with(|d| d.set(d.get() + 1));
        }
    }
    out
}

thread_local! {
    /// Attributes left out because their value failed its rule, on this thread.
    static DROPPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many attributes `el` and `a_attrs` have left out on this thread since the last call,
/// because their value failed its rule; resets to 0. Page tests assert it is 0 for an honest
/// fixture.
#[cfg(test)]
pub(crate) fn dropped_attrs() -> usize {
    DROPPED.with(|d| d.replace(0))
}

/// How many attributes have been left out on this thread so far, without resetting the count:
/// `pages::write` prints a warning when a build adds to it.
pub(crate) fn dropped_so_far() -> usize {
    DROPPED.with(|d| d.get())
}

/// An element. The tag and attribute names must be on the allowlists (`TAGS`, `ATTRS`,
/// `data-*`, `aria-*`), each attribute allowed on that tag and given once: otherwise a panic,
/// in every build (a programming error, never data). Each value must pass its attribute's
/// rule: `id`, `class`, `name`, `for`, `headers` and the `aria-` id references take
/// `[A-Za-z0-9_ -]+` (check a value derived from data with [`ident`] first; never pass
/// submission text), `fill`/`stroke` a colour, flags `""`; an attribute whose value fails is
/// left out (counted by `dropped_attrs()`), the rest of the element kept. Values are escaped
/// and double-quoted. `body` is markup; a void element (`meta`, `br`, `hr`, `wbr`, `col`,
/// `input`) takes an empty one. URLs, `<script>`, `<style>` and `<link>` come only from the
/// typed builders.
pub(crate) fn el(tag: &'static str, attrs: &[(&'static str, &str)], body: Html) -> Html {
    assert!(tag_allowed(tag), "el: tag <{tag}>");
    let mut out = format!("<{tag}{}>", attrs_markup(tag, attrs));
    if VOID.contains(&tag) {
        assert!(body.is_empty(), "el: <{tag}> has no body");
    } else {
        out.push_str(&body.0);
        out.push_str(&format!("</{tag}>"));
    }
    Html(out)
}

/// `<a href>` when `Some`, with `rel="noopener noreferrer"` for a link off the site, else
/// `<span>`. Any kind of `Href` may be a link.
pub(crate) fn a(href: Option<&Href>, body: Html) -> Html {
    a_attrs(href, &[], body)
}

/// `a` with more attributes (as `el` checks them on `<a>`: `href` and `rel` are not among
/// them), e.g. the skip link's `class`.
pub(crate) fn a_attrs(href: Option<&Href>, attrs: &[(&'static str, &str)], body: Html) -> Html {
    let Some(h) = href else {
        return el("span", attrs, body);
    };
    let rel = if matches!(h.kind, Kind::Absolute | Kind::GitHub) {
        " rel=\"noopener noreferrer\""
    } else {
        ""
    };
    Html(format!(
        "<a href=\"{}\"{}{rel}>{}</a>",
        escape(&h.url),
        attrs_markup("a", attrs),
        body.0
    ))
}

/// `<script src defer>` for a script `cb` ships: an `Href::asset` (or, for `404.html`,
/// `Href::absolute_asset`) ending in `.js` only.
pub(crate) fn script(src: &Href) -> Html {
    assert!(
        src.is_asset() && src.url.ends_with(".js"),
        "script: not a .js asset: {src:?}"
    );
    Html(format!(
        "<script src=\"{}\" defer></script>",
        escape(&src.url)
    ))
}

/// What a `<link>` is for. Each fixes its own `rel`, `type`, `as` and `crossorigin`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LinkRel {
    /// A `.css` asset.
    Stylesheet,
    /// A `.woff2` asset.
    FontPreload,
    /// Another form of this page's data: an `internal` or `absolute` href.
    Alternate(Mime),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mime {
    Json,
    Markdown,
}

/// A `<link>`; panics, in every build, if `href`'s kind does not fit `rel`.
pub(crate) fn link(rel: LinkRel, href: &Href) -> Html {
    let url = escape(&href.url);
    let asset = |ext: &str| href.is_asset() && href.url.ends_with(ext);
    let out = match rel {
        LinkRel::Stylesheet => {
            assert!(
                asset(".css"),
                "link: a style sheet is a .css asset: {href:?}"
            );
            format!("<link rel=\"stylesheet\" href=\"{url}\">")
        }
        LinkRel::FontPreload => {
            assert!(asset(".woff2"), "link: a font is a .woff2 asset: {href:?}");
            format!(
                "<link rel=\"preload\" href=\"{url}\" as=\"font\" type=\"font/woff2\" crossorigin>"
            )
        }
        LinkRel::Alternate(mime) => {
            assert!(
                matches!(href.kind, Kind::Internal | Kind::Absolute),
                "link: an alternate is an internal or absolute href: {href:?}"
            );
            let mime = match mime {
                Mime::Json => "application/json",
                Mime::Markdown => "text/markdown",
            };
            format!("<link rel=\"alternate\" type=\"{mime}\" href=\"{url}\">")
        }
    };
    Html(out)
}

/// `<link rel="icon" href="data:,">`: no favicon request.
pub(crate) fn blank_icon() -> Html {
    Html("<link rel=\"icon\" href=\"data:,\">".to_string())
}

/// The Content-Security-Policy every page carries (Ruling S19), the run-time backstop to the
/// build-time script scan. Each directive, and why:
/// - `default-src 'none'`: nothing loads unless a directive below allows it.
/// - `script-src 'self'`: the site's own `assets/*.js`; no inline script runs and nothing is
///   evaluated from a string (the JSON data block is `application/json`, never run).
/// - `style-src 'self'`: `style.css` and the generated `accent.css`; no `<style>`, no `style=`.
/// - `img-src 'self' data:`: the blank favicon is `data:,` (charts are inline SVG markup).
/// - `font-src 'self'`: Instrument Sans, `assets/instrument-sans.woff2`.
/// - `connect-src 'self'`: `state.json` and `diffs/…`, fetched from this site.
/// - `base-uri 'none'`, `form-action 'none'`: no `<base>` can move relative links, and no form
///   (the attempts filter is one) can submit anywhere.
///
/// It does not stop navigation: a script that could run could still send the page elsewhere,
/// which is what the scan and the scripts' own checks are for. Nor does it limit what a
/// running script does to its own page (rewrite it, `alert`, set `window.name`).
///
/// Delivered as a `<meta>` (the site is static files), so the directives a meta policy
/// ignores are absent: `frame-ancestors` (any site may frame a page), `report-uri` /
/// `report-to` (a violation is not reported) and `sandbox`.
///
/// `'self'` is the origin a page is served from. `404.html` links its style sheets absolutely
/// under `--base-url`, so a site served from another origin gets an unstyled 404 page (its
/// text and links still work).
pub(crate) const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
     img-src 'self' data:; font-src 'self'; connect-src 'self'; base-uri 'none'; \
     form-action 'none'";

/// `<meta http-equiv="Content-Security-Policy" content="…">` with [`CSP`]: fixed text, the
/// first thing after the charset in every page's `<head>`.
pub(crate) fn csp_meta() -> Html {
    Html(format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"{CSP}\">"
    ))
}

/// The accent colours as `assets/accent.css`: three numbers each, in fixed CSS. Linked after
/// `style.css`, so it overrides the style sheet's default accent. The dark accent is for
/// screens only, as style.css's dark tokens are: a page prints light, so a printed page never
/// gets the pale dark-scheme accent on white paper.
pub(crate) fn accent_css(light: Rgb, dark: Rgb) -> String {
    let hex = |Rgb([r, g, b]): Rgb| format!("#{r:02x}{g:02x}{b:02x}");
    let (l, d) = (hex(light), hex(dark));
    format!(
        ":root{{--accent:{l}}}\n\
         @media screen and (prefers-color-scheme: dark){{:root:not([data-theme=light]){{--accent:{d}}}}}\n\
         @media screen{{:root[data-theme=dark]{{--accent:{d}}}}}\n"
    )
}

/// Data for the page's scripts, as `<script id="…" type="application/json">`. Every `<`, `>`
/// and `&` in the JSON text is written as the JSON escape `\u003c`, `\u003e` or `\u0026`
/// (six ASCII characters each, which `JSON.parse` reads back as the character), so no
/// string in it can close the element or open a comment. The one inline script; anything
/// small goes in `data-*` attributes instead.
pub(crate) fn json_script(id: &'static str, v: &Value) -> Html {
    assert!(is_ident(id) && !id.contains(' '), "json_script: id {id:?}");
    let json = serde_json::to_string(v)
        .unwrap_or_else(|_| "null".to_string())
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026");
    Html(format!(
        "<script id=\"{id}\" type=\"application/json\">{json}</script>"
    ))
}

/// A GitHub repository, `owner/name`, by the same rule as `site.toml`'s `repo`.
#[derive(Clone, Debug)]
pub(crate) struct Repo(String);

impl Repo {
    /// `site.toml`'s rule, and a name that is not `.` or `..` (GitHub refuses those too).
    pub fn parse(s: &str) -> Option<Repo> {
        (super::config::is_repo(s) && !s.ends_with("/.") && !s.ends_with("/.."))
            .then(|| Repo(s.to_string()))
    }
}

/// Where an `Href` came from, which decides where it may be used.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Asset,
    /// An asset under the site's `--base-url`, for `404.html` only (served at any depth).
    AbsoluteAsset,
    Internal,
    Absolute,
    GitHub,
    Fragment,
}

/// A URL that passed the allowlist. Only the constructors below make one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Href {
    url: String,
    kind: Kind,
}

const GITHUB: &str = "https://github.com/";
/// Longest path `internal`, `blob` and `absolute` take, in bytes.
const MAX_PATH: usize = 512;
/// Deepest page `internal` and `asset` link from.
const MAX_DEPTH: usize = 16;
/// The kinds of file `cb` ships under `assets/`.
const ASSET_EXTS: [&str; 3] = [".css", ".js", ".woff2"];

/// A relative path made of `ok` bytes, at most `MAX_PATH` long, not starting with `/`, with no
/// empty segment and no segment that ends with `.` (so no `.` or `..`).
fn is_path(path: &str, ok: impl Fn(u8) -> bool) -> bool {
    (1..=MAX_PATH).contains(&path.len())
        && path.bytes().all(ok)
        && path
            .split('/')
            .all(|seg| !seg.is_empty() && !seg.ends_with('.'))
}

fn internal_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'/' | b'-')
}

impl Href {
    fn new(url: String, kind: Kind) -> Href {
        Href { url, kind }
    }

    /// A file `cb` ships, named in its source: `assets/<path>` ending in `.css`, `.js` or
    /// `.woff2`, by `internal`'s path rule, seen from a page `depth` dirs deep. The only kind
    /// `script` and `link` (style sheet, font) accept. Panics, in every build, on anything else.
    pub fn asset(path: &'static str, depth: usize) -> Href {
        assert!(
            path.starts_with("assets/")
                && is_path(path, internal_byte)
                && ASSET_EXTS.iter().any(|e| path.ends_with(e))
                && depth <= MAX_DEPTH,
            "Href::asset: {path:?}"
        );
        Href::new(format!("{}{path}", "../".repeat(depth)), Kind::Asset)
    }

    /// `asset`'s file under the site's `--base-url` (checked as `absolute` checks it):
    /// `https://<host>/<prefix>/assets/style.css`. For `404.html`, which GitHub Pages serves
    /// at any depth, so a relative asset would not resolve. The path is `cb`'s own, never
    /// data; `script` and `link` (style sheet, font) accept it like `asset`. Panics on a path
    /// `asset` refuses; None when the base URL is refused.
    pub fn absolute_asset(base_url: &str, path: &'static str) -> Option<Href> {
        let rel = Href::asset(path, 0);
        let base = super::base_url(base_url).ok()?;
        (!base.contains('@')).then(|| Href::new(format!("{base}/{}", rel.url), Kind::AbsoluteAsset))
    }

    fn is_asset(&self) -> bool {
        matches!(self.kind, Kind::Asset | Kind::AbsoluteAsset)
    }

    /// A path from the site root ("aiken-lms/s/x.html", "feeds/x.json"), seen from a page
    /// `depth` dirs deep. Some only if every char is `[a-z0-9._/-]`, no segment is "" "." or
    /// ".." (nor ends with "."), and it doesn't start with "/".
    pub fn internal(path: &str, depth: usize) -> Option<Href> {
        (depth <= MAX_DEPTH && is_path(path, internal_byte))
            .then(|| Href::new(format!("{}{path}", "../".repeat(depth)), Kind::Internal))
    }

    #[allow(dead_code)] // wired in Task 10
    pub fn pr(repo: &Repo, n: u64) -> Href {
        Href::new(format!("{GITHUB}{}/pull/{n}", repo.0), Kind::GitHub)
    }

    /// 40 lower-case hex digits only (git's own spelling).
    #[allow(dead_code)] // wired in Task 10
    pub fn commit(repo: &Repo, sha: &str) -> Option<Href> {
        (sha.len() == 40
            && sha
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')))
        .then(|| Href::new(format!("{GITHUB}{}/commit/{sha}", repo.0), Kind::GitHub))
    }

    /// `^[A-Za-z0-9-]{1,39}$`
    #[allow(dead_code)] // wired in Task 10
    pub fn user(login: &str) -> Option<Href> {
        ((1..=39).contains(&login.len())
            && login
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .then(|| Href::new(format!("{GITHUB}{login}"), Kind::GitHub))
    }

    /// A file on the repository's `main` branch; the path as in `internal`, upper case allowed.
    pub fn blob(repo: &Repo, path: &str) -> Option<Href> {
        is_path(path, |b| internal_byte(b) || b.is_ascii_uppercase())
            .then(|| Href::new(format!("{GITHUB}{}/blob/main/{path}", repo.0), Kind::GitHub))
    }

    /// A `site.toml` link, by `config::is_link` (the rule `site.toml` is loaded with).
    pub fn github(url: &str) -> Option<Href> {
        super::config::is_link(url).then(|| Href::new(url.to_string(), Kind::GitHub))
    }

    /// `path` (as in `internal`) under the site's `--base-url`, checked again here by
    /// `pages::base_url` (http or https with a host, no credentials, query, fragment or
    /// invisible character), and with no `@` anywhere in it.
    pub fn absolute(base_url: &str, path: &str) -> Option<Href> {
        let base = super::base_url(base_url).ok()?;
        (!base.contains('@') && is_path(path, internal_byte))
            .then(|| Href::new(format!("{base}/{path}"), Kind::Absolute))
    }

    /// An internal page's section: `<path>#<id>`, `id` a fixed section name. Panics, in every
    /// build, if `id` is not `[A-Za-z][A-Za-z0-9-]*`.
    pub fn internal_at(path: &str, depth: usize, id: &'static str) -> Option<Href> {
        assert!(name_at(id) == Some(id), "Href::internal_at: {id:?}");
        let h = Href::internal(path, depth)?;
        Some(Href::new(format!("{}#{id}", h.url), Kind::Internal))
    }

    /// `#id` on the same page, for an id written in `cb`'s source. Panics, in every build, if
    /// `id` is not `[A-Za-z][A-Za-z0-9-]*`.
    pub fn fragment(id: &'static str) -> Href {
        assert!(name_at(id) == Some(id), "Href::fragment: {id:?}");
        Href::new(format!("#{id}"), Kind::Fragment)
    }

    /// `#id` for an id made at run time (e.g. `f3` for the fourth file of a diff): Some only
    /// if `id` is `[A-Za-z][A-Za-z0-9_-]*`, at most 100 bytes.
    #[allow(dead_code)] // wired in Tasks 9-11 (run-time anchors)
    pub fn fragment_id(id: &str) -> Option<Href> {
        let b = id.as_bytes();
        (b.len() <= 100
            && b.first().is_some_and(u8::is_ascii_alphabetic)
            && b.iter()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
        .then(|| Href::new(format!("#{id}"), Kind::Fragment))
    }

    pub fn as_str(&self) -> &str {
        &self.url
    }
}

// ---- Tables ----
//
// Every table opens with a `<caption>`. A `stack` table is one the style sheet turns into
// labelled blocks on a phone (`display: block` on its rows and cells), which makes some
// browsers (Safari) stop reading it as a table; so its parts carry the ARIA table roles, and
// only these builders make them. Each cell's `data-label` is its column's heading, which the
// style sheet shows before the value with alternative text `""`, so it is not read a second
// time beside the column header.

/// `<caption>`; `class="vh"` (read, not shown) when the section's heading already says it.
pub(crate) fn caption(body: Html, shown: bool) -> Html {
    if shown {
        el("caption", &[], body)
    } else {
        el("caption", &[("class", "vh")], body)
    }
}

/// A table too wide for a phone that keeps its layout: [`table_wrap`] named `name` around
/// `<table class="<class>">`, then `name` as its (read, not shown) caption, then `rest`.
pub(crate) fn wrapped_table(class: &str, name: &'static str, rest: Html) -> Html {
    let mut t = caption(text(name), false);
    t.push(rest);
    table_wrap(name, el("table", &[("class", class)], t))
}

/// `<div class="table-wrap">` around a table, so it scrolls sideways inside the column
/// rather than changing its own `display`. The box takes keyboard focus (`tabindex="0"`), so
/// arrow keys scroll a table that holds no link, and as a `region` it is named from `name`,
/// fixed text from `cb` (the table's caption), never submission text.
pub(crate) fn table_wrap(name: &'static str, table: Html) -> Html {
    let label = format!("{name}, scrolls sideways");
    el(
        "div",
        &[
            ("class", "table-wrap"),
            ("tabindex", "0"),
            ("role", "region"),
            ("aria-label", &label),
        ],
        table,
    )
}

/// [`table_wrap`] for a table of which a page may have several alike (a submission's runs):
/// the region is named by the table's own caption, `aria-labelledby` its id, so every region
/// on the page has a distinct name.
pub(crate) fn table_wrap_by(caption_id: &str, table: Html) -> Html {
    el(
        "div",
        &[
            ("class", "table-wrap"),
            ("tabindex", "0"),
            ("role", "region"),
            ("aria-labelledby", caption_id),
        ],
        table,
    )
}

/// `<table class="<class> stack" role="table">`: `caption`, a head row of `cols` (from
/// [`stack_col`]) and `rows` (from [`stack_row`]).
pub(crate) fn stack_table(class: &str, caption: Html, cols: Html, rows: Html) -> Html {
    let class = format!("{class} stack");
    let mut t = caption;
    t.push(el(
        "thead",
        &[("role", "rowgroup")],
        el("tr", &[("role", "row")], cols),
    ));
    t.push(el("tbody", &[("role", "rowgroup")], rows));
    el("table", &[("class", &class), ("role", "table")], t)
}

/// A column heading of a `stack` table.
pub(crate) fn stack_col(heading: Html) -> Html {
    el("th", &[("scope", "col"), ("role", "columnheader")], heading)
}

/// A row of a `stack` table, with the row's own attributes (`data-status`, …).
pub(crate) fn stack_row(attrs: &[(&'static str, &str)], cells: Html) -> Html {
    let mut attrs = attrs.to_vec();
    attrs.push(("role", "row"));
    el("tr", &attrs, cells)
}

/// The heading cell that starts a row of a `stack` table.
pub(crate) fn stack_row_head(body: Html) -> Html {
    el("th", &[("scope", "row"), ("role", "rowheader")], body)
}

/// A cell of a `stack` table: `label` is its column's heading; `class` is `""` or `"num"`.
pub(crate) fn stack_cell(label: &str, class: &'static str, body: Html) -> Html {
    let mut attrs = vec![("role", "cell"), ("data-label", label)];
    if !class.is_empty() {
        attrs.insert(0, ("class", class));
    }
    el("td", &attrs, body)
}

/// A `stack` table's one row when it has none: a cell across all `cols` columns.
pub(crate) fn stack_note_row(cols: usize, body: Html) -> Html {
    let n = cols.to_string();
    stack_row(&[], el("td", &[("role", "cell"), ("colspan", &n)], body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::config::Rgb;
    use crate::pages::fixture::{HOSTILE_NOTES, HOSTILE_SUMMARY, LONG_TOKEN_LEN};

    #[test]
    fn html_escapes_and_links_only_through_the_allowlist() {
        assert_eq!(
            text("<a href=\"x\">&'").as_str(),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
        assert_eq!(untrusted("a\u{202E}<b>").as_str(), "<bdi>a&lt;b&gt;</bdi>");
        assert_eq!(
            visible("x\u{202E}y").as_str(),
            "x<span class=\"inv\" title=\"U+202E\">U+202E</span>y"
        );
        assert_eq!(
            el("td", &[("data-label", "\"><script>")], text("v")).as_str(),
            "<td data-label=\"&quot;&gt;&lt;script&gt;\">v</td>"
        );
        assert_eq!(
            Href::internal("aiken-lms/s/alice-x.html", 2)
                .unwrap()
                .as_str(),
            "../../aiken-lms/s/alice-x.html"
        );
        assert_eq!(
            Href::internal("index.html", 0).unwrap().as_str(),
            "index.html"
        );
        for bad in [
            "/etc",
            "../x",
            "a/../b",
            "a//b",
            "javascript:alert(1)",
            "A.html",
            "a b",
            "a?b",
            "",
        ] {
            assert_eq!(Href::internal(bad, 1), None, "{bad}");
        }
        let repo = Repo::parse("Ryun1/cardano-pq-challenges").unwrap();
        assert_eq!(
            Href::pr(&repo, 7).as_str(),
            "https://github.com/Ryun1/cardano-pq-challenges/pull/7"
        );
        assert_eq!(Href::commit(&repo, "HEAD"), None);
        assert_eq!(
            Href::user("alice").unwrap().as_str(),
            "https://github.com/alice"
        );
        for bad in ["a/b", "javascript:x", "", "x\u{202E}"] {
            assert_eq!(Href::user(bad), None, "{bad}");
        }
        assert_eq!(Href::github("javascript:alert(1)"), None);
        assert_eq!(Href::github("https://github.com.evil.io/x"), None);
        assert_eq!(
            Href::absolute("https://ryun1.github.io/pq/", "aiken-lms/index.html")
                .unwrap()
                .as_str(),
            "https://ryun1.github.io/pq/aiken-lms/index.html"
        );
        assert_eq!(Href::absolute("javascript:x", "a"), None);
        assert_eq!(a(None, text("t")).as_str(), "<span>t</span>");
        assert!(Repo::parse("a/b/c").is_none());
    }

    const MARKER_LEN: usize = 46;

    /// Undoes `escape`; None if the text holds a raw `< > " '` or an `&` that `escape` did not write.
    fn unescape(s: &str) -> Option<String> {
        let mut out = String::new();
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            if c == '&' {
                let (ent, ch) = [
                    ("&amp;", '&'),
                    ("&lt;", '<'),
                    ("&gt;", '>'),
                    ("&quot;", '"'),
                    ("&#39;", '\''),
                ]
                .into_iter()
                .find(|(e, _)| rest.starts_with(e))?;
                out.push(ch);
                rest = &rest[ent.len()..];
            } else if matches!(c, '<' | '>' | '"' | '\'') {
                return None;
            } else {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        Some(out)
    }

    /// Reads `visible`'s output back into the text it was given.
    fn unvisible(s: &str) -> Option<String> {
        let mut out = String::new();
        let mut rest = s;
        while !rest.is_empty() {
            match rest.find("<span class=\"inv\" title=\"U+") {
                Some(0) => {
                    let code = rest.get(27..31)?;
                    let marker = format!("<span class=\"inv\" title=\"U+{code}\">U+{code}</span>");
                    if !rest.starts_with(&marker) {
                        return None;
                    }
                    let c = char::from_u32(u32::from_str_radix(code, 16).ok()?)?;
                    if !is_invisible(c) || c == '\t' {
                        return None;
                    }
                    out.push(c);
                    rest = &rest[marker.len()..];
                }
                Some(i) => {
                    out.push_str(&unescape(&rest[..i])?);
                    rest = &rest[i..];
                }
                None => {
                    out.push_str(&unescape(rest)?);
                    rest = "";
                }
            }
        }
        Some(out)
    }

    /// What `untrusted` and attribute values keep of `s`: whitespace controls as one space each,
    /// other invisible characters dropped.
    fn spaced_ref(s: &str) -> String {
        s.chars()
            .map(|c| match c {
                '\n' | '\r' | '\t' | '\u{2028}' | '\u{2029}' | '\u{85}' => ' ',
                c => c,
            })
            .filter(|c| !is_invisible(*c))
            .collect()
    }

    /// Deterministic strings over a hostile alphabet (no new dependency for property tests).
    fn hostile_strings() -> Vec<String> {
        const ALPHABET: [char; 26] = [
            '<', '>', '"', '\'', '&', '/', '=', ';', '#', ':', 'a', 'Z', '0', ' ', '\t', '\n',
            '\r', '\0', '\u{202E}', '\u{200B}', '\u{FEFF}', '\u{0085}', '\u{2028}', '\\', 'é',
            '日',
        ];
        let mut seed: u64 = 0x5eed;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize
        };
        (0..2000)
            .map(|_| {
                let n = next() % 24;
                (0..n).map(|_| ALPHABET[next() % ALPHABET.len()]).collect()
            })
            .collect()
    }

    #[test]
    fn escaped_output_reparses_to_its_input() {
        let mut inputs = hostile_strings();
        inputs.extend(
            [
                HOSTILE_SUMMARY,
                HOSTILE_NOTES,
                "",
                "&amp;",
                "&#x202E;",
                "\\uD800",
            ]
            .map(String::from),
        );
        for s in &inputs {
            assert_eq!(
                unescape(text(s).as_str()).as_deref(),
                Some(s.as_str()),
                "text {s:?}"
            );
            let u = untrusted(s);
            let inner = u
                .as_str()
                .strip_prefix("<bdi>")
                .and_then(|x| x.strip_suffix("</bdi>"))
                .unwrap();
            assert_eq!(unescape(inner), Some(spaced_ref(s)), "untrusted {s:?}");
            assert!(!inner.chars().any(is_invisible), "untrusted {s:?}");
            assert_eq!(untrusted_plain(s).as_str(), inner, "untrusted_plain {s:?}");
            // `visible` takes one line: callers split on '\n' first.
            for line in s.split('\n') {
                let v = visible(line);
                assert_eq!(
                    unvisible(v.as_str()).as_deref(),
                    Some(line),
                    "visible {line:?}"
                );
                assert!(
                    !v.as_str().chars().any(|c| is_invisible(c) && c != '\t'),
                    "visible {line:?}"
                );
            }
            let e = el("td", &[("data-label", s), ("title", s)], untrusted(s));
            let rest = e.as_str().strip_prefix("<td data-label=\"").unwrap();
            let (label, rest) = rest.split_once('"').unwrap();
            let (title, rest) = rest
                .strip_prefix(" title=\"")
                .unwrap()
                .split_once('"')
                .unwrap();
            assert_eq!(unescape(label), Some(spaced_ref(s)), "el {s:?}");
            assert_eq!(unescape(title), Some(spaced_ref(s)), "el {s:?}");
            assert_eq!(rest, format!(">{u}</td>"), "el {s:?}");
        }
    }

    #[test]
    fn hostile_fixture_text_stays_text() {
        let notes = Html::concat(HOSTILE_NOTES.split('\n').map(visible));
        for h in [
            untrusted(HOSTILE_SUMMARY),
            text(HOSTILE_SUMMARY),
            notes.clone(),
        ] {
            for bad in ["<img", "<script", "</pre"] {
                assert!(!h.as_str().contains(bad), "{bad}");
            }
        }
        // `text` is for trusted text and keeps what it is given; the other two drop or mark bidi.
        assert!(!untrusted(HOSTILE_SUMMARY).as_str().contains('\u{202E}'));
        assert!(!notes.as_str().contains('\u{202E}'));
        assert!(untrusted(HOSTILE_SUMMARY)
            .as_str()
            .contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert!(untrusted(HOSTILE_SUMMARY)
            .as_str()
            .ends_with(&format!("{}</bdi>", "A".repeat(LONG_TOKEN_LEN))));
        assert!(notes
            .as_str()
            .contains("&lt;/pre&gt;&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(notes
            .as_str()
            .contains("see <span class=\"inv\" title=\"U+202E\">U+202E</span>txt.exe"));
    }

    #[test]
    fn untrusted_cannot_close_its_bdi() {
        assert_eq!(
            untrusted("</bdi><script>").as_str(),
            "<bdi>&lt;/bdi&gt;&lt;script&gt;</bdi>"
        );
        assert_eq!(
            untrusted("\u{2066}</bdi>\u{2069}").as_str(),
            "<bdi>&lt;/bdi&gt;</bdi>"
        );
        assert_eq!(untrusted("").as_str(), "<bdi></bdi>");
        assert_eq!(untrusted("&#x202E;x").as_str(), "<bdi>&amp;#x202E;x</bdi>");
    }

    #[test]
    fn whitespace_controls_become_spaces() {
        assert_eq!(
            untrusted("line one\nline two").as_str(),
            "<bdi>line one line two</bdi>"
        );
        assert_eq!(
            untrusted("a\r\nb\tc\u{2028}d\u{2029}e\u{85}f\u{200B}g").as_str(),
            "<bdi>a  b c d e fg</bdi>"
        );
        assert_eq!(untrusted_plain("<t>\nx\u{202E}").as_str(), "&lt;t&gt; x");
        assert_eq!(
            el("p", &[("title", "a\nb\u{202E}")], Html::default()).as_str(),
            "<p title=\"a b\"></p>"
        );
    }

    #[test]
    fn visible_marks_every_invisible_character_but_tab() {
        let m = |code: &str| format!("<span class=\"inv\" title=\"U+{code}\">U+{code}</span>");
        assert_eq!(visible("\u{202E}").as_str(), m("202E"));
        assert_eq!(
            visible("é\u{200B}日\u{FEFF}").as_str(),
            format!("é{}日{}", m("200B"), m("FEFF"))
        );
        assert_eq!(visible("x\0").as_str(), format!("x{}", m("0000")));
        assert_eq!(
            visible("\u{0085}\u{2029}\r").as_str(),
            format!("{}{}{}", m("0085"), m("2029"), m("000D"))
        );
        assert_eq!(visible("\tif x {\t").as_str(), "\tif x {\t");
        // Escaped spellings of characters stay text: the browser never decodes them.
        assert_eq!(
            visible("&#x202E;\\uD800&#xD800;").as_str(),
            "&amp;#x202E;\\uD800&amp;#xD800;"
        );
        assert_eq!(visible("<'\">").as_str(), "&lt;&#39;&quot;&gt;");
        assert_eq!(m("0000").len(), MARKER_LEN);
        // Worst case: one-byte control characters, MARKER_LEN times the input.
        let worst = "\0".repeat(4096);
        assert_eq!(visible(&worst).as_str().len(), MARKER_LEN * worst.len());
        let all: String = (0..=0x10FFFFu32)
            .filter_map(char::from_u32)
            .filter(|c| is_invisible(*c) && !matches!(c, '\t' | '\n'))
            .collect();
        // A tag character (U+E0000–E007F, four bytes) takes a marker two bytes longer: still
        // under MARKER_LEN times its own length.
        let long = all.chars().filter(|c| u32::from(*c) > 0xFFFF).count();
        assert_eq!(long, 0x80);
        assert_eq!(
            visible(&all).as_str().len(),
            MARKER_LEN * all.chars().count() + 2 * long
        );
        assert!(visible("\u{E0041}").as_str().contains(">U+E0041<"));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn visible_takes_one_line_in_debug() {
        assert!(std::panic::catch_unwind(|| visible("a\nb")).is_err());
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn visible_marks_a_newline_in_release() {
        assert_eq!(
            visible("a\nb").as_str(),
            "a<span class=\"inv\" title=\"U+000A\">U+000A</span>b"
        );
    }

    #[test]
    fn html_values_join_and_display() {
        let mut h = Html::default();
        assert!(h.is_empty());
        h.push(lit("<p>"));
        h.push(text("a&b"));
        assert_eq!(
            Html::concat([h.clone(), lit("</p>")]).to_string(),
            "<p>a&amp;b</p>"
        );
        assert_eq!(format!("{h}"), "<p>a&amp;b");
    }

    /// Runs `f` and says whether it panicked (both build profiles: these are `assert!`s).
    fn panics<T>(f: impl FnOnce() -> T + std::panic::UnwindSafe) -> bool {
        std::panic::catch_unwind(f).is_err()
    }

    #[test]
    fn lit_takes_complete_markup_only() {
        for ok in [
            "",
            "plain words &amp; &mdash; > ok",
            "<!doctype html>",
            "<!DOCTYPE html><html lang=\"en\">",
            "<p>",
            "</p>",
            "<p class=\"a b\">x</p>",
            "<details open><summary>All</summary>",
            "<button type=\"button\" class=\"copy\" data-copy=\"enter-cmds\" hidden>Copy</button>",
            "<svg viewBox=\"0 0 10 10\" preserveAspectRatio=\"none\" role=\"img\" aria-label=\"x\">",
            "<rect x=\"1\" y=\"2\" width=\"3\" height=\"4\" fill=\"var(--accent)\" stroke=\"none\"/>",
            "<path d=\"M0 0L1.5 -2\" fill=\"#fff\" stroke=\"currentColor\" stroke-width=\"1\"/>",
            "<br/>",
            "<rect x=\"1\"/>",
            "<form class=\"filters\" hidden>",
            "<input type=\"search\" name=\"q\" placeholder=\"Filter\" autocomplete=\"off\">",
            "<label for=\"q\">Find</label>",
            "<select name=\"by\"><optgroup label=\"People\"><option value=\"x\" selected>",
            "<p>aaaaaaaaaaaé</p>",
            "<p>abcdefghijk—</p>",
            "<p title=\"≥ 1.3553 — ok\">−2 …</p>",
            "<meta charset=\"utf-8\">",
            "<th scope=\"col\">",
        ] {
            assert!(!panics(|| lit(ok)), "{ok:?}");
        }
        // The reviewer's splices, and the other ways a literal can leave a context open.
        for bad in [
            "<script>var a=\"",
            "\";</script>",
            "<script>",
            "<style>",
            "</style>",
            "<td class=",
            "<td class=\"",
            "<a href=\"",
            "<a href=\"x\">",
            "<p title=\"",
            "<p",
            "<p class=\"x\"",
            "<!-- ",
            "<p onclick=\"x\">",
            "<p OnClick=\"x\">",
            "<p style=\"x\">",
            "<p class=x>",
            "<p class='x'>",
            "<p class=\"a\"class=\"b\">",
            "<p class=\"a\" class=\"b\">",
            "a < b",
            "<",
            "</",
            "</p",
            "<svg><use href=\"#x\"/></svg>",
            "<rect fill=\"url(#x)\"/>",
            "<meta http-equiv=\"refresh\" content=\"0\">",
            "<link rel=\"stylesheet\">",
            "<img src=\"x\">",
            "<iframe>",
            "<marquee>",
            "<p id=\"a&quot;b\">",
            "<?xml?>",
            "<?xml",
            "<!doctype html",
            // Comments are refused outright: browsers also close one at `<!-->` and `--!>`.
            "<!--><script>alert(1)</script>-->",
            "<!-- --!><script>alert(1)</script> -->",
            "<!--><p title=\"-->",
            "<!---->",
            "<!-- a comment --><br>",
            "<![CDATA[",
            "<p><!doctype html>",
            "<!doctype html><!doctype html>",
            " <!doctype html>",
            // `/>` closes only void and SVG elements.
            "<div/>",
            "<p class=\"x\"/>",
            "<title/>",
            // Stricter than a browser (kept): no space before `>` in an end tag, no tab or CR
            // between attributes.
            "</p >",
            "<p\tclass=\"x\">",
            "<p\rclass=\"x\">",
            // Value rules are part of `lit`'s check (its text is static).
            "<input type=\"submit\">",
            "<form action=\"x\">",
            "<form method=\"post\">",
        ] {
            assert!(panics(|| lit(bad)), "{bad:?}");
        }
    }

    #[test]
    fn el_quotes_every_value_and_allows_svg_names() {
        assert_eq!(el("p", &[], Html::default()).as_str(), "<p></p>");
        assert_eq!(
            el("details", &[("open", "")], text("x")).as_str(),
            "<details open=\"\">x</details>"
        );
        assert_eq!(
            el(
                "svg",
                &[("viewBox", "0 0 1 1"), ("preserveAspectRatio", "none")],
                Html::default()
            )
            .as_str(),
            "<svg viewBox=\"0 0 1 1\" preserveAspectRatio=\"none\"></svg>"
        );
        assert_eq!(
            el(
                "meta",
                &[("name", "description"), ("content", "a\"b\u{202E}\n")],
                Html::default()
            )
            .as_str(),
            "<meta name=\"description\" content=\"a&quot;b \">"
        );
        assert_eq!(
            el("td", &[("data-x", "' onmouseover='x")], Html::default()).as_str(),
            "<td data-x=\"&#39; onmouseover=&#39;x\"></td>"
        );
        assert_eq!(
            el(
                "circle",
                &[("fill", "#5b3fd1"), ("r", "2")],
                Html::default()
            )
            .as_str(),
            "<circle fill=\"#5b3fd1\" r=\"2\"></circle>"
        );
        assert_eq!(ident("alice-x"), Some("alice-x"));
        for bad in ["", "a\"b", "a<b", "a\u{202E}", "a:b", "a.b"] {
            assert_eq!(ident(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn el_takes_only_allowlisted_names_and_values() {
        let refused: [(&'static str, &'static str, &'static str); 23] = [
            ("x y", "id", "a"),
            ("", "id", "a"),
            ("P", "id", "a"),
            ("script", "id", "a"),
            ("style", "id", "a"),
            ("iframe", "id", "a"),
            ("link", "id", "a"),
            ("marquee", "id", "a"),
            ("use", "id", "a"),
            ("p", "on click", "a"),
            ("p", "onclick", "a"),
            ("p", "style", "a"),
            ("a", "href", "a"),
            ("p", "src", "a"),
            ("link", "imagesrcset", "a"),
            ("p", "attributionsrc", "a"),
            ("p", "x:y", "a"),
            ("p", "data-", "a"),
            ("p", "viewBox", "0 0 1 1"),
            ("form", "action", "x"),
            ("form", "method", "post"),
            ("form", "target", "_blank"),
            ("input", "src", "x"),
        ];
        for (tag, attr, value) in refused {
            assert!(
                panics(|| el(tag, &[(attr, value)], Html::default())),
                "<{tag} {attr}={value:?}>"
            );
        }
        assert!(panics(|| el(
            "p",
            &[("id", "a"), ("id", "b")],
            Html::default()
        )));
        assert!(panics(|| el("br", &[], text("x"))));
        assert!(panics(|| Href::fragment("a b")));
    }

    #[test]
    fn urls_come_only_from_an_href_of_the_right_kind() {
        let gh = Href::github("https://github.com/a/b?x='&y").unwrap();
        assert_eq!(
            a(Some(&gh), text("t")).as_str(),
            "<a href=\"https://github.com/a/b?x=&#39;&amp;y\" rel=\"noopener noreferrer\">t</a>"
        );
        let local = Href::internal("index.html", 1).unwrap();
        assert_eq!(
            a(Some(&local), lit("hub")).as_str(),
            "<a href=\"../index.html\">hub</a>"
        );
        assert_eq!(
            a_attrs(
                Some(&Href::fragment("main")),
                &[("class", "skip")],
                text("Skip")
            )
            .as_str(),
            "<a href=\"#main\" class=\"skip\">Skip</a>"
        );
        assert_eq!(
            a_attrs(None, &[("class", "who")], text("x")).as_str(),
            "<span class=\"who\">x</span>"
        );
        let js = Href::asset("assets/lib.js", 2);
        assert_eq!(js.as_str(), "../../assets/lib.js");
        assert_eq!(
            script(&js).as_str(),
            "<script src=\"../../assets/lib.js\" defer></script>"
        );
        assert_eq!(
            link(LinkRel::Stylesheet, &Href::asset("assets/style.css", 1)).as_str(),
            "<link rel=\"stylesheet\" href=\"../assets/style.css\">"
        );
        assert_eq!(
            link(LinkRel::FontPreload, &Href::asset("assets/instrument-sans.woff2", 0)).as_str(),
            "<link rel=\"preload\" href=\"assets/instrument-sans.woff2\" as=\"font\" type=\"font/woff2\" crossorigin>"
        );
        assert_eq!(
            link(
                LinkRel::Alternate(Mime::Json),
                &Href::internal("challenges.json", 1).unwrap()
            )
            .as_str(),
            "<link rel=\"alternate\" type=\"application/json\" href=\"../challenges.json\">"
        );
        assert_eq!(
            link(
                LinkRel::Alternate(Mime::Markdown),
                &Href::absolute("https://x.io/pq", "agent.md").unwrap()
            )
            .as_str(),
            "<link rel=\"alternate\" type=\"text/markdown\" href=\"https://x.io/pq/agent.md\">"
        );
        assert_eq!(blank_icon().as_str(), "<link rel=\"icon\" href=\"data:,\">");
        let abs = Href::absolute("http://localhost:8001", "index.html").unwrap();
        assert_eq!(abs.as_str(), "http://localhost:8001/index.html");
        assert!(a(Some(&abs), Html::default())
            .as_str()
            .contains("rel=\"noopener noreferrer\""));
        assert_eq!(Href::fragment("attempts").as_str(), "#attempts");

        // A run-time href never loads as a script, a style sheet or a font.
        let diff = Href::internal("diffs/t/mallory-xss.patch", 2).unwrap();
        let user = Href::user("mallory").unwrap();
        for h in [&diff, &user, &gh, &abs, &local] {
            assert!(panics(|| script(h)), "{h:?}");
            assert!(panics(|| link(LinkRel::Stylesheet, h)), "{h:?}");
            assert!(panics(|| link(LinkRel::FontPreload, h)), "{h:?}");
        }
        assert!(panics(|| link(LinkRel::Alternate(Mime::Json), &user)));
        assert!(panics(|| link(LinkRel::Alternate(Mime::Json), &js)));
        assert!(panics(|| script(&Href::asset("assets/style.css", 0))));
        assert!(panics(|| link(LinkRel::Stylesheet, &js)));
        // 404.html's assets: absolute under the base URL, by asset's own path rule.
        let css = Href::absolute_asset("https://x.io/pq/", "assets/style.css").unwrap();
        assert_eq!(
            link(LinkRel::Stylesheet, &css).as_str(),
            "<link rel=\"stylesheet\" href=\"https://x.io/pq/assets/style.css\">"
        );
        let abs_js = Href::absolute_asset("http://localhost", "assets/lib.js").unwrap();
        assert_eq!(
            script(&abs_js).as_str(),
            "<script src=\"http://localhost/assets/lib.js\" defer></script>"
        );
        assert!(panics(|| link(LinkRel::Stylesheet, &abs_js)));
        assert!(panics(|| link(LinkRel::Alternate(Mime::Json), &css)));
        assert_eq!(
            Href::absolute_asset("javascript:x", "assets/style.css"),
            None
        );
        assert_eq!(
            Href::absolute_asset("https://u@x.io", "assets/style.css"),
            None
        );
        assert!(panics(|| Href::absolute_asset(
            "https://x.io",
            "diffs/x.js"
        )));
        for bad in [
            "diffs/t/x.js",
            "assets/x.patch",
            "assets/x.html",
            "assets/../diffs/x.js",
            "x.js",
            "assets/",
            "/assets/x.js",
            "assets/X.js",
        ] {
            assert!(panics(|| Href::asset(bad, 0)), "{bad:?}");
        }
        assert!(panics(|| a_attrs(
            Some(&local),
            &[("rel", "opener")],
            Html::default()
        )));
    }

    #[test]
    fn style_and_script_data_come_from_typed_builders() {
        let accent = |s: &str| Rgb::parse(s).unwrap();
        assert_eq!(
            accent_css(accent("#5b3fd1"), accent("#B4A6FF")),
            ":root{--accent:#5b3fd1}\n\
             @media screen and (prefers-color-scheme: dark){:root:not([data-theme=light]){--accent:#b4a6ff}}\n\
             @media screen{:root[data-theme=dark]{--accent:#b4a6ff}}\n"
        );
        assert_eq!(
            csp_meta().as_str(),
            "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; \
             script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; \
             connect-src 'self'; base-uri 'none'; form-action 'none'\">"
        );
        let cfg = crate::pages::config::SiteConfig::default();
        let (l, d) = cfg.accents();
        assert_eq!(l, accent(crate::pages::config::DEFAULT_ACCENT.0));
        assert_eq!(d, accent(crate::pages::config::DEFAULT_ACCENT.1));
        assert!(Rgb::parse("red").is_none() && Rgb::parse("#5b3fd1;}").is_none());

        let v = serde_json::json!({"t": "</script><img src=x onerror=alert(1)>&\u{2028}"});
        let h = json_script("site-data", &v);
        assert!(h
            .as_str()
            .starts_with("<script id=\"site-data\" type=\"application/json\">"));
        assert!(h.as_str().ends_with("</script>"));
        assert_eq!(h.as_str().matches("</script").count(), 1);
        assert!(!h.as_str().contains("<img"));
        let body = h
            .as_str()
            .strip_prefix("<script id=\"site-data\" type=\"application/json\">")
            .and_then(|x| x.strip_suffix("</script>"))
            .unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(body).unwrap(), v);
        assert!(panics(|| json_script("a b", &v)));
    }

    #[test]
    fn site_toml_links_and_pages_share_one_rule() {
        for link in [
            "https://github.com/x\u{200B}",
            "https://github.com/x\u{202E}",
        ] {
            assert_eq!(Href::github(link), None);
            let toml = format!(
                "[site]\ntitle = \"t\"\n\n[[upcoming]]\nslug = \"abc\"\ntitle = \"x\"\none_line = \"x\"\nlink = \"{link}\"\n"
            );
            let e = crate::pages::config::parse(&toml).unwrap_err();
            assert!(e.iter().any(|p| p.contains("link")), "{e:?}");
        }
    }

    #[test]
    fn a_bad_attribute_value_is_left_out_not_a_panic() {
        dropped_attrs();
        let hostile = "\"><script>alert(1)</script>";
        for (tag, attr, value) in [
            ("p", "id", hostile),
            ("p", "class", "a<b"),
            ("p", "role", "x\"y"),
            ("rect", "fill", "url(#x)"),
            ("rect", "stroke", "var(--a);x"),
            ("label", "for", ""),
            ("button", "type", "submit"),
            ("p", "tabindex", "5"),
            ("input", "type", "file"),
        ] {
            let (body, expected) = if VOID.contains(&tag) {
                (Html::default(), format!("<{tag} data-k=\"v\">"))
            } else {
                (text("x"), format!("<{tag} data-k=\"v\">x</{tag}>"))
            };
            let h = el(tag, &[(attr, value), ("data-k", "v")], body);
            assert_eq!(h.as_str(), expected, "{tag} {attr}={value:?}");
        }
        assert_eq!(dropped_attrs(), 9);
        assert_eq!(dropped_attrs(), 0);
        let local = Href::internal("index.html", 0).unwrap();
        assert_eq!(
            a_attrs(Some(&local), &[("class", hostile)], text("t")).as_str(),
            "<a href=\"index.html\">t</a>"
        );
        assert_eq!(dropped_attrs(), 1);
        assert_eq!(
            el(
                "p",
                &[("id", "alice-x"), ("class", "who me")],
                Html::default()
            )
            .as_str(),
            "<p id=\"alice-x\" class=\"who me\"></p>"
        );
        assert_eq!(dropped_attrs(), 0);
    }

    /// The scanner slices only after ASCII bytes it matched: a multi-byte character anywhere,
    /// in text or in an attribute value, never panics it.
    #[test]
    fn the_scanner_never_splits_a_character() {
        for ch in ["—", "é", "≥", "−", "…", "🦀"] {
            for n in 0..40 {
                let pad = "a".repeat(n);
                for s in [
                    format!("<p>{pad}{ch}</p>"),
                    format!("{pad}{ch}<p>"),
                    format!("<p title=\"{pad}{ch}\">x</p>"),
                    format!("<p title=\"{pad}{ch}"),
                    format!("<p data-x=\"{pad}{ch}\"{pad}>"),
                    format!("<!doctype html>{pad}{ch}<br>"),
                    format!("<!doctyp{pad}{ch}"),
                    format!("<{pad}{ch}>"),
                    format!("</{pad}{ch}"),
                    format!("<p{ch}>"),
                    format!("<p {ch}=\"x\">"),
                    format!("<rect fill=\"var(--{pad}{ch})\"/>"),
                    format!("<rect fill=\"#{pad}{ch}\"/>"),
                ] {
                    let r = std::panic::catch_unwind(|| scan(&s));
                    assert!(r.is_ok(), "panicked on {s:?}");
                }
            }
        }
        assert!(scan("<p>aaaaaaaaaaaé</p>").is_ok());
        assert!(scan("<p>abcdefghijk—</p>").is_ok());
    }

    #[test]
    fn run_time_fragments_are_plain_ids() {
        assert_eq!(Href::fragment_id("f3").unwrap().as_str(), "#f3");
        assert_eq!(Href::fragment_id("a_b-C9").unwrap().as_str(), "#a_b-C9");
        assert!(Href::fragment_id(&"a".repeat(100)).is_some());
        for bad in [
            "",
            "3f",
            "-a",
            "a b",
            "a\"b",
            "a#b",
            "a/b",
            "a.b",
            "javascript:x",
            "a\n",
            "a\u{202E}",
            "é",
            &"a".repeat(101),
        ] {
            assert_eq!(Href::fragment_id(bad), None, "{bad:?}");
        }
        assert_eq!(
            a(Some(&Href::fragment_id("f0").unwrap()), text("x")).as_str(),
            "<a href=\"#f0\">x</a>"
        );
    }

    /// Inputs every builder that takes free text must refuse.
    const HOSTILE_PATHS: [&str; 38] = [
        "",
        "/",
        "/etc",
        "//evil.io/x",
        "../x",
        "./x",
        "a/./b",
        "a/../b",
        "a/..",
        "a/.",
        "...",
        "a/b.",
        "a//b",
        "a/",
        "%2e%2e/x",
        "..%2fx",
        "%252e%252e/x",
        "a\\b",
        "..\\x",
        "javascript:alert(1)",
        "a/javascript:x",
        "data:text/html,x",
        "a/data:x",
        "a\rb",
        "a\nb",
        "a\tb",
        "a\0b",
        "a b",
        "a ",
        "a\u{2215}b",
        "a\u{2044}b",
        "\u{FF0E}\u{FF0E}/x",
        "a\u{2024}html",
        "a?b",
        "a#b",
        "a;b",
        "a\u{202E}b",
        "a\"b",
    ];

    #[test]
    fn internal_and_blob_paths_refuse_hostile_input() {
        let repo = Repo::parse("Ryun1/cardano-pq-challenges").unwrap();
        for bad in HOSTILE_PATHS {
            assert_eq!(Href::internal(bad, 1), None, "{bad:?}");
            assert_eq!(Href::blob(&repo, bad), None, "{bad:?}");
            assert_eq!(Href::absolute("https://x.io", bad), None, "{bad:?}");
        }
        let long = "a".repeat(MAX_PATH + 1);
        assert_eq!(Href::internal(&long, 0), None);
        assert_eq!(Href::blob(&repo, &long), None);
        assert!(Href::internal(&long[1..], 0).is_some());
        assert_eq!(Href::internal("a", MAX_DEPTH + 1), None);
        assert_eq!(Href::internal("A.html", 0), None);
        assert_eq!(
            Href::internal("feeds/x.json", 0).unwrap().as_str(),
            "feeds/x.json"
        );
        assert_eq!(
            Href::internal("diffs/t/a_b.patch", 2).unwrap().as_str(),
            "../../diffs/t/a_b.patch"
        );
        assert_eq!(
            Href::blob(&repo, "THREAT_MODEL.md").unwrap().as_str(),
            "https://github.com/Ryun1/cardano-pq-challenges/blob/main/THREAT_MODEL.md"
        );
        assert!(Href::blob(&repo, ".github/workflows/x.yml").is_some());
    }

    #[test]
    fn github_builders_refuse_hostile_input() {
        let repo = Repo::parse("Ryun1/x").unwrap();
        assert_eq!(
            Href::pr(&repo, u64::MAX).as_str(),
            "https://github.com/Ryun1/x/pull/18446744073709551615"
        );
        for bad in [
            "",
            "a",
            "/x",
            "x/",
            "a/b/c",
            "a/.",
            "a/..",
            "../b",
            "a b/c",
            "a/b c",
            "a/b\n",
            "a\\b/c",
            "a/b%2fc",
            "javascript:alert(1)/x",
            "a/javascript:x",
            "a/data:x",
            "a/b?c",
            "a/b#c",
            "a/b\u{202E}",
            "a\u{2215}b",
            "-.-/x\u{0}",
        ] {
            assert!(Repo::parse(bad).is_none(), "{bad:?}");
        }
        assert!(Repo::parse(&format!("{}/x", "a".repeat(40))).is_none());
        assert!(Repo::parse(&format!("{}/x", "a".repeat(39))).is_some());

        let sha = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(
            Href::commit(&repo, sha).unwrap().as_str(),
            format!("https://github.com/Ryun1/x/commit/{sha}")
        );
        for bad in [
            "",
            "HEAD",
            &sha[1..],
            &format!("{sha}0"),
            &sha.to_uppercase(),
            &format!("{}g", &sha[1..]),
            &format!("{}\n", &sha[1..]),
            &format!("{}/", &sha[1..]),
            &format!("..{}", &sha[2..]),
        ] {
            assert_eq!(Href::commit(&repo, bad), None, "{bad:?}");
        }

        assert_eq!(
            Href::user("Alice-1").unwrap().as_str(),
            "https://github.com/Alice-1"
        );
        assert!(Href::user(&"a".repeat(39)).is_some());
        for bad in [
            "",
            &"a".repeat(40),
            "a/b",
            "..",
            ".",
            "a.b",
            "a_b",
            "a b",
            "alice\n",
            "alice\r",
            "a\tb",
            "a\0",
            "%2e%2e",
            "\u{0430}lice",
            "javascript:x",
            "data:x",
            "a?b",
            "a#b",
            "a\\b",
            "//x",
            "x\u{202E}",
            "alice ",
        ] {
            assert_eq!(Href::user(bad), None, "{bad:?}");
        }

        assert!(Href::github("https://github.com/Ryun1/x").is_some());
        for bad in [
            "",
            "javascript:alert(1)",
            "data:text/html,x",
            "http://github.com/x",
            "HTTPS://github.com/x",
            "//github.com/x",
            "https://github.com",
            "https://github.com.evil.io/x",
            "https://github.com@evil.io/x",
            " https://github.com/x",
            "https://github.com/x y",
            "https://github.com/x\ny",
            "https://github.com/x\r",
            "https://github.com/x\t",
            "https://github.com/x\0",
            "https://github.com/\\evil.io",
            "https://github.com/x\u{202E}",
            "https://github.com/x\u{200B}",
            "https://github.com/x\"><script>",
            &format!("{GITHUB}{}", "a".repeat(200)),
        ] {
            assert_eq!(Href::github(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn absolute_links_need_a_plain_http_base() {
        assert_eq!(
            Href::absolute("https://x.io/pq//", "a.html")
                .unwrap()
                .as_str(),
            "https://x.io/pq/a.html"
        );
        for bad in [
            "",
            "javascript:x",
            "data:text/html,x",
            "ftp://x.io",
            "//x.io",
            "x.io",
            "HTTPS://x.io",
            "https://",
            "https:///x",
            "https://user:pw@x.io",
            "https://user@x.io/pq",
            "https://x.io/a@b",
            "https://x.io/?q=1",
            "https://x.io/#f",
            "https://x.io/a b",
            "https://x.io/\n",
            "https://x.io\t",
            "https://x.io\0",
            "https://x.io\u{202E}/",
            "https://x.io\\y",
            "https://x.io/\"><script>",
        ] {
            assert_eq!(Href::absolute(bad, "a.html"), None, "{bad:?}");
        }
    }

    /// `lit` takes a `&'static str`. This greps every `.rs` file under `src/pages/` (code lines,
    /// not `//` comments) for the ways to mint one at run time or to read one from a file: leaking
    /// (`::leak`, `.leak`), lazily-initialised statics (`OnceLock`, `LazyLock`), `include_str!` /
    /// `include_bytes!`, `transmute` and `unsafe` blocks, functions and impls. It does NOT stop a
    /// `&'static str` minted outside `src/pages/` and handed in; the real guard is `lit`'s own
    /// scanner, which refuses anything but complete, allowlisted markup whatever its origin.
    #[test]
    fn no_page_source_mints_a_static_str() {
        fn rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    rs_files(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        rs_files(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/pages"),
            &mut files,
        );
        assert!(files.len() > 5);
        let needles = [
            concat!("::le", "ak"),
            concat!(".le", "ak"),
            concat!("Once", "Lock"),
            concat!("Lazy", "Lock"),
            concat!("include_", "str!"),
            concat!("include_", "bytes!"),
            concat!("trans", "mute"),
            concat!("uns", "afe {"),
            concat!("uns", "afe fn"),
            concat!("uns", "afe impl"),
        ];
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            for (n, line) in text.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                for needle in needles {
                    assert!(!line.contains(needle), "{}:{}: {line}", f.display(), n + 1);
                }
            }
        }
    }
}
