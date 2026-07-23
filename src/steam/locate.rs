use std::env;
use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use directories::BaseDirs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    Native,
    Flatpak,
    /// Explicit override via `STEAM_GAMESCOPE_TOOL_ROOT` / `--steam-root`, or
    /// the manual folder picker in Settings (README §3). The UI shows a
    /// persistent "TEST MODE" banner whenever this is the active install.
    Override,
}

#[derive(Debug, Clone)]
pub struct SteamInstall {
    pub root: PathBuf,
    pub kind: InstallKind,
}

const OVERRIDE_ENV_VAR: &str = "STEAM_GAMESCOPE_TOOL_ROOT";

/// Find candidate Steam installs (README §3). `cli_override` (from a
/// `--steam-root` flag) takes precedence over the env var, which takes
/// precedence over probing the native/Flatpak default locations.
pub fn find_steam_installs(cli_override: Option<&Path>) -> Result<Vec<SteamInstall>> {
    if let Some(root) = cli_override {
        return Ok(vec![SteamInstall {
            root: root.to_path_buf(),
            kind: InstallKind::Override,
        }]);
    }
    if let Ok(env_root) = env::var(OVERRIDE_ENV_VAR) {
        return Ok(vec![SteamInstall {
            root: PathBuf::from(env_root),
            kind: InstallKind::Override,
        }]);
    }

    let Some(base_dirs) = BaseDirs::new() else {
        bail!("could not determine home directory");
    };
    let home = base_dirs.home_dir();

    let mut candidates = Vec::new();

    let native_root = home.join(".local/share/Steam");
    if native_root.join("config/loginusers.vdf").is_file() {
        candidates.push(SteamInstall {
            root: native_root,
            kind: InstallKind::Native,
        });
    }

    let flatpak_root = home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam");
    if flatpak_root.join("config/loginusers.vdf").is_file() {
        candidates.push(SteamInstall {
            root: flatpak_root,
            kind: InstallKind::Flatpak,
        });
    }

    Ok(candidates)
}
