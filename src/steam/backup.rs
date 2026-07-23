use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};

/// Copy `path`'s current on-disk bytes to `<path>.bak-<timestamp>`, then
/// atomically replace its contents (write-to-temp, then rename) so a crash
/// mid-write can't corrupt it (README §3). Shared by `localconfig.rs` and
/// `shortcuts.rs`, which otherwise only differ in how they compute
/// `new_contents`.
pub fn backup_and_atomic_write(path: &Path, original_contents: &[u8], new_contents: &[u8]) -> Result<()> {
    backup(path, original_contents)?;
    atomic_write(path, new_contents)
}

fn backup(path: &Path, original_contents: &[u8]) -> Result<()> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup_path = path.with_extension(format!("vdf.bak-{timestamp}"));
    fs::write(&backup_path, original_contents)
        .with_context(|| format!("writing backup {}", backup_path.display()))?;
    Ok(())
}

fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    let tmp_path = path.with_extension("vdf.tmp");
    fs::write(&tmp_path, contents).with_context(|| format!("writing {}", tmp_path.display()))?;
    fs::rename(&tmp_path, path).with_context(|| format!("renaming into {}", path.display()))?;
    Ok(())
}
