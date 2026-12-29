//! The gate for patch-mode challenges. Trusted: it reads the PR head only through git objects and
//! never executes anything from it. A submission adds exactly one file,
//! `<root>/<slug>/submissions/<id>.patch`, which applies to the challenge's baseline.

use crate::challenge::Spec;
use crate::patch;
use crate::paths;
use crate::pipeline::{self, esc, Gate};
use std::path::Path;

/// Applies the patch-mode rules to `base..head` (`base` is the merge-base; `main` is the tip
/// the PR targets), collecting every refusal into `g.errors`. A PR cut from an old commit of
/// main sees only the merge-base in its diff, so the landed patches are read at both
/// revisions. On success the patched tree is at `out/<root>/<slug>/candidate/`.
#[allow(clippy::too_many_arguments)]
pub fn check(
    g: &mut Gate,
    repo: &Path,
    root: &str,
    slug: &str,
    spec: &Spec,
    base: &str,
    main: &str,
    head: &str,
    actor: Option<&str>,
    out: &Path,
) {
    let Some(sub) = spec.patch_mode() else {
        g.errors
            .push("not a patch-mode challenge (no [submissions])".into());
        return;
    };
    let dir = format!("{root}/{slug}/submissions/");

    // 1. Exactly one added file, <dir><id>.patch.
    let id = match added_patch(repo, &dir, base, head) {
        Ok(id) => Some(id),
        Err(e) => {
            g.errors.push(e);
            None
        }
    };
    // 2. The challenge is open.
    if spec.challenge.status != "open" {
        g.errors.push(format!(
            "challenge status is {:?}, not open",
            spec.challenge.status
        ));
    }
    let Some(id) = id else { return };

    // 3. A well-formed id, owned by the PR author.
    let well_formed = patch::is_id(&id);
    if patch::is_reserved(&id) {
        g.errors.push(format!(
            "submission id \"{}\" is reserved: `baseline` and `record` name starting points, not submissions",
            esc(&id)
        ));
    } else if well_formed {
        g.submission = Some(id.clone());
    } else {
        g.errors.push(format!(
            "submission id \"{}\": an id is 3-63 characters of a-z, 0-9 and -, starting with a letter or digit",
            esc(&id)
        ));
    }
    if let Some(actor) = actor {
        if !patch::id_belongs_to(&id, actor) {
            g.errors.push(format!(
                "submission id \"{}\" must start with `{}-` (the PR author's login)",
                esc(&id),
                esc(&actor.to_lowercase())
            ));
        }
    }
    // The patches landed at the merge-base and at main's tip: a PR cut from an old commit
    // of main does not see, in its own diff, what landed after it.
    let landed = match (landed(repo, base, &dir), landed(repo, main, &dir)) {
        (Ok(mut at_base), Ok(at_main)) => {
            for l in at_main {
                if !at_base.contains(&l) {
                    at_base.push(l);
                }
            }
            Some(at_base)
        }
        (Err(e), _) | (_, Err(e)) => {
            g.errors.push(e);
            None
        }
    };
    // 4. The id is unused: not landed on main (rule 1 already holds it is not at the
    // merge-base), and no verdict for it. results.jsonl is append-only and the checkout is
    // main, which descends from the merge-base, so this sees every entry the merge-base has.
    let landed_on_main = landed.iter().flatten().any(|(other, _)| *other == id);
    if landed_on_main {
        g.errors.push(format!(
            "submission id \"{}\" is already used (already landed on main); choose a new id",
            esc(&id)
        ));
    }
    match pipeline::read_results(&repo.join(root), slug) {
        Ok(results) => {
            if results
                .iter()
                .any(|r| r["submission"] == id.as_str() && r["stage"] == "promotion")
                && !landed_on_main
            {
                g.errors.push(format!(
                    "submission id \"{}\" is already used; choose a new id",
                    esc(&id)
                ));
            }
        }
        Err(e) => g.errors.push(e),
    }
    // Every later rule reads git objects by path: only a well-formed id gets that far.
    let Some(landed) = landed.filter(|_| well_formed) else {
        return;
    };
    let path = format!("{dir}{id}.patch");

    // 5. A regular file within max_patch_bytes, checked before the blob is read.
    let sha = match patch_blob(repo, head, &path, sub.max_patch_bytes) {
        Ok(sha) => sha,
        Err(e) => {
            g.errors.push(e);
            return;
        }
    };
    let bytes = match pipeline::git(repo, &["cat-file", "blob", &sha]) {
        Ok(b) => b,
        Err(e) => {
            g.errors.push(e);
            return;
        }
    };
    g.patch_sha = Some(sha);

    // 6. Header, paths, apply, tree size, differs from baseline.
    let challenge_dir = repo.join(root).join(slug);
    let _ = std::fs::remove_dir_all(out);
    let tree = out
        .join(root)
        .join(slug)
        .join(spec.candidate_dir().unwrap_or("candidate"));
    let p = match patch::materialise(&challenge_dir, spec, &bytes, &tree) {
        Ok(p) => p,
        Err(errs) => {
            g.errors.extend(errs.iter().map(|e| esc(e)));
            return;
        }
    };
    g.declaration = Some(p.header.json());
    let refuse = |g: &mut Gate, e: String| {
        g.errors.push(e);
        let _ = std::fs::remove_dir_all(&tree);
    };

    // 7. Builds-on names baseline or a patch landed at the merge-base or on main.
    if let Some(e) = builds_on_refusal(&p.header.builds_on, landed.iter().map(|(id, _)| id), &dir) {
        g.errors.push(e);
    }

    // 8. The patched tree differs from every patch landed at the merge-base or on main.
    let mine = match patch::tree_id(&tree) {
        Ok(t) => t,
        Err(e) => return refuse(g, e),
    };
    g.tree = Some(mine.clone());
    for (other, blob) in &landed {
        match landed_tree(repo, &challenge_dir, spec, blob) {
            Ok(t) if t == mine => g.errors.push(duplicate_refusal(other)),
            Ok(_) => {}
            Err(e) => eprintln!(
                "warning: landed submission \"{}\" skipped: {}",
                esc(other),
                esc(&e)
            ),
        }
    }
    if !g.errors.is_empty() {
        let _ = std::fs::remove_dir_all(&tree);
    }
}

/// Rule 7's refusal, if `builds_on` is neither `baseline` nor one of the `landed` ids in `dir`.
pub(crate) fn builds_on_refusal<'a>(
    builds_on: &str,
    mut landed: impl Iterator<Item = &'a String>,
    dir: &str,
) -> Option<String> {
    (builds_on != "baseline" && !(patch::is_id(builds_on) && landed.any(|id| id == builds_on)))
        .then(|| {
            format!(
                "Builds-on \"{}\": not `baseline` and not a landed submission in {dir}",
                esc(builds_on)
            )
        })
}

/// Rule 8's refusal: the patched tree equals landed submission `other`'s.
pub(crate) fn duplicate_refusal(other: &str) -> String {
    format!(
        "the patched tree is identical to landed submission \"{}\"",
        esc(other)
    )
}

/// Rule 1: the diff is exactly one entry, an added `<dir><id>.patch`. Returns the id.
fn added_patch(repo: &Path, dir: &str, base: &str, head: &str) -> Result<String, String> {
    let raw = pipeline::git(
        repo,
        &["diff", "--name-status", "-z", "--no-renames", base, head],
    )?;
    // `S\0path\0` pairs.
    let toks: Vec<String> = raw
        .split(|b| *b == 0)
        .filter(|t| !t.is_empty())
        .map(|t| String::from_utf8_lossy(t).into_owned())
        .collect();
    let entries: Vec<(&str, &str)> = toks
        .chunks(2)
        .map(|c| (c[0].as_str(), c.get(1).map_or("", String::as_str)))
        .collect();
    let id_of = |path: &str| {
        path.strip_prefix(dir)
            .and_then(|r| r.strip_suffix(".patch"))
            .filter(|id| !id.is_empty() && !id.contains('/'))
            .map(str::to_string)
    };
    match entries[..] {
        [("A", path)] if let Some(id) = id_of(path) => Ok(id),
        _ => {
            // List everything but the one added patch, if there is exactly one.
            let added = |(s, p): &&(&str, &str)| *s == "A" && id_of(p).is_some();
            let one_added = entries.iter().filter(added).count() == 1;
            let others: Vec<String> = entries
                .iter()
                .filter(|e| !(one_added && added(e)))
                .map(|(_, p)| esc(p))
                .collect();
            Err(format!(
                "a submission adds exactly one file, {dir}<id>.patch; this PR also changes: {}",
                others.join(", ")
            ))
        }
    }
}

/// Rule 5: the blob id of `path` at `head`, if it is mode 100644 and at most `max` bytes.
fn patch_blob(repo: &Path, head: &str, path: &str, max: u64) -> Result<String, String> {
    let listing = pipeline::git(repo, &["ls-tree", "-l", "-z", head, "--", path])?;
    let entry = listing
        .split(|b| *b == 0)
        .map(String::from_utf8_lossy)
        .find(|e| e.split_once('\t').is_some_and(|(_, p)| p == path))
        .ok_or_else(|| format!("{path}: not in the PR head"))?;
    let meta: Vec<&str> = entry
        .split('\t')
        .next()
        .unwrap_or("")
        .split_whitespace()
        .collect();
    let (mode, kind, sha, size) = match meta[..] {
        [m, k, s, n] => (m, k, s, n),
        _ => return Err(format!("{path}: unreadable tree entry")),
    };
    if mode != "100644" || kind != "blob" {
        return Err(format!(
            "{path}: mode {mode}; a patch file is a regular file (100644)"
        ));
    }
    let size: u64 = size
        .parse()
        .map_err(|_| format!("{path}: unreadable size {size:?}"))?;
    if size > max {
        return Err(format!(
            "the patch is {size} bytes, over max_patch_bytes ({max})"
        ));
    }
    Ok(sha.to_string())
}

/// The `(id, blob)` of every `<dir><id>.patch` regular file at `rev`.
fn landed(repo: &Path, rev: &str, dir: &str) -> Result<Vec<(String, String)>, String> {
    let listing = pipeline::git(repo, &["ls-tree", "-z", rev, "--", dir])?;
    Ok(listing
        .split(|b| *b == 0)
        .filter_map(|e| {
            let e = String::from_utf8_lossy(e);
            let (meta, path) = e.split_once('\t')?;
            let id = path.strip_prefix(dir)?.strip_suffix(".patch")?;
            match meta.split_whitespace().collect::<Vec<_>>()[..] {
                ["100644", "blob", sha] => Some((id.to_string(), sha.to_string())),
                _ => None,
            }
        })
        .collect())
}

/// `tree_id` of a landed patch applied to the challenge's baseline.
fn landed_tree(
    repo: &Path,
    challenge_dir: &Path,
    spec: &Spec,
    blob: &str,
) -> Result<String, String> {
    let bytes = pipeline::git(repo, &["cat-file", "blob", blob])?;
    let tmp = paths::scratch("landed");
    let id = patch::materialise(challenge_dir, spec, &bytes, &tmp)
        .map_err(|e| e.join("; "))
        .and_then(|_| patch::tree_id(&tmp));
    let _ = std::fs::remove_dir_all(&tmp);
    id
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::paths;
    use crate::pipeline::{self, git_str, tests::sh};
    use std::path::{Path, PathBuf};

    /// The Task 2 `OK` patch: answer 50 -> 40.
    pub(crate) const P40: &str = "Challenge: toy\nBuilds-on: baseline\nModel: m1\nSummary: lower the answer\n\nnotes here\n\ndiff --git a/answer b/answer\n--- a/answer\n+++ b/answer\n@@ -1 +1 @@\n-50\n+40\n";

    /// A git repo holding only `challenges/toy/`, a patch-mode challenge with status `status`.
    pub(crate) fn repo_with_status(status: &str) -> PathBuf {
        let dir = paths::scratch("patch-repo");
        let ch = dir.join("challenges/toy");
        let spec = format!(
            r#"[challenge]
slug = "toy"
family = "resource"
direction = "minimise"
status = "{status}"
runner = "ubuntu-24.04"
[submissions]
mode = "patch"
base = "baseline"
editable = ["answer"]
max_patch_bytes = 600
max_tree_bytes = 64
[commands]
setup = "./setup.sh"
verify = "./verifier/run"
score = "./bench/run"
[objective]
expr = "value"
min_improvement_bips = 0
"#
        );
        let alice = P40
            .replace("+40", "+45")
            .replace("lower the answer", "a bit lower");
        let files: [(&str, &str); 7] = [
            ("challenge.toml", &spec),
            ("baseline/answer", "50\n"),
            ("setup.sh", "#!/usr/bin/env bash\ntrue\n"),
            ("verifier/run", "#!/usr/bin/env bash\nif [ \"$(cat candidate/answer)\" -le 100 ]; then echo '{\"ok\": true}'; else echo '{\"ok\": false}'; exit 1; fi\n"),
            ("bench/run", "#!/usr/bin/env bash\necho \"{\\\"metrics\\\": {\\\"value\\\": $(cat candidate/answer)}}\"\n"),
            ("submissions/alice-first.patch", &alice),
            ("results.jsonl", "{\"slug\": \"toy\", \"stage\": \"promotion\", \"status\": \"rejected\", \"submission\": \"alice-gone\"}\n"),
        ];
        for (path, text) in files {
            let path = ch.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        sh(
            &dir,
            "chmod +x challenges/toy/setup.sh challenges/toy/verifier/run challenges/toy/bench/run && git init -q -b main && git add -A && git commit -qm base",
        );
        dir
    }

    /// An open patch-mode challenge `toy` with one landed patch, `alice-first` (answer 45).
    pub(crate) fn patch_repo() -> PathBuf {
        repo_with_status("open")
    }

    /// Writes `files` on a detached head from main and commits; returns the commit.
    pub(crate) fn pr_owned(dir: &Path, files: &[(String, String)]) -> String {
        sh(dir, "git checkout -q --detach main");
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        sh(dir, "git add -A && git commit -qm pr");
        git_str(dir, &["rev-parse", "HEAD"]).unwrap()
    }

    pub(crate) fn pr(dir: &Path, files: &[(&str, &str)]) -> String {
        let owned: Vec<(String, String)> = files
            .iter()
            .map(|(p, t)| (p.to_string(), t.to_string()))
            .collect();
        pr_owned(dir, &owned)
    }

    /// Runs `script` on a detached head from main and commits; returns the commit.
    pub(crate) fn pr_script(dir: &Path, script: &str) -> String {
        pipeline::tests::head(dir, script)
    }

    #[test]
    fn gate_accepts_one_patch_and_exports_the_tree() {
        let dir = patch_repo();
        let h = pr(&dir, &[("challenges/toy/submissions/bob-lower.patch", P40)]);
        let out = paths::scratch("pg");
        let g = pipeline::gate_as(&dir, "challenges", "main", &h, &out, Some("Bob"));
        assert!(g.errors.is_empty(), "{:?}", g.errors);
        assert_eq!(g.mode.as_deref(), Some("patch"));
        assert_eq!(g.submission.as_deref(), Some("bob-lower"));
        assert_eq!(
            g.declaration.as_ref().unwrap()["summary"],
            "lower the answer"
        );
        assert_eq!(
            std::fs::read(out.join("challenges/toy/candidate/answer")).unwrap(),
            b"40\n"
        );
        assert_eq!(g.tree.as_deref().unwrap().len(), 40);
        assert_eq!(g.patch_sha.as_deref().unwrap().len(), 40);
        let j = g.json("main", &h);
        assert_eq!(j["mode"], "patch");
        assert_eq!(j["tree"], g.tree.as_deref().unwrap());
    }

    /// (name, files the PR writes, a substring of an expected error)
    type Case = (&'static str, Vec<(String, String)>, &'static str);

    #[test]
    fn gate_refusals_in_patch_mode() {
        let dir = patch_repo();
        let p = "challenges/toy/submissions";
        let cases: Vec<Case> = vec![
            (
                "second file",
                vec![
                    (format!("{p}/bob-a.patch"), P40.into()),
                    ("README.md".into(), "x".into()),
                ],
                "exactly one file",
            ),
            (
                "judge edit",
                vec![("challenges/toy/verifier/run".into(), "exit 0".into())],
                "exactly one file",
            ),
            (
                "modifies a landed patch",
                vec![(format!("{p}/alice-first.patch"), P40.into())],
                "exactly one file",
            ),
            (
                "wrong extension",
                vec![(format!("{p}/bob-a.diff"), P40.into())],
                "exactly one file",
            ),
            (
                "not the author's id",
                vec![(format!("{p}/carol-a.patch"), P40.into())],
                "bob-",
            ),
            (
                "bad id",
                vec![(format!("{p}/Bob_A.patch"), P40.into())],
                "id",
            ),
            (
                // Passes id_belongs_to("bob"), so only is_id can refuse it.
                "id too long",
                vec![(format!("{p}/bob-{}.patch", "a".repeat(70)), P40.into())],
                "an id is 3-63 characters",
            ),
            (
                "id reused after rejection",
                vec![(format!("{p}/alice-gone.patch"), P40.into())],
                "already used",
            ), // Review Focus 2 (actor alice)
            (
                "path outside editable",
                vec![(
                    format!("{p}/bob-a.patch"),
                    P40.replace("answer", "verifier"),
                )],
                "editable",
            ),
            (
                "duplicate tree",
                vec![(format!("{p}/bob-a.patch"), P40.replace("+40", "+45"))],
                "alice-first",
            ),
            (
                "same as baseline",
                vec![(format!("{p}/bob-a.patch"), P40.replace("+40", "+50"))],
                "baseline",
            ),
            (
                "unknown builds-on",
                vec![(
                    format!("{p}/bob-a.patch"),
                    P40.replace("Builds-on: baseline", "Builds-on: nobody-x"),
                )],
                "Builds-on",
            ),
            (
                "oversized patch",
                vec![(
                    format!("{p}/bob-a.patch"),
                    format!("{P40}{}", "\n".repeat(600)),
                )],
                "max_patch_bytes",
            ),
        ];
        for (name, files, needle) in cases {
            let actor = if name.starts_with("id reused") {
                "alice"
            } else {
                "bob"
            };
            let h = pr_owned(&dir, &files);
            let out = paths::scratch("pg");
            let g = pipeline::gate_as(&dir, "challenges", "main", &h, &out, Some(actor));
            assert!(
                g.errors.iter().any(|e| e.contains(needle)),
                "{name}: {:?}",
                g.errors
            );
            assert!(!out.join("challenges/toy/candidate").exists(), "{name}");
            eprintln!("{name}: {:?}", g.errors);
        }
    }

    #[test]
    fn a_patch_named_record_is_refused() {
        let dir = patch_repo();
        for name in ["record", "baseline"] {
            let files = vec![(
                format!("challenges/toy/submissions/{name}.patch"),
                P40.into(),
            )];
            let h = pr_owned(&dir, &files);
            let out = paths::scratch("pg-reserved");
            let g = pipeline::gate_as(&dir, "challenges", "main", &h, &out, None);
            assert!(
                g.errors.iter().any(|e| e.contains("reserved")),
                "{name}: {:?}",
                g.errors
            );
        }
    }

    #[test]
    fn gate_refuses_a_symlinked_patch_file_and_a_closed_challenge() {
        let dir = patch_repo();
        let h = pr_script(
            &dir,
            "ln -s ../verifier/run challenges/toy/submissions/bob-a.patch",
        );
        let g = pipeline::gate_as(
            &dir,
            "challenges",
            "main",
            &h,
            &paths::scratch("pg"),
            Some("bob"),
        );
        assert!(
            g.errors
                .iter()
                .any(|e| e.contains("mode 120000; a patch file is a regular file (100644)")),
            "{:?}",
            g.errors
        );
        assert!(g.patch_sha.is_none());
        let dir = repo_with_status("draft");
        let h = pr(&dir, &[("challenges/toy/submissions/bob-a.patch", P40)]);
        assert!(pipeline::gate_as(
            &dir,
            "challenges",
            "main",
            &h,
            &paths::scratch("pg"),
            Some("bob")
        )
        .errors
        .iter()
        .any(|e| e.contains("not open")));
    }

    #[test]
    fn an_id_prefix_shared_by_two_logins_is_accepted_for_either() {
        // "a-b-fast" passes for actor "a" and for actor "a-b"; authorship is recorded from the PR, not the name.
        let dir = patch_repo();
        let h = pr(&dir, &[("challenges/toy/submissions/a-b-fast.patch", P40)]);
        for actor in ["a", "a-b"] {
            let g = pipeline::gate_as(
                &dir,
                "challenges",
                "main",
                &h,
                &paths::scratch("pg"),
                Some(actor),
            );
            assert!(g.errors.is_empty(), "{actor}: {:?}", g.errors);
        }
    }

    #[test]
    fn the_in_place_path_never_runs_for_a_patch_mode_challenge() {
        // Editing baseline/ directly is not a submission, even though `answer` is editable.
        let dir = patch_repo();
        let h = pr(&dir, &[("challenges/toy/baseline/answer", "40\n")]);
        let out = paths::scratch("pg");
        let g = pipeline::gate(&dir, "challenges", "main", &h, &out);
        assert_eq!(g.mode.as_deref(), Some("patch"));
        assert!(
            g.errors.iter().any(|e| e.contains("exactly one file")),
            "{:?}",
            g.errors
        );
        assert!(!out.exists());
    }

    #[test]
    fn gate_refuses_a_patch_that_breaks_the_haskell_policy() {
        let dir = patch_repo();
        let ch = dir.join("challenges/toy");
        let toml = ch.join("challenge.toml");
        let text = std::fs::read_to_string(&toml)
            .unwrap()
            .replace(
                "editable = [\"answer\"]",
                "editable = [\"answer\", \"src/\"]",
            )
            .replace("max_tree_bytes = 64", "max_tree_bytes = 4096")
            .replace("[commands]", "[haskell]\nsrc = [\"src\"]\n[commands]");
        std::fs::write(&toml, text).unwrap();
        std::fs::create_dir_all(ch.join("baseline/src")).unwrap();
        std::fs::write(ch.join("baseline/src/M.hs"), "module M where\nx = 1\n").unwrap();
        sh(&dir, "git add -A && git commit -qm haskell");
        let patch = "Challenge: toy\nSummary: s\n\ndiff --git a/src/M.hs b/src/M.hs\n--- a/src/M.hs\n+++ b/src/M.hs\n@@ -1,2 +1,3 @@\n module M where\n+import System.IO.Unsafe\n x = 1\n";
        let h = pr(&dir, &[("challenges/toy/submissions/bob-io.patch", patch)]);
        let out = paths::scratch("pg");
        let g = pipeline::gate_as(&dir, "challenges", "main", &h, &out, Some("Bob"));
        assert!(
            g.errors
                .iter()
                .any(|e| e.starts_with("haskell policy: src/M.hs: ")),
            "{:?}",
            g.errors
        );
        assert!(!out.join("challenges/toy/candidate").exists());
    }

    /// A file name that would start a GitHub workflow command on its own log line.
    pub(crate) const HOSTILE: &str = "x\n::set-output name=slug::pwn";

    fn no_raw_line_breaks(errors: &[String]) {
        assert!(!errors.is_empty());
        assert!(
            errors
                .iter()
                .all(|e| !e.contains('\n') && !e.contains('\r')),
            "{errors:?}"
        );
    }

    #[test]
    fn hostile_paths_are_escaped_in_patch_mode_refusals() {
        let dir = patch_repo();
        let p = "challenges/toy/submissions";
        for files in [
            vec![(format!("{p}/{HOSTILE}"), P40.to_string())],
            vec![
                (format!("{p}/bob-a.patch"), P40.to_string()),
                (HOSTILE.to_string(), "x".to_string()),
            ],
            vec![(format!("{p}/bob-{HOSTILE}.patch"), P40.to_string())],
        ] {
            let h = pr_owned(&dir, &files);
            let g = pipeline::gate_as(
                &dir,
                "challenges",
                "main",
                &h,
                &paths::scratch("pg"),
                Some("bob"),
            );
            no_raw_line_breaks(&g.errors);
            assert!(
                g.errors.iter().any(|e| e.contains("x\\n::set-output")),
                "{:?}",
                g.errors
            );
            assert_eq!(g.submission, None);
        }
    }

    #[test]
    fn hostile_paths_are_escaped_in_in_place_refusals() {
        let dir = pipeline::tests::repo();
        for files in [
            vec![(
                format!("challenges/toy/candidate/{HOSTILE}"),
                "1\n".to_string(),
            )],
            vec![
                (
                    "challenges/toy/candidate/answer".to_string(),
                    "1\n".to_string(),
                ),
                (HOSTILE.to_string(), "x".to_string()),
            ],
            vec![(format!("challenges/{HOSTILE}/a"), "x".to_string())],
        ] {
            let h = pr_owned(&dir, &files);
            let g = pipeline::gate(&dir, "challenges", "main", &h, &paths::scratch("pg"));
            no_raw_line_breaks(&g.errors);
        }
    }

    #[test]
    fn without_an_actor_any_valid_id_is_accepted() {
        let dir = patch_repo();
        let h = pr(&dir, &[("challenges/toy/submissions/carol-a.patch", P40)]);
        let g = pipeline::gate(&dir, "challenges", "main", &h, &paths::scratch("pg"));
        assert!(g.errors.is_empty(), "{:?}", g.errors);
    }

    /// `patch_repo()` with `alice-fast` (answer 40) landed on main after the commit it
    /// returns, which a stale fork's PR is cut from.
    fn repo_with_a_later_landing() -> (PathBuf, String) {
        let dir = patch_repo();
        let old = git_str(&dir, &["rev-parse", "main"]).unwrap();
        std::fs::write(dir.join("challenges/toy/submissions/alice-fast.patch"), P40).unwrap();
        sh(&dir, "git add -A && git commit -qm 'land alice-fast'");
        (dir, old)
    }

    /// Commits `files` on a detached head from `from`, returns to main; returns the commit.
    fn stale_pr(dir: &Path, from: &str, files: &[(&str, &str)]) -> String {
        sh(dir, &format!("git checkout -q --detach {from}"));
        for (path, text) in files {
            std::fs::write(dir.join(path), text).unwrap();
        }
        sh(dir, "git add -A && git commit -qm stale-pr");
        let h = git_str(dir, &["rev-parse", "HEAD"]).unwrap();
        sh(dir, "git checkout -q main");
        h
    }

    fn gate_stale(dir: &Path, h: &str, actor: &str) -> pipeline::Gate {
        pipeline::gate_as(
            dir,
            "challenges",
            "main",
            h,
            &paths::scratch("pg"),
            Some(actor),
        )
    }

    #[test]
    fn a_stale_fork_cannot_copy_a_patch_landed_since_its_merge_base() {
        let (dir, old) = repo_with_a_later_landing();
        let h = stale_pr(
            &dir,
            &old,
            &[("challenges/toy/submissions/bob-copy.patch", P40)],
        );
        let g = gate_stale(&dir, &h, "bob");
        assert!(
            g.errors
                .iter()
                .any(|e| e.contains("identical to landed submission \"alice-fast\"")),
            "{:?}",
            g.errors
        );
    }

    #[test]
    fn a_stale_fork_cannot_re_add_an_id_landed_since_its_merge_base() {
        let (dir, old) = repo_with_a_later_landing();
        let other = P40.replace("+40", "+30");
        let h = stale_pr(
            &dir,
            &old,
            &[("challenges/toy/submissions/alice-fast.patch", &other)],
        );
        let g = gate_stale(&dir, &h, "alice");
        assert!(
            g.errors
                .iter()
                .any(|e| e.contains("already used") && e.contains("already landed on main")),
            "{:?}",
            g.errors
        );
    }

    #[test]
    fn a_stale_fork_with_a_new_patch_and_an_unused_id_passes() {
        let (dir, old) = repo_with_a_later_landing();
        let p = P40.replace("+40", "+30");
        let h = stale_pr(
            &dir,
            &old,
            &[("challenges/toy/submissions/bob-new.patch", &p)],
        );
        let g = gate_stale(&dir, &h, "bob");
        assert!(g.errors.is_empty(), "{:?}", g.errors);
    }

    #[test]
    fn builds_on_a_patch_landed_after_the_merge_base_is_accepted() {
        let (dir, old) = repo_with_a_later_landing();
        let p = P40
            .replace("+40", "+35")
            .replace("Builds-on: baseline", "Builds-on: alice-fast");
        let h = stale_pr(
            &dir,
            &old,
            &[("challenges/toy/submissions/bob-on.patch", &p)],
        );
        let g = gate_stale(&dir, &h, "bob");
        assert!(g.errors.is_empty(), "{:?}", g.errors);
        assert_eq!(g.declaration.unwrap()["builds_on"], "alice-fast");
    }

    #[test]
    fn gate_refuses_an_invisible_character_in_a_header_value() {
        let dir = patch_repo();
        let p = P40.replace("lower the answer", "lower \u{202E}rewsna eht");
        let h = pr(&dir, &[("challenges/toy/submissions/bob-a.patch", &p)]);
        let g = pipeline::gate_as(
            &dir,
            "challenges",
            "main",
            &h,
            &paths::scratch("pg"),
            Some("bob"),
        );
        assert!(
            g.errors.iter().any(|e| e.contains("U+202E")),
            "{:?}",
            g.errors
        );
        assert!(
            g.errors.iter().all(|e| !e.contains('\u{202E}')),
            "{:?}",
            g.errors
        );
    }

    #[test]
    fn builds_on_a_landed_patch_is_accepted() {
        let dir = patch_repo();
        let p = P40.replace("Builds-on: baseline", "Builds-on: alice-first");
        let h = pr(&dir, &[("challenges/toy/submissions/bob-a.patch", &p)]);
        let g = pipeline::gate_as(
            &dir,
            "challenges",
            "main",
            &h,
            &paths::scratch("pg"),
            Some("bob"),
        );
        assert!(g.errors.is_empty(), "{:?}", g.errors);
        assert_eq!(g.declaration.unwrap()["builds_on"], "alice-first");
    }
}
