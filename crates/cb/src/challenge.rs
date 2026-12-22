//! `challenges/<slug>/challenge.toml` (PLAN.md §2) and `cb new`.
//!
//! Field names follow Yukon's benchmark.json where the two overlap, so a
//! later `cb export yukon` is mechanical:
//! `paths.editable` = editablePaths, `paths.max_bytes` = maxSubmissionBytes,
//! `objective.min_improvement_bips` = minScoreImprovementBips,
//! `commands.setup` = setupCommand, `challenge.direction` = direction (+/-).

use crate::paths;
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub challenge: Meta,
    /// In-place submissions: participants edit these paths in the repo.
    /// Exactly one of `paths` and `submissions`.
    pub paths: Option<Paths>,
    /// Patch submissions: participants add a patch against `base`.
    pub submissions: Option<Submissions>,
    pub commands: Commands,
    pub objective: Objective,
    pub perf: Option<Perf>,
    /// Rust kit only.
    pub rust: Option<RustOpts>,
    /// Haskell source policy (no kit): checked by `cb gate` and preflight.
    pub haskell: Option<HaskellOpts>,
    /// Build in CI with a read-only filesystem except these (see preflight::Mode::Build).
    pub build_sandbox: Option<BuildSandbox>,
    #[serde(default)]
    pub inputs: Inputs,
    /// External reference points shown on the site (#102).
    #[serde(default)]
    pub targets: Vec<crate::targets::Target>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub slug: String,
    /// `"simple"` (the default) or `"research"`; research has its own schema.
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    pub family: String,
    pub direction: String,
    pub status: String,
    pub kit: Option<String>,
    /// GitHub Actions runner label. Pin the image: counts shift between OS versions.
    pub runner: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paths {
    /// Relative to the challenge dir. Everything else is refused.
    pub editable: Vec<String>,
    pub max_bytes: u64,
}

/// Patch mode: a submission is one patch applied to the `base` tree; the
/// patched tree is scored from the workspace directory `candidate`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submissions {
    /// Only `"patch"`.
    pub mode: String,
    /// The tree a patch applies to, relative to the challenge dir. Only `"baseline"`.
    pub base: String,
    /// Relative to `base`. A patch touching anything else is refused.
    pub editable: Vec<String>,
    pub max_patch_bytes: u64,
    /// Cap on the patched tree.
    pub max_tree_bytes: u64,
}

/// The workspace directory holding the patched tree in patch mode.
const PATCH_CANDIDATE_DIR: &str = "candidate";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Commands {
    pub setup: String,
    /// The only step that treats submission bytes as code. Absent for math:
    /// the verifier checks data and never runs participant code.
    pub build: Option<String>,
    /// Exit 0 + JSON `{ok, detail}`.
    pub verify: String,
    /// JSON `{metrics: {...}}`.
    pub score: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Objective {
    /// Metric name (or expression over metrics) that ranks.
    pub expr: String,
    /// The challenge maker's call; preflight only warns if it's under noise.
    pub min_improvement_bips: u32,
    /// How a promotion's runs decide it (`pipeline::record`, docs/pipeline.md).
    #[serde(default)]
    pub decision: Decision,
}

/// How a promotion is decided from its runs. A baseline is always two runs that must agree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    /// Two runs, each on its own; when only one clears the bar the attempt is `infra_failed`.
    #[default]
    Each,
    /// 2 to 8 paired runs, decided on the geometric mean of their candidate/record ratios, so
    /// that runs on different machines cannot split. For scores that depend on the machine.
    Pooled,
}

/// Paired wall-time runs: mirrored blocks BCCB/CBBC (provably.fast v3).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Perf {
    pub blocks: u32,
    /// Cap on rel-MAD = median(|x − median|) / median, per side.
    pub max_dispersion: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RustOpts {
    /// Opt-in token groups: "unsafe", "asm", "target_feature".
    #[serde(default)]
    pub allow: Vec<String>,
}

/// What a sandboxed CI build may write. Everything else under `$HOME`,
/// `/opt`, `/usr/local` and the workspace is read-only.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildSandbox {
    /// Absolute or `~/`-relative dirs (caches, build dirs), writable through a
    /// throwaway overlay: the build's writes there vanish when it ends.
    #[serde(default)]
    pub writable: Vec<String>,
    /// Files in the workspace the build writes (e.g. `.bin/candidate`).
    #[serde(default)]
    pub outputs: Vec<String>,
}

/// The editable path is a Haskell package; only `src` may differ from the
/// baseline, under the allowlist in `haskellpolicy`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HaskellOpts {
    /// Source dirs relative to the editable path, each a module root.
    #[serde(default = "default_hs_src")]
    pub src: Vec<String>,
}

fn default_hs_src() -> Vec<String> {
    vec!["src".into()]
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    /// Fresh inputs per run; seed drawn by the harness after the build, recorded after.
    pub salted: bool,
}

impl Default for Inputs {
    fn default() -> Self {
        Inputs { salted: true }
    }
}

pub const FAMILIES: [&str; 4] = ["perf", "resource", "math", "proof"];
pub const KITS: [&str; 2] = ["rust", "uplc"];

/// One file of a kit, compiled into `cb` by `build.rs`.
pub struct KitFile {
    /// Relative to the kit (and to the scaffolded challenge), `/`-separated.
    pub path: &'static str,
    pub bytes: &'static [u8],
    pub executable: bool,
}

include!(concat!(env!("OUT_DIR"), "/kits.rs"));

/// Every file of kits/<kit>/ as compiled into this binary, sorted by path; empty for an unknown kit.
pub fn kit_files(kit: &str) -> &'static [KitFile] {
    embedded_kit(kit)
}

impl Spec {
    pub fn parse(text: &str) -> Result<Spec, String> {
        let spec: Spec = toml::from_str(text).map_err(|e| e.to_string())?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn load(dir: &Path) -> Result<Spec, String> {
        let path = dir.join("challenge.toml");
        if challenge_type(dir)? == "research" {
            return Err(format!(
                "{}: a research challenge (type = \"research\"): this command is for simple challenges",
                path.display()
            ));
        }
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let spec = Spec::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let dir_name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if spec.challenge.slug != dir_name {
            return Err(format!(
                "{}: slug {:?} doesn't match directory",
                path.display(),
                spec.challenge.slug
            ));
        }
        Ok(spec)
    }

    pub fn patch_mode(&self) -> Option<&Submissions> {
        self.submissions.as_ref()
    }

    /// In-place: the entries of [paths] editable. Patch: [submissions] editable (relative to base).
    pub fn editable(&self) -> &[String] {
        match (&self.paths, &self.submissions) {
            (Some(p), _) => &p.editable,
            (None, Some(s)) => &s.editable,
            (None, None) => &[],
        }
    }

    /// In-place: the single [paths] editable entry without its trailing slash, or Err if there are several. Patch: "candidate".
    pub fn candidate_dir(&self) -> Result<&str, String> {
        if self.patch_mode().is_some() {
            return Ok(PATCH_CANDIDATE_DIR);
        }
        match self.editable() {
            [editable] => Ok(editable.trim_end_matches('/')),
            _ => Err("one editable path supported".into()),
        }
    }

    /// In-place: paths.max_bytes. Patch: max_tree_bytes.
    pub fn max_tree_bytes(&self) -> u64 {
        match (&self.paths, &self.submissions) {
            (Some(p), _) => p.max_bytes,
            (None, Some(s)) => s.max_tree_bytes,
            (None, None) => 0,
        }
    }

    fn validate(&self) -> Result<(), String> {
        let c = &self.challenge;
        if let Some(t) = &c.kind {
            if t != "simple" {
                return Err(format!(
                    "type {t:?}: a simple challenge has type \"simple\""
                ));
            }
        }
        if !is_slug(&c.slug) {
            return Err(format!("slug {:?}: use lowercase a-z, 0-9 and -", c.slug));
        }
        if !FAMILIES.contains(&c.family.as_str()) {
            return Err(format!("family {:?}: one of {FAMILIES:?}", c.family));
        }
        if !matches!(c.direction.as_str(), "minimise" | "maximise") {
            return Err("direction: minimise or maximise".into());
        }
        if !matches!(c.status.as_str(), "draft" | "open" | "closed") {
            return Err("status: draft, open or closed".into());
        }
        if let Some(kit) = &c.kit {
            if !KITS.contains(&kit.as_str()) {
                return Err(format!("kit {kit:?}: one of {KITS:?}"));
            }
        }
        // The UPLC kit judges a program file: patch mode only, nothing to build.
        if c.kit.as_deref() == Some("uplc") {
            if self.submissions.is_none() {
                return Err("kit uplc needs [submissions] (patch mode): a submission is a patch to baseline/program.flat.hex".into());
            }
            if c.family != "resource" {
                return Err("kit uplc is for the resource family".into());
            }
            if self.commands.build.is_some() {
                return Err("kit uplc has no build step: a submission is data".into());
            }
        }
        if c.runner.trim().is_empty() || c.runner.ends_with("-latest") {
            return Err(format!(
                "runner {:?}: pin an image (e.g. ubuntu-24.04), not -latest",
                c.runner
            ));
        }
        match (&self.paths, &self.submissions) {
            (Some(_), Some(_)) => return Err("[paths] or [submissions], not both".into()),
            (None, None) => return Err("needs [paths] or [submissions]".into()),
            (Some(p), None) => {
                let editable: Vec<&str> =
                    p.editable.iter().map(|p| p.trim_end_matches('/')).collect();
                if editable.is_empty() || !editable.iter().all(|p| paths::is_canonical(p)) {
                    return Err("paths.editable: non-empty, relative, no . or .. components".into());
                }
                for protected in [
                    "challenge.toml",
                    "verifier",
                    "bench",
                    "baseline",
                    "reference",
                    "oracle",
                ] {
                    if editable
                        .iter()
                        .any(|p| *p == protected || p.starts_with(&format!("{protected}/")))
                    {
                        return Err(format!("paths.editable: {protected} is part of the judge"));
                    }
                }
                if p.max_bytes == 0 {
                    return Err("paths.max_bytes must be > 0".into());
                }
            }
            (None, Some(s)) => {
                if s.mode != "patch" {
                    return Err(format!("submissions.mode {:?}: only \"patch\"", s.mode));
                }
                if s.base != "baseline" {
                    return Err(format!("submissions.base {:?}: only \"baseline\"", s.base));
                }
                if s.editable.is_empty()
                    || !s
                        .editable
                        .iter()
                        .all(|p| paths::is_canonical(p.trim_end_matches('/')))
                {
                    return Err(
                        "submissions.editable: non-empty, relative, no . or .. components".into(),
                    );
                }
                if s.max_patch_bytes == 0 {
                    return Err("submissions.max_patch_bytes must be > 0".into());
                }
                if s.max_tree_bytes == 0 {
                    return Err("submissions.max_tree_bytes must be > 0".into());
                }
                // Fail closed until the patch gate enforces these source policies.
                let policy = if c.kit.as_deref() == Some("rust") {
                    Some(("kit = \"rust\"", "Rust"))
                } else if self.rust.is_some() {
                    Some(("[rust]", "Rust"))
                } else if self.haskell.is_some() {
                    Some(("[haskell]", "Haskell"))
                } else {
                    None
                };
                if let Some((what, lang)) = policy {
                    return Err(no_policy_in_patch_mode(what, lang));
                }
            }
        }
        match (c.family.as_str(), &self.perf, &self.commands.build) {
            ("perf", None, _) => return Err("perf family needs [perf]".into()),
            (f, Some(_), _) if f != "perf" => {
                return Err(format!("[perf] is only for the perf family, not {f}"))
            }
            ("math", _, Some(_)) => {
                return Err("math family: no build step; the verifier checks data only".into())
            }
            _ => {}
        }
        match (c.kit.as_deref(), &self.rust) {
            (Some("rust"), None) => return Err("kit rust needs a [rust] section".into()),
            (Some("rust"), Some(_)) if c.family != "perf" => {
                return Err(
                    "kit rust is for the perf family (instruction count + wall-time guard)".into(),
                )
            }
            (k, Some(_)) if k != Some("rust") => {
                return Err("[rust] is only for kit = \"rust\"".into())
            }
            (_, Some(r)) => {
                if let Some(bad) = r
                    .allow
                    .iter()
                    .find(|a| !crate::rustpolicy::OPT_IN.contains(&a.as_str()))
                {
                    return Err(format!(
                        "[rust] allow: {bad:?} is not one of {:?}",
                        crate::rustpolicy::OPT_IN
                    ));
                }
            }
            _ => {}
        }
        if let Some(p) = &self.perf {
            if p.blocks == 0 || !(p.max_dispersion > 0.0 && p.max_dispersion < 1.0) {
                return Err("perf: blocks > 0 and 0 < max_dispersion < 1".into());
            }
        }
        // A certificate or a proof scores the same in every run: there is nothing to pool.
        if self.objective.decision == Decision::Pooled
            && matches!(c.family.as_str(), "math" | "proof")
        {
            return Err(format!(
                "objective.decision \"pooled\" is for scores that differ between runs (perf, resource), not the {} family",
                c.family
            ));
        }
        let problems = crate::targets::check(&self.targets, &crate::targets::Kind::Simple);
        if !problems.is_empty() {
            return Err(problems.join("; "));
        }
        Ok(())
    }
}

/// Why `[submissions]` refuses `what` (a source-policy section or kit for `lang`).
pub(crate) fn no_policy_in_patch_mode(what: &str, lang: &str) -> String {
    format!("[submissions] cannot be combined with {what}: the patch gate does not enforce the {lang} source policy on patches yet")
}

/// Reads only `[challenge].type` (default `"simple"`).
pub fn challenge_type(dir: &Path) -> Result<String, String> {
    let path = dir.join("challenge.toml");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("{}: {e}", path.display()))?;
    match table.get("challenge").and_then(|c| c.get("type")) {
        None => Ok("simple".into()),
        Some(toml::Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(format!(
            "{}: challenge.type must be a string",
            path.display()
        )),
    }
}

pub fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

// ---- cb new ----

fn spec_toml(slug: &str, family: &str, kit: Option<&str>) -> String {
    let (direction, expr, build, perf) = match family {
        "perf" => ("maximise", "speedup", Some("./build.sh"), "\n[perf]\nblocks = 4             # mirrored BCCB/CBBC blocks\nmax_dispersion = 0.08  # rel-MAD cap per side (provably.fast v3)\n"),
        "resource" => ("minimise", "count", Some("./build.sh"), ""),
        "math" => ("maximise", "value", None, ""),
        _ => ("minimise", "cost", Some("./build.sh"), ""),
    };
    let (editable, rust) = match kit {
        Some("rust") => (
            "candidate/src",
            "\n[rust]\nallow = []  # opt in: \"unsafe\", \"asm\", \"target_feature\" (and drop the forbid lint in candidate/Cargo.toml)\n",
        ),
        _ => ("candidate/", ""),
    };
    let kit = kit.map(|k| format!("kit = \"{k}\"\n")).unwrap_or_default();
    let build = build
        .map(|b| {
            format!("build  = \"{b}\"     # the only step that treats submission bytes as code\n")
        })
        .unwrap_or_else(|| {
            "# no build: the verifier checks data and never runs participant code\n".into()
        });
    format!(
        r#"[challenge]
slug      = "{slug}"
family    = "{family}"
direction = "{direction}"
status    = "draft"          # draft | open | closed
{kit}runner    = "ubuntu-24.04"   # pinned image

[paths]
editable  = ["{editable}"]   # everything else is refused
max_bytes = 8388608

[commands]
setup  = "./setup.sh"
{build}verify = "./verifier/run"  # exit 0 + JSON {{ok, detail}}
score  = "./bench/run"     # JSON {{metrics: {{...}}}}

[objective]
expr                 = "{expr}"
min_improvement_bips = 100  # your call (100 = 1%); preflight warns if it's under measured noise
{perf}{rust}
[inputs]
salted = true  # seed drawn by the harness after the build, recorded after

# External reference points shown on the site, never ranked (#102). Optional.
# [[targets]]
# id         = "other-impl"
# label      = "Another implementation"
# source     = "a citation, or the run that measured it here"
# status     = "measured-here"  # measured-here | reported | derived | composite
# comparable = "different"      # exact | comparable | different (only exact is compared with the record)
# value      = 1.0              # in this challenge's metric
# note       = "what makes it comparable or not"
"#
    )
}

pub const THREAT_MODEL: &str = r#"# Threat model

Required before launch; reviewed in the PR that opens the challenge.
Answer every question. "N/A" needs a reason.

## How could a wrong answer pass the verifier?

- Finite or reusable inputs (is the input set fresh per run? how many?):
- Caching or precomputation (can a table or memo pay off without knowing the seed?):
- Reading the reference, oracle, seed or expected output:
- Timing tricks (detecting the benchmark, doing less work when measured):
- Writing the score file directly, or editing anything outside the editable paths:

## Does the benchmark interface match real use?

(The ECDSA.fail lesson: its windowed-Shor interface diverged from deployment.)

## What is the known bound or headroom?

(Link a paper, a faster implementation, or a lower bound.)

## What does a large outlier (+100%) trigger?

Manual review; never auto-promote.

- Who reviews:
"#;

fn submitting(slug: &str) -> String {
    format!(
        r#"# Submitting to {slug}

1. Open a PR that changes only files under the editable paths in
   `challenge.toml` (`candidate/` by default). Anything else is refused,
   as are symlinks and submodules.
2. CI verifies and scores it and comments the result. That score is a claim.
3. A maintainer merges; a clean re-run on `main` with a fresh seed decides the
   record and appends it to `results.jsonl`. Rejected and slower attempts are
   recorded too.
"#
    )
}

const TODO_SCRIPT: &str = "#!/usr/bin/env bash\n# TODO: implement. Fails closed until then.\nset -euo pipefail\necho '{\"ok\": false, \"detail\": \"not implemented\"}'\nexit 1\n";

/// Creates `<root>/<slug>/`. Refuses to touch an existing directory.
///
/// With a kit, writes the kit's embedded files (`kit_files`), `@SLUG@` replaced by the
/// slug in every UTF-8 file; the kit's `challenge.toml`, if it ships one, is the spec.
/// The generic threat model, submitting guide and context are written where the kit
/// ships none, and `KIT_VERSION` records which `cb` scaffolded it.
pub fn scaffold(
    root: &Path,
    slug: &str,
    family: &str,
    kit: Option<&str>,
) -> Result<std::path::PathBuf, String> {
    // The slug is checked here, before it is substituted into any file.
    if !is_slug(slug) {
        return Err(format!("slug {slug:?}: use lowercase a-z, 0-9 and -"));
    }
    let files: Vec<(&str, std::borrow::Cow<[u8]>, bool)> = match kit {
        None => Vec::new(),
        Some(kit) => {
            let files = kit_files(kit);
            if files.is_empty() {
                return Err(format!("kit {kit:?}: one of {KITS:?}"));
            }
            files
                .iter()
                .map(|f| {
                    if !paths::is_canonical(f.path) {
                        return Err(format!("internal: kit {kit}: bad path {:?}", f.path));
                    }
                    let bytes = match std::str::from_utf8(f.bytes) {
                        Ok(text) if text.contains("@SLUG@") => {
                            std::borrow::Cow::Owned(text.replace("@SLUG@", slug).into_bytes())
                        }
                        _ => std::borrow::Cow::Borrowed(f.bytes),
                    };
                    Ok((f.path, bytes, f.executable))
                })
                .collect::<Result<_, String>>()?
        }
    };
    let spec = match files.iter().find(|(p, _, _)| *p == "challenge.toml") {
        Some((_, bytes, _)) => {
            let kit = kit.unwrap_or_default();
            let parsed = std::str::from_utf8(bytes)
                .map_err(|e| e.to_string())
                .and_then(Spec::parse)
                .map_err(|e| format!("internal: kit {kit}: challenge.toml invalid: {e}"))?;
            if parsed.challenge.slug != slug {
                return Err(format!(
                    "internal: kit {kit}: challenge.toml needs slug = \"@SLUG@\""
                ));
            }
            if parsed.challenge.family != family {
                return Err(format!(
                    "kit {kit} is for the {} family",
                    parsed.challenge.family
                ));
            }
            None
        }
        None => {
            let spec = spec_toml(slug, family, kit);
            Spec::parse(&spec).map_err(|e| format!("internal: generated spec invalid: {e}"))?;
            Some(spec)
        }
    };
    write_scaffold(root, slug, family, kit, &files, spec.as_deref())
}

/// A kit's (or the generic) files as `scaffold` writes them.
type ScaffoldFiles<'a> = [(&'a str, std::borrow::Cow<'a, [u8]>, bool)];

/// Creates `root/slug` and writes the scaffold into it. If any write fails, the directory
/// this call created is removed, so a retry does not meet a half-written challenge.
fn write_scaffold(
    root: &Path,
    slug: &str,
    family: &str,
    kit: Option<&str>,
    files: &ScaffoldFiles,
    spec: Option<&str>,
) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let dir = root.join(slug);
    // create_dir, not create_dir_all: it fails if anything (even a symlink) is there.
    match std::fs::create_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(format!("{} already exists", dir.display()))
        }
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    }
    match fill_scaffold(&dir, slug, family, kit, files, spec) {
        Ok(()) => Ok(dir),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

fn fill_scaffold(
    dir: &Path,
    slug: &str,
    family: &str,
    kit: Option<&str>,
    files: &ScaffoldFiles,
    spec: Option<&str>,
) -> Result<(), String> {
    let shipped = |rel: &str| files.iter().any(|(p, _, _)| *p == rel);
    let write = |rel: &str, body: &[u8], exec: bool| -> Result<(), String> {
        use std::io::Write;
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap())
            .map_err(|e| format!("{}: {e}", path.display()))?;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut f| f.write_all(body))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if exec {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(())
    };
    for (rel, bytes, exec) in files {
        write(rel, bytes, *exec)?;
    }
    if let Some(spec) = spec {
        write("challenge.toml", spec.as_bytes(), false)?;
    }
    for (rel, body) in [
        ("THREAT_MODEL.md", THREAT_MODEL.to_string()),
        ("SUBMITTING.md", submitting(slug)),
        (crate::context::FILE, crate::context::STUB.to_string()),
    ] {
        if !shipped(rel) {
            write(rel, body.as_bytes(), false)?;
        }
    }
    if let Some(kit) = kit {
        let version = format!("{kit} kit from cb {}\n", env!("CARGO_PKG_VERSION"));
        write("KIT_VERSION", version.as_bytes(), false)?;
    }
    if kit.is_some() {
        return Ok(()); // the kit ships setup, build, verifier, bench, baseline, broken
    }
    write(
        "setup.sh",
        b"#!/usr/bin/env bash\nset -euo pipefail\n# Install toolchains. Idempotent.\n",
        true,
    )?;
    if family != "math" {
        write("build.sh", TODO_SCRIPT.as_bytes(), true)?;
    }
    write("verifier/run", TODO_SCRIPT.as_bytes(), true)?;
    write("bench/run", TODO_SCRIPT.as_bytes(), true)?;
    write(
        "baseline/README.md",
        b"Reference solution. Must pass the verifier (preflight checks).\n",
        false,
    )?;
    write(
        "candidate/README.md",
        b"The editable surface. Starts as a copy of the baseline.\n",
        false,
    )?;
    for (name, what) in [
        (
            "off-by-one",
            "an answer that is wrong by one (last element, last bit, boundary)",
        ),
        ("partial", "an answer that does only part of the work"),
        (
            "constant",
            "a constant or cached answer that ignores the input",
        ),
    ] {
        let body = format!(
            "Put the files that turn the baseline into {what} here: preflight copies them\nover baseline/. The result must build and then FAIL the verifier.\n"
        );
        write(
            &format!("preflight/broken/{name}/README.md"),
            body.as_bytes(),
            false,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("cb-new-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn scaffold_every_family_loads() {
        let root = tmp("fam");
        for f in FAMILIES {
            let slug = format!("toy-{f}");
            let dir = scaffold(&root, &slug, f, None).unwrap();
            let spec = Spec::load(&dir).unwrap();
            assert_eq!(spec.challenge.family, f);
            assert_eq!(spec.perf.is_some(), f == "perf");
            assert_eq!(spec.commands.build.is_some(), f != "math");
            assert_eq!(dir.join("build.sh").exists(), f != "math");
            for rel in [
                "THREAT_MODEL.md",
                "SUBMITTING.md",
                "context.toml",
                "verifier/run",
                "bench/run",
                "baseline",
                "candidate",
                "preflight/broken/constant",
            ] {
                assert!(dir.join(rel).exists(), "{f}: {rel}");
            }
            // Scaffolded verifier fails closed.
            let out = std::process::Command::new(dir.join("verifier/run"))
                .output()
                .unwrap();
            assert!(!out.status.success());
        }
        assert!(scaffold(&root, "toy-perf", "perf", None).is_err()); // exists
        assert!(scaffold(&root, "Bad_Slug", "perf", None).is_err());
        let kit = scaffold(&root, "kit", "perf", Some("rust")).unwrap();
        assert_eq!(
            Spec::load(&kit).unwrap().challenge.kit.as_deref(),
            Some("rust")
        );
    }

    /// A write that fails part-way leaves no half-written challenge behind.
    #[test]
    fn a_failed_scaffold_removes_its_directory() {
        let root = tmp("half");
        let twice: Vec<(&str, std::borrow::Cow<[u8]>, bool)> = vec![
            ("challenge.toml", b"x".as_slice().into(), false),
            ("README.md", b"a".as_slice().into(), false),
            ("README.md", b"b".as_slice().into(), false),
        ];
        let e = write_scaffold(&root, "half", "perf", Some("rust"), &twice, None).unwrap_err();
        assert!(e.contains("README.md"), "{e}");
        assert!(!root.join("half").exists());
        // A directory that was already there is not this call's to remove.
        std::fs::create_dir_all(root.join("kept/inside")).unwrap();
        assert!(write_scaffold(&root, "kept", "perf", None, &[], None).is_err());
        assert!(root.join("kept/inside").exists());
    }

    #[test]
    fn simple_spec_unchanged() {
        let good = spec_toml("x", "perf", None);
        assert!(Spec::parse(&good).is_ok());
        let typed = good.replacen("[challenge]\n", "[challenge]\ntype = \"simple\"\n", 1);
        assert!(Spec::parse(&typed).is_ok());
    }

    #[test]
    fn research_type_is_not_a_simple_spec() {
        let good = spec_toml("x", "perf", None);
        let typed = good.replacen("[challenge]\n", "[challenge]\ntype = \"research\"\n", 1);
        assert!(Spec::parse(&typed).is_err());
        let root = tmp("rtype");
        let dir = root.join("x");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("challenge.toml"), &typed).unwrap();
        assert_eq!(challenge_type(&dir).unwrap(), "research");
        let e = Spec::load(&dir).unwrap_err();
        assert!(e.contains("this command is for simple challenges"), "{e}");
    }

    #[test]
    fn validation() {
        let good = spec_toml("x", "perf", None);
        assert!(Spec::parse(&good).is_ok());
        let bad = |from: &str, to: &str| {
            assert!(good.contains(from), "{from}");
            Spec::parse(&good.replacen(from, to, 1)).unwrap_err()
        };
        bad("ubuntu-24.04", "ubuntu-latest");
        bad(r#"["candidate/"]"#, r#"["../x"]"#);
        bad(r#"["candidate/"]"#, r#"["verifier/run"]"#);
        bad(r#"["candidate/"]"#, "[]");
        bad("family    = \"perf\"", "family    = \"speed\"");
        bad("direction = \"maximise\"", "direction = \"up\"");
        bad("max_dispersion = 0.08", "max_dispersion = 0");
        bad("[inputs]", "typo = 1\n[inputs]");
        // perf without [perf], math with a build step.
        let resource = spec_toml("x", "resource", None);
        assert!(
            Spec::parse(&resource.replace("family    = \"resource\"", "family    = \"perf\""))
                .is_err()
        );
        let math = spec_toml("x", "math", None);
        assert!(
            Spec::parse(&math.replace("[commands]\n", "[commands]\nbuild = \"./b\"\n")).is_err()
        );
    }

    const PATCH_SPEC: &str = r#"
[challenge]
slug = "toy"
family = "resource"
direction = "maximise"
status = "open"
runner = "ubuntu-24.04"
[submissions]
mode = "patch"
base = "baseline"
editable = ["program.flat.hex", "src/"]
max_patch_bytes = 262144
max_tree_bytes = 1048576
[commands]
setup = "./setup.sh"
verify = "./verifier/run"
score = "./bench/run"
[objective]
expr = "fee_ratio"
min_improvement_bips = 100
"#;

    #[test]
    fn patch_mode_spec_parses() {
        let s = Spec::parse(PATCH_SPEC).unwrap();
        assert!(s.patch_mode().is_some());
        assert_eq!(s.candidate_dir().unwrap(), "candidate");
        assert_eq!(s.editable(), ["program.flat.hex", "src/"]);
        assert_eq!(s.max_tree_bytes(), 1048576);
    }

    #[test]
    fn the_decision_is_each_unless_the_challenge_says_pooled() {
        assert_eq!(
            Spec::parse(PATCH_SPEC).unwrap().objective.decision,
            Decision::Each
        );
        let with = |d: &str| {
            PATCH_SPEC.replace(
                "min_improvement_bips = 100",
                &format!("min_improvement_bips = 100\ndecision = {d}"),
            )
        };
        let decision = |d: &str| Spec::parse(&with(d)).unwrap().objective.decision;
        assert_eq!(decision("\"each\""), Decision::Each);
        assert_eq!(decision("\"pooled\""), Decision::Pooled);
        for bad in ["\"mean\"", "\"Pooled\"", "\"\"", "true"] {
            assert!(Spec::parse(&with(bad)).is_err(), "{bad}");
        }
        // Families whose score is the same in every run.
        for family in ["math", "proof"] {
            let of = |d: &str| {
                with(d).replace("family = \"resource\"", &format!("family = \"{family}\""))
            };
            assert!(Spec::parse(&of("\"each\"")).is_ok(), "{family}");
            let e = Spec::parse(&of("\"pooled\"")).unwrap_err();
            assert!(e.contains("pooled") && e.contains(family), "{e}");
        }
    }

    #[test]
    fn patch_mode_spec_refusals() {
        let bad = |from: &str, to: &str| Spec::parse(&PATCH_SPEC.replace(from, to)).unwrap_err();
        assert!(bad("mode = \"patch\"", "mode = \"dir\"").contains("mode"));
        assert!(bad("base = \"baseline\"", "base = \"verifier\"").contains("base"));
        assert!(bad(
            "editable = [\"program.flat.hex\", \"src/\"]",
            "editable = [\"../x\"]"
        )
        .contains("editable"));
        assert!(bad("max_patch_bytes = 262144", "max_patch_bytes = 0").contains("max_patch_bytes"));
        let both = PATCH_SPEC.replace(
            "[commands]",
            "[paths]\neditable = [\"candidate/\"]\nmax_bytes = 9\n[commands]",
        );
        assert!(Spec::parse(&both).unwrap_err().contains("not both"));
        let neither = PATCH_SPEC
            .split("[submissions]")
            .next()
            .unwrap()
            .to_string()
            + PATCH_SPEC.split("max_tree_bytes = 1048576").nth(1).unwrap();
        assert!(Spec::parse(&neither)
            .unwrap_err()
            .contains("[paths] or [submissions]"));
    }

    #[test]
    fn kit_uplc_needs_patch_mode_the_resource_family_and_no_build() {
        let uplc = PATCH_SPEC.replace("runner = ", "kit = \"uplc\"\nrunner = ");
        assert!(Spec::parse(&uplc).is_ok());
        let inplace = "[challenge]\nslug = \"toy\"\nfamily = \"resource\"\ndirection = \"maximise\"\nstatus = \"open\"\nkit = \"uplc\"\nrunner = \"ubuntu-24.04\"\n[paths]\neditable = [\"candidate/\"]\nmax_bytes = 9\n[commands]\nsetup = \"s\"\nverify = \"v\"\nscore = \"b\"\n[objective]\nexpr = \"fee_ratio\"\nmin_improvement_bips = 100\n";
        let e = Spec::parse(inplace).unwrap_err();
        assert_eq!(e, "kit uplc needs [submissions] (patch mode): a submission is a patch to baseline/program.flat.hex");
        let e =
            Spec::parse(&uplc.replace("family = \"resource\"", "family = \"math\"")).unwrap_err();
        assert_eq!(e, "kit uplc is for the resource family");
        let e =
            Spec::parse(&uplc.replace("[commands]", "[commands]\nbuild = \"./b\"")).unwrap_err();
        assert_eq!(e, "kit uplc has no build step: a submission is data");
    }

    #[test]
    fn kit_files_are_embedded() {
        let f = kit_files("uplc");
        let get = |p: &str| {
            f.iter()
                .find(|k| k.path == p)
                .unwrap_or_else(|| panic!("{p} missing"))
        };
        assert_eq!(
            get("baseline/program.flat.hex").bytes,
            b"01010022337006eb4008cdc01bad00148001\n"
        );
        assert!(
            get("setup.sh").executable
                && get("verifier/run").executable
                && !get("challenge.toml").executable
        );
        assert!(f.iter().any(|k| k.path == "judge/Cargo.lock"));
        assert!(f.iter().all(|k| !k.path.contains("/target/")
            && !k.path.starts_with("target/")
            && !k.path.starts_with("judge/bin/")
            && !k.path.ends_with(".DS_Store")));
        assert!(kit_files("rust")
            .iter()
            .any(|k| k.path == "harness/src/iface.rs"));
        assert!(kit_files("nope").is_empty());
        // Every kit cb accepts is embedded, and nothing else; each list is sorted and relative.
        assert_eq!(EMBEDDED_KITS, KITS);
        for kit in KITS {
            let f = kit_files(kit);
            assert!(!f.is_empty(), "{kit}");
            assert!(f.windows(2).all(|w| w[0].path < w[1].path), "{kit}: sorted");
            assert!(f.iter().all(|k| paths::is_canonical(k.path)), "{kit}");
        }
    }

    /// Every file under `dir`, relative, sorted.
    fn walk(dir: &Path) -> Vec<String> {
        fn go(base: &Path, dir: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    go(base, &p, out);
                } else {
                    out.push(p.strip_prefix(base).unwrap().to_str().unwrap().to_string());
                }
            }
        }
        let mut out = Vec::new();
        go(dir, dir, &mut out);
        out.sort();
        out
    }

    #[test]
    fn scaffold_uplc() {
        let root = tmp("uplc");
        let dir = scaffold(&root, "toy-uplc", "resource", Some("uplc")).unwrap();
        let s = Spec::load(&dir).unwrap();
        assert!(s.patch_mode().is_some());
        assert_eq!(
            (
                s.challenge.kit.as_deref(),
                s.objective.expr.as_str(),
                s.challenge.direction.as_str()
            ),
            (Some("uplc"), "fee_ratio", "maximise")
        );
        assert!(
            std::fs::read_to_string(dir.join("preflight/broken/off-by-one.patch"))
                .unwrap()
                .starts_with("Challenge: toy-uplc\n")
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("KIT_VERSION")).unwrap(),
            format!("uplc kit from cb {}\n", env!("CARGO_PKG_VERSION"))
        );
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(dir.join("setup.sh"))
                .unwrap()
                .permissions()
                .mode()
                & 0o111,
            0o111
        );
        for rel in walk(&dir) {
            let bytes = std::fs::read(dir.join(&rel)).unwrap();
            assert!(
                !bytes.windows(6).any(|w| w == b"@SLUG@"),
                "{rel} still has @SLUG@"
            );
        }
        let e = scaffold(&root, "toy-math", "math", Some("uplc")).unwrap_err();
        assert_eq!(e, "kit uplc is for the resource family");
        assert!(!root.join("toy-math").exists());
    }

    /// A scaffold is the embedded files (slug substituted, executable bits from the
    /// embedded flag), the generic files the kit does not ship, and KIT_VERSION: nothing else.
    #[test]
    fn scaffold_writes_exactly_the_embedded_files() {
        use std::os::unix::fs::PermissionsExt;
        let root = tmp("embedded");
        for (kit, family) in [("uplc", "resource"), ("rust", "perf")] {
            let slug = format!("emb-{kit}");
            let dir = scaffold(&root, &slug, family, Some(kit)).unwrap();
            let mut expected: Vec<String> = Vec::new();
            for f in kit_files(kit) {
                let got = std::fs::read(dir.join(f.path)).unwrap();
                let want = match std::str::from_utf8(f.bytes) {
                    Ok(t) => t.replace("@SLUG@", &slug).into_bytes(),
                    Err(_) => f.bytes.to_vec(),
                };
                assert!(got == want, "{kit}: {} differs", f.path);
                let mode = std::fs::metadata(dir.join(f.path))
                    .unwrap()
                    .permissions()
                    .mode();
                assert_eq!(mode & 0o111 != 0, f.executable, "{kit}: {}", f.path);
                expected.push(f.path.to_string());
            }
            let shipped = |p: &str| kit_files(kit).iter().any(|f| f.path == p);
            let generic = [
                ("challenge.toml", spec_toml(&slug, family, Some(kit))),
                ("THREAT_MODEL.md", THREAT_MODEL.to_string()),
                ("SUBMITTING.md", submitting(&slug)),
                (crate::context::FILE, crate::context::STUB.to_string()),
            ];
            for (rel, body) in generic {
                if !shipped(rel) {
                    assert_eq!(
                        std::fs::read_to_string(dir.join(rel)).unwrap(),
                        body,
                        "{kit}: {rel}"
                    );
                    expected.push(rel.to_string());
                }
            }
            expected.push("KIT_VERSION".into());
            expected.sort();
            assert_eq!(walk(&dir), expected, "{kit}");
            Spec::load(&dir).unwrap();
        }
        // The rust kit ships none of the generic files: it scaffolds as before.
        for rel in [
            "challenge.toml",
            "THREAT_MODEL.md",
            "SUBMITTING.md",
            "context.toml",
        ] {
            assert!(!kit_files("rust").iter().any(|f| f.path == rel), "{rel}");
        }
    }

    /// The patch gate runs no source policy, so patch mode refuses the sections that need one.
    #[test]
    fn patch_mode_refuses_source_policy_kits() {
        assert!(Spec::parse(PATCH_SPEC).is_ok());
        let with = |extra: &str| PATCH_SPEC.replace("[commands]", &format!("{extra}\n[commands]"));
        let cases = [
            (with("[rust]\nallow = []"), "[rust]", "Rust"),
            (with("[haskell]\nsrc = [\"src\"]"), "[haskell]", "Haskell"),
            (
                PATCH_SPEC.replace("runner = ", "kit = \"rust\"\nrunner = "),
                "kit = \"rust\"",
                "Rust",
            ),
        ];
        for (text, what, lang) in cases {
            let e = Spec::parse(&text).unwrap_err();
            assert!(
                e.contains(&format!("[submissions] cannot be combined with {what}"))
                    && e.contains(&format!("{lang} source policy")),
                "{what}: {e}"
            );
        }
    }
}
