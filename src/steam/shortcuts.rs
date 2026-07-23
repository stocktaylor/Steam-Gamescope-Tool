use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::backup;
use super::vdf::{self, VdfNode};

/// Prefix for the synthetic identifier used to represent a shortcut
/// throughout the rest of the app (`GameEntry::appid`, `editors` map key).
///
/// This is deliberately *not* the shortcut's own `appid` field: that field
/// was only added to `shortcuts.vdf` by a specific Steam client version, so
/// older files — or ones written by something other than Steam's own "Add a
/// Non-Steam Game" UI — may not have it at all. A shortcut without one was
/// previously invisible to this app entirely. The positional index key
/// (`"0"`, `"1"`, ... under `shortcuts`) is part of the binary format itself
/// and always present, so identifying shortcuts by it works regardless of
/// whether `appid` exists.
const ID_PREFIX: &str = "shortcut:";

#[derive(Debug, Clone)]
pub struct ShortcutEntry {
    /// `"shortcut:<index>"` — see `ID_PREFIX`.
    pub id: String,
    pub name: String,
    pub launch_options: Option<String>,
}

pub fn shortcuts_path(steam_root: &Path, steam_id3: &str) -> PathBuf {
    steam_root.join(format!("userdata/{steam_id3}/config/shortcuts.vdf"))
}

/// List non-Steam ("shortcut") games for one user. Most users have none, in
/// which case (no file at all) this returns an empty list rather than an error.
pub fn list_shortcuts(steam_root: &Path, steam_id3: &str) -> Result<Vec<ShortcutEntry>> {
    let path = shortcuts_path(steam_root, steam_id3);
    if !path.is_file() {
        return Ok(Vec::new());
    }

    let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let tree = vdf::parse_binary(&bytes).with_context(|| format!("parsing {}", path.display()))?;

    let Some(VdfNode::Object(entries)) = tree.get(&["shortcuts"]) else {
        return Ok(Vec::new());
    };

    let mut shortcuts = Vec::new();
    for (index_key, node) in entries {
        let name = node.get_str(&["AppName"]).unwrap_or_default().to_string();
        let launch_options = node.get_str(&["LaunchOptions"]).map(str::to_string);
        shortcuts.push(ShortcutEntry { id: format!("{ID_PREFIX}{index_key}"), name, launch_options });
    }

    Ok(shortcuts)
}

/// Read the current `LaunchOptions` for one shortcut, if any. `id` is the
/// `"shortcut:<index>"` string produced by `list_shortcuts`.
pub fn get_launch_options(steam_root: &Path, steam_id3: &str, id: &str) -> Result<Option<String>> {
    let Some(index_key) = id.strip_prefix(ID_PREFIX) else {
        return Ok(None);
    };
    let path = shortcuts_path(steam_root, steam_id3);
    let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let tree = vdf::parse_binary(&bytes).with_context(|| format!("parsing {}", path.display()))?;

    Ok(tree.get_str(&["shortcuts", index_key, "LaunchOptions"]).map(str::to_string))
}

/// Write a new `LaunchOptions` value for one shortcut, touching only that
/// value (same backup + atomic-write + byte-exact-elsewhere guarantee as
/// `localconfig::set_launch_options`). `id` is the `"shortcut:<index>"`
/// string produced by `list_shortcuts`.
pub fn set_launch_options(steam_root: &Path, steam_id3: &str, id: &str, new_value: &str) -> Result<()> {
    let index_key = id
        .strip_prefix(ID_PREFIX)
        .with_context(|| format!("'{id}' is not a shortcut identifier"))?;
    let path = shortcuts_path(steam_root, steam_id3);
    let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;

    let updated = vdf::set_shortcut_launch_options(&bytes, index_key, new_value)
        .with_context(|| format!("setting LaunchOptions for shortcut {id}"))?;

    backup::backup_and_atomic_write(&path, &bytes, &updated)
}
