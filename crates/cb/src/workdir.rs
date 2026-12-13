//! `cb work` and `cb patch`: a participant edits a copy of the baseline and
//! turns the edits into a patch file the strict parser accepts.

use crate::challenge::{Spec, Submissions};
use crate::patch::{self, Header};
use crate::paths;
use crate::pipeline::{self, esc};
use std::path::{Path, PathBuf};

/// The files `cb patch` names when a patch is too large.
const LARGEST: usize = 5;

/// A patch-mode challenge located from `root`: its directory, the repo top (the parent of
/// `root`, which holds `work/`), and its spec. `root` is made absolute once, here.
struct Located {
    dir: PathBuf,
    root: PathBuf,
    top: PathBuf,
    spec: Spec,
}

impl Located {
    fn new(root: &Path, slug: &str) -> Result<Located, String> {
        if !paths::is_canonical(slug) || slug.contains('/') {
            return Err(format!("`{}` is not a challenge slug", esc(slug)));
        }
        let root = std::path::absolute(root).map_err(|e| format!("{}: {e}", root.display()))?;
        let top = root
            .parent()
            .ok_or_else(|| format!("{}: has no parent directory", root.display()))?
            .to_path_buf();
        let dir = root.join(slug);
        let spec = Spec::load(&dir)?;
        if spec.patch_mode().is_none() {
            return Err(format!(
                "`{slug}` is not a patch-mode challenge (no [submissions])"
            ));
        }
        Ok(Located {
            dir,
            root,
            top,
            spec,
        })
    }

    fn sub(&self) -> &Submissions {
        // Checked in `new`.
        self.spec.patch_mode().expect("patch mode")
    }

    fn work_dir(&self, slug: &str) -> PathBuf {
        self.top.join("work").join(slug)
    }

    fn origin_file(&self, slug: &str) -> PathBuf {
        self.top.join("work").join(format!("{slug}.from"))
    }
}

/// `cb work`: writes `<repo top>/work/<slug>/`, a copy of `baseline/` or, with `from`, of
/// baseline plus the landed patch `from`, and records the origin in `work/<slug>.from`.
/// A non-empty target is refused unless `force`.
pub fn work(root: &Path, slug: &str, from: Option<&str>, force: bool) -> Result<PathBuf, String> {
    if let Some(id) = from {
        if !patch::is_reserved(id) && !patch::is_id(id) {
            return Err(format!("--from `{}` is not a submission id", esc(id)));
        }
    }
    let c = Located::new(root, slug)?;
    let target = c.work_dir(slug);
    // Resolve `--from` before anything is wiped: a refusal must leave work/ as it was.
    let resolved = from
        .map(|f| pipeline::resolve_from(&c.root, slug, f))
        .transpose()?;
    let cleanup = |r: &Option<pipeline::Resolved>| {
        if let Some(r) = r.as_ref().filter(|r| r.scratch) {
            let _ = std::fs::remove_dir_all(&r.tree);
        }
    };
    let prepared = (|| -> Result<(), String> {
        if let Ok(meta) = std::fs::symlink_metadata(&target) {
            let empty = meta.is_dir()
                && std::fs::read_dir(&target)
                    .map_err(|e| format!("{}: {e}", target.display()))?
                    .next()
                    .is_none();
            if !empty && !force {
                return Err(format!(
                    "{} already exists and is not empty; pass --force to replace it",
                    target.display()
                ));
            }
            // remove_dir_all does not follow a symlink; it removes the link.
            let removed = if meta.is_dir() {
                std::fs::remove_dir_all(&target)
            } else {
                std::fs::remove_file(&target)
            };
            removed.map_err(|e| format!("{}: {e}", target.display()))?;
        }
        let parent = c.top.join("work");
        std::fs::create_dir_all(&parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        Ok(())
    })();
    if let Err(e) = prepared {
        cleanup(&resolved);
        return Err(e);
    }
    let origin_id = match &resolved {
        None => {
            patch::copy_tree(&c.dir.join(&c.sub().base), &target, "")?;
            "baseline".to_string()
        }
        Some(r) => {
            let copied = patch::copy_tree(&r.tree, &target, "");
            cleanup(&resolved);
            copied?;
            r.id.clone()
        }
    };
    let origin = c.origin_file(slug);
    std::fs::write(&origin, format!("{origin_id}\n"))
        .map_err(|e| format!("{}: {e}", origin.display()))?;
    Ok(target)
}

pub struct PatchArgs<'a> {
    pub id: &'a str,
    pub summary: &'a str,
    pub builds_on: Option<&'a str>,
    pub model: Option<&'a str>,
    pub harness: Option<&'a str>,
    pub notes: Option<&'a Path>,
    pub work: Option<&'a Path>,
}

/// `cb patch`: writes `challenges/<slug>/submissions/<id>.patch` from the work tree
/// (default `<repo top>/work/<slug>`), never over an existing file. The written file is
/// checked with `materialise` and the gate's rules 7 and 8 against the patches in
/// `submissions/`, and deleted again if any refuses it.
/// The CLI calls [`write_patch_listed`]; tests call this.
#[cfg(test)]
pub fn write_patch(root: &Path, slug: &str, a: &PatchArgs) -> Result<PathBuf, String> {
    write_patch_listed(root, slug, a).map(|(out, _)| out)
}

/// [`write_patch`], also returning what went into the patch: one `added|modified|deleted
/// <path>` line per file, in patch order, paths escaped for display.
pub fn write_patch_listed(
    root: &Path,
    slug: &str,
    a: &PatchArgs,
) -> Result<(PathBuf, Vec<String>), String> {
    if !patch::is_id(a.id) {
        return Err(format!(
            "--id `{}` is not a submission id (`[a-z0-9][a-z0-9-]{{2,62}}`)",
            esc(a.id)
        ));
    }
    let c = Located::new(root, slug)?;
    let out = c.dir.join("submissions").join(format!("{}.patch", a.id));
    if std::fs::symlink_metadata(&out).is_ok() {
        return Err(format!(
            "{} already exists; delete it to write it again, or choose another --id",
            out.display()
        ));
    }
    let text = patch_text(&c, slug, a)?;
    for (flag, value) in [("--model", a.model), ("--harness", a.harness)] {
        if let Some(n) = value.and_then(|v| name_note(flag, v)) {
            eprintln!("{n}");
        }
    }
    let dir = out.parent().unwrap_or(&c.dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out)
            .map_err(|e| format!("{}: {e}", out.display()))?;
        f.write_all(text.as_bytes())
            .map_err(|e| format!("{}: {e}", out.display()))?;
    }
    let check = paths::scratch(&format!("patch-check-{slug}"));
    let result =
        patch::materialise(&c.dir, &c.spec, text.as_bytes(), &check).and_then(
            |p| match landed_rules(&c, slug, a.id, &p.header.builds_on, &check) {
                errors if errors.is_empty() => Ok(p),
                errors => Err(errors),
            },
        );
    let _ = std::fs::remove_dir_all(&check);
    let p = match result {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_file(&out);
            return Err(format!(
                "{} was refused, so it was deleted: {}",
                out.display(),
                e.join("; ")
            ));
        }
    };
    let listed = p
        .files
        .iter()
        .map(|f| {
            let what = match f.kind {
                patch::Kind::Add => "added",
                patch::Kind::Modify => "modified",
                patch::Kind::Delete => "deleted",
            };
            format!("{what} {}", esc(&f.path))
        })
        .collect();
    Ok((out, listed))
}

/// The patch text `cb patch` would write for the default work tree, `<repo top>/work/<slug>`,
/// with Builds-on from `work/<slug>.from`, refused over `max_patch_bytes`. Nothing is written.
pub fn work_patch_text(root: &Path, slug: &str, summary: &str) -> Result<String, String> {
    let c = Located::new(root, slug)?;
    work_ready(&c, slug)?;
    let a = PatchArgs {
        id: "",
        summary,
        builds_on: None,
        model: None,
        harness: None,
        notes: None,
        work: None,
    };
    patch_text(&c, slug, &a)
}

/// Refuses unless the default work tree `work/<slug>/` and its `work/<slug>.from` exist, for
/// the commands that take neither --work nor --builds-on (`cb score`, `cb submit`).
pub fn require_work(root: &Path, slug: &str) -> Result<(), String> {
    work_ready(&Located::new(root, slug)?, slug)
}

fn work_ready(c: &Located, slug: &str) -> Result<(), String> {
    if !c.work_dir(slug).is_dir() {
        return Err(format!(
            "no work/{slug}/ yet: run `cb work {slug}` (or scripts/join.sh {slug}) first"
        ));
    }
    // `cb work` refuses a non-empty work/<slug>/ and --force would wipe the edits, so the
    // way back is to restore the file.
    if !c.origin_file(slug).is_file() {
        return Err(format!(
            "no work/{slug}.from: write `baseline` (or the id your work started from) into \
             work/{slug}.from"
        ));
    }
    Ok(())
}

/// A note when a `--model` or `--harness` value looks like an API id or a lower-case
/// spelling (no capital letter, no space, at least one letter): records are published as
/// written, so `claude-opus-5-5` and `Claude Opus 5.5` would read as two models. Only a note:
/// some names are lower case (`o3`).
pub fn name_note(flag: &str, value: &str) -> Option<String> {
    let v = value.trim();
    let id_like = v.chars().any(|c| c.is_alphabetic())
        && !v.chars().any(|c| c.is_uppercase() || c.is_whitespace());
    id_like.then(|| {
        let example = if flag == "--model" {
            "`--model \"Claude Opus 5.5\"`, not `claude-opus-5-5`"
        } else {
            "`--harness \"Claude Code\"`, not `claude-code`"
        };
        format!(
            "note: {flag} `{}` looks like an id or a lower-case spelling; it is published as \
             written. If its maker names it differently in public, use that name: {example}",
            esc(v)
        )
    })
}

/// The header and diff of a patch from `a`'s work tree (`a.id` is not used), checked
/// against `max_patch_bytes`.
fn patch_text(c: &Located, slug: &str, a: &PatchArgs) -> Result<String, String> {
    let sub = c.sub();
    let work = match a.work {
        Some(w) => std::path::absolute(w).map_err(|e| format!("{}: {e}", w.display()))?,
        None => c.work_dir(slug),
    };
    let builds_on = match (a.builds_on, a.work) {
        (Some(b), _) => b.to_string(),
        (None, Some(w)) => {
            return Err(format!(
                "--work {} needs --builds-on (`baseline` or the id that tree started from): \
                 work/{slug}.from describes the default work tree, not this one",
                w.display()
            ))
        }
        (None, None) => {
            let origin = c.origin_file(slug);
            std::fs::read_to_string(&origin)
                .map_err(|e| {
                    format!(
                        "{}: {e}; pass --builds-on (`baseline` or the id the work started from)",
                        origin.display()
                    )
                })?
                .trim()
                .to_string()
        }
    };
    if builds_on != "baseline" && !patch::is_id(&builds_on) {
        return Err(format!(
            "Builds-on `{}` must be `baseline` or a submission id",
            esc(&builds_on)
        ));
    }
    let notes = match a.notes {
        Some(p) => std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?,
        None => String::new(),
    };
    let header = Header {
        challenge: slug.to_string(),
        builds_on,
        summary: a.summary.to_string(),
        model: a.model.map(str::to_string),
        harness: a.harness.map(str::to_string),
    };
    let text = patch::write(
        &header,
        &notes,
        &c.dir.join(&sub.base),
        &work,
        &sub.editable,
    )?;
    if text.len() as u64 > sub.max_patch_bytes {
        let mut files = patch::tree_files(&work, "work tree")?;
        files.sort_by(|x, y| y.1.cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
        let largest: Vec<String> = files
            .iter()
            .take(LARGEST)
            .map(|(p, n)| format!("{} ({n} bytes)", esc(p)))
            .collect();
        return Err(format!(
            "the patch would be {} bytes, over max_patch_bytes ({}); the largest files in {}: {}",
            text.len(),
            sub.max_patch_bytes,
            work.display(),
            largest.join(", ")
        ));
    }
    Ok(text)
}

/// The gate's rules 7 and 8, run locally: `builds_on` is `baseline` or one of the
/// `<id>.patch` files in the working tree's `submissions/` (other than `own`, the file being
/// written), and the patched `tree` equals none of theirs. A file there that `materialise`
/// refuses (a half-written patch, say) is skipped with a note on stderr, as the gate skips one.
fn landed_rules(c: &Located, slug: &str, own: &str, builds_on: &str, tree: &Path) -> Vec<String> {
    let subs = c.dir.join("submissions");
    let mut landed: Vec<(String, PathBuf)> = std::fs::read_dir(&subs)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            let id = name.to_str()?.strip_suffix(".patch")?;
            let is_file = std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_file());
            (patch::is_id(id) && id != own && is_file).then(|| (id.to_string(), e.path()))
        })
        .collect();
    landed.sort();
    let shown = format!(
        "{}/{slug}/submissions/",
        c.root.file_name().unwrap_or_default().to_string_lossy()
    );
    let mut errors: Vec<String> =
        crate::patchgate::builds_on_refusal(builds_on, landed.iter().map(|(id, _)| id), &shown)
            .into_iter()
            .collect();
    let mine = match patch::tree_id(tree) {
        Ok(t) => t,
        Err(e) => return vec![e],
    };
    for (id, file) in &landed {
        let other = paths::scratch(&format!("patch-landed-{slug}"));
        let theirs = std::fs::read(file)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                patch::materialise(&c.dir, &c.spec, &bytes, &other).map_err(|e| e.join("; "))
            })
            .and_then(|_| patch::tree_id(&other));
        let _ = std::fs::remove_dir_all(&other);
        match theirs {
            Ok(t) if t == mine => errors.push(crate::patchgate::duplicate_refusal(id)),
            Ok(_) => {}
            Err(e) => eprintln!(
                "note: {shown}{id}.patch skipped (not compared): {}",
                esc(&e)
            ),
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patchgate::tests::patch_repo;
    use crate::{paths, pipeline};

    fn none() -> PatchArgs<'static> {
        PatchArgs {
            id: "",
            summary: "",
            builds_on: None,
            model: None,
            harness: None,
            notes: None,
            work: None,
        }
    }

    /// `patch_repo()` with `baseline/src/a.ak` and editable `["answer", "src/"]`.
    fn patch_repo_with_src() -> PathBuf {
        let dir = patch_repo();
        let ch = dir.join("challenges/toy");
        std::fs::create_dir_all(ch.join("baseline/src")).unwrap();
        std::fs::write(ch.join("baseline/src/a.ak"), "a\n").unwrap();
        let toml = std::fs::read_to_string(ch.join("challenge.toml")).unwrap();
        let toml = toml.replace(
            r#"editable = ["answer"]"#,
            r#"editable = ["answer", "src/"]"#,
        );
        std::fs::write(ch.join("challenge.toml"), toml).unwrap();
        dir
    }

    #[test]
    fn work_then_patch_round_trips() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let w = work(&root, "toy", None, false).unwrap();
        assert_eq!(w, dir.join("work/toy"));
        assert_eq!(std::fs::read(w.join("answer")).unwrap(), b"50\n");
        assert!(work(&root, "toy", None, false).is_err()); // already there
        std::fs::write(w.join("answer"), "30").unwrap(); // Review Focus 1: no trailing newline
        let f = write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-thirty",
                summary: "thirty",
                ..none()
            },
        )
        .unwrap();
        assert_eq!(f, root.join("toy/submissions/bob-thirty.patch"));
        let t = pipeline::patched_tree(&root, "toy", &f).unwrap();
        assert_eq!(std::fs::read(t.join("answer")).unwrap(), b"30");
        assert!(std::fs::read_to_string(&f)
            .unwrap()
            .starts_with("Challenge: toy\nBuilds-on: baseline\nSummary: thirty\n\n"));
        assert!(write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-thirty",
                summary: "again",
                ..none()
            }
        )
        .is_err()); // no overwrite
    }

    #[test]
    fn patch_runs_the_gates_builds_on_and_duplicate_tree_rules() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let w = work(&root, "toy", None, false).unwrap();
        std::fs::write(w.join("answer"), "45\n").unwrap();
        let e = write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-copy",
                summary: "s",
                ..none()
            },
        )
        .unwrap_err();
        assert!(
            e.contains("identical to landed submission \"alice-first\""),
            "{e}"
        );
        assert!(!root.join("toy/submissions/bob-copy.patch").exists());
        std::fs::write(w.join("answer"), "44\n").unwrap();
        let e = write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-x",
                summary: "s",
                builds_on: Some("nobody-x"),
                ..none()
            },
        )
        .unwrap_err();
        assert!(e.contains("Builds-on"), "{e}");
        assert!(write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-y",
                summary: "s",
                builds_on: Some("alice-first"),
                ..none()
            }
        )
        .is_ok());
    }

    #[test]
    fn patch_skips_files_in_submissions_it_cannot_read_as_patches() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let subs = root.join("toy/submissions");
        std::fs::write(subs.join("bob-draft.patch"), "half written\n").unwrap();
        std::fs::write(subs.join("alice-first.patch~"), "backup\n").unwrap();
        std::fs::write(subs.join("Not-An-Id.patch"), "x\n").unwrap();
        let w = work(&root, "toy", None, false).unwrap();
        std::fs::write(w.join("answer"), "44\n").unwrap();
        let a = PatchArgs {
            id: "bob-ok",
            summary: "s",
            builds_on: Some("alice-first"),
            ..none()
        };
        assert!(write_patch(&root, "toy", &a).is_ok());
    }

    #[test]
    fn patch_refuses_an_invisible_character_in_the_summary() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let w = work(&root, "toy", None, false).unwrap();
        std::fs::write(w.join("answer"), "30\n").unwrap();
        let e = write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-thirty",
                summary: "thirty\u{2066}",
                ..none()
            },
        )
        .unwrap_err();
        assert!(e.contains("U+2066"), "{e}");
        assert!(!root.join("toy/submissions/bob-thirty.patch").exists());
    }

    #[test]
    fn work_from_record_copies_the_record_and_records_its_id() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        pipeline::tests::record_baseline(&root);
        pipeline::tests::promote(&root, "alice-first");
        let w = work(&root, "toy", Some("record"), false).unwrap();
        assert_eq!(std::fs::read(w.join("answer")).unwrap(), b"45\n");
        assert_eq!(
            std::fs::read_to_string(dir.join("work/toy.from")).unwrap(),
            "alice-first\n"
        );
    }

    #[test]
    fn work_from_record_when_the_record_is_baseline() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        pipeline::tests::record_baseline(&root);
        let w = work(&root, "toy", Some("record"), false).unwrap();
        assert_eq!(std::fs::read(w.join("answer")).unwrap(), b"50\n");
        assert_eq!(
            std::fs::read_to_string(dir.join("work/toy.from")).unwrap(),
            "baseline\n"
        );
    }

    #[test]
    fn work_from_record_without_a_record_is_refused() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let e = work(&root, "toy", Some("record"), false).unwrap_err();
        assert!(
            e.contains("no record yet") && e.contains("cb work toy"),
            "{e}"
        );
    }

    #[test]
    fn work_force_from_a_missing_record_keeps_the_existing_work() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let w = work(&root, "toy", None, false).unwrap();
        std::fs::write(w.join("mine"), "x").unwrap();
        let e = work(&root, "toy", Some("record"), true).unwrap_err();
        assert!(e.contains("no record yet"), "{e}");
        assert_eq!(std::fs::read(w.join("mine")).unwrap(), b"x");
    }

    #[test]
    fn work_from_a_landed_patch_sets_builds_on() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let w = work(&root, "toy", Some("alice-first"), false).unwrap();
        assert_eq!(std::fs::read(w.join("answer")).unwrap(), b"45\n");
        std::fs::write(w.join("answer"), "44\n").unwrap();
        let f = write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-on-alice",
                summary: "s",
                ..none()
            },
        )
        .unwrap();
        assert!(std::fs::read_to_string(f)
            .unwrap()
            .contains("Builds-on: alice-first\n"));
    }

    #[test]
    fn patch_refuses_changes_outside_editable_and_unchanged_trees() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let w = work(&root, "toy", None, false).unwrap();
        assert!(write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-none",
                summary: "s",
                ..none()
            }
        )
        .unwrap_err()
        .contains("baseline"));
        std::fs::write(w.join("stray.txt"), "x\n").unwrap();
        assert!(write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-stray",
                summary: "s",
                ..none()
            }
        )
        .unwrap_err()
        .contains("stray.txt"));
        assert!(!root.join("toy/submissions/bob-stray.patch").exists());
    }

    #[test] // Review Focus 5
    fn an_oversized_patch_names_the_largest_files() {
        let dir = patch_repo_with_src();
        let root = dir.join("challenges");
        let w = work(&root, "toy", None, false).unwrap();
        std::fs::create_dir_all(w.join("src/build")).unwrap();
        std::fs::write(w.join("src/build/out.uplc"), "x\n".repeat(2000)).unwrap();
        let e = write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-big",
                summary: "s",
                ..none()
            },
        )
        .unwrap_err();
        assert!(
            e.contains("max_patch_bytes") && e.contains("src/build/out.uplc"),
            "{e}"
        );
    }

    /// `abs` as a path relative to the current directory (`../..` up to `/`, then down).
    fn relative(abs: &Path) -> PathBuf {
        let cwd = std::env::current_dir().unwrap();
        let mut rel = PathBuf::new();
        for _ in cwd.components().skip(1) {
            rel.push("..");
        }
        rel.join(abs.strip_prefix("/").unwrap())
    }

    #[test]
    fn a_relative_root_is_resolved_once() {
        let dir = patch_repo();
        let root = relative(&dir.join("challenges"));
        assert!(root.is_relative());
        let w = work(&root, "toy", None, false).unwrap();
        assert!(w.is_absolute());
        assert_eq!(
            w.canonicalize().unwrap(),
            dir.join("work/toy").canonicalize().unwrap()
        );
        std::fs::write(w.join("answer"), "31\n").unwrap();
        let f = write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-rel",
                summary: "s",
                ..none()
            },
        )
        .unwrap();
        assert!(f.is_absolute() && f.ends_with("challenges/toy/submissions/bob-rel.patch"));
        let t = pipeline::patched_tree(&dir.join("challenges"), "toy", &f).unwrap();
        assert_eq!(std::fs::read(t.join("answer")).unwrap(), b"31\n");
        // `--from` too, and `--force` replaces the tree.
        let w = work(&root, "toy", Some("alice-first"), true).unwrap();
        assert_eq!(std::fs::read(w.join("answer")).unwrap(), b"45\n");
        assert_eq!(
            std::fs::read_to_string(dir.join("work/toy.from")).unwrap(),
            "alice-first\n"
        );
    }

    #[test]
    fn work_refuses_bad_ids_and_keeps_an_empty_target() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        assert!(work(&root, "toy", Some("../x"), false)
            .unwrap_err()
            .contains("--from"));
        assert!(work(&root, "toy", Some("nobody-here"), false)
            .unwrap_err()
            .contains("nobody-here"));
        assert!(work(&root, "../toy", None, false).is_err());
        std::fs::create_dir_all(dir.join("work/toy")).unwrap();
        let w = work(&root, "toy", None, false).unwrap(); // an empty target is fine
        std::fs::write(w.join("answer"), "1\n").unwrap();
        assert!(work(&root, "toy", None, false)
            .unwrap_err()
            .contains("--force"));
        work(&root, "toy", None, true).unwrap();
        assert_eq!(std::fs::read(w.join("answer")).unwrap(), b"50\n");
    }

    #[test]
    fn patch_options_notes_and_work_dir() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        assert!(write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "Bad",
                summary: "s",
                ..none()
            }
        )
        .unwrap_err()
        .contains("--id"));
        // --work needs --builds-on, even when work/<slug>.from exists.
        work(&root, "toy", Some("alice-first"), false).unwrap();
        let elsewhere = paths::scratch("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("answer"), "20\n").unwrap();
        let a = PatchArgs {
            id: "bob-else",
            summary: "s",
            work: Some(&elsewhere),
            ..none()
        };
        let e = write_patch(&root, "toy", &a).unwrap_err();
        assert!(
            e.starts_with(&format!("--work {} needs --builds-on", elsewhere.display())),
            "{e}"
        );
        let a = PatchArgs {
            builds_on: Some("../x"),
            ..a
        };
        assert!(write_patch(&root, "toy", &a)
            .unwrap_err()
            .contains("Builds-on"));
        let notes = elsewhere.with_extension("md");
        std::fs::write(&notes, "Tried twenty.\n").unwrap();
        let a = PatchArgs {
            builds_on: Some("alice-first"),
            model: Some("m1"),
            harness: Some("h1"),
            notes: Some(&notes),
            ..a
        };
        let f = write_patch(&root, "toy", &a).unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(text.starts_with("Challenge: toy\nBuilds-on: alice-first\nModel: m1\nHarness: h1\nSummary: s\n\nTried twenty.\n\ndiff --git a/answer b/answer\n"), "{text}");
    }

    #[test]
    fn name_note_flags_id_like_names_only() {
        for v in ["claude-opus-5-5", "claude-code", "antigravity", "o3"] {
            assert!(name_note("--model", v).is_some(), "{v}");
        }
        for v in [
            "Claude Opus 5.5",
            "Claude Code",
            "Antigravity",
            "GPT-5",
            "5.5",
            "",
        ] {
            assert!(name_note("--harness", v).is_none(), "{v}");
        }
        assert!(name_note("--harness", "claude-code")
            .unwrap()
            .contains("\"Claude Code\""));
    }

    #[test]
    fn a_patch_materialise_refuses_is_deleted() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let w = work(&root, "toy", None, false).unwrap();
        std::fs::write(w.join("answer"), "9".repeat(80) + "\n").unwrap(); // over max_tree_bytes (64)
        let e = write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-wide",
                summary: "s",
                ..none()
            },
        )
        .unwrap_err();
        assert!(e.contains("max_tree_bytes") && e.contains("deleted"), "{e}");
        assert!(!root.join("toy/submissions/bob-wide.patch").exists());
        // Too large: nothing is written either.
        std::fs::write(w.join("answer"), "9\n".repeat(400)).unwrap();
        assert!(write_patch(
            &root,
            "toy",
            &PatchArgs {
                id: "bob-big",
                summary: "s",
                ..none()
            }
        )
        .unwrap_err()
        .contains("answer"));
        assert!(!root.join("toy/submissions/bob-big.patch").exists());
    }

    #[test]
    fn patch_lists_what_it_carries() {
        let dir = patch_repo_with_src();
        let root = dir.join("challenges");
        let w = work(&root, "toy", None, false).unwrap();
        std::fs::write(w.join("answer"), "40\n").unwrap();
        std::fs::write(w.join("src/a.ak.orig"), "backup\n").unwrap();
        std::fs::remove_file(w.join("src/a.ak")).unwrap();
        let a = PatchArgs {
            id: "bob-list",
            summary: "s",
            ..none()
        };
        let (f, listed) = write_patch_listed(&root, "toy", &a).unwrap();
        assert!(f.ends_with("submissions/bob-list.patch"));
        assert_eq!(
            listed,
            ["modified answer", "deleted src/a.ak", "added src/a.ak.orig"]
        );
    }

    #[test]
    fn work_patch_text_without_the_from_file_says_run_cb_work() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let w = work(&root, "toy", None, false).unwrap();
        std::fs::write(w.join("answer"), "40\n").unwrap();
        std::fs::remove_file(dir.join("work/toy.from")).unwrap();
        let e = work_patch_text(&root, "toy", "s").unwrap_err();
        assert_eq!(
            e,
            "no work/toy.from: write `baseline` (or the id your work started from) into \
             work/toy.from"
        );
    }
}
