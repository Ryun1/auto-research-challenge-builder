//! `cb export`: write the tree a `--from` names (the record, the baseline or a landed
//! patch) into a fresh directory and describe it in one JSON value. The improve.blue site
//! build reads that line.

use crate::challenge::Spec;
use crate::patch;
use crate::pipeline;
use serde_json::{json, Value};
use std::path::Path;

/// Writes the tree into `out` (absent or empty) and returns `{slug, id, patch_sha}`.
pub fn export(root: &Path, slug: &str, from: &str, out: &Path) -> Result<Value, String> {
    let spec = Spec::load(&root.join(slug))?;
    if spec.patch_mode().is_none() {
        return Err("export: patch-mode challenges only".into());
    }
    let existing_empty = match std::fs::symlink_metadata(out) {
        Ok(m) if m.is_dir() => {
            let empty = std::fs::read_dir(out)
                .map_err(|e| format!("{}: {e}", out.display()))?
                .next()
                .is_none();
            if !empty {
                return Err(format!("{} is not empty", out.display()));
            }
            true
        }
        Ok(_) => return Err(format!("{} exists and is not a directory", out.display())),
        Err(_) => false,
    };
    let r = pipeline::resolve_from(root, slug, from)?;
    let scratch = |r: &pipeline::Resolved| {
        if r.scratch {
            let _ = std::fs::remove_dir_all(&r.tree);
        }
    };
    // Only now touch `out`: every refusal above leaves it as it was.
    let prepared = (|| -> Result<(), String> {
        if existing_empty {
            // copy_tree creates the directory itself.
            std::fs::remove_dir(out).map_err(|e| format!("{}: {e}", out.display()))?;
        } else if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        Ok(())
    })();
    if let Err(e) = prepared {
        scratch(&r);
        return Err(e);
    }
    let copied = patch::copy_tree(&r.tree, out, "");
    scratch(&r);
    if let Err(e) = copied {
        // `out` was absent or empty, so what is there is ours: a retry must find it clean.
        let _ = std::fs::remove_dir_all(out);
        return Err(e);
    }
    Ok(json!({"slug": slug, "id": r.id, "patch_sha": r.patch_sha}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patchgate::tests::patch_repo;

    #[test]
    fn a_resolve_failure_keeps_an_existing_empty_out() {
        let dir = patch_repo();
        let out = dir.join("out");
        std::fs::create_dir(&out).unwrap();
        let e = export(&dir.join("challenges"), "toy", "record", &out).unwrap_err();
        assert!(e.contains("no record yet"), "{e}");
        assert!(out.is_dir());
    }

    #[test]
    fn a_copy_failure_leaves_no_out() {
        let dir = patch_repo();
        let base = dir.join("challenges/toy/baseline");
        let fifo = std::ffi::CString::new(base.join("pipe").to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) }, 0);
        let out = dir.join("out");
        let e = export(&dir.join("challenges"), "toy", "baseline", &out).unwrap_err();
        assert!(e.contains("special file"), "{e}");
        assert!(!out.exists());
        std::fs::remove_file(base.join("pipe")).unwrap();
        export(&dir.join("challenges"), "toy", "baseline", &out).unwrap();
    }
}
