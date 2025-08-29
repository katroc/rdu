use anyhow::{bail, Context, Result};
use std::fs;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Deletion mode
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteMode {
    Soft, // move to system trash
    // Hard, // permanent delete (to be implemented later)
}

/// Safety checks and guardrails before deletion
pub struct DeleteGuard {
    root_dev: Option<u64>,
}

impl DeleteGuard {
    pub fn new(one_file_system: bool, root: &Path) -> Self {
        let root_dev = if one_file_system {
            fs::metadata(root).ok().map(|m| m.dev())
        } else { None };
        Self { root_dev }
    }

    pub fn validate(&self, target: &Path) -> Result<()> {
        let p = target.canonicalize().unwrap_or_else(|_| target.to_path_buf());
        // deny destructive top-level paths
        if is_critical_path(&p) {
            bail!("Refusing to delete critical path: {}", p.display());
        }
        // never follow symlinks: only delete the link itself
        if fs::symlink_metadata(&p).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
            // allowed: deleting the symlink itself
        }
        // one-filesystem guard
        if let Some(root_dev) = self.root_dev {
            if let Ok(meta) = fs::metadata(&p) {
                if meta.dev() != root_dev {
                    bail!("Refusing to delete across filesystem boundary: {}", p.display());
                }
            }
        }
        Ok(())
    }
}

fn is_critical_path(p: &Path) -> bool {
    // Protect ultra-critical paths and mount/system dirs
    const DENY: &[&str] = &["/", "/boot", "/proc", "/sys", "/dev", "/run", "/var/run"];
    if DENY.iter().any(|d| p == Path::new(d)) { return true; }

    // Protect user's home root exactly
    if let Some(home) = dirs::home_dir() {
        if p == home { return true; }
    }

    false
}

pub fn delete_path(path: &Path, mode: DeleteMode) -> Result<()> {
    match mode {
        DeleteMode::Soft => {
            trash::delete(path).with_context(|| format!("Failed to move to Trash: {}", path.display()))?
        }
    }
    Ok(())
}

pub fn log_action(path: &Path, mode: DeleteMode, bytes: u64, ok: bool, msg: &str) {
    if let Some(mut log_path) = dirs::cache_dir() {
        log_path.push("rdu");
        let _ = fs::create_dir_all(&log_path);
        log_path.push("delete.log");
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log_path) {
            let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = writeln!(f, "{}\t{:?}\t{}\t{}\t{}\t{}",
                ts, mode, path.display(), bytes, if ok {"OK"} else {"ERR"}, msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_blocks_home_root() {
        let home = dirs::home_dir().unwrap();
        let guard = DeleteGuard::new(true, &home);
        let res = guard.validate(&home);
        assert!(res.is_err());
    }
}
