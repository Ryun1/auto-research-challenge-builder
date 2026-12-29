//! How an entry is judged, in `cb`'s own fixed words: the steps from a pull request to a
//! record, the gate's rules, the facts of the measurement (the pairing rule of the two runs on
//! main, the inputs) and the context's cautions. The challenge page used to show them under
//! "How it is judged"; the How it works page (`how.rs`) says them now, from here. The step a record must
//! clear (`1% past the record`, from `min_improvement_bips`) is `num::min_step` and
//! `num::step_pct`.
//!
//! Every sentence is `cb`'s, except what the challenge's own files say: the statistic and the
//! runner (`challenge.toml`) and the cautions (`context.toml`), which go in as repository text
//! through `untrusted_plain`.

use serde_json::Value;

use super::html::{text, untrusted_plain, Html};
use super::num;

/// The steps from a pull request to a record, patch mode.
pub(crate) const PATCH_STEPS: [&str; 6] = [
    "The gate checks the pull request adds one patch file and nothing else.",
    "CI applies it to the frozen baseline and scores it once: a claim.",
    "A patch that verifies is landed on main; one that fails stays open for another push.",
    FRESH_SEEDS,
    BOTH_CLEAR,
    "A patch rejected on main is removed.",
];

/// The steps from a pull request to a record, in place.
pub(crate) const INPLACE_STEPS: [&str; 6] = [
    "The gate checks the pull request changes only the challenge's editable files.",
    "CI scores it once: a claim.",
    "A maintainer merges it.",
    FRESH_SEEDS,
    BOTH_CLEAR,
    "A change that does not become the record is reverted.",
];

/// What the two runs on main must do (`pipeline::record`: runs that disagree on clearing the
/// bar are recorded as `infra_failed`, which sets no record).
pub(crate) const PAIRING: &str = "A record needs two independent runs on main with fresh seeds, and both must clear the bar. If one clears it and the other does not, the decision is recorded as a failed run and sets no record.";
/// [`PAIRING`] for inputs that are not salted: there are no seeds to draw.
pub(crate) const PAIRING_FIXED: &str = "A record needs two independent runs on main, and both must clear the bar. If one clears it and the other does not, the decision is recorded as a failed run and sets no record.";

/// The step that runs twice on main; inputs that are not salted have no seeds to draw.
pub(crate) const FRESH_SEEDS: &str =
    "On main, two independent runs with fresh seeds score it against the current record.";
/// [`FRESH_SEEDS`] for inputs that are not salted.
pub(crate) const FIXED_INPUTS: &str =
    "On main, two independent runs score it against the current record, on the same fixed inputs.";

/// The step that decides.
const BOTH_CLEAR: &str = "It becomes the record only if both runs clear the bar.";

/// The same with `decision = "pooled"`: the runs are decided together (`pipeline::record`), so
/// they cannot split. The workflow chooses how many, within `cb`'s limits.
const PAIRING_POOLED: &str = "A record needs 2 to 8 independent runs on main with fresh seeds, each measured against the current record on the same samples. The geometric mean of their ratios must clear the bar: the runs are decided together and cannot split.";
const PAIRING_POOLED_FIXED: &str = "A record needs 2 to 8 independent runs on main, each measured against the current record on the same samples. The geometric mean of their ratios must clear the bar: the runs are decided together and cannot split.";
const FRESH_SEEDS_POOLED: &str =
    "On main, several independent runs with fresh seeds score it against the current record.";
const FIXED_INPUTS_POOLED: &str = "On main, several independent runs score it against the current record, on the same fixed inputs.";
const MEAN_CLEARS: &str = "It becomes the record only if the mean of those runs clears the bar.";

/// Whether a promotion's runs are decided together (`judging.decision`).
pub(crate) fn pooled(c: &Value) -> bool {
    c["judging"]["decision"] == "pooled"
}

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Whether the challenge's inputs are fixed (`judging.salted_inputs` false); salted otherwise.
fn fixed(c: &Value) -> bool {
    c["judging"]["salted_inputs"] == false
}

/// The steps from a pull request to a record, for the challenge's mode and inputs.
pub(crate) fn steps(c: &Value) -> Vec<&'static str> {
    let steps = if c["submission_mode"] == "patch" {
        PATCH_STEPS
    } else {
        INPLACE_STEPS
    };
    steps
        .into_iter()
        .map(|s| match (s, pooled(c), fixed(c)) {
            (FRESH_SEEDS, false, true) => FIXED_INPUTS,
            (FRESH_SEEDS, true, false) => FRESH_SEEDS_POOLED,
            (FRESH_SEEDS, true, true) => FIXED_INPUTS_POOLED,
            (BOTH_CLEAR, true, _) => MEAN_CLEARS,
            _ => s,
        })
        .collect()
}

/// The pipeline's pairing rule, never the maintainer's text (the feed's `bar.pairing`).
pub(crate) fn pairing(c: &Value) -> &'static str {
    match (pooled(c), fixed(c)) {
        (false, false) => PAIRING,
        (false, true) => PAIRING_FIXED,
        (true, false) => PAIRING_POOLED,
        (true, true) => PAIRING_POOLED_FIXED,
    }
}

/// The gate's rules, one line each: patch mode from `docs/pipeline.md` "Gate rules", in
/// place from its diagram ("which challenge; diff + full head tree (modes, symlinks,
/// gitlinks, size cap, Rust token policy)") and `pipeline::gate_checks`. Code in backticks.
pub(crate) fn gate_rules(c: &Value) -> Vec<String> {
    let slug = str_of(&c["slug"]);
    let bytes = |k: &str| c[k].as_u64().map_or("the cap".to_string(), num::bytes_text);
    if c["submission_mode"] == "patch" {
        let mut rules = vec![
            format!("The pull request adds exactly one file, `challenges/{slug}/submissions/<id>.patch`, and changes nothing else."),
            "The challenge is open.".into(),
            "The id is well-formed and starts with the pull request author's login and a hyphen.".into(),
            "The id has not landed on main before and has no decision on main.".into(),
            format!("The file is a regular file of at most {}.", bytes("max_patch_bytes")),
            format!("The header names this challenge, every path is editable, the diff applies to the baseline, and the patched tree is at most {} and differs from the baseline.", bytes("max_bytes")),
            "Builds-on is `baseline` or a landed patch.".into(),
            "The patched tree differs from every landed patch's tree, so a copy cannot land as a new entry.".into(),
        ];
        if c["haskell_policy"] == true {
            // After the rule on the patched tree, as in the document.
            rules.insert(
                6,
                "The patched tree passes the Haskell source policy.".into(),
            );
        }
        rules
    } else {
        vec![
            format!("Every changed path is under one challenge, `challenges/{slug}/`."),
            "The challenge is open.".into(),
            "Only the challenge's editable paths change.".into(),
            "Nothing in the editable tree is a symlink or a gitlink, and every path is canonical.".into(),
            format!("The editable tree is at most {}.", bytes("max_bytes")),
            "A Rust challenge's source passes its token policy; a Haskell challenge's, its source policy.".into(),
        ]
    }
}

/// The facts of the measurement, as (term, definition): the statistic and the runner as the
/// challenge states them, the pairing rule, the inputs and, in patch mode, large jumps.
pub(crate) fn facts(c: &Value) -> Vec<(&'static str, Html)> {
    let j = &c["judging"];
    let mut out = Vec::new();
    if let Some(v) = j["statistic"].as_str().filter(|v| !v.trim().is_empty()) {
        out.push(("Statistic", untrusted_plain(v)));
    }
    out.push(("Pairing", text(pairing(c))));
    if let Some(v) = j["runner"].as_str().filter(|v| !v.trim().is_empty()) {
        out.push(("Runner", untrusted_plain(v)));
    }
    if let Some(salted) = j["salted_inputs"].as_bool() {
        out.push((
            "Inputs",
            text(if salted { "Salted per run" } else { "Fixed" }),
        ));
    }
    if c["submission_mode"] == "patch" {
        out.push((
            "Large jumps",
            text("Promoted automatically; the verifier's checks are the only guard."),
        ));
    }
    out
}

/// The context's cautions ("What the score leaves out"), the blank ones left out. Repository
/// text: the caller puts each in through `untrusted_plain`.
pub(crate) fn cautions(c: &Value) -> Vec<&str> {
    c["context"]["cautions"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ch(mode: &str, salted: bool) -> Value {
        json!({"slug": "z", "submission_mode": mode, "max_bytes": 64, "max_patch_bytes": 32,
               "judging": {"statistic": "s", "pairing": "p", "runner": "r", "salted_inputs": salted},
               "context": {"cautions": ["", "Only one check.", "  "]}})
    }

    fn words(f: &[(&str, Html)]) -> Vec<String> {
        f.iter()
            .map(|(k, v)| format!("{k}: {}", v.as_str()))
            .collect()
    }

    /// Patch mode, fixed inputs: two runs and no seeds claimed; the pairing rule is the
    /// pipeline's, never the maintainer's text; large jumps are said.
    #[test]
    fn patch_mode_steps_rules_and_facts() {
        let c = ch("patch", false);
        let s = steps(&c);
        assert!(s.contains(&"It becomes the record only if both runs clear the bar."));
        assert!(s.contains(&FIXED_INPUTS) && !s.contains(&FRESH_SEEDS));
        assert!(s.contains(&"A patch rejected on main is removed."));
        let g = gate_rules(&c);
        assert!(g[0].contains("`challenges/z/submissions/<id>.patch`"));
        assert!(g.iter().any(|r| r.contains("at most 32 bytes")), "{g:?}");
        assert!(g.iter().any(|r| r.contains("at most 64 bytes")), "{g:?}");
        // The source policy is a rule of the challenges that have one, and only theirs.
        assert!(!g.iter().any(|r| r.contains("source policy")), "{g:?}");
        let mut haskell = c.clone();
        haskell["haskell_policy"] = json!(true);
        let mut h = gate_rules(&haskell);
        assert!(h[5].starts_with("The header names"), "{h:?}");
        assert_eq!(
            h.remove(6),
            "The patched tree passes the Haskell source policy."
        );
        assert_eq!(h, g);
        let f = words(&facts(&c));
        assert!(f.contains(&format!("Pairing: {PAIRING_FIXED}")), "{f:?}");
        assert!(!f.iter().any(|x| x == "Pairing: p"));
        assert!(f.contains(&"Inputs: Fixed".to_string()), "{f:?}");
        assert!(f.iter().any(|x| x.starts_with("Large jumps: ")), "{f:?}");
    }

    /// `decision = "pooled"`: every sentence about the runs on main says they are decided
    /// together, none that there are two or that each must clear the bar.
    #[test]
    fn a_pooled_challenge_says_its_runs_are_decided_together() {
        for (mode, salted) in [
            ("patch", false),
            ("patch", true),
            ("inplace", false),
            ("inplace", true),
        ] {
            let mut c = ch(mode, salted);
            let each = steps(&c);
            c["judging"]["decision"] = "pooled".into();
            let s = steps(&c);
            assert_eq!(s.len(), each.len());
            // Only the two steps about the runs on main differ.
            assert_eq!(s.iter().zip(&each).filter(|(a, b)| a != b).count(), 2);
            assert!(s.contains(&MEAN_CLEARS), "{s:?}");
            assert_eq!(s.iter().any(|x| x.contains("fresh seeds")), salted);
            let p = pairing(&c);
            assert!(p.contains("geometric mean") && p.contains("cannot split"));
            assert_eq!(p.contains("fresh seeds"), salted);
            let all = format!("{} {p}", s.join(" "));
            assert!(!all.contains("two") && !all.contains("both"), "{all}");
        }
    }

    /// In place, salted: fresh seeds, a maintainer merges, the in-place gate rules, no large
    /// jumps.
    #[test]
    fn in_place_steps_rules_and_facts() {
        let c = ch("inplace", true);
        let s = steps(&c);
        assert!(s.contains(&"A maintainer merges it.") && s.contains(&FRESH_SEEDS));
        assert!(s
            .iter()
            .any(|x| x.contains("two independent runs with fresh seeds")));
        let g = gate_rules(&c);
        assert!(
            g.contains(&"Every changed path is under one challenge, `challenges/z/`.".to_string())
        );
        assert!(g.contains(&"The editable tree is at most 64 bytes.".to_string()));
        assert!(g.iter().any(|r| r.contains("is a symlink or a gitlink")));
        let f = words(&facts(&c));
        assert!(f.contains(&format!("Pairing: {PAIRING}")), "{f:?}");
        assert!(f.contains(&"Inputs: Salted per run".to_string()));
        assert!(!f.iter().any(|x| x.starts_with("Large jumps")));
        // A challenge that says nothing of its inputs pairs as salted, and states no inputs.
        let mut quiet = c.clone();
        quiet["judging"] = json!({});
        assert_eq!(pairing(&quiet), PAIRING);
        assert!(!words(&facts(&quiet))
            .iter()
            .any(|x| x.starts_with("Inputs")));
    }

    #[test]
    fn cautions_leave_out_blank_lines() {
        assert_eq!(cautions(&ch("patch", true)), ["Only one check."]);
        assert!(cautions(&json!({})).is_empty());
    }

    /// Repository text in the facts is escaped.
    #[test]
    fn the_statistic_and_runner_are_text() {
        let mut c = ch("patch", true);
        c["judging"]["runner"] = json!("<script>x</script>");
        let f = words(&facts(&c));
        assert!(f.iter().any(|x| x.contains("&lt;script&gt;")), "{f:?}");
        assert!(!f.iter().any(|x| x.contains("<script")));
    }
}
