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
    match std::fs::symlink_metadata(out) {
        Ok(m) if m.is_dir() => {
            let empty = std::fs::read_dir(out)
                .map_err(|e| format!("{}: {e}", out.display()))?
                .next()
                .is_none();
            if !empty {
                return Err(format!("{} is not empty", out.display()));
            }
            // copy_tree creates the directory itself.
            std::fs::remove_dir(out).map_err(|e| format!("{}: {e}", out.display()))?;
        }
        Ok(_) => return Err(format!("{} exists and is not a directory", out.display())),
        Err(_) => {}
    }
    let r = pipeline::resolve_from(root, slug, from)?;
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Err(e) = std::fs::create_dir_all(parent) {
            if r.scratch {
                let _ = std::fs::remove_dir_all(&r.tree);
            }
            return Err(format!("{}: {e}", parent.display()));
        }
    }
    let copied = patch::copy_tree(&r.tree, out, "");
    if r.scratch {
        let _ = std::fs::remove_dir_all(&r.tree);
    }
    copied?;
    Ok(json!({"slug": slug, "id": r.id, "patch_sha": r.patch_sha}))
}
