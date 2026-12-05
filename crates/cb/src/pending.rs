//! The Accept drain's work list: landed patches with no verdict yet, in landing order.

use crate::challenge::Spec;
use crate::patch;
use crate::pipeline::{self, esc};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// `promotion`-stage `infra_failed` entries after which an undecided patch is stuck.
pub(crate) const STUCK_AFTER: usize = 3;

#[derive(Debug, Default, PartialEq)]
pub struct Pending {
    /// Landed, not decided, not stuck: the order the drain decides them in.
    pub pending: Vec<String>,
    /// Not decided, with `STUCK_AFTER` or more infra failures: left for a human.
    pub stuck: Vec<String>,
}

/// The landed patches of patch-mode challenge `root/slug` with no verdict, in landing order:
/// by the commit that first added each `submissions/<id>.patch`, ties by id; files not yet
/// committed come last. Only regular files named `<id>.patch` with a valid id count.
pub fn pending(root: &Path, slug: &str) -> Result<Pending, String> {
    let dir = root.join(slug);
    if Spec::load(&dir)?.patch_mode().is_none() {
        return Err(format!(
            "{}: not a patch-mode challenge (no [submissions])",
            esc(slug)
        ));
    }
    let results = pipeline::read_results(root, slug)?;
    let rank = landing_order(&dir)?;
    let mut landed = landed(&dir)?;
    landed.sort_by_key(|id| (rank.get(id).copied().unwrap_or(usize::MAX), id.clone()));
    let mut out = Pending::default();
    for id in landed {
        let promotion = |r: &&Value| r["stage"] == "promotion" && r["submission"] == id.as_str();
        let entries: Vec<&Value> = results.iter().filter(promotion).collect();
        let decided = entries.iter().any(|r| {
            matches!(
                r["status"].as_str(),
                Some("promoted" | "valid_not_promoted" | "rejected")
            )
        });
        let failures = entries
            .iter()
            .filter(|r| r["status"] == "infra_failed")
            .count();
        if !decided {
            let list = if failures >= STUCK_AFTER {
                &mut out.stuck
            } else {
                &mut out.pending
            };
            list.push(id);
        }
    }
    Ok(out)
}

/// The ids of the `submissions/<id>.patch` regular files in the working tree. Anything else
/// in the directory is ignored; a missing directory has none.
fn landed(dir: &Path) -> Result<Vec<String>, String> {
    let subs = dir.join("submissions");
    let entries = match std::fs::read_dir(&subs) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", subs.display())),
    };
    let mut ids = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", subs.display()))?;
        let Some(id) = entry.file_name().to_str().and_then(patch_id) else {
            continue;
        };
        let kind = entry
            .file_type()
            .map_err(|e| format!("{}: {e}", entry.path().display()))?;
        if kind.is_file() {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// `name` without `.patch`, if that is a valid submission id.
fn patch_id(name: &str) -> Option<String> {
    name.strip_suffix(".patch")
        .filter(|id| patch::is_id(id))
        .map(str::to_string)
}

/// For each id ever added as `submissions/<id>.patch`, the index of the first commit that
/// added it (oldest first). Git runs in `dir` and names the path relative to it, so a
/// relative `dir` is resolved once, by the OS. A shallow clone is refused: its history makes
/// every patch look added by one commit.
fn landing_order(dir: &Path) -> Result<HashMap<String, usize>, String> {
    if pipeline::git_str(dir, &["rev-parse", "--is-shallow-repository"])? == "true" {
        return Err(
            "the repository is a shallow clone, so the landing order is unknown: check out full history (actions/checkout `fetch-depth: 0`)"
                .into(),
        );
    }
    let log = pipeline::git(
        dir,
        &[
            "log",
            "--reverse",
            "--no-renames",
            "--diff-filter=A",
            "--relative",
            "--name-only",
            "-z",
            "--format=%x01",
            "--",
            "submissions",
        ],
    )?;
    let mut rank = HashMap::new();
    let mut commit = 0;
    // `-z`: each commit is a NUL-terminated \x01, then its NUL-terminated names (the first
    // after a newline). Names are raw bytes; one that is not a valid id is skipped.
    for token in log.split(|&b| b == 0) {
        let token = token.strip_prefix(b"\n").unwrap_or(token);
        if token == b"\x01" {
            commit += 1;
            continue;
        }
        let id = token
            .strip_prefix(b"submissions/")
            .and_then(|name| std::str::from_utf8(name).ok())
            .and_then(patch_id);
        if let Some(id) = id {
            rank.entry(id).or_insert(commit);
        }
    }
    Ok(rank)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patchgate::tests::{patch_repo, P40};
    use crate::pipeline::tests::{record_baseline, repo, sh};
    use serde_json::{json, Value};
    use std::path::PathBuf;

    /// Commits `submissions/<id>.patch` on main, setting the answer to `answer`.
    fn land(dir: &Path, id: &str, answer: u32) {
        let file = dir.join(format!("challenges/toy/submissions/{id}.patch"));
        std::fs::write(file, P40.replace("+40", &format!("+{answer}"))).unwrap();
        sh(dir, &format!("git add -A && git commit -qm 'land {id}'"));
    }

    /// Appends one line to toy's results.jsonl.
    fn append(root: &Path, entry: Value) {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .append(true)
            .open(root.join("toy/results.jsonl"))
            .and_then(|mut f| writeln!(f, "{entry}"))
            .unwrap();
    }

    /// `path` (absolute) as a path relative to the current directory.
    fn relative(path: &Path) -> PathBuf {
        let cwd = std::env::current_dir().unwrap();
        let mut rel = PathBuf::new();
        for _ in 1..cwd.components().count() {
            rel.push("..");
        }
        rel.join(path.strip_prefix("/").unwrap())
    }

    #[test]
    fn pending_lists_undecided_patches_in_landing_order() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        record_baseline(&root);
        land(&dir, "zed-early", 44);
        land(&dir, "bob-later", 43);
        land(&dir, "carl-stuck", 42); // one commit each, in this order
        let p = pending(&root, "toy").unwrap();
        assert_eq!(
            p.pending,
            ["alice-first", "zed-early", "bob-later", "carl-stuck"]
        );
        append(
            &root,
            json!({"stage": "promotion", "status": "valid_not_promoted", "submission": "zed-early"}),
        );
        append(
            &root,
            json!({"stage": "pr", "status": "valid_claim_better", "submission": "bob-later"}),
        );
        for _ in 0..3 {
            append(
                &root,
                json!({"stage": "promotion", "status": "infra_failed", "submission": "carl-stuck"}),
            );
        }
        let p = pending(&root, "toy").unwrap();
        assert_eq!(p.pending, ["alice-first", "bob-later"]);
        assert_eq!(p.stuck, ["carl-stuck"]);
    }

    #[test]
    fn pending_ties_by_name_and_puts_uncommitted_files_last() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let subs = root.join("toy/submissions");
        std::fs::write(subs.join("zoe-one.patch"), P40).unwrap();
        std::fs::write(subs.join("bea-one.patch"), P40).unwrap();
        sh(&dir, "git add -A && git commit -qm both");
        std::fs::write(subs.join("yan-local.patch"), P40).unwrap();
        std::fs::write(subs.join("abe-local.patch"), P40).unwrap();
        let p = pending(&root, "toy").unwrap();
        assert_eq!(
            p.pending,
            [
                "alice-first",
                "bea-one",
                "zoe-one",
                "abe-local",
                "yan-local"
            ]
        );
    }

    #[test]
    fn pending_counts_decisions_and_infra_failures_per_id() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        for id in ["dan-promo", "eve-reject", "fay-twice", "gus-saved"] {
            land(&dir, id, 41);
        }
        let promo = |id: &str, status: &str| json!({"stage": "promotion", "status": status, "submission": id});
        append(&root, promo("dan-promo", "promoted"));
        append(&root, promo("eve-reject", "rejected"));
        for _ in 0..2 {
            append(&root, promo("fay-twice", "infra_failed"));
        }
        // Infra failures under another stage or another id do not count.
        append(
            &root,
            json!({"stage": "pr", "status": "infra_failed", "submission": "fay-twice"}),
        );
        append(&root, promo("fay-twicex", "infra_failed"));
        // Three failures and then a verdict: decided, not stuck.
        for _ in 0..3 {
            append(&root, promo("gus-saved", "infra_failed"));
        }
        append(&root, promo("gus-saved", "valid_not_promoted"));
        let p = pending(&root, "toy").unwrap();
        assert_eq!(p.pending, ["alice-first", "fay-twice"]);
        assert!(p.stuck.is_empty(), "{:?}", p.stuck);
    }

    #[test]
    fn pending_ignores_other_files_in_submissions() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let subs = root.join("toy/submissions");
        std::fs::write(subs.join("README.md"), "hi\n").unwrap();
        std::fs::write(subs.join("Bad_Name.patch"), P40).unwrap();
        std::fs::write(subs.join("ab.patch"), P40).unwrap();
        std::fs::write(subs.join("bob-x.diff"), P40).unwrap();
        std::fs::write(subs.join("we\nird-$(touch pwned).patch"), P40).unwrap();
        std::fs::write(subs.join("odd-\u{1b}[0m.patch"), P40).unwrap();
        std::fs::create_dir_all(subs.join("dir-like.patch")).unwrap();
        std::fs::write(subs.join("dir-like.patch/x"), "x").unwrap();
        std::os::unix::fs::symlink("alice-first.patch", subs.join("sym-link.patch")).unwrap();
        sh(&dir, "git add -A && git commit -qm junk");
        land(&dir, "hal-after", 41);
        let p = pending(&root, "toy").unwrap();
        assert_eq!(p.pending, ["alice-first", "hal-after"]);
        assert!(!dir.join("challenges/toy/submissions/pwned").exists());
        assert!(!dir.join("pwned").exists());
    }

    #[test]
    fn pending_works_with_a_relative_root() {
        let dir = patch_repo();
        land(&dir, "bob-later", 43);
        let root = relative(&dir.join("challenges"));
        assert!(root.is_relative());
        let p = pending(&root, "toy").unwrap();
        assert_eq!(p.pending, ["alice-first", "bob-later"]);
    }

    #[test]
    fn pending_refuses_a_shallow_clone() {
        let dir = patch_repo();
        land(&dir, "bob-later", 43);
        let clone = crate::paths::scratch("shallow");
        sh(
            &dir,
            &format!(
                "git clone -q --depth 1 file://{} {}",
                dir.display(),
                clone.display()
            ),
        );
        let e = pending(&clone.join("challenges"), "toy").unwrap_err();
        assert!(e.contains("shallow") && e.contains("fetch-depth: 0"), "{e}");
    }

    #[test]
    fn pending_refuses_a_challenge_not_in_patch_mode() {
        let dir = repo();
        let e = pending(&dir.join("challenges"), "toy").unwrap_err();
        assert!(e.contains("not a patch-mode challenge"), "{e}");
    }
}
