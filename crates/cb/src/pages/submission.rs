//! A submission's page, `<slug>/s/<key>.html`: who made it (avatar, login, model, harness),
//! its result (how many times cheaper, the cost per check, the score, the outcome), links to
//! its pull request and its raw patch, then the patch itself, rendered: the description its
//! author wrote, and each file's changes as added, removed and context lines.
//!
//! Every byte of the patch is the submitter's: it reaches the page only through
//! `untrusted_plain` (escaped, invisible characters dropped), one line per element. No class
//! or id comes from it; a file's anchor is its position (`f0`, `f1`, …).

use serde_json::Value;

use super::challenge::{person, public_repo};
use super::config::SiteConfig;
use super::data::{ada, ada_cost};
use super::html::{a, el, text, untrusted, untrusted_plain, Href, Html};
use super::hub::{time_html, times};
use super::num;

/// The page sits two directories down: `<slug>/s/<key>.html`.
pub(crate) const DEPTH: usize = 2;

/// A file with more lines than this starts folded.
const FOLD_LINES: usize = 400;

/// A line longer than this marks a file as compiled output, not source.
const LONG_LINE: usize = 2000;

/// Compiled output rather than source a person reads: a `.hex` file (the flat-encoded
/// program), or one with a line over `LONG_LINE` characters (a generated one-line program).
/// The page lists it after the source files, folded.
fn is_compiled(f: &File) -> bool {
    f.name.ends_with(".hex") || f.lines.iter().any(|l| l.chars().count() > LONG_LINE)
}

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn set(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.trim().is_empty())
}

/// The page a diff path gets: `diffs/<slug>/<key>.patch` → `<slug>/s/<key>.html`. None for
/// any other shape, or when the page path would not be an `Href::internal` path.
pub(crate) fn page_path(slug: &str, diff: &str) -> Option<String> {
    let key = diff
        .strip_prefix("diffs/")?
        .strip_prefix(slug)?
        .strip_prefix('/')?
        .strip_suffix(".patch")?;
    if key.is_empty() || key.contains('/') {
        return None;
    }
    let p = format!("{slug}/s/{key}.html");
    Href::internal(&p, 0).map(|_| p)
}

/// The trailer lines `cb submit` writes at the top of a patch, shown on the page from the
/// results instead.
const TRAILERS: [&str; 5] = ["Challenge:", "Builds-on:", "Model:", "Harness:", "Summary:"];

/// One file of a patch: its `diff --git` line's new path and its lines.
struct File<'a> {
    name: &'a str,
    lines: Vec<&'a str>,
}

/// The patch split into its description (the lines before the first `diff --git`, the
/// leading trailers dropped) and its files.
fn split(patch: &str) -> (String, Vec<File<'_>>) {
    let mut desc: Vec<&str> = Vec::new();
    let mut files: Vec<File> = Vec::new();
    let mut in_trailers = true;
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let name = rest.rsplit_once(" b/").map_or(rest, |(_, b)| b).trim_end();
            files.push(File {
                name,
                lines: vec![],
            });
            continue;
        }
        match files.last_mut() {
            Some(f) => f.lines.push(line),
            None => {
                if in_trailers && TRAILERS.iter().any(|t| line.starts_with(t)) {
                    continue;
                }
                if in_trailers && line.trim().is_empty() && desc.is_empty() {
                    continue;
                }
                in_trailers = false;
                desc.push(line);
            }
        }
    }
    (desc.join("\n").trim().to_string(), files)
}

/// A line's class: added, removed, a hunk header or a file header.
fn line_class(line: &str) -> &'static str {
    if line.starts_with("+++ ") || line.starts_with("--- ") {
        "dl dl-meta"
    } else if line.starts_with('@') {
        "dl dl-hunk"
    } else if line.starts_with('+') {
        "dl dl-add"
    } else if line.starts_with('-') {
        "dl dl-del"
    } else if line.starts_with(' ') || line.is_empty() {
        "dl"
    } else {
        "dl dl-meta"
    }
}

fn file_html(i: usize, f: &File) -> Html {
    let body_lines = |p: char| {
        f.lines
            .iter()
            .filter(|l| l.starts_with(p) && !l.starts_with(&format!("{p}{p}{p} ")))
            .count()
    };
    let (adds, dels) = (body_lines('+'), body_lines('-'));
    let compiled = is_compiled(f);
    let mut summary = el("span", &[("class", "diff-name")], untrusted_plain(f.name));
    summary.push(el(
        "span",
        &[("class", "diff-stat")],
        text(&format!("+{adds} −{dels}")),
    ));
    if compiled {
        summary.push(el(
            "span",
            &[("class", "diff-stat")],
            text("compiled output, folded"),
        ));
    }
    let mut body = Html::default();
    for l in &f.lines {
        // A space keeps an empty line one line tall.
        let shown = if l.is_empty() { " " } else { l };
        body.push(el(
            "div",
            &[("class", line_class(l))],
            untrusted_plain(shown),
        ));
    }
    let id = format!("f{i}");
    let mut d = el("summary", &[], summary);
    d.push(el("div", &[("class", "diff-body")], body));
    let mut attrs: Vec<(&'static str, &str)> = vec![("class", "diff-file"), ("id", &id)];
    if !compiled && f.lines.len() <= FOLD_LINES {
        attrs.push(("open", ""));
    }
    el("details", &attrs, d)
}

/// The `<main>` of a submission's page: `a` is its newest attempt with this diff, `patch`
/// the diff's text.
pub(crate) fn submission_page(c: &Value, a_: &Value, patch: &str, cfg: &SiteConfig) -> Html {
    let slug = str_of(&c["slug"]);
    let name = super::data::display_name(c);
    let id = set(&a_["submission"])
        .map(str::to_string)
        .or_else(|| set(&a_["commit"]).map(|s| s.chars().take(7).collect()))
        .unwrap_or_else(|| "submission".into());
    let mut crumb = a(
        Href::internal("index.html", DEPTH).as_ref(),
        text("Challenges"),
    );
    crumb.push(text(" / "));
    crumb.push(a(
        Href::internal(&format!("{slug}/index.html"), DEPTH).as_ref(),
        untrusted_plain(name),
    ));
    crumb.push(text(" / "));
    crumb.push(untrusted(&id));
    let mut main = el("p", &[("class", "crumb")], crumb);

    let (sym, word, tone) = num::outcome(str_of(&a_["stage"]), str_of(&a_["status"]));
    let mut eyebrow = el("span", &[("class", "pill")], text(&format!("{sym} {word}")));
    let _ = tone;
    eyebrow.push(text(" "));
    eyebrow.push(time_html(str_of(&a_["at"])));
    main.push(el("p", &[("class", "eyebrow")], eyebrow));
    let headline = set(&a_["summary"]).unwrap_or(&id);
    main.push(el("h1", &[("class", "sub-title")], untrusted(headline)));

    // Who, with what
    let mut who = Html::default();
    if let Some(login) = set(&a_["by"]) {
        let crowned = super::hub::holder(c) == Some(login)
            && c["record"]["submission"].as_str() == set(&a_["submission"]);
        let p = person(login, crowned);
        who.push(match Href::user(login) {
            Some(h) => a(Some(&h), p),
            None => p,
        });
    }
    let mut tools = Vec::new();
    if let Some(m) = set(&a_["model"]) {
        tools.push(untrusted(m));
    }
    if let Some(h) = set(&a_["harness"]) {
        tools.push(untrusted(h));
    }
    if !tools.is_empty() {
        let mut with = text(" with ");
        for (i, t) in tools.into_iter().enumerate() {
            if i > 0 {
                with.push(text(" in "));
            }
            with.push(t);
        }
        who.push(with);
    }
    main.push(el("p", &[("class", "sub-who")], who));

    // The result
    let mut stats = Html::default();
    let stat = |k: &str, v: Html, s: Html| {
        let mut b = el("dt", &[], text(k));
        b.push(el("dd", &[("class", "v")], v));
        b.push(el("dd", &[("class", "s")], s));
        el("div", &[("class", "stat")], b)
    };
    let v = a_["value"].as_f64().filter(|v| v.is_finite());
    if let (Some((_, was)), Some(v)) = (ada_cost(c), v.filter(|v| *v > 0.0)) {
        stats.push(stat(
            "Cheaper",
            text(&times(v)),
            text("than the starting program"),
        ));
        stats.push(stat(
            "Cost per check",
            text(&ada(was / v)),
            text(&format!("started at {}", ada(was))),
        ));
    }
    if let Some(v) = v {
        stats.push(stat(
            "Score",
            text(&num::minus(&num::value_text(c, Some(v)))),
            untrusted_plain(&super::challenge::metric_label(c)),
        ));
    }
    if !stats.is_empty() {
        main.push(el("dl", &[("class", "stats")], stats));
    }

    // Links
    let mut links = Vec::new();
    if let (Some((repo, _)), Some(n)) = (public_repo(cfg), a_["pr"].as_u64()) {
        links.push(a(
            Some(&Href::pr(&repo, n)),
            text(&format!("Pull request #{n}")),
        ));
    }
    if let Some(h) = a_["diff"].as_str().and_then(|d| Href::internal(d, DEPTH)) {
        links.push(a(Some(&h), text("Raw patch")));
    }
    if !links.is_empty() {
        let joined = Html::concat(links.into_iter().enumerate().map(|(i, l)| {
            if i == 0 {
                l
            } else {
                Html::concat([text(" · "), l])
            }
        }));
        main.push(el("p", &[], joined));
    }

    // The patch
    let (desc, mut files) = split(patch);
    // Source first, in the patch's order; compiled output after it.
    files.sort_by_key(is_compiled);
    let mut sec = el("h2", &[], text("What they changed"));
    if !desc.is_empty() {
        // One element per line: the escaper turns a newline into a space.
        let lines = Html::concat(desc.lines().map(|l| {
            el(
                "div",
                &[],
                untrusted_plain(if l.is_empty() { " " } else { l }),
            )
        }));
        sec.push(el("div", &[("class", "patch-msg")], lines));
    }
    if files.is_empty() {
        sec.push(el(
            "p",
            &[("class", "empty")],
            text("The patch changes no file."),
        ));
    } else {
        let mut list = Html::default();
        for (i, f) in files.iter().enumerate() {
            let link = Href::fragment_id(&format!("f{i}"));
            let mut li = a(link.as_ref(), untrusted_plain(f.name));
            li.push(text(" "));
            li.push(el(
                "span",
                &[("class", "diff-stat")],
                text(&format!("{} lines", f.lines.len())),
            ));
            list.push(el("li", &[], li));
        }
        sec.push(el("ul", &[("class", "diff-files")], list));
        let mut body = Html::default();
        for (i, f) in files.iter().enumerate() {
            body.push(file_html(i, f));
        }
        sec.push(el("div", &[("class", "patch")], body));
    }
    main.push(el("section", &[("id", "patch")], sec));
    main
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_paths_follow_the_diff_path() {
        assert_eq!(
            page_path("aiken-lms", "diffs/aiken-lms/ryun1-x.patch").as_deref(),
            Some("aiken-lms/s/ryun1-x.html")
        );
        for bad in [
            "diffs/other/x.patch",
            "diffs/aiken-lms/x.diff",
            "diffs/aiken-lms/a/b.patch",
            "diffs/aiken-lms/.patch",
            "diffs/aiken-lms/X.patch",
        ] {
            assert_eq!(page_path("aiken-lms", bad), None, "{bad}");
        }
    }

    #[test]
    fn a_patch_splits_into_its_words_and_files() {
        let p = "Challenge: a\nModel: m\nSummary: s\n\nWhy it works.\n\nMore.\n\
                 diff --git a/x.ak b/x.ak\n--- a/x.ak\n+++ b/x.ak\n@@ -1 +1 @@\n-old\n+new\n \
                 same\ndiff --git a/y b/y\nnew file mode 100644\n";
        let (desc, files) = split(p);
        assert_eq!(desc, "Why it works.\n\nMore.");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "x.ak");
        assert_eq!(files[1].name, "y");
        let classes: Vec<&str> = files[0].lines.iter().map(|l| line_class(l)).collect();
        assert_eq!(
            classes,
            [
                "dl dl-meta",
                "dl dl-meta",
                "dl dl-hunk",
                "dl dl-del",
                "dl dl-add",
                "dl"
            ]
        );
        let h = file_html(0, &files[0]).to_string();
        assert!(
            h.contains("+1 −1") && h.contains(" open") && h.contains("id=\"f0\""),
            "{h}"
        );
    }

    #[test]
    fn source_comes_first_and_compiled_output_folds() {
        let long = "a".repeat(LONG_LINE + 1);
        let p = format!(
            "diff --git a/program.flat.hex b/program.flat.hex\n+0101\n\
             diff --git a/src/lib/lms.ak b/src/lib/lms.ak\n+fn x() {{}}\n\
             diff --git a/src/out.uplc b/src/out.uplc\n+{long}\n\
             diff --git a/src/gen.py b/src/gen.py\n+print(1)\n"
        );
        let (_, mut files) = split(&p);
        files.sort_by_key(is_compiled);
        let names: Vec<&str> = files.iter().map(|f| f.name).collect();
        assert_eq!(
            names,
            [
                "src/lib/lms.ak",
                "src/gen.py",
                "program.flat.hex",
                "src/out.uplc"
            ]
        );
        let ak = file_html(0, &files[0]).to_string();
        let hex = file_html(2, &files[2]).to_string();
        assert!(
            ak.contains(" open") && !ak.contains("compiled output"),
            "{ak}"
        );
        assert!(
            !hex.contains(" open") && hex.contains("compiled output, folded"),
            "{hex}"
        );
    }

    #[test]
    fn hostile_lines_stay_text() {
        let p = "diff --git a/<b>x b/<img src=x onerror=alert(1)>\n+<script>alert(1)</script>\n";
        let (_, files) = split(p);
        let h = file_html(0, &files[0]).to_string();
        assert!(!h.contains("<script") && !h.contains("<img"), "{h}");
        assert!(h.contains("&lt;script&gt;"), "{h}");
    }
}
