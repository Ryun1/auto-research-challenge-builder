//! The one way the site turns text into markup and strings into links.
//!
//! Every page shows text written by strangers (a submission's summary, model, harness, id,
//! login, notes and diff), so rendering code never builds markup or a URL from a `String`:
//!
//! - [`Html`] is markup. Its field is private and it has no `From`, `FromStr`, `Deref` or
//!   `Extend`; the only ways to make one are [`lit`] (a `&'static str` written in `cb`'s
//!   source), [`text`] / [`untrusted`] / [`visible`] (escaping), [`el`] / [`el_url`] / [`a`]
//!   (elements whose attribute values are escaped) and joining `Html` values. Displaying one is
//!   fine; turning the displayed string back into `Html` needs `lit`, which only takes a
//!   `&'static str`. Minting a `&'static str` at run time (leaking a `Box`, a `String` or a
//!   `Vec`) to get one into `lit` is forbidden: a test below greps the `pages` sources for it.
//! - [`Href`] is a URL that passed an allowlist: a relative path of `[a-z0-9._/-]`, a
//!   `https://github.com/` pull request, commit, user, blob or `site.toml` link, a page under
//!   `--base-url`, or a static `#fragment`. It too has a private field and no conversions.
//!
//! `el` takes attribute names and tags as `&'static str` and checks them against
//! `[A-Za-z][A-Za-z0-9-]*`: in a debug build a bad one panics (a programming error, never
//! data); in a release build the attribute is dropped (or the element is left out and only its
//! body kept). `el` also refuses, the same way:
//! - URL-bearing attributes (`href`, `src`, `srcset`, `srcdoc`, `action`, `formaction`,
//!   `poster`, `background`, `cite`, `data`, `codebase`, `ping`, `manifest`, `longdesc`,
//!   `xmlns`, `http-equiv`): a URL only ever comes from an `Href`, through [`el_url`] or [`a`];
//! - event handlers (any name starting with `on`, except `open`) and `style`: no attribute
//!   value is ever code;
//! - tags whose body or attributes are code or load something (`script`, `style`, `iframe`,
//!   `object`, `embed`, `base`, `form`, `template`, SVG animation and `use`, ...). `el_url`
//!   allows `<script src>` with an empty body.
//!
//! Attribute values are always double-quoted, with invisible characters dropped and
//! `& < > " '` escaped.

use crate::patch::{is_invisible, strip_invisible};
use std::fmt;

/// Markup. Only this module's functions make one; there is no `From<String>`.
#[allow(dead_code)] // wired in Task 6
#[derive(Clone, Default, Debug, PartialEq)]
pub(crate) struct Html(String);

#[allow(dead_code)] // wired in Task 6
impl Html {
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

/// Fixed markup written in `cb`'s source: a `&'static str` only. Never pass a leaked string.
#[allow(dead_code)] // wired in Task 6
pub(crate) fn lit(s: &'static str) -> Html {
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

/// Escapes `& < > " '` (trusted text: `cb`'s own words, maintainer files).
#[allow(dead_code)] // wired in Task 6
pub(crate) fn text(s: &str) -> Html {
    Html(escape(s))
}

/// Submission text: `strip_invisible`, then escape, then `<bdi>…</bdi>` (in that order, so
/// the text can neither reorder what follows it nor close the `<bdi>`).
#[allow(dead_code)] // wired in Tasks 7-10
pub(crate) fn untrusted(s: &str) -> Html {
    Html(format!("<bdi>{}</bdi>", escape(&strip_invisible(s))))
}

/// Notes and diff lines: escaped, and each `patch::is_invisible` character (tab and newline
/// included) shown as `<span class="inv" title="U+XXXX">U+XXXX</span>` instead of itself.
/// Every such character is at most U+FEFF, so the marker is always 46 bytes: the output is at
/// most 46 times the input's size (46 for a one-byte control character such as U+0000).
#[allow(dead_code)] // wired in Task 11
pub(crate) fn visible(s: &str) -> Html {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if is_invisible(c) {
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

/// A tag or attribute name: an ASCII letter, then ASCII letters, digits and `-`.
fn is_name(s: &str) -> bool {
    let b = s.as_bytes();
    b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
}

/// Attributes `el` never sets: URL-bearing ones (those come from an `Href`), and `style`.
const REFUSED_ATTRS: [&str; 17] = [
    "href",
    "src",
    "srcset",
    "srcdoc",
    "action",
    "formaction",
    "poster",
    "background",
    "cite",
    "data",
    "codebase",
    "ping",
    "manifest",
    "longdesc",
    "xmlns",
    "http-equiv",
    "style",
];

/// Tags whose body or attributes are code, load something, or change how the page resolves.
const REFUSED_TAGS: [&str; 21] = [
    "script",
    "style",
    "iframe",
    "frame",
    "frameset",
    "object",
    "embed",
    "applet",
    "base",
    "form",
    "template",
    "noscript",
    "noembed",
    "noframes",
    "plaintext",
    "xmp",
    "animate",
    "animatemotion",
    "animatetransform",
    "set",
    "use",
];

/// Elements with no end tag.
const VOID: [&str; 13] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

fn attr_ok(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    is_name(name)
        && !REFUSED_ATTRS.contains(&lower.as_str())
        && !(lower.starts_with("on") && lower != "open")
}

fn tag_ok(tag: &str) -> bool {
    is_name(tag) && !REFUSED_TAGS.contains(&tag.to_ascii_lowercase().as_str())
}

/// `<tag` + ` url_attr="url"` + the checked attributes + `>body</tag>` (or `>` for a void
/// element). The tag is checked by the caller.
fn element(
    tag: &'static str,
    url: Option<(&'static str, &Href)>,
    attrs: &[(&'static str, &str)],
    body: Html,
) -> Html {
    let mut out = format!("<{tag}");
    if let Some((name, href)) = url {
        out.push_str(&format!(" {name}=\"{}\"", escape(&href.0)));
    }
    for (name, value) in attrs {
        let ok = attr_ok(name);
        debug_assert!(ok, "el: attribute {name:?} is not allowed on <{tag}>");
        if ok {
            out.push_str(&format!(" {name}=\"{}\"", escape(&strip_invisible(value))));
        }
    }
    out.push('>');
    if VOID.contains(&tag.to_ascii_lowercase().as_str()) {
        debug_assert!(body.is_empty(), "el: <{tag}> has no body");
    } else {
        out.push_str(&body.0);
        out.push_str(&format!("</{tag}>"));
    }
    Html(out)
}

/// An element. Attribute names are `&'static str`; values are escaped. `body` is markup.
/// See the module docs for the names it refuses.
#[allow(dead_code)] // wired in Task 6
pub(crate) fn el(tag: &'static str, attrs: &[(&'static str, &str)], body: Html) -> Html {
    let ok = tag_ok(tag);
    debug_assert!(ok, "el: <{tag}> is not allowed");
    if !ok {
        return body;
    }
    element(tag, None, attrs, body)
}

/// An element whose one URL comes from an `Href`: `<a href>`, `<link href>`, `<img src>` or
/// `<script src>` (empty body). `<a>` to an absolute URL gets `rel="noopener noreferrer"`.
#[allow(dead_code)] // wired in Task 6
pub(crate) fn el_url(
    tag: &'static str,
    url_attr: &'static str,
    url: &Href,
    attrs: &[(&'static str, &str)],
    body: Html,
) -> Html {
    let ok = matches!(
        (tag, url_attr),
        ("a" | "link", "href") | ("img", "src") | ("script", "src")
    ) && (tag != "script" || body.is_empty())
        && (tag != "a" || !attrs.iter().any(|(n, _)| n.eq_ignore_ascii_case("rel")));
    debug_assert!(ok, "el_url: <{tag} {url_attr}> is not allowed");
    if !ok {
        return body;
    }
    let mut attrs = attrs.to_vec();
    if tag == "a" && url.is_absolute() {
        attrs.push(("rel", "noopener noreferrer"));
    }
    element(tag, Some((url_attr, url)), &attrs, body)
}

/// `<a href>` when `Some` (with `rel="noopener noreferrer"` for an absolute URL), else `<span>`.
#[allow(dead_code)] // wired in Task 6
pub(crate) fn a(href: Option<&Href>, body: Html) -> Html {
    match href {
        Some(h) => el_url("a", "href", h, &[], body),
        None => el("span", &[], body),
    }
}

/// A GitHub repository, `owner/name`, by the same rule as `site.toml`'s `repo`.
#[allow(dead_code)] // wired in Task 6
#[derive(Clone, Debug)]
pub(crate) struct Repo(String);

#[allow(dead_code)] // wired in Task 6
impl Repo {
    /// `site.toml`'s rule, and a name that is not `.` or `..` (GitHub refuses those too).
    pub fn parse(s: &str) -> Option<Repo> {
        (super::config::is_repo(s) && !s.ends_with("/.") && !s.ends_with("/.."))
            .then(|| Repo(s.to_string()))
    }
}

/// A URL that passed the allowlist. Only the constructors below make one.
#[allow(dead_code)] // wired in Task 6
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Href(String);

const GITHUB: &str = "https://github.com/";
/// Longest path `internal`, `blob` and `absolute` take, in bytes.
const MAX_PATH: usize = 512;
/// Deepest page `internal` links from.
const MAX_DEPTH: usize = 16;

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

#[allow(dead_code)] // wired in Task 6
impl Href {
    /// A path from the site root ("aiken-lms/s/x.html", "feeds/x.json"), seen from a page
    /// `depth` dirs deep. Some only if every char is `[a-z0-9._/-]`, no segment is "" "." or
    /// ".." (nor ends with "."), and it doesn't start with "/".
    pub fn internal(path: &str, depth: usize) -> Option<Href> {
        (depth <= MAX_DEPTH && is_path(path, internal_byte))
            .then(|| Href(format!("{}{path}", "../".repeat(depth))))
    }

    pub fn pr(repo: &Repo, n: u64) -> Href {
        Href(format!("{GITHUB}{}/pull/{n}", repo.0))
    }

    /// 40 lower-case hex digits only (git's own spelling).
    pub fn commit(repo: &Repo, sha: &str) -> Option<Href> {
        (sha.len() == 40
            && sha
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')))
        .then(|| Href(format!("{GITHUB}{}/commit/{sha}", repo.0)))
    }

    /// `^[A-Za-z0-9-]{1,39}$`
    pub fn user(login: &str) -> Option<Href> {
        ((1..=39).contains(&login.len())
            && login
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .then(|| Href(format!("{GITHUB}{login}")))
    }

    /// A file on the repository's `main` branch; the path as in `internal`, upper case allowed.
    pub fn blob(repo: &Repo, path: &str) -> Option<Href> {
        is_path(path, |b| internal_byte(b) || b.is_ascii_uppercase())
            .then(|| Href(format!("{GITHUB}{}/blob/main/{path}", repo.0)))
    }

    /// A `site.toml` link: `config`'s rule, and no invisible or bidi character.
    pub fn github(url: &str) -> Option<Href> {
        (super::config::is_link(url) && !url.chars().any(is_invisible))
            .then(|| Href(url.to_string()))
    }

    /// `path` (as in `internal`) under the site's `--base-url`, checked again here by
    /// `pages::base_url` (http or https with a host, no query or fragment), with no
    /// credentials (`@`) and no invisible or bidi character either.
    pub fn absolute(base_url: &str, path: &str) -> Option<Href> {
        let base = super::base_url(base_url).ok()?;
        (!base.contains('@') && !base.chars().any(is_invisible) && is_path(path, internal_byte))
            .then(|| Href(format!("{base}/{path}")))
    }

    /// `#id` on the same page, for an id written in `cb`'s source.
    pub fn fragment(id: &'static str) -> Href {
        let ok = is_name(id);
        debug_assert!(ok, "Href::fragment: {id:?} is not an id");
        Href(if ok {
            format!("#{id}")
        } else {
            "#".to_string()
        })
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn is_absolute(&self) -> bool {
        self.0.starts_with("https://") || self.0.starts_with("http://")
    }
}
#[cfg(test)]
mod tests {
    use super::*;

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

    use crate::pages::fixture::{HOSTILE_NOTES, HOSTILE_SUMMARY, LONG_TOKEN_LEN};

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
                    if !is_invisible(c) {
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

    /// Deterministic strings over a hostile alphabet (no new dependency for property tests).
    fn hostile_strings() -> Vec<String> {
        const ALPHABET: [char; 24] = [
            '<', '>', '"', '\'', '&', '/', '=', ';', '#', ':', 'a', 'Z', '0', ' ', '\t', '\n',
            '\r', '\0', '\u{202E}', '\u{200B}', '\u{FEFF}', '\u{0085}', 'é', '日',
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
            assert_eq!(unescape(inner), Some(strip_invisible(s)), "untrusted {s:?}");
            assert!(!inner.chars().any(is_invisible), "untrusted {s:?}");
            let v = visible(s);
            assert_eq!(
                unvisible(v.as_str()).as_deref(),
                Some(s.as_str()),
                "visible {s:?}"
            );
            assert!(!v.as_str().chars().any(is_invisible), "visible {s:?}");
            let e = el("td", &[("data-label", s), ("title", s)], untrusted(s));
            let rest = e.as_str().strip_prefix("<td data-label=\"").unwrap();
            let (label, rest) = rest.split_once('"').unwrap();
            let (title, rest) = rest
                .strip_prefix(" title=\"")
                .unwrap()
                .split_once('"')
                .unwrap();
            assert_eq!(unescape(label), Some(strip_invisible(s)), "el {s:?}");
            assert_eq!(unescape(title), Some(strip_invisible(s)), "el {s:?}");
            assert_eq!(rest, format!(">{u}</td>"), "el {s:?}");
        }
    }

    #[test]
    fn hostile_fixture_text_stays_text() {
        for h in [
            untrusted(HOSTILE_SUMMARY),
            text(HOSTILE_SUMMARY),
            visible(HOSTILE_NOTES),
        ] {
            for bad in ["<img", "<script", "</pre"] {
                assert!(!h.as_str().contains(bad), "{bad}");
            }
        }
        // `text` is for trusted text and keeps what it is given; the other two drop or mark bidi.
        assert!(!untrusted(HOSTILE_SUMMARY).as_str().contains('\u{202E}'));
        assert!(!visible(HOSTILE_NOTES).as_str().contains('\u{202E}'));
        assert!(untrusted(HOSTILE_SUMMARY)
            .as_str()
            .contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert!(untrusted(HOSTILE_SUMMARY)
            .as_str()
            .ends_with(&format!("{}</bdi>", "A".repeat(LONG_TOKEN_LEN))));
        let notes = visible(HOSTILE_NOTES);
        assert!(notes
            .as_str()
            .contains("&lt;/pre&gt;&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(notes
            .as_str()
            .contains("see <span class=\"inv\" title=\"U+202E\">U+202E</span>txt.exe"));
        assert!(notes
            .as_str()
            .contains("<span class=\"inv\" title=\"U+000A\">U+000A</span>"));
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
    fn visible_marks_every_invisible_character() {
        let m = |code: &str| format!("<span class=\"inv\" title=\"U+{code}\">U+{code}</span>");
        assert_eq!(visible("\u{202E}").as_str(), m("202E"));
        assert_eq!(
            visible("é\u{200B}日\u{FEFF}").as_str(),
            format!("é{}日{}", m("200B"), m("FEFF"))
        );
        assert_eq!(visible("x\0").as_str(), format!("x{}", m("0000")));
        assert_eq!(
            visible("\u{0085}\u{2029}\t").as_str(),
            format!("{}{}{}", m("0085"), m("2029"), m("0009"))
        );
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
            .filter(|c| is_invisible(*c))
            .collect();
        assert!(all.chars().all(|c| u32::from(c) <= 0xFFFF));
        assert_eq!(
            visible(&all).as_str().len(),
            MARKER_LEN * all.chars().count()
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
            "<meta name=\"description\" content=\"a&quot;b\">"
        );
        assert_eq!(
            el("td", &[("data-x", "' onmouseover='x")], Html::default()).as_str(),
            "<td data-x=\"&#39; onmouseover=&#39;x\"></td>"
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn el_refuses_names_that_are_not_plain_or_are_code_or_urls() {
        let refused: [(&'static str, &'static str); 17] = [
            ("x y", "id"),
            ("", "id"),
            ("1p", "id"),
            ("p>", "id"),
            ("script", "id"),
            ("STYLE", "id"),
            ("iframe", "id"),
            ("base", "id"),
            ("set", "id"),
            ("p", "on click"),
            ("p", "onclick"),
            ("p", "OnLoad"),
            ("p", "style"),
            ("a", "href"),
            ("img", "src"),
            ("p", "x:y"),
            ("p", "srcdoc"),
        ];
        for (tag, attr) in refused {
            let r = std::panic::catch_unwind(|| el(tag, &[(attr, "v")], Html::default()));
            assert!(r.is_err(), "<{tag} {attr}>");
        }
        let h = Href::internal("index.html", 0).unwrap();
        for (tag, attr, body) in [
            ("a", "src", ""),
            ("script", "src", "x"),
            ("iframe", "src", ""),
            ("img", "href", ""),
        ] {
            let r = std::panic::catch_unwind(|| el_url(tag, attr, &h, &[], text(body)));
            assert!(r.is_err(), "<{tag} {attr}>");
        }
        let r = std::panic::catch_unwind(|| {
            el_url("a", "href", &h, &[("rel", "opener")], Html::default())
        });
        assert!(r.is_err());
        let r = std::panic::catch_unwind(|| el("br", &[], text("x")));
        assert!(r.is_err());
        let r = std::panic::catch_unwind(|| Href::fragment("a b"));
        assert!(r.is_err());
    }

    #[test]
    fn urls_come_only_from_an_href() {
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
            el_url(
                "a",
                "href",
                &Href::fragment("main"),
                &[("class", "skip")],
                text("Skip")
            )
            .as_str(),
            "<a href=\"#main\" class=\"skip\">Skip</a>"
        );
        assert_eq!(
            el_url(
                "script",
                "src",
                &Href::internal("assets/lib.js", 2).unwrap(),
                &[("defer", "")],
                Html::default()
            )
            .as_str(),
            "<script src=\"../../assets/lib.js\" defer=\"\"></script>"
        );
        assert_eq!(
            el_url(
                "link",
                "href",
                &local,
                &[("rel", "stylesheet")],
                Html::default()
            )
            .as_str(),
            "<link href=\"../index.html\" rel=\"stylesheet\">"
        );
        let abs = Href::absolute("http://localhost:8001", "index.html").unwrap();
        assert_eq!(abs.as_str(), "http://localhost:8001/index.html");
        assert!(a(Some(&abs), Html::default())
            .as_str()
            .contains("rel=\"noopener noreferrer\""));
        assert_eq!(Href::fragment("attempts").as_str(), "#attempts");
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

    /// `lit` takes a `&'static str`; leaking memory or `unsafe` would mint one at run time.
    #[test]
    fn no_page_source_mints_a_static_str() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![src.join("pages.rs")];
        for e in std::fs::read_dir(src.join("pages")).unwrap() {
            files.push(e.unwrap().path());
        }
        assert!(files.len() > 5);
        let needles = [
            concat!("lea", "k("),
            concat!("uns", "afe"),
            concat!("trans", "mute"),
        ];
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            for (n, line) in text.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                let at = format!("{}:{}", f.display(), n + 1);
                for needle in needles {
                    assert!(!line.contains(needle), "{at}: {line}");
                }
                for (i, _) in line.match_indices(concat!("lit", "(")) {
                    let word = line[..i]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_');
                    assert!(
                        word || !line[i + 4..].trim_start().starts_with('&'),
                        "{at}: {line}"
                    );
                }
            }
        }
    }
}
