//! `cb new --kit <kit>` through the binary, run outside the source tree: the scaffold is
//! the kit as it is on disk at build time (minus build output), `@SLUG@` substituted.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// What `build.rs` embeds from a clean tree: every file of `kits/<kit>/` except directories
/// named `target`, `judge/bin`, `.DS_Store` files and the paths in the kit's `.gitignore`.
/// These skip rules must stay those of `build.rs`'s non-git walk. In a git checkout,
/// `build.rs` embeds only tracked files, skips what git ignores and refuses to build while
/// any other untracked file (outside a `target` directory) is under `kits/`, so on a tree
/// with nothing ignored under `kits/` but build output the two agree. This comparison with the disk is also what catches a file added next to build
/// output after the last build, which does not rerun `build.rs`.
fn kit_on_disk(kit: &str) -> (PathBuf, Vec<String>) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../kits")
        .join(kit);
    let ignored: Vec<String> = std::fs::read_to_string(dir.join(".gitignore"))
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| l.trim().trim_matches('/').to_string())
        .collect();
    fn go(base: &Path, dir: &Path, ignored: &[String], out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(base).unwrap().to_str().unwrap().to_string();
            let name = p.file_name().unwrap().to_str().unwrap();
            if ignored.contains(&rel) {
                continue;
            }
            if p.is_dir() {
                if name != "target" && rel != "judge/bin" {
                    go(base, &p, ignored, out);
                }
            } else if name != ".DS_Store" {
                out.push(rel);
            }
        }
    }
    let mut files = Vec::new();
    go(&dir, &dir, &ignored, &mut files);
    files.sort();
    (dir, files)
}

fn files_under(dir: &Path) -> Vec<String> {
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

fn scaffold(tag: &str, slug: &str, family: &str, kit: &str) -> PathBuf {
    let tmp = std::env::temp_dir().join(format!("cb-kits-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    // Run from an empty directory: nothing of the source tree is reachable by relative path.
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cb"))
        .args([
            "new",
            slug,
            "--family",
            family,
            "--kit",
            kit,
            "--root",
            "challenges",
        ])
        .current_dir(&tmp)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    tmp.join("challenges").join(slug)
}

/// Every kit file landed byte-identical (but for `@SLUG@`), with its executable bit.
fn assert_kit_landed(kit: &str, slug: &str, dir: &Path) -> Vec<String> {
    let (src, files) = kit_on_disk(kit);
    assert!(!files.is_empty());
    for rel in &files {
        let want = std::fs::read(src.join(rel)).unwrap();
        let want = match String::from_utf8(want) {
            Ok(t) => t.replace("@SLUG@", slug).into_bytes(),
            Err(e) => e.into_bytes(),
        };
        assert!(
            std::fs::read(dir.join(rel)).unwrap() == want,
            "{kit}: {rel}"
        );
        let exec = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o111 != 0;
        assert_eq!(exec(&dir.join(rel)), exec(&src.join(rel)), "{kit}: {rel}");
    }
    files
}

#[test]
fn uplc_scaffold_is_the_kit_on_disk() {
    let dir = scaffold("uplc", "emb-uplc", "resource", "uplc");
    let mut want = assert_kit_landed("uplc", "emb-uplc", &dir);
    want.push("KIT_VERSION".into());
    want.sort();
    assert_eq!(files_under(&dir), want);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap());
}

/// The rust kit scaffolds as before this kit was embedded: the kit's files, the four
/// generated ones, and now KIT_VERSION.
#[test]
fn rust_scaffold_is_the_kit_on_disk_plus_the_generic_files() {
    let dir = scaffold("rust", "emb-rust", "perf", "rust");
    let mut want = assert_kit_landed("rust", "emb-rust", &dir);
    for generic in [
        "challenge.toml",
        "THREAT_MODEL.md",
        "SUBMITTING.md",
        "context.toml",
        "KIT_VERSION",
    ] {
        assert!(
            !want.iter().any(|f| f == generic),
            "kits/rust ships {generic}"
        );
        want.push(generic.into());
    }
    want.sort();
    assert_eq!(files_under(&dir), want);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap());
}

/// No kit file names a path on the machine it was written on: a scaffold is
/// published with the challenge.
#[test]
fn no_kit_file_names_a_local_home_directory() {
    for kit in ["rust", "uplc"] {
        let (src, files) = kit_on_disk(kit);
        for rel in &files {
            let text = String::from_utf8_lossy(&std::fs::read(src.join(rel)).unwrap()).into_owned();
            for home in ["/Users/", "/home/"] {
                assert!(!text.contains(home), "kits/{kit}/{rel} names {home}");
            }
        }
    }
}
