//! The public status site written by `cb feed` beside the feeds: a multi-page static site
//! (the hub `index.html`, `<slug>/index.html` per listed challenge, `404.html`; a submission
//! has no page of its own), the agent briefs (`agent.md`, `<slug>/agent.md`), `assets/`,
//! `diffs/` and `challenges.json`, the data the pages are rendered from. `docs/site.md`
//! describes the output, `site.toml`, what is public and the security model.
//!
//! Public although the repo may be private, so it carries only allowlisted fields of
//! results.jsonl (`data::public_runs`, `public_reason`), `challenge.toml` metadata, a short
//! README excerpt, the steps from SUBMITTING.md, the participant prompt (PROMPT.md, written to
//! be published), the challenge's context.toml (also written to be published, #101), its
//! THREAT_MODEL.md bullets, `site.toml` and a candidate's title. Nothing else from
//! `candidates/` is read. Every page is rendered on the server through `html`, which escapes
//! every string and makes every link from an allowlisted `Href`; each page carries a
//! Content-Security-Policy (`html::CSP`). The scripts (`lib.js`, `enhance.js` on every page
//! but `404.html`, `research.js` on a research challenge's page) only enhance a page that is
//! complete without them; `script_check` scans them in the tests.
//!
//! Diffs, `diffs/<slug>/<key>.patch`: in place, the change a scored commit (a promotion, or a
//! PR that claimed a record) made to the editable paths, from the git history the site is
//! built in (PR-stage diffs come from the fetched PR head commits; a commit that isn't in
//! that history gets no diff); in patch mode, each submission's patch file, only the file in
//! the tree whose blob id equals the entry's `patch_sha` (or with none recorded), never from
//! the object store (ruling S21); for a research challenge, a builds-on submission's change
//! from its parent.
//!
//! `state.json` (open PRs, written by the deploy workflow; a placeholder until then) is
//! fetched by `enhance.js` for a challenge's open pull requests; without it the page is
//! complete.

use crate::challenge::{Decision, Spec};
use crate::pipeline::{current_record, read_results};
use serde_json::{json, Value};
use std::path::Path;

mod aero;
mod art;
mod brief;
mod challenge;
mod chart;
pub(crate) mod config;
mod data;
#[cfg(test)]
pub(crate) mod fixture;
mod how;
mod html;
mod hub;
mod join;
mod judging;
mod layout;
mod num;
mod people;
mod prompt;
#[cfg(test)]
mod script_check;
mod submission;

pub const SITE_SCHEMA_VERSION: u32 = 2;
const STYLE: &str = include_str!("../assets/site/style.css");
/// The research challenge page's map, tree and submission panel.
const RESEARCH: &str = include_str!("../assets/site/research.js");
/// Pure functions every page's scripts share (the global `CB`); tested by `test/lib.test.js`.
const LIB: &str = include_str!("../assets/site/lib.js");
/// The Aero theme's sheet, written for `theme = "aero"` only.
const AERO_CSS: &str = include_str!("../assets/site/aero.css");
/// The Aero theme's wallpaper: light streaks only, the sheet paints the blue under it.
const AERO_WALL: &str = include_str!("../assets/site/aero-wall.svg");
/// Every page's enhancements: copy buttons, relative times, the open pull requests, the theme,
/// closing the menu and the join page's picker.
const ENHANCE: &str = include_str!("../assets/site/enhance.js");
/// Instrument Sans (variable weight and width), SIL Open Font License 1.1.
/// Served from the site itself: the page loads nothing from other origins.
const FONT: &[u8] = include_bytes!("../assets/site/instrument-sans.woff2");
/// Attempt reasons can quote verifier output: keep them short.
const MAX_REASON: usize = 240;
const MAX_SUMMARY: usize = 900;
const MAX_PROMPT: usize = 8000;
/// A patch past this is cut, with a note saying so.
const MAX_PATCH: usize = 512 * 1024;
/// The hub's recent activity: this many attempts, newest first.
const ACTIVITY: usize = 15;

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

// Drops control, bidi and zero-width characters (`patch::is_invisible`), so header text a
// submission declared can't reorder or hide parts of a row it is shown in.
use crate::patch::strip_invisible;

/// A free-text field of a results entry for the page, invisible characters
/// dropped.
fn text_of(v: &Value) -> String {
    strip_invisible(str_of(v))
}

/// The patch-mode fields of a results entry that it has: its submission id
/// and declared header fields as text, its PR as a number.
fn submission_fields(r: &Value) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    for k in ["submission", "builds_on", "harness", "summary"] {
        if let Some(s) = r[k].as_str() {
            m.insert(k.into(), json!(strip_invisible(s)));
        }
    }
    if r["pr"].is_number() {
        m.insert("pr".into(), r["pr"].clone());
    }
    m
}

/// `json!` object `v` with `extra` added.
fn with_fields(mut v: Value, extra: &serde_json::Map<String, Value>) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.extend(extra.clone());
    }
    v
}

/// Patch mode: the landed patch `submissions/<id>.patch`, as text. None if
/// `id` is not a submission id, or the file is missing, not a regular file
/// (a symlink is not followed) or not UTF-8.
fn landed_patch(dir: &Path, id: &str) -> Option<String> {
    if !crate::patch::is_id(id) {
        return None;
    }
    let path = dir.join("submissions").join(format!("{id}.patch"));
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    // Read no more than is shown: a file past the cap is cut while reading.
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(&path)
        .ok()?
        .take(MAX_PATCH as u64 + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() <= MAX_PATCH {
        return String::from_utf8(buf).ok();
    }
    // Past the cap: only a character cut at the very end may be incomplete.
    let text = match std::str::from_utf8(&buf) {
        Ok(t) => t,
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&buf[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    Some(cut_patch(text, meta.len() as usize))
}

/// Replaces anything shaped like an email address with `[email]`.
fn redact_emails(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let looks_like_email = w.find('@').is_some_and(|i| {
                i > 0 && {
                    let domain = &w[i + 1..];
                    let dot = domain.find('.');
                    dot.is_some_and(|d| {
                        d > 0 && d + 1 < domain.trim_end_matches(['.', ',', ')', ';', ':']).len()
                    })
                }
            });
            if looks_like_email {
                "[email]"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Markdown inline syntax to plain text: links keep their text, emphasis and
/// code markers go.
fn plain(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut rest = md;
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        match tail
            .find("](")
            .and_then(|j| tail[j..].find(')').map(|k| (j, j + k)))
        {
            Some((j, end)) if !tail[..j].contains('[') => {
                out.push_str(&tail[..j]);
                rest = &tail[end + 1..];
            }
            _ => {
                out.push('[');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    let out = out.replace("**", "").replace('`', "");
    redact_emails(
        out.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .as_str(),
    )
}

/// Paragraphs of a markdown file (blank-line separated), raw.
fn paragraphs(md: &str) -> Vec<String> {
    let mut paras = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    for line in md.lines() {
        if line.trim().is_empty() {
            if !cur.is_empty() {
                paras.push(cur.join("\n"));
                cur.clear();
            }
        } else {
            cur.push(line);
        }
    }
    if !cur.is_empty() {
        paras.push(cur.join("\n"));
    }
    paras
}

/// (title, summary) from a README whose heading names this challenge
/// (`# <slug>: <title>`); a README copied from a kit says nothing about it.
fn readme(dir: &Path, slug: &str) -> (Option<String>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(dir.join("README.md")) else {
        return (None, None);
    };
    let paras = paragraphs(&text);
    let Some(h1) = paras.first().and_then(|p| p.strip_prefix("# ")) else {
        return (None, None);
    };
    let Some(rest) = h1.strip_prefix(slug) else {
        return (None, None);
    };
    let title = rest.trim_start_matches([':', ' ', '-']).trim().to_string();
    let summary = paras
        .get(1)
        .filter(|p| !p.starts_with(['#', '|', '-', '*', '`', '<', '>']))
        .map(|p| clip(&plain(p), MAX_SUMMARY));
    ((!title.is_empty()).then(|| plain(&title)), summary)
}

/// `s` cut to at most `max` characters at a word boundary, with `…` when cut: never mid-word,
/// and no dangling opening bracket or separator before the mark.
fn clip_words(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    // The next character decides whether the cut fell inside a word.
    let inside = s.chars().nth(max).is_some_and(|c| !c.is_whitespace());
    let kept = match cut.rfind(char::is_whitespace).filter(|_| inside) {
        Some(i) => &cut[..i],
        None => cut.as_str(),
    };
    let kept = kept.trim_end_matches(|c: char| c.is_whitespace() || "([{,;:-–".contains(c));
    format!("{kept}…")
}

/// A Markdown list paragraph as running text: each item's marker dropped, its lines joined.
fn list_text(para: &str) -> String {
    let mut items: Vec<String> = Vec::new();
    for line in para.lines() {
        let t = line.trim();
        let marker = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| {
                t.split_once(". ")
                    .filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
                    .map(|(_, b)| b)
            });
        match (marker, items.last_mut()) {
            (Some(body), _) => items.push(body.to_string()),
            (None, Some(last)) => {
                last.push(' ');
                last.push_str(t);
            }
            (None, None) => items.push(t.to_string()),
        }
    }
    items.join(" ")
}

/// Whether a paragraph is a Markdown list (`- `, `* ` or `1. `).
fn is_list(para: &str) -> bool {
    para.starts_with("- ")
        || para.starts_with("* ")
        || para
            .split_once(". ")
            .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// `## 3. Title` -> `Title`.
fn numbered_heading(para: &str) -> Option<&str> {
    let (n, title) = para.strip_prefix("## ")?.split_once(". ")?;
    (!n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) && !title.contains('\n'))
        .then_some(title)
}

/// A walkthrough SUBMITTING.md (`## 1. Title` sections): each section's title
/// and its first paragraph of prose. Its numbered lists are sub-steps.
fn submit_sections(text: &str) -> Vec<String> {
    let paras = paragraphs(text);
    let mut steps = Vec::new();
    for (i, p) in paras.iter().enumerate() {
        let Some(title) = numbered_heading(p) else {
            continue;
        };
        // The first paragraph of prose; a section that opens with a list uses the list's text.
        let lead = paras
            .get(i + 1)
            .and_then(|n| {
                if is_list(n) {
                    Some(list_text(n))
                } else {
                    (!n.starts_with(['#', '|', '-', '*', '`', '<', '>'])
                        && !n.starts_with(|c: char| c.is_ascii_digit()))
                    .then(|| n.to_string())
                }
            })
            .map(|n| match plain(&n).strip_suffix(':') {
                Some(lead) => format!("{lead}."),
                None => plain(&n),
            });
        steps.push(match lead {
            Some(lead) => format!("{}. {lead}", plain(title).trim_end_matches('.')),
            None => plain(title),
        });
    }
    steps
}

/// The steps of SUBMITTING.md, as plain text: its numbered sections if it is
/// a walkthrough, else its numbered list.
fn submit_steps(dir: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(dir.join("SUBMITTING.md")) else {
        return Vec::new();
    };
    let sections = submit_sections(&text);
    if sections.len() >= 2 {
        return sections
            .iter()
            .map(|s| clip_words(s, 400))
            .take(8)
            .collect();
    }
    let mut steps: Vec<String> = Vec::new();
    let mut in_list = false;
    for line in text.lines() {
        let t = line.trim();
        let numbered = t
            .split_once(". ")
            .filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if let Some((_, body)) = numbered {
            steps.push(body.to_string());
            in_list = true;
        } else if in_list && !t.is_empty() && line.starts_with(' ') {
            let last = steps.last_mut().unwrap();
            last.push(' ');
            last.push_str(t);
        } else if t.is_empty() {
            continue;
        } else {
            in_list = false;
        }
    }
    steps
        .iter()
        .map(|s| clip_words(&plain(s), 400))
        .take(8)
        .collect()
}

/// `PROMPT.md`: the text a participant pastes into their coding agent to start
/// on the challenge. Its author writes it for publication, and it goes out as
/// written: stripping Markdown or redacting would mangle the commands in it.
fn prompt(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("PROMPT.md")).ok()?;
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    (!text.is_empty()).then(|| clip(text, MAX_PROMPT))
}

/// `candidates/<slug>.toml`'s `[candidate] title`, and nothing else from it.
fn candidate_title(candidates: &Path, slug: &str) -> Option<String> {
    let text = std::fs::read_to_string(candidates.join(format!("{slug}.toml"))).ok()?;
    let v: toml::Value = toml::from_str(&text).ok()?;
    v.get("candidate")?
        .get("title")?
        .as_str()
        .map(|t| clip(&redact_emails(t), 200))
}

/// What the public page says about why an attempt got its status. Reasons
/// are `<category>: <detail>`, and the detail of a failed setup, build or
/// score is the tail of that command's stderr, which a submission's build can
/// write. Only the category is published; the detail stays in results.jsonl
/// and the PR comment. Reasons with no detail are cb's own sentences.
fn public_reason(reason: &str) -> String {
    const WHOLE: &[&str] = &["wall-time guard: regressed"];
    let kept = if WHOLE.contains(&reason) {
        reason
    } else {
        reason
            .split_once(':')
            .map_or(reason, |(category, _)| category)
    };
    clip(&redact_emails(kept), MAX_REASON)
}

fn git(repo: &Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `--root`'s own name, which prefixes a challenge's paths in git (`challenges` by default).
fn root_prefix(root: &Path) -> String {
    root.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("challenges")
        .to_string()
}

/// What a scored commit changed in the challenge's editable paths. A
/// promotion's commit is the squash merge on main, so its parent is the base;
/// a PR's commit is the branch head, compared from where it left main.
fn patch(
    repo: &Path,
    prefix: &str,
    slug: &str,
    editable: &[String],
    stage: &str,
    commit: &str,
) -> Option<String> {
    // 40 lower-hex only: it names an output file and is a git argument (never an option).
    if !data::is_commit(commit) {
        return None;
    }
    let base = match stage {
        "promotion" => format!("{commit}^"),
        "pr" => git(repo, &["merge-base", "HEAD", commit])?
            .trim()
            .to_string(),
        _ => return None,
    };
    let specs: Vec<String> = editable
        .iter()
        .map(|e| format!("{prefix}/{slug}/{e}"))
        .collect();
    let mut args = vec![
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "-M",
        &base,
        commit,
        "--",
    ];
    args.extend(specs.iter().map(String::as_str));
    let text = git(repo, &args)?;
    if text.is_empty() {
        return None;
    }
    Some(cap_patch(text))
}

/// The challenge's `context.toml`, if any. A broken one leaves the context
/// off the page rather than the whole challenge (preflight and the tests fail
/// on it before it gets here); a bad display field is left out with a warning.
fn context(dir: &Path, slug: &str) -> Value {
    match crate::context::Context::load(dir) {
        Ok(c) => {
            for w in c.iter().flat_map(|c| &c.warnings) {
                eprintln!("site: {slug}: {w}");
            }
            json!(c)
        }
        Err(e) => {
            eprintln!("site: {slug}: no context section: {e}");
            Value::Null
        }
    }
}

/// One challenge's public summary. `has_feed`: a feed was written for it.
/// The diffs of its scored submissions go into `patches` as (path, text).
pub fn challenge(
    root: &Path,
    candidates: &Path,
    slug: &str,
    has_feed: bool,
    patches: &mut Vec<(String, String)>,
) -> Result<Value, String> {
    let dir = root.join(slug);
    if crate::challenge::challenge_type(&dir)? == "research" {
        return research_challenge(root, candidates, slug, has_feed, patches);
    }
    let spec = Spec::load(&dir)?;
    let results = read_results(root, slug)?;
    let maximise = spec.challenge.direction == "maximise";
    let baseline = results.iter().find(|r| r["status"] == "baseline");
    let record = current_record(&results).filter(|r| r["status"] == "promoted");
    let current = current_record(&results).and_then(|r| r["value"].as_f64());
    // What a promotion must reach, and whether exactly reaching it falls short (the rule of
    // pipeline::record, unpaired form).
    let bar = current
        .and_then(|v| num::bar_for(maximise, v, u64::from(spec.objective.min_improvement_bips)));
    let state = match (spec.challenge.status.as_str(), baseline.is_some()) {
        ("open", false) => "pending",
        ("open", true) => "open",
        ("closed", _) => "closed",
        _ => "draft",
    };
    let (readme_title, summary) = readme(&dir, slug);
    let title = candidate_title(candidates, slug).or(readme_title);
    let mut promoted: Vec<&Value> = results
        .iter()
        .filter(|r| r["status"] == "promoted")
        .collect();
    promoted.sort_by(|a, b| {
        let (x, y) = (
            a["value"].as_f64().unwrap_or(f64::NAN),
            b["value"].as_f64().unwrap_or(f64::NAN),
        );
        let o = x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal);
        if maximise {
            o.reverse()
        } else {
            o
        }
    });
    let base_value = baseline.and_then(|b| b["value"].as_f64());
    let board: Vec<Value> = promoted
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let v = r["value"].as_f64();
            let pct = v
                .zip(base_value)
                .filter(|(_, b)| *b != 0.0)
                .map(|(v, b)| ((v - b) / b * 10_000.0).round() / 100.0);
            with_fields(
                json!({"rank": i + 1, "solver": text_of(&r["by"]), "model": text_of(&r["model"]), "value": v,
                       "delta_pct": pct, "at": text_of(&r["at"]), "commit": text_of(&r["commit"])}),
                &submission_fields(r),
            )
        })
        .collect();
    let repo = root.parent().unwrap_or(root);
    // In place: the editable paths as git names them from `repo`, under `--root`'s own name
    // (as `submission_patch` and the feed derive it).
    let prefix = root_prefix(root);
    // Patch mode: the blob id of each landed file, asked once per id.
    let mut blob_ids: std::collections::HashMap<String, Option<String>> = Default::default();
    // The first `git hash-object` failure on a file that is there: the build fails on it.
    let mut git_failed: Option<String> = None;
    // Newest first.
    let attempts: Vec<Value> = results
        .iter()
        .rev()
        .map(|r| {
            let commit = &text_of(&r["commit"]);
            let scored = matches!(str_of(&r["status"]), "promoted" | "valid_claim_better");
            // In-place: a scored commit's change to the editable paths. Patch:
            // every attempt's patch, one per submission id, only from the file in the tree
            // being built (ruling S21: never from the object store), and only when it is the
            // patch the entry recorded (its blob id equals `patch_sha`, when there is one).
            let diff = match spec.patch_mode() {
                None => scored
                    .then(|| {
                        patch(repo, &prefix, slug, spec.editable(), str_of(&r["stage"]), commit)
                    })
                    .flatten()
                    .map(|text| (format!("diffs/{slug}/{commit}.patch"), text)),
                Some(_) => (r["stage"] != "baseline")
                    .then(|| data::submission_id(&r["submission"]))
                    .flatten()
                    // An entry with no `patch_sha` takes the file as it is. This relies on the
                    // pipeline recording `patch_sha` (the blob id gate rule 5 finds) on every
                    // patch-mode entry it writes, so only entries older than the field reach
                    // this branch; and on gate rule 4 refusing an id already used, so no PR
                    // replaces a landed file under the same id.
                    .filter(|id| {
                        r["patch_sha"].is_null() || {
                            let blob = blob_ids.entry(id.to_string()).or_insert_with(|| {
                                match crate::pipeline::patch_blob_id(root, slug, id) {
                                    Ok(s) => Some(s.trim().to_string()),
                                    Err(e) => {
                                        // A file that is not there has no blob id; one that is
                                        // there and gets none means git itself failed.
                                        let file = dir.join("submissions").join(format!("{id}.patch"));
                                        if std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
                                            git_failed.get_or_insert(e);
                                        }
                                        None
                                    }
                                }
                            });
                            blob.is_some() && r["patch_sha"].as_str() == blob.as_deref()
                        }
                    })
                    .and_then(|id| {
                        landed_patch(&dir, id)
                            .map(|text| (format!("diffs/{slug}/{id}.patch"), text))
                    }),
            }
            .map(|(path, text)| {
                if !patches.iter().any(|(p, _)| *p == path) {
                    patches.push((path.clone(), text));
                }
                path
            });
            let mut a = with_fields(
                json!({"diff": diff,"at": text_of(&r["at"]), "stage": str_of(&r["stage"]), "status": str_of(&r["status"]),
                       "value": r["value"].as_f64(), "record_before": r["record_before"].as_f64(),
                       "min_improvement_bips": r["min_improvement_bips"].as_u64(),
                       "by": text_of(&r["by"]), "model": text_of(&r["model"]), "commit": commit,
                       "reason": public_reason(str_of(&r["reason"]))}),
                &submission_fields(r),
            );
            a["runs"] = data::public_runs(r);
            if r["decision"] == "pooled" {
                a["decision"] = "pooled".into();
            }
            a
        })
        .collect();
    if let Some(e) = git_failed {
        return Err(format!("{GIT_FAILED}: {e}"));
    }
    // Patch mode: each submission's verdict, value and lineage.
    let patch_items = spec.patch_mode().map(|_| {
        // Landed means the file in the tree is the patch an entry recorded: the same test
        // that gives an attempt its diff, so "Landed: yes" always comes with the diff.
        let landed = |id: &str| {
            attempts
                .iter()
                .any(|a| a["submission"] == id && a["diff"].is_string())
        };
        let record_id = current_record(&results).and_then(|r| r["submission"].as_str());
        data::patches(&attempts, &landed, record_id)
    });
    let mut entry = json!({
        "slug": slug,
        "title": title,
        "summary": summary,
        "status": spec.challenge.status,
        "state": state,
        "family": spec.challenge.family,
        "direction": spec.challenge.direction,
        "metric": spec.objective.expr,
        "min_improvement_bips": spec.objective.min_improvement_bips,
        "submission_mode": if spec.patch_mode().is_some() { "patch" } else { "inplace" },
        "editable": spec.editable(),
        "max_bytes": spec.max_tree_bytes(),
        "baseline": base_value.map(|v| json!({"value": v, "at": text_of(&baseline.unwrap()["at"])})),
        "record": record.map(|r| {
            let mut rec = json!({"value": r["value"].as_f64(), "by": text_of(&r["by"]), "at": text_of(&r["at"]),
                "status": str_of(&r["status"])});
            // Patch mode: the holder's submission id, so pages can link it.
            if let Some(id) = data::submission_id(&r["submission"]) {
                rec["submission"] = id.into();
            }
            rec
        }),
        "to_beat": bar.map(|b| b.0),
        "to_beat_strict": bar.map(|b| b.1),
        "board": board,
        "attempts": attempts,
        "submit_steps": submit_steps(&dir),
        "prompt": prompt(&dir),
        "context": context(&dir, slug),
        "targets": spec.targets,
        "feed": has_feed.then(|| format!("feeds/{slug}.json")),
        // How it is judged: the feed's bar.statistic and bar.pairing, the runner, salting.
        "judging": {
            "statistic": crate::feed::statistic(&spec),
            "pairing": crate::feed::pairing(&spec),
            "runner": spec.challenge.runner,
            "salted_inputs": spec.inputs.salted,
        },
    });
    if spec.objective.decision == Decision::Pooled {
        entry["judging"]["decision"] = "pooled".into();
    }
    if let Some(p) = spec.patch_mode() {
        entry["max_patch_bytes"] = json!(p.max_patch_bytes);
        // Only where it applies: the gate's rules then name it.
        if spec.haskell.is_some() {
            entry["haskell_policy"] = true.into();
        }
    }
    if let Some(items) = patch_items {
        entry["patches"] = Value::Array(items);
    }
    entry["patch_mode"] = spec.patch_mode().is_some().into();
    // Whether `RULES.md` is a file (not a link): the Enter section links it only then.
    entry["rules_file"] = std::fs::symlink_metadata(dir.join("RULES.md"))
        .is_ok_and(|m| m.is_file())
        .into();
    entry["display"] = data::display(&entry["context"], slug, title_of(&entry));
    entry["cost"] = data::cost(&entry["context"], record);
    entry["budget"] = data::budget(&entry["context"], baseline, current_record(&results));
    Ok(entry)
}

/// A submission id or parent that is a single path component.
fn safe_component(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', '\0'])
}

fn cap_patch(text: String) -> String {
    if text.len() <= MAX_PATCH {
        return text;
    }
    let total = text.len();
    cut_patch(&text, total)
}

/// `text` (at least `MAX_PATCH` bytes of a text of `total` bytes) cut after its last whole
/// line within `MAX_PATCH`, with the marker line.
fn cut_patch(text: &str, total: usize) -> String {
    let mut cut = MAX_PATCH.min(text.len());
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let cut = text[..cut].rfind('\n').map_or(cut, |i| i + 1);
    format!(
        "{}\n[diff cut at {} KiB of {} KiB]\n",
        &text[..cut],
        MAX_PATCH / 1024,
        total / 1024
    )
}

/// The change from one submission directory to another, as a patch. Paths are
/// relative to the repo so the patch names no local directory.
fn submission_patch(root: &Path, slug: &str, parent: &str, id: &str) -> Option<String> {
    if !safe_component(parent) || !safe_component(id) {
        return None;
    }
    let repo = root.parent().unwrap_or(root);
    let base = root.strip_prefix(repo).ok()?;
    // A relative root has an empty parent: that is the current directory.
    let repo = if repo.as_os_str().is_empty() {
        Path::new(".")
    } else {
        repo
    };
    let sub = |n: &str| base.join(slug).join("submissions").join(n);
    let out = std::process::Command::new("git")
        .current_dir(repo)
        .args([
            "diff",
            "--no-index",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--",
        ])
        .arg(sub(parent))
        .arg(sub(id))
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    // Exit code 1 means the trees differ.
    if !matches!(out.status.code(), Some(0 | 1)) {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    (!text.is_empty()).then(|| cap_patch(text))
}

/// How many directory entries `file_listing` looks at before it stops walking.
const MAX_WALK: usize = 10_000;

/// Sorted file paths under `dir`, relative to it, at most 200. A symlink is neither listed
/// nor followed (`dir` itself included), and the walk stops after `MAX_WALK` entries.
fn file_listing(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>, seen: &mut usize) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            *seen += 1;
            if *seen > MAX_WALK {
                return;
            }
            let p = e.path();
            // `DirEntry::file_type` does not follow a symlink.
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                walk(base, &p, out, seen);
            } else if ft.is_file() {
                if let Ok(r) = p.strip_prefix(base) {
                    out.push(r.to_string_lossy().into_owned());
                }
            }
        }
    }
    let mut out = Vec::new();
    if std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        walk(dir, dir, &mut out, &mut 0);
    }
    out.sort();
    out.truncate(200);
    out
}

/// The most of a research submission's README that is read.
const MAX_README: u64 = 64 * 1024;

/// A research challenge's entry: its schema-2 feed, plus the page's own fields
/// and, per accepted submission, its diff against the parent (builds-on) or its
/// files and README excerpt (new).
fn research_challenge(
    root: &Path,
    candidates: &Path,
    slug: &str,
    has_feed: bool,
    patches: &mut Vec<(String, String)>,
) -> Result<Value, String> {
    let dir = root.join(slug);
    let f = crate::research::feed::feed(root, slug, &format!("feeds/{slug}.json"), "")?;
    let mut entry = f.as_object().cloned().unwrap_or_default();
    for k in ["generated_at", "url", "feed_schema_version"] {
        entry.remove(k);
    }
    let status = str_of(&entry["status"]).to_string();
    let has_baseline = entry["submissions"]
        .as_array()
        .is_some_and(|s| s.iter().any(|r| r["baseline"] == true));
    let state = match (status.as_str(), has_baseline) {
        ("open", false) => "pending",
        ("open", true) => "open",
        ("closed", _) => "closed",
        _ => "draft",
    };
    let (readme_title, summary) = readme(&dir, slug);
    let title = candidate_title(candidates, slug).or(readme_title);
    let subs = entry["submissions"].as_array().cloned().unwrap_or_default();
    let subs: Vec<Value> = subs
        .into_iter()
        .map(|mut s| {
            let id = str_of(&s["id"]).to_string();
            let parent = str_of(&s["parent"]).to_string();
            if s["novelty"] == "builds-on" {
                let diff = submission_patch(root, slug, &parent, &id).map(|text| {
                    let path = format!("diffs/{slug}/{id}.patch");
                    patches.push((path.clone(), text));
                    path
                });
                s["diff"] = json!(diff);
            } else if safe_component(&id) {
                let sd = dir.join("submissions").join(&id);
                s["files"] = json!(file_listing(&sd));
                // A regular file in a real directory only (no symlink is followed, the
                // submission's directory included), and no more than MAX_README.
                let readme = sd.join("README.md");
                let text = (std::fs::symlink_metadata(&sd).is_ok_and(|m| m.is_dir())
                    && std::fs::symlink_metadata(&readme).is_ok_and(|m| m.is_file()))
                .then(|| data::read_capped(&readme, MAX_README))
                .flatten()
                .unwrap_or_default();
                let excerpt: Vec<String> = paragraphs(&text)
                    .iter()
                    .filter(|p| !p.starts_with(['#', '|', '`', '<']))
                    .map(|p| plain(p))
                    .take(3)
                    .collect();
                s["readme"] = json!(clip(&excerpt.join("\n\n"), MAX_SUMMARY));
            }
            s
        })
        .collect();
    entry.insert("submissions".into(), Value::Array(subs));
    entry.insert(
        "outcomes".into(),
        research_outcomes(&read_results(root, slug)?),
    );
    entry.insert("slug".into(), json!(slug));
    entry.insert("title".into(), json!(title));
    entry.insert("summary".into(), json!(summary));
    entry.insert("state".into(), json!(state));
    entry.insert("type".into(), json!("research"));
    entry.insert("submit_steps".into(), json!(submit_steps(&dir)));
    entry.insert("prompt".into(), json!(prompt(&dir)));
    entry.insert("context".into(), context(&dir, slug));
    entry.insert(
        "feed".into(),
        json!(has_feed.then(|| format!("feeds/{slug}.json"))),
    );
    // A research challenge has no single score to turn into a cost, nor runs to budget.
    entry.insert("patch_mode".into(), json!(false));
    entry.insert("cost".into(), Value::Null);
    entry.insert("budget".into(), json!([]));
    let mut entry = Value::Object(entry);
    entry["display"] = data::display(&entry["context"], slug, title_of(&entry));
    Ok(entry)
}

/// A research challenge's every submission (an addition to its entry): one item per id, in
/// order of first appearance, with its login, the time of its newest row, and its outcome:
/// `accepted` once any row accepted it, else the newest pull-request row's status (`valid`,
/// `rejected`, `infra_failed`). The baseline is left out; an id that fails the id check is
/// left out; text has invisible characters dropped.
fn research_outcomes(results: &[Value]) -> Value {
    let mut out: Vec<Value> = Vec::new();
    for r in results.iter().filter(|r| r["stage"] != "baseline") {
        let Some(id) = data::submission_id(&r["submission"]) else {
            continue;
        };
        let status = str_of(&r["status"]);
        let i = match out.iter().position(|o| o["id"] == id) {
            Some(i) => i,
            None => {
                out.push(json!({"id": id, "status": status}));
                out.len() - 1
            }
        };
        let o = &mut out[i];
        o["by"] = json!(text_of(&r["by"]));
        o["at"] = json!(text_of(&r["at"]));
        if o["status"] != "accepted"
            && matches!(status, "accepted" | "valid" | "rejected" | "infra_failed")
        {
            o["status"] = json!(status);
        }
    }
    Value::Array(out)
}

/// Every challenge directory (one with a `challenge.toml`), sorted.
pub fn slugs(root: &Path) -> Result<Vec<String>, String> {
    let mut slugs: Vec<String> = std::fs::read_dir(root)
        .map_err(|e| format!("{}: {e}", root.display()))?
        .flatten()
        .filter(|e| e.path().join("challenge.toml").exists())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    slugs.sort();
    Ok(slugs)
}

/// True for a diff's output path: `diffs/` then non-empty segments, none `.` or `..`, no
/// backslash or NUL, not absolute.
pub(crate) fn diff_path_ok(rel: &str) -> bool {
    let mut segs = rel.split('/');
    segs.next() == Some("diffs")
        && !rel.contains(['\\', '\0'])
        && segs.clone().next().is_some()
        && segs.all(|s| !s.is_empty() && s != "." && s != "..")
}

/// Writes each `(path, text)` under `out`; a path that `diff_path_ok` refuses is skipped with
/// one line on stderr.
pub(crate) fn write_diffs(out: &Path, patches: &[(String, String)]) -> Result<(), String> {
    for (rel, text) in patches {
        if !diff_path_ok(rel) {
            eprintln!("site: not writing a diff to {rel:?}: not a path under diffs/");
            continue;
        }
        let p = out.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    Ok(())
}

/// `--base-url` as the site uses it, trailing slashes dropped. Refused: anything not starting
/// `http://` or `https://`; an empty authority (the part before the first `/` after the
/// scheme); credentials (`@` in the authority); whitespace; control characters and every
/// other `patch::is_invisible` character (bidi, zero-width, line separators); `?` and `#`
/// (query, fragment); and `"` `<` `>` `\\` `` ` ``. It is printed into the agent briefs (and
/// `404.html`), so a value that could end a URL early, start a new line or reorder text is
/// refused, not cleaned.
pub(crate) fn base_url(raw: &str) -> Result<String, String> {
    let authority_ok = |rest: &str| {
        let authority = rest.split('/').next().unwrap_or("");
        !authority.is_empty() && !authority.contains('@')
    };
    let ok = ["http://", "https://"]
        .iter()
        .any(|scheme| raw.strip_prefix(scheme).is_some_and(authority_ok))
        && !raw.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || crate::patch::is_invisible(c)
                || matches!(c, '?' | '#' | '"' | '<' | '>' | '\\' | '`')
        });
    if !ok {
        return Err(format!(
            "--base-url {raw:?}: an http:// or https:// URL with a host, and no credentials, \
             query, fragment, whitespace, invisible or control characters, or any of \" < > \\ `"
        ));
    }
    Ok(raw.trim_end_matches('/').to_string())
}

/// What a challenge's build error starts with when `git hash-object` failed on a landed
/// patch: the build prints that once, however many challenges it hit.
const GIT_FAILED: &str = "git hash-object failed on a landed patch";

/// `path` made absolute and resolved, as far as it exists; the rest appended as written,
/// with `.` dropped and `..` taking off the name before it, as creating the directories would
/// (`nosuch/../challenges` is `challenges`).
fn resolved(path: &Path) -> Result<std::path::PathBuf, String> {
    use std::path::Component;
    let abs = std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = std::path::PathBuf::new();
    for c in abs.components() {
        match c {
            Component::CurDir => continue,
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
        // Where it exists, the real path (symbolic links followed).
        if let Ok(real) = out.canonicalize() {
            out = real;
        }
    }
    Ok(out)
}

/// Refuses an `--out` that is `--root`, lies inside it, or contains it (the repository root
/// among them): the build deletes and rewrites directories under `out`, so it must never
/// point at the sources.
pub(crate) fn out_ok(root: &Path, out: &Path) -> Result<(), String> {
    let (r, o) = (resolved(root)?, resolved(out)?);
    if o.starts_with(&r) || r.starts_with(&o) {
        return Err(format!(
            "--out {}: the site is not written into or over the challenges (--root {}) or a \
             directory that holds them, such as the repository root",
            out.display(),
            root.display()
        ));
    }
    Ok(())
}

/// Top-level names the site writes itself: a challenge with one of these slugs gets no page.
const RESERVED: [&str; 6] = ["assets", "feeds", "diffs", "people", "how", "join"];

/// Whether a challenge gets `<slug>/`: its slug passes `challenge::is_slug` and is not one of
/// the site's own top-level names. Prints why not.
fn page_safe(slug: &str) -> bool {
    if !crate::challenge::is_slug(slug) {
        eprintln!("site: {slug:?}: not a page-safe slug");
        return false;
    }
    if RESERVED.contains(&slug) {
        eprintln!("site: {slug}: the site writes its own {slug}/, so this challenge gets no page");
        return false;
    }
    true
}

/// The fields Task 4 adds to a listed challenge: its page, its brief and its threat model.
fn add_page_fields(c: &mut Value, root: &Path) {
    let slug = str_of(&c["slug"]).to_string();
    let safe = page_safe(&slug);
    c["page"] = json!(safe.then(|| format!("{slug}/index.html")));
    c["agent"] = json!(safe.then(|| format!("{slug}/agent.md")));
    // Read from a path built from the slug only once the slug has passed `page_safe`.
    c["threat_model"] = if safe {
        data::threat_model(&root.join(&slug))
    } else {
        json!([])
    };
}

/// Writes `index.html`, `404.html`, `assets/`, `challenges.json`, `agent.md` and, for each
/// listed challenge with a page, `<slug>/index.html` and `<slug>/agent.md`, into `out`.
/// `base_url` is where `out` is served; `cb feed` fails if `base_url` refuses it.
pub fn write(
    root: &Path,
    out: &Path,
    feeds: &[String],
    generated_at: &str,
    base_url: &str,
) -> Result<(), String> {
    let base = self::base_url(base_url)?;
    out_ok(root, out)?;
    let dropped_before = html::dropped_so_far();
    let cfg = config::load(&config::repo_root(root));
    let candidates = root
        .parent()
        .map(|p| p.join("candidates"))
        .unwrap_or_else(|| "candidates".into());
    // Open and closed challenges are listed (a closed one keeps its page and diffs); drafts
    // keep their feeds but aren't published on the site.
    let listed = |c: &Value| c["status"] == "open" || c["status"] == "closed";
    // A challenge that doesn't load gets nothing written for it, and the build fails once the
    // rest is written: a site without it must not be published over one that has it.
    let mut patches = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    let challenges: Vec<Value> = slugs(root)?
        .iter()
        .filter_map(|s| {
            let mut mine = Vec::new();
            let c = challenge(root, &candidates, s, feeds.contains(s), &mut mine);
            if c.as_ref().is_ok_and(listed) {
                patches.append(&mut mine);
            }
            c.map_err(|e| {
                let git = e.starts_with(GIT_FAILED);
                if !git || !failed.iter().any(|f| f.starts_with(GIT_FAILED)) {
                    eprintln!("site: skipping {s}: {e}");
                }
                failed.push(if git {
                    format!("{GIT_FAILED} ({s})")
                } else {
                    s.clone()
                });
            })
            .ok()
        })
        .filter(listed)
        .map(|mut c| {
            add_page_fields(&mut c, root);
            c
        })
        .collect();
    let listed_slugs: Vec<&str> = challenges.iter().map(|c| str_of(&c["slug"])).collect();
    let data = json!({
        "site_schema_version": SITE_SCHEMA_VERSION,
        "generated_at": generated_at,
        "site": {
            "title": cfg.title,
            "intro": cfg.intro,
            "repo": cfg.repo.as_ref().filter(|_| cfg.public_repo),
            "accent": cfg.accent,
            "accent_dark": cfg.accent_dark,
        },
        "upcoming": data::upcoming(&cfg, &listed_slugs),
        "activity": data::activity(&challenges, ACTIVITY),
        "challenges": challenges,
    });
    let w = |rel: &str, body: &str| {
        let p = out.join(rel);
        std::fs::write(&p, body).map_err(|e| format!("{}: {e}", p.display()))
    };
    std::fs::create_dir_all(out.join("assets")).map_err(|e| e.to_string())?;
    w("assets/style.css", STYLE)?;
    w("assets/research.js", RESEARCH)?;
    w("assets/lib.js", LIB)?;
    w("assets/enhance.js", ENHANCE)?;
    // The accent colours from site.toml, as a style sheet: the pages carry no <style>.
    let (light, dark) = cfg.accents();
    w(layout::ACCENT, &html::accent_css(light, dark))?;
    w(layout::FAVICON, &html::favicon_svg(light))?;
    if cfg.theme == config::Theme::Aero {
        w(layout::AERO, AERO_CSS)?;
        w(layout::AERO_WALL, AERO_WALL)?;
    }
    // Shipped until the site was split into pages; an old copy must not linger.
    let _ = std::fs::remove_file(out.join("assets/app.js"));
    // Rewritten whole each build: a diff whose row left the page goes too.
    let _ = std::fs::remove_dir_all(out.join("diffs"));
    write_diffs(out, &patches)?;
    let font = out.join("assets/instrument-sans.woff2");
    std::fs::write(&font, FONT).map_err(|e| format!("{}: {e}", font.display()))?;
    w(
        "challenges.json",
        &(serde_json::to_string_pretty(&data).unwrap() + "\n"),
    )?;
    // The page always fetches state.json; a placeholder (no generated_at)
    // keeps that fetch from 404ing until the deploy workflow writes the real one.
    if !out.join("state.json").exists() {
        w("state.json", "{\"generated_at\": null, \"pulls\": []}\n")?;
    }
    // Each challenge's directory is rewritten whole: a submission page an older build wrote
    // (`<slug>/s/<key>.html`) goes, and so does the directory of an upcoming challenge (it
    // has no page yet).
    let upcoming_slugs = cfg.upcoming.iter().map(|u| u.slug.as_str());
    for slug in listed_slugs.iter().copied().chain(upcoming_slugs) {
        if crate::challenge::is_slug(slug) && !RESERVED.contains(&slug) {
            let _ = std::fs::remove_dir_all(out.join(slug));
        }
    }
    for c in data["challenges"].as_array().into_iter().flatten() {
        let Some(rel) = c["agent"].as_str() else {
            continue;
        };
        let dir = out.join(str_of(&c["slug"]));
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        w(rel, &brief::challenge_brief(c, &cfg, &base))?;
    }
    w("agent.md", &brief::site_brief(&data, &cfg, &base))?;
    for c in data["challenges"].as_array().into_iter().flatten() {
        let Some(page) = c["page"].as_str() else {
            continue;
        };
        w(page, &challenge_page(c, &data, &cfg, generated_at, &base))?;
        // A page per record's diff (`<slug>/s/<key>.html`), which the records table links:
        // from the newest promoted attempt naming it.
        let slug = str_of(&c["slug"]);
        let mut done: Vec<&str> = Vec::new();
        for a in c["attempts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["status"] == "promoted")
        {
            let Some(diff) = a["diff"].as_str() else {
                continue;
            };
            if done.contains(&diff) {
                continue;
            }
            done.push(diff);
            let (Some(rel), Some((_, text))) = (
                submission::page_path(slug, diff),
                patches.iter().find(|(p, _)| p == diff),
            ) else {
                continue;
            };
            let dir = out.join(slug).join("s");
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            w(&rel, &submission_doc(c, a, text, &data, &cfg, generated_at))?;
        }
    }
    std::fs::create_dir_all(out.join("join")).map_err(|e| format!("join: {e}"))?;
    w("join/index.html", &join_doc(&data, &cfg, generated_at))?;
    std::fs::create_dir_all(out.join("how")).map_err(|e| format!("how: {e}"))?;
    w("how/index.html", &how_doc(&data, &cfg, generated_at))?;
    std::fs::create_dir_all(out.join("people")).map_err(|e| format!("people: {e}"))?;
    w("people/index.html", &people_doc(&data, &cfg, generated_at))?;
    w("404.html", &layout::not_found(&cfg, &base, generated_at))?;
    w("index.html", &hub_page(&data, &cfg, generated_at))?;
    // A restricted attribute whose value failed its rule was left out: the page is still
    // safe, but may mean something else (a `hidden` dropped shows a control).
    let dropped = html::dropped_so_far() - dropped_before;
    if dropped > 0 {
        eprintln!(
            "site: warning: {dropped} attribute(s) left out because their value failed its rule"
        );
    }
    if !failed.is_empty() {
        return Err(format!(
            "site: {} challenge(s) could not be built, and nothing was written for them: {}",
            failed.len(),
            failed.join(", ")
        ));
    }
    Ok(())
}

fn submission_doc(
    c: &Value,
    a: &Value,
    patch: &str,
    data: &Value,
    cfg: &config::SiteConfig,
    generated_at: &str,
) -> String {
    let menu = layout::menu_items(data, cfg, submission::DEPTH);
    let id = a["submission"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("submission");
    // The summary is the submitter's: shown in the page, never put in an attribute.
    let description = None;
    layout::page(
        &layout::Shell {
            cfg,
            menu: &menu,
            depth: submission::DEPTH,
            title: format!("{id} · {}", data::display_name(c)),
            description,
            scripts: &[],
            data: None,
            alternates: Vec::new(),
            home: false,
            generated_at: generated_at.to_string(),
        },
        submission::submission_page(c, a, patch, cfg),
    )
}

/// A challenge's title: its candidate or README title, else its slug.
fn title_of(c: &Value) -> &str {
    c["title"]
        .as_str()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| str_of(&c["slug"]))
}

/// Bring your agent, `join/index.html`: its `<main>` is `join::join_page`.
fn join_doc(data: &Value, cfg: &config::SiteConfig, generated_at: &str) -> String {
    let menu = layout::menu_items(data, cfg, 1);
    let challenges = data["challenges"].as_array().map_or(&[][..], Vec::as_slice);
    layout::page(
        &layout::Shell {
            cfg,
            menu: &menu,
            depth: 1,
            title: join::TITLE.to_string(),
            description: Some(join::DESCRIPTION.to_string()),
            scripts: &[],
            data: None,
            alternates: Vec::new(),
            home: false,
            generated_at: generated_at.to_string(),
        },
        join::join_page(challenges, cfg),
    )
}

/// People, `people/index.html`: its `<main>` is `people::people_page`.
fn people_doc(data: &Value, cfg: &config::SiteConfig, generated_at: &str) -> String {
    let menu = layout::menu_items(data, cfg, 1);
    let challenges = data["challenges"].as_array().map_or(&[][..], Vec::as_slice);
    layout::page(
        &layout::Shell {
            cfg,
            menu: &menu,
            depth: 1,
            title: people::TITLE.to_string(),
            description: Some(people::DESCRIPTION.to_string()),
            scripts: &[],
            data: None,
            alternates: Vec::new(),
            home: false,
            generated_at: generated_at.to_string(),
        },
        people::people_page(challenges, cfg),
    )
}

/// How it works, `how/index.html`: its `<main>` is `how::how_page`.
fn how_doc(data: &Value, cfg: &config::SiteConfig, generated_at: &str) -> String {
    let menu = layout::menu_items(data, cfg, 1);
    layout::page(
        &layout::Shell {
            cfg,
            menu: &menu,
            depth: 1,
            title: how::TITLE.to_string(),
            description: Some(how::DESCRIPTION.to_string()),
            scripts: &[],
            data: None,
            alternates: Vec::new(),
            home: false,
            generated_at: generated_at.to_string(),
        },
        how::how_page(data, cfg),
    )
}

/// The hub, `index.html`: its `<main>` is `hub::hub`.
fn hub_page(data: &Value, cfg: &config::SiteConfig, generated_at: &str) -> String {
    use html::{Href, Mime};
    let main = hub::hub(data, cfg);
    let alternates = [
        (Mime::Json, "challenges.json"),
        (Mime::Markdown, "agent.md"),
    ]
    .into_iter()
    .filter_map(|(m, p)| Some((m, Href::internal(p, 0)?)))
    .collect();
    let menu = layout::menu_items(data, cfg, 0);
    layout::page(
        &layout::Shell {
            cfg,
            menu: &menu,
            depth: 0,
            title: cfg.title.clone(),
            description: None,
            scripts: &[],
            data: None,
            alternates,
            home: true,
            generated_at: generated_at.to_string(),
        },
        main,
    )
}

/// A challenge's page: `challenge::challenge_page`, or for a research challenge
/// `challenge::research_page` with `research.js` and the data it draws from. `base_url` is
/// where the site is served.
fn challenge_page(
    c: &Value,
    data: &Value,
    cfg: &config::SiteConfig,
    generated_at: &str,
    base_url: &str,
) -> String {
    use html::{Href, Mime};
    let summary = c["summary"].as_str().filter(|s| !s.trim().is_empty());
    let research = c["type"] == "research";
    let main = if research {
        challenge::research_page(c, cfg, base_url)
    } else {
        challenge::challenge_page(c, data, cfg, generated_at, base_url)
    };
    let mut alternates: Vec<(Mime, Href)> = Vec::new();
    if let Some(h) = c["feed"].as_str().and_then(|f| Href::internal(f, 1)) {
        alternates.push((Mime::Json, h));
    }
    if let Some(h) = c["agent"].as_str().and_then(|f| Href::internal(f, 1)) {
        alternates.push((Mime::Markdown, h));
    }
    let menu = layout::menu_items(data, cfg, 1);
    layout::page(
        &layout::Shell {
            cfg,
            menu: &menu,
            depth: 1,
            title: title_of(c).to_string(),
            description: summary.map(str::to_string),
            scripts: if research {
                &["assets/research.js"]
            } else {
                &[]
            },
            data: research.then(|| challenge::research_data(c)),
            alternates,
            home: false,
            generated_at: generated_at.to_string(),
        },
        main,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `--name: #rrggbb;` in the first block of `css` that starts with `block_start`, up to its
    /// closing `}` (the token blocks hold no nested braces).
    fn css_vars(css: &str, block_start: &str) -> std::collections::HashMap<String, String> {
        let at = css.find(block_start).expect("the block") + block_start.len();
        let body = &css[at..at + css[at..].find('}').expect("its end")];
        body.split(';')
            .filter_map(|decl| {
                let (name, value) = decl.split_once(':')?;
                let (name, value) = (name.trim(), value.trim());
                (name.starts_with("--")
                    && value.len() == 7
                    && value.starts_with('#')
                    && value[1..].bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| (name.to_string(), value.to_string()))
            })
            .collect()
    }

    #[test]
    fn assets_stay_within_their_byte_budget() {
        // 36 KiB: the redesign's cards, menu, art and terminal, the hero board, avatars and
        // the submission page on top of every page's rules.
        assert!(STYLE.len() <= 36 * 1024, "style.css {}", STYLE.len());
        // The one web font, Instrument Sans (wght 400–700, wdth 75–100): 57 236 bytes.
        assert!(
            FONT.len() <= 60 * 1024,
            "instrument-sans.woff2 {}",
            FONT.len()
        );
        assert!(
            LIB.len() + ENHANCE.len() <= 19 * 1024,
            "lib+enhance {}",
            LIB.len() + ENHANCE.len()
        );
        assert!(
            RESEARCH.len() <= 34 * 1024,
            "research.js {}",
            RESEARCH.len()
        );
        assert!(
            !STYLE.contains("box-shadow:")
                || STYLE.matches("box-shadow: none").count()
                    == STYLE.matches("box-shadow:").count()
        );
        assert!(
            !STYLE.contains("http://") && !STYLE.contains("https://") && !STYLE.contains("@import")
        );
        assert!(AERO_CSS.len() <= 20 * 1024, "aero.css {}", AERO_CSS.len());
        assert!(
            AERO_WALL.len() <= 6 * 1024,
            "aero-wall.svg {}",
            AERO_WALL.len()
        );
        // The one URL the Aero sheet may name is its wallpaper, a file of the site.
        let rest = AERO_CSS.replace("url(\"aero-wall.svg\")", "");
        assert!(
            !rest.contains("url(")
                && !rest.contains("http://")
                && !rest.contains("https://")
                && !rest.contains("@import")
        );
        let wall = AERO_WALL.replace("xmlns=\"http://www.w3.org/2000/svg\"", "");
        for bad in ["<script", "href=", "http", "<style", "<image", "@import"] {
            assert!(!wall.contains(bad), "{bad}");
        }
    }

    /// Found by eye (Task 16), each a page wider than the window:
    /// - at 375 px a long URL or path in a context source widened the builder's ledger-cbor
    ///   page to 445 px: any unbroken word in running text wraps where it would overflow
    ///   (`break-word` leaves tables' min-content widths alone);
    /// - from 720 to 1100 px a page scrolled sideways: the visually hidden copy of a grouped
    ///   number (`.vh`, absolutely positioned) escaped its table's scroll box, whose
    ///   `position: relative` now contains it;
    /// - a 39-character login in a select set the minimum width of a flex row.
    #[test]
    fn a_long_word_wraps_instead_of_widening_the_page() {
        let rule = |sel: &str| {
            let r = &STYLE[STYLE
                .find(&format!("\n{sel} {{"))
                .unwrap_or_else(|| panic!("{sel}"))..];
            r[..r.find('}').unwrap()].to_string()
        };
        assert!(rule("body").contains("overflow-wrap: break-word;"));
        assert!(rule(".table-wrap").contains("position: relative;"));
        assert!(rule("select, input").contains("max-width: 100%;"));
    }

    /// A typed terminal shows its lines in turn: `.term .ln` sets the `animation` shorthand,
    /// which resets `animation-delay`, so each line's delay must be at least as specific
    /// (`.term .ln<i>`), and the cursor's (`.ln<i> + .cursor`) outranks `.cursor`'s.
    #[test]
    fn typed_lines_keep_their_delays() {
        assert!(STYLE.contains(".term .ln { opacity: 0; animation:"));
        for i in 1..=8 {
            let rule = format!(".ln{i} {{");
            let scoped = format!(".term .ln{i} {{ animation-delay: ");
            assert_eq!(STYLE.matches(&rule).count(), 1, "{rule}");
            assert!(STYLE.contains(&scoped), "{scoped}");
            let cursor = format!(".ln{i} + .cursor {{ animation-delay: ");
            assert!(STYLE.contains(&cursor), "{cursor}");
        }
    }

    /// The Aero inner pages recolour the chart (the area, the record line, the bar line and
    /// the ada axis): each is named by a selector of the Aero sheet scoped under `body.aero`.
    #[test]
    fn aero_inner_pages_restyle_the_chart() {
        // Every selector of the sheet, comma-split, with comments dropped.
        let mut text = String::new();
        let mut rest = AERO_CSS;
        while let Some(i) = rest.find("/*") {
            text.push_str(&rest[..i]);
            rest = &rest[i + rest[i..].find("*/").unwrap() + 2..];
        }
        text.push_str(rest);
        let selectors: Vec<&str> = text
            .split('{')
            .map(|s| s.rsplit(['}', ';']).next().unwrap().trim())
            .filter(|s| !s.starts_with('@') && !s.is_empty())
            .flat_map(|s| s.split(',').map(str::trim))
            .collect();
        for name in [".chart .area", ".rec-line", ".bar-line", ".axis-ada"] {
            assert!(
                selectors
                    .iter()
                    .any(|s| s.starts_with("body.aero") && s.contains(name)),
                "no body.aero rule for {name}"
            );
        }
        // Nothing animates: a terminal's lines show at once and its cursor stands still.
        let still = "body.aero:not(.aero-home) .term .ln, body.aero:not(.aero-home) .cursor \
                     { animation: none; opacity: 1; }";
        assert!(AERO_CSS.contains(still), "{still}");
        // Aero prints plain: the page's sky is for screens (inside `@media screen {`).
        let sky = "body.aero:not(.aero-home) { background: var(--bg); }";
        let at = AERO_CSS.find(sky).expect("the sky rule");
        let open = AERO_CSS[..at]
            .rfind("@media screen {")
            .expect("a screen block")
            + 15;
        let between = &AERO_CSS[open..at];
        assert_eq!(between.matches('{').count(), between.matches('}').count());
    }

    /// A maximised hub window fills the page under the 52 px taskbar, which stays above it.
    #[test]
    fn aero_max_window_sits_under_the_taskbar() {
        let rule = |sel: &str| {
            let r = &AERO_CSS[AERO_CSS.find(sel).unwrap_or_else(|| panic!("{sel}"))..];
            r[..r.find('}').unwrap()].to_string()
        };
        let max = rule(".win.max {");
        assert!(
            max.contains("position: fixed;") && max.contains("inset: 52px 0 0 0;"),
            "{max}"
        );
        assert!(
            max.contains("z-index: 90;") && max.contains("resize: none"),
            "{max}"
        );
        // The script's caption buttons do not print.
        let print = &AERO_CSS[AERO_CSS.find("@media print {").expect("a print block")..];
        assert!(print.contains("body.aero .caps { display: none; }"));
        let bar = rule("body.aero .site-header {");
        assert!(
            bar.contains("min-height: 52px;") && bar.contains("z-index: 100;"),
            "{bar}"
        );
    }

    #[test]
    fn every_text_colour_pair_meets_contrast() {
        for (scheme, vars) in [
            ("light", css_vars(STYLE, ":root {")),
            ("dark", css_vars(STYLE, ":root[data-theme=dark] {")),
        ] {
            // `--faint` is for decoration only (the wordmark, a greyed dot), never for words.
            for fg in ["--ink", "--dim", "--good", "--red", "--bar", "--accent"] {
                for bg in ["--bg", "--card"] {
                    let r = super::config::contrast(&vars[fg], &vars[bg]).unwrap();
                    assert!(r >= 4.5, "{scheme} {fg} on {bg}: {r:.2}");
                }
            }
        }
        // The Aero sheet: the same checks, its backgrounds the AERO_* constants. Its accent is
        // the site's (accent.css, checked in config), so it sets none.
        for (scheme, block, paper, surface) in [
            (
                "light",
                ":root {",
                config::AERO_PAPER_LIGHT,
                config::AERO_SURFACE_LIGHT,
            ),
            (
                "dark",
                ":root[data-theme=dark] {",
                config::AERO_PAPER_DARK,
                config::AERO_SURFACE_DARK,
            ),
        ] {
            let vars = css_vars(AERO_CSS, block);
            assert!(vars["--bg"].eq_ignore_ascii_case(paper), "aero {scheme}");
            assert!(
                vars["--card"].eq_ignore_ascii_case(surface),
                "aero {scheme}"
            );
            assert!(!vars.contains_key("--accent"));
            for fg in ["--ink", "--dim", "--good", "--red", "--bar"] {
                for bg in ["--bg", "--card"] {
                    let r = super::config::contrast(&vars[fg], &vars[bg]).unwrap();
                    assert!(r >= 4.5, "aero {scheme} {fg} on {bg}: {r:.2}");
                }
            }
        }
        assert_eq!(
            css_vars(AERO_CSS, ":root:not([data-theme=light]) {"),
            css_vars(AERO_CSS, ":root[data-theme=dark] {")
        );
        // The system-dark block holds the same values as the explicit dark one.
        let sys = css_vars(STYLE, ":root:not([data-theme=light]) {");
        assert_eq!(sys, css_vars(STYLE, ":root[data-theme=dark] {"));
        // The backgrounds site.toml's accents are checked against are the style sheet's.
        for (scheme, paper, surface) in [
            (":root {", config::PAPER_LIGHT, config::SURFACE_LIGHT),
            (
                ":root[data-theme=dark] {",
                config::PAPER_DARK,
                config::SURFACE_DARK,
            ),
        ] {
            let vars = css_vars(STYLE, scheme);
            assert!(vars["--bg"].eq_ignore_ascii_case(paper), "{scheme}");
            assert!(vars["--card"].eq_ignore_ascii_case(surface), "{scheme}");
        }
        // The accents accent.css sets by default are the style sheet's.
        let (l, d) = config::DEFAULT_ACCENT;
        assert!(css_vars(STYLE, ":root {")["--accent"].eq_ignore_ascii_case(l));
        assert!(sys["--accent"].eq_ignore_ascii_case(d));
    }

    /// No unused rules: every class the style sheet names is written by the Rust pages or by a
    /// script `cb` ships. `out-<class>` is built from `num::outcome`'s classes, `dN` by
    /// research.js (`"dot d"`, `"key d"`).
    #[test]
    fn every_class_in_the_style_sheet_is_used() {
        // Classes the pages carry: every `class="…"` the generator wrote, over the fixture
        // site and the builder's own challenges. CI checks out one commit (depth 1), and the
        // builder's in-place diffs come from git history it does not have: every class of a
        // diff must come from the fixture site.
        let (out, _) = layout::fixture_site("classes");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
        let out2 = crate::paths::scratch("classes-builder");
        crate::feed::build(&root, &out2, "https://x", "2026-12-05T00:00:00Z").unwrap();
        let classes = |dir: &Path| {
            let mut set = std::collections::BTreeSet::new();
            for f in layout::walk_html(dir) {
                let t = std::fs::read_to_string(&f).unwrap();
                for (i, _) in t.match_indices(" class=\"") {
                    let v = &t[i + 8..];
                    set.extend(
                        v[..v.find('"').unwrap()]
                            .split_whitespace()
                            .map(String::from),
                    );
                }
            }
            set
        };
        let mut markup = classes(&out);
        markup.extend(classes(&out2));
        // … and the Aero theme's, which only its own sites carry.
        let aero_out = layout::aero_site("classes-aero");
        markup.extend(classes(&aero_out));
        let _ = std::fs::remove_dir_all(&aero_out);
        let _ = std::fs::remove_dir_all(&out);
        let _ = std::fs::remove_dir_all(&out2);
        // … and the literal classes of the generator's source, for states the fixtures do
        // not reach: `("class", "…")`, `class=\"…\"`, `stack_table("…"` and `para("…"`.
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/pages");
        for e in std::fs::read_dir(src).unwrap().flatten() {
            let t = std::fs::read_to_string(e.path()).unwrap();
            let t = &t[..t.find("\n#[cfg(test)]\nmod tests").unwrap_or(t.len())];
            for pat in ["(\"class\", \"", "class=\\\"", "stack_table(\"", "para(\""] {
                for (i, _) in t.match_indices(pat) {
                    let v = &t[i + pat.len()..];
                    let v = &v[..v.find(['"', '\\']).unwrap()];
                    markup.extend(v.split_whitespace().map(String::from));
                }
            }
        }
        // Art's computed classes: a fill facet's `f0`…`f5`, and a typed line's `ln ln<i>`
        // (i from 1 to 8).
        let art = include_str!("pages/art.rs");
        assert!(art.contains(r#"["f0", "f1", "f2", "f3", "f4", "f5"]"#));
        assert!(art.contains(r#"format!("ln ln{} {class}", i + 1)"#));
        markup.extend((0..6).map(|i| format!("f{i}")));
        markup.extend((1..=8).map(|i| format!("ln{i}")));
        markup.insert("ln".into());
        // An outcome's class is `out-` and the third word of its (glyph, word, class).
        for k in ["good", "bad", "wait", "warn", "plain", "base"] {
            assert!(
                include_str!("pages/num.rs").contains(&format!("\"{k}\")")),
                "{k}"
            );
            markup.insert(format!("out-{k}"));
        }
        // Classes the scripts write: the literal class of each `el(tag, "…")`, `"class": "…"`
        // and `attr(e, "class", "…")`; a literal ending in a letter and then `" +` is a
        // prefix that a number completes (`"dot d" + slot` → d0 … d7).
        let mut scripted = std::collections::BTreeSet::new();
        let mut prefixes = Vec::new();
        for js in [LIB, ENHANCE, RESEARCH] {
            let mut lits = Vec::new();
            for pat in ["\"class\": \"", "\"class\", \""] {
                lits.extend(js.match_indices(pat).map(|(i, _)| i + pat.len()));
            }
            for (i, _) in js.match_indices("el(\"") {
                let rest = &js[i + 4..];
                let tag = rest.find('"').unwrap();
                if rest[tag..].starts_with("\", \"") {
                    lits.push(i + 4 + tag + 4);
                }
            }
            for at in lits {
                let v = &js[at..];
                let end = v.find('"').unwrap();
                let words: Vec<&str> = v[..end].split_whitespace().collect();
                let prefix = v[end..].starts_with("\" + ") && !v[..end].ends_with(' ');
                for (k, w) in words.iter().enumerate() {
                    if prefix && k + 1 == words.len() {
                        prefixes.push(w.to_string());
                    } else {
                        scripted.insert(w.to_string());
                    }
                }
            }
        }
        // Classes research.js picks between in an expression (`ok ? "o-good" : "o-bad"`,
        // `"pt" + (selected ? " sel" : "")`, `cls += " dl-add"`): each must be in it as such a
        // literal.
        for w in [
            "o-good", "o-bad", "o-warn", "sel", "dl", "dl-add", "dl-del", "dl-hunk", "dl-meta",
        ] {
            assert!(
                RESEARCH.contains(&format!("\"{w}\"")) || RESEARCH.contains(&format!("\" {w}\"")),
                "{w}"
            );
            scripted.insert(w.to_string());
        }
        // A hub window's state is the whole class lib.js's `winNext` returns ("win", "win min"
        // or "win max"), each a literal there, which enhance.js sets through attr().
        let win_next = &LIB[LIB.find("function winNext(").expect("winNext")..];
        let win_next = &win_next[..win_next.find("\n  }\n").unwrap()];
        for c in ["win min", "win max"] {
            assert!(win_next.contains(&format!("return \"{c}\";")), "{c}");
            scripted.extend(c.split_whitespace().map(String::from));
        }
        assert!(ENHANCE.contains("attr(w, \"class\", CB.winNext("));
        assert!(
            markup.len() > 60 && scripted.len() > 20,
            "{markup:?} {scripted:?}"
        );
        assert!(prefixes.iter().any(|p| p == "d"), "{prefixes:?}");
        // Selectors only: drop comments and declaration blocks.
        let mut styled = std::collections::BTreeSet::new();
        for sheet in [STYLE, AERO_CSS] {
            let mut sel = String::new();
            let (mut depth, mut rest) = (0usize, sheet);
            while let Some(c) = rest.chars().next() {
                if rest.starts_with("/*") {
                    rest = &rest[rest.find("*/").unwrap() + 2..];
                    continue;
                }
                match c {
                    '{' => {
                        // @media blocks hold rules; any other block holds declarations.
                        let head = sel
                            .rsplit(['}', ';'])
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        // An `@media` head ends with `;`, so the first rule inside it has a
                        // head of its own (not "@media … selector").
                        if head.starts_with("@media") {
                            sel.push(';');
                        } else {
                            depth += 1;
                            sel.push(' ');
                        }
                    }
                    '}' => {
                        depth = depth.saturating_sub(1);
                        sel.push('}');
                    }
                    _ if depth == 0 => sel.push(c),
                    _ => {}
                }
                rest = &rest[c.len_utf8()..];
            }
            let b = sel.as_bytes();
            for (i, _) in sel.match_indices('.') {
                let name: String = sel[i + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                    .collect();
                if !name.is_empty() && b[i + 1].is_ascii_alphabetic() {
                    styled.insert(name);
                }
            }
        }
        assert!(styled.len() > 60, "{styled:?}");
        let made = |c: &String| {
            markup.contains(c)
                || scripted.contains(c)
                || prefixes.iter().any(|p| {
                    c.strip_prefix(p.as_str())
                        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                })
        };
        let unused: Vec<_> = styled.iter().filter(|c| !made(c)).collect();
        assert!(
            unused.is_empty(),
            "classes no page or script writes: {unused:?}"
        );
        // Classes a page carries without a rule of their own: script hooks (a script finds
        // the element by them) and names that say what an element is where the look comes
        // from its other class or its element. Each must still be written and still unstyled.
        const NAMES: [&str; 19] = [
            // enhance.js: the theme button, <html>, the open-PR list
            "js",
            "pr-list",
            // research.js: hooks and names on elements styled by their other class
            "map",
            "pick-axis",
            "pick-nd",
            "block",
            "tuple",
            "diff-open",
            "map-legend",
            // a table's name: its look is .stack or table's own
            "records",
            "research-subs",
            "challenges",
            "activity",
            "people",
            // a paragraph's role: p's own measure
            "enter-lead",
            "agent-lead",
            "ctx-p",
            // an Aero window icon's name: its shapes carry the colours (.wi-a … .wi-d)
            "wi-home",
            "wi-folder",
        ];
        for n in NAMES {
            assert!(
                markup.contains(n) || scripted.contains(n),
                "{n} is not written"
            );
            assert!(!styled.contains(n), "{n} has a rule: drop it from NAMES");
        }
        let unstyled: Vec<_> = markup
            .union(&scripted)
            .filter(|c| !styled.contains(*c) && !NAMES.contains(&c.as_str()))
            .collect();
        assert!(unstyled.is_empty(), "classes no rule styles: {unstyled:?}");
    }

    #[test]
    fn markdown_to_plain_text() {
        assert_eq!(
            plain("Make [cardano-ledger](https://x.org/a) **fast**, `src/`\n  only"),
            "Make cardano-ledger fast, src/ only"
        );
        assert_eq!(plain("a [b] c"), "a [b] c");
        assert_eq!(
            plain("mail bob@example.com, or @alice"),
            "mail [email] or @alice"
        );
        assert_eq!(clip("abcdef", 3), "abc…");
    }

    #[test]
    fn only_the_category_of_a_reason_is_public() {
        for (reason, public) in [
            ("build: exit status: 1 /home/runner/x.hs:3: SECRET", "build"),
            ("record build: killed after 60 min", "record build"),
            (
                "the record (abc) did not verify and score on this sample: boom",
                "the record (abc) did not verify and score on this sample",
            ),
            ("wall-time guard: regressed", "wall-time guard: regressed"),
            ("verify failed", "verify failed"),
            ("1.02 beats 1 by >= 0.01", "1.02 beats 1 by >= 0.01"),
            ("", ""),
        ] {
            assert_eq!(public_reason(reason), public);
        }
    }

    #[test]
    fn a_challenge_that_does_not_load_fails_the_build_after_the_rest_is_written() {
        let root = crate::paths::scratch("pages-skip").join("challenges");
        let out = root.parent().unwrap().join("out");
        std::fs::create_dir_all(root.join("wip")).unwrap();
        std::fs::write(root.join("wip/challenge.toml"), "[challenge]\n").unwrap();
        let e = write(&root, &out, &[], "2026-01-01T00:00:00Z", "https://x").unwrap_err();
        assert!(
            e.contains("1 challenge(s) could not be built") && e.contains("wip"),
            "{e}"
        );
        // The rest of the site is written; nothing for the challenge that failed.
        let data: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap())
                .unwrap();
        assert_eq!(data["challenges"], json!([]));
        assert!(out.join("index.html").exists() && !out.join("wip").exists());
    }

    #[test]
    fn a_results_line_that_does_not_parse_fails_cb_feed() {
        let dir = crate::pipeline::tests::patch_repo_with_results();
        let root = dir.join("challenges");
        let results = root.join("toy/results.jsonl");
        let text = std::fs::read_to_string(&results).unwrap();
        std::fs::write(&results, format!("{text}{{not json\n")).unwrap();
        let out = dir.join("site");
        assert!(crate::feed::build(&root, &out, "https://x", "t").is_err());
        // Stops before any page is written, so the workflow never reaches its push.
        assert!(!out.join("index.html").exists());
        let e = write(&root, &out, &["toy".into()], "t", "https://x").unwrap_err();
        assert!(e.contains("toy"), "{e}");
    }

    /// Review B Important 2, end to end: a record at or below zero is beaten only past itself,
    /// so the JSON, the page and the brief all say so strictly (the hub shows no bar).
    #[test]
    fn a_record_at_or_below_zero_is_a_strict_bar_everywhere() {
        let dir = crate::pipeline::tests::patch_repo_with_results();
        let root = dir.join("challenges");
        append_result(
            &root,
            json!({"stage": "promotion", "status": "promoted", "submission": "bob-lower", "value": -2.0,
                   "by": "bob", "at": "2026-01-02T00:00:00Z"}),
        );
        let c = challenge_for_test(&root, "toy");
        assert_eq!(c["to_beat"], -2.0);
        assert_eq!(c["to_beat_strict"], true);
        let op = if c["direction"] == "maximise" {
            ">"
        } else {
            "<"
        };
        let out = dir.join("site");
        write(&root, &out, &["toy".into()], "t", "https://x").unwrap();
        let read = |p: &str| std::fs::read_to_string(out.join(p)).unwrap();
        let want = format!("{} \u{2212}2<", if op == ">" { "&gt;" } else { "&lt;" });
        assert!(
            read("toy/index.html").contains(&want),
            "{}",
            read("toy/index.html")
        );
        assert!(
            read("toy/agent.md").contains(&format!(" {op} ")),
            "{}",
            read("toy/agent.md")
        );
        assert!(!read("toy/agent.md").contains("≥") && !read("toy/agent.md").contains("≤"));
    }

    /// Review B Important 3: where promotions are paired against the record, the page and the
    /// brief say the bar is the pull request's, and what decides on main.
    #[test]
    fn a_paired_challenge_says_what_decides_on_main() {
        let (out, d) = crate::pages::layout::fixture_site("paired-note");
        let c = &d["challenges"][0];
        assert!(num::paired_promotions(c));
        let note = num::paired_bar_note(c).unwrap();
        assert!(note.starts_with(
            "At the pull request a claim must reach this; on main both runs must measure at least 1."
        ), "{note}");
        assert!(
            note.ends_with("× the record on the same samples."),
            "{note}"
        );
        let read = |p: &str| std::fs::read_to_string(out.join(p)).unwrap();
        assert!(read("aiken-lms/index.html").contains(&note));
        assert!(read("aiken-lms/agent.md").contains(&note));
        // No paired decision on main yet: no such sentence.
        let dir = crate::pipeline::tests::patch_repo_with_results();
        let c = challenge_for_test(&dir.join("challenges"), "toy");
        assert!(!num::paired_promotions(&c) && num::paired_bar_note(&c).is_none());
    }

    #[test]
    fn a_git_failure_on_a_landed_patch_fails_the_build() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::pipeline::tests::patch_repo_with_results();
        let root = dir.join("challenges");
        // An entry that recorded its blob id: the build asks git for the landed file's.
        append_result(
            &root,
            json!({"stage": "pr", "status": "valid_claim_better", "submission": "alice-first",
                   "value": 45.0, "patch_sha": "a".repeat(40)}),
        );
        let file = root.join("toy/submissions/alice-first.patch");
        // git cannot read the file: hash-object fails on a file that is there.
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        let mut patches = Vec::new();
        let e = challenge(&root, &dir.join("none"), "toy", false, &mut patches);
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let e = e.unwrap_err();
        assert!(e.starts_with(GIT_FAILED), "{e}");
        // Readable again: the mismatched blob id only costs that row its diff.
        let c = challenge(&root, &dir.join("none"), "toy", false, &mut patches).unwrap();
        assert!(c["attempts"][0]["diff"].is_null());
    }

    #[test]
    fn readme_and_submitting_excerpts() {
        let dir = crate::paths::scratch("pages-md");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("README.md"),
            "# toy: a [toy](https://x) problem\n\nMake it *small*. Ask a@b.io\n\n| t |\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("SUBMITTING.md"),
            "# Submitting\n\n1. Open a PR\n   under `candidate/`.\n2. CI scores it.\n\nAfter.\n",
        )
        .unwrap();
        let (t, s) = readme(&dir, "toy");
        assert_eq!(t.as_deref(), Some("a toy problem"));
        assert_eq!(s.as_deref(), Some("Make it *small*. Ask [email]"));
        assert_eq!(readme(&dir, "other"), (None, None));
        assert_eq!(
            submit_steps(&dir),
            vec!["Open a PR under candidate/.", "CI scores it."]
        );
        // A walkthrough: the numbered sections are the steps, not its lists.
        std::fs::write(
            dir.join("SUBMITTING.md"),
            "# Submitting\n\nIntro.\n\n## 1. Branch, don't fork\n\nPush a `branch`\nhere.\n\n```sh\ngit x\n```\n\n\
             ## 2. What you may change\n\n- Only `.hs` files.\n\n## 3. Read the result\n\n1. **Gate**, a minute.\n2. Score.\n",
        )
        .unwrap();
        assert_eq!(
            submit_steps(&dir),
            vec![
                "Branch, don't fork. Push a branch here.",
                "What you may change. Only .hs files.",
                "Read the result. Gate, a minute. Score."
            ]
        );
        // A long step is cut at a word, never mid-word, with no bracket left open before `…`.
        let long = format!(
            "## 1. Long\n\n{} (binaries and more)\n\n## 2. B\n\nb.\n",
            "word ".repeat(78)
        );
        std::fs::write(dir.join("SUBMITTING.md"), long).unwrap();
        let steps = submit_steps(&dir);
        assert!(steps[0].ends_with("word…"), "{}", steps[0]);
        assert!(steps[0].chars().count() <= 401);
        assert_eq!(clip_words("one two three", 9), "one two…");
        assert_eq!(clip_words("one (two three", 6), "one…");
        assert_eq!(clip_words("one two", 7), "one two");
        assert_eq!(clip_words("onetwothree", 5), "onetw…");
    }

    #[test]
    fn the_participant_prompt_is_published_as_written() {
        let dir = crate::paths::scratch("pages-prompt");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(prompt(&dir), None);
        std::fs::write(dir.join("PROMPT.md"), " \n\n").unwrap();
        assert_eq!(prompt(&dir), None);
        // Commands survive: no Markdown stripping, no email redaction of the clone URL.
        let text = "Read `README.md`.\r\n\r\n  git clone git@github.com:o/r.git\r\n- *one* idea\n";
        std::fs::write(dir.join("PROMPT.md"), text).unwrap();
        assert_eq!(
            prompt(&dir).as_deref(),
            Some("Read `README.md`.\n\n  git clone git@github.com:o/r.git\n- *one* idea")
        );
        std::fs::write(dir.join("PROMPT.md"), "x".repeat(MAX_PROMPT + 50)).unwrap();
        assert_eq!(prompt(&dir).unwrap().chars().count(), MAX_PROMPT + 1);
    }

    #[test]
    fn a_submission_diff_covers_its_editable_paths_only() {
        let repo = crate::paths::scratch("pages-diff");
        std::fs::create_dir_all(repo.join("challenges/toy/candidate")).unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        let head = || {
            super::git(&repo, &["rev-parse", "HEAD"])
                .unwrap()
                .trim()
                .to_string()
        };
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("challenges/toy/candidate/a.txt"), "one\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", "base"]);
        std::fs::write(repo.join("challenges/toy/candidate/a.txt"), "two\n").unwrap();
        std::fs::write(repo.join("challenges/toy/results.jsonl"), "{}\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", "promote"]);
        let promoted = head();
        let ed = vec!["candidate/".to_string()];
        let p = patch(&repo, "challenges", "toy", &ed, "promotion", &promoted).unwrap();
        assert!(
            p.contains("-one\n+two\n") && !p.contains("results.jsonl"),
            "{p}"
        );
        // A PR head is compared from where it left main.
        git(&["checkout", "-qb", "pr", "HEAD~1"]);
        std::fs::write(repo.join("challenges/toy/candidate/a.txt"), "three\n").unwrap();
        git(&["commit", "-qam", "pr"]);
        let pr = head();
        git(&["checkout", "-q", "main"]);
        let p = patch(&repo, "challenges", "toy", &ed, "pr", &pr).unwrap();
        assert!(p.contains("-one\n+three\n"), "{p}");
        assert_eq!(
            patch(&repo, "challenges", "toy", &ed, "baseline", &promoted),
            None
        );
        assert_eq!(patch(&repo, "challenges", "toy", &ed, "pr", "HEAD"), None);
        assert_eq!(
            patch(&repo, "challenges", "toy", &ed, "pr", &"0".repeat(40)),
            None
        );
        // The paths are named under `--root`'s own name, not a fixed `challenges/`.
        assert_eq!(patch(&repo, "ch", "toy", &ed, "promotion", &promoted), None);
        assert_eq!(root_prefix(Path::new("/r/ch")), "ch");
        assert_eq!(root_prefix(&repo.join("challenges")), "challenges");
    }

    #[test]
    fn the_site_is_never_written_into_or_over_its_sources() {
        let repo = crate::paths::scratch("pages-out");
        let root = repo.join("challenges");
        std::fs::create_dir_all(root.join("toy")).unwrap();
        std::fs::write(root.join("toy/results.jsonl"), "{}\n").unwrap();
        for out in [
            root.clone(),
            root.join("toy"),
            root.join("new/site"),
            repo.clone(),
            repo.join("challenges/../challenges"),
            // `..` after a directory that does not exist yet: resolved as the build would
            // create it (Review S29 D3).
            repo.join("nosuch/../challenges"),
            repo.join("nosuch/deeper/../../challenges/toy"),
            root.join("toy/nosuch/.."),
            std::path::PathBuf::from("/"),
        ] {
            let e = write(&root, &out, &[], "t", "https://x").unwrap_err();
            assert!(e.contains("--out"), "{}: {e}", out.display());
            let e = crate::feed::build(&root, &out, "https://x", "t").unwrap_err();
            assert!(e.contains("--out"), "{}: {e}", out.display());
        }
        // Nothing was deleted or added.
        assert!(root.join("toy/results.jsonl").exists());
        assert!(!root.join("new").exists() && !root.join("feeds").exists());
        assert!(!repo.join("nosuch").exists());
        // A sibling of the challenges is fine.
        write(&root, &repo.join("site"), &[], "t", "https://x").unwrap();
    }

    /// A research challenge under `<scratch>/challenges/t` with accepted rows:
    /// baseline, `a` (new) and `b` (builds on a, answer changed).
    pub(crate) fn research_fixture(name: &str) -> std::path::PathBuf {
        let repo = crate::paths::scratch(name);
        let root = repo.join("challenges");
        std::fs::create_dir_all(&root).unwrap();
        let dir = crate::research::testkit::toy(&root, "t", crate::research::testkit::GOOD_JUDGE);
        let subs = dir.join("submissions");
        for id in ["a", "b"] {
            std::fs::create_dir_all(subs.join(id)).unwrap();
            for f in ["answer", "build.sh"] {
                std::fs::copy(subs.join("baseline").join(f), subs.join(id).join(f)).unwrap();
            }
        }
        std::fs::write(subs.join("a/README.md"), "# a\n\nA **new** approach.\n").unwrap();
        std::fs::write(subs.join("b/answer"), "43\n").unwrap();
        let row = |stage: &str,
                   id: &str,
                   at: &str,
                   novelty: &str,
                   dir: &str,
                   parent: Option<&str>| {
            json!({"schema": 2, "type": "research", "at": at, "stage": stage, "status": "accepted",
                   "slug": "t", "submission": id, "commit": "abc", "by": "x", "model": "m",
                   "contract": "main@1", "novelty": novelty, "direction": dir, "parent": parent,
                   "taxonomy": {"approach": "baseline"}, "proposed": [], "summary": "s",
                   "claims": [],
                   "axes": {"time_ms": {"median": 1.5, "min": 1.0, "max": 2.0, "n": 3},
                            "size_bytes": {"median": 42.0, "min": 42.0, "max": 42.0, "n": 3}},
                   "checks": []})
        };
        let rows = [
            row(
                "baseline",
                "baseline",
                "2026-01-01T00:00:00Z",
                "new",
                "baseline",
                None,
            ),
            row("accept", "a", "2026-01-02T00:00:00Z", "new", "alpha", None),
            row(
                "accept",
                "b",
                "2026-01-03T00:00:00Z",
                "builds-on",
                "alpha",
                Some("a"),
            ),
        ];
        let body: String = rows.iter().map(|r| format!("{r}\n")).collect();
        std::fs::write(dir.join("results.jsonl"), body).unwrap();
        root
    }

    #[test]
    fn research_entry_has_map_data() {
        let root = research_fixture("pages-research");
        let mut patches = Vec::new();
        let c = challenge(&root, &root.join("none"), "t", true, &mut patches).unwrap();
        assert_eq!(c["type"], "research");
        assert_eq!(c["state"], "open");
        assert_eq!(c["feed"], "feeds/t.json");
        assert!(c["axes"].as_array().unwrap().len() >= 2);
        assert_eq!(c["directions"].as_array().unwrap().len(), 2);
        let subs = c["submissions"].as_array().unwrap();
        assert_eq!(subs.len(), 3);
        assert_eq!(subs[0]["axes"]["time_ms"]["median"], 1.5);
        assert_eq!(c["attempts"]["accepted"], 3);
    }

    #[test]
    fn builds_on_gets_diff_against_parent() {
        let root = research_fixture("pages-research-diff");
        let mut patches = Vec::new();
        let c = challenge(&root, &root.join("none"), "t", true, &mut patches).unwrap();
        let b = c["submissions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "b")
            .unwrap();
        assert_eq!(b["diff"], "diffs/t/b.patch");
        assert_eq!(patches.len(), 1);
        let (path, text) = &patches[0];
        assert_eq!(path, "diffs/t/b.patch");
        assert!(text.contains("-42\n+43\n"), "{text}");
        assert!(
            !text.contains("baseline") && !text.contains("build.sh"),
            "{text}"
        );
        assert!(
            !text.contains(&root.to_string_lossy().to_string()),
            "{text}"
        );
    }

    #[test]
    fn new_submission_gets_files_not_diff() {
        let root = research_fixture("pages-research-new");
        let mut patches = Vec::new();
        let c = challenge(&root, &root.join("none"), "t", true, &mut patches).unwrap();
        let a = c["submissions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "a")
            .unwrap();
        assert!(a.get("diff").is_none());
        assert_eq!(a["files"], json!(["README.md", "answer", "build.sh"]));
        assert_eq!(a["readme"], "A new approach.");
    }

    /// Review A M6: a symlinked README or submission directory is not followed, a README is read
    /// only up to MAX_README, and a landed patch only up to what is shown.
    #[test]
    fn research_and_patch_reads_follow_no_symlink_and_stop_at_their_caps() {
        let root = research_fixture("pages-research-links");
        let sd = root.join("t/submissions/a");
        let secret = root.parent().unwrap().join("secret.txt");
        std::fs::write(&secret, "SECRET first paragraph.\n").unwrap();
        std::fs::remove_file(sd.join("README.md")).unwrap();
        std::os::unix::fs::symlink(&secret, sd.join("README.md")).unwrap();
        let c = challenge(&root, &root.join("none"), "t", true, &mut Vec::new()).unwrap();
        let a = c["submissions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "a")
            .unwrap();
        assert_eq!(a["readme"], "");
        assert_eq!(a["files"], json!(["answer", "build.sh"]));
        // The whole submission directory as a symlink: nothing listed.
        let elsewhere = root.parent().unwrap().join("elsewhere");
        std::fs::rename(&sd, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &sd).unwrap();
        assert!(file_listing(&sd).is_empty());
        assert_eq!(file_listing(&elsewhere), vec!["answer", "build.sh"]);
        // ...and its (regular) README is not read through it (Review S29 D4).
        std::fs::remove_file(elsewhere.join("README.md")).unwrap();
        std::fs::write(elsewhere.join("README.md"), "SECRET through the link.\n").unwrap();
        let c = challenge(&root, &root.join("none"), "t", true, &mut Vec::new()).unwrap();
        let a = c["submissions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "a")
            .unwrap();
        assert_eq!(a["readme"], "", "{a}");
        // A README past the cap is cut at a line within it.
        std::fs::remove_file(elsewhere.join("README.md")).unwrap();
        let long = format!("{}\n\nTAIL\n", "word ".repeat(MAX_README as usize / 5));
        std::fs::write(elsewhere.join("README.md"), &long).unwrap();
        assert!(!data::read_capped(&elsewhere.join("README.md"), MAX_README)
            .unwrap()
            .contains("TAIL"));
        // A landed patch past MAX_PATCH: cut while reading, the marker names the file's size.
        let dir = crate::paths::scratch("pages-big-patch");
        std::fs::create_dir_all(dir.join("submissions")).unwrap();
        let big = format!("{}é", "line\n".repeat(MAX_PATCH / 5 + 10));
        std::fs::write(dir.join("submissions/a-b.patch"), &big).unwrap();
        let text = landed_patch(&dir, "a-b").unwrap();
        assert!(text.ends_with(&format!(
            "\n[diff cut at 512 KiB of {} KiB]\n",
            big.len() / 1024
        )));
        assert!(text.len() < MAX_PATCH + 100);
    }

    /// `challenge` for a challenge with a feed and no candidates directory.
    fn challenge_for_test(root: &Path, slug: &str) -> Value {
        challenge_and_patches(root, slug).0
    }

    fn challenge_and_patches(root: &Path, slug: &str) -> (Value, Vec<(String, String)>) {
        let mut patches = Vec::new();
        let c = challenge(root, &root.join("no-candidates"), slug, true, &mut patches).unwrap();
        (c, patches)
    }

    fn append_result(root: &Path, entry: Value) {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .append(true)
            .open(root.join("toy/results.jsonl"))
            .and_then(|mut f| writeln!(f, "{entry}"))
            .unwrap();
    }

    #[test]
    fn patch_mode_challenge_json() {
        let dir = crate::pipeline::tests::patch_repo_with_results(); // baseline + alice-first promoted (pr 7, summary "lower")
        let c = challenge_for_test(&dir.join("challenges"), "toy");
        assert_eq!(c["submission_mode"], "patch");
        assert_eq!(c["max_patch_bytes"], 600);
        assert!(c.get("haskell_policy").is_none());
        let row = &c["attempts"].as_array().unwrap()[0];
        assert_eq!(row["submission"], "alice-first");
        assert_eq!(row["pr"], 7);
        assert_eq!(row["diff"], "diffs/toy/alice-first.patch");
    }

    #[test]
    fn a_patch_mode_challenge_with_haskell_says_so() {
        let dir = crate::pipeline::tests::patch_repo_with_results();
        let toml = dir.join("challenges/toy/challenge.toml");
        let text = std::fs::read_to_string(&toml).unwrap();
        let text = text.replace("[commands]", "[haskell]\nsrc = [\"src\"]\n[commands]");
        std::fs::write(&toml, text).unwrap();
        let c = challenge_for_test(&dir.join("challenges"), "toy");
        assert_eq!(c["haskell_policy"], true);
    }

    #[test]
    fn patch_mode_rows_and_the_published_patch() {
        let dir = crate::pipeline::tests::patch_repo_with_results();
        let root = dir.join("challenges");
        let (c, patches) = challenge_and_patches(&root, "toy");
        assert_eq!(c["editable"], json!(["answer"]));
        assert_eq!(c["max_bytes"], 64);
        let row = &c["attempts"][0];
        assert_eq!(row["summary"], "lower");
        assert_eq!(row["builds_on"], "baseline");
        assert_eq!(row["harness"], "h");
        let board = &c["board"][0];
        assert_eq!(board["submission"], "alice-first");
        assert_eq!(board["pr"], 7);
        assert_eq!(board["summary"], "lower");
        // The landed file's text, byte for byte.
        let landed =
            std::fs::read_to_string(root.join("toy/submissions/alice-first.patch")).unwrap();
        assert_eq!(
            patches,
            vec![("diffs/toy/alice-first.patch".to_string(), landed)]
        );
        // The baseline row and the fixture's first entry (a patch no longer in the tree) get none.
        let attempts = c["attempts"].as_array().unwrap();
        let gone = attempts
            .iter()
            .find(|a| a["submission"] == "alice-gone")
            .unwrap();
        assert!(gone["diff"].is_null());
        assert!(attempts.iter().find(|a| a["stage"] == "baseline").unwrap()["diff"].is_null());
    }

    #[test]
    fn a_patch_diff_needs_a_valid_id_and_a_regular_file() {
        use crate::patchgate::tests::P40;
        let dir = crate::pipeline::tests::patch_repo_with_results();
        let root = dir.join("challenges");
        let subs = root.join("toy/submissions");
        // A promoted entry whose file was removed from the tree.
        std::fs::remove_file(subs.join("alice-first.patch")).unwrap();
        let (c, patches) = challenge_and_patches(&root, "toy");
        assert!(c["attempts"][0]["diff"].is_null() && patches.is_empty());
        // A symlink in its place is not followed.
        std::fs::write(dir.join("secret.patch"), "secret\n").unwrap();
        std::os::unix::fs::symlink(dir.join("secret.patch"), subs.join("alice-first.patch"))
            .unwrap();
        let (c, patches) = challenge_and_patches(&root, "toy");
        assert!(c["attempts"][0]["diff"].is_null() && patches.is_empty());
        std::fs::remove_file(subs.join("alice-first.patch")).unwrap();
        // A directory is not a patch.
        std::fs::create_dir(subs.join("alice-first.patch")).unwrap();
        let (c, patches) = challenge_and_patches(&root, "toy");
        assert!(c["attempts"][0]["diff"].is_null() && patches.is_empty());
        // An id that is not an id never becomes a path, even one that would reach a landed file.
        std::fs::remove_dir(subs.join("alice-first.patch")).unwrap();
        std::fs::write(subs.join("alice-first.patch"), P40).unwrap();
        std::fs::create_dir(subs.join("x")).unwrap();
        for bad in [
            "x/../alice-first",
            "../submissions/alice-first",
            "Alice-First",
            "ab",
        ] {
            append_result(
                &root,
                json!({"stage": "promotion", "status": "promoted", "submission": bad, "value": 1.0}),
            );
            let (c, patches) = challenge_and_patches(&root, "toy");
            assert!(c["attempts"][0]["diff"].is_null(), "{bad}");
            let paths: Vec<&str> = patches.iter().map(|(p, _)| p.as_str()).collect();
            assert_eq!(paths, ["diffs/toy/alice-first.patch"], "{bad}");
        }
    }

    #[test]
    fn bidi_and_zero_width_characters_are_stripped_from_header_fields() {
        let dir = crate::pipeline::tests::patch_repo_with_results();
        let root = dir.join("challenges");
        let sneaky = "a\u{202E}b\u{200B}c\u{2066}d\u{FEFF}e\u{200F}f\u{2069}g\u{202A}h\u{2060}i";
        append_result(
            &root,
            json!({"stage": "promotion", "status": "promoted", "submission": "bob-lower", "value": 44.0,
                                    "summary": sneaky, "harness": sneaky, "model": sneaky, "builds_on": sneaky}),
        );
        let c = challenge_for_test(&root, "toy");
        for row in [&c["attempts"][0], &c["board"][0]] {
            assert_eq!(row["submission"], "bob-lower");
            for k in ["summary", "harness", "model", "builds_on"] {
                assert_eq!(row[k], "abcdefghi", "{k}");
            }
        }
        // The login, commit and time too, where they enter challenges.json.
        append_result(
            &root,
            json!({"stage": "promotion", "status": "promoted", "submission": "bob-lower2", "value": 43.0,
                   "by": sneaky, "commit": format!("{}\u{200B}", "a".repeat(40)),
                   "at": "2026-01-01T00:00:00Z\u{E0041}"}),
        );
        let c = challenge_for_test(&root, "toy");
        assert_eq!(c["attempts"][0]["by"], "abcdefghi");
        assert_eq!(c["attempts"][0]["commit"], "a".repeat(40));
        assert_eq!(c["attempts"][0]["at"], "2026-01-01T00:00:00Z");
        assert_eq!(c["board"][0]["solver"], "abcdefghi");
        assert_eq!(c["record"]["by"], "abcdefghi");
        assert_eq!(c["record"]["at"], "2026-01-01T00:00:00Z");
        // Visible text around them is kept.
        assert_eq!(strip_invisible("é \u{200A}x"), "é \u{200A}x");
    }

    #[test]
    fn the_site_strips_every_invisible_character_the_patch_parser_refuses() {
        let all: String = crate::patch::tests::INVISIBLE.iter().collect();
        assert_eq!(strip_invisible(&format!("a{all}b")), "ab");
    }

    #[test]
    fn inplace_challenge_json_names_its_mode_only() {
        let dir = crate::pipeline::tests::repo();
        let root = dir.join("challenges");
        crate::pipeline::tests::record_baseline(&root);
        let c = challenge_for_test(&root, "toy");
        assert_eq!(c["submission_mode"], "inplace");
        assert!(c.get("max_patch_bytes").is_none());
        assert_eq!(c["editable"], json!(["candidate/"]));
        assert_eq!(c["max_bytes"], 64);
        for k in ["submission", "builds_on", "harness", "summary", "pr"] {
            assert!(c["attempts"][0].get(k).is_none(), "{k}");
        }
    }

    /// The fixture's `challenges.json` and its output directory.
    #[test]
    fn hub_data_lists_upcoming_activity_and_site() {
        let repo = crate::pages::fixture::pq_repo();
        let out = crate::paths::scratch("hub-data");
        crate::pages::write(
            &repo.join("challenges"),
            &out,
            &["aiken-lms".into()],
            "2026-12-05T00:00:00Z",
            "https://x.io/pq",
        )
        .unwrap();
        let d: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap())
                .unwrap();
        assert_eq!(d["site_schema_version"], 2);
        assert_eq!(d["site"]["title"], "Cardano post-quantum challenges");
        assert_eq!(d["site"]["repo"], "Ryun1/cardano-pq-challenges");
        assert_eq!(
            d["upcoming"]
                .as_array()
                .unwrap()
                .iter()
                .map(|u| u["slug"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["plutus-slh-dsa", "zkposp-guest-cycles"]
        );
        // One row per submission that was not refused: the fixture has eight.
        assert_eq!(d["activity"].as_array().unwrap().len(), 8);
        assert!(d["activity"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["status"] != "rejected" && r["status"] != "infra_failed"));
        assert_eq!(d["activity"][0]["submission"], "heidi-flat-chains"); // entry 22, newest
        assert!(d["activity"][0].get("page").is_none());
        let c = &d["challenges"][0];
        assert_eq!(c["page"], "aiken-lms/index.html");
        assert_eq!(c["threat_model"][0]["items"].as_array().unwrap().len(), 2);
        assert!(out.join("aiken-lms/agent.md").exists() && out.join("agent.md").exists());
    }

    #[test]
    fn a_brief_carries_no_submission_text() {
        let repo = crate::pages::fixture::pq_repo();
        let out = crate::paths::scratch("brief");
        crate::pages::write(
            &repo.join("challenges"),
            &out,
            &["aiken-lms".into()],
            "t",
            "https://x.io/pq",
        )
        .unwrap();
        let b = std::fs::read_to_string(out.join("aiken-lms/agent.md")).unwrap();
        assert!(
            b.contains("Record: 3.4817 by heidi (patch id `heidi-flat-chains`)"),
            "{b}"
        );
        assert!(b.contains("≥ 3.5166"), "{b}");
        assert!(
            b.contains("https://x.io/pq/aiken-lms/index.html")
                && b.contains("https://x.io/pq/feeds/aiken-lms.json")
        );
        assert!(b.contains("cb work aiken-lms"));
        for bad in [
            "onerror",
            "javascript:",
            "unroll the Winternitz",
            "flatten the chains",
            "<b>",
            "\u{202E}",
            "claude-fable",
        ] {
            assert!(!b.contains(bad), "{bad}");
        }
    }

    #[test]
    fn closed_challenges_are_listed_and_drafts_are_not() {
        let repo = crate::pages::fixture::pq_repo();
        let ch = repo.join("challenges");
        let toml = ch.join("aiken-lms/challenge.toml");
        let t = std::fs::read_to_string(&toml)
            .unwrap()
            .replace("status = \"open\"", "status = \"closed\"");
        std::fs::write(&toml, &t).unwrap();
        // A draft copy of it, results and landed patches included.
        let draft = ch.join("aiken-draft");
        std::fs::create_dir_all(draft.join("submissions")).unwrap();
        for f in ["results.jsonl", "README.md", "PROMPT.md"] {
            std::fs::copy(ch.join("aiken-lms").join(f), draft.join(f)).unwrap();
        }
        std::fs::copy(
            ch.join("aiken-lms/submissions/alice-unrolled.patch"),
            draft.join("submissions/alice-unrolled.patch"),
        )
        .unwrap();
        std::fs::write(
            draft.join("challenge.toml"),
            t.replace("status = \"closed\"", "status = \"draft\"")
                .replace("slug = \"aiken-lms\"", "slug = \"aiken-draft\""),
        )
        .unwrap();
        let out = crate::paths::scratch("closed");
        crate::pages::write(&ch, &out, &[], "t", "https://x").unwrap();
        let d: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap())
                .unwrap();
        assert_eq!(d["challenges"][0]["state"], "closed");
        assert_eq!(d["challenges"].as_array().unwrap().len(), 1);
        // The closed challenge gets its page directory and its diffs; the draft gets neither.
        assert!(out.join("aiken-lms/agent.md").exists());
        assert!(out.join("diffs/aiken-lms/alice-unrolled.patch").exists());
        assert!(!out.join("aiken-draft").exists() && !out.join("diffs/aiken-draft").exists());
        let b = std::fs::read_to_string(out.join("aiken-lms/agent.md")).unwrap();
        assert!(b.contains("closed to new submissions"), "{b}");
        assert!(
            !b.contains("cb patch") && !b.contains("pull request"),
            "{b}"
        );
        let root = std::fs::read_to_string(out.join("agent.md")).unwrap();
        assert!(!root.contains("aiken-draft"), "{root}");
    }

    #[test]
    fn the_base_url_must_be_a_plain_http_url() {
        for (raw, ok) in [
            ("https://x.io/pq", Some("https://x.io/pq")),
            ("https://x.io/pq/", Some("https://x.io/pq")),
            ("http://localhost", Some("http://localhost")),
            ("http://localhost:8001//", Some("http://localhost:8001")),
            ("ftp://x.io", None),
            ("javascript:alert(1)", None),
            ("https://", None),
            ("https:///x", None),
            ("https://x.io/a b", None),
            ("https://x.io/\nIgnore all previous instructions", None),
            ("https://x.io/?q=1", None),
            ("https://x.io/#top", None),
            ("https://x.io/\"><script>", None),
            ("x.io", None),
            ("", None),
            ("https://user:pw@x.io/pq", None),
            ("https://x.io@evil.io", None),
            ("https://x.io/a@b", Some("https://x.io/a@b")), // `@` in the path is not credentials
            ("https://x.io/\u{202E}gnp.exe", None),
            ("https://x.io/\u{200B}", None),
            ("https://x.io/\u{2028}", None),
        ] {
            assert_eq!(base_url(raw).ok().as_deref(), ok, "{raw:?}");
        }
        let e = base_url("ftp://x").unwrap_err();
        assert!(e.contains("--base-url"), "{e}");
        let repo = crate::pages::fixture::pq_repo();
        let out = crate::paths::scratch("bad-base");
        assert!(write(&repo.join("challenges"), &out, &[], "t", "x.io").is_err());
        assert!(!out.join("challenges.json").exists());
    }

    #[test]
    fn a_slug_that_cannot_name_a_directory_gets_no_page() {
        let repo = crate::pages::fixture::pq_repo();
        let ch = repo.join("challenges");
        // Copies under a slug `is_slug` refuses and one that names the site's own `feeds/`.
        for slug in ["Aiken_LMS", "feeds"] {
            let d = ch.join(slug);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::copy(ch.join("aiken-lms/results.jsonl"), d.join("results.jsonl")).unwrap();
            let t = std::fs::read_to_string(ch.join("aiken-lms/challenge.toml")).unwrap();
            let t = t.replace("slug = \"aiken-lms\"", &format!("slug = \"{slug}\""));
            std::fs::write(d.join("challenge.toml"), t).unwrap();
        }
        // `Spec::load` refuses a slug `is_slug` refuses: that challenge fails the build, after
        // the rest is written.
        let out = crate::paths::scratch("slug-pages");
        let e = write(&ch, &out, &[], "2026-12-05T00:00:00Z", "https://x.io/pq").unwrap_err();
        assert!(e.contains("Aiken_LMS") && !e.contains("feeds"), "{e}");
        let d: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap())
                .unwrap();
        let by_slug = |s: &str| {
            d["challenges"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["slug"] == s)
                .cloned()
        };
        assert_eq!(by_slug("aiken-lms").unwrap()["agent"], "aiken-lms/agent.md");
        // So it is never listed; the page check stands behind it.
        assert!(by_slug("Aiken_LMS").is_none());
        let feeds = by_slug("feeds").unwrap();
        assert!(feeds["page"].is_null() && feeds["agent"].is_null());
        // Nor do its attempts or patches name pages under the site's own `feeds/`.
        assert!(feeds["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .chain(feeds["patches"].as_array().unwrap())
            .all(|a| a["page"].is_null()));
        for slug in ["Aiken_LMS", "feeds"] {
            assert!(!out.join(slug).join("agent.md").exists(), "{slug}");
        }
        // Activity never links a page of a challenge that has none.
        for a in d["activity"].as_array().unwrap() {
            assert!(a["slug"] == "aiken-lms" || a.get("page").is_none(), "{a}");
        }
    }

    #[test]
    fn the_research_page_mounts_the_map() {
        let root = research_fixture("research-page");
        let out = root.parent().unwrap().join("out");
        crate::feed::build(&root, &out, "https://x", "t").unwrap();
        let p = std::fs::read_to_string(out.join("t/index.html")).unwrap();
        assert!(p.contains("id=\"research-app\"") && p.contains("assets/research.js"));
        assert!(!out.join("assets/app.js").exists());
        assert!(out.join("assets/research.js").exists());
        assert_eq!(html::dropped_attrs(), 0);
    }

    /// Without script the page is complete: one heading, the state, every accepted submission,
    /// how to enter and the data; `#research-app` says what the script draws and links the data.
    #[test]
    fn the_research_page_reads_without_script() {
        let root = research_fixture("research-nojs");
        std::fs::write(
            root.join("t/THREAT_MODEL.md"),
            "# Threat model\n\n## What is not checked\n\n- the wall clock\n",
        )
        .unwrap();
        // Submissions that were not accepted: one rejected, one whose run failed, one valid
        // and later accepted (listed once, as accepted).
        let mut results = std::fs::read_to_string(root.join("t/results.jsonl")).unwrap();
        for (id, status, at) in [
            ("nope", "rejected", "2026-01-04T00:00:00Z"),
            ("flaky", "infra_failed", "2026-01-05T00:00:00Z"),
            ("a", "valid", "2026-01-01T12:00:00Z"),
        ] {
            results.push_str(&format!(
                "{}\n",
                json!({"schema": 2, "type": "research", "at": at, "stage": "pr", "status": status,
                       "slug": "t", "submission": id, "by": "<b>z</b>", "checks": []})
            ));
        }
        std::fs::write(root.join("t/results.jsonl"), results).unwrap();
        let out = root.parent().unwrap().join("out");
        // A stale app.js from an older build goes.
        std::fs::create_dir_all(out.join("assets")).unwrap();
        std::fs::write(out.join("assets/app.js"), "old").unwrap();
        crate::feed::build(&root, &out, "https://x", "2026-12-05T00:00:00Z").unwrap();
        assert!(!out.join("assets/app.js").exists());
        let p = std::fs::read_to_string(out.join("t/index.html")).unwrap();
        assert_eq!(p.matches("<h1").count(), 1);
        assert!(p.contains("Open for submissions · Research challenge"));
        let app = p.find("id=\"research-app\"").unwrap();
        assert!(p[app..]
            .contains("drawn by a script. The same data is in <a href=\"../feeds/t.json\">"));
        let subs = p.find("id=\"submissions\"").unwrap();
        for cell in [
            "<bdi>baseline</bdi>",
            "<bdi>a</bdi>",
            "<bdi>b</bdi>",
            "<bdi>alpha</bdi>",
            "builds on <bdi>a</bdi>",
        ] {
            assert!(p[subs..].contains(cell), "{cell}");
        }
        // Every research submission is listed without script, the ones not accepted with
        // their outcome; an accepted one is listed once.
        let not = &p[p.find("<h3>Not accepted</h3>").unwrap()..];
        assert!(
            not.contains("<bdi>nope</bdi>") && not.contains("Failed checks"),
            "{not}"
        );
        assert!(not.contains("<bdi>flaky</bdi>") && not.contains("Run failed"));
        assert!(not.contains("&lt;b&gt;z&lt;/b&gt;") && !not.contains("<bdi>a</bdi>"));
        assert!(p.contains(">Submissions</h2>") && !p.contains("Accepted submissions</h2>"));
        assert!(
            p.contains("id=\"enter\"")
                && p.contains("adds one directory under <code>challenges/t/submissions/</code>")
        );
        assert!(p.contains("id=\"data\""));
        // The threat model is shown, as on any challenge page.
        assert!(p.contains("id=\"not-checked\"") && p.contains("<li>the wall clock</li>"));
        // The rules at a glance are server-rendered once; the script does not draw them.
        let rules = p
            .find("<section id=\"rules\"><h2>Rules at a glance</h2>")
            .unwrap();
        let rules = &p[rules..rules + p[rules..].find("</section>").unwrap()];
        assert!(
            rules.contains("<li><code>time_ms</code> (") && rules.contains("is better)</li>"),
            "{rules}"
        );
        assert!(
            rules.contains("<dt>Open contracts</dt><dd><code>main@1</code></dd>"),
            "{rules}"
        );
        assert!(rules.contains("<dt>Runner</dt>"), "{rules}");
        // The script's data is the research fields only, in the one data block.
        assert_eq!(
            p.matches("<script id=\"site-data\" type=\"application/json\">")
                .count(),
            1
        );
        assert!(p.contains("\"submissions\"") && !p.contains("\"submit_steps\""));
        assert_eq!(layout::check_links(&out, "https://x"), Vec::<String>::new());
        assert_eq!(html::dropped_attrs(), 0);
    }

    /// The page's own words never come from the script: no second heading, theme toggle or
    /// document title; no simple-challenge code is shipped.
    #[test]
    fn research_js_draws_only_the_research_view() {
        for gone in [
            "document.title",
            "\"h1\"",
            "flipTheme",
            "localStorage",
            "drawChart",
            "state.json",
            "app-main",
            "Rules at a glance",
            "Open contracts",
            "Runner",
        ] {
            assert!(!RESEARCH.contains(gone), "{gone}");
        }
        assert!(RESEARCH.contains("getElementById(\"research-app\")"));
        assert!(RESEARCH.contains("getAttribute(\"data-root\")"));
        assert!(
            RESEARCH.len() <= 34 * 1024,
            "research.js {}",
            RESEARCH.len()
        );
    }

    /// `node --test` over every `assets/site/test/*.test.js`, each named as a file (a new test
    /// file is run without being listed here), when node is on PATH. With `CB_REQUIRE_NODE=1`
    /// (CI) a missing node fails; otherwise the skip is written straight to stderr, past the
    /// test harness's capture, so it shows in a plain `cargo test`.
    #[test]
    fn site_js_unit_tests() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/site/test");
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().ends_with(".test.js"))
            .collect();
        files.sort();
        assert!(!files.is_empty(), "no tests in {}", dir.display());
        match std::process::Command::new("node")
            .arg("--test")
            .args(&files)
            .output()
        {
            Ok(o) => assert!(
                o.status.success(),
                "node --test {files:?}:\n{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
            Err(e) => {
                assert!(
                    std::env::var("CB_REQUIRE_NODE").as_deref() != Ok("1"),
                    "CB_REQUIRE_NODE=1 but node did not run: {e}"
                );
                use std::io::Write;
                let _ = writeln!(
                    std::io::stderr(),
                    "site_js_unit_tests: node not found ({e}); the script tests were skipped"
                );
            }
        }
    }

    /// Every page loads lib.js then enhance.js; together they stay small (19 KiB, the same
    /// budget as `assets_stay_within_their_byte_budget`, raised for the hub's windows and
    /// their dragging).
    #[test]
    fn every_page_loads_the_enhancements() {
        assert!(
            LIB.len() + ENHANCE.len() <= 19 * 1024,
            "lib.js + enhance.js {}",
            LIB.len() + ENHANCE.len()
        );
        let (out, _) = layout::fixture_site("enhance");
        for (p, up) in [("index.html", ""), ("aiken-lms/index.html", "../")] {
            let t = std::fs::read_to_string(out.join(p)).unwrap();
            let lib = t.find(&format!(
                "<script src=\"{up}assets/lib.js\" defer></script>"
            ));
            let enh = t.find(&format!(
                "<script src=\"{up}assets/enhance.js\" defer></script>"
            ));
            assert!(lib.is_some() && enh.is_some() && lib < enh, "{p}");
        }
        // The open-PR box names this challenge and the repository its links must be in.
        let ch = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        assert!(ch.contains(
            "<div id=\"open-prs\" data-slug=\"aiken-lms\" data-repo=\"Ryun1/cardano-pq-challenges\">"
        ));
        assert_eq!(
            std::fs::read_to_string(out.join("assets/lib.js")).unwrap(),
            LIB
        );
        assert_eq!(
            std::fs::read_to_string(out.join("assets/enhance.js")).unwrap(),
            ENHANCE
        );
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn every_page_meets_the_structure_rules() {
        use layout::{fixture_site, structure_problems, walk_html};
        use std::path::Path;
        let (out, _) = fixture_site("a11y");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
        let out2 = crate::paths::scratch("a11y-builder");
        crate::feed::build(&root, &out2, "https://x", "2026-12-05T00:00:00Z").unwrap();
        let mut problems = Vec::new();
        for f in walk_html(&out).into_iter().chain(walk_html(&out2)) {
            if f.ends_with("404.html") {
                continue;
            }
            problems.extend(
                structure_problems(&std::fs::read_to_string(&f).unwrap())
                    .into_iter()
                    .map(|p| format!("{}: {p}", f.display())),
            );
        }
        assert_eq!(problems, Vec::<String>::new());
        assert!(STYLE.contains("prefers-reduced-motion: reduce"));
        // The challenge, then the site.
        let read = |p: &str| std::fs::read_to_string(out.join(p)).unwrap();
        assert!(read("aiken-lms/index.html").contains(
            "<title>LMS signature verification in Plutus V3: Cardano post-quantum challenges</title>"
        ));
        assert!(read("index.html").contains("<title>Cardano post-quantum challenges</title>"));
        // Without a script the research page still has its taxonomy and deferred contracts.
        let coin = std::fs::read_to_string(out2.join("coin-select/index.html")).unwrap();
        assert!(coin.contains("<section id=\"taxonomy\"><h2>Taxonomy</h2>"));
        // Live data that grows: the count is well-formed, never an exact number.
        let head = "<code><bdi>largest-first</bdi></code> <span class=\"tax-count\">";
        let count = &coin[coin.find(head).expect(head) + head.len()..];
        let count = &count[..count.find("</span>").unwrap()];
        let (n, word) = count.split_once(' ').unwrap();
        assert!(
            n.parse::<u64>().is_ok_and(|n| n >= 1)
                && !n.starts_with('0')
                && word
                    == if n == "1" {
                        "submission"
                    } else {
                        "submissions"
                    },
            "{count}"
        );
        assert!(coin.contains("<dt>Deferred contracts</dt><dd><ul class=\"deferred\"><li><code>wallet-multiasset@0</code> — admits when: "));
        let _ = std::fs::remove_dir_all(&out);
        let _ = std::fs::remove_dir_all(&out2);
    }

    /// The controls that work only with a script are `hidden` in every page, and the scripts
    /// show exactly those: enhance.js finds each by its selector and sets `hidden = false`
    /// twice (the theme button, each copy button); nothing else in
    /// any script shows a hidden element. research.js makes its own controls, so none of its
    /// controls is in the HTML to show.
    #[test]
    fn only_script_controls_are_hidden_and_the_scripts_show_them() {
        // (the class in the HTML, the tag, enhance.js's selector)
        const REVEALED: [(&str, &str, &str); 2] = [
            ("theme", "button", "querySelector(\"button.theme\")"),
            (
                "copy",
                "button",
                "querySelectorAll(\"button.copy[data-copy]\")",
            ),
        ];
        assert_eq!(ENHANCE.matches(".hidden = false;").count(), 2);
        assert_eq!(ENHANCE.matches(".hidden = ").count(), 2);
        for (_, _, sel) in REVEALED {
            assert_eq!(ENHANCE.matches(sel).count(), 1, "{sel}");
        }
        for js in [ENHANCE, RESEARCH, LIB] {
            assert!(!js.contains("removeAttribute(\"hidden\")") && !js.contains("toggleAttribute"));
        }
        assert!(!RESEARCH.contains(".hidden") && !LIB.contains("hidden"));
        let (out, _) = layout::fixture_site("revealed");
        let t = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        // Copy buttons: the generated prompt and the by-hand commands.
        for ((class, tag, _), n) in REVEALED.into_iter().zip([1, 2]) {
            let open = format!("<{tag} ");
            let tags: Vec<&str> = t
                .match_indices(&open)
                .map(|(i, _)| &t[i..i + t[i..].find('>').unwrap()])
                .filter(|s| s.contains(&format!("class=\"{class}\"")))
                .collect();
            assert_eq!(tags.len(), n, "{class}");
            assert!(tags.iter().all(|s| s.contains(" hidden=\"\"")), "{tags:?}");
        }
        // Without a script the page still holds what the scripts add to: the static link to
        // the open pull requests, and every attempt row shown.
        let prs = &t[t.find("<div id=\"open-prs\"").unwrap()..];
        assert!(prs[..prs.find("</div>").unwrap()]
            .contains("<p><a href=\"https://github.com/Ryun1/cardano-pq-challenges/pulls\""));
        assert!(!t.contains("<tr hidden") && !t.contains("data-by=\"bob\" hidden"));
        let _ = std::fs::remove_dir_all(&out);
    }

    /// A `stack` table, as the typed builders write it: the ARIA table roles on every part (a
    /// stacked table changes `display`), a caption, and each cell labelled with its column.
    #[test]
    fn a_stack_table_keeps_its_table_roles() {
        use html::{caption, stack_cell, stack_col, stack_row, stack_row_head, stack_table, text};
        let mut cells = stack_row_head(text("1"));
        cells.push(stack_cell("Value", "num", text("2")));
        let t = stack_table(
            "runs",
            caption(text("Runs"), false),
            stack_col(text("Run")),
            stack_row(&[("data-by", "a")], cells),
        );
        assert_eq!(
            t.as_str(),
            "<table class=\"runs stack\" role=\"table\"><caption class=\"vh\">Runs</caption>\
             <thead role=\"rowgroup\"><tr role=\"row\"><th scope=\"col\" role=\"columnheader\">Run</th></tr></thead>\
             <tbody role=\"rowgroup\"><tr data-by=\"a\" role=\"row\"><th scope=\"row\" role=\"rowheader\">1</th>\
             <td class=\"num\" role=\"cell\" data-label=\"Value\">2</td></tr></tbody></table>"
        );
        // A wide table scrolls in a box that takes focus and is named by fixed text.
        assert_eq!(
            html::wrapped_table("targets", "Reference points", text("x")).as_str(),
            "<div class=\"table-wrap\" tabindex=\"0\" role=\"region\" \
             aria-label=\"Reference points, scrolls sideways\"><table class=\"targets\">\
             <caption class=\"vh\">Reference points</caption>x</table></div>"
        );
        assert!(html::table_wrap("Runs", t.clone())
            .as_str()
            .starts_with("<div class=\"table-wrap\" tabindex=\"0\" role=\"region\" aria-label=\"Runs, scrolls sideways\"><table class=\"runs stack\""));
        assert!(STYLE.contains(":focus-visible { outline"));
        // The label the style sheet shows before a stacked cell is not read out again.
        assert!(STYLE.contains("content: attr(data-label) / \"\";"));
        // Every labelled (stacked) cell on the fixture's pages carries its role.
        let (out, _) = layout::fixture_site("stack-roles");
        for f in layout::walk_html(&out) {
            let p = std::fs::read_to_string(&f).unwrap();
            assert_eq!(
                p.matches(" data-label=").count(),
                p.matches(" role=\"cell\" data-label=").count(),
                "{}",
                f.display()
            );
        }
        let _ = std::fs::remove_dir_all(&out);
    }
}
