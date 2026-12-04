//! Patch-mode submissions: one `.patch` file with a header, notes and a diff.
//!
//! The file is `Key: value` header lines, one blank line, free notes, then the
//! diff from the first `diff --git ` line. Header text is untrusted input.

// Later tasks (diff parser, applier, gate) call into this module.
#![allow(dead_code)]

use serde_json::json;

/// Header value length limit, in characters.
const MAX_VALUE: usize = 200;
/// `Summary` length limit, in characters.
const MAX_SUMMARY: usize = 120;
/// How much of an unknown key to quote back in an error, in characters.
const MAX_QUOTED: usize = 40;
const DIFF_START: &str = "diff --git ";

#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    pub challenge: String,
    pub builds_on: String,
    pub summary: String,
    pub model: Option<String>,
    pub harness: Option<String>,
}

impl Header {
    pub fn json(&self) -> serde_json::Value {
        json!({
            "challenge": self.challenge,
            "builds_on": self.builds_on,
            "summary": self.summary,
            "model": self.model,
            "harness": self.harness,
        })
    }

    /// The header lines followed by the blank line that ends the header.
    pub fn render(&self) -> String {
        let mut out = format!(
            "Challenge: {}\nBuilds-on: {}\n",
            self.challenge, self.builds_on
        );
        if let Some(m) = &self.model {
            out += &format!("Model: {m}\n");
        }
        if let Some(h) = &self.harness {
            out += &format!("Harness: {h}\n");
        }
        out + &format!("Summary: {}\n\n", self.summary)
    }
}

/// True if `s` matches `[a-z0-9][a-z0-9-]{2,62}`.
pub fn is_id(s: &str) -> bool {
    let b = s.as_bytes();
    (3..=63).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// True if `id` starts with the lower-cased login followed by '-'.
pub fn id_belongs_to(id: &str, login: &str) -> bool {
    id.strip_prefix(login.to_lowercase().as_str())
        .is_some_and(|rest| rest.starts_with('-'))
}

/// Byte offset of the first line that starts with `diff --git `.
fn diff_offset(text: &str) -> Option<usize> {
    if text.starts_with(DIFF_START) {
        return Some(0);
    }
    text.find(&format!("\n{DIFF_START}")).map(|i| i + 1)
}

/// First `MAX_QUOTED` characters of untrusted text, for error messages.
fn quote(s: &str) -> String {
    s.chars().take(MAX_QUOTED).collect()
}

/// Splits a patch file into header, notes and the diff text (from the first "diff --git " line).
pub fn split(text: &str) -> Result<(Header, String, &str), Vec<String>> {
    let mut errors = Vec::new();
    let diff_at = diff_offset(text);
    if diff_at.is_none() {
        errors.push(format!(
            "no `{}` line: the file holds no diff",
            DIFF_START.trim_end()
        ));
    }
    let before = &text[..diff_at.unwrap_or(text.len())];

    // Header lines run up to the first blank line; the notes follow it.
    let mut seen: Vec<&str> = Vec::new();
    let mut fields: Vec<(&str, String)> = Vec::new();
    let mut notes = None;
    let mut offset = 0;
    for line in before.split_inclusive('\n') {
        offset += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        if line.trim().is_empty() {
            notes = Some(before[offset..].to_string());
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            errors.push(format!(
                "header line `{}` is not `Key: value`; the header ends with a blank line",
                quote(line)
            ));
            continue;
        };
        let key = match key {
            "Challenge" | "Builds-on" | "Summary" | "Model" | "Harness" => key,
            _ => {
                errors.push(format!("unknown header key `{}`", quote(key)));
                continue;
            }
        };
        if seen.contains(&key) {
            errors.push(format!("`{key}` given twice"));
            continue;
        }
        seen.push(key);
        let value = value.trim();
        let max = if key == "Summary" {
            MAX_SUMMARY
        } else {
            MAX_VALUE
        };
        let len = value.chars().count();
        if len == 0 || len > max {
            errors.push(format!("`{key}` must be 1-{max} characters, got {len}"));
        } else if value.chars().any(char::is_control) {
            errors.push(format!("`{key}` contains a control character"));
        } else if key == "Builds-on" && value != "baseline" && !is_id(value) {
            errors.push("`Builds-on` must be `baseline` or a submission id".to_string());
        } else {
            fields.push((key, value.to_string()));
        }
    }
    if notes.is_none() {
        errors.push("the header must end with a blank line before the notes and diff".into());
    }

    let get = |key: &str| {
        fields
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
    };
    for key in ["Challenge", "Summary"] {
        if !seen.contains(&key) {
            errors.push(format!("missing `{key}`"));
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let header = Header {
        challenge: get("Challenge").unwrap_or_default(),
        builds_on: get("Builds-on").unwrap_or_else(|| "baseline".into()),
        summary: get("Summary").unwrap_or_default(),
        model: get("Model"),
        harness: get("Harness"),
    };
    Ok((
        header,
        notes.unwrap_or_default(),
        &text[diff_at.unwrap_or(text.len())..],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = "Challenge: toy\nBuilds-on: baseline\nModel: m1\nSummary: lower the answer\n\nnotes here\n\ndiff --git a/answer b/answer\n--- a/answer\n+++ b/answer\n@@ -1 +1 @@\n-50\n+40\n";

    #[test]
    fn header_round_trip() {
        let (h, notes, diff) = split(OK).unwrap();
        assert_eq!(h.challenge, "toy");
        assert_eq!(h.builds_on, "baseline");
        assert_eq!(h.model.as_deref(), Some("m1"));
        assert_eq!(h.harness, None);
        assert_eq!(notes.trim(), "notes here");
        assert!(diff.starts_with("diff --git a/answer b/answer\n"));
        assert_eq!(split(&(h.render() + diff)).unwrap().0, h);
    }

    #[test]
    fn header_refusals() {
        let bad = |t: &str| split(t).unwrap_err().join("; ");
        assert!(bad(&OK.replace("Summary: lower the answer\n", "")).contains("Summary"));
        assert!(bad(&OK.replace("Model: m1", "Color: red")).contains("Color"));
        assert!(bad(&OK.replace("Model: m1", "Challenge: other")).contains("twice"));
        assert!(bad(&OK.replace("Builds-on: baseline", "Builds-on: ../x")).contains("Builds-on"));
        assert!(bad(&OK.replace("lower the answer", &"x".repeat(121))).contains("Summary"));
        assert!(bad(&OK.replace("m1", "a\u{7}b")).contains("control"));
        assert!(bad("Challenge: toy\nSummary: s\n\nno diff here\n").contains("diff"));
        assert!(bad(&OK.replace(
            "Summary: lower the answer\n\n",
            "Summary: lower the answer\n"
        ))
        .contains("blank line"));
    }

    #[test]
    fn odd_input_does_not_panic() {
        for t in [
            "",
            "\n",
            "\r\n",
            "diff --git ",
            "é",
            "é:é\n\ndiff --git x",
            "Challenge:\n\ndiff --git ",
            "\u{0}:\u{0}\ndiff --git ",
        ] {
            assert!(split(t).is_err(), "{t:?}");
        }
    }

    #[test]
    fn ids() {
        assert!(is_id("ryun1-unrolled-chains"));
        for bad in ["ab", "-abc", "Abc-x", "a_b-c", "a/b", &"a".repeat(64)] {
            assert!(!is_id(bad), "{bad}");
        }
        assert!(id_belongs_to("ryun1-fast", "Ryun1"));
        assert!(!id_belongs_to("ryun1fast", "ryun1"));
        assert!(!id_belongs_to("other-fast", "ryun1"));
    }
}
