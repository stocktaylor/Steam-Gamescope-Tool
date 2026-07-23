use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::{backup, vdf};

pub fn localconfig_path(steam_root: &Path, steam_id3: &str) -> PathBuf {
    steam_root.join(format!("userdata/{steam_id3}/config/localconfig.vdf"))
}

fn launch_options_path(appid: &str) -> [String; 7] {
    [
        "UserLocalConfigStore".to_string(),
        "Software".to_string(),
        "Valve".to_string(),
        "Steam".to_string(),
        "apps".to_string(),
        appid.to_string(),
        "LaunchOptions".to_string(),
    ]
}

/// Read the current `LaunchOptions` for one appid, if any (README §3).
pub fn get_launch_options(steam_root: &Path, steam_id3: &str, appid: &str) -> Result<Option<String>> {
    let path = localconfig_path(steam_root, steam_id3);
    let contents = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let tree = vdf::parse(&contents).with_context(|| format!("parsing {}", path.display()))?;

    let segments = launch_options_path(appid);
    let segment_refs: Vec<&str> = segments.iter().map(String::as_str).collect();
    Ok(tree.get_str(&segment_refs).map(|s| s.to_string()))
}

/// Write a new `LaunchOptions` value for one appid, touching only that value
/// (README §3: backup + atomic write, nothing else in the file changes).
pub fn set_launch_options(steam_root: &Path, steam_id3: &str, appid: &str, new_value: &str) -> Result<()> {
    let path = localconfig_path(steam_root, steam_id3);
    let contents = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;

    let segments = launch_options_path(appid);
    let segment_refs: Vec<&str> = segments.iter().map(String::as_str).collect();
    let updated = vdf::set_value_surgical(&contents, &segment_refs, new_value)
        .with_context(|| format!("setting LaunchOptions for appid {appid}"))?;

    backup::backup_and_atomic_write(&path, contents.as_bytes(), updated.as_bytes())
}
