//! The GitHub-driven pipeline (PLAN.md §4, #12). The judge always comes from
//! `main`; submission bytes are data until the build step.
//!
//! - `gate`   (trusted, never runs submission code): which challenge, is the
//!   diff allowed, is the head tree clean; exports the editable files.
//! - `score`  (untrusted job): judge from main + submission, build, then
//!   verify/score as `nobody` with no network. Its output is a claim.
//! - `record` (trusted): decides the status against the current record and
//!   appends to `challenges/<slug>/results.jsonl`.
//! - `comment` (trusted): renders a score claim as a PR comment.

use crate::challenge::{challenge_type, Decision, Spec};
use crate::preflight::{self, host, metrics, run_in, verify_infra, verify_ok};
use crate::research::spec::ResearchSpec;
use crate::{haskellpolicy, patch, paths, policy, rustpolicy};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const RESULTS_SCHEMA: u32 = 1;
const MAX_SCORE_JSON: u64 = 64 * 1024;

pub(crate) fn git(repo: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .args(["-c", "core.quotepath=false"])
        .args(args)
        .current_dir(repo)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!(
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

pub(crate) fn git_str(repo: &Path, args: &[&str]) -> Result<String, String> {
    git(repo, args).map(|b| String::from_utf8_lossy(&b).trim().to_string())
}

/// Extracts `head:path` into `out` with `git archive | tar -x`. Data only:
/// nothing in the tree is executed.
pub(crate) fn export_tar(repo: &Path, head: &str, path: &str, out: &Path) -> Result<(), String> {
    let tar = git(repo, &["archive", "--format=tar", head, "--", path])?;
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut child = Command::new("tar")
        .args(["-x", "-C"])
        .arg(out)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("tar: {e}"))?;
    use std::io::Write;
    let _ = child.stdin.take().map(|mut s| s.write_all(&tar));
    if !child.wait().map(|s| s.success()).unwrap_or(false) {
        return Err("tar extraction failed".into());
    }
    Ok(())
}

// ---- gate ----

#[derive(Debug)]
pub struct Gate {
    pub slug: Option<String>,
    pub runner: Option<String>,
    pub kit: Option<String>,
    /// `simple` or `research`, once the challenge is known.
    pub kind: Option<String>,
    /// Research: the single submission id the PR adds.
    pub submission: Option<String>,
    /// Research: the parsed `submission.toml` as JSON. Patch: the patch header as JSON.
    pub declaration: Option<Value>,
    /// Simple challenges: `patch` or `inplace`.
    pub mode: Option<String>,
    /// `objective.decision` is `pooled`.
    pub pooled: bool,
    /// Patch: the git blob id of the patch file.
    pub patch_sha: Option<String>,
    /// Patch: `patch::tree_id` of the patched tree.
    pub tree: Option<String>,
    pub errors: Vec<String>,
}

impl Gate {
    pub fn json(&self, base: &str, head: &str) -> Value {
        let mut gate = json!({"ok": self.errors.is_empty(), "slug": self.slug, "runner": self.runner, "kit": self.kit,
               "type": self.kind, "submission": self.submission, "declaration": self.declaration,
               "mode": self.mode, "patch_sha": self.patch_sha, "tree": self.tree,
               "base": base, "head": head, "errors": self.errors});
        if self.pooled {
            gate["decision"] = "pooled".into();
        }
        gate
    }
}

/// Escapes control characters (newlines included) in untrusted text, so that one message
/// stays on one log line and cannot start a GitHub workflow command.
pub(crate) fn esc(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() {
                c.escape_default().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// `gate_as` with no PR author. The CLI passes --actor through `gate_as`; tests call this.
#[cfg(test)]
pub fn gate(repo: &Path, root: &str, base: &str, head: &str, out: &Path) -> Gate {
    gate_as(repo, root, base, head, out, None)
}

/// Checks `base..head` in `repo` (a checkout of main with the PR head fetched)
/// and, if allowed, writes the head's editable files (patch mode: the patched
/// tree) to `out`. `actor` is the PR author's login; patch ids must start with it.
pub fn gate_as(
    repo: &Path,
    root: &str,
    base: &str,
    head: &str,
    out: &Path,
    actor: Option<&str>,
) -> Gate {
    let mut g = gate_checks(repo, root, base, head, out, actor);
    // Second layer: every message may quote PR paths or ids.
    for e in &mut g.errors {
        *e = esc(e);
    }
    g
}

fn gate_checks(
    repo: &Path,
    root: &str,
    base: &str,
    head: &str,
    out: &Path,
    actor: Option<&str>,
) -> Gate {
    let mut g = Gate {
        slug: None,
        runner: None,
        kit: None,
        kind: None,
        submission: None,
        declaration: None,
        mode: None,
        pooled: false,
        patch_sha: None,
        tree: None,
        errors: Vec::new(),
    };
    let caller_base = base;
    let fail = |mut g: Gate, e: String| {
        g.errors.push(e);
        g
    };
    let base = match git_str(repo, &["merge-base", base, head]) {
        Ok(b) => b,
        Err(e) => return fail(g, e),
    };
    let names = match git(
        repo,
        &["diff", "--name-only", "-z", "--no-renames", &base, head],
    ) {
        Ok(n) => n,
        Err(e) => return fail(g, e),
    };
    let changed: Vec<String> = names
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect();
    // Which challenge: every path must sit under one challenges/<slug>/.
    let slugs: std::collections::BTreeSet<&str> = changed
        .iter()
        .map(|p| {
            p.strip_prefix(&format!("{root}/"))
                .and_then(|r| r.split('/').next())
                .unwrap_or("")
        })
        .collect();
    // A PR that adds a patch plus other files still gets the patch-mode refusal,
    // which lists every extra file: when exactly one touched challenge is in patch mode.
    let patch_slugs: Vec<&&str> = slugs
        .iter()
        .filter(|s| {
            !s.is_empty()
                && Spec::load(&repo.join(root).join(s)).is_ok_and(|s| s.patch_mode().is_some())
        })
        .collect();
    let slug = match slugs.iter().collect::<Vec<_>>()[..] {
        [s] if !s.is_empty() => s.to_string(),
        [] => return fail(g, "empty diff".into()),
        _ if patch_slugs.len() == 1 => patch_slugs[0].to_string(),
        _ => {
            return fail(
                g,
                format!(
                    "a submission must change exactly one challenge under {root}/; touches: {}",
                    changed
                        .iter()
                        .map(|p| esc(p))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        }
    };
    // The type and spec come from main, never from the PR.
    match challenge_type(&repo.join(root).join(&slug)) {
        Ok(t) if t == "research" => {
            let spec = match ResearchSpec::load(&repo.join(root).join(&slug)) {
                Ok(s) => s,
                Err(e) => return fail(g, e),
            };
            g.slug = Some(slug.clone());
            g.runner = Some(spec.challenge.runner.clone());
            g.kind = Some("research".into());
            crate::research::gate::check(
                &mut g,
                repo,
                root,
                &slug,
                &spec,
                &base,
                caller_base,
                head,
                out,
            );
            return g;
        }
        Ok(_) => {}
        Err(e) => return fail(g, e),
    }
    let spec = match Spec::load(&repo.join(root).join(&slug)) {
        Ok(s) => s,
        Err(e) => return fail(g, e),
    };
    g.slug = Some(slug.clone());
    g.kind = Some("simple".into());
    g.runner = Some(spec.challenge.runner.clone());
    g.kit = spec.challenge.kit.clone();
    g.pooled = spec.objective.decision == Decision::Pooled;
    // Patch mode never reaches the in-place checks below.
    if spec.patch_mode().is_some() {
        g.mode = Some("patch".into());
        crate::patchgate::check(
            &mut g,
            repo,
            root,
            &slug,
            &spec,
            &base,
            caller_base,
            head,
            actor,
            out,
        );
        return g;
    }
    g.mode = Some("inplace".into());
    if spec.challenge.status != "open" {
        g.errors.push(format!(
            "challenge status is {:?}, not open",
            spec.challenge.status
        ));
    }
    let editable: Vec<String> = spec
        .editable()
        .iter()
        .map(|e| format!("{root}/{slug}/{}", e.trim_end_matches('/')))
        .collect();
    if let Err(e) = policy::check_diff(repo, &base, head, &editable) {
        g.errors.extend(e);
    }
    // The whole head tree under the editable paths, not just the diff:
    // modes, size cap.
    let mut bytes = 0u64;
    for e in &editable {
        let listing = match git(repo, &["ls-tree", "-r", "-l", "-z", head, "--", e]) {
            Ok(l) => l,
            Err(err) => return fail(g, err),
        };
        for entry in listing.split(|b| *b == 0).filter(|l| !l.is_empty()) {
            let entry = String::from_utf8_lossy(entry);
            let (meta, path) = entry.split_once('\t').unwrap_or((&entry, ""));
            let f: Vec<&str> = meta.split_whitespace().collect();
            match f.first().copied() {
                Some("100644") | Some("100755") => {
                    bytes += f.get(3).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0)
                }
                Some(mode) => g.errors.push(format!(
                    "{}: mode {mode} (symlink/gitlink) in the editable tree",
                    esc(path)
                )),
                None => {}
            }
            if !paths::is_canonical(path) {
                g.errors.push(format!("{}: path not canonical", esc(path)));
            }
        }
    }
    if bytes > spec.max_tree_bytes() {
        g.errors.push(format!(
            "editable tree is {bytes} bytes > max_bytes {}",
            spec.max_tree_bytes()
        ));
    }
    if !g.errors.is_empty() {
        return g;
    }
    // Export as data. Only regular files reach here.
    let _ = std::fs::remove_dir_all(out);
    for e in &editable {
        if let Err(err) = export_tar(repo, head, e, out) {
            return fail(g, err);
        }
    }
    if let Some(rust) = &spec.rust {
        for e in spec.editable() {
            let dir = out.join(root).join(&slug).join(e.trim_end_matches('/'));
            if let Err(errs) = rustpolicy::check_dir(&dir, &rust.allow) {
                g.errors.extend(errs);
            }
        }
    }
    if let Some(hs) = &spec.haskell {
        let base = repo.join(root).join(&slug).join("baseline");
        for e in spec.editable() {
            let dir = out.join(root).join(&slug).join(e.trim_end_matches('/'));
            if let Err(errs) = haskellpolicy::check(&base, &dir, &hs.src) {
                g.errors.extend(errs);
            }
        }
    }
    g
}

// ---- score ----

/// Which editable content to score.
pub enum Source<'a> {
    /// Whatever the checkout has (main after a merge).
    AsIs,
    /// The challenge's baseline/.
    Baseline,
    /// Files exported by `gate` (a directory mirroring the repo layout).
    Submission(&'a Path),
    /// A directory that is the candidate tree itself.
    Tree(&'a Path),
    /// Patch mode: the candidate tree of the landed `submissions/<id>.patch` (the id, the tree).
    Landed(&'a str, &'a Path),
}

/// The git blob id of the landed `<root>/<slug>/submissions/<id>.patch`, as the gate records
/// it in `patch_sha`. git runs in the submissions dir and names the file by its (validated)
/// file name, so a relative `root` works whatever the working directory's repo is.
pub(crate) fn patch_blob_id(root: &Path, slug: &str, id: &str) -> Result<String, String> {
    if !patch::is_id(id) {
        return Err(format!("submission id {:?} is not a valid id", esc(id)));
    }
    let subs = root.join(slug).join("submissions");
    git_str(
        &subs,
        &["hash-object", "--no-filters", "--", &format!("{id}.patch")],
    )
}

/// Materialises `<root>/<slug>/submissions/<id>.patch` (or a patch file at `path`) into a scratch dir.
pub fn patched_tree(root: &Path, slug: &str, patch_file: &Path) -> Result<PathBuf, String> {
    let dir = root.join(slug);
    let spec = Spec::load(&dir)?;
    let bytes = std::fs::read(patch_file).map_err(|e| format!("{}: {e}", patch_file.display()))?;
    let out = paths::scratch(&format!("patched-{slug}"));
    patch::materialise(&dir, &spec, &bytes, &out)
        .map_err(|e| format!("{}: {}", patch_file.display(), e.join("; ")))?;
    Ok(out)
}

/// Builds and scores one challenge. Setup and build run as the current user
/// (the build is the only step that compiles submission bytes, and the kit
/// forbids build scripts); verify and score run sandboxed when asked.
/// Replaces `ws/<editable>` with the contents of `from`.
fn fill_editable(ws: &Path, editable: &str, from: &Path) -> Result<(), String> {
    let target = ws.join(editable);
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let ok = Command::new("cp")
        .arg("-R")
        .arg(from.join("."))
        .arg(&target)
        .status()
        .map_err(|e| e.to_string())?
        .success();
    if ok {
        Ok(())
    } else {
        Err(format!("copying {} into the workspace", from.display()))
    }
}

/// What `--from` resolved to: the id to record, and the tree to start from.
pub struct Resolved {
    /// `baseline` or a landed submission id (never the literal `record`).
    pub id: String,
    pub tree: PathBuf,
    /// True when `tree` is a scratch directory the caller must remove.
    pub scratch: bool,
    /// Git blob id of the patch file; `None` for the baseline.
    pub patch_sha: Option<String>,
}

/// Resolves `from` (`record`, `baseline` or a landed id) to its tree, patch mode only.
pub fn resolve_from(root: &Path, slug: &str, from: &str) -> Result<Resolved, String> {
    let dir = root.join(slug);
    let baseline = |id: &str| -> Result<Resolved, String> {
        let spec = Spec::load(&dir)?;
        let base = spec
            .patch_mode()
            .ok_or("not a patch-mode challenge")?
            .base
            .clone();
        Ok(Resolved {
            id: id.into(),
            tree: dir.join(base),
            scratch: false,
            patch_sha: None,
        })
    };
    match from {
        "baseline" => baseline("baseline"),
        "record" => match record_tree(root, slug)? {
            None => Err(format!(
                "{slug} has no record yet: start from the baseline with `cb work {slug}`"
            )),
            Some((id, _)) if id == "baseline" => baseline("baseline"),
            Some((id, tree)) => {
                let patch_sha = Some(patch_blob_id(root, slug, &id)?);
                Ok(Resolved {
                    id,
                    tree,
                    scratch: true,
                    patch_sha,
                })
            }
        },
        id => {
            if !patch::is_id(id) {
                return Err(format!("--from `{}` is not a submission id", esc(id)));
            }
            let file = dir.join("submissions").join(format!("{id}.patch"));
            if !std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
                return Err(format!(
                    "no landed patch `{}` ({})",
                    esc(id),
                    file.display()
                ));
            }
            let tree = patched_tree(root, slug, &file)?;
            let patch_sha = Some(patch_blob_id(root, slug, id)?);
            Ok(Resolved {
                id: id.into(),
                tree,
                scratch: true,
                patch_sha,
            })
        }
    }
}

/// The current record and its editable tree (for `score --against-record`).
/// Patch mode: the record's submission id (or "baseline") and its tree, built
/// from `baseline/` and `submissions/<id>.patch`. In-place: its commit and the
/// editable tree extracted with `git archive` from the repo that holds `root`.
pub fn record_tree(root: &Path, slug: &str) -> Result<Option<(String, PathBuf)>, String> {
    let spec = Spec::load(&root.join(slug))?;
    if spec.patch_mode().is_some() {
        let results = read_results(root, slug)?;
        let Some(rec) = current_record(&results) else {
            return Ok(None);
        };
        let Some(id) = patch_record_id(rec) else {
            return Err("the current record names no submission".into());
        };
        if id == "baseline" {
            return Ok(Some((id.into(), root.join(slug).join("baseline"))));
        }
        if !patch::is_id(id) {
            return Err(format!(
                "the current record's submission id {id:?} is not a valid id"
            ));
        }
        let file = root
            .join(slug)
            .join("submissions")
            .join(format!("{id}.patch"));
        if !file.is_file() {
            return Err(format!(
                "the current record's patch {id} is missing ({})",
                file.display()
            ));
        }
        // The file must be the bytes that were measured when it was promoted.
        let Some(promoted) = rec["patch_sha"].as_str() else {
            return Err(format!(
                "the current record {id} has no patch_sha: its patch file cannot be checked"
            ));
        };
        let now = patch_blob_id(root, slug, id)?;
        if now != promoted {
            return Err(format!(
                "the current record's patch {id} has changed since it was promoted: blob {now}, promoted {}",
                esc(promoted)
            ));
        }
        return Ok(Some((id.into(), patched_tree(root, slug, &file)?)));
    }
    let Some(commit) = record_commit(root, slug)? else {
        return Ok(None);
    };
    let editable = spec.candidate_dir()?;
    let out = paths::scratch(&format!("record-{slug}"));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    // Paths relative to the repo top, which git archive wants.
    let rel = git_str(root, &["rev-parse", "--show-prefix"])?;
    let path = format!("{rel}{slug}/{editable}");
    let top = PathBuf::from(git_str(root, &["rev-parse", "--show-toplevel"])?);
    let tar = git(&top, &["archive", "--format=tar", &commit, "--", &path])?;
    let mut child = Command::new("tar")
        .args(["-x", "-C"])
        .arg(&out)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("tar: {e}"))?;
    use std::io::Write;
    let _ = child.stdin.take().map(|mut s| s.write_all(&tar));
    if !child.wait().map(|s| s.success()).unwrap_or(false) {
        return Err(format!("extracting {path} at {commit}"));
    }
    Ok(Some((commit, out.join(path))))
}

pub fn score(
    root: &Path,
    slug: &str,
    source: Source,
    sandbox: bool,
    against: Option<(&str, &Path)>,
) -> Result<Value, String> {
    let dir = root.join(slug);
    let spec = Spec::load(&dir)?;
    let editable = spec.candidate_dir()?;
    let patch_mode = spec.patch_mode().is_some();
    if patch_mode && matches!(source, Source::AsIs) {
        return Err("patch mode: give --patch, --id, --baseline or --submission, or none to score work/<slug>/"
                .into());
    }
    // World-readable scratch copy: `nobody` can read and run it, not write it.
    let ws = paths::scratch(&format!("score-{slug}"));
    let status = Command::new("cp")
        .arg("-R")
        .arg(&dir)
        .arg(&ws)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("copying the challenge".into());
    }
    let _ = Command::new("chmod").args(["-R", "a+rX"]).arg(&ws).status();
    let _ = std::fs::remove_dir_all(ws.join("target"));
    let fill = match source {
        Source::AsIs => None,
        Source::Baseline => Some(dir.join("baseline")),
        Source::Submission(sub) => Some(
            sub.join(root.file_name().unwrap_or_default())
                .join(slug)
                .join(editable),
        ),
        Source::Tree(t) | Source::Landed(_, t) => Some(t.to_path_buf()),
    };
    // Patch mode: the claim says what it scored, so `record` can tie it to the attempt.
    let submission = match source {
        Source::Baseline => Some("baseline"),
        Source::Landed(id, _) => Some(id),
        _ => None,
    };
    let tree = match &fill {
        Some(from) if patch_mode => Some(patch::tree_id(from)?),
        _ => None,
    };
    if let Some(from) = fill {
        fill_editable(&ws, editable, &from)?;
    }
    let env: Vec<(String, String)> = spec
        .perf
        .as_ref()
        .map(|p| {
            vec![
                ("CB_PERF_BLOCKS".into(), p.blocks.to_string()),
                (
                    "CB_PERF_MAX_DISPERSION".into(),
                    p.max_dispersion.to_string(),
                ),
            ]
        })
        .unwrap_or_default();
    let mut out = json!({"schema": RESULTS_SCHEMA, "slug": slug, "host": host(), "host_policy": preflight::host_policy(),
                         "sandboxed": sandbox, "expr": spec.objective.expr});
    if patch_mode {
        out["tree"] = tree.into();
        if let Some(id) = submission {
            out["submission"] = id.into();
        }
    }
    let setup = run_in(false, &env, &ws, &spec.commands.setup, 0);
    if !setup.ok {
        out["status"] = "infra_failed".into();
        out["reason"] = format!("setup: {}", setup.detail).into();
        return Ok(out);
    }
    // Paired (promotion): the record's editable tree in a copy of the set-up
    // workspace, so both see the same setup outputs (e.g. one fresh pool) and
    // get the same seed. Pool-to-pool variance then cancels in the ratio (#57).
    let rec_ws = match against {
        Some((_, tree)) => {
            let w = paths::scratch(&format!("score-{slug}-record"));
            let ok = Command::new("cp")
                .arg("-R")
                .arg(&ws)
                .arg(&w)
                .status()
                .map_err(|e| e.to_string())?
                .success();
            if !ok {
                return Err("copying the workspace for the record".into());
            }
            fill_editable(&w, editable, tree)?;
            Some(w)
        }
        None => None,
    };
    // Builds learn their role (CB_ROLE=candidate|record): a challenge can
    // skip slow checks the record already passed (ledger-cbor's upstream tests).
    let build_in = |w: &Path, build: &str| -> preflight::Run {
        let role = if rec_ws.as_deref() == Some(w) {
            "record"
        } else {
            "candidate"
        };
        let env: Vec<(String, String)> = env
            .iter()
            .cloned()
            .chain([("CB_ROLE".to_string(), role.to_string())])
            .collect();
        let env = &env[..];
        // In CI (--sandbox), a challenge with [build_sandbox] builds in it (#51).
        match spec.build_sandbox.as_ref().filter(|_| sandbox) {
            Some(bs) if preflight::build_sandbox_available() => {
                preflight::run_mode(preflight::Mode::Build(bs), env, w, build, 0)
            }
            Some(_) => preflight::Run {
                ok: false,
                stdout: String::new(),
                secs: 0.0,
                detail: "build sandbox unavailable (needs Linux, sudo, unshare, setpriv)".into(),
            },
            None => run_in(false, env, w, build, 0),
        }
    };
    if let Some(build) = &spec.commands.build {
        let b = build_in(&ws, build);
        if !b.ok {
            out["status"] = "rejected".into();
            out["reason"] = format!("build: {}", b.detail).into();
            return Ok(out);
        }
        if let Some(rw) = &rec_ws {
            let b = build_in(rw, build);
            if !b.ok {
                out["status"] = "infra_failed".into();
                out["reason"] = format!("record build: {}", b.detail).into();
                return Ok(out);
            }
        }
    }
    for w in std::iter::once(&ws).chain(&rec_ws) {
        let _ = Command::new("chmod").args(["-R", "a+rX"]).arg(w).status();
    }
    // The seed is drawn only now, after the build.
    let seed = preflight::seed();
    out["seed"] = seed.to_string().into();
    let v = run_in(sandbox, &env, &ws, &spec.commands.verify, seed);
    out["verify"] = json!({"ok": verify_ok(&v), "detail": v.stdout.trim().chars().take(2000).collect::<String>(), "secs": v.secs});
    if verify_infra(&v) {
        out["status"] = "infra_failed".into();
        out["reason"] = "verify: the judge reported an infrastructure failure".into();
        return Ok(out);
    }
    if !verify_ok(&v) {
        out["status"] = "rejected".into();
        out["reason"] = "verify failed".into();
        return Ok(out);
    }
    let s = run_in(sandbox, &env, &ws, &spec.commands.score, seed);
    if let Some(e) = preflight::bench_error(&s) {
        out["status"] = "rejected".into();
        out["reason"] = format!("bench: {e}").into();
        return Ok(out);
    }
    let Some(m) = metrics(&s) else {
        out["status"] = "infra_failed".into();
        out["reason"] = format!("score produced no metrics: {}", s.detail).into();
        return Ok(out);
    };
    let value = m.get(&spec.objective.expr).and_then(Value::as_f64);
    out["metrics"] = m.clone();
    out["value"] = value.into();
    out["status"] = match (value, m.get("guard").and_then(Value::as_str)) {
        (None, _) => "infra_failed",
        (_, Some("regressed")) => "rejected",
        (_, Some("unstable")) => "infra_failed",
        _ => "valid",
    }
    .into();
    if out["status"] == "rejected" {
        out["reason"] = "wall-time guard: regressed".into();
    }
    // `rec` is the record's commit, or its submission id in patch mode.
    if let (Some(rw), Some((rec, _))) = (&rec_ws, against) {
        let rv = run_in(sandbox, &env, rw, &spec.commands.verify, seed);
        let rs = run_in(sandbox, &env, rw, &spec.commands.score, seed);
        let r_value =
            metrics(&rs).and_then(|m| m.get(&spec.objective.expr).and_then(Value::as_f64));
        match (verify_ok(&rv), r_value, value) {
            (true, Some(r), Some(c)) if r != 0.0 => {
                let key = if patch_mode { "submission" } else { "commit" };
                out["paired"] = json!({key: rec, "value": r, "ratio": c / r});
            }
            _ => {
                if out["status"] == "valid" {
                    out["status"] = "infra_failed".into();
                    out["reason"] = format!(
                        "the record ({rec}) did not verify and score on this sample: {}",
                        if verify_ok(&rv) {
                            rs.detail
                        } else {
                            rv.stdout.chars().take(300).collect()
                        }
                    )
                    .into();
                }
            }
        }
        let _ = std::fs::remove_dir_all(rw);
    }
    let _ = std::fs::remove_dir_all(&ws);
    Ok(out)
}

/// Reads a score claim written by an untrusted job: size-capped, must parse.
pub fn read_claim(path: &Path) -> Result<Value, String> {
    let len = std::fs::metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    if len > MAX_SCORE_JSON {
        return Err(format!("{}: {len} bytes, over the cap", path.display()));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

// ---- record ----

pub struct Attempt<'a> {
    pub stage: &'a str,
    pub commit: &'a str,
    pub by: &'a str,
    pub model: &'a str,
    pub at: &'a str,
    /// Patch mode: the submission id the attempt is for.
    pub submission: Option<&'a str>,
    /// Patch mode: header and provenance fields to record (see `META_KEYS`).
    pub meta: Option<&'a Value>,
}

/// The identity a record is compared by: `submission` if the entry has one, else `commit`.
pub fn record_identity(entry: &Value) -> Option<&str> {
    entry["submission"]
        .as_str()
        .or_else(|| entry["commit"].as_str())
}

/// Patch mode: the record entry's submission id; a `baseline` entry written before `record`
/// named its submission counts as "baseline".
fn patch_record_id(rec: &Value) -> Option<&str> {
    match (rec["submission"].as_str(), rec["status"].as_str()) {
        (Some(id), _) => Some(id),
        (None, Some("baseline")) => Some("baseline"),
        (None, _) => None,
    }
}

/// The `Attempt::meta` keys an entry records; any other key is dropped.
const META_KEYS: [&str; 7] = [
    "builds_on",
    "harness",
    "summary",
    "pr",
    "by_id",
    "patch_sha",
    "tree",
];
/// Longest meta string an entry records, in characters.
const MAX_META_CHARS: usize = 200;

/// Untrusted header text as an entry records it: invisible characters (`patch::is_invisible`)
/// dropped, then cut to `MAX_META_CHARS`.
fn header_text(s: &str) -> String {
    s.chars()
        .filter(|c| !patch::is_invisible(*c))
        .take(MAX_META_CHARS)
        .collect()
}

/// The recordable part of `meta`: `META_KEYS` only, strings through `header_text`, numbers
/// as they are, anything else dropped.
fn meta_fields(meta: &Value) -> Vec<(&'static str, Value)> {
    META_KEYS
        .iter()
        .filter_map(|&k| match &meta[k] {
            Value::String(s) => Some((k, header_text(s).into())),
            n @ Value::Number(_) => Some((k, n.clone())),
            _ => None,
        })
        .collect()
}

fn results_path(root: &Path, slug: &str) -> PathBuf {
    root.join(slug).join("results.jsonl")
}

pub fn read_results(root: &Path, slug: &str) -> Result<Vec<Value>, String> {
    let path = results_path(root, slug);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(Vec::new());
    };
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .enumerate()
        .map(|(i, l)| {
            serde_json::from_str(l).map_err(|e| format!("{}:{}: {e}", path.display(), i + 1))
        })
        .collect()
}

/// The current record: the last promoted or baseline entry.
pub fn current_record(results: &[Value]) -> Option<&Value> {
    results
        .iter()
        .rev()
        .find(|r| matches!(r["status"].as_str(), Some("promoted") | Some("baseline")))
}

/// Patch mode: ties the runs to the attempt, and the attempt to the landed patch's one verdict.
/// A promotion or baseline run must name the submission it scored; a pr run must have scored
/// the tree the gate built. A landed patch is decided once: a promotion for an id that already
/// has a `promoted`, `valid_not_promoted` or `rejected` promotion entry is refused.
fn check_patch_runs(
    results: &[Value],
    runs: &[Value],
    a: &Attempt,
    id: &str,
) -> Result<(), String> {
    match a.stage {
        "pr" => {
            let Some(want) = a.meta.and_then(|m| m["tree"].as_str()) else {
                return Err("stage pr: the gate names no tree to check the run against".into());
            };
            if let Some(r) = runs.iter().find(|r| r["tree"].as_str() != Some(want)) {
                return Err(format!(
                    "a run scored tree {}, not the gate's tree {}",
                    esc(&r["tree"].to_string()),
                    esc(want)
                ));
            }
        }
        _ => {
            if let Some(r) = runs.iter().find(|r| r["submission"].as_str() != Some(id)) {
                return Err(format!(
                    "a run scored submission {}, not {id}",
                    esc(&r["submission"].to_string())
                ));
            }
        }
    }
    if a.stage == "promotion" {
        let decided = results.iter().find(|r| {
            r["stage"] == "promotion"
                && r["submission"] == id
                && matches!(
                    r["status"].as_str(),
                    Some("promoted" | "valid_not_promoted" | "rejected")
                )
        });
        if let Some(r) = decided {
            return Err(format!(
                "submission {id} is already decided ({}): a landed patch gets one verdict",
                esc(r["status"].as_str().unwrap_or("?"))
            ));
        }
    }
    Ok(())
}

/// The bar an unpaired value must clear against the record `rec` with step `m`, by the rule
/// `record`'s `clears` applies (maximise: `x > rec && x >= rec * (1 + m)`; minimise mirrored):
/// the threshold, and whether reaching it exactly falls short (strict). When the step term lies
/// on the near side of the record (a record at or below zero, or a step of 0), the record
/// itself decides, strictly. None when either number is not finite. The status site states the
/// bar from this, so the page and the pipeline cannot disagree.
pub(crate) fn unpaired_bar(rec: f64, m: f64, maximise: bool) -> Option<(f64, bool)> {
    let t = if maximise {
        rec * (1.0 + m)
    } else {
        rec * (1.0 - m)
    };
    if !rec.is_finite() || !t.is_finite() {
        return None;
    }
    let past = if maximise { t > rec } else { t < rec };
    Some(if past { (t, false) } else { (rec, true) })
}

/// How many runs a promotion with `decision = "pooled"` takes.
const POOLED_RUNS: std::ops::RangeInclusive<usize> = 2..=8;
const NO_BASELINE: &str =
    "no baseline in results.jsonl: run the promote workflow with baseline first";

/// Decides and appends one attempt. `runs` are score outputs: two independent
/// runs for promotion and baseline, one claim for a PR. With `decision = "pooled"`
/// a promotion has 2 to 8 paired runs, decided together on their geometric mean.
pub fn record(root: &Path, slug: &str, runs: &[Value], a: &Attempt) -> Result<Value, String> {
    let spec = Spec::load(&root.join(slug))?;
    let patch_mode = spec.patch_mode().is_some();
    // Patch mode: every entry names its submission; a baseline's is "baseline".
    let submission = match (patch_mode, a.stage, a.submission) {
        (true, "baseline", _) => Some("baseline"),
        (true, _, Some(id)) if patch::is_id(id) => Some(id),
        (true, _, Some(id)) => {
            return Err(format!("submission id {:?} is not a valid id", esc(id)))
        }
        (true, stage, None) => {
            return Err(format!("patch mode: stage {stage} needs a submission id"))
        }
        (false, _, Some(_)) => return Err("a submission id is for patch-mode challenges".into()),
        (false, _, None) => None,
    };
    let results = read_results(root, slug)?;
    let m = spec.objective.min_improvement_bips as f64 / 10_000.0;
    let maximise = spec.challenge.direction == "maximise";
    let pooled = a.stage == "promotion" && spec.objective.decision == Decision::Pooled;
    let want = if a.stage == "pr" { 1 } else { 2 };
    if pooled {
        if !POOLED_RUNS.contains(&runs.len()) {
            return Err(format!(
                "stage promotion with decision \"pooled\" needs {} to {} runs, got {}",
                POOLED_RUNS.start(),
                POOLED_RUNS.end(),
                runs.len()
            ));
        }
    } else if runs.len() != want {
        return Err(format!(
            "stage {} needs {want} run(s), got {}",
            a.stage,
            runs.len()
        ));
    }
    if runs.iter().any(|r| r["slug"] != slug) {
        return Err("a run is for a different challenge".into());
    }
    if let Some(id) = submission {
        check_patch_runs(&results, runs, a, id)?;
    }
    let statuses: Vec<&str> = runs
        .iter()
        .map(|r| r["status"].as_str().unwrap_or("infra_failed"))
        .collect();
    let values: Vec<Option<f64>> = runs.iter().map(|r| r["value"].as_f64()).collect();
    let record = current_record(&results);
    let record_value = record.and_then(|r| r["value"].as_f64());
    // Paired promotion runs (#57) carry candidate/record measured on one
    // sample; decide and check agreement on that, not on values from
    // different samples.
    let ratios: Vec<Option<f64>> = runs.iter().map(|r| r["paired"]["ratio"].as_f64()).collect();
    let paired = a.stage == "promotion" && ratios.iter().all(Option::is_some);
    // Which record the runs were paired against: its submission id in patch mode, else its commit.
    let (paired_key, record_now) = if patch_mode {
        ("submission", record.and_then(patch_record_id))
    } else {
        ("commit", record.and_then(record_identity))
    };
    let stale = (paired || pooled)
        && runs
            .iter()
            .any(|r| r["paired"][paired_key].as_str() != record_now);
    // What the runs are compared on: candidate/record when paired, else the value.
    let compared = if paired { &ratios } else { &values };
    // Whether one run, on its own, clears the bar against the record.
    let clears = |x: f64| match (paired, maximise, record_value) {
        (true, true, _) => x > 1.0 && x >= 1.0 + m,
        (true, false, _) => x < 1.0 && x <= 1.0 - m,
        (false, true, Some(rec)) => x > rec && x >= rec * (1.0 + m),
        (false, false, Some(rec)) => x < rec && x <= rec * (1.0 - m),
        (false, _, None) => false,
    };
    // Independent runs must agree. A baseline's value is what gets recorded,
    // so its runs must agree within half the bar (exactly, if the bar is 0).
    // A promotion only decides whether the candidate clears the bar, so its
    // runs must reach the same verdict: different pools spread further apart
    // the bigger the win (#57, #76), and that spread doesn't change the verdict.
    // (A pooled promotion has one verdict, on its mean: nothing to agree on.)
    let agree = match compared[..] {
        [Some(x), Some(y)] if a.stage == "baseline" => {
            ((x - y).abs() / x.abs().max(f64::MIN_POSITIVE)) <= m / 2.0
        }
        [Some(x), Some(y)] => clears(x) == clears(y),
        [Some(_)] => true,
        _ => false,
    };
    let (status, reason) = if statuses.contains(&"infra_failed") {
        (
            "infra_failed",
            "a run failed for infrastructure reasons".to_string(),
        )
    } else if statuses.contains(&"rejected") {
        (
            "rejected",
            runs.iter()
                .filter_map(|r| r["reason"].as_str())
                .collect::<Vec<_>>()
                .join("; "),
        )
    } else if pooled && record_value.is_none() {
        return Err(NO_BASELINE.into());
    } else if pooled && runs.iter().any(|r| !r["paired"].is_object()) {
        return Err(
            "decision \"pooled\" needs paired runs: score each with --against-record".into(),
        );
    } else if stale {
        (
            "infra_failed",
            format!(
                "paired against a record other than the current one ({})",
                record_now.unwrap_or("none")
            ),
        )
    } else if pooled {
        let usable = values.iter().all(Option::is_some) && paired;
        let ratios: Vec<f64> = ratios.iter().flatten().copied().collect();
        match crate::pooled::mean(&ratios, maximise).filter(|_| usable) {
            None => (
                "infra_failed",
                "a run has no value, or no candidate/record ratio above zero".to_string(),
            ),
            Some(ratio) => {
                let on = format!(
                    "candidate/record = {ratio} on the same samples, the geometric mean of {} runs",
                    runs.len()
                );
                if clears(ratio) {
                    ("promoted", format!("{on} (bar {m})"))
                } else {
                    ("valid_not_promoted", format!("{on}: not past the bar {m}"))
                }
            }
        }
    } else if !agree && a.stage == "baseline" {
        (
            "infra_failed",
            format!("independent runs disagree beyond {}: {values:?}", m / 2.0),
        )
    } else if !agree {
        (
            "infra_failed",
            format!(
                "independent runs disagree on clearing the bar {m}: {} {compared:?}",
                if paired { "candidate/record" } else { "values" }
            ),
        )
    } else if a.stage == "baseline" {
        if record.is_some() {
            return Err("baseline already recorded".into());
        }
        ("baseline", String::new())
    } else {
        let v = values[0].unwrap();
        match record_value {
            None => return Err(NO_BASELINE.into()),
            Some(rec) => {
                let ratio = ratios.iter().flatten().sum::<f64>() / ratios.len().max(1) as f64;
                let better = clears(if paired { ratio } else { v });
                if better && a.stage == "promotion" && paired {
                    (
                        "promoted",
                        format!("candidate/record = {ratio} on the same samples (bar {m})"),
                    )
                } else if better && a.stage == "promotion" {
                    ("promoted", format!("{} beats {rec} by >= {m}", v))
                } else if better {
                    (
                        "valid_claim_better",
                        format!("claims {v} vs record {rec}; promotion decides"),
                    )
                } else if paired {
                    (
                        "valid_not_promoted",
                        format!(
                            "candidate/record = {ratio} on the same samples: not past the bar {m}"
                        ),
                    )
                } else {
                    (
                        "valid_not_promoted",
                        format!("{v} does not beat {rec} by {m}"),
                    )
                }
            }
        }
    };
    let mean = values.iter().flatten().sum::<f64>() / values.iter().flatten().count().max(1) as f64;
    let mut entry = json!({
        "schema": RESULTS_SCHEMA, "at": a.at, "stage": a.stage, "status": status, "reason": reason,
        "slug": slug, "commit": a.commit, "by": a.by, "model": a.model,
        "expr": spec.objective.expr, "value": if values.iter().all(Option::is_some) { json!(mean) } else { Value::Null },
        "record_before": record_value,
        // The step this entry was decided with: the spec's, which may change later.
        "min_improvement_bips": spec.objective.min_improvement_bips,
        "runs": runs.iter().map(|r| json!({"seed": r["seed"], "host": r["host"], "host_policy": r["host_policy"], "value": r["value"], "status": r["status"],
                                           "metrics": r["metrics"], "sandboxed": r["sandboxed"], "paired": r["paired"],
                                           // which inputs were scored (e.g. a fresh pool's provenance)
                                           "verify_detail": r["verify"]["detail"]})).collect::<Vec<_>>(),
    });
    // How the runs decided it, when not each on its own: the spec may change later.
    if pooled {
        entry["decision"] = "pooled".into();
    }
    if let Some(id) = submission {
        entry["submission"] = id.into();
        // Patch mode: the model comes from a patch header or a gate.json, untrusted.
        entry["model"] = header_text(a.model).into();
        for (k, v) in a.meta.map(meta_fields).unwrap_or_default() {
            entry[k] = v;
        }
    }
    let path = results_path(root, slug);
    let mut line = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
    line.push('\n');
    use std::io::Write;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut f| f.write_all(line.as_bytes()))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(entry)
}

/// The commit whose editable tree is the current record (for reverting a
/// merged attempt that wasn't promoted).
pub fn record_commit(root: &Path, slug: &str) -> Result<Option<String>, String> {
    Ok(current_record(&read_results(root, slug)?)
        .and_then(|r| r["commit"].as_str())
        .map(String::from))
}

// ---- comment ----

/// Neutralises markdown/HTML in untrusted text for a PR comment.
pub(crate) fn md(s: &str) -> String {
    s.chars()
        .take(300)
        .map(|c| match c {
            '<' | '>' | '&' | '`' | '|' | '[' | ']' | '@' | '*' | '_' | '#' => ' ',
            '\n' | '\r' => ' ',
            c => c,
        })
        .collect()
}

/// How many gate errors a PR comment lists.
const MAX_COMMENT_ERRORS: usize = 20;

/// A PR comment for a gate result and (if the gate passed) a score claim.
pub fn comment(gate: &Value, claim: Option<&Value>, entry: Option<&Value>) -> String {
    let mut out = String::from("<!-- cb:score -->\n### Challenge builder\n\n");
    if gate["ok"] != true {
        out += "**Refused by the gate.** Nothing was built or run.\n\n";
        let errors = gate["errors"].as_array().map_or(&[][..], Vec::as_slice);
        for e in errors.iter().take(MAX_COMMENT_ERRORS) {
            out += &format!("- {}\n", md(e.as_str().unwrap_or("?")));
        }
        if errors.len() > MAX_COMMENT_ERRORS {
            out += &format!(
                "\n…and {} more; the full list is in the workflow log.\n",
                errors.len() - MAX_COMMENT_ERRORS
            );
        }
        return out;
    }
    if gate["type"] == "research" {
        return crate::research::comment::comment(gate, claim, entry);
    }
    let slug = md(gate["slug"].as_str().unwrap_or("?"));
    out += &format!("Challenge: `{slug}`\n\n");
    let patch = gate["mode"] == "patch";
    if patch {
        let id = md(gate["submission"].as_str().unwrap_or("?"));
        // `md` is shared with in-place comments; invisible characters are dropped first.
        let summary = gate["declaration"]["summary"].as_str();
        match summary.map(|s| md(&patch::strip_invisible(s))) {
            Some(summary) if !summary.trim().is_empty() => {
                out += &format!("Submission: `{id}` — {}\n\n", summary.trim())
            }
            _ => out += &format!("Submission: `{id}`\n\n"),
        }
    }
    match claim {
        None => out += "No score was produced (the score job failed before writing one).\n",
        Some(c) => {
            let num = |v: &Value| {
                v.as_f64()
                    .map(|x| format!("{x}"))
                    .unwrap_or_else(|| "-".into())
            };
            out += &format!(
                "| status | {} | value | {} ({}) |\n|---|---|---|---|\n\n",
                md(c["status"].as_str().unwrap_or("?")),
                num(&c["value"]),
                md(c["expr"].as_str().unwrap_or("?"))
            );
            if let Some(r) = c["reason"].as_str() {
                out += &format!("Reason: {}\n\n", md(r));
            }
            if let Some(g) = c["metrics"]["guard"].as_str() {
                out += &format!(
                    "Wall-time guard: {} (speedup {})\n\n",
                    md(g),
                    num(&c["metrics"]["wall_speedup"])
                );
            }
        }
    }
    if let Some(e) = entry {
        out += &format!(
            "Recorded as `{}`: {}\n\n",
            md(e["status"].as_str().unwrap_or("?")),
            md(e["reason"].as_str().unwrap_or(""))
        );
    }
    out += if gate["decision"] == "pooled" {
        if patch {
            "_This score is a claim from the PR run. A patch that verifies is landed on main and scored several times with fresh seeds; the mean of those runs decides the record._\n"
        } else {
            "_This score is a claim from the PR run. On merge, the mean of several clean runs on `main` with fresh seeds decides the record._\n"
        }
    } else if patch {
        "_This score is a claim from the PR run. A patch that verifies is landed on main and scored twice with fresh seeds; that decides the record._\n"
    } else {
        "_This score is a claim from the PR run. On merge, two clean runs on `main` with fresh seeds decide the record._\n"
    };
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::challenge::scaffold;
    use crate::patchgate::tests::{patch_repo, P40};

    pub(crate) fn sh(dir: &Path, script: &str) {
        let ok = Command::new("bash")
            .args(["-c", &format!("set -e; export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t; {script}")])
            .current_dir(dir)
            .status()
            .unwrap()
            .success();
        assert!(ok, "{script}");
    }

    /// A repo with an open data challenge (golomb-like) committed on main.
    pub(crate) fn repo() -> PathBuf {
        let dir = paths::scratch("repo");
        let ch = scaffold(&dir.join("challenges"), "toy", "math", None).unwrap();
        let spec = std::fs::read_to_string(ch.join("challenge.toml"))
            .unwrap()
            .replace("status    = \"draft\"", "status    = \"open\"")
            .replace("max_bytes = 8388608", "max_bytes = 64");
        std::fs::write(ch.join("challenge.toml"), spec).unwrap();
        std::fs::write(ch.join("verifier/run"), "#!/usr/bin/env bash\nif [ \"$(cat candidate/answer)\" -le 100 ]; then echo '{\"ok\": true}'; else echo '{\"ok\": false}'; exit 1; fi\n").unwrap();
        std::fs::write(ch.join("bench/run"), "#!/usr/bin/env bash\necho \"{\\\"metrics\\\": {\\\"value\\\": $(cat candidate/answer)}}\"\n").unwrap();
        std::fs::write(ch.join("candidate/answer"), "50\n").unwrap();
        std::fs::write(ch.join("baseline/answer"), "50\n").unwrap();
        std::fs::create_dir_all(dir.join(".github/workflows")).unwrap();
        std::fs::write(dir.join(".github/workflows/x.yml"), "on: push\n").unwrap();
        sh(
            &dir,
            "git init -q -b main && git add -A && git commit -qm base",
        );
        dir
    }

    pub(crate) fn head(dir: &Path, script: &str) -> String {
        sh(
            dir,
            &format!(
                "git checkout -q --detach main && {script} && git add -A && git commit -qm pr"
            ),
        );
        git_str(dir, &["rev-parse", "HEAD"]).unwrap()
    }

    /// Two baseline scores, then `record` at stage `baseline`.
    pub(crate) fn record_baseline(root: &Path) {
        let b = [
            score(root, "toy", Source::Baseline, false, None).unwrap(),
            score(root, "toy", Source::Baseline, false, None).unwrap(),
        ];
        let at = Attempt {
            stage: "baseline",
            commit: "c0",
            by: "baseline",
            model: "",
            at: "t0",
            submission: None,
            meta: None,
        };
        assert_eq!(record(root, "toy", &b, &at).unwrap()["status"], "baseline");
    }

    /// Appends a `promoted` entry for patch `id` to toy's results.jsonl, with the file's
    /// `patch_sha` when it exists.
    pub(crate) fn promote(root: &Path, id: &str) {
        use std::io::Write;
        let mut entry = json!({"schema": RESULTS_SCHEMA, "slug": "toy", "stage": "promotion",
                           "status": "promoted", "submission": id, "commit": "c1", "value": 45.0});
        if let Ok(sha) = patch_blob_id(root, "toy", id) {
            entry["patch_sha"] = sha.into();
        }
        std::fs::OpenOptions::new()
            .append(true)
            .open(results_path(root, "toy"))
            .and_then(|mut f| writeln!(f, "{entry}"))
            .unwrap();
    }

    /// `patch_repo()` with a recorded baseline and `alice-first` promoted from PR 7, its
    /// header fields recorded as `record` writes them.
    pub(crate) fn patch_repo_with_results() -> PathBuf {
        use std::io::Write;
        let dir = patch_repo();
        let root = dir.join("challenges");
        record_baseline(&root);
        let entry = json!({"schema": RESULTS_SCHEMA, "slug": "toy", "stage": "promotion", "at": "t2",
                           "status": "promoted", "submission": "alice-first", "commit": "c1", "value": 45.0,
                           "by": "alice", "model": "m1", "builds_on": "baseline", "summary": "lower",
                           "harness": "h", "pr": 7});
        std::fs::OpenOptions::new()
            .append(true)
            .open(results_path(&root, "toy"))
            .and_then(|mut f| writeln!(f, "{entry}"))
            .unwrap();
        dir
    }

    #[test]
    fn gate_allows_an_editable_change_and_exports_it() {
        let dir = repo();
        let h = head(&dir, "echo 60 > challenges/toy/candidate/answer");
        let out = paths::scratch("gate-out");
        let g = gate(&dir, "challenges", "main", &h, &out);
        assert!(g.errors.is_empty(), "{:?}", g.errors);
        assert_eq!(g.slug.as_deref(), Some("toy"));
        assert_eq!(g.mode.as_deref(), Some("inplace"));
        assert_eq!(g.json("main", &h)["mode"], "inplace");
        assert_eq!(
            std::fs::read_to_string(out.join("challenges/toy/candidate/answer")).unwrap(),
            "60\n"
        );
    }

    #[test]
    fn esc_escapes_control_characters_only() {
        assert_eq!(esc("a/b \"c\" é"), "a/b \"c\" é");
        assert_eq!(esc("x\n::y\r\t\u{1b}"), "x\\n::y\\r\\t\\u{1b}");
    }

    #[test]
    fn gate_refusals() {
        let dir = repo();
        let cases = [
            ("workflow edit", "echo pwn >> .github/workflows/x.yml"),
            (
                "score.json written",
                "echo '{}' > challenges/toy/score.json",
            ),
            ("verifier edit", "echo exit 0 > challenges/toy/verifier/run"),
            (
                "symlink",
                "ln -s ../verifier/run challenges/toy/candidate/link",
            ),
            (
                "over size cap",
                "head -c 100 /dev/zero | tr '\\0' 1 > challenges/toy/candidate/answer",
            ),
            (
                "two places",
                "echo 1 > challenges/toy/candidate/answer && echo x > README.md",
            ),
        ];
        for (name, script) in cases {
            let h = head(&dir, script);
            let g = gate(&dir, "challenges", "main", &h, &paths::scratch("gate-out"));
            assert!(!g.errors.is_empty(), "{name} was allowed");
            eprintln!("{name}: {:?}", g.errors);
        }
    }

    #[test]
    fn score_and_record_flow() {
        let dir = repo();
        let root = dir.join("challenges");
        let run = |src: Source| score(&root, "toy", src, false, None).unwrap();
        let at = Attempt {
            stage: "baseline",
            commit: "c0",
            by: "baseline",
            model: "",
            at: "t0",
            submission: None,
            meta: None,
        };
        let b = [run(Source::Baseline), run(Source::Baseline)];
        assert_eq!(b[0]["status"], "valid", "{}", b[0]);
        assert_eq!(record(&root, "toy", &b, &at).unwrap()["status"], "baseline");
        assert!(record(&root, "toy", &b, &at).is_err()); // only once

        // Better (math family here: direction maximise, value 60 > 50).
        std::fs::write(root.join("toy/candidate/answer"), "60\n").unwrap();
        let r = [run(Source::AsIs), run(Source::AsIs)];
        let e = record(
            &root,
            "toy",
            &r,
            &Attempt {
                stage: "promotion",
                commit: "c1",
                by: "alice",
                ..at
            },
        )
        .unwrap();
        assert_eq!(e["status"], "promoted", "{e}");
        assert_eq!(record_commit(&root, "toy").unwrap().as_deref(), Some("c1"));

        // Not better, and invalid.
        let r = [run(Source::Baseline), run(Source::Baseline)];
        assert_eq!(
            record(
                &root,
                "toy",
                &r,
                &Attempt {
                    stage: "promotion",
                    commit: "c2",
                    ..at
                }
            )
            .unwrap()["status"],
            "valid_not_promoted"
        );
        std::fs::write(root.join("toy/candidate/answer"), "500\n").unwrap();
        let r = [run(Source::AsIs)];
        assert_eq!(
            record(
                &root,
                "toy",
                &r,
                &Attempt {
                    stage: "pr",
                    commit: "c3",
                    ..at
                }
            )
            .unwrap()["status"],
            "rejected"
        );
        assert_eq!(read_results(&root, "toy").unwrap().len(), 4);
        assert_eq!(record_commit(&root, "toy").unwrap().as_deref(), Some("c1"));
    }

    /// #57: promotion scores the record's tree on the same sample and decides
    /// on candidate/record.
    #[test]
    fn paired_promotion() {
        let dir = repo();
        let root = dir.join("challenges");
        let base_sha = git_str(&dir, &["rev-parse", "HEAD"]).unwrap();
        let at = Attempt {
            stage: "baseline",
            commit: &base_sha,
            by: "baseline",
            model: "",
            at: "t0",
            submission: None,
            meta: None,
        };
        let b = [
            score(&root, "toy", Source::Baseline, false, None).unwrap(),
            score(&root, "toy", Source::Baseline, false, None).unwrap(),
        ];
        record(&root, "toy", &b, &at).unwrap();

        // The candidate in the working tree is 60; the record's tree is 50.
        std::fs::write(root.join("toy/candidate/answer"), "60\n").unwrap();
        let (commit, tree) = record_tree(&root, "toy").unwrap().unwrap();
        assert_eq!(commit, base_sha);
        assert_eq!(
            std::fs::read_to_string(tree.join("answer")).unwrap(),
            "50\n"
        );
        let run = || score(&root, "toy", Source::AsIs, false, Some((&commit, &tree))).unwrap();
        let r = [run(), run()];
        assert_eq!(r[0]["paired"]["ratio"], json!(1.2), "{}", r[0]);
        assert_eq!(r[0]["paired"]["value"], json!(50.0));

        // Paired against some other commit: refused.
        let mut stale = r.clone();
        for x in &mut stale {
            x["paired"]["commit"] = "deadbeef".into();
        }
        let p = Attempt {
            stage: "promotion",
            commit: "c1",
            ..at
        };
        assert_eq!(
            record(&root, "toy", &stale, &p).unwrap()["status"],
            "infra_failed"
        );
        let e = record(&root, "toy", &r, &p).unwrap();
        assert_eq!(e["status"], "promoted", "{e}");
        assert!(e["reason"].as_str().unwrap().contains("same samples"));
        assert_eq!(e["runs"][0]["paired"]["ratio"], json!(1.2));
    }

    /// `repo` as a machine-scored challenge with a 5% step and this decision, its baseline
    /// recorded: the challenges directory, and one promotion run of 60 paired against it.
    fn decision_repo(direction: &str, decision: &str) -> (PathBuf, Value) {
        let dir = repo();
        let root = dir.join("challenges");
        let toml = root.join("toy/challenge.toml");
        let text = std::fs::read_to_string(&toml).unwrap();
        let text: String = text
            .lines()
            .map(|l| match l.split_whitespace().next() {
                Some("family") => "family = \"resource\"\n".into(),
                Some("direction") => format!("direction = \"{direction}\"\n"),
                Some("min_improvement_bips") => {
                    format!("min_improvement_bips = 500\n{decision}\n")
                }
                _ => format!("{l}\n"),
            })
            .collect();
        std::fs::write(&toml, text).unwrap();
        record_baseline(&root);
        let tree = root.join("toy/baseline");
        std::fs::write(root.join("toy/candidate/answer"), "60\n").unwrap();
        let run = score(&root, "toy", Source::AsIs, false, Some(("c0", &tree))).unwrap();
        assert_eq!(run["paired"]["ratio"], json!(1.2), "{run}");
        (root, run)
    }

    /// `run` once for each of `ratios`, as if each machine had measured that.
    fn with_ratios(run: &Value, ratios: &[Value]) -> Vec<Value> {
        let one = |r: &Value| {
            let mut run = run.clone();
            run["paired"]["ratio"] = r.clone();
            run
        };
        ratios.iter().map(one).collect()
    }

    /// What `runs` decide against the baseline; the file is left as it was.
    fn decided(root: &Path, runs: &[Value]) -> Value {
        let path = results_path(root, "toy");
        let before = std::fs::read(&path).unwrap();
        let e = record(root, "toy", runs, &PROMOTE).unwrap();
        std::fs::write(&path, before).unwrap();
        e
    }

    fn numbers(ratios: &[f64]) -> Vec<Value> {
        ratios.iter().map(|r| json!(r)).collect()
    }

    const PROMOTE: Attempt = Attempt {
        stage: "promotion",
        commit: "c1",
        by: "alice",
        model: "",
        at: "t1",
        submission: None,
        meta: None,
    };

    const POOLED: &str = "decision = \"pooled\"";

    /// Runs on either side of the bar: undecided when each decides on its own, decided when
    /// they are pooled.
    #[test]
    fn a_pooled_promotion_is_decided_on_the_mean_of_its_runs() {
        let split = [1.2, 1.04];
        for each in ["", "decision = \"each\""] {
            let (root, run) = decision_repo("maximise", each);
            let e = decided(&root, &with_ratios(&run, &numbers(&split)));
            assert_eq!(e["status"], "infra_failed", "{e}");
            assert!(e.get("decision").is_none(), "{e}");
        }
        let (root, run) = decision_repo("maximise", POOLED);
        let decide = |ratios: &[f64]| {
            let e = decided(&root, &with_ratios(&run, &numbers(ratios)));
            assert_eq!(e["decision"], "pooled", "{e}");
            assert_eq!(e["value"], json!(60.0), "{e}");
            assert_eq!(e["runs"].as_array().unwrap().len(), ratios.len());
            (
                e["status"].as_str().unwrap().to_string(),
                e["reason"].as_str().unwrap().to_string(),
            )
        };
        // √(1.2 × 1.04) = 1.1171…
        let (status, reason) = decide(&split);
        assert_eq!(status, "promoted", "{reason}");
        assert!(
            reason.starts_with("candidate/record = 1.117")
                && reason
                    .ends_with(" on the same samples, the geometric mean of 2 runs (bar 0.05)"),
            "{reason}"
        );
        // The arithmetic mean of these is past the bar; the geometric mean is not.
        assert_eq!(decide(&[1.45, 0.75]).0, "valid_not_promoted");
        // On the bar, in any number of runs; and one run's last digit short of it.
        for n in 2..=8 {
            let mut r = vec![1.05; n];
            assert_eq!(decide(&r).0, "promoted", "{n}");
            r[n - 1] = 1.05f64.next_down();
            let (status, reason) = decide(&r);
            assert_eq!(status, "valid_not_promoted", "{n}");
            assert_eq!(
                reason,
                format!(
                    "candidate/record = {} on the same samples, the geometric mean of {n} runs: not past the bar 0.05",
                    1.05f64.next_down()
                )
            );
        }
        // A lower score is better: the same, mirrored.
        let (root, run) = decision_repo("minimise", POOLED);
        for (ratios, status) in [
            ([0.97, 0.9], "promoted"),
            ([0.95, 0.95], "promoted"),
            ([0.95, 0.95f64.next_up()], "valid_not_promoted"),
            ([1.2, 1.2], "valid_not_promoted"),
        ] {
            let r = with_ratios(&run, &numbers(&ratios));
            let e = decided(&root, &r);
            assert_eq!(e["status"], status, "{e}");
        }
    }

    /// What a pooled promotion refuses, and what still ends it without a verdict on the mean.
    #[test]
    fn a_pooled_promotion_needs_2_to_8_usable_paired_runs() {
        let (root, run) = decision_repo("maximise", POOLED);
        let good = |n: usize| with_ratios(&run, &vec![json!(1.2); n]);
        let entries = || read_results(&root, "toy").unwrap().len();
        let before = entries();
        for n in [0, 1, 9] {
            let e = record(&root, "toy", &good(n), &PROMOTE).unwrap_err();
            assert!(
                e.contains("needs 2 to 8 runs") && e.contains(&format!("got {n}")),
                "{e}"
            );
        }
        // A run that was not paired is the caller's mistake: nothing is recorded.
        let mut r = good(3);
        r[1]["paired"] = Value::Null;
        let e = record(&root, "toy", &r, &PROMOTE).unwrap_err();
        assert!(e.contains("--against-record"), "{e}");
        assert_eq!(entries(), before);
        // A baseline is still two runs, and a claim one.
        let baseline = Attempt {
            stage: "baseline",
            ..PROMOTE
        };
        assert!(record(&root, "toy", &good(3), &baseline)
            .unwrap_err()
            .contains("needs 2 run(s), got 3"));
        let pr = Attempt {
            stage: "pr",
            ..PROMOTE
        };
        assert!(record(&root, "toy", &good(2), &pr)
            .unwrap_err()
            .contains("needs 1 run(s), got 2"));

        let status = |r: &[Value]| {
            let e = decided(&root, r);
            assert_eq!(e["decision"], "pooled");
            (
                e["status"].as_str().unwrap().to_string(),
                e["reason"].as_str().unwrap().to_string(),
            )
        };
        // Ratios that are not numbers above zero, whatever the others say.
        for bad in [json!(0.0), json!(-1.2), Value::Null, json!("1.2")] {
            let r = with_ratios(&run, &[json!(1.2), json!(1.2), bad.clone()]);
            let (s, reason) = status(&r);
            assert_eq!(s, "infra_failed", "{bad}: {reason}");
            assert!(
                reason.contains("no candidate/record ratio above zero"),
                "{reason}"
            );
        }
        let mut r = good(2);
        r[0]["value"] = Value::Null;
        assert_eq!(status(&r).0, "infra_failed");
        // Another record than the current one.
        let mut r = good(2);
        r[1]["paired"]["commit"] = "deadbeef".into();
        let (s, reason) = status(&r);
        assert_eq!(s, "infra_failed");
        assert!(
            reason.contains("paired against a record other than"),
            "{reason}"
        );
        // One run that failed fails the attempt; one that was rejected rejects it.
        let mut r = good(8);
        r[7]["status"] = "rejected".into();
        r[7]["reason"] = "verify failed".into();
        r[7]["paired"] = Value::Null;
        let (s, reason) = status(&r);
        assert_eq!(s, "rejected");
        assert!(reason.contains("verify failed"), "{reason}");
        r[6]["status"] = "infra_failed".into();
        assert_eq!(status(&r).0, "infra_failed");
    }

    /// What the feed, the site and the brief say of a pooled challenge, and that they say
    /// nothing new of any other.
    #[test]
    fn the_feed_and_the_site_say_when_runs_are_decided_together() {
        let build = |decision: &str| {
            let (root, run) = decision_repo("maximise", decision);
            let runs = with_ratios(&run, &numbers(&[1.2, 1.06]));
            let e = record(&root, "toy", &runs, &PROMOTE).unwrap();
            assert_eq!(e["status"], "promoted", "{e}");
            let out = paths::scratch("pooled-site");
            crate::feed::build(&root, &out, "https://x", "2026-12-22T00:00:00Z").unwrap();
            let read = |p: &str| std::fs::read_to_string(out.join(p)).unwrap();
            let json = |p: &str| serde_json::from_str::<Value>(&read(p)).unwrap();
            (
                json("feeds/toy.json"),
                json("challenges.json")["challenges"][0].clone(),
                read("toy/agent.md"),
                read("how/index.html"),
            )
        };
        let (feed, toy, brief, how) = build(POOLED);
        assert_eq!(feed["bar"]["decision"], "pooled");
        let pairing = feed["bar"]["pairing"].as_str().unwrap();
        assert!(pairing.contains("geometric mean"), "{pairing}");
        let label = feed["truth_label"].as_str().unwrap();
        assert!(label.contains("the mean of 2 to 8"), "{label}");
        assert_eq!(toy["judging"]["decision"], "pooled");
        assert_eq!(toy["judging"]["pairing"], pairing);
        assert_eq!(toy["attempts"][0]["decision"], "pooled");
        assert_eq!(toy["attempts"][1].get("decision"), None);
        let note = "the geometric mean of the runs must be at least 1.0500× the record";
        assert!(brief.contains(note), "{brief}");
        assert!(
            how.contains("more runs") && !how.contains("2 more runs"),
            "{how}"
        );
        assert!(!how.contains("two sandboxed runs"), "{how}");

        let (feed, toy, brief, how) = build("");
        assert_eq!(feed["bar"].get("decision"), None);
        assert_eq!(
            feed["bar"]["pairing"],
            "two independent runs on main must both clear the bar, or both miss it"
        );
        assert_eq!(feed["truth_label"], crate::feed::TRUTH_LABEL);
        assert_eq!(toy["judging"].get("decision"), None);
        assert_eq!(toy["attempts"][0].get("decision"), None);
        let note = "both runs must measure at least 1.0500× the record";
        assert!(brief.contains(note), "{brief}");
        assert!(
            how.contains("2 more runs") && how.contains("two sandboxed runs"),
            "{how}"
        );
    }

    /// Without a record there is nothing to pair against, and the message says so.
    #[test]
    fn a_pooled_promotion_without_a_baseline_says_so() {
        let (root, mut run) = decision_repo("maximise", POOLED);
        std::fs::write(root.join("toy/results.jsonl"), "").unwrap();
        run["paired"] = Value::Null;
        let e = record(&root, "toy", &[run.clone(), run], &PROMOTE).unwrap_err();
        assert!(
            e.contains("run the promote workflow with baseline first"),
            "{e}"
        );
    }

    /// Each entry keeps the step it was decided with, whatever the spec says later.
    #[test]
    fn an_entry_records_the_step_it_was_decided_with() {
        let dir = repo();
        let root = dir.join("challenges");
        let at = Attempt {
            stage: "baseline",
            commit: "c0",
            by: "b",
            model: "",
            at: "t",
            submission: None,
            meta: None,
        };
        let v = |x: f64| json!({"slug": "toy", "status": "valid", "value": x});
        let e = record(&root, "toy", &[v(50.0), v(50.0)], &at).unwrap();
        assert_eq!(e["min_improvement_bips"], 100, "{e}");
        let toml = root.join("toy/challenge.toml");
        let spec = std::fs::read_to_string(&toml).unwrap();
        assert!(spec.contains("min_improvement_bips = 100"));
        std::fs::write(
            &toml,
            spec.replacen(
                "min_improvement_bips = 100",
                "min_improvement_bips = 250",
                1,
            ),
        )
        .unwrap();
        let p = Attempt {
            stage: "promotion",
            commit: "c1",
            ..at
        };
        let e = record(&root, "toy", &[v(60.0), v(60.0)], &p).unwrap();
        assert_eq!(
            (e["status"].as_str(), e["min_improvement_bips"].as_u64()),
            (Some("promoted"), Some(250)),
            "{e}"
        );
        let all = read_results(&root, "toy").unwrap();
        assert_eq!(
            all.iter()
                .map(|e| e["min_improvement_bips"].as_u64())
                .collect::<Vec<_>>(),
            [Some(100), Some(250)]
        );
    }

    /// A bench that prints `{"error": …}` without `"infra": true` blames the
    /// candidate: `rejected`, a verdict the drain does not retry. Only the
    /// judge's infra flag, or no JSON at all, is the infrastructure's.
    #[test]
    fn a_failed_bench_is_a_rejection() {
        let dir = repo();
        let root = dir.join("challenges");
        record_baseline(&root);
        let bench = |body: &str| {
            std::fs::write(
                root.join("toy/bench/run"),
                format!("#!/usr/bin/env bash\n{body}\n"),
            )
            .unwrap()
        };
        let run = || score(&root, "toy", Source::AsIs, false, None).unwrap();

        bench(r#"printf '%s\n' '{"error": "time limit\nexceeded at workload[3]"}'; exit 1"#);
        let r = [run(), run()];
        assert_eq!(r[0]["status"], "rejected", "{}", r[0]);
        assert_eq!(
            r[0]["reason"], "bench: time limit exceeded at workload[3]",
            "one line"
        );
        let at = Attempt {
            stage: "promotion",
            commit: "c1",
            by: "alice",
            model: "",
            at: "t1",
            submission: None,
            meta: None,
        };
        assert_eq!(record(&root, "toy", &r, &at).unwrap()["status"], "rejected");

        // Bounded like verify's detail.
        bench(&format!(
            "printf '%s\\n' '{{\"error\": \"{}\"}}'; exit 1",
            "x".repeat(5000)
        ));
        let r = run();
        assert_eq!(r["status"], "rejected", "{r}");
        assert_eq!(
            r["reason"].as_str().unwrap().chars().count(),
            "bench: ".len() + 2000
        );

        // The judge's own infrastructure flag, and no JSON object at all, stay
        // infrastructure failures.
        bench(r#"printf '%s\n' '{"error": "reference failed", "infra": true}'; exit 2"#);
        assert_eq!(run()["status"], "infra_failed");
        bench("echo boom; exit 1");
        assert_eq!(run()["status"], "infra_failed");
        bench("exit 137");
        assert_eq!(run()["status"], "infra_failed");

        // A bench that prints metrics scores as before.
        bench(r#"echo '{"metrics": {"value": 50}}'"#);
        assert_eq!(run()["status"], "valid");
    }

    #[test]
    fn disagreeing_runs_are_infra_failures() {
        let dir = repo();
        let root = dir.join("challenges");
        let at = Attempt {
            stage: "baseline",
            commit: "c0",
            by: "b",
            model: "",
            at: "t",
            submission: None,
            meta: None,
        };
        let v = |x: f64| json!({"slug": "toy", "status": "valid", "value": x});
        assert_eq!(
            record(&root, "toy", &[v(50.0), v(51.0)], &at).unwrap()["status"],
            "infra_failed"
        );
    }

    /// Promotion runs agree when they reach the same verdict, however far
    /// apart their values are (#76: 1.102 and 1.094 against a 1% bar).
    #[test]
    fn promotion_runs_agree_on_the_verdict() {
        let dir = repo();
        let root = dir.join("challenges");
        let base = Attempt {
            stage: "baseline",
            commit: "c0",
            by: "b",
            model: "",
            at: "t",
            submission: None,
            meta: None,
        };
        let v = |x: f64| json!({"slug": "toy", "status": "valid", "value": x});
        record(&root, "toy", &[v(50.0), v(50.0)], &base).unwrap();
        let p = Attempt {
            stage: "promotion",
            commit: "c1",
            ..base
        };
        // One clears the bar, one doesn't: a real disagreement.
        let e = record(&root, "toy", &[v(60.0), v(50.2)], &p).unwrap();
        assert_eq!(e["status"], "infra_failed", "{e}");
        assert!(e["reason"].as_str().unwrap().contains("clearing the bar"));
        // Both miss, though far apart: not promoted.
        let e = record(&root, "toy", &[v(50.1), v(45.0)], &p).unwrap();
        assert_eq!(e["status"], "valid_not_promoted", "{e}");
        // Both clear, 7% apart: promoted.
        let e = record(&root, "toy", &[v(60.0), v(56.0)], &p).unwrap();
        assert_eq!(e["status"], "promoted", "{e}");
    }

    /// Runtime containment (#13). Linux CI only (needs sudo, unshare, setpriv);
    /// CI sets CB_REQUIRE_SANDBOX so it can't silently skip.
    #[test]
    fn sandbox_contains_the_candidate() {
        if std::env::var_os("CB_REQUIRE_SANDBOX").is_none() {
            eprintln!("skipped: set CB_REQUIRE_SANDBOX on a Linux runner");
            return;
        }
        let ws = paths::scratch("sandbox");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(ws.join("secret"), "judge-only").unwrap();
        let _ = Command::new("chmod").args(["-R", "a+rX"]).arg(&ws).status();
        let env = vec![("CB_PERF_BLOCKS".to_string(), "4".to_string())];
        let sh = |cmd: &str| run_in(true, &env, &ws, cmd, 42);
        assert_eq!(sh("id -u").stdout.trim(), "65534");
        assert_eq!(sh("echo $CB_SEED $CB_PERF_BLOCKS").stdout.trim(), "42 4");
        assert!(!sh("echo pwn > score.json").ok, "wrote into the workspace");
        assert!(!sh("echo pwn >> secret").ok, "modified a judge file");
        assert!(!sh("exec 3<>/dev/tcp/1.1.1.1/53").ok, "reached the network");
        assert!(!sh("sudo -n true").ok, "escalated with sudo");
        let envs = sh("env").stdout;
        assert!(
            !envs.contains("TOKEN") && !envs.contains("ACTIONS_") && !envs.contains("GITHUB_"),
            "{envs}"
        );
    }

    /// The build sandbox (#51), on a Linux runner: the build runs as us but
    /// can only write its outputs; cache writes vanish; nothing outlives it.
    #[test]
    fn build_sandbox_contains_the_build() {
        if std::env::var_os("CB_REQUIRE_SANDBOX").is_none() {
            eprintln!("skipped: set CB_REQUIRE_SANDBOX on a Linux runner");
            return;
        }
        assert!(preflight::build_sandbox_available());
        let home = std::env::var("HOME").unwrap();
        let cache = format!("{home}/.cache/cb-build-sandbox-test");
        let ws = paths::scratch("build-sandbox");
        std::fs::create_dir_all(ws.join(".bin")).unwrap();
        std::fs::write(ws.join(".bin/reference"), "judge").unwrap();
        let bs = crate::challenge::BuildSandbox {
            writable: vec![cache.clone()],
            outputs: vec![".bin/candidate".into()],
        };
        let sh = |cmd: &str| preflight::run_mode(preflight::Mode::Build(&bs), &[], &ws, cmd, 0);
        let me = unsafe { libc::getuid() }.to_string();
        assert_eq!(sh("id -u").stdout.trim(), me);
        assert_eq!(
            sh("id -G").stdout.trim(),
            sh("id -g").stdout.trim(),
            "groups not cleared"
        );
        assert!(sh("echo built > .bin/candidate").ok, "output not writable");
        assert_eq!(
            std::fs::read_to_string(ws.join(".bin/candidate")).unwrap(),
            "built\n"
        );
        assert!(
            sh(&format!("echo x > {cache}/f && cat {cache}/f")).ok,
            "cache not writable inside"
        );
        assert!(
            !Path::new(&cache).join("f").exists(),
            "cache write outlived the build"
        );
        for (what, cmd) in [
            ("reference", "echo pwn > .bin/reference"),
            ("workspace", "echo pwn > score.json"),
            ("home", "echo pwn > \"$HOME/.cb-pwn\""),
            (
                "runner work dir",
                "touch \"$GITHUB_WORKSPACE/pwn\" || touch \"$HOME/work/pwn\"",
            ),
            ("toolcache", "touch /opt/pwn"),
            ("network", "exec 3<>/dev/tcp/1.1.1.1/53"),
            ("sudo", "sudo -n true"),
            ("docker", "test -w /var/run/docker.sock && echo > /dev/null"),
        ] {
            assert!(!sh(cmd).ok, "{what}: {cmd} succeeded");
        }
        assert_eq!(
            std::fs::read_to_string(ws.join(".bin/reference")).unwrap(),
            "judge"
        );
        // Nothing outlives the build.
        sh("(sleep 30; echo late > /tmp/cb-late) & disown; exit 0");
        std::thread::sleep(std::time::Duration::from_millis(500));
        let ps = Command::new("pgrep")
            .args(["-f", "sleep 30"])
            .output()
            .unwrap();
        assert!(
            !ps.status.success(),
            "a background process survived the build"
        );
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn comment_neutralises_untrusted_text() {
        let gate = json!({"ok": true, "slug": "toy"});
        let claim = json!({"status": "valid", "value": 1.5, "expr": "speedup", "reason": "<img src=x onerror=1> @everyone [x](javascript:1)"});
        let c = comment(&gate, Some(&claim), None);
        assert!(
            !c.contains("<img") && !c.contains("@everyone") && !c.contains("]("),
            "{c}"
        );
        let refused = comment(&json!({"ok": false, "errors": ["x: outside"]}), None, None);
        assert!(refused.contains("Refused"));
    }

    #[test]
    fn a_comment_lists_at_most_twenty_gate_errors() {
        let errors: Vec<String> = (0..25).map(|i| format!("problem {i:02}")).collect();
        let gate = json!({"ok": false, "type": "simple", "mode": "patch", "slug": "toy", "errors": errors});
        let c = comment(&gate, None, None);
        assert!(c.contains("problem 19") && !c.contains("problem 20"), "{c}");
        assert!(c.contains("and 5 more"));
    }

    #[test]
    fn comment_for_a_patch_submission() {
        let gate = json!({"ok": true, "type": "simple", "mode": "patch", "slug": "toy", "submission": "bob-lower",
                          "declaration": {"summary": "lower <script>@everyone"}});
        let c = comment(
            &gate,
            Some(&json!({"status": "valid", "value": 40.0, "expr": "value"})),
            None,
        );
        assert!(c.contains("Submission: `bob-lower`"));
        assert!(!c.contains("<script>") && !c.contains("@everyone"));
        assert!(c.contains("landed on main and scored twice"));
        assert!(!c.contains("On merge"));
        // Pooled: how many runs is the workflow's choice, and their mean decides.
        let mut pooled = gate.clone();
        pooled["decision"] = "pooled".into();
        let c = comment(&pooled, None, None);
        assert!(c.contains("the mean of those runs decides"), "{c}");
        assert!(!c.contains("twice"), "{c}");
        pooled["mode"] = "inplace".into();
        let c = comment(&pooled, None, None);
        assert!(
            c.contains("On merge, the mean of several clean runs"),
            "{c}"
        );
        assert!(!c.contains("two"), "{c}");
    }

    /// `gate.json` says that a challenge pools, and only then.
    #[test]
    fn the_gate_names_a_pooled_decision() {
        for (decision, want) in [("", Value::Null), (POOLED, json!("pooled"))] {
            let (root, _) = decision_repo("maximise", decision);
            let dir = root.parent().unwrap();
            sh(dir, "git add -A && git commit -qm x");
            let h = head(dir, "echo 61 > challenges/toy/candidate/answer");
            let g = gate(dir, "challenges", "main", &h, &paths::scratch("g"));
            let j = g.json("main", &h);
            assert_eq!(j["ok"], true, "{j}");
            assert_eq!(j["decision"], want);
            assert_eq!(j.get("decision").is_some(), !want.is_null());
        }
    }

    #[test]
    fn the_submission_line_carries_no_invisible_characters() {
        let all: String = crate::patch::tests::INVISIBLE.iter().collect();
        let gate = json!({"ok": true, "mode": "patch", "slug": "toy", "submission": "bob-lower",
                          "declaration": {"summary": format!("lower{all}er")}});
        let c = comment(&gate, None, None);
        let line = c.lines().find(|l| l.starts_with("Submission:")).unwrap();
        assert_eq!(line, "Submission: `bob-lower` — lowerer");
    }

    #[test]
    fn header_text_drops_every_invisible_character() {
        let all: String = crate::patch::tests::INVISIBLE.iter().collect();
        assert_eq!(header_text(&format!("a{all}b")), "ab");
    }

    #[test]
    fn patch_comment_neutralises_the_id_and_survives_missing_fields() {
        // An id from the gate goes through `md` too, and a gate without one still comments.
        let gate = json!({"ok": true, "mode": "patch", "slug": "toy", "submission": "x`<b>[y](z)@a",
                          "declaration": {"summary": null}});
        let c = comment(&gate, None, None);
        assert!(
            !c.contains("<b>") && !c.contains("](") && !c.contains("@a"),
            "{c}"
        );
        let c = comment(
            &json!({"ok": true, "mode": "patch", "slug": "toy", "submission": null}),
            None,
            None,
        );
        assert!(c.contains("Submission: `?`") && !c.contains(" — "), "{c}");
        let refused = comment(
            &json!({"ok": false, "mode": "patch", "submission": null, "errors": ["e"]}),
            None,
            None,
        );
        assert!(
            refused.contains("Refused") && !refused.contains("Submission:"),
            "{refused}"
        );
    }

    #[test]
    fn inplace_comment_is_unchanged() {
        let gate = json!({"ok": true, "mode": "inplace", "slug": "toy"});
        let c = comment(
            &gate,
            Some(&json!({"status": "valid", "value": 1.0, "expr": "v"})),
            None,
        );
        assert_eq!(
            c,
            "<!-- cb:score -->\n### Challenge builder\n\nChallenge: `toy`\n\n| status | valid | value | 1 (v) |\n|---|---|---|---|\n\n_This score is a claim from the PR run. On merge, two clean runs on `main` with fresh seeds decide the record._\n"
        );
    }

    #[test]
    fn score_a_patch_file_and_a_landed_id() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let f = dir.join("p.patch");
        std::fs::write(&f, P40).unwrap();
        let t = patched_tree(&root, "toy", &f).unwrap();
        let c = score(&root, "toy", Source::Tree(&t), false, None).unwrap();
        assert_eq!(c["status"], "valid");
        assert_eq!(c["value"], 40.0);
        let t = patched_tree(
            &root,
            "toy",
            &root.join("toy/submissions/alice-first.patch"),
        )
        .unwrap();
        assert_eq!(
            score(&root, "toy", Source::Tree(&t), false, None).unwrap()["value"],
            45.0
        );
        assert!(score(&root, "toy", Source::AsIs, false, None)
            .unwrap_err()
            .contains("patch mode"));
    }

    #[test] // Review Focus 3
    fn pairing_works_when_the_record_is_the_baseline_or_the_candidate_itself() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        record_baseline(&root); // results.jsonl: baseline, submission "baseline"
        let (id, tree) = record_tree(&root, "toy").unwrap().unwrap();
        assert_eq!(id, "baseline");
        let cand = patched_tree(
            &root,
            "toy",
            &root.join("toy/submissions/alice-first.patch"),
        )
        .unwrap();
        let c = score(&root, "toy", Source::Tree(&cand), false, Some((&id, &tree))).unwrap();
        assert_eq!(c["paired"]["submission"], "baseline");
        assert_eq!(c["paired"]["ratio"], 45.0 / 50.0);
        promote(&root, "alice-first"); // helper: append a promoted entry
        let (id, tree) = record_tree(&root, "toy").unwrap().unwrap();
        assert_eq!(id, "alice-first");
        let c = score(&root, "toy", Source::Tree(&cand), false, Some((&id, &tree))).unwrap();
        assert_eq!(c["paired"]["ratio"], 1.0);
    }

    /// One un-paired score claim for the landed patch `id`.
    fn claim_for(root: &Path, id: &str) -> Value {
        let t = patched_tree(
            root,
            "toy",
            &root.join(format!("toy/submissions/{id}.patch")),
        )
        .unwrap();
        score(root, "toy", Source::Tree(&t), false, None).unwrap()
    }

    /// Two scores of `tree`, as submission `id`, each paired against the current record.
    fn paired_runs_of(root: &Path, id: &str, tree: &Path) -> Vec<Value> {
        let (rec, rec_tree) = record_tree(root, "toy").unwrap().unwrap();
        (0..2)
            .map(|_| {
                score(
                    root,
                    "toy",
                    Source::Landed(id, tree),
                    false,
                    Some((&rec, &rec_tree)),
                )
                .unwrap()
            })
            .collect()
    }

    /// Two scores of the landed patch `id`, paired against the current record.
    fn paired_runs(root: &Path, id: &str) -> Vec<Value> {
        let t = patched_tree(
            root,
            "toy",
            &root.join(format!("toy/submissions/{id}.patch")),
        )
        .unwrap();
        paired_runs_of(root, id, &t)
    }

    /// Two paired scores, as submission `id`, of a tree whose answer is `n`.
    fn paired_runs_for_answer(root: &Path, id: &str, n: u32) -> Vec<Value> {
        let f = paths::scratch("answer-patch");
        std::fs::write(&f, P40.replace("+40", &format!("+{n}"))).unwrap();
        let t = patched_tree(root, "toy", &f).unwrap();
        paired_runs_of(root, id, &t)
    }

    #[test]
    fn patch_attempts_carry_their_identity_and_header() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        record_baseline(&root);
        let claim = claim_for(&root, "alice-first");
        let meta = json!({"builds_on": "baseline", "summary": "lower", "harness": "h", "pr": 7, "by_id": 99,
                          "patch_sha": "abc", "tree": claim["tree"], "extra": "dropped"});
        let a = Attempt {
            stage: "pr",
            commit: "c1",
            by: "alice",
            model: "m",
            at: "t1",
            submission: Some("alice-first"),
            meta: Some(&meta),
        };
        let e = record(&root, "toy", &[claim], &a).unwrap();
        assert_eq!(e["status"], "valid_claim_better");
        assert_eq!(e["submission"], "alice-first");
        assert_eq!(e["summary"], "lower");
        assert_eq!(e["pr"], 7);
        assert!(e.get("extra").is_none());
        // Controller ruling: the fixture's results.jsonl starts with another entry.
        let results = read_results(&root, "toy").unwrap();
        let base = results.iter().find(|e| e["stage"] == "baseline").unwrap();
        assert_eq!(base["submission"], "baseline");
    }

    #[test]
    fn promotion_decides_against_the_record_by_submission() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        record_baseline(&root);
        let runs = paired_runs(&root, "alice-first"); // two claims paired against "baseline"
        let a = Attempt {
            stage: "promotion",
            commit: "c2",
            by: "alice",
            model: "",
            at: "t2",
            submission: Some("alice-first"),
            meta: None,
        };
        assert_eq!(
            record(&root, "toy", &runs, &a).unwrap()["status"],
            "promoted"
        );
        assert_eq!(
            record_identity(current_record(&read_results(&root, "toy").unwrap()).unwrap()),
            Some("alice-first")
        );
        // Runs of another patch paired against "baseline" are now stale.
        let runs: Vec<Value> = runs
            .into_iter()
            .map(|mut r| {
                r["submission"] = "bob-x".into();
                r
            })
            .collect();
        let a2 = Attempt {
            submission: Some("bob-x"),
            ..a
        };
        assert_eq!(
            record(&root, "toy", &runs, &a2).unwrap()["status"],
            "infra_failed"
        );
    }

    #[test]
    fn a_large_jump_is_promoted_without_review() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        record_baseline(&root);
        let runs = paired_runs_for_answer(&root, "bob-big", 10); // 5x better than the baseline's 50
        let a = Attempt {
            stage: "promotion",
            commit: "c",
            by: "bob",
            model: "",
            at: "t",
            submission: Some("bob-big"),
            meta: None,
        };
        assert_eq!(
            record(&root, "toy", &runs, &a).unwrap()["status"],
            "promoted"
        );
    }

    #[test]
    fn meta_fields_cut_strings_and_drop_other_values() {
        let long = "x".repeat(300);
        let meta = json!({"summary": long, "harness": null, "builds_on": {"a": 1}, "tree": [1, 2],
                          "pr": 7, "patch_sha": "a\nb"});
        let f: serde_json::Map<String, Value> = meta_fields(&meta)
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        assert_eq!(f["summary"].as_str().unwrap().chars().count(), 200);
        assert_eq!(f["pr"], 7);
        assert_eq!(f["patch_sha"], "ab");
        for dropped in ["harness", "builds_on", "tree"] {
            assert!(!f.contains_key(dropped), "{dropped}: {f:?}");
        }
    }

    fn one_claim() -> [Value; 1] {
        [json!({"slug": "toy", "status": "valid", "value": 45.0})]
    }

    #[test]
    fn record_refuses_an_invalid_submission_id() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        record_baseline(&root);
        let a = Attempt {
            stage: "pr",
            commit: "c",
            by: "a",
            model: "",
            at: "t",
            submission: Some("../x\n"),
            meta: None,
        };
        let e = record(&root, "toy", &one_claim(), &a).unwrap_err();
        assert!(e.contains("not a valid id") && !e.contains('\n'), "{e}");
    }

    #[test]
    fn record_refuses_a_patch_attempt_without_an_id() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        record_baseline(&root);
        let a = Attempt {
            stage: "pr",
            commit: "c",
            by: "a",
            model: "",
            at: "t",
            submission: None,
            meta: None,
        };
        let e = record(&root, "toy", &one_claim(), &a).unwrap_err();
        assert!(e.contains("needs a submission id"), "{e}");
        let runs = [one_claim()[0].clone(), one_claim()[0].clone()];
        let p = Attempt {
            stage: "promotion",
            ..a
        };
        let e = record(&root, "toy", &runs, &p).unwrap_err();
        assert!(e.contains("needs a submission id"), "{e}");
    }

    #[test]
    fn record_refuses_a_submission_id_in_place() {
        let dir = repo();
        let root = dir.join("challenges");
        let a = Attempt {
            stage: "pr",
            commit: "c",
            by: "a",
            model: "",
            at: "t",
            submission: Some("alice-first"),
            meta: None,
        };
        let e = record(&root, "toy", &one_claim(), &a).unwrap_err();
        assert!(e.contains("patch-mode"), "{e}");
    }

    #[test]
    fn the_model_of_an_in_place_attempt_is_stored_as_given() {
        let dir = repo();
        let root = dir.join("challenges");
        let model = format!("{}\nm", "y".repeat(300));
        let a = Attempt {
            stage: "baseline",
            commit: "c",
            by: "b",
            model: &model,
            at: "t",
            submission: None,
            meta: None,
        };
        let runs = [one_claim()[0].clone(), one_claim()[0].clone()];
        assert_eq!(
            record(&root, "toy", &runs, &a).unwrap()["model"],
            model.as_str()
        );
    }

    #[test]
    fn record_tree_refuses_a_record_patch_changed_since_promotion() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        record_baseline(&root);
        promote(&root, "alice-first"); // with the file's patch_sha
        let (id, _) = record_tree(&root, "toy").unwrap().unwrap();
        assert_eq!(id, "alice-first");
        let promoted = patch_blob_id(&root, "toy", "alice-first").unwrap();
        let file = root.join("toy/submissions/alice-first.patch");
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.replace("+45", "+41")).unwrap();
        let now = patch_blob_id(&root, "toy", "alice-first").unwrap();
        let e = record_tree(&root, "toy").unwrap_err();
        assert!(
            e.contains("alice-first") && e.contains(&promoted) && e.contains(&now),
            "{e}"
        );
        // A promoted entry with no patch_sha fails closed.
        std::fs::write(&file, text).unwrap();
        use std::io::Write;
        let entry = json!({"slug": "toy", "stage": "promotion", "status": "promoted",
                           "submission": "alice-first", "value": 45.0});
        std::fs::OpenOptions::new()
            .append(true)
            .open(results_path(&root, "toy"))
            .and_then(|mut f| writeln!(f, "{entry}"))
            .unwrap();
        let e = record_tree(&root, "toy").unwrap_err();
        assert!(e.contains("no patch_sha"), "{e}");
    }

    #[test]
    fn record_ties_patch_runs_to_what_they_scored() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        // Baseline runs must say they scored the baseline.
        let base = score(&root, "toy", Source::Baseline, false, None).unwrap();
        assert_eq!(base["submission"], "baseline");
        let at = |stage, submission, meta| Attempt {
            stage,
            commit: "c",
            by: "alice",
            model: "",
            at: "t",
            submission,
            meta,
        };
        let mut other = base.clone();
        other["submission"] = "alice-first".into();
        let e = record(
            &root,
            "toy",
            &[base.clone(), other],
            &at("baseline", None, None),
        )
        .unwrap_err();
        assert!(e.contains("not baseline"), "{e}");
        record(
            &root,
            "toy",
            &[base.clone(), base],
            &at("baseline", None, None),
        )
        .unwrap();
        // Promotion runs of alice-first recorded under bob-x are refused; under alice-first, accepted.
        let runs = paired_runs(&root, "alice-first");
        let e = record(&root, "toy", &runs, &at("promotion", Some("bob-x"), None)).unwrap_err();
        assert!(e.contains("alice-first") && e.contains("not bob-x"), "{e}");
        let e = record(
            &root,
            "toy",
            &runs,
            &at("promotion", Some("alice-first"), None),
        )
        .unwrap();
        assert_eq!(e["status"], "promoted");
        // A pr run must have scored the gate's tree.
        let claim = claim_for(&root, "alice-first");
        assert_eq!(claim["tree"].as_str().unwrap().len(), 40);
        let gate = json!({"tree": "0".repeat(40)});
        let e = record(
            &root,
            "toy",
            std::slice::from_ref(&claim),
            &at("pr", Some("alice-first"), Some(&gate)),
        )
        .unwrap_err();
        assert!(e.contains("not the gate's tree"), "{e}");
        let e = record(
            &root,
            "toy",
            std::slice::from_ref(&claim),
            &at("pr", Some("alice-first"), None),
        )
        .unwrap_err();
        assert!(e.contains("names no tree"), "{e}");
        let gate = json!({"tree": claim["tree"]});
        record(
            &root,
            "toy",
            &[claim],
            &at("pr", Some("alice-first"), Some(&gate)),
        )
        .unwrap();
    }

    #[test]
    fn in_place_claims_carry_no_submission_or_tree() {
        let dir = repo();
        let root = dir.join("challenges");
        for src in [Source::Baseline, Source::AsIs] {
            let c = score(&root, "toy", src, false, None).unwrap();
            assert!(
                c.get("submission").is_none() && c.get("tree").is_none(),
                "{c}"
            );
        }
    }

    #[test]
    fn record_tree_names_a_missing_record_patch() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        record_baseline(&root);
        promote(&root, "bob-vanished");
        let e = record_tree(&root, "toy").unwrap_err();
        assert!(e.contains("bob-vanished"), "{e}");
    }
}
