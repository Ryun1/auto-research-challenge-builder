//! `site.toml` at the repo root: the site's identity (title, intro, repo
//! link, accent colours, setup steps, upcoming challenges). Optional and
//! maintainer-written, but its values end up in page markup and CSS, so it is
//! parsed strictly: a value that breaks a rule is a problem, never passed
//! through. A missing or broken file never fails `cb feed`: the site falls
//! back to the default identity.

use crate::patch::is_id;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub(crate) const FILE: &str = "site.toml";
/// The page backgrounds the accents are checked against: the paper (`--bg`) and the surface
/// (`--card`: cards, tables, code, buttons) of each scheme, as `style.css` sets them.
pub(crate) const PAPER_LIGHT: &str = "#F7F7F5";
pub(crate) const PAPER_DARK: &str = "#0E1016";
pub(crate) const SURFACE_LIGHT: &str = "#FFFFFF";
pub(crate) const SURFACE_DARK: &str = "#161922";
/// The same two backgrounds under `theme = "aero"`; its accents are checked against these as well.
pub(crate) const AERO_PAPER_LIGHT: &str = "#EEF4FA";
pub(crate) const AERO_PAPER_DARK: &str = "#08121F";
pub(crate) const AERO_SURFACE_LIGHT: &str = "#FFFFFF";
pub(crate) const AERO_SURFACE_DARK: &str = "#0E1D33";
/// (light, dark)
pub(crate) const DEFAULT_ACCENT: (&str, &str) = ("#0F6B7A", "#5CC3D1");
/// WCAG AA for normal text.
const MIN_CONTRAST: f64 = 4.5;

const MAX_TITLE: usize = 80;
const MAX_INTRO: usize = 600;
const MAX_SETUP: usize = 4;
const MAX_SETUP_LINE: usize = 120;
const MAX_UPCOMING: usize = 8;
const MAX_UPCOMING_TITLE: usize = 120;
const MAX_ONE_LINE: usize = 200;
const MAX_WHEN: usize = 80;
const MAX_LINK: usize = 200;
const LINK_PREFIX: &str = "https://github.com/";
const MAX_HEADLINE: usize = 120;
const WORDMARK: (usize, usize) = (4, 60); // lines, columns

/// `scripts/[a-z0-9_-]+\.sh`
fn is_join(s: &str) -> bool {
    s.strip_prefix("scripts/")
        .and_then(|r| r.strip_suffix(".sh"))
        .is_some_and(|n| {
            !n.is_empty()
                && n.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
                })
        })
}

/// The look of the site: `plain` (the default) or `aero`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize)]
pub(crate) enum Theme {
    #[default]
    Plain,
    Aero,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct SiteConfig {
    pub title: String,
    pub intro: String,
    /// `owner/name` on GitHub.
    pub repo: Option<String>,
    /// Whether the repo can be linked to (the builder's own is private).
    pub public_repo: bool,
    /// `#rrggbb`, lower-case, ≥ 4.5:1 on `PAPER_LIGHT` and `SURFACE_LIGHT`.
    pub accent: String,
    /// `#rrggbb`, lower-case, ≥ 4.5:1 on `PAPER_DARK` and `SURFACE_DARK`.
    pub accent_dark: String,
    /// Commands a participant runs first, one per line.
    pub setup: Vec<String>,
    pub upcoming: Vec<Upcoming>,
    /// The hub's headline, in place of the default.
    pub headline: Option<String>,
    /// Text art for the footer of every page, in place of the site title.
    pub wordmark: Option<String>,
    /// The join script, `scripts/[a-z0-9_-]+.sh`, relative to the repo root.
    pub join: Option<String>,
    pub theme: Theme,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Upcoming {
    pub slug: String,
    pub title: String,
    pub one_line: String,
    /// Free text, e.g. "January 2027"; empty when unknown.
    pub when: String,
    /// A `https://github.com/` URL.
    pub link: Option<String>,
}

impl Default for SiteConfig {
    fn default() -> Self {
        SiteConfig {
            title: "Auto-research challenges".into(),
            intro: String::new(),
            repo: None,
            public_repo: true,
            accent: DEFAULT_ACCENT.0.to_ascii_lowercase(),
            accent_dark: DEFAULT_ACCENT.1.to_ascii_lowercase(),
            setup: Vec::new(),
            upcoming: Vec::new(),
            headline: None,
            wordmark: None,
            join: None,
            theme: Theme::Plain,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    site: RawSite,
    #[serde(default)]
    upcoming: Vec<RawUpcoming>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSite {
    title: String,
    intro: Option<String>,
    repo: Option<String>,
    public_repo: Option<bool>,
    accent: Option<String>,
    accent_dark: Option<String>,
    setup: Option<Vec<String>>,
    headline: Option<String>,
    wordmark: Option<String>,
    join: Option<String>,
    theme: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawUpcoming {
    slug: String,
    title: String,
    one_line: String,
    when: Option<String>,
    link: Option<String>,
}

fn text(p: &mut Vec<String>, field: &str, v: &str, max: usize, required: bool) {
    if required && v.trim().is_empty() {
        p.push(format!("{field}: must not be empty"));
    }
    if v.chars().count() > max {
        p.push(format!("{field}: at most {max} characters"));
    }
}

/// `[A-Za-z0-9-]{1,39}/[A-Za-z0-9._-]{1,100}`
pub(crate) fn is_repo(s: &str) -> bool {
    let Some((owner, name)) = s.split_once('/') else {
        return false;
    };
    (1..=39).contains(&owner.len())
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && (1..=100).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// A `https://github.com/` URL of at most `MAX_LINK` characters with nothing
/// that could end an attribute or a URL early, and no `patch::is_invisible`
/// character (bidi, zero-width): the page renders exactly what this accepts.
pub(crate) fn is_link(s: &str) -> bool {
    s.starts_with(LINK_PREFIX)
        && s.chars().count() <= MAX_LINK
        && !s.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || crate::patch::is_invisible(c)
                || matches!(c, '"' | '<' | '>' | '\\')
        })
}

/// An `https://` URL for `context.toml`'s `[[links]]`: at most 300 ASCII characters of
/// `[A-Za-z0-9]` and `-._~:/?#[]!$&'()*+,;=%`, a host of `[A-Za-z0-9.-]` with a dot and no
/// credentials. So nothing in it can end an attribute, start markup or reorder text.
pub(crate) fn is_external(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    s.len() <= 300
        && host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~:/?#[]!$&'()*+,;=%".contains(&b))
}

/// A parsed `#rrggbb` colour: three channels, so no string from `site.toml`
/// reaches the page's CSS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rgb(pub [u8; 3]);

impl Rgb {
    pub fn parse(s: &str) -> Option<Rgb> {
        rgb(s).map(Rgb)
    }
}

impl SiteConfig {
    /// (light, dark) accents as colours; each falls back to `DEFAULT_ACCENT`
    /// (it cannot fail to parse: `parse` refuses a value that is not `#rrggbb`).
    pub fn accents(&self) -> (Rgb, Rgb) {
        let or = |v: &str, d: &str| {
            Rgb::parse(v)
                .or_else(|| Rgb::parse(d))
                .unwrap_or(Rgb([0; 3]))
        };
        (
            or(&self.accent, DEFAULT_ACCENT.0),
            or(&self.accent_dark, DEFAULT_ACCENT.1),
        )
    }
}

/// `#rrggbb` as its three channels.
fn rgb(s: &str) -> Option<[u8; 3]> {
    let hex = s.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let ch = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([ch(0)?, ch(2)?, ch(4)?])
}

/// WCAG 2 relative luminance.
fn luminance([r, g, b]: [u8; 3]) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// WCAG 2 contrast ratio of two #rrggbb colours (≥ 1.0); None if either is not #rrggbb.
pub(crate) fn contrast(a: &str, b: &str) -> Option<f64> {
    let (la, lb) = (luminance(rgb(a)?), luminance(rgb(b)?));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    Some((hi + 0.05) / (lo + 0.05))
}

/// The backgrounds an accent is held to: the plain pair, and the aero pair too under aero.
fn backgrounds<'a>(plain: [&'a str; 2], aero_pair: [&'a str; 2], aero: bool) -> Vec<&'a str> {
    let mut v = plain.to_vec();
    if aero {
        v.extend(aero_pair);
    }
    v
}

/// An accent given in `site.toml`, lower-cased, or the default.
fn accent(
    p: &mut Vec<String>,
    field: &str,
    v: Option<String>,
    backgrounds: &[&str],
    default: &str,
) -> String {
    let Some(v) = v else {
        return default.to_ascii_lowercase();
    };
    for &bg in backgrounds {
        match contrast(&v, bg) {
            None => {
                p.push(format!("{field}: #rrggbb"));
                break;
            }
            Some(r) if r < MIN_CONTRAST => p.push(format!(
                "{field}: contrast {r:.2}:1 on {bg}, at least {MIN_CONTRAST}:1"
            )),
            Some(_) => {}
        }
    }
    v.to_ascii_lowercase()
}

/// One problem for a TOML error, naming the line it is on (the line names the
/// key when the message, e.g. a type mismatch, does not).
fn toml_problem(src: &str, e: &toml::de::Error) -> String {
    let msg = e.message().trim();
    match e.span() {
        Some(span) => {
            let start = span.start.min(src.len());
            let n = src
                .get(..start)
                .map_or(0, |s| s.bytes().filter(|b| *b == b'\n').count());
            match src.lines().nth(n).map(str::trim) {
                Some(line) if !line.is_empty() => format!("line {}: {msg} (in `{line}`)", n + 1),
                _ => format!("line {}: {msg}", n + 1),
            }
        }
        None => msg.to_string(),
    }
}

/// Strict parse: every problem, or the config.
pub(crate) fn parse(src: &str) -> Result<SiteConfig, Vec<String>> {
    let raw: Raw = toml::from_str(src).map_err(|e| vec![toml_problem(src, &e)])?;
    let mut p = Vec::new();
    let s = raw.site;
    text(&mut p, "title", &s.title, MAX_TITLE, true);
    let intro = s.intro.unwrap_or_default();
    text(&mut p, "intro", &intro, MAX_INTRO, false);
    if let Some(r) = &s.repo {
        if !is_repo(r) {
            p.push("repo: owner/name, [A-Za-z0-9-]{1,39}/[A-Za-z0-9._-]{1,100}".into());
        }
    }
    let theme = match s.theme.as_deref() {
        None | Some("plain") => Theme::Plain,
        Some("aero") => Theme::Aero,
        Some(_) => {
            p.push("theme: \"plain\" or \"aero\"".into());
            Theme::Plain
        }
    };
    let aero = theme == Theme::Aero;
    let accent_light = accent(
        &mut p,
        "accent",
        s.accent,
        &backgrounds(
            [PAPER_LIGHT, SURFACE_LIGHT],
            [AERO_PAPER_LIGHT, AERO_SURFACE_LIGHT],
            aero,
        ),
        DEFAULT_ACCENT.0,
    );
    let accent_dark = accent(
        &mut p,
        "accent_dark",
        s.accent_dark,
        &backgrounds(
            [PAPER_DARK, SURFACE_DARK],
            [AERO_PAPER_DARK, AERO_SURFACE_DARK],
            aero,
        ),
        DEFAULT_ACCENT.1,
    );
    let setup = s.setup.unwrap_or_default();
    if setup.len() > MAX_SETUP {
        p.push(format!("setup: at most {MAX_SETUP} items"));
    }
    for (i, l) in setup.iter().enumerate() {
        let f = format!("setup[{i}]");
        text(&mut p, &f, l, MAX_SETUP_LINE, true);
        if l.chars().any(char::is_control) {
            p.push(format!("{f}: no control characters"));
        }
        // Pasted into a shell as it is: `#` is not a comment in an interactive zsh, and `<`
        // or `>` would redirect.
        if l.contains(['#', '<', '>']) {
            p.push(format!(
                "{f}: no #, < or > (the line is pasted into a shell)"
            ));
        }
    }
    if let Some(h) = &s.headline {
        if let Some(e) = crate::context::display_text(h, MAX_HEADLINE, false, true) {
            p.push(format!("headline: {e}"));
        }
    }
    if let Some(w) = &s.wordmark {
        if let Some(e) = crate::context::art(w, WORDMARK.0, WORDMARK.1) {
            p.push(format!("wordmark: {e}"));
        }
    }
    if let Some(j) = &s.join {
        if !is_join(j) {
            p.push("join: a path scripts/<name>.sh, the name of a-z 0-9 _ -".into());
        }
    }
    if raw.upcoming.len() > MAX_UPCOMING {
        p.push(format!("upcoming: at most {MAX_UPCOMING} items"));
    }
    let upcoming = raw
        .upcoming
        .into_iter()
        .enumerate()
        .map(|(i, u)| {
            let f = |k: &str| format!("upcoming[{i}].{k}");
            if !is_id(&u.slug) {
                p.push(format!("{}: [a-z0-9][a-z0-9-]{{2,62}}", f("slug")));
            }
            text(&mut p, &f("title"), &u.title, MAX_UPCOMING_TITLE, true);
            text(&mut p, &f("one_line"), &u.one_line, MAX_ONE_LINE, true);
            let when = u.when.unwrap_or_default();
            text(&mut p, &f("when"), &when, MAX_WHEN, false);
            if let Some(l) = &u.link {
                if !is_link(l) {
                    p.push(format!(
                        "{}: a {LINK_PREFIX} URL of at most {MAX_LINK} characters, with no whitespace, invisible characters, \", <, > or \\",
                        f("link")
                    ));
                }
            }
            Upcoming {
                slug: u.slug,
                title: u.title,
                one_line: u.one_line,
                when,
                link: u.link,
            }
        })
        .collect();
    if !p.is_empty() {
        return Err(p);
    }
    Ok(SiteConfig {
        title: s.title,
        intro,
        repo: s.repo,
        public_repo: s.public_repo.unwrap_or(true),
        accent: accent_light,
        accent_dark,
        setup,
        upcoming,
        headline: s.headline,
        wordmark: s.wordmark,
        join: s.join,
        theme,
    })
}

/// `<repo_root>/site.toml`: missing → default; broken → each problem on stderr prefixed "site.toml: ", then default.
pub(crate) fn load(repo_root: &Path) -> SiteConfig {
    let problems = match std::fs::read_to_string(repo_root.join(FILE)) {
        Ok(src) => match parse(&src) {
            Ok(c) => return c,
            Err(p) => p,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SiteConfig::default(),
        Err(e) => vec![e.to_string()],
    };
    for p in problems {
        eprintln!("{FILE}: {p}");
    }
    SiteConfig::default()
}

/// The repo root for a challenges root: its parent, or "." when that is empty.
pub(crate) fn repo_root(root: &Path) -> PathBuf {
    match root.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_toml_parses_and_defaults() {
        let c = parse("[site]\ntitle = \"PQ\"\nrepo = \"Ryun1/cardano-pq-challenges\"\naccent = \"#5B3FD1\"\naccent_dark = \"#b4a6ff\"\nsetup = [\"scripts/get-cb.sh\"]\n\n[[upcoming]]\nslug = \"plutus-slh-dsa\"\ntitle = \"SLH-DSA\"\none_line = \"x\"\n").unwrap();
        assert_eq!(c.title, "PQ");
        assert_eq!(c.accent, "#5b3fd1");
        assert!(c.public_repo);
        assert_eq!(c.upcoming[0].slug, "plutus-slh-dsa");
        assert_eq!(c.upcoming[0].link, None);
        let d = SiteConfig::default();
        assert_eq!(
            (d.title.as_str(), d.repo.clone()),
            ("Auto-research challenges", None)
        );
        let dir = crate::paths::scratch("site-toml-none");
        assert_eq!(load(&dir).title, "Auto-research challenges");
    }

    #[test]
    fn site_toml_refusals() {
        for (src, needle) in [
            ("[site]\ntitle = \"\"\n", "title"),
            ("[site]\ntitle = \"t\"\nrepo = \"a/b/c\"\n", "repo"),
            ("[site]\ntitle = \"t\"\naccent = \"#ffff00\"\n", "accent"), // 1.01:1 on the paper
            ("[site]\ntitle = \"t\"\naccent = \"red\"\n", "accent"),
            ("[site]\ntitle = \"t\"\nsetup = [\"a\\nb\"]\n", "setup"),
            ("[site]\ntitle = \"t\"\nsetup = [\"get-cb   # fetch cb\"]\n", "setup[0]: no #"),
            ("[site]\ntitle = \"t\"\nsetup = [\"get-cb > log\"]\n", "setup[0]: no #"),
            ("[site]\ntitle = \"t\"\nlogo = \"x\"\n", "logo"),
            ("[site]\ntitle = \"t\"\n[[upcoming]]\nslug = \"x\"\ntitle = \"t\"\none_line = \"o\"\n", "slug"),
            ("[site]\ntitle = \"t\"\n[[upcoming]]\nslug = \"abc\"\ntitle = \"t\"\none_line = \"o\"\nlink = \"javascript:alert(1)\"\n", "link"),
        ] {
            let e = parse(src).unwrap_err().join("; ");
            assert!(e.contains(needle), "{src}: {e}");
        }
        let dir = crate::paths::scratch("site-toml-broken");
        std::fs::create_dir_all(&dir).unwrap(); // `paths::scratch` names the directory without creating it
        std::fs::write(dir.join("site.toml"), "[site]\ntitle = 3\n").unwrap();
        assert_eq!(load(&dir).title, "Auto-research challenges"); // warns, never fails
    }

    #[test]
    fn site_toml_headline_wordmark_join() {
        let c = parse("[site]\ntitle = \"T\"\nheadline = \"Make it cheap.\"\nwordmark = \"\"\"\n█▀█ █▀█\n█▀▀ ▀▀█\n\"\"\"\njoin = \"scripts/join.sh\"\n").unwrap();
        assert_eq!(c.headline.as_deref(), Some("Make it cheap."));
        assert_eq!(c.wordmark.as_deref(), Some("█▀█ █▀█\n█▀▀ ▀▀█\n"));
        assert_eq!(c.join.as_deref(), Some("scripts/join.sh"));
        let d = parse("[site]\ntitle = \"T\"\n").unwrap();
        assert_eq!((d.headline, d.wordmark, d.join), (None, None, None));
        let five: String = (0..5).map(|_| "ab\n").collect();
        for (extra, needle) in [
            (format!("headline = \"{}\"", "x".repeat(121)), "headline"),
            ("headline = \"a\u{202E}b\"".to_string(), "headline"),
            (format!("wordmark = \"\"\"\n{five}\"\"\""), "wordmark"),
            (format!("wordmark = \"{}\"", "x".repeat(61)), "wordmark"),
            ("wordmark = \"a\tb\"".to_string(), "wordmark"),
            ("wordmark = \"a…b\"".to_string(), "wordmark"),
            ("wordmark = \"\"".to_string(), "wordmark"),
            ("wordmark = \" \\n \"".to_string(), "wordmark"),
            ("headline = \" \"".to_string(), "headline"),
        ] {
            let e = parse(&format!("[site]\ntitle = \"T\"\n{extra}\n"))
                .unwrap_err()
                .join("; ");
            assert!(e.starts_with(needle), "{extra}: {e}");
        }
    }

    #[test]
    fn a_join_path_outside_scripts_is_refused() {
        for bad in [
            "../x.sh",
            "scripts/x",
            "scripts/.sh",
            "/scripts/x.sh",
            "scripts/a/b.sh",
            "scripts/X.sh",
            "scripts/x.sh ",
        ] {
            let e = parse(&format!("[site]\ntitle = \"T\"\njoin = \"{bad}\"\n"))
                .unwrap_err()
                .join("; ");
            assert!(e.starts_with("join:"), "{bad}: {e}");
        }
        assert!(parse("[site]\ntitle = \"T\"\njoin = \"scripts/join_pq-2.sh\"\n").is_ok());
    }

    /// The builder's own `site.toml` is valid (`load` would only warn).
    #[test]
    fn the_builders_site_toml_parses() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let src = std::fs::read_to_string(root.join(FILE)).unwrap();
        let c = parse(&src).unwrap_or_else(|p| panic!("{p:?}"));
        assert!(!c.public_repo);
        assert_eq!(repo_root(&root.join("challenges")), root);
        assert_eq!(repo_root(Path::new("challenges")), PathBuf::from("."));
    }

    /// The field names a strict parser accepts, read from its own "unknown field" message
    /// (`expected one of `a`, `b`, …`), so a field added to the parser is found here.
    fn accepted_fields<T: serde::de::DeserializeOwned>(src: &str) -> Vec<String> {
        let e = match toml::from_str::<T>(src) {
            Ok(_) => panic!("{src:?} parsed: the probe field `zz` was accepted"),
            Err(e) => e.message().to_string(),
        };
        let (_, expected) = e
            .split_once("expected")
            .unwrap_or_else(|| panic!("no field list in {e:?}"));
        let names: Vec<String> = expected
            .split('`')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect();
        assert!(!names.is_empty(), "no field names in {e:?}");
        names
    }

    /// `docs/site.md` names every key of `site.toml` (`[site]`, `[[upcoming]]`) and of
    /// `context.toml`'s `[[metrics]]` and display fields, backticked, as the parsers define
    /// them.
    #[test]
    fn docs_name_every_site_toml_key() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/site.md");
        let doc =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut missing = Vec::new();
        // The tables: `[site]` and `[[upcoming]]`.
        for table in accepted_fields::<Raw>("zz = 1\n[site]\ntitle = \"x\"\n") {
            if !doc.contains(&format!("`[{table}]`")) && !doc.contains(&format!("`[[{table}]]`")) {
                missing.push(format!("table {table}"));
            }
        }
        let fields = [
            (
                "[site]",
                accepted_fields::<RawSite>("title = \"x\"\nzz = 1\n"),
            ),
            (
                "[[upcoming]]",
                accepted_fields::<RawUpcoming>(
                    "slug = \"abc\"\ntitle = \"t\"\none_line = \"o\"\nzz = 1\n",
                ),
            ),
            (
                "[[metrics]]",
                accepted_fields::<crate::context::MetricLabel>(
                    "key = \"a\"\nlabel = \"l\"\nzz = 1\n",
                ),
            ),
        ];
        // `context.toml`'s display fields: every key but those that predate them.
        let before = [
            "one_line",
            "stakes",
            "why_this_instance",
            "cautions",
            "sources",
            "flow",
            "calls",
            "value_levers",
            "metrics",
        ];
        let display: Vec<String> = accepted_fields::<crate::context::Context>(
            "one_line = \"o\"\nstakes = \"s\"\nzz = 1\n",
        )
        .into_iter()
        .filter(|k| !before.contains(&k.as_str()))
        .collect();
        assert!(display.len() >= 15, "{display:?}");
        for name in &display {
            if !doc.contains(&format!("`{name}`"))
                && !doc.contains(&format!("`[{name}]`"))
                && !doc.contains(&format!("`[[{name}]]`"))
            {
                missing.push(format!("context.toml {name}"));
            }
        }
        let display_tables = [
            (
                "[cost]",
                accepted_fields::<crate::context::Cost>("baseline = 1.0\nzz = 1\n"),
            ),
            (
                "[[budget]]",
                accepted_fields::<crate::context::Budget>("zz = 1\n"),
            ),
            (
                "[scoring]",
                accepted_fields::<crate::context::ScoringText>("zz = 1\n"),
            ),
            (
                "[[checks]]",
                accepted_fields::<crate::context::Check>("zz = 1\n"),
            ),
        ];
        for (table, names) in &display_tables {
            for name in names {
                if !doc.contains(&format!("`{table}` `{name}`")) {
                    missing.push(format!("{table} {name}"));
                }
            }
        }
        assert!(
            doc.contains("`[[metrics]]`"),
            "docs/site.md does not name [[metrics]]"
        );
        for (table, names) in &fields {
            assert!(names.len() >= 4, "{table}: {names:?}");
            for name in names {
                if !doc.contains(&format!("`{name}`")) {
                    missing.push(format!("{table} {name}"));
                }
            }
        }
        assert_eq!(
            missing,
            Vec::<String>::new(),
            "docs/site.md does not name these keys"
        );
    }

    #[test]
    fn theme_defaults_to_plain() {
        assert_eq!(
            parse("[site]\ntitle = \"t\"\n").unwrap().theme,
            Theme::Plain
        );
        assert_eq!(SiteConfig::default().theme, Theme::Plain);
    }

    #[test]
    fn theme_aero_parses() {
        let c = parse("[site]\ntitle = \"t\"\ntheme = \"aero\"\n").unwrap();
        assert_eq!(c.theme, Theme::Aero);
        let c = parse("[site]\ntitle = \"t\"\ntheme = \"plain\"\n").unwrap();
        assert_eq!(c.theme, Theme::Plain);
    }

    #[test]
    fn theme_unknown_is_refused() {
        let e = parse("[site]\ntitle = \"t\"\ntheme = \"vista\"\n").unwrap_err();
        assert_eq!(e.len(), 1);
        assert!(
            e[0].contains("theme") && e[0].contains("plain") && e[0].contains("aero"),
            "{e:?}"
        );
    }

    #[test]
    fn aero_accent_meets_contrast_on_aero_backgrounds() {
        // Passes the plain light backgrounds, fails the aero paper: the choice proves the aero check.
        let near = "#127c8c";
        for bg in [PAPER_LIGHT, SURFACE_LIGHT] {
            assert!(contrast(near, bg).unwrap() >= MIN_CONTRAST, "{bg}");
        }
        assert!(contrast(near, AERO_PAPER_LIGHT).unwrap() < MIN_CONTRAST);
        let src = |theme: &str| {
            format!("[site]\ntitle = \"t\"\ntheme = \"{theme}\"\naccent = \"{near}\"\n")
        };
        assert!(parse(&src("plain")).is_ok());
        let e = parse(&src("aero")).unwrap_err();
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(
            e[0].starts_with("accent: contrast") && e[0].contains("#EEF4FA"),
            "{e:?}"
        );
        let ok = "[site]\ntitle = \"t\"\ntheme = \"aero\"\naccent = \"#1d5fd6\"\n";
        assert!(parse(ok).is_ok());
        // The dark accent is held on the aero dark backgrounds too.
        let dark = "[site]\ntitle = \"t\"\ntheme = \"aero\"\naccent_dark = \"#5cc3d1\"\n";
        assert!(parse(dark).is_ok());
        for bg in [AERO_PAPER_DARK, AERO_SURFACE_DARK] {
            assert!(contrast("#5cc3d1", bg).unwrap() >= MIN_CONTRAST, "{bg}");
        }
    }

    #[test]
    fn contrast_matches_wcag() {
        assert_eq!(
            contrast("#000000", "#ffffff").map(|r| (r * 100.0).round()),
            Some(2100.0)
        );
        assert!(contrast(DEFAULT_ACCENT.0, PAPER_LIGHT).unwrap() >= 4.5);
        assert!(contrast(DEFAULT_ACCENT.1, PAPER_DARK).unwrap() >= 4.5);
        assert!(
            contrast("#5b3fd1", PAPER_LIGHT).unwrap() >= 4.5
                && contrast("#b4a6ff", PAPER_DARK).unwrap() >= 4.5
        );
        assert_eq!(contrast("#fff", "#000000"), None);
        // A dark accent is held on the dark surface too, which is lighter than the paper:
        // #7e7e7e is 4.68:1 on the paper and 4.32:1 on the surface.
        let toml = |dark: &str| {
            format!("[site]\ntitle = \"T\"\naccent = \"#0f6b7a\"\naccent_dark = \"{dark}\"\n")
        };
        assert!(parse(&toml("#5cc3d1")).is_ok());
        let e = parse(&toml("#7e7e7e")).unwrap_err();
        assert_eq!(
            e,
            vec!["accent_dark: contrast 4.32:1 on #161922, at least 4.5:1".to_string()]
        );
    }
}
