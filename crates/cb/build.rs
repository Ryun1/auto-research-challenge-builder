//! Embeds every kit under `kits/` into the binary, so `cb new --kit <kit>` needs no
//! source tree. Writes `$OUT_DIR/kits.rs`: one `KitFile` per file, sorted by path.
//!
//! In a git checkout of this repository, a kit is the files git tracks (`git ls-files`,
//! so a `git add`ed file counts). An untracked file that git ignores (a `.gitignore`
//! anywhere, `.git/info/exclude`, the user's global excludes) is skipped, as is a
//! directory named `target` (build output): neither is embedded. Any other untracked file
//! under `kits/` (a notes file, a new kit file not yet added) fails the build with its
//! path. Outside a git checkout (a crates.io-style tarball), the files on disk are
//! embedded, skipping directories named `target`, `judge/bin`, files named `.DS_Store`,
//! and whatever the kit's own `.gitignore` lists. Either way, a symlink anywhere in a
//! kit, a kit directory missing from or not listed in `KITS`, or an empty kit fails the
//! build.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Every directory under `kits/`, and nothing else (`challenge::KITS`, which a test
/// keeps equal to what is embedded). Sorted.
const KITS: [&str; 2] = ["rust", "uplc"];

fn fail(msg: String) -> ! {
    panic!("cb build.rs: {msg}");
}

/// A `.gitignore` line this script understands: a plain name (any depth) or an
/// anchored relative path, optionally ending in `/` (directories only).
struct Ignore {
    pattern: String,
    anchored: bool,
    dir_only: bool,
}

impl Ignore {
    fn matches(&self, rel: &str, name: &str, is_dir: bool) -> bool {
        if self.dir_only && !is_dir {
            return false;
        }
        if self.anchored {
            rel == self.pattern
        } else {
            name == self.pattern
        }
    }
}

fn read_gitignore(kit_dir: &Path, kit: &str) -> Vec<Ignore> {
    let path = kit_dir.join(".gitignore");
    let text = match std::fs::symlink_metadata(&path) {
        Err(_) => return Vec::new(),
        Ok(m) if !m.file_type().is_file() => {
            fail(format!("kits/{kit}/.gitignore is not a regular file"))
        }
        Ok(_) => std::fs::read_to_string(&path)
            .unwrap_or_else(|e| fail(format!("kits/{kit}/.gitignore: {e}"))),
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('!') || line.contains(['*', '?', '[', '\\']) {
            fail(format!(
                "kits/{kit}/.gitignore: {line:?}: only plain names and paths are supported here"
            ));
        }
        let dir_only = line.ends_with('/');
        let body = line.trim_end_matches('/');
        let anchored = body.contains('/');
        let pattern = body.trim_start_matches('/').to_string();
        if pattern.is_empty()
            || pattern
                .split('/')
                .any(|c| c.is_empty() || c == "." || c == "..")
        {
            fail(format!(
                "kits/{kit}/.gitignore: {line:?}: not a plain relative path"
            ));
        }
        out.push(Ignore {
            pattern,
            anchored,
            dir_only,
        });
    }
    out
}

/// Paths under `kits/` that git lists, relative to `kits/`.
fn under_kits(list: &[u8]) -> HashSet<String> {
    list.split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| {
            let p = String::from_utf8_lossy(p);
            p.strip_prefix("kits/").unwrap_or(&p).to_string()
        })
        .collect()
}

/// When `root` is the top of a git checkout: the files git tracks under `kits/`, and the
/// untracked paths there that git ignores (a wholly ignored directory as one entry ending
/// in `/`), both relative to `kits/`. `None` outside a checkout, or without git.
fn tracked(root: &Path) -> Option<(HashSet<String>, HashSet<String>)> {
    let git = |args: &[&str]| -> Option<Vec<u8>> {
        let out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .ok()?;
        out.status.success().then_some(out.stdout)
    };
    let top = String::from_utf8(git(&["rev-parse", "--show-toplevel"])?).ok()?;
    let top = std::fs::canonicalize(top.trim_end_matches('\n')).ok()?;
    // A tarball unpacked inside some other repository is not this checkout.
    if top != std::fs::canonicalize(root).ok()? {
        return None;
    }
    let list = git(&["ls-files", "-z", "--", "kits"])
        .unwrap_or_else(|| fail(format!("git ls-files in {}", root.display())));
    let ignored = git(&[
        "ls-files",
        "-z",
        "--others",
        "--ignored",
        "--exclude-standard",
        "--directory",
        "--",
        "kits",
    ])
    .unwrap_or_else(|| fail(format!("git ls-files --ignored in {}", root.display())));
    Some((under_kits(&list), under_kits(&ignored)))
}

struct Walk<'a> {
    kit: &'a str,
    ignore: Vec<Ignore>,
    /// In a git checkout: the tracked files under `kits/`, and the untracked paths there
    /// that git ignores, relative to `kits/`.
    tracked: Option<&'a (HashSet<String>, HashSet<String>)>,
    /// (relative path, absolute path, executable)
    files: Vec<(String, PathBuf, bool)>,
    /// Paths for `cargo:rerun-if-changed`.
    watch: Vec<PathBuf>,
}

impl Walk<'_> {
    fn skipped(&self, rel: &str, name: &str, is_dir: bool) -> bool {
        if let Some((_, ignored)) = self.tracked {
            // Git decides: build output and what git ignores are skipped, never embedded.
            let slash = if is_dir { "/" } else { "" };
            return (is_dir && name == "target")
                || ignored.contains(&format!("{}/{rel}{slash}", self.kit));
        }
        (is_dir && (name == "target" || rel == "judge/bin"))
            || (!is_dir && name == ".DS_Store")
            || self.ignore.iter().any(|i| i.matches(rel, name, is_dir))
    }

    /// Walks `dir` (relative path `rel`, "" for the kit root). Returns whether it skipped
    /// anything in this subtree: a directory with nothing skipped is watched as a whole
    /// (Cargo scans a directory recursively), otherwise only its files are watched, so a
    /// kit's build output never makes `cb` rebuild.
    fn dir(&mut self, dir: &Path, rel: &str) -> bool {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| fail(format!("{}: {e}", dir.display())))
            .map(|e| e.unwrap_or_else(|e| fail(format!("{}: {e}", dir.display()))))
            .collect();
        entries.sort_by_key(|e| e.file_name());
        let mut skipped_any = false;
        let mut own_files = Vec::new();
        let mut clean_dirs = Vec::new();
        for entry in entries {
            let name = entry.file_name().into_string().unwrap_or_else(|n| {
                fail(format!(
                    "kits/{}/{rel}: file name {n:?} is not UTF-8",
                    self.kit
                ))
            });
            let child_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path)
                .unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
            let kind = meta.file_type();
            if kind.is_symlink() {
                fail(format!(
                    "kits/{}/{child_rel} is a symlink: a kit is embedded as plain files; replace it with a copy",
                    self.kit
                ));
            }
            if self.skipped(&child_rel, &name, kind.is_dir()) {
                skipped_any = true;
                continue;
            }
            if kind.is_dir() {
                if self.dir(&path, &child_rel) {
                    skipped_any = true;
                } else {
                    clean_dirs.push(path);
                }
            } else if kind.is_file() {
                use std::os::unix::fs::PermissionsExt;
                if let Some((tracked, _)) = self.tracked {
                    if !tracked.contains(&format!("{}/{child_rel}", self.kit)) {
                        fail(format!(
                            "kits/{}/{child_rel} is not tracked by git: `git add` it or \
                             remove it; only build output in a `target` directory and files \
                             git ignores may sit untracked under kits/",
                            self.kit
                        ));
                    }
                }
                let executable = meta.permissions().mode() & 0o111 != 0;
                own_files.push(path.clone());
                self.files.push((child_rel, path, executable));
            } else {
                fail(format!(
                    "kits/{}/{child_rel}: not a regular file or directory",
                    self.kit
                ));
            }
        }
        if skipped_any {
            self.watch.extend(own_files);
            self.watch.extend(clean_dirs);
        } else if rel.is_empty() {
            self.watch.push(dir.to_path_buf());
        }
        skipped_any
    }
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let kits_link = manifest.join("../../kits");
    match std::fs::symlink_metadata(&kits_link) {
        Err(e) => fail(format!("{}: {e}", kits_link.display())),
        Ok(m) if m.file_type().is_symlink() => {
            fail(format!("{} is a symlink", kits_link.display()))
        }
        Ok(m) if !m.is_dir() => fail(format!("{} is not a directory", kits_link.display())),
        Ok(_) => {}
    }
    let kits_dir = std::fs::canonicalize(&kits_link)
        .unwrap_or_else(|e| fail(format!("{}: {e}", kits_link.display())));
    let tracked = tracked(&manifest.join("../.."));
    for var in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        println!("cargo:rerun-if-env-changed={var}");
    }

    let mut names = Vec::new();
    for entry in std::fs::read_dir(&kits_dir)
        .unwrap_or_else(|e| fail(format!("{}: {e}", kits_dir.display())))
    {
        let entry = entry.unwrap_or_else(|e| fail(format!("{}: {e}", kits_dir.display())));
        let kind = entry
            .file_type()
            .unwrap_or_else(|e| fail(format!("{}: {e}", entry.path().display())));
        let name = entry
            .file_name()
            .into_string()
            .unwrap_or_else(|n| fail(format!("kits/{n:?}: not UTF-8")));
        if kind.is_symlink() {
            fail(format!(
                "kits/{name} is a symlink: a kit is embedded as plain files"
            ));
        }
        if !kind.is_dir() {
            continue; // e.g. .DS_Store; only directories are kits
        }
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            fail(format!(
                "kits/{name}: a kit name is lowercase a-z, 0-9 and -"
            ));
        }
        names.push(name);
    }
    names.sort();
    for kit in KITS {
        if !names.iter().any(|n| n == kit) {
            fail(format!("kits/{kit} is missing"));
        }
    }
    if let Some(extra) = names.iter().find(|n| !KITS.contains(&n.as_str())) {
        fail(format!(
            "kits/{extra} is not in KITS in crates/cb/build.rs: add it there and to challenge::KITS"
        ));
    }

    let mut out = String::from("// @generated by crates/cb/build.rs. Do not edit.\n\n");
    let mut arms = String::new();
    for (i, kit) in names.iter().enumerate() {
        let dir = kits_dir.join(kit);
        let mut walk = Walk {
            kit,
            ignore: read_gitignore(&dir, kit),
            tracked: tracked.as_ref(),
            files: Vec::new(),
            watch: Vec::new(),
        };
        walk.dir(&dir, "");
        if walk.files.is_empty() {
            fail(format!("kits/{kit} has no files to embed"));
        }
        walk.files.sort_by(|a, b| a.0.cmp(&b.0));
        for p in &walk.watch {
            println!("cargo:rerun-if-changed={}", p.display());
        }
        writeln!(out, "static KIT_{i}: [KitFile; {}] = [", walk.files.len()).unwrap();
        for (rel, abs, executable) in &walk.files {
            let abs = abs
                .to_str()
                .unwrap_or_else(|| fail(format!("{}: path not UTF-8", abs.display())));
            writeln!(
                out,
                "    KitFile {{ path: {rel:?}, bytes: include_bytes!({abs:?}), executable: {executable} }},"
            )
            .unwrap();
        }
        out.push_str("];\n\n");
        writeln!(arms, "        {kit:?} => &KIT_{i},").unwrap();
    }
    writeln!(
        out,
        "/// The kits compiled into this binary, sorted.\n#[cfg(test)]\npub(crate) const EMBEDDED_KITS: [&str; {}] = {names:?};\n",
        names.len()
    )
    .unwrap();
    write!(
        out,
        "fn embedded_kit(kit: &str) -> &'static [KitFile] {{\n    match kit {{\n{arms}        _ => &[],\n    }}\n}}\n"
    )
    .unwrap();
    // kits/ itself is not watched: Cargo scans a directory recursively, which would
    // include every kit's build output. A new kit needs an edit to KITS above, which
    // reruns this script. A directory that holds skipped build output is not watched
    // either, only its files: a new file there (next to a `target`) does not rerun this
    // script, and tests/kits.rs, which compares a scaffold with the files on disk, catches
    // the stale embed. Git's index is not watched (every `git status` may rewrite it):
    // untracking a file that is still on disk (`git rm --cached`) takes effect at the next
    // change under kits/. A release checks out a clean tree, and release.yml refuses any
    // untracked or ignored file under kits/ before building.
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out_dir.join("kits.rs"), out)
        .unwrap_or_else(|e| fail(format!("writing kits.rs: {e}")));
}
