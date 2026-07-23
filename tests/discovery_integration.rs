//! End-to-end discovery: build a fixture, drive the real
//! `steam::locate` -> `steam::users` -> `steam::library` -> `steam::appmanifest`
//! chain exactly as `app.rs` does at startup (README §8.3).
//!
//! Tests pass the fixture root via `find_steam_installs`'s `cli_override`
//! parameter rather than the `STEAM_GAMESCOPE_TOOL_ROOT` env var, since env
//! vars are process-global and Rust runs tests in the same binary in
//! parallel by default — passing the override as a plain argument avoids any
//! cross-test race on that global state.

mod support;

use steam_gamescope_tool::steam;
use support::fixture::FixtureSteamInstall;

#[test]
fn discovers_users_libraries_and_games() {
    let fixture = FixtureSteamInstall::native()
        .with_user("100")
        .with_user("200")
        .with_game("100", "620", "Portal 2", Some("gamescope -f -- %command%"))
        .with_game("100", "730", "CS2", Some("SteamDeck=0 %command%"))
        .with_game("100", "570", "Dota 2", None)
        .with_library_folder("extra_lib")
        .with_game("100", "440", "Team Fortress 2", None)
        .build();

    let installs =
        steam::locate::find_steam_installs(Some(fixture.root_path())).expect("locate should succeed");
    assert_eq!(installs.len(), 1);
    assert_eq!(installs[0].kind, steam::InstallKind::Override);

    let install = &installs[0];

    let users = steam::users::list_users(&install.root).expect("users should parse");
    assert_eq!(users.len(), 2);
    assert!(users.iter().any(|u| u.steam_id3 == "100" && u.most_recent));
    assert!(users.iter().any(|u| u.steam_id3 == "200" && !u.most_recent));

    let folders = steam::library::list_library_folders(&install.root).expect("libraries should parse");
    // Default `steamapps` plus the one extra library folder.
    assert_eq!(folders.len(), 2);

    let mut games = Vec::new();
    for folder in &folders {
        games.extend(steam::appmanifest::scan_library_folder(folder).expect("manifests should parse"));
    }
    games.sort_by(|a, b| a.appid.cmp(&b.appid));

    let appids: Vec<&str> = games.iter().map(|g| g.appid.as_str()).collect();
    assert_eq!(appids, vec!["440", "570", "620", "730"]);

    let portal2 = games.iter().find(|g| g.appid == "620").unwrap();
    assert_eq!(portal2.name, "Portal 2");
}

/// Regression test using the exact numbers from a real-world report:
/// `loginusers.vdf` keyed by SteamID64 `76561198011458660`, `userdata/`
/// folder named `51192932` (the 32-bit account ID). Using the SteamID64
/// directly as the account ID silently pointed every per-user file
/// (`localconfig.vdf`, `shortcuts.vdf`) at a `userdata/76561198011458660/`
/// directory that never existed — which fails silently ("not found" -> "no
/// data"), so the only visible symptom was a specific game's data missing,
/// not an error.
#[test]
fn resolves_the_real_world_reported_steam_id64_to_account_id_pair() {
    let fixture = FixtureSteamInstall::native()
        .with_user("51192932")
        .with_shortcut(
            "51192932",
            2357688734,
            "Grand Theft Auto San Andreas",
            Some("gamescope -h 2160 -H 1080 -- %command%"),
        )
        .build();

    let install = steam::locate::find_steam_installs(Some(fixture.root_path())).unwrap().remove(0);

    let users = steam::users::list_users(&install.root).unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].steam_id3, "51192932");

    let shortcuts = steam::shortcuts::list_shortcuts(&install.root, &users[0].steam_id3).unwrap();
    assert_eq!(shortcuts.len(), 1);
    assert_eq!(shortcuts[0].name, "Grand Theft Auto San Andreas");
}

#[test]
fn orphaned_config_entries_do_not_appear_in_the_game_list() {
    let fixture = FixtureSteamInstall::native()
        .with_user("100")
        .with_game("100", "620", "Portal 2", Some("gamescope -f -- %command%"))
        .with_orphan_app_in_config("100", "999999", Some("SteamDeck=0 %command%"))
        .build();

    let install = steam::locate::find_steam_installs(Some(fixture.root_path()))
        .unwrap()
        .remove(0);

    let games = steam::appmanifest::scan_library_folder(&install.root.join("steamapps")).unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].appid, "620");

    // But its LaunchOptions is still readable/preserved in localconfig.vdf.
    let value = steam::localconfig::get_launch_options(&install.root, "100", "999999").unwrap();
    assert_eq!(value.as_deref(), Some("SteamDeck=0 %command%"));
}
