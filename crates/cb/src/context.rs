//! `challenges/<slug>/context.toml` (#101): why the problem matters, for the
//! public site. Optional, maintainer-owned (no submission PR can touch it:
//! the gate allows only editable paths or one new submission dir).
//!
//! The site is public although the repo is private, so everything here is
//! written to be published. Every number in `value_levers` and `calls` names
//! its source, or is an estimate that names its method.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE: &str = "context.toml";

const MAX_LINE: usize = 200; // one_line, labels, quantities
const MAX_TEXT: usize = 1500; // paragraphs
const MAX_ITEMS: usize = 12; // each list

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Context {
    /// The problem in one sentence.
    pub one_line: String,
    /// Why anyone should care.
    pub stakes: String,
    /// Why these inputs, and what the results do not say.
    #[serde(default)]
    pub why_this_instance: String,
    /// What the score leaves out.
    #[serde(default)]
    pub cautions: Vec<String>,
    /// Citations: URLs or references.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Steps of the system around the challenge; exactly one is this one.
    #[serde(default)]
    pub flow: Vec<Step>,
    /// How often the step this challenge covers runs.
    #[serde(default)]
    pub calls: Option<Calls>,
    /// Quantified effects of an improvement.
    #[serde(default)]
    pub value_levers: Vec<Lever>,
    /// Names for the challenge's extra measured values, for the site.
    #[serde(default)]
    pub metrics: Vec<MetricLabel>,

    // Published display fields. Each is optional, and a bad one is dropped with a warning
    // (`display_warnings`) rather than failing the file: the page falls back without it.
    /// Short name for menus and tables, e.g. "LMS".
    #[serde(default)]
    pub name: String,
    /// Display title.
    #[serde(default)]
    pub title: String,
    /// The page's headline; falls back to `one_line`.
    #[serde(default)]
    pub headline: String,
    /// Mono eyebrow, e.g. "RFC 8554 · SHA-256 · H10 · W4".
    #[serde(default)]
    pub params: String,
    /// The problem in plain language: 1 to 4 paragraphs.
    #[serde(default)]
    pub plain: Vec<String>,
    /// A text diagram: printable ASCII, `·`, `×`, arrows, box drawing, blocks and geometric
    /// shapes.
    #[serde(default)]
    pub diagram: String,
    #[serde(default)]
    pub diagram_title: String,
    #[serde(default)]
    pub diagram_caption: String,
    /// The rules, briefly.
    #[serde(default)]
    pub rules: Vec<String>,
    /// Further reading for the page's "About" section: the standard, the CIP, the reference
    /// implementation.
    #[serde(default)]
    pub links: Vec<Link>,
    /// Replaces the generated agent prompt.
    #[serde(default)]
    pub agent_prompt: String,
    /// Turns the score into a cost per check.
    #[serde(default)]
    pub cost: Option<Cost>,
    /// Bars in "Room left in a transaction".
    #[serde(default)]
    pub budget: Vec<Budget>,
    #[serde(default)]
    pub scoring: Option<ScoringText>,
    /// The test groups.
    #[serde(default)]
    pub checks: Vec<Check>,
    /// "Is the judge the real node?"
    #[serde(default)]
    pub judge_note: String,

    /// What `parse` dropped, one line per field. Never read from the file nor published.
    #[serde(skip)]
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    /// The baseline's cost per `per`, in `unit`, as the README states it. Finite, > 0.
    pub baseline: f64,
    /// e.g. "lovelace"
    pub unit: String,
    /// e.g. "signature check"
    pub per: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    /// What it is, e.g. "CPS-0027: Approaches to post-quantum signatures".
    pub label: String,
    /// An https URL (`pages::config::is_external`).
    pub url: String,
    /// One line on why it matters.
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    /// A metric key, `[a-z][a-z0-9_]{0,39}`.
    pub key: String,
    pub label: String,
    /// The transaction's limit, in the metric's unit. Finite, > 0.
    pub limit: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoringText {
    pub formula: String,
    #[serde(default)]
    pub explain: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub group: String,
    pub cases: u32,
    #[serde(default)]
    pub catches: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub label: String,
    #[serde(default)]
    pub detail: String,
    /// This is the step the challenge covers.
    #[serde(default)]
    pub this_challenge: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calls {
    /// e.g. "every transaction, twice"
    pub value: String,
    /// How the figure is arrived at.
    #[serde(default)]
    pub basis: String,
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lever {
    /// The effect, in a sentence.
    pub statement: String,
    /// The short form, e.g. "−10% decode → −2% block validation".
    pub quantity: String,
    /// Where the numbers come from: a citation, or the method if an estimate.
    pub source: String,
    #[serde(default)]
    pub is_estimate: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetricLabel {
    /// The key in a run's `metrics`, `[a-z][a-z0-9_]{0,39}`.
    pub key: String,
    /// What it measures, e.g. "Script size".
    pub label: String,
    /// e.g. "bytes"; empty when unitless.
    #[serde(default)]
    pub unit: String,
    /// "higher", "lower", or empty when neither is better.
    #[serde(default)]
    pub better: String,
    #[serde(default)]
    pub note: String,
}

const MAX_UNIT: usize = 40;

/// `[a-z][a-z0-9_]{0,39}`
fn is_metric_key(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=40).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

const MAX_SHORT: usize = 60; // name, params, diagram_title, budget labels
const MAX_TITLE: usize = 120; // title, headline
const MAX_PLAIN: usize = 4;
const MAX_PARAGRAPH: usize = 600; // each `plain` item
const MAX_RULES: usize = 6;
const MAX_RULE: usize = 200;
const DIAGRAM: (usize, usize) = (12, 48); // lines, columns
const MAX_PROMPT: usize = 2000;
const MAX_TABLE: usize = 8; // `budget`, `checks`

/// A display string's problem, if any: an `is_invisible` character (but `\n` when
/// `multiline`), blank when `required`, or more than `max` characters.
pub(crate) fn display_text(v: &str, max: usize, multiline: bool, required: bool) -> Option<String> {
    if let Some(c) = v
        .chars()
        .find(|&c| crate::patch::is_invisible(c) && !(multiline && c == '\n'))
    {
        return Some(format!("U+{:04X} is a control or bidi character", c as u32));
    }
    if required && v.trim().is_empty() {
        return Some("must not be empty".into());
    }
    let n = v.chars().count();
    (n > max).then(|| format!("at most {max} characters"))
}

/// Whether `c` may be drawn in text art: printable ASCII, `·` (U+00B7), `×` (U+00D7), arrows
/// (U+2190–U+21FF), box drawing (U+2500–U+257F), blocks (U+2580–U+259F) or geometric shapes
/// (U+25A0–U+25FF). None of these is a control or bidi character.
fn art_char(c: char) -> bool {
    matches!(c,
        ' '..='~'
        | '\u{00B7}'
        | '\u{00D7}'
        | '\u{2190}'..='\u{21FF}'
        | '\u{2500}'..='\u{25FF}')
}

/// Text art's problem, if any: blank, more than `lines` lines or `cols` columns, or a
/// character other than `\n` and those `art_char` allows.
pub(crate) fn art(v: &str, lines: usize, cols: usize) -> Option<String> {
    if v.trim().is_empty() {
        return Some("must not be empty".into());
    }
    if let Some(c) = v.chars().find(|&c| !(c == '\n' || art_char(c))) {
        return Some(format!(
            "U+{:04X} is not printable ASCII, ·, ×, an arrow, box drawing, a block or a geometric shape",
            c as u32
        ));
    }
    if v.lines().count() > lines {
        return Some(format!("at most {lines} lines"));
    }
    if v.lines().any(|l| l.chars().count() > cols) {
        return Some(format!("at most {cols} columns"));
    }
    None
}

/// A list's problem, as `field[i]: …` for an item: more than `most` items, or an item blank
/// or longer than `max`. An empty list is the field left out, not a problem.
fn list(field: &str, v: &[String], most: usize, max: usize) -> Option<String> {
    if v.len() > most {
        return Some(format!("{field}: at most {most} items"));
    }
    v.iter()
        .enumerate()
        .find_map(|(i, s)| display_text(s, max, false, true).map(|e| format!("{field}[{i}]: {e}")))
}

fn positive(field: &str, v: f64) -> Option<String> {
    (!(v.is_finite() && v > 0.0)).then(|| format!("{field}: a finite number above 0"))
}

fn cost_problem(c: &Cost) -> Option<String> {
    positive("cost.baseline", c.baseline)
        .or_else(|| display_text(&c.unit, MAX_UNIT, false, true).map(|e| format!("cost.unit: {e}")))
        .or_else(|| display_text(&c.per, MAX_SHORT, false, true).map(|e| format!("cost.per: {e}")))
}

fn links_problem(v: &[Link]) -> Option<String> {
    if v.len() > MAX_TABLE {
        return Some(format!("links: at most {MAX_TABLE} entries"));
    }
    v.iter().enumerate().find_map(|(i, l)| {
        display_text(&l.label, MAX_LINE, false, true)
            .map(|e| format!("links[{i}].label: {e}"))
            .or_else(|| {
                (!crate::pages::config::is_external(&l.url)).then(|| {
                    format!("links[{i}].url: an https URL of at most 300 plain characters")
                })
            })
            .or_else(|| {
                display_text(&l.note, MAX_LINE, false, false)
                    .map(|e| format!("links[{i}].note: {e}"))
            })
    })
}

fn budget_problem(v: &[Budget]) -> Option<String> {
    if v.len() > MAX_TABLE {
        return Some(format!("budget: at most {MAX_TABLE} entries"));
    }
    v.iter().enumerate().find_map(|(i, b)| {
        let f = |k: &str| format!("budget[{i}].{k}");
        if !is_metric_key(&b.key) {
            Some(format!("{}: [a-z][a-z0-9_]{{0,39}}", f("key")))
        } else if v[..i].iter().any(|o| o.key == b.key) {
            Some(format!("{}: duplicate key {}", f("key"), b.key))
        } else {
            display_text(&b.label, MAX_SHORT, false, true)
                .map(|e| format!("{}: {e}", f("label")))
                .or_else(|| positive(&f("limit"), b.limit))
        }
    })
}

fn scoring_problem(s: &ScoringText) -> Option<String> {
    display_text(&s.formula, MAX_LINE, false, true)
        .map(|e| format!("scoring.formula: {e}"))
        .or_else(|| list("scoring.explain", &s.explain, MAX_ITEMS, MAX_TEXT))
}

fn checks_problem(v: &[Check]) -> Option<String> {
    if v.len() > MAX_TABLE {
        return Some(format!("checks: at most {MAX_TABLE} entries"));
    }
    v.iter().enumerate().find_map(|(i, c)| {
        display_text(&c.group, MAX_LINE, false, true)
            .map(|e| format!("checks[{i}].group: {e}"))
            .or_else(|| {
                display_text(&c.catches, MAX_LINE, false, false)
                    .map(|e| format!("checks[{i}].catches: {e}"))
            })
    })
}

fn text(p: &mut Vec<String>, field: &str, v: &str, max: usize, required: bool) {
    if required && v.trim().is_empty() {
        p.push(format!("{field}: must not be empty"));
    }
    if v.chars().count() > max {
        p.push(format!("{field}: at most {max} characters"));
    }
}

fn items<T>(p: &mut Vec<String>, field: &str, v: &[T]) {
    if v.len() > MAX_ITEMS {
        p.push(format!("{field}: at most {MAX_ITEMS} items"));
    }
}

impl Context {
    /// `Ok(None)` when the file has no keys (a scaffold stub, all comments).
    pub fn parse(src: &str) -> Result<Option<Self>, String> {
        let table: toml::Table = toml::from_str(src).map_err(|e| e.to_string())?;
        if table.is_empty() {
            return Ok(None);
        }
        let c: Context = toml::from_str(src).map_err(|e| e.to_string())?;
        let mut p = Vec::new();
        text(&mut p, "one_line", &c.one_line, MAX_LINE, true);
        text(&mut p, "stakes", &c.stakes, MAX_TEXT, true);
        text(
            &mut p,
            "why_this_instance",
            &c.why_this_instance,
            MAX_TEXT,
            false,
        );
        items(&mut p, "cautions", &c.cautions);
        for (i, s) in c.cautions.iter().enumerate() {
            text(&mut p, &format!("cautions[{i}]"), s, MAX_TEXT, true);
        }
        items(&mut p, "sources", &c.sources);
        for (i, s) in c.sources.iter().enumerate() {
            text(&mut p, &format!("sources[{i}]"), s, MAX_LINE * 2, true);
        }
        items(&mut p, "flow", &c.flow);
        for (i, s) in c.flow.iter().enumerate() {
            text(
                &mut p,
                &format!("flow[{i}].label"),
                &s.label,
                MAX_LINE,
                true,
            );
            text(
                &mut p,
                &format!("flow[{i}].detail"),
                &s.detail,
                MAX_TEXT,
                false,
            );
        }
        let here = c.flow.iter().filter(|s| s.this_challenge).count();
        if !c.flow.is_empty() && here != 1 {
            p.push(format!(
                "flow: exactly one step has this_challenge = true (found {here})"
            ));
        }
        if let Some(k) = &c.calls {
            text(&mut p, "calls.value", &k.value, MAX_LINE, true);
            text(&mut p, "calls.basis", &k.basis, MAX_TEXT, false);
            text(&mut p, "calls.source", &k.source, MAX_TEXT, true);
        }
        items(&mut p, "value_levers", &c.value_levers);
        for (i, l) in c.value_levers.iter().enumerate() {
            let f = |k: &str| format!("value_levers[{i}].{k}");
            text(&mut p, &f("statement"), &l.statement, MAX_TEXT, true);
            text(&mut p, &f("quantity"), &l.quantity, MAX_LINE, true);
            text(&mut p, &f("source"), &l.source, MAX_TEXT, true);
        }
        items(&mut p, "metrics", &c.metrics);
        for (i, m) in c.metrics.iter().enumerate() {
            let f = |k: &str| format!("metrics[{i}].{k}");
            if !is_metric_key(&m.key) {
                p.push(format!("{}: [a-z][a-z0-9_]{{0,39}}", f("key")));
            } else if c.metrics[..i].iter().any(|o| o.key == m.key) {
                p.push(format!("{}: duplicate key {}", f("key"), m.key));
            }
            text(&mut p, &f("label"), &m.label, MAX_LINE, true);
            text(&mut p, &f("unit"), &m.unit, MAX_UNIT, false);
            if !matches!(m.better.as_str(), "" | "higher" | "lower") {
                p.push(format!("{}: \"higher\", \"lower\" or empty", f("better")));
            }
            text(&mut p, &f("note"), &m.note, MAX_TEXT, false);
        }
        if p.is_empty() {
            let mut c = c;
            c.warnings = c.display_warnings();
            Ok(Some(c))
        } else {
            Err(p.join("; "))
        }
    }

    /// Clears each display field that breaks its rule, and returns one warning per field
    /// cleared: `<field>…: <problem>; <field> left out`. The other fields are untouched.
    pub fn display_warnings(&mut self) -> Vec<String> {
        let mut w = Vec::new();
        let mut check = |field: &str, problem: Option<String>| -> bool {
            let Some(p) = problem else { return false };
            let p = if p.starts_with(field) {
                p
            } else {
                format!("{field}: {p}")
            };
            w.push(format!("{p}; {field} left out"));
            true
        };
        // A field given but blank would win over its fallback: it is a problem too.
        let line = |v: &str, max| display_text(v, max, false, !v.is_empty());
        for (field, v, max) in [
            ("name", &mut self.name, MAX_SHORT),
            ("title", &mut self.title, MAX_TITLE),
            ("headline", &mut self.headline, MAX_TITLE),
            ("params", &mut self.params, MAX_SHORT),
            ("diagram_title", &mut self.diagram_title, MAX_SHORT),
            ("diagram_caption", &mut self.diagram_caption, MAX_LINE),
            ("judge_note", &mut self.judge_note, MAX_TEXT),
        ] {
            if check(field, line(v, max)) {
                v.clear();
            }
        }
        if check(
            "plain",
            list("plain", &self.plain, MAX_PLAIN, MAX_PARAGRAPH),
        ) {
            self.plain.clear();
        }
        if check("rules", list("rules", &self.rules, MAX_RULES, MAX_RULE)) {
            self.rules.clear();
        }
        let diagram = (!self.diagram.is_empty())
            .then(|| art(&self.diagram, DIAGRAM.0, DIAGRAM.1))
            .flatten();
        if check("diagram", diagram) {
            self.diagram.clear();
        }
        if check(
            "agent_prompt",
            display_text(
                &self.agent_prompt,
                MAX_PROMPT,
                true,
                !self.agent_prompt.is_empty(),
            ),
        ) {
            self.agent_prompt.clear();
        }
        if check("cost", self.cost.as_ref().and_then(cost_problem)) {
            self.cost = None;
        }
        if check("links", links_problem(&self.links)) {
            self.links.clear();
        }
        if check("budget", budget_problem(&self.budget)) {
            self.budget.clear();
        }
        if check("scoring", self.scoring.as_ref().and_then(scoring_problem)) {
            self.scoring = None;
        }
        if check("checks", checks_problem(&self.checks)) {
            self.checks.clear();
        }
        w
    }

    /// `Ok(None)` when the challenge has no `context.toml` (it is optional).
    pub fn load(dir: &Path) -> Result<Option<Self>, String> {
        let path = dir.join(FILE);
        match std::fs::read_to_string(&path) {
            Ok(src) => Self::parse(&src).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}

/// The stub `cb new` writes: all comments, so it loads as no context until a
/// maintainer fills it in.
pub const STUB: &str = r#"# Why this challenge matters, shown on the public site (#101). Optional:
# while every line is a comment the site shows no context section.
# The site is public although the repo is private: write to be published.
# Every number in value_levers and calls names its source, or sets
# is_estimate = true and names its method. Lists hold at most 12 items.
#
# one_line          = "The problem in one sentence."
# stakes            = "Why anyone should care."
# why_this_instance = "Why these inputs, and what results do not say."
# cautions          = ["What the score leaves out."]
# sources           = ["https://..."]
#
# [[flow]]                      # the system around the challenge, in order
# label  = "A step"
# detail = "What happens in it"
#
# [[flow]]
# label          = "The step this challenge covers"
# detail         = "..."
# this_challenge = true         # exactly one step
#
# [calls]                       # how often that step runs
# value  = "e.g. once per transaction"
# basis  = "how the figure is arrived at"
# source = "where it comes from"
#
# [[value_levers]]              # what an improvement is worth
# statement   = "A 10% cut in X removes Y% of Z, because ..."
# quantity    = "−10% X → −Y% Z"
# source      = "a citation, or the method for an estimate"
# is_estimate = true
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const GOOD: &str = r#"
one_line = "Pick coins."
stakes = "Fees and dust."
cautions = ["A model, not the ledger."]
sources = ["https://cips.cardano.org/cip/CIP-0002"]

[[flow]]
label = "Request"

[[flow]]
label = "Select"
this_challenge = true

[calls]
value = "every payment"
source = "CIP-2"

[[value_levers]]
statement = "Less dust."
quantity = "−1 UTxO"
source = "our calculation"
is_estimate = true
"#;

    fn err(src: &str) -> String {
        Context::parse(src).unwrap_err()
    }

    #[test]
    fn good_parses() {
        let c = Context::parse(GOOD).unwrap().unwrap();
        assert_eq!(c.flow.len(), 2);
        assert!(c.flow[1].this_challenge);
        assert!(c.value_levers[0].is_estimate);
        assert_eq!(c.calls.unwrap().value, "every payment");
    }

    #[test]
    fn stub_is_no_context() {
        assert!(Context::parse(STUB).unwrap().is_none());
        assert!(Context::parse("").unwrap().is_none());
    }

    #[test]
    fn unknown_field_refused() {
        assert!(err(&format!("{GOOD}\nextra = 1\n")).contains("extra"));
        let typo = GOOD.replace("is_estimate", "estimate");
        assert!(err(&typo).contains("estimate"));
    }

    #[test]
    fn required_fields() {
        assert!(err("stakes = \"x\"").contains("one_line"));
        assert!(
            err(&GOOD.replace("one_line = \"Pick coins.\"", "one_line = \" \""))
                .contains("one_line")
        );
    }

    #[test]
    fn lever_needs_a_source() {
        assert!(
            err(&GOOD.replace("source = \"our calculation\"", "source = \"\""))
                .contains("value_levers[0].source")
        );
    }

    #[test]
    fn exactly_one_step_is_this_challenge() {
        let none = GOOD.replace("this_challenge = true", "");
        assert!(err(&none).contains("found 0"));
        let two = GOOD.replace(
            "label = \"Request\"",
            "label = \"Request\"\nthis_challenge = true",
        );
        assert!(err(&two).contains("found 2"));
    }

    #[test]
    fn limits() {
        let long = "x".repeat(MAX_LINE + 1);
        assert!(err(&GOOD.replace("Pick coins.", &long)).contains("at most"));
        let many = (0..=MAX_ITEMS)
            .map(|i| format!("\"c{i}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let src = GOOD.replace("[\"A model, not the ledger.\"]", &format!("[{many}]"));
        assert!(err(&src).contains("cautions: at most"));
    }

    #[test]
    fn missing_file_is_none() {
        let d = std::env::temp_dir().join(format!("cb-ctx-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(Context::load(&d).unwrap().is_none());
        std::fs::write(d.join(FILE), "one_line = 1").unwrap();
        assert!(Context::load(&d).unwrap_err().contains("context.toml"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn metric_labels_parse_and_are_checked() {
        let base = "one_line = \"o\"\nstakes = \"s\"\n";
        let ok = format!("{base}[[metrics]]\nkey = \"script_bytes\"\nlabel = \"Script size\"\nunit = \"bytes\"\nbetter = \"lower\"\n");
        let c = Context::parse(&ok).unwrap().unwrap();
        assert_eq!(c.metrics[0].key, "script_bytes");
        assert_eq!(c.metrics[0].better, "lower");
        for (bad, needle) in [
            ("key = \"Script\"\nlabel = \"l\"", "metrics[0].key"),
            (
                "key = \"a\"\nlabel = \"l\"\nbetter = \"up\"",
                "metrics[0].better",
            ),
            ("key = \"a\"\nlabel = \"\"", "metrics[0].label"),
        ] {
            let e = Context::parse(&format!("{base}[[metrics]]\n{bad}\n")).unwrap_err();
            assert!(e.contains(needle), "{e}");
        }
        let dup = format!("{base}[[metrics]]\nkey = \"a\"\nlabel = \"l\"\n[[metrics]]\nkey = \"a\"\nlabel = \"m\"\n");
        assert!(Context::parse(&dup).unwrap_err().contains("metrics[1].key"));
    }

    /// The aiken-lms example from the design spec ("New published content fields"), with
    /// the required `one_line` and `stakes` added, the spec's `;`-joined keys on their own
    /// lines (TOML has no `;`), `judge_note` moved above the tables (after `[[checks]]` it
    /// would be a key of the last check), and a real diagram for its `…ASCII…` placeholder.
    const DISPLAY: &str = r#"
one_line  = "Verify LMS signatures in Plutus V3."
stakes    = "Quantum-safe signatures must be affordable on Cardano."
name      = "LMS"
title     = "LMS signatures in Plutus V3"
headline  = "Make quantum-safe signatures affordable on Cardano."
params    = "RFC 8554 · SHA-256 · H10 · W4"
plain     = ["Every Cardano wallet today …", "LMS is …", "Your job: …"]
diagram   = """
┌──────────┐
│ root key │
└────┬─────┘
     │ H10
  ┌──┴──┐
  leaf x1024
"""
diagram_title   = "lms-key.txt"
diagram_caption = "How an LMS key works: …"
rules     = ["Change only the program …", "…"]
agent_prompt = """Join the challenge.
Read AGENT.md."""
judge_note = "It's a faithful re-implementation …"

[cost]
baseline = 643118
unit     = "lovelace"
per      = "signature check"

[[budget]]
key = "cpu_max"
label = "Compute"
limit = 10000000000
[[budget]]
key = "mem_max"
label = "Memory"
limit = 16500000
[[budget]]
key = "script_bytes"
label = "Program size"
limit = 16384

[scoring]
formula = "fee = memory × 0.0577 + compute × 0.0000721 + bytes × 15  (lovelace)"
explain = ["Size is paid every time …"]

[[checks]]
group = "Valid signatures"
cases = 16
catches = "random positions in the key"
"#;

    /// Text art: printable ASCII, box drawing, blocks, `·`, `×`, arrows and geometric shapes;
    /// nothing else, and never a bidi or control character.
    #[test]
    fn art_takes_symbols_and_shapes_but_no_controls() {
        let ok = "  public key (root)\n  ┌──┴──┐\n  ●  · ·  ●\n  ◆ ▶ ▼ □ → ⇒ ↑ 2×3 █▀\n";
        assert_eq!(art(ok, 12, 48), None);
        let c = Context::parse(&format!(
            "one_line = \"x\"\nstakes = \"y\"\ndiagram = \"\"\"\n{ok}\"\"\"\n"
        ))
        .unwrap()
        .unwrap();
        assert!(c.warnings.is_empty(), "{:?}", c.warnings);
        assert_eq!(c.diagram, ok);
        for bad in [
            "é",
            "\u{202E}",
            "\u{200B}",
            "\t",
            "\u{0}",
            "\u{2600}",
            "\u{2B24}",
            "\u{00B8}",
            "\u{00D7}\u{2066}",
        ] {
            assert!(art(&format!("a{bad}b"), 12, 48).is_some(), "{bad:?}");
        }
        for edge in [
            "\u{00B7}", "\u{00D7}", "\u{2190}", "\u{21FF}", "\u{25A0}", "\u{25FF}",
        ] {
            assert_eq!(art(&format!("a{edge}b"), 12, 48), None, "{edge:?}");
        }
        for outside in ["\u{218F}", "\u{2200}", "\u{2600}"] {
            assert!(
                art(&format!("a{outside}b"), 12, 48).is_some(),
                "{outside:?}"
            );
        }
    }

    #[test]
    fn display_fields_parse_and_round_trip() {
        let c = Context::parse(DISPLAY).unwrap().unwrap();
        assert_eq!(c.warnings, Vec::<String>::new());
        assert_eq!(c.name, "LMS");
        assert_eq!(c.plain.len(), 3);
        assert_eq!(c.diagram.lines().count(), 6);
        assert!(c.agent_prompt.contains('\n'));
        let cost = c.cost.as_ref().unwrap();
        assert_eq!(cost.baseline, 643118.0);
        assert_eq!(
            (cost.unit.as_str(), cost.per.as_str()),
            ("lovelace", "signature check")
        );
        assert_eq!(c.budget.len(), 3);
        assert_eq!(c.budget[0].limit, 1e10);
        assert_eq!(c.scoring.as_ref().unwrap().explain.len(), 1);
        assert_eq!(c.checks[0].cases, 16);
        // What the site publishes reads back as the same thing, warnings never among it.
        let v = serde_json::to_value(&c).unwrap();
        assert!(v.get("warnings").is_none());
        let back: Context = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(serde_json::to_value(&back).unwrap(), v);
        // A sub-table refuses an unknown key, as the rest of the file does.
        let typo = DISPLAY.replace("per      =", "per_unit =");
        assert!(err(&typo).contains("per_unit"));
    }

    /// Review Focus 3: a bad display field is dropped with one warning naming it; the
    /// context still loads, and no `cost` is left with a zero to divide by.
    #[test]
    fn a_bad_display_field_is_dropped_with_a_warning() {
        let base = "one_line = \"o\"\nstakes = \"s\"\nname = \"N\"\n";
        let thirteen: String = (0..13).map(|i| format!("line {i}\n")).collect();
        for (extra, field) in [
            (
                "headline = \"Make \u{202E}it cheap\"\n".to_string(),
                "headline",
            ),
            (format!("diagram = \"\"\"\n{thirteen}\"\"\"\n"), "diagram"),
            (
                "[cost]\nbaseline = 0\nunit = \"lovelace\"\nper = \"check\"\n".to_string(),
                "cost",
            ),
        ] {
            let c = Context::parse(&format!("{base}{extra}"))
                .unwrap_or_else(|e| panic!("{field}: {e}"))
                .unwrap_or_else(|| panic!("{field}: no context"));
            assert_eq!(c.warnings.len(), 1, "{field}: {:?}", c.warnings);
            assert!(c.warnings[0].starts_with(field), "{:?}", c.warnings);
            assert!(c.headline.is_empty() && c.diagram.is_empty() && c.cost.is_none());
            assert_eq!(c.name, "N", "{field}: a good field is kept");
        }
    }

    /// Each display rule drops its field, alone, with one warning that names it.
    #[test]
    fn every_display_rule_drops_its_field() {
        let base = "one_line = \"o\"\nstakes = \"s\"\n";
        let n = |k: usize, s: &str| -> String {
            (0..k)
                .map(|i| format!("\"{s}{i}\""))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let budget = |key: &str, limit: &str| {
            format!("[[budget]]\nkey = \"{key}\"\nlabel = \"L\"\nlimit = {limit}\n")
        };
        let check = "[[checks]]\ngroup = \"g\"\ncases = 1\n";
        for (extra, field) in [
            (format!("name = \"{}\"", "x".repeat(61)), "name"),
            (format!("title = \"{}\"", "x".repeat(121)), "title"),
            ("params = \"a\\tb\"".into(), "params"),
            ("diagram_title = \"a\u{200B}\"".into(), "diagram_title"),
            ("diagram_caption = \"a\\nb\"".into(), "diagram_caption"),
            ("judge_note = \"\u{2066}x\"".into(), "judge_note"),
            (format!("plain = [{}]", n(5, "p")), "plain"),
            (format!("plain = [\"{}\"]", "x".repeat(601)), "plain"),
            ("plain = [\" \"]".into(), "plain"),
            (format!("rules = [{}]", n(7, "r")), "rules"),
            (format!("rules = [\"{}\"]", "x".repeat(201)), "rules"),
            (format!("diagram = \"{}\"", "x".repeat(49)), "diagram"),
            ("diagram = \"a\\tb\"".into(), "diagram"),
            ("diagram = \"a\u{202E}b\"".into(), "diagram"),
            (
                format!("agent_prompt = \"{}\"", "x".repeat(2001)),
                "agent_prompt",
            ),
            ("agent_prompt = \"a\\rb\"".into(), "agent_prompt"),
            (
                "[cost]\nbaseline = nan\nunit = \"u\"\nper = \"p\"".into(),
                "cost",
            ),
            (
                "[cost]\nbaseline = inf\nunit = \"u\"\nper = \"p\"".into(),
                "cost",
            ),
            (
                "[cost]\nbaseline = -1\nunit = \"u\"\nper = \"p\"".into(),
                "cost",
            ),
            (
                "[cost]\nbaseline = 1\nunit = \"\"\nper = \"p\"".into(),
                "cost",
            ),
            (budget("Cpu", "1"), "budget"),
            (budget("cpu", "0"), "budget"),
            (
                format!("{}{}", budget("cpu", "1"), budget("cpu", "2")),
                "budget",
            ),
            (budget("cpu", "1").repeat(9).replace("cpu", "c"), "budget"),
            ("[scoring]\nformula = \"\"".into(), "scoring"),
            (
                "[scoring]\nformula = \"f\"\nexplain = [\"\u{202E}\"]".into(),
                "scoring",
            ),
            (check.repeat(9), "checks"),
            (
                "[[checks]]\ngroup = \"g\"\ncases = 1\ncatches = \"\\u0007\"".into(),
                "checks",
            ),
            // Given but blank: it would hide the fallback.
            ("headline = \" \"".into(), "headline"),
            ("name = \"  \"".into(), "name"),
            ("diagram = \"  \"".into(), "diagram"),
            ("agent_prompt = \"\\n\"".into(), "agent_prompt"),
        ] {
            let c = Context::parse(&format!("{base}{extra}\n"))
                .unwrap_or_else(|e| panic!("{extra}: {e}"))
                .unwrap();
            assert_eq!(c.warnings.len(), 1, "{extra}: {:?}", c.warnings);
            assert!(
                c.warnings[0].starts_with(field)
                    && c.warnings[0].ends_with(&format!("; {field} left out")),
                "{extra}: {:?}",
                c.warnings
            );
            let v = serde_json::to_value(&c).unwrap();
            assert!(
                matches!(&v[field], Value::Null)
                    || v[field] == ""
                    || v[field].as_array().is_some_and(Vec::is_empty),
                "{extra}: {field} kept as {}",
                v[field]
            );
        }
        // At the limits, and multi-line where allowed: kept.
        let ok = format!(
            "{base}name = \"{}\"\nplain = [{}]\nrules = [{}]\ndiagram = \"\"\"\n{}\"\"\"\nagent_prompt = \"a\\nb\"\n{}",
            "x".repeat(60),
            n(4, "p"),
            n(6, "r"),
            format!("{}\n", "─".repeat(48)).repeat(12),
            check.repeat(8),
        );
        let c = Context::parse(&ok).unwrap().unwrap();
        assert_eq!(c.warnings, Vec::<String>::new());
        assert_eq!((c.plain.len(), c.rules.len(), c.checks.len()), (4, 6, 8));
    }

    /// A display table of the wrong shape (a required key missing, a value of the wrong
    /// type) fails the whole file, as an unknown key does: only value rules are warnings.
    #[test]
    fn a_display_table_of_the_wrong_shape_fails_the_file() {
        let base = "one_line = \"o\"\nstakes = \"s\"\n";
        for (extra, needle) in [
            ("[cost]\nbaseline = 1\nunit = \"u\"", "per"),
            (
                "[cost]\nbaseline = \"643118\"\nunit = \"u\"\nper = \"p\"",
                "baseline",
            ),
            ("[[checks]]\ngroup = \"g\"\ncases = -1", "cases"),
            ("plain = \"a string\"", "plain"),
            ("[[budget]]\nkey = \"k\"\nlabel = \"l\"", "limit"),
        ] {
            let e = err(&format!("{base}{extra}\n"));
            assert!(e.contains(needle), "{extra}: {e}");
        }
    }

    /// Every committed challenge's context.toml has no display field to drop.
    #[test]
    fn an_existing_context_toml_parses_unchanged() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
        let mut seen = 0;
        for e in std::fs::read_dir(&root).unwrap() {
            let dir = e.unwrap().path();
            if let Some(c) = Context::load(&dir).unwrap_or_else(|e| panic!("{e}")) {
                assert_eq!(c.warnings, Vec::<String>::new(), "{}", dir.display());
                seen += 1;
            }
        }
        assert!(seen > 0);
    }

    /// Every committed challenge's context.toml loads (CI's preflight skips
    /// the Haskell challenges, so this is the check that covers all of them).
    #[test]
    fn every_challenge_context_loads() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
        for e in std::fs::read_dir(&root).unwrap() {
            let dir = e.unwrap().path();
            if dir.is_dir() {
                Context::load(&dir).unwrap_or_else(|e| panic!("{e}"));
            }
        }
    }
}
