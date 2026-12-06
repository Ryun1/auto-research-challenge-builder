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

use super::config::{SiteConfig, Theme};
use super::html::{
    a, a_attrs, blank_icon, csp_meta, el, json_script, link, lit, script, text, untrusted_plain,
    Href, Html, LinkRel, Mime, Repo,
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
/// The Aero theme's sheet and wallpaper, written only for `theme = "aero"`; after `accent.css`.
pub(crate) const AERO: &str = "assets/aero.css";
pub(crate) const AERO_WALL: &str = "assets/aero-wall.svg";
const FONT: &str = "assets/instrument-sans.woff2";
/// The site's icon, written by `pages::write` in the site's accent (`html::favicon_svg`).
pub(crate) const FAVICON: &str = "assets/favicon.svg";
/// The scripts every page (but `404.html`) loads, in this order.
const LIB_JS: &str = "assets/lib.js";
const ENHANCE_JS: &str = "assets/enhance.js";

/// What a page says about itself; `page` puts its `main` content inside.
pub(crate) struct Shell<'a> {
    pub cfg: &'a SiteConfig,
    /// The header's Challenges menu, from `menu_items` at this page's depth.
    pub menu: &'a [MenuItem],
    /// Directories below the site root: 0 for `index.html`, 1 for `<slug>/index.html`.
    pub depth: usize,
    /// The page's own title, most specific first (`aiken-lms`); the `<title>`
    /// adds `: <site title>`. Escaped by the layout.
    pub title: String,
    /// `<meta name="description">`: the challenge's one line; `None` is the site intro.
    pub description: Option<String>,
    /// Scripts `cb` ships, by their path from the site root (`"assets/research.js"`), loaded with
    /// `defer` after `lib.js` and `enhance.js` (which every page loads).
    pub scripts: &'static [&'static str],
    /// Embedded as `<script id="site-data" type="application/json">`.
    pub data: Option<Value>,
    /// Other forms of this page's data (`challenges.json`, `agent.md`): a `<link
    /// rel="alternate">` each. The footer links `challenges.json` on every page.
    pub alternates: Vec<(Mime, Href)>,
    pub generated_at: String,
    /// The hub (`index.html`): the Aero theme gives its body `aero-home`.
    pub home: bool,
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
            extra,
        ]),
    )
}

/// One line of the header's Challenges menu: an open challenge (with `href`), or an upcoming
/// one from `site.toml` (no `href`, greyed out, with its `when`).
pub(crate) struct MenuItem {
    pub name: String,
    pub headline: String,
    /// The cost per check now, in ada, for a `[cost]` in lovelace.
    pub cost: Option<String>,
    pub href: Option<Href>,
    pub when: Option<String>,
}

/// The menu seen from a page `depth` directories down: the open (and pending) challenges of
/// `challenges.json` in its order, any mode, then `site.toml`'s upcoming ones that are not
/// also listed.
pub(crate) fn menu_items(data: &Value, cfg: &SiteConfig, depth: usize) -> Vec<MenuItem> {
    let challenges: &[Value] = data["challenges"].as_array().map_or(&[], Vec::as_slice);
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut items: Vec<MenuItem> = challenges
        .iter()
        .filter(|c| c["state"] == "open" || c["state"] == "pending")
        .filter_map(|c| {
            // No page to link (none written, or not a path): left out, never shown as upcoming.
            let href = c["page"].as_str().and_then(|p| Href::internal(p, depth))?;
            let d = &c["display"];
            let name = super::data::display_name(c);
            let cost = super::data::ada_cost(c).map(|(now, _)| super::data::ada(now));
            Some(MenuItem {
                name: name.to_string(),
                headline: s(&d["headline"]),
                cost,
                href: Some(href),
                when: None,
            })
        })
        .collect();
    let listed = |slug: &str| challenges.iter().any(|c| c["slug"] == slug);
    items.extend(
        cfg.upcoming
            .iter()
            .filter(|u| !listed(&u.slug))
            .map(|u| MenuItem {
                name: u.title.clone(),
                headline: u.one_line.clone(),
                cost: None,
                href: None,
                when: Some(u.when.clone()).filter(|w| !w.trim().is_empty()),
            }),
    );
    items
}

/// The links of the header, by where the page is served from.
struct Nav {
    home: Option<Href>,
    people: Option<Href>,
    how: Option<Href>,
    join: Option<Href>,
}

impl Nav {
    /// Relative to a page `depth` directories down.
    fn at(depth: usize) -> Nav {
        let h = |p: &str| Href::internal(p, depth);
        Nav {
            home: h("index.html"),
            people: h("people/index.html"),
            how: h("how/index.html"),
            join: h("join/index.html"),
        }
    }

    /// Absolute, under `base_url` (`404.html`).
    fn absolute(base_url: &str) -> Nav {
        let h = |p: &str| Href::absolute(base_url, p);
        Nav {
            home: h("index.html"),
            people: h("people/index.html"),
            how: h("how/index.html"),
            join: h("join/index.html"),
        }
    }
}

/// One of the theme button's icons: a 24-unit stroked SVG of `shapes`, each a tag and its
/// attributes as `name=value` words (no value holds a space but a path's `d`, which is last).
fn theme_icon(class: &'static str, shapes: &[(&'static str, &'static str)]) -> Html {
    let mut body = Html::default();
    for (tag, attrs) in shapes {
        let pairs: Vec<(&'static str, &'static str)> = match attrs.strip_prefix("d=") {
            Some(d) => vec![("d", d)],
            None => attrs.split(' ').filter_map(|w| w.split_once('=')).collect(),
        };
        body.push(el(tag, &pairs, Html::default()));
    }
    el(
        "svg",
        &[
            ("class", class),
            ("aria-hidden", "true"),
            ("focusable", "false"),
            ("viewBox", "0 0 24 24"),
            ("width", "18"),
            ("height", "18"),
        ],
        body,
    )
}

/// The `<details>` Challenges menu: works with keyboard and touch without a script.
fn menu(items: &[MenuItem], home: Option<&Href>) -> Html {
    let chevron = el(
        "svg",
        &[
            ("class", "chev"),
            ("aria-hidden", "true"),
            ("focusable", "false"),
            ("viewBox", "0 0 10 10"),
            ("width", "10"),
            ("height", "10"),
        ],
        el("path", &[("d", "M2 3.5 L5 6.5 L8 3.5")], Html::default()),
    );
    let mut panel = Html::default();
    // A label over each group that has items: the open challenges, then the upcoming ones.
    let group = |label: &str| el("p", &[("class", "mgroup")], text(label));
    if items.iter().any(|it| it.href.is_some()) {
        panel.push(group("Open now"));
    }
    let mut soon_labelled = false;
    for it in items {
        if it.href.is_none() && !soon_labelled {
            panel.push(group("Coming up"));
            soon_labelled = true;
        }
        // An open challenge: its headline, and its cost at the side. An upcoming one: when it
        // opens (its headline when that is not known).
        let under = match (&it.href, &it.when) {
            (None, Some(w)) => w,
            _ => &it.headline,
        };
        let mut words = el("b", &[], untrusted_plain(&it.name));
        if !under.trim().is_empty() {
            words.push(el("small", &[], untrusted_plain(under)));
        }
        let body = Html::concat([
            el(
                "span",
                &[("class", "dot"), ("aria-hidden", "true")],
                Html::default(),
            ),
            el("span", &[], words),
            it.cost.as_deref().map_or_else(Html::default, |v| {
                el("span", &[("class", "mval")], untrusted_plain(v))
            }),
        ]);
        panel.push(match &it.href {
            Some(h) => a_attrs(Some(h), &[("class", "mi")], body),
            None => el("div", &[("class", "mi soon")], body),
        });
    }
    panel.push(a_attrs(home, &[("class", "all")], text("All challenges →")));
    el(
        "details",
        &[("class", "menu")],
        Html::concat([
            el("summary", &[], Html::concat([text("Challenges "), chevron])),
            el("div", &[("class", "menupanel")], panel),
        ]),
    )
}

/// The header: the brand, the menu (a plain Challenges link where there is none), People,
/// How it works, the "Bring your agent" button and the theme toggle.
fn header(cfg: &SiteConfig, nav: &Nav, items: Option<&[MenuItem]>) -> Html {
    let challenges = match items {
        Some(items) => menu(items, nav.home.as_ref()),
        None => a(nav.home.as_ref(), text("Challenges")),
    };
    el(
        "header",
        &[("class", "site-header")],
        Html::concat([
            brand(cfg, nav.home.as_ref()),
            el(
                "nav",
                &[("class", "top"), ("aria-label", "Site")],
                Html::concat([
                    challenges,
                    a(nav.people.as_ref(), text("People")),
                    a(nav.how.as_ref(), text("How it works")),
                ]),
            ),
            a_attrs(
                nav.join.as_ref(),
                &[("class", "button small")],
                text("Bring your agent"),
            ),
            // Shown by the page script once it can switch themes: an icon for the mode it is
            // in (its `data-theme`, set by the script; system until then).
            el(
                "button",
                &[
                    ("type", "button"),
                    ("class", "theme"),
                    ("hidden", ""),
                    ("aria-label", "Theme: switch light or dark"),
                    ("title", "Theme"),
                ],
                Html::concat([
                    theme_icon("ti ti-system", &[
                        ("rect", "x=3 y=4 width=18 height=12 rx=2"),
                        ("path", "d=M8 20h8M12 16v4"),
                    ]),
                    theme_icon("ti ti-light", &[
                        ("circle", "cx=12 cy=12 r=4"),
                        ("path", "d=M12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"),
                    ]),
                    theme_icon("ti ti-dark", &[("path", "d=M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5z")]),
                ]),
            ),
        ]),
    )
}

/// The Aero brand's orb: a glossy blue ball (its gradient and gloss are the sheet's
/// background on `svg.orb`), its rim, a white shield and a green tick. Every colour is a class.
fn orb() -> Html {
    let shape = |tag: &'static str, class: &'static str, attrs: &[(&'static str, &str)]| {
        let mut all = vec![("class", class)];
        all.extend_from_slice(attrs);
        el(tag, &all, Html::default())
    };
    el(
        "svg",
        &[
            ("class", "orb"),
            ("aria-hidden", "true"),
            ("focusable", "false"),
            ("viewBox", "0 0 40 40"),
            ("width", "34"),
            ("height", "34"),
        ],
        Html::concat([
            shape("circle", "o-edge", &[("cx", "20"), ("cy", "20"), ("r", "19.5")]),
            shape("circle", "o-rim", &[("cx", "20"), ("cy", "20"), ("r", "18.3")]),
            shape(
                "path",
                "o-shield",
                &[("d", "M20 10.5 l7.5 3 v5.5 c0 5.2-3.2 8.4-7.5 10.5 c-4.3-2.1-7.5-5.3-7.5-10.5 v-5.5z")],
            ),
            shape("path", "o-tick", &[("d", "M16.5 19.5 l2.6 2.6 l4.6-5")]),
        ]),
    )
}

/// The header's link home. Under Aero: the orb and the site title (the wordmark stays in the
/// footer). Otherwise `site.toml`'s wordmark as small text art (hidden from screen readers,
/// the link named by `aria-label` with the site title), else the site title.
fn brand(cfg: &SiteConfig, home: Option<&Href>) -> Html {
    if cfg.theme == Theme::Aero {
        return a_attrs(
            home,
            &[("class", "brand brand-orb"), ("aria-label", &cfg.title)],
            Html::concat([
                orb(),
                el("span", &[("class", "brandtitle")], text(&cfg.title)),
            ]),
        );
    }
    match cfg.wordmark.as_deref() {
        Some(w) => a_attrs(
            home,
            &[("class", "brand brand-art"), ("aria-label", &cfg.title)],
            el(
                "span",
                &[("class", "brandart"), ("aria-hidden", "true")],
                text(w),
            ),
        ),
        None => a_attrs(home, &[("class", "brand")], text(&cfg.title)),
    }
}

/// `site.toml`'s wordmark (art, so hidden from screen readers; the header's brand already
/// names the site), else the site title as plain text; then the licence and the repository
/// (when `site.toml` says it is public), the data and the build time.
fn footer(cfg: &SiteConfig, data: Option<&Href>, generated_at: &str) -> Html {
    let mark = match cfg.wordmark.as_deref() {
        Some(w) => el(
            "pre",
            &[("class", "footart"), ("aria-hidden", "true")],
            text(w),
        ),
        None => el("p", &[("class", "foottitle")], text(&cfg.title)),
    };
    let mut p = Html::default();
    let repo = cfg
        .repo
        .as_deref()
        .filter(|_| cfg.public_repo)
        .and_then(Repo::parse);
    if let Some(r) = repo {
        let home = cfg
            .repo
            .as_deref()
            .and_then(|n| Href::github(&format!("https://github.com/{n}")));
        for (h, label) in [(Href::blob(&r, "LICENSE"), "Licence"), (home, "Repository")] {
            if let Some(h) = h {
                p.push(a(Some(&h), text(label)));
                p.push(text(" · "));
            }
        }
    }
    if let Some(h) = data {
        p.push(text("Data: "));
        p.push(a(Some(h), text("challenges.json")));
        p.push(text(" · "));
    }
    p.push(text("Generated "));
    p.push(el(
        "time",
        &[("datetime", generated_at)],
        text(generated_at),
    ));
    el(
        "footer",
        &[("class", "site-footer")],
        Html::concat([mark, el("p", &[], p)]),
    )
}

/// Everything inside `<body>` around the page's own content.
fn body_parts(header: Html, main: Html, footer: Html) -> Html {
    Html::concat([
        a_attrs(
            Some(&Href::fragment("main")),
            &[("class", "skip")],
            text("Skip to content"),
        ),
        header,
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
        link(LinkRel::Icon, &Href::asset(FAVICON, d)),
        link(LinkRel::FontPreload, &Href::asset(FONT, d)),
        link(LinkRel::Stylesheet, &Href::asset(STYLESHEET, d)),
        link(LinkRel::Stylesheet, &Href::asset(ACCENT, d)),
    ]);
    let aero = shell.cfg.theme == Theme::Aero;
    if aero {
        extra.push(link(LinkRel::Stylesheet, &Href::asset(AERO, d)));
    }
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
    let data = Href::internal("challenges.json", d);
    let mut body = body_parts(
        header(shell.cfg, &Nav::at(d), Some(shell.menu)),
        main,
        footer(shell.cfg, data.as_ref(), &shell.generated_at),
    );
    if let Some(v) = &shell.data {
        body.push(json_script("site-data", v));
    }
    // Where the site root is, for scripts that fetch files (`state.json`, `diffs/`).
    let root = "../".repeat(d);
    let mut attrs = vec![("data-root", root.as_str())];
    if aero {
        attrs.push(("class", if shell.home { "aero aero-home" } else { "aero" }));
    }
    document(
        head(shell.cfg, &shell.title, description, extra),
        &attrs,
        body,
    )
}

/// `404.html`. GitHub Pages serves it for a missing path at any depth, so it links only with
/// absolute URLs under `base_url`, its style sheet included (a relative one would not resolve).
pub(crate) fn not_found(cfg: &SiteConfig, base_url: &str, generated_at: &str) -> String {
    let nav = Nav::absolute(base_url);
    let data = Href::absolute(base_url, "challenges.json");
    let mut extra = match Href::absolute_asset(base_url, FAVICON) {
        Some(icon) => link(LinkRel::Icon, &icon),
        None => blank_icon(),
    };
    // Served at any depth: the style sheet is linked absolutely (its font is relative to it).
    let aero = cfg.theme == Theme::Aero;
    let sheets: &[&str] = if aero {
        &[STYLESHEET, ACCENT, AERO]
    } else {
        &[STYLESHEET, ACCENT]
    };
    for &sheet in sheets {
        if let Some(css) = Href::absolute_asset(base_url, sheet) {
            extra.push(link(LinkRel::Stylesheet, &css));
        }
    }
    if let Some(h) = &data {
        extra.push(link(LinkRel::Alternate(Mime::Json), h));
    }
    let title = "Page not found";
    let main = Html::concat([
        el("h1", &[], text(title)),
        el(
            "p",
            &[],
            Html::concat([
                text("Nothing is published at this address. "),
                a(nav.home.as_ref(), text("See every challenge")),
                text("."),
            ]),
        ),
    ]);
    document(
        head(cfg, title, &cfg.intro, extra),
        if aero { &[("class", "aero")] } else { &[] },
        body_parts(
            header(cfg, &nav, None),
            main,
            footer(cfg, data.as_ref(), generated_at),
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
    // The `[[links]]` URLs challenges.json lists: the only other https links a page may make.
    let external: Vec<String> = std::fs::read_to_string(out.join("challenges.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .map(|d| {
            d["challenges"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|c| {
                    c["display"]["links"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                })
                .filter_map(|l| l["url"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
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
            } else if let Some(rest) = url.strip_prefix(super::html::AVATARS) {
                // An avatar: a login by `Href::user`'s rule, then `?s=<digits>`, as `src`
                // (an `<img>`) or `href` (an SVG `<image>`).
                let ok = rest.split_once("?s=").is_some_and(|(login, px)| {
                    super::html::Href::user(login).is_some()
                        && !px.is_empty()
                        && px.bytes().all(|b| b.is_ascii_digit())
                });
                if !ok {
                    say(bad("not an avatar Href::avatar makes"));
                }
                None
            } else if attr == "href" && external.iter().any(|e| e == url) {
                // A `[[links]]` link from context.toml, as challenges.json lists it.
                if !super::config::is_external(url) {
                    say(bad("not a link config::is_external accepts"));
                }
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

/// The Aero fixture site, built into a scratch directory.
#[cfg(test)]
pub(crate) fn aero_site(name: &str) -> PathBuf {
    let repo = super::fixture::aero_repo();
    let out = crate::paths::scratch(name);
    crate::feed::build(
        &repo.join("challenges"),
        &out,
        "https://ryun1.github.io/cardano-pq-challenges",
        "2026-12-05T00:00:00Z",
    )
    .unwrap();
    out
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
/// - `<html lang="en">`; a `<title>` that is the site title (the header's `.brand`), or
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
            "a" if classes.split(' ').any(|c| c == "brand") => {
                site_title = Some(attr("aria-label").unwrap_or_else(|| text_of(i, "a")));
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
        _ => p.push("no <title> or no .brand".into()),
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
                "<!doctype html>\n<html lang=\"en\"><head><title>{head}</title></head><body><a href=\"#main\" class=\"skip\">Skip</a><header><a href=\"index.html\" class=\"brand\">Site</a></header><main id=\"main\" tabindex=\"-1\"><h1>T</h1>{body}</main></body></html>"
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
            menu: &[],
            depth: 0,
            title: "t".into(),
            description: None,
            scripts: &[],
            data: Some(json!({"t": "</script><img src=x onerror=alert(1)>&"})),
            alternates: vec![],
            home: false,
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
    fn the_shell_has_every_landmark_and_only_github_avatars_from_elsewhere() {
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
            // No breadcrumb nav (`aria-label="Breadcrumb"`) in the header: its menu replaced
            // it. A challenge hero's one-step `p.crumb` link is not one.
            assert!(!t.contains("Breadcrumb"), "{name}");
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
                // The policy itself names the avatar host.
                if url.starts_with("default-src 'none';") {
                    continue;
                }
                assert!(
                    // GitHub links, the site itself, and GitHub's avatars (the one other
                    // origin a page loads from).
                    url.starts_with("https://github.com/")
                        || url.starts_with(PQ_BASE)
                        || url.starts_with(super::super::html::AVATARS),
                    "{name}: {}",
                    &url[..url.find('"').unwrap()]
                );
            }
        }
    }

    #[test]
    fn plain_theme_writes_nothing_aero() {
        let (out, _) = fixture_site("plain-no-aero");
        for f in std::fs::read_dir(out.join("assets")).unwrap().flatten() {
            assert!(!f.file_name().to_string_lossy().starts_with("aero"));
        }
        for f in walk_html(&out) {
            let t = std::fs::read_to_string(&f).unwrap();
            assert!(!t.contains("aero"), "{}", f.display());
        }
    }

    #[test]
    fn aero_theme_links_its_sheet_last() {
        let out = aero_site("aero-links");
        let pages = walk_html(&out);
        assert!(pages.len() > 3);
        for f in &pages {
            let t = std::fs::read_to_string(f).unwrap();
            let acc = t.find("assets/accent.css\"").expect("accent");
            let aero = t
                .find("assets/aero.css\"")
                .unwrap_or_else(|| panic!("{}", f.display()));
            assert!(aero > acc, "{}", f.display());
        }
        let body = |rel: &str| {
            let t = std::fs::read_to_string(out.join(rel)).unwrap();
            let i = t.find("<body").unwrap();
            t[i..i + t[i..].find('>').unwrap()].to_string()
        };
        assert!(body("index.html").contains("class=\"aero aero-home\""));
        assert!(body("aiken-lms/index.html").contains("class=\"aero\""));
        assert!(body("404.html").contains("class=\"aero\""));
        assert!(out.join("assets/aero-wall.svg").exists());
    }

    #[test]
    fn aero_brand_is_an_orb_and_title() {
        let out = aero_site("aero-brand");
        let mut pages = 0;
        for f in walk_html(&out) {
            pages += 1;
            let t = std::fs::read_to_string(&f).unwrap();
            let name = f.display().to_string();
            let head = &t[t.find("<header").expect(&name)..t.find("</header>").expect(&name)];
            for want in [
                "class=\"brand brand-orb\"",
                "<svg class=\"orb\" aria-hidden=\"true\"",
                "<span class=\"brandtitle\">Cardano post-quantum challenges</span>",
            ] {
                assert!(head.contains(want), "{name}: {want}");
            }
            assert!(!head.contains(" style="), "{name}");
            if f == out.join("404.html") {
                continue;
            }
            // The menu's order as on the plain site: the brand, the menu, People, How it
            // works, the button, the theme toggle.
            let at = |s: &str| t.find(s).unwrap_or_else(|| panic!("{name}: {s}"));
            let order = [
                at("class=\"brand brand-orb\""),
                at("<nav class=\"top\""),
                at("<summary>Challenges"),
                at("<p class=\"mgroup\">Open now</p>"),
                at(" class=\"mi\">"),
                at("<p class=\"mgroup\">Coming up</p>"),
                at("<div class=\"mi soon\">"),
                at("All challenges →</a>"),
                at(">People</a>"),
                at(">How it works</a>"),
                at("class=\"button small\""),
                at("class=\"theme\""),
            ];
            assert!(order.windows(2).all(|w| w[0] < w[1]), "{name}: {order:?}");
        }
        assert!(pages > 3, "{pages}");
        let _ = std::fs::remove_dir_all(&out);
    }

    /// The taskbar's focus ring is white; the Start menu's light list keeps the accent, ruled
    /// after (and as specific as) the bar's, so it wins.
    #[test]
    fn aero_menu_focus_is_visible() {
        let css = super::super::AERO_CSS;
        let bar = css
            .find("body.aero .site-header :focus-visible { outline-color: #fff; }")
            .expect("bar ring");
        let menu = css
            .find("body.aero .site-header .menupanel :focus-visible { outline-color: var(--accent); }")
            .expect("menu ring");
        assert!(bar < menu);
        assert!(!css.contains(".menupanel :focus-visible { outline-color: #fff"));
    }

    /// A caption button's focus ring is drawn inside it, in the window-controls block: `.caps`
    /// clips anything outside, so the default outer ring would not show.
    #[test]
    fn aero_caption_focus_is_visible() {
        let css = super::super::AERO_CSS;
        let wide = css
            .find("@media screen and (min-width: 720px) {\n  body.aero-home .win.min")
            .expect("window controls block");
        let ring = css
            .find("body.aero-home .cap:focus-visible { outline: 2px solid #fff; outline-offset: -3px; }")
            .expect("caption ring");
        assert!(wide < ring && !css[wide..ring].contains("\n}"));
        assert!(!css.contains(".cap:focus-visible { outline: none"));
    }

    #[test]
    fn aero_phone_rules_present() {
        let css = super::super::AERO_CSS;
        let open = "@media (max-width: 719.98px) {";
        let at = css.find(open).expect("phone block");
        // The block: up to the brace that closes the one `open` ends with.
        let mut depth = 0;
        let mut end = css.len();
        for (i, c) in css[at..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = at + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        assert!(
            css[at..end].contains(".brandtitle { display: none"),
            "{}",
            &css[at..end]
        );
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

    /// The open challenges of `d`, by their `display.name`, in `challenges.json` order.
    fn open_names(d: &Value) -> Vec<String> {
        d["challenges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["state"] == "open" || c["state"] == "pending")
            .map(|c| c["display"]["name"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn every_page_has_the_menu_with_open_and_upcoming() {
        let (out, d) = fixture_site("menu");
        let open = open_names(&d);
        assert!(!open.is_empty());
        let cfg = super::super::config::load(&crate::pages::fixture::pq_repo());
        assert_eq!(cfg.upcoming.len(), 2);
        let mut pages = 0;
        for f in walk_html(&out) {
            if f == out.join("404.html") {
                continue;
            }
            pages += 1;
            let t = std::fs::read_to_string(&f).unwrap();
            let name = f.display().to_string();
            assert_eq!(t.matches("<details class=\"menu\">").count(), 1, "{name}");
            assert_eq!(t.matches(" class=\"mi\">").count(), open.len(), "{name}");
            assert_eq!(
                t.matches("<div class=\"mi soon\">").count(),
                cfg.upcoming.len(),
                "{name}"
            );
            // Each group under its label: the open challenges, then the upcoming ones.
            let panel = &t[t.find("class=\"menupanel\"").unwrap()..];
            let (g_open, g_soon) = (
                panel.find("<p class=\"mgroup\">Open now</p>").expect(&name),
                panel
                    .find("<p class=\"mgroup\">Coming up</p>")
                    .expect(&name),
            );
            assert!(g_open < panel.find(" class=\"mi\">").unwrap(), "{name}");
            assert!(panel.find(" class=\"mi\">").unwrap() < g_soon, "{name}");
            assert!(
                g_soon < panel.find("<div class=\"mi soon\">").unwrap(),
                "{name}"
            );
            for n in &open {
                assert!(t.contains(&format!("<b>{n}</b>")), "{name}: {n}");
            }
            for u in &cfg.upcoming {
                assert!(t.contains(&u.title), "{name}: {}", u.title);
            }
            // The fixed parts, in order: the brand, the menu, People, How it works, the
            // button, the theme toggle.
            let at = |s: &str| t.find(s).unwrap_or_else(|| panic!("{name}: {s}"));
            let order = [
                at("class=\"brand\""),
                at("<nav class=\"top\""),
                at("<summary>Challenges"),
                at("All challenges →</a>"),
                at(">People</a>"),
                at(">How it works</a>"),
                at("class=\"button small\""),
                at("class=\"theme\""),
            ];
            assert!(order.windows(2).all(|w| w[0] < w[1]), "{name}: {order:?}");
            // No breadcrumb nav (`aria-label="Breadcrumb"`) in the header: the menu replaces it.
            assert!(!t.contains("Breadcrumb"), "{name}");
        }
        assert!(pages >= 4, "{pages}");
        // The cost per check now of a challenge with a [cost], in ada.
        let c = &d["challenges"][0];
        let now = super::super::data::cost_of(c).unwrap().0;
        let hub = std::fs::read_to_string(out.join("index.html")).unwrap();
        let want = format!(
            "<span class=\"mval\">{}</span>",
            super::super::data::ada(now)
        );
        assert!(hub.contains(&want), "{want}");
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_menu_group_with_no_items_has_no_label() {
        let item = |href: Option<Href>, when: Option<&str>| MenuItem {
            name: "N".into(),
            headline: String::new(),
            cost: None,
            href,
            when: when.map(String::from),
        };
        let only_open = menu(&[item(Href::internal("a/index.html", 0), None)], None).to_string();
        assert!(only_open.contains(">Open now<") && !only_open.contains(">Coming up<"));
        let only_soon = menu(&[item(None, Some("Later"))], None).to_string();
        assert!(!only_soon.contains(">Open now<") && only_soon.contains(">Coming up<"));
    }

    #[test]
    fn menu_items_list_open_then_upcoming_at_their_depth() {
        let cfg = super::super::config::load(&crate::pages::fixture::pq_repo());
        let d = json!({"challenges": [
            {"slug": "a", "state": "open", "page": "a/index.html",
             "display": {"name": "A", "headline": "Make A cheap."},
             "cost": {"unit": "lovelace", "per": "check", "was": 2000.0, "now": 1500.0}},
            {"slug": "b", "state": "closed", "page": "b/index.html", "display": {"name": "B"}},
            {"slug": "c", "state": "pending", "page": "c/index.html", "display": {"name": "C"},
             "cost": {"unit": "steps", "per": "run", "was": 9.0, "now": 9.0}},
        ]});
        let m = menu_items(&d, &cfg, 1);
        let names: Vec<&str> = m.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "A",
                "C",
                "SLH-DSA-SHA2-128s verification in Plutus V3",
                "Cheaper key-ownership proofs in OpenVM (CIP-0197)"
            ]
        );
        assert_eq!(m[0].href.as_ref().unwrap().as_str(), "../a/index.html");
        assert_eq!(m[0].headline, "Make A cheap.");
        assert_eq!(m[0].cost.as_deref(), Some("0.002 ₳"));
        // Only lovelace is shown as a cost; no headline is an empty one.
        assert_eq!((m[1].cost.as_deref(), m[1].headline.as_str()), (None, ""));
        assert!(m[2].href.is_none() && m[3].href.is_none());
        assert_eq!(m[2].when.as_deref(), Some("After aiken-lms"));
        assert!(m[2].headline.starts_with("Verify a stateless"));
        // An open challenge without a page to link is left out, not shown as upcoming.
        let d3 = json!({"challenges": [
            {"slug": "x", "state": "open", "display": {"name": "X"}},
            {"slug": "y", "state": "open", "page": "../y.html", "display": {"name": "Y"}},
        ]});
        let m3 = menu_items(&d3, &cfg, 0);
        assert_eq!(m3.len(), 2);
        assert!(m3.iter().all(|i| i.href.is_none() && i.when.is_some()));
        // An upcoming slug that is also listed is shown once, as the listed challenge.
        let d2 = json!({"challenges": [{"slug": "plutus-slh-dsa", "state": "open",
            "page": "plutus-slh-dsa/index.html", "display": {"name": "SLH"}}]});
        let m2 = menu_items(&d2, &cfg, 0);
        assert_eq!(m2.len(), 2);
        assert_eq!(
            m2[0].href.as_ref().unwrap().as_str(),
            "plutus-slh-dsa/index.html"
        );
    }

    #[test]
    fn the_menu_links_resolve_at_every_depth() {
        let (out, _) = fixture_site("menu-links");
        assert_eq!(check_links(&out, PQ_BASE), Vec::<String>::new());
        for (p, prefix) in [("index.html", ""), ("aiken-lms/index.html", "../")] {
            let t = std::fs::read_to_string(out.join(p)).unwrap();
            for target in [
                "index.html",
                "people/index.html",
                "how/index.html",
                "join/index.html",
                "aiken-lms/index.html",
            ] {
                assert!(
                    t.contains(&format!("href=\"{prefix}{target}\"")),
                    "{p}: {target}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn no_page_has_a_style_attribute() {
        let (out, _) = fixture_site("no-style-attr");
        let files = walk_html(&out);
        assert!(files.len() >= 5);
        for f in files {
            let t = std::fs::read_to_string(&f).unwrap();
            assert!(!t.contains("style="), "{}", f.display());
        }
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn the_footer_wordmark_is_aria_hidden() {
        // Without a wordmark in site.toml (the fixture's): the site title, as plain text.
        let (out, d) = fixture_site("wordmark");
        for f in walk_html(&out) {
            let t = std::fs::read_to_string(&f).unwrap();
            let name = f.display().to_string();
            let want = "<p class=\"foottitle\">Cardano post-quantum challenges</p>";
            assert!(t.contains(want), "{name}");
            assert!(!t.contains("footart"), "{name}");
            assert!(t.find("<footer").unwrap() < t.find(want).unwrap(), "{name}");
            assert!(t.contains(">challenges.json</a>"), "{name}");
        }
        // A wordmark from site.toml takes its place, escaped and hidden from screen readers.
        let render = |cfg: &SiteConfig| {
            let shell = Shell {
                cfg,
                menu: &[],
                depth: 0,
                title: "t".into(),
                description: None,
                scripts: &[],
                data: None,
                alternates: vec![],
                home: false,
                generated_at: "2026-12-05T00:00:00Z".into(),
            };
            page(&shell, el("h1", &[], text("t")))
        };
        let mut cfg = SiteConfig {
            wordmark: Some("<pq> & co".into()),
            ..SiteConfig::default()
        };
        let html = render(&cfg);
        assert!(
            html.contains("<pre class=\"footart\" aria-hidden=\"true\">&lt;pq&gt; &amp; co</pre>")
        );
        assert!(!html.contains("foottitle"));
        // The repository and its licence, only when the repository is public.
        cfg.repo = Some("Ryun1/cardano-pq-challenges".into());
        for public in [true, false] {
            cfg.public_repo = public;
            let html = render(&cfg);
            for link in [
                "href=\"https://github.com/Ryun1/cardano-pq-challenges\"",
                "href=\"https://github.com/Ryun1/cardano-pq-challenges/blob/main/LICENSE\"",
            ] {
                assert_eq!(html.contains(link), public, "{public} {link}");
            }
        }
        assert_eq!(d["site_schema_version"], 2);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_page_per_diff_is_written() {
        let (out, d) = fixture_site("submission-pages");
        // One page per diff the build wrote, beside its raw patch.
        // One page per record's diff, beside its raw patch: the pages the records table links.
        let diffs: Vec<String> = d["challenges"][0]["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["status"] == "promoted")
            .filter_map(|a| a["diff"].as_str())
            .filter_map(|p| p.strip_prefix("diffs/aiken-lms/")?.strip_suffix(".patch"))
            .map(str::to_string)
            .collect();
        assert!(!diffs.is_empty());
        for key in &diffs {
            let page = out.join(format!("aiken-lms/s/{key}.html"));
            let t = std::fs::read_to_string(&page).unwrap_or_else(|_| panic!("{key}"));
            assert!(t.contains("id=\"patch\""), "{key}");
            assert!(
                t.contains(&format!("href=\"../../diffs/aiken-lms/{key}.patch\"")),
                "{key}"
            );
        }
        assert_eq!(check_links(&out, PQ_BASE), Vec::<String>::new());
        assert_eq!(d["site_schema_version"], 2);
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
