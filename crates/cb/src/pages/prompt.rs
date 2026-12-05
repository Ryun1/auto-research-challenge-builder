//! The generated agent prompt of a patch-mode challenge, and its "By hand" commands: what the
//! join page and the challenge page's Enter section show, and what the agent brief tells an
//! agent to run.
//!
//! Everything here is maintainer text (`site.toml`, `context.toml`, the slug): nothing a
//! submission wrote. In-place and research challenges have neither: they enter as they did
//! (their `SUBMITTING.md` steps and `PROMPT.md`).

use serde_json::Value;

use super::brief::PRIVATE_REPO;
use super::config::SiteConfig;

/// The participant's login in the prompt, for them (or their agent) to fill in.
pub(crate) const LOGIN: &str = "<your-github-login>";

/// Without a join script, the branch `cb submit` sends from (it refuses `main`): the
/// participant changes the placeholder.
pub(crate) const BRANCH_LINE: &str = "git switch -c yourlogin-short-name";

/// The placeholder `BRANCH_LINE` names.
pub(crate) const BRANCH_PLACEHOLDER: &str = "yourlogin-short-name";

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Maintainer text on one line.
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the new entry flow applies: a patch-mode challenge (never a research one).
pub(crate) fn is_patch(c: &Value) -> bool {
    c["submission_mode"] == "patch" && c["type"] != "research"
}

/// The lines that set up `work/<slug>/`: `<join> <slug>`, or the `site.toml` setup lines and
/// `cb work <slug>`.
fn setup_lines(slug: &str, cfg: &SiteConfig) -> Vec<String> {
    match &cfg.join {
        Some(j) => vec![format!("{j} {slug}")],
        None => cfg
            .setup
            .iter()
            .cloned()
            .chain([format!("cb work {slug}")])
            .collect(),
    }
}

/// The display title with its first letter lower-cased, to follow "challenge <slug>:", unless
/// its first word is a name or an acronym (another capital in it: "LMS", "OpenVM"). A full stop
/// at its end is dropped: the sentence adds one.
fn title_phrase(c: &Value) -> String {
    let t = [&c["display"]["title"], &c["title"], &c["slug"]]
        .into_iter()
        .map(|v| one_line(str_of(v)))
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    let t = t.trim_end_matches('.');
    let first = t.split(' ').next().unwrap_or("");
    if first.chars().skip(1).any(char::is_uppercase) {
        return t.to_string();
    }
    let mut chars = t.chars();
    match chars.next() {
        Some(f) => f.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The prompt a participant pastes into their coding agent: `context.toml`'s `agent_prompt`
/// when set, else the template (docs/site.md, "The generated agent prompt"). None for in-place
/// and research challenges.
pub(crate) fn generated(c: &Value, cfg: &SiteConfig) -> Option<String> {
    if !is_patch(c) {
        return None;
    }
    if let Some(p) = c["context"]["agent_prompt"]
        .as_str()
        .filter(|p| !p.trim().is_empty())
    {
        return Some(p.to_string());
    }
    let slug = str_of(&c["slug"]);
    let mut p = format!(
        "Join the {} challenge {slug}: {}.\nMy GitHub login is {LOGIN}.\n\n",
        one_line(&cfg.title),
        title_phrase(c)
    );
    // A private repository is never named: its fork line could only be wrong for a stranger.
    match cfg.repo.as_deref().filter(|_| cfg.public_repo) {
        Some(repo) => {
            let name = repo.split_once('/').map_or(repo, |(_, n)| n);
            p += &format!("In a new folder, run:\n  gh repo fork {repo} --clone\n  cd {name}\n");
        }
        None if !cfg.public_repo => p += &format!("{PRIVATE_REPO}\nIn your clone of it, run:\n"),
        None => p += "In your clone of the repository, run:\n",
    }
    for l in setup_lines(slug, cfg) {
        p += &format!("  {l}\n");
    }
    p += &format!(
        "\nRead AGENT.md and challenges/{slug}/PROMPT.md; their rules are required.\nJudge every attempt with `cb score {slug}` and tell me the result.\nOpen a pull request (`cb submit`) only when I say."
    );
    Some(p)
}

/// The "By hand" commands, one per line: set up (`<join> <slug>`, or the setup lines, the
/// branch and `cb work <slug>`), `cb score <slug>`, `cb submit <slug> --summary "…"`. None for
/// in-place and research challenges.
///
/// Every line pastes into bash and into an interactive zsh as it is: no `#` (not a comment
/// in an interactive zsh), no `<` or `>` (redirections).
pub(crate) fn by_hand(c: &Value, cfg: &SiteConfig) -> Option<Vec<String>> {
    if !is_patch(c) {
        return None;
    }
    let slug = str_of(&c["slug"]);
    let mut out = setup_lines(slug, cfg);
    if cfg.join.is_none() {
        // The join script makes the branch; without one, it is made here, before `cb work`.
        let at = out.len() - 1;
        out.insert(at, BRANCH_LINE.to_string());
    }
    out.extend([
        format!("cb score {slug}"),
        format!("cb submit {slug} --summary \"what you changed\""),
    ]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cfg() -> SiteConfig {
        super::super::config::parse(crate::pages::fixture::FIXTURE_SITE_TOML).unwrap()
    }

    fn lms() -> Value {
        json!({"slug": "aiken-lms", "submission_mode": "patch", "state": "open",
            "display": {"title": "LMS signatures in Plutus V3"}, "context": {"agent_prompt": ""}})
    }

    #[test]
    fn generated_prompt_matches_the_template() {
        let mut cfg = cfg();
        cfg.join = Some("scripts/join.sh".into());
        assert_eq!(
            generated(&lms(), &cfg).unwrap(),
            "Join the Cardano post-quantum challenges challenge aiken-lms: LMS signatures in Plutus V3.
My GitHub login is <your-github-login>.

In a new folder, run:
  gh repo fork Ryun1/cardano-pq-challenges --clone
  cd cardano-pq-challenges
  scripts/join.sh aiken-lms

Read AGENT.md and challenges/aiken-lms/PROMPT.md; their rules are required.
Judge every attempt with `cb score aiken-lms` and tell me the result.
Open a pull request (`cb submit`) only when I say."
        );
        assert_eq!(
            by_hand(&lms(), &cfg).unwrap(),
            [
                "scripts/join.sh aiken-lms",
                "cb score aiken-lms",
                "cb submit aiken-lms --summary \"what you changed\""
            ]
        );
        // The first letter is lower-cased unless the first word is an acronym or a name; a
        // title's own full stop is not doubled.
        for (t, want) in [
            (
                "Sorting networks for 8 inputs.",
                "sorting networks for 8 inputs",
            ),
            ("OpenVM guest cycles", "OpenVM guest cycles"),
            ("A", "a"),
        ] {
            let c = json!({"slug": "s", "submission_mode": "patch", "display": {"title": t}});
            let p = generated(&c, &cfg).unwrap();
            assert!(
                p.starts_with(&format!(
                    "Join the Cardano post-quantum challenges challenge s: {want}.\n"
                )),
                "{p}"
            );
        }
    }

    #[test]
    fn generated_prompt_without_join_uses_setup_and_cb_work() {
        let cfg = cfg();
        let p = generated(&lms(), &cfg).unwrap();
        assert!(
            p.contains("  cd cardano-pq-challenges\n  scripts/get-cb.sh\n  export PATH=\"$PWD/bin:$PATH\"\n  cb work aiken-lms\n\nRead AGENT.md"),
            "{p}"
        );
        assert!(!p.contains("join.sh"));
        assert_eq!(
            by_hand(&lms(), &cfg).unwrap(),
            [
                "scripts/get-cb.sh",
                "export PATH=\"$PWD/bin:$PATH\"",
                BRANCH_LINE,
                "cb work aiken-lms",
                "cb score aiken-lms",
                "cb submit aiken-lms --summary \"what you changed\""
            ]
        );
    }

    #[test]
    fn generated_prompt_for_a_private_repo_never_names_it() {
        for join in [None, Some("scripts/join.sh".to_string())] {
            let mut cfg = cfg();
            cfg.public_repo = false;
            cfg.join = join;
            let p = generated(&lms(), &cfg).unwrap();
            assert!(
                p.contains(&format!(
                    "\n\n{PRIVATE_REPO}\nIn your clone of it, run:\n  "
                )),
                "{p}"
            );
            assert!(!p.contains("Ryun1") && !p.contains("gh repo fork") && !p.contains("cd "));
            assert!(!by_hand(&lms(), &cfg)
                .unwrap()
                .iter()
                .any(|l| l.contains("Ryun1")));
        }
    }

    #[test]
    fn agent_prompt_override_wins() {
        let mut c = lms();
        c["context"]["agent_prompt"] = "Join the challenge.\nRead PROMPT.md.".into();
        assert_eq!(
            generated(&c, &cfg()).unwrap(),
            "Join the challenge.\nRead PROMPT.md."
        );
        // The by-hand commands are still cb's.
        assert_eq!(by_hand(&c, &cfg()).unwrap().len(), 6);
    }

    #[test]
    fn in_place_and_research_have_no_generated_prompt() {
        let mut c = lms();
        c["context"]["agent_prompt"] = "Go.".into();
        for (k, v) in [("submission_mode", "inplace"), ("type", "research")] {
            let mut c = c.clone();
            c[k] = v.into();
            if k == "type" {
                c["submission_mode"] = Value::Null;
            }
            assert_eq!(generated(&c, &cfg()), None, "{c}");
            assert_eq!(by_hand(&c, &cfg()), None, "{c}");
        }
        // A research challenge never enters this way, whatever its mode says.
        let mut r = lms();
        r["type"] = "research".into();
        assert_eq!(generated(&r, &cfg()), None);
    }

    /// Every `cb` line parses against the real CLI (`crate::Cli`), and nothing a Copy button
    /// copies holds `#`, `<` or `>`.
    #[test]
    fn by_hand_commands_are_true_of_this_cb() {
        use clap::Parser;
        for join in [None, Some("scripts/join.sh".to_string())] {
            let mut cfg = cfg();
            cfg.join = join;
            let lines = by_hand(&lms(), &cfg).unwrap();
            for l in &lines {
                assert!(!l.contains(['#', '<', '>']), "{l:?}");
            }
            let cb: Vec<&String> = lines.iter().filter(|l| l.starts_with("cb ")).collect();
            assert!(cb.len() >= 2, "{cb:?}");
            for line in cb {
                let words = shell_words(line);
                if let Err(e) = crate::Cli::try_parse_from(&words) {
                    panic!("{line:?} does not parse: {e}");
                }
            }
        }
        assert!(crate::Cli::try_parse_from(["cb", "submit", "x", "--nope"]).is_err());
    }

    /// Each by-hand block is a script `bash -n` and `zsh -n` accept.
    #[test]
    fn by_hand_parses_in_bash_and_zsh() {
        for join in [None, Some("scripts/join.sh".to_string())] {
            let mut cfg = cfg();
            cfg.join = join;
            let block = by_hand(&lms(), &cfg).unwrap().join("\n");
            for shell in ["/bin/bash", "/bin/zsh"] {
                if !std::path::Path::new(shell).exists() {
                    assert!(
                        !(shell.ends_with("zsh")
                            && std::env::var("CB_REQUIRE_ZSH").as_deref() == Ok("1")),
                        "CB_REQUIRE_ZSH=1 but {shell} is not installed"
                    );
                    continue;
                }
                let dir = crate::paths::scratch("prompt-sh-n");
                std::fs::create_dir_all(&dir).unwrap();
                let f = dir.join("by-hand.sh");
                std::fs::write(&f, format!("{block}\n")).unwrap();
                let out = std::process::Command::new(shell)
                    .arg("-n")
                    .arg(&f)
                    .output()
                    .unwrap();
                let _ = std::fs::remove_dir_all(&dir);
                assert!(
                    out.status.success(),
                    "{shell} -n:\n{block}\n{}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }

    /// A command line split as a POSIX shell would split these (words, `"…"` quoting).
    fn shell_words(line: &str) -> Vec<String> {
        let (mut out, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
        for ch in line.chars() {
            match ch {
                '"' => (quoted, any) = (!quoted, true),
                c if c.is_whitespace() && !quoted => {
                    if any {
                        out.push(std::mem::take(&mut word));
                    }
                    any = false;
                }
                c => (word, any) = (word + &c.to_string(), true),
            }
        }
        assert!(!quoted, "unbalanced quote in {line:?}");
        if any {
            out.push(word);
        }
        out
    }
}
