/// Well-known non-game helper apps — compatibility tools and redistributable
/// runtimes — that Steam installs as ordinary `appmanifest_*.acf` entries
/// even though gamescope launch options are meaningless for them.
///
/// There's no reliable *structural* signal for "game vs. tool" in
/// `appmanifest_*.acf` itself — that app-type metadata lives in Steam's
/// binary `appinfo.vdf` cache, which isn't parsed here (a more robust fix
/// would read it, but that's a different, binary VDF format — left as a
/// roadmap item). This is a heuristic: a few known appids, plus name
/// patterns for tool families that get a new appid every release (mainly
/// Proton) so it doesn't go stale as fast as an appid list alone would.
const KNOWN_NON_GAME_APPIDS: &[&str] = &[
    "228980",  // Steamworks Common Redistributables
    "250820",  // SteamVR
    "1070560", // Steam Linux Runtime 1.0 (scout)
    "1391110", // Steam Linux Runtime - Soldier
    "1628350", // Steam Linux Runtime - Sniper
];

const NON_GAME_EXACT_NAMES: &[&str] = &["Steamworks Common Redistributables", "SteamVR"];

/// Trailing space is deliberate: it matches "Proton 9.0", "Proton
/// Experimental", "Proton Hotfix", etc., without matching an unrelated game
/// whose name merely starts with "Proton" as one word (e.g. "Protontricks").
const NON_GAME_NAME_PREFIXES: &[&str] = &["Proton ", "Steam Linux Runtime"];

pub fn is_likely_non_game(appid: &str, name: &str) -> bool {
    if KNOWN_NON_GAME_APPIDS.contains(&appid) {
        return true;
    }
    if NON_GAME_EXACT_NAMES.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    NON_GAME_NAME_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(&prefix.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_known_tools_by_name() {
        assert!(is_likely_non_game("2805730", "Proton 9.0 (Beta)"));
        assert!(is_likely_non_game("1493710", "Proton Experimental"));
        assert!(is_likely_non_game("1628350", "Steam Linux Runtime - Sniper"));
    }

    #[test]
    fn filters_known_tools_by_appid() {
        assert!(is_likely_non_game("228980", "some renamed redistributable"));
        assert!(is_likely_non_game("250820", "some renamed vr thing"));
    }

    #[test]
    fn keeps_real_games() {
        assert!(!is_likely_non_game("620", "Portal 2"));
        assert!(!is_likely_non_game("730", "Counter-Strike 2"));
        // Prefix match requires a trailing space so a game merely starting
        // with the same word isn't false-positived.
        assert!(!is_likely_non_game("12345", "Protontricks"));
    }
}
