//! `cb submit`: from the edits in `work/<slug>/` to an open pull request. It writes
//! `submissions/<id>.patch` (as `cb patch`), scores it (as `cb score --patch`), commits only
//! that file, pushes the branch to `origin` and opens the PR with `gh`.

use crate::patch;
use crate::pipeline::{self, esc, git, git_str};
use crate::workdir::{self, PatchArgs};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

pub struct SubmitArgs<'a> {
    pub summary: &'a str,
    pub model: Option<&'a str>,
    pub harness: Option<&'a str>,
    /// The submission id; default: the current branch. A different id starts a new branch
    /// from upstream `main`.
    pub id: Option<&'a str>,
    /// Stop after scoring: nothing is committed, pushed or opened.
    pub no_pr: bool,
}

/// The participant's GitHub login, lower-cased: `CB_LOGIN` when set (tests use it), otherwise
/// `gh api user --jq .login`.
fn login() -> Result<String, String> {
    let login = match std::env::var("CB_LOGIN") {
        Ok(l) if !l.trim().is_empty() => l,
        _ => {
            let out = Command::new("gh")
                .args(["api", "user", "--jq", ".login"])
                .output()
                .map_err(|e| format!("gh: {e}; install the GitHub CLI and run `gh auth login`"))?;
            if !out.status.success() {
                return Err(format!(
                    "`gh api user` failed (run `gh auth login`): {}",
                    esc(String::from_utf8_lossy(&out.stderr).trim())
                ));
            }
            String::from_utf8_lossy(&out.stdout).into_owned()
        }
    };
    let login = login.trim().to_lowercase();
    if login.is_empty() {
        return Err("`gh api user` printed no login".into());
    }
    Ok(login)
}

/// `owner/name` from a GitHub remote URL (`https://github.com/o/n.git`, `git@github.com:o/n`).
fn owner_name(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    let parts: Vec<&str> = url.rsplit(['/', ':']).take(2).collect();
    match parts[..] {
        [name, owner] => format!("{owner}/{name}"),
        _ => url.to_string(),
    }
}

/// `cb submit` in the git checkout `repo` (its top level), for the challenge `root/slug`.
/// The steps and their order are in `docs/pipeline.md`, "cb submit". A refusal before the
/// commit commits and pushes nothing; if `--id` had already switched to a new branch, it says
/// so and how to go back. A failure after the commit says what is left to run.
pub fn submit(repo: &Path, root: &Path, slug: &str, a: &SubmitArgs) -> Result<(), String> {
    let step = |s: &str| println!("✓ {s}");
    let repo = repo
        .canonicalize()
        .map_err(|e| format!("{}: {e}", repo.display()))?;
    let root = root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", root.display()))?;
    let root_rel = root
        .strip_prefix(&repo)
        .map_err(|_| format!("{} is not inside {}", root.display(), repo.display()))?;
    if !crate::paths::is_canonical(slug) || slug.contains('/') {
        return Err(format!("`{}` is not a challenge slug", esc(slug)));
    }

    // 1-2. The branch and the id. On main, nothing else is looked at.
    let branch = git_str(&repo, &["symbolic-ref", "--short", "HEAD"])
        .map_err(|_| "not on a branch (detached HEAD): switch to your submission branch first")?;
    if branch == "main" || branch == "master" {
        return Err(format!(
            "you are on `{branch}`; submit from a branch named after the submission id \
             (`git switch -c <login>-<name>`, or scripts/join.sh)"
        ));
    }
    let id = a.id.unwrap_or(&branch);
    if !patch::is_id(id) {
        let from = if a.id.is_some() {
            "--id"
        } else {
            "the branch name"
        };
        return Err(format!(
            "{from} `{}` is not a submission id (`[a-z0-9][a-z0-9-]{{2,62}}`); pass --id <login>-<name>",
            esc(id)
        ));
    }
    let login = login()?;
    if !patch::id_belongs_to(id, &login) {
        return Err(format!(
            "submission id \"{id}\" must start with `{}-` (your GitHub login)",
            esc(&login)
        ));
    }
    step(&format!("id {id} (GitHub login {})", esc(&login)));

    // 3. Uncommitted edits to tracked files would ride along in the commit or be lost.
    let dirty = git_str(&repo, &["status", "--porcelain", "--untracked-files=no"])?;
    if !dirty.is_empty() {
        let files: Vec<String> = dirty.lines().map(|l| format!("  {}", esc(l))).collect();
        return Err(format!(
            "uncommitted changes to tracked files; commit or stash them first:\n{}",
            files.join("\n")
        ));
    }

    // `cb submit` has no --builds-on: work/<slug>/ and work/<slug>.from must both exist, and
    // this is checked before any branch switch.
    workdir::require_work(&root, slug)?;

    let remotes = git_str(&repo, &["remote"])?;
    let remote = if remotes.lines().any(|r| r == "upstream") {
        "upstream"
    } else {
        "origin"
    };
    let upstream_main = format!("{remote}/main");
    let mut fetched = false;
    let mut fetch = || -> Result<(), String> {
        if !fetched {
            git(&repo, &["fetch", "-q", remote, "main"])?;
            fetched = true;
        }
        Ok(())
    };

    // 4. A new attempt starts a new branch from upstream main; work/ is ignored, so the
    // edits carry over.
    let switched = id != branch;
    if switched {
        // An existing local branch is the user's to continue, never to replace: refuse before
        // anything is deleted or switched.
        let local = format!("refs/heads/{id}");
        if git(&repo, &["rev-parse", "--verify", "--quiet", &local]).is_ok() {
            return Err(format!(
                "branch {id} already exists: `git switch {id}` to continue it, or pick another --id"
            ));
        }
        fetch()?;
        // The old branch's own patch, if uncommitted (left by --no-pr or a refusal), is
        // untracked and would follow to the new branch, where `cb patch` would count it as
        // landed and refuse the same tree as a duplicate. A committed one stays with its branch.
        if patch::is_id(&branch) {
            let old = root_rel
                .join(slug)
                .join("submissions")
                .join(format!("{branch}.patch"));
            let old_str = old.to_string_lossy().into_owned();
            let committed = git(&repo, &["cat-file", "-e", &format!("HEAD:{old_str}")]).is_ok();
            let file = repo.join(&old);
            if !committed && std::fs::symlink_metadata(&file).is_ok() {
                std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
                step(&format!(
                    "removed the uncommitted {old_str} of branch {branch}"
                ));
            }
        }
        git(&repo, &["switch", "-q", "-c", id, &upstream_main])?;
        step(&format!("switched to new branch {id} from {upstream_main}"));
    }

    // 5-10, up to the commit. A refusal here after a switch says where the user now is.
    let committed = (|| -> Result<bool, String> {
        // 5. A committed patch means the id is used; an uncommitted one is from an earlier run.
        let rel = root_rel
            .join(slug)
            .join("submissions")
            .join(format!("{id}.patch"));
        let rel_str = rel.to_string_lossy().into_owned();
        if git(&repo, &["cat-file", "-e", &format!("HEAD:{rel_str}")]).is_ok() {
            return Err(format!(
                "this id is used: {rel_str} is already committed; pass `--id {}-<new-name>` \
             for a new attempt",
                esc(&login)
            ));
        }
        let file = repo.join(&rel);
        if std::fs::symlink_metadata(&file).is_ok() {
            std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            step(&format!(
                "removed the uncommitted {rel_str} from an earlier run"
            ));
        }

        // 6. The patch.
        let (file, listed) = workdir::write_patch_listed(
            &root,
            slug,
            &PatchArgs {
                id,
                summary: a.summary,
                builds_on: None,
                model: a.model,
                harness: a.harness,
                notes: None,
                work: None,
            },
        )?;
        step(&format!("wrote {rel_str}, which carries:"));
        for line in listed {
            println!("    {line}");
        }

        // 7. Score it as `cb score --patch` does.
        let tree = pipeline::patched_tree(&root, slug, &file)?;
        let scored = pipeline::score(&root, slug, pipeline::Source::Tree(&tree), false, None);
        let _ = std::fs::remove_dir_all(&tree);
        let v = scored?;
        let out = repo.join("score.json");
        std::fs::write(&out, serde_json::to_string_pretty(&v).unwrap() + "\n")
            .map_err(|e| format!("{}: {e}", out.display()))?;
        let status = v["status"].as_str().unwrap_or("?");
        if status != "valid" {
            return Err(format!(
                "scored {}: {}; {rel_str} is left uncommitted (see score.json; edit work/{slug}/ \
             and run cb submit again)",
                esc(status),
                esc(v["reason"].as_str().unwrap_or("no reason given"))
            ));
        }
        let value = v["value"]
            .as_f64()
            .map(|x| format!("{x}×"))
            .unwrap_or_else(|| "?".into());
        // 8.
        if a.no_pr {
            println!("scored {value}; not submitted (--no-pr)");
            return Ok(false);
        }
        step(&format!("scored valid {value} (score.json)"));

        // 9. The gate's rule 1: the branch adds exactly this one file to upstream main.
        fetch()?;
        let changed = git_str(
            &repo,
            &["diff", "--name-only", &format!("{upstream_main}...HEAD")],
        )?;
        let mut files: BTreeSet<&str> = changed.lines().filter(|l| !l.is_empty()).collect();
        files.insert(&rel_str);
        if files.len() != 1 {
            let others: Vec<String> = files
                .iter()
                .filter(|f| **f != rel_str)
                .map(|f| format!("  {}", esc(f)))
                .collect();
            return Err(format!(
                "the branch must add exactly one file to {upstream_main} ({rel_str}), but it also \
             changes:\n{}\nstart a new attempt from {upstream_main} with --id {}-<new-name>",
                others.join("\n"),
                esc(&login)
            ));
        }
        step(&format!(
            "the branch adds only {rel_str} to {upstream_main}"
        ));

        // 10.
        let message = format!("{slug}: {id}");
        git(&repo, &["add", "--", &rel_str])?;
        git(&repo, &["commit", "-q", "-m", &message, "--", &rel_str])?;
        step(&format!("committed {message}"));
        Ok(true)
    })()
    .map_err(|e| {
        if switched {
            format!(
                "{e}\nnote: cb submit had already switched to the new branch {id} (from \
                 {upstream_main}); your branch {} is unchanged (`git switch {}` to go back)",
                esc(&branch),
                esc(&branch)
            )
        } else {
            e
        }
    })?;
    if !committed {
        return Ok(());
    }

    // 11-12. From here the commit exists, so a failure says what is left to run.
    let mut pr: Vec<String> = ["pr", "create", "--fill", "--base", "main"]
        .map(String::from)
        .to_vec();
    if remote == "upstream" {
        let url = git_str(&repo, &["config", "--get", "remote.upstream.url"])?;
        pr.extend(["--repo".to_string(), owner_name(&url)]);
    }
    let pr_cmd = format!("gh {}", esc(&pr.join(" ")));
    let push_cmd = format!("git push -u origin {id}");
    if let Err(e) = git(&repo, &["push", "-q", "-u", "origin", id]) {
        return Err(format!(
            "committed, but the push failed: {}\nleft to run:\n  {push_cmd}\n  {pr_cmd}",
            esc(&e)
        ));
    }
    step(&format!("pushed {id} to origin"));
    let opened = Command::new("gh").args(&pr).current_dir(&repo).output();
    match opened {
        Ok(o) if o.status.success() => {
            step(&format!(
                "opened the pull request {}",
                esc(String::from_utf8_lossy(&o.stdout).trim())
            ));
            Ok(())
        }
        Ok(o) => Err(format!(
            "pushed, but `gh pr create` failed: {}\nleft to run:\n  {pr_cmd}",
            esc(String::from_utf8_lossy(&o.stderr).trim())
        )),
        Err(e) => Err(format!(
            "pushed, but gh could not run: {e}\nleft to run:\n  {pr_cmd}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::owner_name;

    #[test]
    fn owner_name_from_github_urls() {
        assert_eq!(owner_name("https://github.com/acme/ch.git"), "acme/ch");
        assert_eq!(owner_name("https://github.com/acme/ch/"), "acme/ch");
        assert_eq!(owner_name("git@github.com:acme/ch.git"), "acme/ch");
    }
}
