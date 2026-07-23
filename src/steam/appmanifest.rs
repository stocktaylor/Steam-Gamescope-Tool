use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use super::vdf::{self, VdfNode};

/// Where a `GameEntry` came from — determines which module's
/// get/set-`LaunchOptions` to call (README: non-Steam shortcuts roadmap item).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameSource {
    /// From an `appmanifest_*.acf` in a Steam library folder.
    Installed,
    /// From a `shortcuts.vdf` entry (a manually-added, non-Steam game).
    Shortcut,
}

#[derive(Debug, Clone)]
pub struct GameEntry {
    pub appid: String,
    pub name: String,
    pub installdir: String,
    pub source: GameSource,
}

/// Scan one `steamapps` folder for `appmanifest_*.acf` files (README §3).
/// Unparseable/corrupt manifests are skipped rather than failing the whole scan.
pub fn scan_library_folder(steamapps_dir: &Path) -> Result<Vec<GameEntry>> {
    let mut games = Vec::new();

    if !steamapps_dir.is_dir() {
        return Ok(games);
    }

    for entry in fs::read_dir(steamapps_dir).with_context(|| format!("reading {}", steamapps_dir.display()))? {
        let entry = entry?;
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if !file_name.starts_with("appmanifest_") || !file_name.ends_with(".acf") {
            continue;
        }

        let Ok(contents) = fs::read_to_string(entry.path()) else {
            continue;
        };
        let Ok(tree) = vdf::parse(&contents) else {
            continue;
        };
        let Some(VdfNode::Object(_)) = tree.get(&["AppState"]) else {
            continue;
        };

        let appid = tree.get_str(&["AppState", "appid"]).unwrap_or_default().to_string();
        let name = tree.get_str(&["AppState", "name"]).unwrap_or_default().to_string();
        let installdir = tree.get_str(&["AppState", "installdir"]).unwrap_or_default().to_string();

        if !appid.is_empty() {
            games.push(GameEntry { appid, name, installdir, source: GameSource::Installed });
        }
    }

    games.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(games)
}
