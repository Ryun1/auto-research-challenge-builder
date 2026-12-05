//! The page shell every page of the site is rendered in, and `404.html`.
//!
//! The site is served from a sub-path (`https://<user>.github.io/<repo>/`), so every link a
//! page makes is relative to its own depth (`../index.html` from `<slug>/index.html`) and
//! names a file. The one exception is `404.html`, which GitHub Pages serves for a missing path
//! at any depth: it links, and loads its style sheet, with absolute URLs under `--base-url`.
//!
//! The document is built from `html`'s typed builders only; `page` and `not_found` turn the
//! `Html` into text at the very end. The test-only `check_links` parses the output again and
//! is what every page test leans on.

use super::config::SiteConfig;
use super::html::{
    a, a_attrs, blank_icon, csp_meta, el, json_script, link, lit, script, text, untrusted,
    untrusted_plain, Href, Html, LinkRel, Mime, Repo,
};
use serde_json::Value;
#[cfg(test)]
use std::path::{Path, PathBuf};

/// The asset files every page loads (`404.html` the two style sheets only, absolutely under
/// `--base-url`: served from another origin, `style-src 'self'` refuses them and the 404 page
/// is unstyled).
const STYLESHEET: &str = "assets/style.css";
/// The site's accent colours, written by `pages::write` from `site.toml`; after `style.css`.
pub(crate) const ACCENT: &str = "assets/accent.css";
const FONT: &str = "assets/instrument-sans.woff2";
/// The scripts every page (but `404.html`) loads, in this order.
const LIB_JS: &str = "assets/lib.js";
const ENHANCE_JS: &str = "assets/enhance.js";

/// What a page says about itself; `page` puts its `main` content inside.
pub(crate) struct Shell<'a> {
    pub cfg: &'a SiteConfig,
    /// Directories below the site root: 0 for `index.html`, 1 for `<slug>/index.html`.
    pub depth: usize,
    /// The page's own title, most specific first (`aiken-lms`); the `<title>`
    /// adds `: <site title>`. Escaped by the layout.
    pub title: String,
    /// `<meta name="description">`: the challenge's one line; `None` is the site intro.
    pub description: Option<String>,
    /// From the hub down; the last is the current page and carries no href. Escaped by the
    /// layout as untrusted text.
    pub crumbs: Vec<(String, Option<Href>)>,
    /// Scripts `cb` ships, by their path from the site root (`"assets/research.js"`), loaded with
    /// `defer` after `lib.js` and `enhance.js` (which every page loads).
    pub scripts: &'static [&'static str],
    /// Embedded as `<script id="site-data" type="application/json">`.
    pub data: Option<Value>,
    /// Other forms of this page's data (`challenges.json`, `agent.md`): a `<link
    /// rel="alternate">` each, and a link in the footer.
    pub alternates: Vec<(Mime, Href)>,
    pub generated_at: String,
}

/// The `<head>`: metadata, the title, then `extra` (assets, the accent, alternates, scripts).
fn head(cfg: &SiteConfig, title: &str, description: &str, extra: Html) -> Html {
    let meta = |attrs: &[(&'static str, &str)]| el("meta", attrs, Html::default());
    let mut t = untrusted_plain(title);
    if title != cfg.title {
        t.push(text(": "));
        t.push(text(&cfg.title));
    }
    let description = if description.trim().is_empty() {
        cfg.title.as_str()
    } else {
        description
    };
    el(
        "head",
        &[],
        Html::concat([
            meta(&[("charset", "utf-8")]),
            // First after the charset, so it governs everything the head loads.
            csp_meta(),
            meta(&[
                ("name", "viewport"),
                ("content", "width=device-width, initial-scale=1"),
            ]),
            meta(&[("name", "color-scheme"), ("content", "light dark")]),
            meta(&[("name", "description"), ("content", description)]),
            el("title", &[], t),
            blank_icon(),
            extra,
        ]),
    )
}

/// `<nav aria-label="Breadcrumb">`: an ordered list, the current page last. Nothing for a
/// trail of one (the hub): it would only repeat the page's title.
fn breadcrumb(crumbs: &[(String, Option<Href>)]) -> Html {
    if crumbs.len() < 2 {
        return Html::default();
    }
    let items = crumbs.iter().enumerate().map(|(i, (label, href))| {
        let body = if i + 1 == crumbs.len() {
            el("span", &[("aria-current", "page")], untrusted(label))
        } else {
            a(href.as_ref(), untrusted(label))
        };
        el("li", &[], body)
    });
    el(
        "nav",
        &[("aria-label", "Breadcrumb"), ("class", "crumbs")],
        el("ol", &[], Html::concat(items)),
    )
}

/// The file an alternate names, as its footer link text.
fn file_name(h: &Href) -> &str {
    h.as_str().rsplit('/').next().unwrap_or("")
}

/// The data links, the repository (when `site.toml` says it is public) and the build time.
fn footer(cfg: &SiteConfig, alternates: &[(Mime, Href)], generated_at: &str) -> Html {
    let mut p = Html::default();
    if !alternates.is_empty() {
        p.push(text("Data: "));
        for (i, (_, h)) in alternates.iter().enumerate() {
            if i > 0 {
                p.push(text(", "));
            }
            p.push(a(Some(h), text(file_name(h))));
        }
        p.push(text(". "));
    }
    let repo = cfg
        .repo
        .as_deref()
        .filter(|_| cfg.public_repo)
        .filter(|r| Repo::parse(r).is_some())
        .and_then(|r| Href::github(&format!("https://github.com/{r}")));
    if let Some(h) = repo {
        p.push(a(Some(&h), text("Repository")));
        p.push(text(". "));
    }
    p.push(text("Generated "));
    p.push(el(
        "time",
        &[("datetime", generated_at)],
        text(generated_at),
    ));
    p.push(text("."));
    el("footer", &[("class", "site-footer")], el("p", &[], p))
}

/// Everything inside `<body>` around the page's own content.
fn body_parts(
    cfg: &SiteConfig,
    home: Option<&Href>,
    crumbs: &[(String, Option<Href>)],
    main: Html,
    footer: Html,
) -> Html {
    let header = el(
        "header",
        &[("class", "site-header")],
        Html::concat([
            a_attrs(home, &[("class", "site-title")], text(&cfg.title)),
            // Shown by the page script once it can switch themes.
            el(
                "button",
                &[
                    ("type", "button"),
                    ("class", "theme"),
                    ("hidden", ""),
                    ("aria-label", "Theme: switch light or dark"),
                ],
                text("Theme"),
            ),
        ]),
    );
    Html::concat([
        a_attrs(
            Some(&Href::fragment("main")),
            &[("class", "skip")],
            text("Skip to content"),
        ),
        header,
        breadcrumb(crumbs),
        el("main", &[("id", "main"), ("tabindex", "-1")], main),
        footer,
    ])
}

/// `<!doctype html>` and the document, as text: the one place `Html` becomes a `String`.
fn document(head: Html, body_attrs: &[(&'static str, &str)], body: Html) -> String {
    let doc = Html::concat([
        lit("<!doctype html>\n"),
        el(
            "html",
            &[("lang", "en")],
            Html::concat([head, el("body", body_attrs, body)]),
        ),
    ]);
    doc.to_string() + "\n"
}

/// A page `shell.depth` directories down, with `main` as its content. `main` holds the
/// page's one `<h1>`.
pub(crate) fn page(shell: &Shell, main: Html) -> String {
    let d = shell.depth;
    let mut extra = Html::concat([
        link(LinkRel::FontPreload, &Href::asset(FONT, d)),
        link(LinkRel::Stylesheet, &Href::asset(STYLESHEET, d)),
        link(LinkRel::Stylesheet, &Href::asset(ACCENT, d)),
    ]);
    for (mime, h) in &shell.alternates {
        extra.push(link(LinkRel::Alternate(*mime), h));
    }
    // lib.js (the shared pure functions) before enhance.js, then the page's own scripts.
    for &s in [LIB_JS, ENHANCE_JS].iter().chain(shell.scripts) {
        extra.push(script(&Href::asset(s, d)));
    }
    let description = shell
        .description
        .as_deref()
        .unwrap_or(shell.cfg.intro.as_str());
    let home = Href::internal("index.html", d);
    let mut body = body_parts(
        shell.cfg,
        home.as_ref(),
        &shell.crumbs,
        main,
        footer(shell.cfg, &shell.alternates, &shell.generated_at),
    );
    if let Some(v) = &shell.data {
        body.push(json_script("site-data", v));
    }
    // Where the site root is, for scripts that fetch files (`state.json`, `diffs/`).
    let root = "../".repeat(d);
    document(
        head(shell.cfg, &shell.title, description, extra),
        &[("data-root", &root)],
        body,
    )
}

/// `404.html`. GitHub Pages serves it for a missing path at any depth, so it links only with
/// absolute URLs under `base_url`, its style sheet included (a relative one would not resolve).
pub(crate) fn not_found(cfg: &SiteConfig, base_url: &str, generated_at: &str) -> String {
    let home = Href::absolute(base_url, "index.html");
    let alternates: Vec<(Mime, Href)> = Href::absolute(base_url, "challenges.json")
        .map(|h| (Mime::Json, h))
        .into_iter()
        .collect();
    let mut extra = Html::default();
    // Served at any depth: the style sheet is linked absolutely (its font is relative to it).
    for sheet in [STYLESHEET, ACCENT] {
        if let Some(css) = Href::absolute_asset(base_url, sheet) {
            extra.push(link(LinkRel::Stylesheet, &css));
        }
    }
    for (mime, h) in &alternates {
        extra.push(link(LinkRel::Alternate(*mime), h));
    }
    let title = "Page not found";
    let main = Html::concat([
        el("h1", &[], text(title)),
        el(
            "p",
            &[],
            Html::concat([
                text("Nothing is published at this address. "),
                a(home.as_ref(), text("See every challenge")),
                text("."),
            ]),
        ),
    ]);
    let crumbs = vec![(cfg.title.clone(), home.clone()), (title.to_string(), None)];
    document(
        head(cfg, title, &cfg.intro, extra),
        &[],
        body_parts(
            cfg,
            home.as_ref(),
            &crumbs,
            main,
            footer(cfg, &alternates, generated_at),
        ),
    )
}

/// What `check_links` reads from one page.
#[cfg(test)]
#[derive(Default)]
struct Scanned {
    ids: Vec<String>,
    /// (attribute, value) for every `href` and `src`.
    urls: Vec<(String, String)>,
    h1: usize,
    /// What could not be parsed. Scanning stops at the first: nothing is skipped silently.
    problems: Vec<String>,
}

/// A scanner for `cb`'s own output: tags, double-quoted attribute values, comments, the
/// doctype, and `<script>`/`<style>` raw text. Anything else is a problem.
#[cfg(test)]
fn scan_page(t: &str) -> Scanned {
    let mut s = Scanned::default();
    let mut i = 0;
    while let Some(off) = t[i..].find('<') {
        i += off;
        let rest = &t[i..];
        if let Some(r) = rest.strip_prefix("<!--") {
            let Some(e) = r.find("-->") else {
                s.problems.push("an unclosed comment".into());
                return s;
            };
            i += 4 + e + 3;
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("</") {
            let Some(e) = rest.find('>') else {
                s.problems.push(format!("ends inside a tag at byte {i}"));
                return s;
            };
            i += e + 1;
            continue;
        }
        let name_len = rest[1..]
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
            .count();
        if name_len == 0 || !rest.as_bytes()[1].is_ascii_alphabetic() {
            s.problems
                .push(format!("a `<` that starts no tag at byte {i}"));
            return s;
        }
        let tag = rest[1..1 + name_len].to_ascii_lowercase();
        let mut j = i + 1 + name_len;
        loop {
            j += t[j..]
                .bytes()
                .take_while(|b| b.is_ascii_whitespace())
                .count();
            let at = &t[j..];
            if at.is_empty() {
                s.problems.push(format!("ends inside <{tag}>"));
                return s;
            }
            if at.starts_with('>') {
                j += 1;
                break;
            }
            if at.starts_with("/>") {
                j += 2;
                break;
            }
            let n = at
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
                .count();
            if n == 0 {
                s.problems
                    .push(format!("an attribute that cannot be parsed in <{tag}>"));
                return s;
            }
            let name = at[..n].to_ascii_lowercase();
            j += n;
            let value = if let Some(v) = t[j..].strip_prefix("=\"") {
                let Some(e) = v.find('"') else {
                    s.problems
                        .push(format!("ends inside the value of {name} in <{tag}>"));
                    return s;
                };
                j += 2 + e + 1;
                v[..e].to_string()
            } else if t[j..].starts_with('=') {
                s.problems.push(format!(
                    "{name} in <{tag}>: a value that is not double-quoted"
                ));
                return s;
            } else {
                String::new()
            };
            match name.as_str() {
                "id" => s.ids.push(value),
                "href" | "src" => s.urls.push((name, value)),
                _ => {}
            }
        }
        if tag == "h1" {
            s.h1 += 1;
        }
        if tag == "script" || tag == "style" {
            let close = format!("</{tag}");
            let Some(e) = t[j..].to_ascii_lowercase().find(&close) else {
                s.problems.push(format!("an unclosed <{tag}>"));
                return s;
            };
            j += e;
        }
        i = j;
    }
    s
}

/// `path` (no fragment) from the directory `dir` (both relative to the site root, `/`
/// separated), with `.` and `..` resolved; `None` if it leaves the root or has an empty
/// segment.
#[cfg(test)]
fn resolve(dir: &[&str], path: &str) -> Option<String> {
    let mut segs: Vec<&str> = dir.to_vec();
    for seg in path.split('/') {
        match seg {
            "" => return None,
            "." => {}
            ".." => {
                segs.pop()?;
            }
            s => segs.push(s),
        }
    }
    Some(segs.join("/"))
}

/// Every problem with the links of the site in `out`, served at `base_url`; empty when there
/// is none. Each `href`/`src` of each `.html` file must be:
/// - `#id` with that `id` on the page (not `#` or empty);
/// - `data:,`;
/// - `https://github.com/` then `[A-Za-z0-9._/-]+`;
/// - `<base_url>/<path>[#id]` naming an existing file under `out` (and that `id` in it);
/// - or, except in `404.html`, a relative `<path>[#id]` of `[A-Za-z0-9._/-]` that, joined to
///   the page's directory, names an existing file (not a directory) inside `out`, and that
///   `id` in it.
///
/// Also: no page has an `id` twice; each has exactly one `<h1>`; `index.html` exists and
/// every other page but `404.html` is reachable from it; every `page` and `agent` that
/// `challenges.json` (when present) names exists.
#[cfg(test)]
pub(crate) fn check_links(out: &Path, base_url: &str) -> Vec<String> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut problems = Vec::new();
    let base = match super::base_url(base_url) {
        Ok(b) => b,
        Err(e) => return vec![e],
    };
    let rel_of = |f: &Path| {
        f.strip_prefix(out)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    let pages: BTreeMap<String, Scanned> = walk_html(out)
        .iter()
        .map(|f| {
            let t = std::fs::read_to_string(f).unwrap_or_default();
            (rel_of(f), scan_page(&t))
        })
        .collect();
    let path_ok = |p: &str| {
        !p.is_empty()
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b'-'))
    };
    // Every page `rel` links to that is itself a page.
    let mut edges: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (rel, s) in &pages {
        let mut say = |m: String| problems.push(format!("{rel}: {m}"));
        for p in &s.problems {
            say(p.clone());
        }
        let mut seen = BTreeSet::new();
        for id in &s.ids {
            if !seen.insert(id) {
                say(format!("id {id:?} twice"));
            }
        }
        if s.h1 != 1 {
            say(format!("{} <h1> elements, not one", s.h1));
        }
        let dir: Vec<&str> = rel.split('/').collect();
        let dir = &dir[..dir.len() - 1];
        let is_404 = rel == "404.html";
        for (attr, url) in &s.urls {
            let bad = |why: &str| format!("{attr}={url:?}: {why}");
            // (path from the root, fragment)
            let target: Option<(String, Option<&str>)> = if url.is_empty() || url == "#" {
                say(bad("empty"));
                None
            } else if let Some(frag) = url.strip_prefix('#') {
                if !s.ids.iter().any(|i| i == frag) {
                    say(bad("no such id on this page"));
                }
                None
            } else if url == "data:," {
                None
            } else if url.starts_with("https://github.com/") {
                // The rule `site.toml` links are loaded with.
                if !super::config::is_link(url) {
                    say(bad("not a link config::is_link accepts"));
                }
                None
            } else {
                let (path, frag) = match url.split_once('#') {
                    Some((p, f)) => (p, Some(f)),
                    None => (url.as_str(), None),
                };
                let from_root = path.strip_prefix(&format!("{base}/"));
                if from_root.is_none() && (is_404 || path.contains(':') || path.starts_with('/')) {
                    say(bad(if is_404 {
                        "404.html links absolutely under the base URL only"
                    } else {
                        "not relative, nor under the base URL or https://github.com/"
                    }));
                    None
                } else if !path_ok(path.trim_start_matches(&format!("{base}/"))) {
                    say(bad("characters outside [A-Za-z0-9._/-]"));
                    None
                } else {
                    let resolved = match from_root {
                        Some(p) => resolve(&[], p),
                        None => resolve(dir, path),
                    };
                    match resolved {
                        None => {
                            say(bad("leaves the site or has an empty segment"));
                            None
                        }
                        Some(r) if !out.join(&r).is_file() => {
                            say(bad(if out.join(&r).is_dir() {
                                "a directory, not a file"
                            } else {
                                "no such file"
                            }));
                            None
                        }
                        Some(r) => Some((r, frag)),
                    }
                }
            };
            if let Some((r, frag)) = target {
                if let Some(f) = frag {
                    if !pages.get(&r).is_some_and(|t| t.ids.iter().any(|i| i == f)) {
                        say(bad("no such id on the target page"));
                    }
                }
                if pages.contains_key(&r) {
                    edges.entry(rel.as_str()).or_default().push(r);
                }
            }
        }
    }
    // Reachability from the hub.
    if pages.contains_key("index.html") {
        let mut reached = BTreeSet::from(["index.html".to_string()]);
        let mut todo = vec!["index.html".to_string()];
        while let Some(p) = todo.pop() {
            for n in edges.get(p.as_str()).into_iter().flatten() {
                if reached.insert(n.clone()) {
                    todo.push(n.clone());
                }
            }
        }
        for p in pages.keys().filter(|p| *p != "404.html") {
            if !reached.contains(p) {
                problems.push(format!("{p}: not reachable from index.html"));
            }
        }
    } else {
        problems.push("index.html: missing".into());
    }
    // What challenges.json says was written.
    if let Ok(t) = std::fs::read_to_string(out.join("challenges.json")) {
        let Ok(d) = serde_json::from_str::<Value>(&t) else {
            problems.push("challenges.json: not JSON".into());
            return problems;
        };
        let mut named: Vec<(String, &Value)> = Vec::new();
        for (i, c) in d["challenges"].as_array().into_iter().flatten().enumerate() {
            named.push((format!("challenges[{i}].page"), &c["page"]));
            named.push((format!("challenges[{i}].agent"), &c["agent"]));
            for k in ["attempts", "patches"] {
                for (j, r) in c[k].as_array().into_iter().flatten().enumerate() {
                    named.push((format!("challenges[{i}].{k}[{j}].page"), &r["page"]));
                }
            }
        }
        for (i, r) in d["activity"].as_array().into_iter().flatten().enumerate() {
            named.push((format!("activity[{i}].page"), &r["page"]));
        }
        for (k, v) in named {
            match v {
                Value::Null => {}
                Value::String(p)
                    if path_ok(p) && resolve(&[], p).is_some_and(|r| out.join(r).is_file()) => {}
                v => problems.push(format!("challenges.json {k}: {v} was not written")),
            }
        }
    }
    problems
}

/// Builds the Task 2 fixture with `feed::build` into scratch dir `name` (base
/// "https://ryun1.github.io/cardano-pq-challenges", at "2026-12-05T00:00:00Z"); returns the
/// output directory and its `challenges.json`.
#[cfg(test)]
pub(crate) fn fixture_site(name: &str) -> (PathBuf, Value) {
    let repo = super::fixture::pq_repo();
    let out = crate::paths::scratch(name);
    crate::feed::build(
        &repo.join("challenges"),
        &out,
        "https://ryun1.github.io/cardano-pq-challenges",
        "2026-12-05T00:00:00Z",
    )
    .unwrap();
    let d = serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap())
        .unwrap();
    (out, d)
}

/// Every `.html` file under `dir`, sorted.
#[cfg(test)]
pub(crate) fn walk_html(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "html") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    out.sort();
    out
}

/// One piece of a page as `structure_problems` reads it.
#[cfg(test)]
#[derive(Debug)]
enum Tok {
    /// A start tag: its name and attributes, both lower-case names.
    Open(String, Vec<(String, String)>),
    Close(String),
    /// Text between tags, as written (escaped).
    Text(String),
}

/// `cb`'s output as tags and text. Text is never read as markup: participant text is escaped
/// (`&lt;table`), so only a real `<` starts a tag. The raw text of `<script>` and `<style>` is
/// skipped, and comments and the doctype are dropped. `Err` for what cannot be parsed.
#[cfg(test)]
fn tokens(t: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    let name_len = |s: &str| {
        s.bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
            .count()
    };
    while i < t.len() {
        let Some(off) = t[i..].find('<') else {
            out.push(Tok::Text(t[i..].to_string()));
            break;
        };
        if off > 0 {
            out.push(Tok::Text(t[i..i + off].to_string()));
        }
        i += off;
        let rest = &t[i..];
        if let Some(r) = rest.strip_prefix("<!--") {
            let e = r.find("-->").ok_or("an unclosed comment")?;
            i += 4 + e + 3;
            continue;
        }
        if rest.starts_with("<!") {
            i += rest.find('>').ok_or("an unclosed doctype")? + 1;
            continue;
        }
        if let Some(r) = rest.strip_prefix("</") {
            let n = name_len(r);
            let e = rest.find('>').ok_or("ends inside an end tag")?;
            out.push(Tok::Close(r[..n].to_ascii_lowercase()));
            i += e + 1;
            continue;
        }
        let n = name_len(&rest[1..]);
        if n == 0 || !rest.as_bytes()[1].is_ascii_alphabetic() {
            return Err(format!("a `<` that starts no tag at byte {i}"));
        }
        let tag = rest[1..1 + n].to_ascii_lowercase();
        let mut j = i + 1 + n;
        let mut attrs = Vec::new();
        loop {
            j += t[j..]
                .bytes()
                .take_while(|b| b.is_ascii_whitespace())
                .count();
            let at = &t[j..];
            if at.is_empty() {
                return Err(format!("ends inside <{tag}>"));
            }
            if let Some(k) = ["/>", ">"].iter().find(|k| at.starts_with(**k)) {
                j += k.len();
                break;
            }
            let m = name_len(at);
            if m == 0 {
                return Err(format!("an attribute that cannot be parsed in <{tag}>"));
            }
            let name = at[..m].to_ascii_lowercase();
            j += m;
            let value = match t[j..].strip_prefix("=\"") {
                Some(v) => {
                    let e = v
                        .find('"')
                        .ok_or_else(|| format!("ends inside {name} in <{tag}>"))?;
                    j += 2 + e + 1;
                    v[..e].to_string()
                }
                None => String::new(),
            };
            attrs.push((name, value));
        }
        if tag == "script" || tag == "style" {
            let close = format!("</{tag}");
            j += t[j..]
                .to_ascii_lowercase()
                .find(&close)
                .ok_or_else(|| format!("an unclosed <{tag}>"))?;
        }
        out.push(Tok::Open(tag, attrs));
        i = j;
    }
    Ok(out)
}

/// The glyphs `num::outcome` and the lineage put before an outcome's word.
#[cfg(test)]
const GLYPHS: &[char] = &['◆', '▲', '△', '◌', '●', '✕', '!', '?'];

/// Every way one generated page breaks the structure rules (accessibility, and working with
/// scripts off); empty when there is none. The rules:
/// - exactly one `<h1>`; heading levels never skip downward (the first heading is an `<h1>`);
/// - `<main id="main">`, and a skip link to `#main`;
/// - every `<table>` opens with a non-empty `<caption>`; every `<th>` has a `scope`;
/// - every `<svg>` has `role="img"` and a non-empty `aria-label`, or `aria-hidden="true"`;
/// - every `<button>` has text or an `aria-label`, and every `<button>` and `<form>` is
///   `hidden` (nothing on a page submits or runs without a script; the script shows them);
/// - every `<select>` and `<input>` has an `id` that a `<label for>` names;
/// - an outcome glyph sits in `<span aria-hidden="true">` followed by a space and a word, and
///   never as visible text at the start of a `span.out`;
/// - `<html lang="en">`; a `<title>` that is the site title (the header's `.site-title`), or
///   names the page and then ends `: <site title>`;
/// - no `tabindex` above 0, no `autofocus`, no `<noscript>`;
/// - every `role="region"` has a name (`aria-label`, or `aria-labelledby` an element with
///   text), and no two regions on a page share one.
#[cfg(test)]
pub(crate) fn structure_problems(html: &str) -> Vec<String> {
    let toks = match tokens(html) {
        Ok(t) => t,
        Err(e) => return vec![e],
    };
    let mut p = Vec::new();
    let get = |attrs: &[(String, String)], k: &str| -> Option<String> {
        attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
    };
    // The text of the element whose start tag is at `i`, up to its own end tag.
    let text_of = |i: usize, tag: &str| -> String {
        let mut depth = 0;
        let mut s = String::new();
        for t in &toks[i + 1..] {
            match t {
                Tok::Open(n, _) if n == tag => depth += 1,
                Tok::Close(n) if n == tag => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                Tok::Text(x) => s.push_str(x),
                _ => {}
            }
        }
        s
    };
    let (mut h1, mut level, mut main, mut skip, mut lang) = (0, 0, false, false, false);
    let (mut title, mut site_title) = (None, None);
    let (mut labels, mut controls) = (Vec::new(), Vec::new());
    // (aria-label, aria-labelledby) of each region; the text of each element with an id.
    let (mut regions, mut ids) = (Vec::new(), std::collections::HashMap::new());
    for (i, t) in toks.iter().enumerate() {
        let Tok::Open(tag, attrs) = t else { continue };
        let attr = |k: &str| get(attrs, k);
        if let Some(id) = attr("id") {
            ids.insert(id, text_of(i, tag));
        }
        if attr("role").as_deref() == Some("region") {
            regions.push((attr("aria-label"), attr("aria-labelledby")));
        }
        if let Some(n) = tag
            .strip_prefix('h')
            .and_then(|d| d.parse::<u32>().ok())
            .filter(|n| (1..=6).contains(n))
        {
            if n == 1 {
                h1 += 1;
            }
            if n > level + 1 {
                p.push(format!("<h{n}> after <h{level}>: a level skipped"));
            }
            level = n;
        }
        if attr("tabindex").is_some_and(|v| v.parse::<i64>().map_or(true, |n| n > 0)) {
            p.push(format!("<{tag}> with tabindex above 0"));
        }
        if attr("autofocus").is_some() {
            p.push(format!("<{tag}> with autofocus"));
        }
        let classes = attr("class").unwrap_or_default();
        match tag.as_str() {
            "html" => lang = attr("lang").as_deref() == Some("en"),
            "main" => main |= attr("id").as_deref() == Some("main"),
            "a" if attr("href").as_deref() == Some("#main") => skip = true,
            "a" if classes.split(' ').any(|c| c == "site-title") => {
                site_title = Some(text_of(i, "a"))
            }
            "title" if title.is_none() => title = Some(text_of(i, "title")),
            "noscript" => p.push("a <noscript>".into()),
            "table" => {
                // The first token after `<table>` that is not blank text, by its index.
                let next = (i + 1..toks.len())
                    .find(|&j| !matches!(&toks[j], Tok::Text(x) if x.trim().is_empty()));
                let ok = next.is_some_and(|j| {
                    matches!(&toks[j], Tok::Open(n, _) if n == "caption")
                        && !text_of(j, "caption").trim().is_empty()
                });
                if !ok {
                    p.push(format!("<table class={classes:?}> without a caption"));
                }
            }
            "th" if attr("scope").is_none() => {
                p.push(format!("<th> without scope: {:?}", text_of(i, "th").trim()))
            }
            "svg" => {
                let named = attr("role").as_deref() == Some("img")
                    && attr("aria-label").is_some_and(|l| !l.trim().is_empty());
                if !named && attr("aria-hidden").as_deref() != Some("true") {
                    p.push(format!("<svg class={classes:?}> neither named nor hidden"));
                }
            }
            "button" | "form" => {
                let words = text_of(i, tag);
                if tag == "button"
                    && words.trim().is_empty()
                    && attr("aria-label").is_none_or(|l| l.trim().is_empty())
                {
                    p.push(format!("<button class={classes:?}> without a name"));
                }
                if attr("hidden").is_none() {
                    p.push(format!(
                        "<{tag} class={classes:?}> shown without a script: {:?}",
                        words.trim()
                    ));
                }
            }
            "label" => labels.extend(attr("for")),
            "select" | "input" => controls.push((tag.clone(), attr("id"))),
            "span" if classes.split(' ').any(|c| c == "out") => match toks.get(i + 1) {
                Some(Tok::Open(n, a)) if n == "span" => {
                    let glyph = match toks.get(i + 2) {
                        Some(Tok::Text(g)) => g.as_str(),
                        _ => "",
                    };
                    let word = matches!(
                        (toks.get(i + 3), toks.get(i + 4)),
                        (Some(Tok::Close(_)), Some(Tok::Text(w)))
                            if w.strip_prefix(' ')
                                .and_then(|w| w.chars().next())
                                .is_some_and(char::is_alphabetic)
                    );
                    if get(a, "aria-hidden").as_deref() != Some("true")
                        || glyph.is_empty()
                        || !glyph.chars().all(|c| GLYPHS.contains(&c))
                        || !word
                    {
                        p.push(format!("an outcome glyph {glyph:?} not hidden then a word"));
                    }
                }
                Some(Tok::Text(w)) if w.starts_with(GLYPHS) => {
                    p.push(format!("an outcome glyph read aloud: {w:?}"))
                }
                _ => {}
            },
            _ => {}
        }
    }
    if h1 != 1 {
        p.push(format!("{h1} <h1> elements, not one"));
    }
    if !main {
        p.push("no <main id=\"main\">".into());
    }
    if !skip {
        p.push("no skip link to #main".into());
    }
    if !lang {
        p.push("no <html lang=\"en\">".into());
    }
    for (tag, id) in controls {
        if !id.as_ref().is_some_and(|id| labels.contains(id)) {
            p.push(format!("<{tag} id={id:?}> without a <label for>"));
        }
    }
    let mut names: Vec<String> = Vec::new();
    for (label, by) in regions {
        let name = label
            .or_else(|| by.and_then(|id| ids.get(&id).cloned()))
            .map(|n| n.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|n| !n.is_empty());
        match name {
            None => p.push("a region without a name".into()),
            Some(n) if names.contains(&n) => p.push(format!("two regions named {n:?}")),
            Some(n) => names.push(n),
        }
    }
    match (title, site_title) {
        (Some(t), Some(s)) => {
            let page = t.strip_suffix(&format!(": {s}"));
            if t != s && !page.is_some_and(|x| !x.trim().is_empty()) {
                p.push(format!("<title> {t:?} does not end \": {s}\""));
            }
        }
        _ => p.push("no <title> or no .site-title".into()),
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PQ_BASE: &str = "https://ryun1.github.io/cardano-pq-challenges";

    /// One passing and one failing snippet per rule, each inside an otherwise good page.
    #[test]
    fn structure_problems_reads_each_rule() {
        let page = |head: &str, body: &str| {
            format!(
                "<!doctype html>\n<html lang=\"en\"><head><title>{head}</title></head><body><a href=\"#main\" class=\"skip\">Skip</a><header><a href=\"index.html\" class=\"site-title\">Site</a></header><main id=\"main\" tabindex=\"-1\"><h1>T</h1>{body}</main></body></html>"
            )
        };
        let ok = |body: &str| page("P: Site", body);
        assert_eq!(structure_problems(&ok("")), Vec::<String>::new());
        assert_eq!(structure_problems(&page("Site", "")), Vec::<String>::new());
        let good = [
            "<h2>a</h2><h3>b</h3><h2>c</h2>",
            "<table><caption class=\"vh\">Attempts</caption><tr><th scope=\"col\">a</th></tr></table>",
            "<table>\n<caption>x</caption></table>",
            "<svg role=\"img\" aria-label=\"A chart\"></svg>",
            "<svg aria-hidden=\"true\"></svg>",
            "<button type=\"button\" hidden=\"\">Copy</button>",
            "<button type=\"button\" hidden=\"\" aria-label=\"Theme\"></button>",
            "<form class=\"filters\" hidden=\"\"><label for=\"f\">By</label><select id=\"f\"></select></form>",
            "<input id=\"q\"><label for=\"q\">Q</label>",
            "<span class=\"out out-bad\"><span aria-hidden=\"true\">✕</span> Failed checks</span>",
            "<span class=\"out out-wait\">this challenge</span>",
            "<pre tabindex=\"0\">x</pre>",
            "<div role=\"region\" aria-label=\"A\"></div><div role=\"region\" aria-labelledby=\"c\"><table><caption id=\"c\">B <time>1</time></caption></table></div>",
            // Participant text, escaped: never markup.
            "<p>&lt;table&gt;&lt;h3&gt;&lt;button&gt;&lt;noscript&gt;&lt;svg&gt; tabindex=\"9\"</p>",
            "<script type=\"application/json\">{\"x\":\"<h4><table><button>\"}</script>",
        ];
        for g in good {
            assert_eq!(structure_problems(&ok(g)), Vec::<String>::new(), "{g}");
        }
        let bad = [
            ("<h3>b</h3>", "a level skipped"),
            ("<h1>again</h1>", "2 <h1>"),
            (
                "<table><tr><th scope=\"col\">a</th></tr></table>",
                "without a caption",
            ),
            ("<table><caption> </caption></table>", "without a caption"),
            (
                "<table>\n<caption></caption><tr><td>x</td></tr></table>",
                "without a caption",
            ),
            (
                "<table><caption>x</caption><tr><th>a</th></tr></table>",
                "without scope",
            ),
            ("<svg role=\"img\"></svg>", "neither named nor hidden"),
            ("<svg aria-label=\"x\"></svg>", "neither named nor hidden"),
            (
                "<button type=\"button\" hidden=\"\"> </button>",
                "without a name",
            ),
            (
                "<button type=\"button\">Copy</button>",
                "shown without a script",
            ),
            ("<form class=\"filters\"></form>", "shown without a script"),
            ("<select id=\"f\"></select>", "without a <label for>"),
            ("<div role=\"region\"></div>", "a region without a name"),
            ("<div role=\"region\" aria-label=\" \"></div>", "a region without a name"),
            ("<div role=\"region\" aria-labelledby=\"nope\"></div>", "a region without a name"),
            (
                "<div role=\"region\" aria-label=\"Runs\"></div><div role=\"region\" aria-label=\"Runs\"></div>",
                "two regions named \"Runs\"",
            ),
            (
                "<div role=\"region\" aria-label=\"X\"></div><div role=\"region\" aria-labelledby=\"c\"><table><caption id=\"c\">X</caption></table></div>",
                "two regions named \"X\"",
            ),
            (
                "<label for=\"g\">G</label><input id=\"f\">",
                "without a <label for>",
            ),
            (
                "<span class=\"out\"><span>✕</span> Failed</span>",
                "not hidden then a word",
            ),
            (
                "<span class=\"out\"><span aria-hidden=\"true\">✕</span></span>",
                "not hidden then a word",
            ),
            ("<span class=\"out\">✕ Failed</span>", "read aloud"),
            ("<p tabindex=\"1\">x</p>", "tabindex above 0"),
            (
                "<input id=\"q\" autofocus><label for=\"q\">Q</label>",
                "autofocus",
            ),
            ("<noscript>x</noscript>", "<noscript>"),
            ("<p>1 < 2</p>", "starts no tag"),
        ];
        for (b, why) in bad {
            let got = structure_problems(&ok(b));
            assert!(
                got.len() == 1 && got[0].contains(why),
                "{b}: want {why:?}, got {got:?}"
            );
        }
        for (html, why) in [
            (page("Site · P", ""), "does not end"),
            (page(": Site", ""), "does not end"),
            (ok("").replace(" lang=\"en\"", ""), "lang"),
            (
                ok("").replace("href=\"#main\"", "href=\"#top\""),
                "skip link",
            ),
            (ok("").replace("id=\"main\"", "id=\"content\""), "<main id"),
            (ok("").replace("<h1>T</h1>", ""), "0 <h1>"),
        ] {
            let got = structure_problems(&html);
            assert!(got.len() == 1 && got[0].contains(why), "{why}: {got:?}");
        }
    }

    #[test]
    fn every_link_resolves_under_a_sub_path() {
        let repo = crate::pages::fixture::pq_repo();
        let out = crate::paths::scratch("links");
        crate::feed::build(
            &repo.join("challenges"),
            &out,
            PQ_BASE,
            "2026-12-05T00:00:00Z",
        )
        .unwrap();
        for p in [
            "index.html",
            "404.html",
            "aiken-lms/index.html",
            "assets/style.css",
        ] {
            assert!(out.join(p).is_file(), "{p}");
        }
        assert_eq!(check_links(&out, PQ_BASE), Vec::<String>::new());
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
        let nf = std::fs::read_to_string(out.join("404.html")).unwrap();
        assert!(nf.contains("href=\"https://ryun1.github.io/cardano-pq-challenges/index.html\""));
        // 404.html loads its style sheet from under the base URL; every other page relatively.
        assert!(nf.contains(
            "<link rel=\"stylesheet\" href=\"https://ryun1.github.io/cardano-pq-challenges/assets/style.css\">"
        ));
        for (p, prefix) in [("index.html", ""), ("aiken-lms/index.html", "../")] {
            let t = std::fs::read_to_string(out.join(p)).unwrap();
            let want = format!("<link rel=\"stylesheet\" href=\"{prefix}assets/style.css\">");
            assert!(t.contains(&want), "{p}");
            assert!(!t.contains("cardano-pq-challenges/assets/"), "{p}");
        }
        for f in walk_html(&out) {
            let t = std::fs::read_to_string(&f).unwrap();
            assert!(
                !t.contains("href=\"/") && !t.contains("src=\"/"),
                "{}",
                f.display()
            );
        }
    }

    #[test]
    fn the_builders_challenges_still_generate() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
        let out = crate::paths::scratch("builder-site");
        let base = "https://ryun1.github.io/auto-research-challenges";
        crate::feed::build(&root, &out, base, "2026-12-05T00:00:00Z").unwrap();
        let ledger = std::fs::read_to_string(out.join("ledger-cbor/index.html")).unwrap();
        assert!(ledger.contains("<h1>") && ledger.contains("ledger"));
        let coin = std::fs::read_to_string(out.join("coin-select/index.html")).unwrap();
        assert!(coin.contains("Cardano UTxO coin selection"));
        let hub = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert!(hub.contains("ledger-cbor/index.html") && hub.contains("coin-select/index.html"));
        assert_eq!(check_links(&out, base), Vec::<String>::new());
        assert_eq!(policy_problems(&out), Vec::<String>::new());
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
        // the builder's site.toml: no links into its private repo
        assert!(!hub.contains("href=\"https://github.com/Ryun1/auto-research-challenge-builder"));
    }

    #[test]
    fn check_links_finds_broken_ones() {
        let out = crate::paths::scratch("links-bad");
        std::fs::create_dir_all(out.join("a")).unwrap();
        // Brief fixture, plus a hub linking the page and an <h1> on each, so that only the
        // five link problems are counted (the hub, reachability and <h1> rules are tested below).
        std::fs::write(
            out.join("index.html"),
            "<h1>hub</h1><a href=\"a/index.html\">a</a>",
        )
        .unwrap();
        std::fs::write(out.join("a/index.html"), "<h1>a</h1><a href=\"/x\">x</a><a href=\"../b/index.html\">b</a><a href=\"#nope\">n</a><a href=\"javascript:x\">j</a><a href=\"../a\">d</a>").unwrap();
        let p = check_links(&out, "https://x.io/pq");
        assert_eq!(p.len(), 5, "{p:#?}");
        // One message per broken link, each naming that link.
        for link in [
            "\"/x\"",
            "\"../b/index.html\"",
            "\"#nope\"",
            "\"javascript:x\"",
            "\"../a\"",
        ] {
            assert_eq!(
                p.iter().filter(|m| m.contains(link)).count(),
                1,
                "{link}: {p:#?}"
            );
        }
    }

    /// One problem each: the page and what is wrong with it.
    #[test]
    fn check_links_is_strict() {
        let site = |files: &[(&str, &str)]| {
            let out = crate::paths::scratch("links-strict");
            for (p, t) in files {
                let f = out.join(p);
                std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                std::fs::write(f, t).unwrap();
            }
            check_links(&out, "https://x.io/pq")
        };
        let hub = "<h1>h</h1><a href=\"a/index.html\">a</a>";
        let ok = |a: &str| site(&[("index.html", hub), ("a/index.html", a)]);
        assert_eq!(
            ok("<h1>a</h1><a href=\"../index.html\">up</a>"),
            Vec::<String>::new()
        );
        assert_eq!(
            ok("<h1>a</h1><p id=\"x\"></p><a href=\"#x\">x</a><a href=\"../index.html#y\">y</a>")
                .len(),
            1,
            "a fragment that the target page lacks"
        );
        for (bad, why) in [
            ("<p>no heading</p>", "no <h1>"),
            ("<h1>a</h1><h1>b</h1>", "two <h1>"),
            ("<h1>a</h1><p id=\"x\"></p><p id=\"x\"></p>", "duplicate id"),
            ("<h1>a</h1><a href=\"\">e</a>", "empty href"),
            ("<h1>a</h1><a href=\"#\">e</a>", "bare #"),
            ("<h1>a</h1><a href=\"../../x.html\">e</a>", "escapes out"),
            (
                "<h1>a</h1><a href=\"//evil.io/x\">e</a>",
                "protocol-relative",
            ),
            (
                "<h1>a</h1><a href=\"https://evil.io/x\">e</a>",
                "other origin",
            ),
            (
                "<h1>a</h1><a href=\"https://x.io/pq/nope.html\">e</a>",
                "absolute, missing",
            ),
            (
                "<h1>a</h1><a href=\"https://x.io/pq\">e</a>",
                "absolute, no file",
            ),
            (
                "<h1>a</h1><a href=\"https://github.com/a<b\">e</a>",
                "bad github link",
            ),
            ("<h1>a</h1><a href=x.html>e</a>", "unquoted"),
            ("<h1>a</h1><a href='x.html'>e</a>", "single-quoted"),
            ("<h1>a</h1><img src=\"../index.html?x\">", "query"),
            (
                "<h1>a</h1><a href=\"../index.html&amp;\">e</a>",
                "reference in a URL",
            ),
            ("<h1>a</h1><a href=\"x.html", "ends inside a tag"),
            ("<h1>a</h1> 1 < 2", "a bare <"),
        ] {
            assert_eq!(ok(bad).len(), 1, "{why}: {:?}", ok(bad));
        }
        // Fine: github, data:, an absolute link to a file under the base URL, a script.
        assert_eq!(
            ok("<h1>a</h1><a href=\"https://github.com/a/b\">g</a><link rel=\"icon\" href=\"data:,\"><a href=\"https://x.io/pq/index.html\">h</a><script id=\"d\" type=\"application/json\">{\"href=\\\"/x\\\"\":\"<p id=\\\"x\\\">\"}</script>"),
            Vec::<String>::new()
        );
        // A page nothing links to; a hub that is missing.
        assert_eq!(
            site(&[("index.html", "<h1>h</h1>"), ("b.html", "<h1>b</h1>")]).len(),
            1
        );
        assert!(!site(&[("b.html", "<h1>b</h1>")]).is_empty());
        // 404.html: absolute links only, and it need not be linked.
        assert_eq!(
            site(&[
                ("index.html", "<h1>h</h1>"),
                (
                    "404.html",
                    "<h1>n</h1><a href=\"https://x.io/pq/index.html\">h</a>"
                )
            ]),
            Vec::<String>::new()
        );
        assert_eq!(
            site(&[
                ("index.html", "<h1>h</h1>"),
                ("404.html", "<h1>n</h1><a href=\"index.html\">h</a>")
            ])
            .len(),
            1
        );
        // challenges.json names a page that was not written.
        let data = json!({"challenges": [{"page": "a/index.html",
            "attempts": [{"page": "a/s/x.html"}], "patches": []}], "activity": []});
        assert_eq!(
            site(&[
                ("index.html", hub),
                ("a/index.html", "<h1>a</h1>"),
                ("challenges.json", &data.to_string())
            ])
            .len(),
            1
        );
    }

    #[test]
    fn embedded_json_cannot_close_the_script() {
        let cfg = SiteConfig::default();
        let shell = Shell {
            cfg: &cfg,
            depth: 0,
            title: "t".into(),
            description: None,
            crumbs: vec![("t".into(), None)],
            scripts: &[],
            data: Some(json!({"t": "</script><img src=x onerror=alert(1)>&"})),
            alternates: vec![],
            generated_at: "2026-12-05T00:00:00Z".into(),
        };
        let html = page(&shell, Html::default());
        assert!(
            !html.contains("</script><img") && !html.contains("<img"),
            "{html}"
        );
        let start = html.find("application/json\">").unwrap() + 18;
        let end = start + html[start..].find("</script>").unwrap();
        let back: Value = serde_json::from_str(&html[start..end]).unwrap();
        assert_eq!(back["t"], "</script><img src=x onerror=alert(1)>&");
    }

    /// What the Content-Security-Policy and the no-inline rule require of every page under
    /// `out`: exactly one policy meta, with exactly [`super::super::html::CSP`], right after the
    /// charset; no `<style`, no `style=` or `on…=` attribute, no `javascript:` in a tag; and
    /// every `<script>` either a file (`src`) or the JSON data block.
    fn policy_problems(out: &Path) -> Vec<String> {
        let meta = format!(
            "<meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"{}\">",
            super::super::html::CSP
        );
        let mut bad = Vec::new();
        for f in walk_html(out) {
            let t = std::fs::read_to_string(&f).unwrap();
            let name = f.display().to_string();
            let lower = t.to_ascii_lowercase();
            if t.matches("Content-Security-Policy").count() != 1 || !t.contains(&meta) {
                bad.push(format!("{name}: not exactly one policy, after the charset"));
            }
            if lower.contains("<style") {
                bad.push(format!("{name}: a <style>"));
            }
            for (i, _) in lower.match_indices("<script") {
                let rest = &t[i..];
                if !rest.starts_with("<script src=\"")
                    && !rest.starts_with("<script id=\"site-data\" type=\"application/json\">")
                {
                    bad.push(format!(
                        "{name}: an inline script {}",
                        &rest[..rest.len().min(40)]
                    ));
                }
            }
            // Attributes: ` style=`, ` on<letters>=` or `javascript:` inside a tag (escaped
            // text such as a summary's `&lt;img src=x onerror=…&gt;` is not one).
            let in_tag = |i: usize| t[..i].rfind('<') > t[..i].rfind('>');
            for (i, _) in lower.match_indices(" on") {
                let rest = &t[i + 3..];
                let n = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
                if in_tag(i) && n > 0 && rest[n..].starts_with('=') {
                    bad.push(format!("{name}: on{}=", &rest[..n]));
                }
            }
            for word in [" style=", "javascript:"] {
                if lower.match_indices(word).any(|(i, _)| in_tag(i)) {
                    bad.push(format!("{name}: {word} in a tag"));
                }
            }
        }
        bad
    }

    #[test]
    fn every_page_carries_the_policy_and_nothing_inline() {
        let (out, _) = fixture_site("policy");
        assert_eq!(policy_problems(&out), Vec::<String>::new());
        // The checker finds each thing it is for.
        let probe = crate::paths::scratch("policy-probe");
        std::fs::create_dir_all(&probe).unwrap();
        let good = std::fs::read_to_string(out.join("index.html")).unwrap();
        for (from, to) in [
            ("<meta http-equiv", "<meta name=\"x\"><meta http-equiv"),
            ("form-action 'none'", "form-action *"),
            ("</head>", "<style>p{}</style></head>"),
            ("</head>", "<script>alert(1)</script></head>"),
            ("<main id", "<main onclick=\"x\" id"),
            ("<main id", "<main style=\"x\" id"),
            ("<main id", "<a href=\"javascript:x\">x</a><main id"),
        ] {
            std::fs::write(probe.join("index.html"), good.replacen(from, to, 1)).unwrap();
            assert_eq!(policy_problems(&probe).len(), 1, "{to}");
        }
        let _ = std::fs::remove_dir_all(&probe);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn the_shell_has_every_landmark_and_no_third_party_request() {
        let (out, _) = fixture_site("shell");
        assert_eq!(policy_problems(&out), Vec::<String>::new());
        for f in walk_html(&out) {
            let t = std::fs::read_to_string(&f).unwrap();
            let name = f.display().to_string();
            for need in [
                "<!doctype html>",
                "<html lang=\"en\">",
                "<meta charset=\"utf-8\">",
                "<meta name=\"viewport\"",
                "<meta name=\"description\"",
                "<title>",
                "<a href=\"#main\" class=\"skip\">Skip to content</a>",
                "<main id=\"main\" tabindex=\"-1\">",
                "<time datetime=\"2026-12-05T00:00:00Z\">",
                "<footer",
            ] {
                assert!(t.contains(need), "{name}: {need}");
            }
            // A breadcrumb on every page but the hub, where it would be one item.
            let hub = f == out.join("index.html");
            assert_eq!(t.contains("<nav aria-label=\"Breadcrumb\""), !hub, "{name}");
            for (i, _) in t.match_indices("://") {
                let from = t[..i].rfind('"').unwrap();
                let url = &t[from + 1..];
                // In text, not an attribute (the challenge page's agent line): the site's own base.
                if url[..i - from - 1].contains('>') {
                    let word = t[..i].rfind([' ', '>']).unwrap() + 1;
                    assert!(
                        t[word..].starts_with(PQ_BASE),
                        "{name}: {}",
                        &t[word..i + 40]
                    );
                    continue;
                }
                assert!(
                    url.starts_with("https://github.com/") || url.starts_with(PQ_BASE),
                    "{name}: {}",
                    &url[..url.find('"').unwrap()]
                );
            }
        }
    }

    #[test]
    fn the_accent_comes_from_site_toml() {
        let (out, _) = fixture_site("accent");
        let css = std::fs::read_to_string(out.join("assets/accent.css")).unwrap();
        assert!(css.contains(":root{--accent:#5b3fd1}") && css.contains("--accent:#b4a6ff"));
        assert!(css.len() <= 256, "accent.css {}", css.len());
        // Found by eye in print preview (Task 16): the dark accent is for screens only, so a
        // page printed from a dark-scheme system keeps the light accent on white paper.
        for line in css.lines().filter(|l| l.contains("#b4a6ff")) {
            assert!(line.starts_with("@media screen"), "{line}");
        }
        let hub = std::fs::read_to_string(out.join("index.html")).unwrap();
        let style = hub.find("href=\"assets/style.css\"").unwrap();
        assert!(hub
            .find("href=\"assets/accent.css\"")
            .is_some_and(|a| a > style));
    }

    #[test]
    fn no_submission_pages_are_written() {
        let (out, d) = fixture_site("no-submission-pages");
        let subs: Vec<PathBuf> = walk_html(&out)
            .into_iter()
            .filter(|p| p.parent().is_some_and(|d| d.ends_with("s")))
            .collect();
        assert_eq!(subs, Vec::<PathBuf>::new());
        assert!(!out.join("aiken-lms/s").exists());
        assert_eq!(check_links(&out, PQ_BASE), Vec::<String>::new());
        assert_eq!(d["site_schema_version"], 2);
        // The raw patches stay.
        assert!(out.join("diffs/aiken-lms/heidi-flat-chains.patch").exists());
    }

    #[test]
    fn stale_submission_pages_go() {
        let repo = crate::pages::fixture::pq_repo();
        let out = crate::paths::scratch("stale");
        std::fs::create_dir_all(out.join("aiken-lms/s")).unwrap();
        std::fs::write(out.join("aiken-lms/s/gone.html"), "<h1>x</h1>").unwrap();
        std::fs::create_dir_all(out.join("plutus-slh-dsa")).unwrap();
        std::fs::write(out.join("plutus-slh-dsa/index.html"), "<h1>x</h1>").unwrap();
        crate::feed::build(&repo.join("challenges"), &out, PQ_BASE, "t").unwrap();
        assert!(!out.join("aiken-lms/s/gone.html").exists());
        assert!(!out.join("plutus-slh-dsa").exists());
        assert_eq!(check_links(&out, PQ_BASE), Vec::<String>::new());
    }
}
