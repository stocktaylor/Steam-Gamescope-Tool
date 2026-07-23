use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use super::vdf::{self, VdfNode};

/// Base of the "Individual" account universe in Steam's 64-bit ID scheme.
/// `SteamID64 - STEAM_ID64_ACCOUNT_BASE == the 32-bit account ID` used to
/// name `userdata/<id>/` folders — a *different* number from the SteamID64
/// itself. `config/loginusers.vdf` is keyed by SteamID64, not by this
/// account ID, so every consumer of it needs this conversion.
const STEAM_ID64_ACCOUNT_BASE: u64 = 76561197960265728;

#[derive(Debug, Clone)]
pub struct SteamUser {
    /// The 32-bit account ID — matches the `userdata/<id>/` folder name.
    /// **Not** the same number as the SteamID64 shown in Steam's UI/URLs.
    pub steam_id3: String,
    pub account_name: String,
    pub most_recent: bool,
}

/// Parse `config/loginusers.vdf` to find the Steam user(s) on this install (README §3).
pub fn list_users(steam_root: &Path) -> Result<Vec<SteamUser>> {
    let path = steam_root.join("config/loginusers.vdf");
    let contents = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let tree = vdf::parse(&contents).with_context(|| format!("parsing {}", path.display()))?;

    let Some(VdfNode::Object(users)) = tree.get(&["users"]) else {
        return Ok(Vec::new());
    };

    Ok(users
        .iter()
        .filter_map(|(steam_id64_str, node)| {
            let steam_id3 = steam_id64_to_account_id(steam_id64_str)?;
            Some(SteamUser {
                steam_id3,
                account_name: node.get_str(&["AccountName"]).unwrap_or_default().to_string(),
                most_recent: node.get_str(&["MostRecent"]) == Some("1"),
            })
        })
        .collect())
}

/// Convert a `loginusers.vdf` key (a SteamID64, e.g. `76561198011458660`)
/// into the 32-bit account ID used for `userdata/<id>/` folder names (e.g.
/// `51192932`). Returns `None` for anything that doesn't parse as a u64 at
/// or above the account base, rather than guessing.
fn steam_id64_to_account_id(steam_id64_str: &str) -> Option<String> {
    let steam_id64: u64 = steam_id64_str.parse().ok()?;
    let account_id = steam_id64.checked_sub(STEAM_ID64_ACCOUNT_BASE)?;
    Some(account_id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The exact pair reported against a real Steam install: `loginusers.vdf`
    /// keyed `76561198011458660`, `userdata/51192932/` on disk. Using the raw
    /// SteamID64 as if it were the account ID silently pointed every per-user
    /// read (localconfig.vdf, shortcuts.vdf) at a directory that doesn't
    /// exist — which fails silently ("not found" -> empty), not with an
    /// error, so nothing about it was visibly broken except the data being
    /// missing.
    #[test]
    fn converts_real_world_steam_id64_to_account_id() {
        assert_eq!(steam_id64_to_account_id("76561198011458660").as_deref(), Some("51192932"));
    }

    #[test]
    fn rejects_non_numeric_or_too_small_ids_instead_of_guessing() {
        assert_eq!(steam_id64_to_account_id("not-a-number"), None);
        assert_eq!(steam_id64_to_account_id("0"), None);
    }
}
