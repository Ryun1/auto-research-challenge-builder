//! What a script `cb` ships may do, pinned by a scan the tests run over each shipped script
//! (`research.js` here; `lib.js` and `enhance.js` join it when Task 12 adds them).
//!
//! The principle is allow-by-construction: a script builds the DOM only through its own small
//! helpers, and the scan pins those helpers and refuses everything else.
//! - `el(tag, cls, text)` and `svg(tag, attrs)` are the only callers of
//!   `document.createElement(tag)` / `document.createElementNS(SVG, tag)`; each first checks
//!   `has(TAGS, tag)` at run time, and `TAGS` is one frozen literal whose names are in
//!   [`ALLOWED_TAGS`] (no `script`, `iframe`, `object`, `embed`, `base`, `style`, `link`,
//!   `meta`, `form`). `el` is the only place a class is set, after checking it is plain words.
//! - `attr(e, name, value)` holds the only `setAttribute` call; it refuses a name not in the
//!   frozen `ATTRS` literal (names in [`ALLOWED_ATTRS`]) and sends every `href` through
//!   `safeUrl`. `ATTRS` and `TAGS` are written nowhere else.
//! - Text goes in through `textContent`. The only request is `fetch(ROOT + diffPath(path))`.
//!   Timers take a function. `document` and `window` are used only through a few listed
//!   members.
//! - Everything in [`FORBIDDEN`] is refused as an identifier; so are `.href`, `.src`, `.on…`
//!   and `.write` members, a member read with a quoted key (`a["onclick"]`), a call through a
//!   computed member (`a[k](…)`), an assignment to a computed member of anything but the
//!   script's own plain maps ([`DATA_MAPS`]), template literals, and URLs other than
//!   `https://github.com/…` (the SVG namespace aside) or any `javascript:` in a literal.
//!
//! Before matching, comments are removed and the contents of string and regular-expression
//! literals are blanked (their text is checked separately), so a forbidden word in a comment
//! or a message does not fail, and a quoted key cannot hide a member (`a["inner" + "HTML"]`
//! is refused as a quoted key).
//!
//! What the scan does NOT prove: it reads text, it does not run or type-check the script. It
//! cannot see what value flows into an allowed call (a data-derived class or attribute value,
//! a data-derived key read from one of the plain maps), and a determined author could find a
//! spelling it does not model. It is a tripwire for edits, not a proof of safety: review each
//! change to a shipped script as well. The run-time checks in `el`, `svg` and `attr` are what
//! actually stop a data-derived element or attribute name.

/// Identifiers no shipped script may use, with why.
pub(crate) const FORBIDDEN: &[(&str, &str)] = &[
    ("innerHTML", "parses a string as markup"),
    ("outerHTML", "parses a string as markup"),
    ("insertAdjacentHTML", "parses a string as markup"),
    ("insertAdjacentElement", "places nodes outside the helpers"),
    ("createContextualFragment", "parses a string as markup"),
    ("DOMParser", "parses a string as markup"),
    ("srcdoc", "parses a string as markup"),
    ("writeln", "parses a string as markup"),
    ("eval", "runs a string as code"),
    ("Function", "compiles a string as code"),
    ("setInterval", "a timer (use setTimeout(function …))"),
    ("setAttributeNS", "sets an attribute outside attr()"),
    ("removeAttributeNode", "edits attributes outside attr()"),
    ("setAttributeNode", "sets an attribute outside attr()"),
    (
        "style",
        "an inline style (the stylesheet is the only style)",
    ),
    (
        "cssText",
        "an inline style (the stylesheet is the only style)",
    ),
    ("classList", "a class outside el()"),
    ("location", "navigates"),
    ("cookie", "reads or writes cookies"),
    ("domain", "document.domain"),
    ("import", "loads code"),
    ("importScripts", "loads code"),
    ("postMessage", "talks to another window"),
    (
        "XMLHttpRequest",
        "a request outside fetch(ROOT + diffPath(…))",
    ),
    ("WebSocket", "a connection to another origin"),
    ("EventSource", "a connection to another origin"),
    ("sendBeacon", "a request outside fetch(ROOT + diffPath(…))"),
    ("Worker", "loads code"),
    ("SharedWorker", "loads code"),
    ("globalThis", "reaches the global object by another name"),
    ("self", "reaches the global object by another name"),
    ("constructor", "reaches Function through a prototype"),
    ("__proto__", "rewrites a prototype"),
    ("defineProperty", "rewrites an object's behaviour"),
    ("setPrototypeOf", "rewrites a prototype"),
    ("assign", "location.assign / Object.assign of handlers"),
];

/// Element names a script's `TAGS` table may list.
pub(crate) const ALLOWED_TAGS: &[&str] = &[
    "a", "button", "code", "dd", "details", "dialog", "div", "dl", "dt", "em", "h2", "h3", "h4",
    "input", "label", "li", "ol", "option", "p", "pre", "section", "select", "small", "span",
    "strong", "summary", "table", "tbody", "td", "th", "thead", "time", "tr", "ul", "svg", "g",
    "line", "circle", "rect", "path", "polyline", "text", "title",
];

/// Attribute names a script's `ATTRS` table may list; `aria-*` and `data-*` are also allowed.
/// No `on*` handler, no `style`, no URL attribute but `href` (which `attr` checks).
pub(crate) const ALLOWED_ATTRS: &[&str] = &[
    "class",
    "id",
    "type",
    "role",
    "tabindex",
    "for",
    "value",
    "href",
    "rel",
    "download",
    "scope",
    "title",
    "hidden",
    "viewBox",
    "width",
    "height",
    "x",
    "y",
    "x1",
    "x2",
    "y1",
    "y2",
    "cx",
    "cy",
    "r",
    "d",
    "points",
    "text-anchor",
    "transform",
    "visibility",
];

/// The script's own plain maps, the only objects a computed member may be assigned on.
pub(crate) const DATA_MAPS: &[&str] = &["R", "slots", "out", "kids", "seen"];

/// The members of `document` and `window` a script may use.
const DOCUMENT_MEMBERS: &[&str] = &[
    "getElementById",
    "body",
    "createElement",
    "createElementNS",
    "createTextNode",
];
const WINDOW_MEMBERS: &[&str] = &["innerWidth", "addEventListener", "matchMedia"];

/// Exact text (comments removed) each pinned construct must appear as, and how many times.
const PINNED: &[(&str, &str, usize)] = &[
    ("setAttribute", "e.setAttribute(name, value)", 1),
    ("createElement", "document.createElement(tag)", 1),
    ("createElementNS", "document.createElementNS(SVG, tag)", 1),
    ("className", "e.className = cls", 1),
    ("ATTRS", "has(ATTRS, name)", 1),
    ("TAGS", "has(TAGS, tag)", 2),
];

/// Text (comments removed, strings kept) that the helpers must contain.
const GUARDS: &[&str] = &[
    "var ATTRS = Object.freeze({",
    "var TAGS = Object.freeze({",
    "if (!has(ATTRS, name)) throw",
    "if (name === \"href\") {",
    "value = safeUrl(value);",
    "if (!has(TAGS, tag)) throw",
    "if (!/^[a-z][a-z0-9 -]*$/.test(cls)) throw",
];

/// The only `fetch` spellings: one guarded request, and the feature test.
const FETCHES: &[&str] = &["fetch(ROOT + diffPath(path))", "typeof fetch"];

/// The SVG namespace: the one `http://` literal a script may hold.
const SVG_NS: &str = "http://www.w3.org/2000/svg";

/// A script with comments removed (`plain`) and, in `blank`, string and regex contents
/// replaced by spaces as well; both the same length as the source. `literals` holds each
/// string and regex literal's text.
struct Lexed {
    plain: Vec<u8>,
    blank: Vec<u8>,
    literals: Vec<String>,
    problems: Vec<String>,
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

/// Whether a `/` after code `before` starts a regular expression (not a division).
fn regex_may_start(before: &[u8]) -> bool {
    let trimmed = before.trim_ascii_end();
    match trimmed.last() {
        None => true,
        Some(b) if b"(,=:[!&|?{};+-*%<>~^".contains(b) => true,
        Some(b) if is_ident(*b) => {
            let start = trimmed
                .iter()
                .rposition(|b| !is_ident(*b))
                .map_or(0, |i| i + 1);
            matches!(&trimmed[start..], b"return" | b"typeof" | b"case")
        }
        _ => false,
    }
}

fn lex(src: &str) -> Lexed {
    let s = src.as_bytes();
    let mut plain = s.to_vec();
    let mut blank = s.to_vec();
    let mut literals = Vec::new();
    let mut problems = Vec::new();
    let mut i = 0;
    let wipe = |v: &mut Vec<u8>, from: usize, to: usize| {
        for b in &mut v[from..to.min(s.len())] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    };
    while i < s.len() {
        match s[i] {
            b'/' if s.get(i + 1) == Some(&b'/') => {
                let end = s[i..]
                    .iter()
                    .position(|b| *b == b'\n')
                    .map_or(s.len(), |n| i + n);
                wipe(&mut plain, i, end);
                wipe(&mut blank, i, end);
                i = end;
            }
            b'/' if s.get(i + 1) == Some(&b'*') => {
                let end = src[i + 2..].find("*/").map_or(s.len(), |n| i + 2 + n + 2);
                wipe(&mut plain, i, end);
                wipe(&mut blank, i, end);
                i = end;
            }
            b'/' if regex_may_start(&blank[..i]) => {
                let mut j = i + 1;
                let mut class = false;
                while j < s.len() && s[j] != b'\n' {
                    match s[j] {
                        b'\\' => j += 1,
                        b'[' => class = true,
                        b']' => class = false,
                        b'/' if !class => break,
                        _ => {}
                    }
                    j += 1;
                }
                literals.push(String::from_utf8_lossy(&s[i + 1..j.min(s.len())]).into());
                wipe(&mut blank, i + 1, j);
                i = j + 1;
                while i < s.len() && s[i].is_ascii_alphabetic() {
                    i += 1;
                }
            }
            q @ (b'"' | b'\'' | b'`') => {
                if q == b'`' {
                    problems.push("a template literal".into());
                }
                let mut j = i + 1;
                while j < s.len() && s[j] != q {
                    if s[j] == b'\\' {
                        j += 1;
                    } else if s[j] == b'\n' && q != b'`' {
                        problems.push(format!("an unterminated string at byte {i}"));
                        break;
                    }
                    j += 1;
                }
                literals.push(String::from_utf8_lossy(&s[i + 1..j.min(s.len())]).into());
                wipe(&mut blank, i + 1, j);
                i = j + 1;
            }
            _ => i += 1,
        }
    }
    Lexed {
        plain,
        blank,
        literals,
        problems,
    }
}

/// Each identifier in `code`: (start, end).
fn identifiers(code: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < code.len() {
        if is_ident(code[i]) && (i == 0 || !is_ident(code[i - 1])) {
            let end = code[i..]
                .iter()
                .position(|b| !is_ident(*b))
                .map_or(code.len(), |n| i + n);
            if !code[i].is_ascii_digit() {
                out.push((i, end));
            }
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// The next non-space byte at or after `i`, and its index.
fn next_byte(code: &[u8], i: usize) -> Option<(usize, u8)> {
    code[i.min(code.len())..]
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|n| (i + n, code[i + n]))
}

/// The last non-space byte before `i`.
fn prev_byte(code: &[u8], i: usize) -> Option<u8> {
    code[..i]
        .iter()
        .rev()
        .copied()
        .find(|b| !b.is_ascii_whitespace())
}

/// The names in `var <table> = Object.freeze({ … });`, unquoted.
fn table_names(plain: &str, table: &str) -> Option<Vec<String>> {
    let head = format!("var {table} = Object.freeze({{");
    let start = plain.find(&head)? + head.len();
    let end = start + plain[start..].find("})")?;
    Some(
        plain[start..end]
            .split(',')
            .filter_map(|kv| kv.split(':').next())
            .map(|k| k.trim().trim_matches('"').to_string())
            .filter(|k| !k.is_empty())
            .collect(),
    )
}

/// Every problem with shipped script `src` (named `name` in the messages); empty when clean.
pub(crate) fn script_problems(name: &str, src: &str) -> Vec<String> {
    let lexed = lex(src);
    let code = &lexed.blank[..];
    let plain = String::from_utf8_lossy(&lexed.plain).into_owned();
    let mut out: Vec<String> = lexed
        .problems
        .iter()
        .map(|p| format!("{name}: {p}"))
        .collect();
    let mut bad = |msg: String| out.push(format!("{name}: {msg}"));

    for (a, b) in identifiers(code) {
        let word = std::str::from_utf8(&code[a..b]).unwrap_or("");
        let dot = prev_byte(code, a) == Some(b'.');
        let next = next_byte(code, b);
        if let Some((_, why)) = FORBIDDEN.iter().find(|(w, _)| *w == word) {
            bad(format!("{word:?} at byte {a}: {why}"));
        }
        if dot && matches!(word, "href" | "src" | "write" | "action" | "formAction") {
            bad(format!(".{word} at byte {a}: outside the helpers"));
        }
        if dot
            && word.len() > 2
            && word.starts_with("on")
            && word[2..].bytes().all(|c| c.is_ascii_lowercase())
        {
            bad(format!(".{word} at byte {a}: an event handler property"));
        }
        if word == "open" && matches!(next, Some((_, b'('))) {
            bad(format!("open( at byte {a}: opens a window"));
        }
        if word == "setTimeout" {
            let rest = &plain[b..];
            if !rest.trim_start().starts_with("(function") {
                bad(format!(
                    "setTimeout at byte {a}: its first argument must be a function"
                ));
            }
        }
        if word == "fetch" {
            let ok = FETCHES.iter().any(|f| plain[a..].starts_with(f))
                || plain[..a].ends_with("typeof ");
            if !ok {
                bad(format!("fetch at byte {a}: only {FETCHES:?}"));
            }
        }
        for (obj, members) in [("document", DOCUMENT_MEMBERS), ("window", WINDOW_MEMBERS)] {
            if word == obj && !dot {
                let member = match next {
                    Some((i, b'.')) => identifiers(&code[i + 1..])
                        .first()
                        .filter(|(s, _)| code[i + 1..i + 1 + s].iter().all(u8::is_ascii_whitespace))
                        .map(|(s, e)| &src[i + 1 + s..i + 1 + e]),
                    _ => None,
                };
                if !member.is_some_and(|m| members.contains(&m)) {
                    bad(format!("{obj} at byte {a}: only .{members:?}"));
                }
            }
        }
        if let Some((_, pin, n)) = PINNED.iter().find(|(w, _, _)| *w == word) {
            let at_pin = plain[..b].ends_with(&pin[..pin.find(word).unwrap() + word.len()])
                && plain[b..].starts_with(&pin[pin.find(word).unwrap() + word.len()..]);
            let is_definition = matches!(word, "ATTRS" | "TAGS") && plain[..a].ends_with("var ");
            if !at_pin && !is_definition {
                bad(format!("{word} at byte {a}: only as {pin:?}"));
            }
            let _ = n;
        }
        if let Some((i, b'=')) = next {
            let assigned = !matches!(code.get(i + 1), Some(b'=' | b'>'));
            if word == "ROOT" && assigned && !plain[..a].ends_with("var ") {
                bad(format!("ROOT reassigned at byte {a}"));
            }
        }
    }
    for (word, pin, n) in PINNED {
        let found = plain.matches(pin).count();
        if found != *n {
            bad(format!(
                "{pin:?} appears {found} times, not {n}: {word} is pinned"
            ));
        }
    }
    for g in GUARDS {
        if !plain.contains(g) {
            bad(format!("a helper lacks its guard {g:?}"));
        }
    }
    // Brackets: no quoted key, no call through a computed member, no assignment to a computed
    // member of anything but the plain maps.
    for (i, &c) in code.iter().enumerate() {
        if c == b'[' {
            let member = prev_byte(code, i).is_some_and(|p| is_ident(p) || p == b')' || p == b']');
            if member && matches!(next_byte(code, i + 1), Some((_, b'"' | b'\''))) {
                bad(format!("a member read with a quoted key at byte {i}"));
            }
        }
        if c == b']' {
            let after = next_byte(code, i + 1);
            if matches!(after, Some((_, b'('))) {
                bad(format!("a call through a computed member at byte {i}"));
            }
            if let Some((j, b'=')) = after {
                if !matches!(code.get(j + 1), Some(b'=' | b'>')) {
                    // The object: the identifier before the matching '['.
                    let mut depth = 0;
                    let mut k = i;
                    while k > 0 {
                        k -= 1;
                        match code[k] {
                            b']' => depth += 1,
                            b'[' if depth == 0 => break,
                            b'[' => depth -= 1,
                            _ => {}
                        }
                    }
                    let end = code[..k]
                        .iter()
                        .rposition(|b| !b.is_ascii_whitespace())
                        .map_or(0, |e| e + 1);
                    let start = code[..end]
                        .iter()
                        .rposition(|b| !is_ident(*b))
                        .map_or(0, |s| s + 1);
                    let obj = std::str::from_utf8(&code[start..end]).unwrap_or("");
                    let plain_object = start == 0 || code[start - 1] != b'.';
                    if !(plain_object && DATA_MAPS.contains(&obj)) {
                        bad(format!("an assignment to {obj}[…] at byte {i}"));
                    }
                }
            }
        }
    }
    match table_names(&plain, "ATTRS") {
        None => bad("no `var ATTRS = Object.freeze({ … });` table".into()),
        Some(names) => {
            for n in names {
                let prefixed = n.starts_with("aria-") || n.starts_with("data-");
                if !prefixed && !ALLOWED_ATTRS.contains(&n.as_str()) {
                    bad(format!("ATTRS lists {n:?}"));
                }
            }
        }
    }
    match table_names(&plain, "TAGS") {
        None => bad("no `var TAGS = Object.freeze({ … });` table".into()),
        Some(names) => {
            for n in names {
                if !ALLOWED_TAGS.contains(&n.as_str()) {
                    bad(format!("TAGS lists {n:?}"));
                }
            }
        }
    }
    for lit in &lexed.literals {
        let lower = lit.to_ascii_lowercase();
        if lower.contains("javascript:") {
            bad(format!("a javascript: literal {lit:?}"));
        }
        if lit.contains("http://") && lit != SVG_NS {
            bad(format!("an http:// literal {lit:?}"));
        }
        if lit.contains("https://") && !lit.starts_with("https://github.com/") {
            bad(format!(
                "an https:// literal other than github.com: {lit:?}"
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn research_js_uses_only_safe_constructs() {
        assert_eq!(
            script_problems("research.js", super::super::RESEARCH),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_scan_finds_each_forbidden_construct() {
        let clean = super::super::RESEARCH;
        for bad in [
            // markup and code from strings
            "x.innerHTML = s;",
            "x.outerHTML = s;",
            "x.insertAdjacentHTML('beforeend', s);",
            "document.write(s);",
            "x.write(s);",
            "eval(s);",
            "new Function(s)();",
            "var t = `${s}`;",
            // timers
            "setTimeout(\"go()\", 1);",
            "setTimeout(s, 1);",
            "setTimeout(`go()`, 1);",
            "setInterval(function () {}, 1);",
            // URLs and handlers outside attr()
            "a.href = s;",
            "a.href=s;",
            "a.src=x;",
            "a [ \"href\" ] = s;",
            "a[\"href\"] = s;",
            "a[\"onclick\"] = f;",
            "a[\"inner\" + \"HTML\"] = s;",
            "a.onclick = f;",
            "a.onmouseover=f;",
            "a.style.color = s;",
            "a.style = s;",
            "a.classList.add(s);",
            "e.className = s;",
            "a.setAttribute(\"onclick\", s);",
            "a.setAttribute(k, s);",
            "a.setAttributeNS(null, k, s);",
            // elements outside el()/svg()
            "document.createElement(\"script\").textContent = data;",
            "document.createElement(\"iframe\");",
            "var t = document.createElementNS(SVG, s);",
            // the tables
            "ATTRS[\"onclick\"] = 1;",
            "ATTRS.onclick = 1;",
            "var o = ATTRS;",
            "TAGS.script = 1;",
            // computed members
            "x[k] = s;",
            "a.b[k] = s;",
            "x[k](s);",
            "document[k](s);",
            "window[k] = s;",
            // navigation and other origins
            "location = s;",
            "location.assign(s);",
            "window.location.href = s;",
            "window.open(s);",
            "open(s);",
            "document.cookie = s;",
            "document.domain = s;",
            "parent.postMessage(s, \"*\");",
            "import(\"./x.js\");",
            "fetch(\"https://evil.example/\" + s);",
            "fetch(s);",
            "fetch(ROOT + \"//evil\");",
            "fetch(ROOT + path);",
            "var u = \"http://x/\";",
            "var u = \"https://evil.example/\";",
            "var u = 'javascript:alert(1)';",
            "ROOT = s;",
            "globalThis.x = s;",
            "self.x = s;",
            "({}).constructor.constructor(s)();",
            "o.__proto__ = s;",
            "Object.defineProperty(a, \"onclick\", s);",
            "Object.assign(a, {onclick: f});",
            "new XMLHttpRequest();",
            "new WebSocket(s);",
        ] {
            let src = format!("{clean}\n{bad}\n");
            assert!(!script_problems("t.js", &src).is_empty(), "{bad}");
        }
        // The helpers' guards and tables.
        for (from, to) in [
            ("var ATTRS = Object.freeze({", "var ATTRS = ({"),
            (
                "var ATTRS = Object.freeze({",
                "var ATTRS = Object.freeze({\n    onclick: 1,",
            ),
            (
                "var TAGS = Object.freeze({",
                "var TAGS = Object.freeze({\n    script: 1,",
            ),
            ("if (!has(ATTRS, name)) throw", "if (false) throw"),
            ("value = safeUrl(value);", "value = value;"),
            ("if (!has(TAGS, tag)) throw", "if (false) throw"),
            (
                "if (!/^[a-z][a-z0-9 -]*$/.test(cls)) throw",
                "if (false) throw",
            ),
        ] {
            let src = clean.replacen(from, to, 1);
            assert_ne!(src, clean, "{from}");
            assert!(!script_problems("t.js", &src).is_empty(), "{to}");
        }
        // A word in a comment or in a string is not code; a comparison is not an assignment.
        let ok = format!(
            "{clean}\n// innerHTML, location, eval( and a.href = s are never used\n\
             /* document.write(s) */\nvar note = \"no innerHTML, location or eval here\";\n\
             function retrieval(x) {{ return x.count == 1 && R[x] === 2 && slots[x] = 3; }}\n"
        );
        assert_eq!(script_problems("t.js", &ok), Vec::<String>::new());
    }
}
