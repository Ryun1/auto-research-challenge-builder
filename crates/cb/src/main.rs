use clap::{Parser, Subcommand, ValueEnum};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod candidate;
mod challenge;
mod context;
mod export;
mod feed;
mod haskellpolicy;
mod pages;
mod patch;
mod patchgate;
mod paths;
mod pending;
mod pipeline;
mod policy;
mod pooled;
mod preflight;
mod research;
mod rubric;
mod rustpolicy;
mod site;
mod submit;
mod targets;
mod workdir;

/// Challenge builder: evaluate candidate problems, build and run challenges.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum Family {
    Perf,
    Resource,
    Math,
    Proof,
}

#[derive(Clone, Copy, ValueEnum)]
enum ChallengeType {
    Simple,
    Research,
}

#[derive(Clone, Copy, ValueEnum)]
enum Kit {
    Rust,
    Uplc,
}

#[derive(Subcommand)]
enum Command {
    /// Scaffold challenges/<slug>/
    New {
        slug: String,
        /// simple (one objective, a record) or research (an open space, a map)
        #[arg(long = "type", value_enum, default_value = "simple")]
        kind: ChallengeType,
        /// Required for simple challenges
        #[arg(long)]
        family: Option<Family>,
        /// Start from a kit instead of TODO stubs: rust (--family perf; a Rust
        /// crate scored by instruction count) or uplc (--family resource; a UPLC
        /// program scored by its Plutus fee). The kit's README says what to replace
        #[arg(long)]
        kit: Option<Kit>,
        #[arg(long, default_value = "challenges")]
        root: PathBuf,
    },
    /// Run launch checks for a challenge on this machine (laptop or runner)
    Preflight {
        slug: String,
        #[arg(long, default_value = "challenges")]
        root: PathBuf,
        /// Where to write <slug>.json
        #[arg(long, default_value = "target/preflight")]
        out: PathBuf,
    },
    /// Pre-fill a candidate from a Yukon-style benchmark.json
    Import {
        benchmark_json: PathBuf,
        /// Repo URL to record (benchmark.json doesn't carry one)
        #[arg(long, default_value = "")]
        url: String,
        #[arg(long, default_value = "candidates")]
        out: PathBuf,
    },
    /// Render the candidate ranking to one HTML page (internal, AMBER: never deploy)
    Site {
        #[arg(long, default_value = "candidates")]
        dir: PathBuf,
        #[arg(long, default_value = "target/site")]
        out: PathBuf,
    },
    /// PR gate (trusted): check base..head and export the editable files
    Gate {
        #[arg(long)]
        base: String,
        #[arg(long)]
        head: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// The PR author's login: patch-mode ids must start with `<login>-`
        #[arg(long)]
        actor: Option<String>,
        #[arg(long, default_value = "submission")]
        out: PathBuf,
        /// Where to write the gate result JSON
        #[arg(long, default_value = "gate.json")]
        json: PathBuf,
    },
    /// Build, verify and score a challenge; writes a score claim
    Score {
        slug: String,
        #[arg(long, default_value = "challenges")]
        root: PathBuf,
        /// Score baseline/ instead of the checkout's editable files
        #[arg(long, conflicts_with_all = ["submission", "patch", "id"])]
        baseline: bool,
        /// Directory written by `cb gate`
        #[arg(long, conflicts_with_all = ["patch", "id"])]
        submission: Option<PathBuf>,
        /// Patch mode: score this .patch file applied to baseline/
        #[arg(long, conflicts_with = "id")]
        patch: Option<PathBuf>,
        /// Patch mode: score the landed submissions/<id>.patch
        #[arg(long)]
        id: Option<String>,
        /// Run verify/score as nobody with no network (Linux, sudo)
        #[arg(long)]
        sandbox: bool,
        /// Also score the current record's editable tree on the same sample
        /// and report candidate/record (promotion; needs git history)
        #[arg(long)]
        against_record: bool,
        #[arg(long, default_value = "score.json")]
        out: PathBuf,
    },
    /// Haskell source policy: check CANDIDATE against BASELINE (as `cb gate` does)
    HsPolicy {
        baseline: PathBuf,
        candidate: PathBuf,
        /// Source dirs (module roots), relative to both trees
        #[arg(long = "src", default_value = "src")]
        src: Vec<String>,
    },
    /// Decide an attempt's status and append it to results.jsonl (trusted)
    Record {
        slug: String,
        #[arg(long, default_value = "challenges")]
        root: PathBuf,
        /// simple: baseline | promotion | pr; research: pr | accept | baseline
        #[arg(long)]
        stage: String,
        /// Research only: the submission.toml (default: from the challenge dir)
        #[arg(long)]
        declaration: Option<PathBuf>,
        /// Score claims: two for baseline/promotion (promotion with `decision = "pooled"`:
        /// 2 to 8), one for pr
        #[arg(long = "run", required = true)]
        runs: Vec<PathBuf>,
        #[arg(long)]
        commit: String,
        /// The attempt's author (required, except with --id)
        #[arg(long)]
        by: Option<String>,
        #[arg(long, default_value = "")]
        model: String,
        /// UTC timestamp, e.g. $(date -u +%FT%TZ)
        #[arg(long)]
        at: String,
        /// Patch mode, stage pr: the gate.json written by `cb gate`
        #[arg(long, conflicts_with = "id")]
        gate: Option<PathBuf>,
        /// Patch mode, stage promotion: the landed submissions/<id>.patch
        #[arg(long)]
        id: Option<String>,
        /// Patch mode: the PR number
        #[arg(long)]
        pr: Option<u64>,
        /// Patch mode: the PR author's numeric account id
        #[arg(long)]
        by_id: Option<u64>,
    },
    /// Patch mode: list landed patches with no verdict yet, in landing order (JSON)
    Pending {
        slug: String,
        #[arg(long, default_value = "challenges")]
        root: PathBuf,
    },
    /// Patch mode: copy the baseline (or baseline + a landed patch) to work/<slug>/ to edit
    Work {
        slug: String,
        #[arg(long, default_value = "challenges")]
        root: PathBuf,
        /// Start from this landed patch, or `record` for the current record, instead of the baseline
        #[arg(long)]
        from: Option<String>,
        /// Replace a non-empty work/<slug>/
        #[arg(long)]
        force: bool,
    },
    /// Patch mode: write the record's (or baseline's, or a landed patch's) tree to --out, print one JSON line
    Export {
        slug: String,
        #[arg(long, default_value = "challenges")]
        root: PathBuf,
        /// `record` (the default), `baseline` or a landed patch id
        #[arg(long, default_value = "record")]
        from: String,
        /// Directory to write; must not exist or must be empty
        #[arg(long)]
        out: PathBuf,
    },
    /// Patch mode: turn the edits in work/<slug>/ into submissions/<id>.patch
    Patch {
        slug: String,
        #[arg(long, default_value = "challenges")]
        root: PathBuf,
        #[arg(long)]
        id: String,
        /// One line, up to 120 characters
        #[arg(long)]
        summary: String,
        /// `baseline` or a submission id (default: work/<slug>.from)
        #[arg(long)]
        builds_on: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        harness: Option<String>,
        /// A file whose text goes between the header and the diff
        #[arg(long)]
        notes: Option<PathBuf>,
        /// The edited tree (default: work/<slug>/ beside the challenges root)
        #[arg(long)]
        work: Option<PathBuf>,
    },
    /// Patch mode: patch work/<slug>/, score it, commit only the patch, push and open the PR
    Submit {
        slug: String,
        /// The challenges directory [default: `challenges` at the checkout's top level, from
        /// any directory in it]. A relative path given here is relative to the current one
        #[arg(long)]
        root: Option<PathBuf>,
        /// One line, up to 120 characters
        #[arg(long)]
        summary: String,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        harness: Option<String>,
        /// The submission id (default: the current branch). A new id starts a new branch
        /// from upstream main
        #[arg(long)]
        id: Option<String>,
        /// Stop after scoring: commit, push and open nothing
        #[arg(long)]
        no_pr: bool,
    },
    /// Render a PR comment from gate/score/record JSON (untrusted text neutralised)
    Comment {
        #[arg(long)]
        gate: PathBuf,
        #[arg(long)]
        score: Option<PathBuf>,
        #[arg(long)]
        entry: Option<PathBuf>,
    },
    /// Write per-challenge feed JSON (toolkit Snapshot fields) + the public status site
    Feed {
        #[arg(long, default_value = "challenges")]
        root: PathBuf,
        #[arg(long, default_value = "target/public")]
        out: PathBuf,
        /// Where <out> is served (feed URLs are built from it)
        #[arg(long)]
        base_url: String,
        /// UTC timestamp, e.g. $(date -u +%FT%TZ)
        #[arg(long)]
        at: String,
    },
    /// Run a participant command under limits (CB_LIMITS, CB_SANDBOX) and measure it
    Participant {
        /// Write the measurement report (JSON) here
        #[arg(long)]
        report: Option<PathBuf>,
        #[arg(last = true, required = true)]
        cmd: Vec<String>,
    },
    /// Build and judge a research submission, writing measure.json
    Measure {
        slug: String,
        #[arg(long, default_value = "challenges")]
        root: PathBuf,
        /// A gate export dir (cb gate --out)
        #[arg(long, conflicts_with = "id")]
        submission: Option<PathBuf>,
        /// A submission already in the challenge
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        sandbox: bool,
        #[arg(long, default_value = "measure.json")]
        out: PathBuf,
    },
    /// Score candidates against the rubric
    Rank {
        #[arg(long, default_value = "candidates")]
        dir: PathBuf,
    },
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Import {
            benchmark_json,
            url,
            out,
        } => import(&benchmark_json, &url, &out),
        Command::Participant { report, cmd } => {
            let sandbox = std::env::var("CB_SANDBOX").is_ok_and(|v| v == "1");
            let limits = research::participant::limits_from_env();
            match research::participant::run(&cmd, &limits, sandbox) {
                Ok(r) => {
                    if let Some(p) = report {
                        let text = serde_json::to_string_pretty(&r).unwrap();
                        if let Err(e) = std::fs::write(&p, text + "\n") {
                            eprintln!("cb: write {}: {e}", p.display());
                            std::process::exit(125);
                        }
                    }
                    std::process::exit(research::participant::exit_code(&r));
                }
                Err(e) => {
                    eprintln!("cb: {e}");
                    // Tell the judge this was the infrastructure, not the submission.
                    if let Some(p) = report {
                        let r = research::participant::Report::infra(e, 0.0);
                        let text = serde_json::to_string_pretty(&r).unwrap();
                        let _ = std::fs::write(&p, text + "\n");
                    }
                    std::process::exit(125);
                }
            }
        }
        Command::Measure {
            slug,
            root,
            submission,
            id,
            sandbox,
            out,
        } => {
            let source = match (&submission, &id) {
                (Some(d), _) => Ok(research::measure::Source::Export(d)),
                (None, Some(i)) => Ok(research::measure::Source::Id(i)),
                (None, None) => Err("give --submission or --id".to_string()),
            };
            source
                .and_then(|s| research::measure::measure(&root, &slug, s, sandbox, None))
                .and_then(|v| {
                    let text = serde_json::to_string_pretty(&v).unwrap();
                    println!("{text}");
                    std::fs::write(&out, text + "\n").map_err(|e| e.to_string())
                })
        }
        Command::Rank { dir } => candidate::rank(&dir).map(|table| print!("{table}")),
        Command::New {
            slug,
            kind,
            family,
            kit,
            root,
        } => match (kind, family) {
            (ChallengeType::Research, None) if kit.is_none() => {
                research::scaffold::scaffold(&root, &slug)
            }
            (ChallengeType::Research, _) => {
                Err("--family and --kit are for simple challenges".into())
            }
            (ChallengeType::Simple, None) => {
                Err("--family is required for simple challenges".into())
            }
            (ChallengeType::Simple, Some(family)) => {
                let family = family.to_possible_value().unwrap();
                let kit = kit.map(|k| k.to_possible_value().unwrap());
                challenge::scaffold(
                    &root,
                    &slug,
                    family.get_name(),
                    kit.as_ref().map(|k| k.get_name()),
                )
            }
        }
        .map(|dir| println!("created {}", dir.display())),
        Command::Preflight { slug, root, out } => run_preflight(&root.join(&slug), &out),
        Command::Site { dir, out } => {
            site::build(&dir, &out).map(|p| println!("wrote {} (internal only)", p.display()))
        }
        Command::Feed {
            root,
            out,
            base_url,
            at,
        } => feed::build(&root, &out, &base_url, &at).map(|slugs| {
            println!(
                "wrote {} feed(s) + status site to {}: {}",
                slugs.len(),
                out.display(),
                slugs.join(", ")
            )
        }),
        Command::Gate {
            base,
            head,
            repo,
            actor,
            out,
            json,
        } => {
            let mut g =
                pipeline::gate_as(&repo, "challenges", &base, &head, &out, actor.as_deref());
            let ci = std::env::var("GITHUB_ACTIONS").ok();
            if let Some(e) = actor_required(g.mode.as_deref(), actor.as_deref(), ci.as_deref()) {
                g.errors.push(e);
                let _ = std::fs::remove_dir_all(&out);
            }
            let text = serde_json::to_string_pretty(&g.json(&base, &head)).unwrap();
            std::fs::write(&json, text + "\n")
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    if g.errors.is_empty() {
                        println!("gate ok: {}", g.slug.unwrap_or_default());
                        Ok(())
                    } else {
                        Err(refusal(&g.errors))
                    }
                })
        }
        Command::Score {
            slug,
            root,
            baseline,
            submission,
            patch,
            id,
            sandbox,
            against_record,
            out,
        } => {
            // --patch / --id: the patched tree, built in a scratch dir. No flags in patch
            // mode: the patch `cb patch` would write from work/<slug>/, applied the same way.
            let no_flags = !baseline && submission.is_none();
            let patched = match (&patch, &id) {
                (None, None) if no_flags => match challenge::Spec::load(&root.join(&slug)) {
                    Ok(spec) if spec.patch_mode().is_some() => work_tree(&root, &slug).map(Some),
                    _ => Ok(None),
                },
                (None, None) => Ok(None),
                _ => challenge::Spec::load(&root.join(&slug)).and_then(|spec| {
                    if spec.patch_mode().is_none() {
                        return Err("--patch and --id are for patch-mode challenges".to_string());
                    }
                    let file = match (&patch, &id) {
                        (Some(f), _) => f.clone(),
                        (None, Some(i)) if patch::is_id(i) => root
                            .join(&slug)
                            .join("submissions")
                            .join(format!("{i}.patch")),
                        (None, _) => return Err("--id: not a valid submission id".to_string()),
                    };
                    pipeline::patched_tree(&root, &slug, &file).map(Some)
                }),
            };
            let from_work = patch.is_none() && id.is_none() && matches!(patched, Ok(Some(_)));
            let rec = if against_record {
                pipeline::record_tree(&root, &slug)
            } else {
                Ok(None)
            };
            let scored = patched.and_then(|patched| {
                let source = match (&patched, &submission, baseline) {
                    // --id: the claim names the landed submission it scored.
                    (Some(t), _, _) => match &id {
                        Some(i) => pipeline::Source::Landed(i, t),
                        None => pipeline::Source::Tree(t),
                    },
                    (None, Some(dir), _) => pipeline::Source::Submission(dir),
                    (None, None, true) => pipeline::Source::Baseline,
                    (None, None, false) => pipeline::Source::AsIs,
                };
                let v = rec.and_then(|rec| {
                    let against = rec.as_ref().map(|(c, t)| (c.as_str(), t.as_path()));
                    pipeline::score(&root, &slug, source, sandbox, against)
                });
                if let Some(t) = &patched {
                    let _ = std::fs::remove_dir_all(t);
                }
                v
            });
            scored.and_then(|v| {
                let text = serde_json::to_string_pretty(&v).unwrap();
                println!("{text}");
                if from_work {
                    eprintln!("{}", work_summary(&slug, &v));
                }
                std::fs::write(&out, text + "\n").map_err(|e| e.to_string())
            })
        }
        Command::HsPolicy {
            baseline,
            candidate,
            src,
        } => match haskellpolicy::check(&baseline, &candidate, &src) {
            Ok(()) => {
                println!("haskell policy: clean");
                Ok(())
            }
            Err(e) => Err(format!("haskell policy:\n  {}", e.join("\n  "))),
        },
        Command::Record {
            slug,
            root,
            stage,
            declaration,
            runs,
            commit,
            by,
            model,
            at,
            gate,
            id,
            pr,
            by_id,
        } => {
            let research = match challenge::challenge_type(&root.join(&slug)) {
                Ok(t) => t == "research",
                Err(e) => return fail(&e),
            };
            let patch_mode = match challenge::Spec::load(&root.join(&slug)) {
                Ok(spec) => !research && spec.patch_mode().is_some(),
                Err(_) if research => false,
                Err(e) => return fail(&e),
            };
            let patch_flags = gate.is_some() || id.is_some() || pr.is_some() || by_id.is_some();
            if patch_flags && !patch_mode {
                return fail("--gate, --id, --pr and --by-id are for patch-mode challenges");
            }
            if by.is_none() && id.is_none() {
                return fail("--by is required (except with --id)");
            }
            let by_str = by.as_deref().unwrap_or("");
            if research {
                if !matches!(stage.as_str(), "pr" | "accept" | "baseline") {
                    return fail("stage: pr, accept or baseline");
                }
                let a = pipeline::Attempt {
                    stage: &stage,
                    commit: &commit,
                    by: by_str,
                    model: &model,
                    at: &at,
                    submission: None,
                    meta: None,
                };
                return match record_research(&root, &slug, declaration.as_deref(), &runs, &a) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => fail(&e),
                };
            }
            if declaration.is_some() {
                return fail("--declaration is for research challenges");
            }
            if !matches!(stage.as_str(), "baseline" | "promotion" | "pr") {
                return fail("stage: baseline, promotion or pr");
            }
            if patch_mode {
                return match record_patch(
                    &root,
                    &slug,
                    &stage,
                    &runs,
                    &PatchFlags {
                        gate: gate.as_deref(),
                        id: id.as_deref(),
                        by: by.as_deref(),
                        pr,
                        by_id,
                    },
                    &commit,
                    &model,
                    &at,
                ) {
                    Ok(out) => {
                        println!("{out}");
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(&e),
                };
            }
            runs.iter()
                .map(|p| pipeline::read_claim(p))
                .collect::<Result<Vec<_>, _>>()
                .and_then(|runs| {
                    let a = pipeline::Attempt {
                        stage: &stage,
                        commit: &commit,
                        by: by_str,
                        model: &model,
                        at: &at,
                        submission: None,
                        meta: None,
                    };
                    let entry = pipeline::record(&root, &slug, &runs, &a)?;
                    let rc = pipeline::record_commit(&root, &slug)?;
                    let editable = challenge::Spec::load(&root.join(&slug))?.editable().to_vec();
                    println!(
                        "{}",
                        serde_json::json!({"entry": entry, "record_commit": rc, "editable": editable})
                    );
                    Ok(())
                })
        }
        Command::Pending { slug, root } => pending::pending(&root, &slug).map(|p| {
            println!(
                "{}",
                serde_json::json!({"pending": p.pending, "stuck": p.stuck})
            )
        }),
        Command::Work {
            slug,
            root,
            from,
            force,
        } => workdir::work(&root, &slug, from.as_deref(), force).map(|w| {
            println!("{}", w.display());
            eprintln!(
                "Edit the files there, then run `cb score {slug}`; when it is good, \
                 `cb submit {slug} --summary \"…\"`. Keep work/ out of git (add it to .gitignore)."
            );
        }),
        Command::Export {
            slug,
            root,
            from,
            out,
        } => export::export(&root, &slug, &from, &out).map(|v| println!("{v}")),
        Command::Patch {
            slug,
            root,
            id,
            summary,
            builds_on,
            model,
            harness,
            notes,
            work,
        } => workdir::write_patch_listed(
            &root,
            &slug,
            &workdir::PatchArgs {
                id: &id,
                summary: &summary,
                builds_on: builds_on.as_deref(),
                model: model.as_deref(),
                harness: harness.as_deref(),
                notes: notes.as_deref(),
                work: work.as_deref(),
            },
        )
        .map(|(f, listed)| {
            eprintln!("The patch carries:");
            for line in listed {
                eprintln!("  {line}");
            }
            println!("{}", f.display());
        }),
        Command::Submit {
            slug,
            root,
            summary,
            model,
            harness,
            id,
            no_pr,
        } => pipeline::git_str(Path::new("."), &["rev-parse", "--show-toplevel"])
            .map_err(|_| "cb submit runs inside a git checkout of the challenges repo".to_string())
            .and_then(|repo| {
                let root = root.unwrap_or_else(|| Path::new(&repo).join("challenges"));
                submit::submit(
                    Path::new(&repo),
                    &root,
                    &slug,
                    &submit::SubmitArgs {
                        summary: &summary,
                        model: model.as_deref(),
                        harness: harness.as_deref(),
                        id: id.as_deref(),
                        no_pr,
                    },
                )
            }),
        Command::Comment { gate, score, entry } => {
            let load = |p: &PathBuf| pipeline::read_claim(p);
            let gate = load(&gate);
            let score = score.as_ref().map(load).transpose();
            let entry = entry.as_ref().map(load).transpose();
            match (gate, score, entry) {
                (Ok(g), Ok(s), Ok(e)) => {
                    print!(
                        "{}",
                        pipeline::comment(&g, s.as_ref(), e.as_ref().map(|e| &e["entry"]))
                    );
                    Ok(())
                }
                (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => Err(e),
            }
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cb: {e}");
            ExitCode::FAILURE
        }
    }
}

fn record_research(
    root: &std::path::Path,
    slug: &str,
    declaration: Option<&std::path::Path>,
    runs: &[PathBuf],
    a: &pipeline::Attempt,
) -> Result<(), String> {
    let runs = runs
        .iter()
        .map(|p| pipeline::read_claim(p))
        .collect::<Result<Vec<_>, _>>()?;
    let path = match declaration {
        Some(p) => p.to_path_buf(),
        None => {
            let id = runs[0]["submission"].as_str().unwrap_or("");
            if !challenge::is_slug(id) {
                return Err(format!("run submission {id:?} is not a slug"));
            }
            root.join(slug)
                .join("submissions")
                .join(id)
                .join("submission.toml")
        }
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let decl = research::spec::Declaration::parse(&text)?;
    let entry = research::record::record(root, slug, &decl, &runs, a)?;
    println!(
        "{}",
        serde_json::json!({"entry": entry, "submission": decl.id})
    );
    Ok(())
}

/// The patch-mode flags of `cb record`.
#[derive(Default)]
struct PatchFlags<'a> {
    gate: Option<&'a Path>,
    id: Option<&'a str>,
    by: Option<&'a str>,
    pr: Option<u64>,
    by_id: Option<u64>,
}

/// Who and what a patch-mode attempt is: its submission id (none for a baseline), author,
/// the header's model, and the `Attempt::meta` to record.
#[derive(Debug)]
struct PatchAttempt {
    id: Option<String>,
    by: String,
    model: Option<String>,
    meta: Option<serde_json::Value>,
}

/// Resolves a patch-mode attempt: stage `pr` from `--gate`, stage `promotion` from `--id` and
/// the landed patch, stage `baseline` from neither. Values taken from a gate.json or a patch are
/// untrusted: they only ever become JSON strings, and are escaped in error messages.
fn patch_attempt(
    root: &Path,
    slug: &str,
    stage: &str,
    f: &PatchFlags,
) -> Result<PatchAttempt, String> {
    use serde_json::{json, Value};
    let str_of = |v: &Value| v.as_str().map(String::from);
    match (stage, f.gate, f.id) {
        ("baseline", None, None) if f.pr.is_none() && f.by_id.is_none() => Ok(PatchAttempt {
            id: None,
            by: f.by.ok_or("--by is required")?.into(),
            model: None,
            meta: None,
        }),
        ("pr", Some(path), None) => {
            let g = pipeline::read_claim(path)?;
            if g["ok"] != Value::Bool(true) {
                return Err(format!("{}: the gate did not pass", path.display()));
            }
            if g["slug"].as_str() != Some(slug) {
                return Err(format!(
                    "{}: the gate is for {}, not {slug}",
                    path.display(),
                    pipeline::esc(&g["slug"].to_string())
                ));
            }
            if g["mode"].as_str() != Some("patch") {
                return Err(format!("{}: not a patch-mode gate", path.display()));
            }
            let id = match g["submission"].as_str() {
                Some(id) if patch::is_id(id) => id.to_string(),
                _ => {
                    return Err(format!(
                        "{}: submission {} is not a valid id",
                        path.display(),
                        pipeline::esc(&g["submission"].to_string())
                    ))
                }
            };
            let by = f.by.ok_or("--by is required")?;
            if !patch::id_belongs_to(&id, by) {
                return Err(format!(
                    "{}: submission id {id} does not belong to --by {} (it must start with `{}-`)",
                    path.display(),
                    pipeline::esc(by),
                    pipeline::esc(&by.to_lowercase())
                ));
            }
            let d = &g["declaration"];
            Ok(PatchAttempt {
                id: Some(id),
                by: by.into(),
                model: str_of(&d["model"]),
                meta: Some(json!({"builds_on": d["builds_on"], "summary": d["summary"],
                                  "harness": d["harness"], "patch_sha": g["patch_sha"],
                                  "tree": g["tree"], "pr": f.pr, "by_id": f.by_id})),
            })
        }
        ("promotion", None, Some(id)) => {
            if !patch::is_id(id) {
                return Err(format!("--id {:?} is not a valid id", pipeline::esc(id)));
            }
            let spec = challenge::Spec::load(&root.join(slug))?;
            let max = spec.patch_mode().map_or(0, |s| s.max_patch_bytes);
            let file = root
                .join(slug)
                .join("submissions")
                .join(format!("{id}.patch"));
            let len = std::fs::metadata(&file)
                .map_err(|e| format!("{}: {e}", file.display()))?
                .len();
            if len > max {
                return Err(format!(
                    "{}: {len} bytes, over max_patch_bytes",
                    file.display()
                ));
            }
            let text =
                std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let (header, _, _) = patch::split(&text)
                .map_err(|e| format!("{}: {}", file.display(), pipeline::esc(&e.join("; "))))?;
            // The gate's patch_sha: the blob id.
            let sha = pipeline::patch_blob_id(root, slug, id)?;
            // The PR that landed these bytes, as recorded at stage pr.
            let results = pipeline::read_results(root, slug)?;
            let landed = results.iter().rev().find(|e| {
                e["stage"] == "pr"
                    && e["submission"].as_str() == Some(id)
                    && e["patch_sha"].as_str() == Some(&sha)
            });
            let from_pr = |k: &str| landed.map_or(Value::Null, |e| e[k].clone());
            Ok(PatchAttempt {
                id: Some(id.into()),
                by: f
                    .by
                    .map(String::from)
                    .or_else(|| landed.and_then(|e| str_of(&e["by"])))
                    .unwrap_or_else(|| "unknown".into()),
                model: header.model.clone(),
                meta: Some(
                    json!({"builds_on": header.builds_on, "summary": header.summary,
                                  "harness": header.harness, "patch_sha": sha,
                                  "pr": f.pr.map_or_else(|| from_pr("pr"), Value::from),
                                  "by_id": f.by_id.map_or_else(|| from_pr("by_id"), Value::from)}),
                ),
            })
        }
        ("baseline", _, _) => {
            Err("stage baseline takes none of --gate, --id, --pr, --by-id".into())
        }
        ("pr", _, _) => Err("patch mode: stage pr needs --gate (and not --id)".into()),
        ("promotion", _, _) => {
            Err("patch mode: stage promotion needs --id (and not --gate)".into())
        }
        _ => Err("stage: baseline, promotion or pr".into()),
    }
}

/// `cb record` for a patch-mode challenge. Returns its stdout, `{"entry", "remove"}`: `remove`
/// is the patch to delete from main when a promotion was rejected.
#[allow(clippy::too_many_arguments)]
fn record_patch(
    root: &Path,
    slug: &str,
    stage: &str,
    runs: &[PathBuf],
    f: &PatchFlags,
    commit: &str,
    model: &str,
    at: &str,
) -> Result<serde_json::Value, String> {
    let p = patch_attempt(root, slug, stage, f)?;
    let runs = runs
        .iter()
        .map(|p| pipeline::read_claim(p))
        .collect::<Result<Vec<_>, _>>()?;
    let a = pipeline::Attempt {
        stage,
        commit,
        by: &p.by,
        model: p.model.as_deref().unwrap_or(model),
        at,
        submission: p.id.as_deref(),
        meta: p.meta.as_ref(),
    };
    let entry = pipeline::record(root, slug, &runs, &a)?;
    // `record` gives a landed patch one verdict; never name a promoted patch for removal.
    let promoted = |id: &str| -> Result<bool, String> {
        Ok(pipeline::read_results(root, slug)?.iter().any(|e| {
            e["stage"] == "promotion" && e["status"] == "promoted" && e["submission"] == id
        }))
    };
    let remove = match (&p.id, stage, entry["status"].as_str()) {
        (Some(id), "promotion", Some("rejected")) if !promoted(id)? => Some(
            root.join(slug)
                .join("submissions")
                .join(format!("{id}.patch"))
                .display()
                .to_string(),
        ),
        _ => None,
    };
    Ok(serde_json::json!({"entry": entry, "remove": remove}))
}

/// `cb gate` under GitHub Actions (`github_actions` is `GITHUB_ACTIONS`): a patch-mode gate
/// must name the PR author, or id ownership goes unchecked. Returns the refusal, if any.
fn actor_required(
    mode: Option<&str>,
    actor: Option<&str>,
    github_actions: Option<&str>,
) -> Option<String> {
    (mode == Some("patch") && actor.is_none() && github_actions == Some("true")).then(|| {
        "a patch-mode gate under GitHub Actions needs --actor: pass --actor with the PR author's login"
            .to_string()
    })
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("cb: {msg}");
    ExitCode::FAILURE
}

/// Writes one draft per track; never overwrites an existing candidate.
fn import(json: &Path, url: &str, out: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(json).map_err(|e| format!("{}: {e}", json.display()))?;
    let drafts = candidate::import(&text, url)?;
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    for (slug, body) in drafts {
        let path = out.join(format!("{slug}.toml"));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, body.as_bytes()))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

/// Prints the report, writes it as JSON, and fails if anything blocks launch.
fn run_preflight(dir: &Path, out: &Path) -> Result<(), String> {
    let report = preflight::run_all(dir)?;
    print!("{}", preflight::render(&report));
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let path = out.join(format!("{}.json", report.slug));
    let json = serde_json::to_string_pretty(&report.json()).map_err(|e| e.to_string())?;
    std::fs::write(&path, json + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
    println!("wrote {}", path.display());
    if report.blocked() {
        Err("preflight blocked".into())
    } else {
        Ok(())
    }
}

/// The `cb gate` refusal for the log: one line per error, control characters escaped, and each
/// line starting with "- " so none can begin a GitHub workflow command.
fn refusal(errors: &[String]) -> String {
    let lines: Vec<String> = errors
        .iter()
        .map(|e| format!("  - {}", pipeline::esc(e)))
        .collect();
    format!("gate refused:\n{}", lines.join("\n"))
}

/// `cb score <slug>` with no flags in patch mode: writes the patch `cb patch` would write
/// from `work/<slug>/` into a scratch dir, and returns the patched tree (a scratch dir the
/// caller removes). The patch's scratch dir is removed on every path.
fn work_tree(root: &Path, slug: &str) -> Result<PathBuf, String> {
    let text = workdir::work_patch_text(root, slug, &format!("work/{slug}/"))?;
    let dir = paths::scratch(&format!("score-work-{slug}"));
    let file = dir.join("work.patch");
    let tree = std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(&file, text))
        .map_err(|e| format!("{}: {e}", file.display()))
        .and_then(|_| pipeline::patched_tree(root, slug, &file));
    let _ = std::fs::remove_dir_all(&dir);
    tree
}

/// The line `cb score <slug>` prints on stderr after scoring `work/<slug>/`.
fn work_summary(slug: &str, v: &serde_json::Value) -> String {
    let status = v["status"].as_str().unwrap_or("?");
    match (v["value"].as_f64(), v["reason"].as_str()) {
        (Some(value), _) => format!("scored work/{slug}/: {status} {value}×"),
        (None, Some(reason)) => format!("scored work/{slug}/: {status} ({reason})"),
        (None, None) => format!("scored work/{slug}/: {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patchgate::tests::patch_repo;
    use serde_json::json;

    fn gate_file(g: serde_json::Value) -> PathBuf {
        let f = paths::scratch("gate-json");
        std::fs::write(&f, g.to_string()).unwrap();
        f
    }

    fn good_gate() -> serde_json::Value {
        json!({"ok": true, "slug": "toy", "mode": "patch", "submission": "alice-first",
               "declaration": {"challenge": "toy", "builds_on": "baseline", "summary": "s",
                               "model": "m1", "harness": "h1"},
               "patch_sha": "abc", "tree": "def"})
    }

    #[test]
    fn a_pr_attempt_takes_its_identity_from_the_gate() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let g = gate_file(good_gate());
        let p = patch_attempt(
            &root,
            "toy",
            "pr",
            &PatchFlags {
                gate: Some(&g),
                id: None,
                by: Some("alice"),
                pr: Some(7),
                by_id: Some(99),
            },
        )
        .unwrap();
        assert_eq!(p.id.as_deref(), Some("alice-first"));
        assert_eq!(p.by, "alice");
        assert_eq!(p.model.as_deref(), Some("m1"));
        let m = p.meta.unwrap();
        assert_eq!(m["summary"], "s");
        assert_eq!(m["harness"], "h1");
        assert_eq!(m["patch_sha"], "abc");
        assert_eq!(m["tree"], "def");
        assert_eq!(m["pr"], 7);
        assert_eq!(m["by_id"], 99);
    }

    #[test]
    fn a_gate_that_did_not_pass_or_is_for_another_challenge_is_refused() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let refused = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut g = good_gate();
            change(&mut g);
            patch_attempt(
                &root,
                "toy",
                "pr",
                &PatchFlags {
                    gate: Some(&gate_file(g)),
                    id: None,
                    by: Some("a"),
                    pr: None,
                    by_id: None,
                },
            )
            .unwrap_err()
        };
        assert!(refused(&|g| g["ok"] = false.into()).contains("did not pass"));
        assert!(refused(&|g| g["ok"] = "true".into()).contains("did not pass"));
        assert!(refused(&|g| g["slug"] = "other\n::x".into()).contains("other\\n::x"));
        assert!(refused(&|g| g["mode"] = "inplace".into()).contains("patch"));
        assert!(refused(&|g| g["submission"] = "../x".into()).contains("not a valid id"));
        // The wrong flag for the stage.
        let g = gate_file(good_gate());
        assert!(patch_attempt(
            &root,
            "toy",
            "promotion",
            &PatchFlags {
                gate: Some(&g),
                id: None,
                by: None,
                pr: None,
                by_id: None
            }
        )
        .is_err());
        assert!(patch_attempt(
            &root,
            "toy",
            "pr",
            &PatchFlags {
                gate: None,
                id: Some("alice-first"),
                by: Some("a"),
                pr: None,
                by_id: None
            }
        )
        .is_err());
    }

    #[test]
    fn a_promotion_reads_the_landed_patch_and_defaults_from_its_pr_entry() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        // The blob id the gate records for the patch.
        let sha = pipeline::git_str(
            &dir,
            &[
                "rev-parse",
                "HEAD:challenges/toy/submissions/alice-first.patch",
            ],
        )
        .unwrap();
        // No pr entry yet: by is unknown.
        let p = patch_attempt(
            &root,
            "toy",
            "promotion",
            &PatchFlags {
                gate: None,
                id: Some("alice-first"),
                by: None,
                pr: None,
                by_id: None,
            },
        )
        .unwrap();
        assert_eq!(p.by, "unknown");
        assert_eq!(p.model.as_deref(), Some("m1"));
        let m = p.meta.unwrap();
        assert_eq!(m["summary"], "a bit lower");
        assert_eq!(m["builds_on"], "baseline");
        assert_eq!(m["patch_sha"], sha.as_str());
        assert!(m["pr"].is_null());
        // A pr entry for the same patch supplies by, by_id and pr; the latest one wins, and one
        // for other bytes is ignored.
        let results = root.join("toy/results.jsonl");
        let mut text = std::fs::read_to_string(&results).unwrap();
        for (by, sha, pr) in [
            ("alice", sha.as_str(), 6),
            ("alice2", sha.as_str(), 7),
            ("mallory", "0000", 8),
        ] {
            text += &format!(
                "{}\n",
                json!({"stage": "pr", "status": "valid_claim_better", "submission": "alice-first",
                       "patch_sha": sha, "by": by, "by_id": 99, "pr": pr})
            );
        }
        std::fs::write(&results, text).unwrap();
        let p = patch_attempt(
            &root,
            "toy",
            "promotion",
            &PatchFlags {
                gate: None,
                id: Some("alice-first"),
                by: None,
                pr: None,
                by_id: None,
            },
        )
        .unwrap();
        assert_eq!(p.by, "alice2");
        let m = p.meta.unwrap();
        assert_eq!(m["pr"], 7);
        assert_eq!(m["by_id"], 99);
        // Flags override the defaults.
        let p = patch_attempt(
            &root,
            "toy",
            "promotion",
            &PatchFlags {
                gate: None,
                id: Some("alice-first"),
                by: Some("b"),
                pr: Some(9),
                by_id: None,
            },
        )
        .unwrap();
        assert_eq!(p.by, "b");
        assert_eq!(p.meta.unwrap()["pr"], 9);
    }

    /// Writes each claim to its own file.
    fn claim_files(claims: &[serde_json::Value]) -> Vec<PathBuf> {
        claims
            .iter()
            .map(|c| {
                let f = paths::scratch("claim");
                std::fs::write(&f, c.to_string()).unwrap();
                f
            })
            .collect()
    }

    fn flags<'a>(gate: Option<&'a Path>, id: Option<&'a str>) -> PatchFlags<'a> {
        PatchFlags {
            gate,
            id,
            by: Some("alice"),
            pr: None,
            by_id: None,
        }
    }

    /// A patch-mode `toy` with a baseline of 50 recorded through `record_patch`.
    fn with_baseline() -> (PathBuf, PathBuf) {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let v = json!({"slug": "toy", "status": "valid", "value": 50.0, "submission": "baseline"});
        let runs = claim_files(&[v.clone(), v]);
        let out = record_patch(
            &root,
            "toy",
            "baseline",
            &runs,
            &flags(None, None),
            "c0",
            "",
            "t0",
        );
        assert_eq!(out.unwrap()["entry"]["status"], "baseline");
        (dir, root)
    }

    #[test]
    fn a_gate_model_is_stored_cut_and_without_control_characters() {
        let (_dir, root) = with_baseline();
        let mut g = good_gate();
        let model = format!("{}\n::warning::{}", "m".repeat(250), "n".repeat(250));
        g["declaration"]["model"] = model.as_str().into();
        let g = gate_file(g);
        let runs =
            claim_files(&[json!({"slug": "toy", "status": "valid", "value": 45.0, "tree": "def"})]);
        let out = record_patch(
            &root,
            "toy",
            "pr",
            &runs,
            &flags(Some(&g), None),
            "c1",
            "",
            "t1",
        )
        .unwrap();
        let stored = out["entry"]["model"].as_str().unwrap();
        assert_eq!(stored, "m".repeat(200));
        let line = std::fs::read_to_string(root.join("toy/results.jsonl")).unwrap();
        let last: serde_json::Value = serde_json::from_str(line.lines().last().unwrap()).unwrap();
        assert_eq!(last["model"], stored);
        // With the cut further out, the control character is dropped, not escaped.
        let mut g = good_gate();
        g["declaration"]["model"] = "a\n\r\u{1b}b".into();
        let g = gate_file(g);
        let out = record_patch(
            &root,
            "toy",
            "pr",
            &runs,
            &flags(Some(&g), None),
            "c2",
            "",
            "t2",
        )
        .unwrap();
        assert_eq!(out["entry"]["model"], "ab");
    }

    #[test]
    fn a_rejected_promotion_names_the_patch_to_remove() {
        let (_dir, root) = with_baseline();
        let rejected = json!({"slug": "toy", "status": "rejected", "reason": "verify failed",
                              "submission": "alice-first"});
        let runs = claim_files(&[rejected.clone(), rejected]);
        let out = record_patch(
            &root,
            "toy",
            "promotion",
            &runs,
            &flags(None, Some("alice-first")),
            "c",
            "",
            "t",
        )
        .unwrap();
        assert_eq!(out["entry"]["status"], "rejected");
        assert_eq!(
            out["remove"],
            root.join("toy/submissions/alice-first.patch")
                .display()
                .to_string()
        );
        // With the default root, exactly `challenges/<slug>/submissions/<id>.patch`.
        assert!(out["remove"]
            .as_str()
            .unwrap()
            .ends_with("/challenges/toy/submissions/alice-first.patch"));
        // Not better: kept, nothing to remove (a fresh results.jsonl: alice-first is decided).
        let (_dir, root) = with_baseline();
        let worse = json!({"slug": "toy", "status": "valid", "value": 60.0, "submission": "alice-first",
                           "paired": {"submission": "baseline", "value": 50.0, "ratio": 1.2}});
        let runs = claim_files(&[worse.clone(), worse]);
        let out = record_patch(
            &root,
            "toy",
            "promotion",
            &runs,
            &flags(None, Some("alice-first")),
            "c",
            "",
            "t",
        )
        .unwrap();
        assert_eq!(out["entry"]["status"], "valid_not_promoted");
        assert!(out["remove"].is_null());
    }

    /// Records a promotion of alice-first from two claims with `status`.
    fn promote_alice(root: &Path, status: &str) -> Result<serde_json::Value, String> {
        let c = json!({"slug": "toy", "status": status, "value": 45.0, "submission": "alice-first",
                       "paired": {"submission": "baseline", "value": 50.0, "ratio": 0.9}});
        let runs = claim_files(&[c.clone(), c]);
        record_patch(
            root,
            "toy",
            "promotion",
            &runs,
            &flags(None, Some("alice-first")),
            "c",
            "",
            "t",
        )
    }

    #[test]
    fn a_landed_patch_gets_one_verdict() {
        for first in ["valid", "rejected"] {
            let (_dir, root) = with_baseline();
            let out = promote_alice(&root, first).unwrap();
            let want = if first == "valid" {
                "promoted"
            } else {
                "rejected"
            };
            assert_eq!(out["entry"]["status"], want);
            for again in ["valid", "rejected", "infra_failed"] {
                let e = promote_alice(&root, again).unwrap_err();
                assert!(e.contains("already decided") && e.contains(want), "{e}");
            }
        }
        // An infra failure is not a verdict: the drain tries again.
        let (_dir, root) = with_baseline();
        assert_eq!(
            promote_alice(&root, "infra_failed").unwrap()["entry"]["status"],
            "infra_failed"
        );
        assert_eq!(
            promote_alice(&root, "valid").unwrap()["entry"]["status"],
            "promoted"
        );
    }

    #[test]
    fn a_pr_record_for_someone_elses_id_is_refused() {
        let (_dir, root) = with_baseline();
        let g = gate_file(good_gate()); // alice-first
        let runs =
            claim_files(&[json!({"slug": "toy", "status": "valid", "value": 45.0, "tree": "def"})]);
        let f = PatchFlags {
            gate: Some(&g),
            id: None,
            by: Some("bob"),
            pr: None,
            by_id: None,
        };
        let e = record_patch(&root, "toy", "pr", &runs, &f, "c", "", "t").unwrap_err();
        assert!(e.contains("does not belong to --by bob"), "{e}");
        // A login that is only a prefix of the id's owner without the dash is not the owner.
        let f = PatchFlags {
            by: Some("alic"),
            ..f
        };
        assert!(record_patch(&root, "toy", "pr", &runs, &f, "c", "", "t").is_err());
        let f = PatchFlags {
            by: Some("Alice"),
            ..f
        };
        assert!(record_patch(&root, "toy", "pr", &runs, &f, "c", "", "t").is_ok());
    }

    #[test]
    fn a_patch_mode_gate_under_github_actions_needs_an_actor() {
        let refused = actor_required(Some("patch"), None, Some("true")).unwrap();
        assert!(refused.contains("--actor"), "{refused}");
        for (mode, actor, ci) in [
            (Some("patch"), Some("bob"), Some("true")),
            (Some("patch"), None, None),
            (Some("patch"), None, Some("false")),
            (Some("inplace"), None, Some("true")),
            (None, None, Some("true")),
        ] {
            assert_eq!(
                actor_required(mode, actor, ci),
                None,
                "{mode:?} {actor:?} {ci:?}"
            );
        }
    }

    #[test]
    fn baseline_refuses_patch_flags() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        let base = |pr, by_id| PatchFlags {
            gate: None,
            id: None,
            by: Some("baseline"),
            pr,
            by_id,
        };
        assert!(patch_attempt(&root, "toy", "baseline", &base(None, None)).is_ok());
        for f in [base(Some(1), None), base(None, Some(2))] {
            let e = patch_attempt(&root, "toy", "baseline", &f).unwrap_err();
            assert!(e.contains("--pr") && e.contains("--by-id"), "{e}");
        }
    }

    #[test]
    fn a_baseline_record_needs_by() {
        let (_dir, root) = with_baseline();
        let e = patch_attempt(
            &root,
            "toy",
            "baseline",
            &PatchFlags {
                by: None,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(e.contains("--by"), "{e}");
    }

    #[test]
    fn a_promotion_id_is_checked_before_any_path_is_built() {
        let dir = patch_repo();
        let root = dir.join("challenges");
        for bad in ["../../etc/passwd", "A-b", "x"] {
            let e = patch_attempt(
                &root,
                "toy",
                "promotion",
                &PatchFlags {
                    gate: None,
                    id: Some(bad),
                    by: None,
                    pr: None,
                    by_id: None,
                },
            )
            .unwrap_err();
            assert!(e.contains("not a valid"), "{e}");
        }
        let e = patch_attempt(
            &root,
            "toy",
            "promotion",
            &PatchFlags {
                gate: None,
                id: Some("bob-none"),
                by: None,
                pr: None,
                by_id: None,
            },
        )
        .unwrap_err();
        assert!(e.contains("bob-none"), "{e}");
    }

    #[test]
    fn refusal_keeps_each_error_on_one_line() {
        let r = refusal(&[
            "a\n::set-output name=slug::pwn".into(),
            "b\r::stop-commands::x\u{1b}[0m".into(),
        ]);
        assert_eq!(r.lines().count(), 3, "{r}");
        assert!(r.lines().skip(1).all(|l| l.starts_with("  - ")), "{r}");
        assert!(r.contains("a\\n::set-output name=slug::pwn"), "{r}");
        assert!(!r.contains('\r') && !r.contains('\u{1b}'), "{r}");
    }
}
