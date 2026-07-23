//! Non-Steam ("shortcut") games live in a separate, per-user, binary-VDF file
//! (`shortcuts.vdf`) rather than an appmanifest — a different format from
//! everything else this app reads. These tests cover both the low-level
//! `steam::shortcuts` read/write path and the full `AppState` flow (select a
//! shortcut, edit a flag, save) end to end, without needing a real window.

mod support;

use steam_gamescope_tool::app::AppState;
use steam_gamescope_tool::gamescope::OptionValue;
use steam_gamescope_tool::steam::{self, GameSource};
use support::fixture::FixtureSteamInstall;

#[test]
fn shortcuts_are_read_written_and_isolated_from_installed_games() {
    let fixture = FixtureSteamInstall::native()
        .with_user("100")
        .with_game("100", "620", "Portal 2", Some("gamescope -f -- %command%"))
        .with_shortcut(
            "100",
            3053057254,
            "My Homebrew Game",
            Some("gamescope -h 2160 -H 1080 -- %command%"),
        )
        .with_shortcut("100", 1234567890, "Another Non-Steam Game", Some("SteamDeck=0 %command%"))
        .build();
    let root = fixture.root_path();

    // steam::shortcuts sees both non-Steam entries, identified by position
    // ("shortcut:0", "shortcut:1" — see steam::shortcuts on why not by the
    // written `appid` field) rather than any Steam-computed ID...
    let shortcuts = steam::shortcuts::list_shortcuts(root, "100").unwrap();
    assert_eq!(shortcuts.len(), 2);
    assert!(shortcuts.iter().any(|s| s.id == "shortcut:0" && s.name == "My Homebrew Game"));

    assert_eq!(
        steam::shortcuts::get_launch_options(root, "100", "shortcut:0").unwrap().as_deref(),
        Some("gamescope -h 2160 -H 1080 -- %command%")
    );

    // ...and steam::appmanifest (installed games only) sees neither.
    let installed = steam::appmanifest::scan_library_folder(&root.join("steamapps")).unwrap();
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].name, "Portal 2");

    // Editing one shortcut doesn't touch the other shortcut or the
    // installed game's completely separate localconfig.vdf.
    let localconfig_path = steam::localconfig::localconfig_path(root, "100");
    let localconfig_before = std::fs::read_to_string(&localconfig_path).unwrap();

    steam::shortcuts::set_launch_options(
        root,
        "100",
        "shortcut:0",
        "gamescope -h 2160 -H 1080 --hdr-enabled -- %command%",
    )
    .unwrap();

    assert_eq!(
        steam::shortcuts::get_launch_options(root, "100", "shortcut:0").unwrap().as_deref(),
        Some("gamescope -h 2160 -H 1080 --hdr-enabled -- %command%")
    );
    assert_eq!(
        steam::shortcuts::get_launch_options(root, "100", "shortcut:1").unwrap().as_deref(),
        Some("SteamDeck=0 %command%")
    );

    let localconfig_after = std::fs::read_to_string(&localconfig_path).unwrap();
    assert_eq!(localconfig_before, localconfig_after, "editing a shortcut must not touch localconfig.vdf");
}

/// Regression test for the actual reported bug: a manually-added, non-Steam
/// game whose `shortcuts.vdf` entry has no `appid` field at all (older Steam
/// client, or added by something other than Steam's own UI) must still show
/// up and be editable through the full `AppState` flow — not just at the
/// low-level codec layer (see the `vdf::tests::binary_shortcut_without_appid_field_is_still_found`
/// unit test for that half of the coverage).
#[test]
fn shortcut_without_appid_field_appears_in_app_state_game_list() {
    let fixture = FixtureSteamInstall::native()
        .with_user("100")
        .with_shortcut_no_appid("100", "My Homebrew Game", Some("gamescope -h 2160 -H 1080 -- %command%"))
        .build();

    let state = AppState::new(Some(fixture.root_path()));
    assert!(state.startup_error.is_none(), "unexpected startup error: {:?}", state.startup_error);
    assert!(state.shortcuts_warning.is_none(), "unexpected shortcuts warning: {:?}", state.shortcuts_warning);

    let found = state
        .games
        .iter()
        .find(|g| g.name == "My Homebrew Game")
        .expect("shortcut with no appid field should still appear in the game list");
    assert_eq!(found.source, GameSource::Shortcut);
    assert_eq!(found.appid, "shortcut:0");
}

#[test]
fn app_state_merges_installed_games_and_shortcuts_end_to_end() {
    let fixture = FixtureSteamInstall::native()
        .with_user("100")
        .with_game("100", "620", "Portal 2", Some("gamescope -f -- %command%"))
        .with_shortcut(
            "100",
            3053057254,
            "My Homebrew Game",
            Some("gamescope -h 2160 -H 1080 -- %command%"),
        )
        .build();

    let mut state = AppState::new(Some(fixture.root_path()));
    assert!(state.startup_error.is_none(), "unexpected startup error: {:?}", state.startup_error);

    assert_eq!(
        state.games.iter().find(|g| g.name == "Portal 2").map(|g| g.source),
        Some(GameSource::Installed)
    );

    let shortcut_appid = state
        .games
        .iter()
        .find(|g| g.name == "My Homebrew Game")
        .expect("shortcut should appear in the merged game list")
        .appid
        .clone();
    assert_eq!(
        state.games.iter().find(|g| g.appid == shortcut_appid).map(|g| g.source),
        Some(GameSource::Shortcut)
    );

    // Simulates: click the shortcut in the game list, tweak a flag, hit Save.
    state.ensure_editor_loaded(&shortcut_appid);
    state.selected_appid = Some(shortcut_appid.clone());

    {
        let editor = state.editors.get_mut(&shortcut_appid).expect("editor should have loaded");
        let invocation = editor
            .parsed
            .gamescope
            .as_mut()
            .expect("gamescope should already be parsed as enabled");
        // `-h 2160` -> nested-height, `-H 1080` -> output-height (README §5).
        assert_eq!(invocation.values.get("nested-height"), Some(&OptionValue::Int(2160)));
        assert_eq!(invocation.values.get("output-height"), Some(&OptionValue::Int(1080)));
        invocation.values.insert("hdr-enabled".to_string(), OptionValue::Bool(true));
    }

    state.save_selected();

    let saved = steam::shortcuts::get_launch_options(fixture.root_path(), "100", &shortcut_appid)
        .unwrap()
        .expect("LaunchOptions should still be present after save");
    assert!(saved.contains("--hdr-enabled"), "saved value was: {saved}");
    assert!(saved.contains("%command%"), "saved value was: {saved}");

    // The installed game's launch options were never touched by any of this.
    assert_eq!(
        steam::localconfig::get_launch_options(fixture.root_path(), "100", "620").unwrap().as_deref(),
        Some("gamescope -f -- %command%")
    );
}

/// With more than one Steam account, `AppState` must not guess which one to
/// use — `active_user` stays unset (the UI shows a picker) until
/// `select_user` is called, and switching accounts swaps in that account's
/// shortcuts rather than mixing accounts' data together.
#[test]
fn multiple_accounts_require_explicit_selection_and_swap_shortcuts() {
    let fixture = FixtureSteamInstall::native()
        .with_user("100")
        .with_user("200")
        .with_shortcut("100", 111, "Account 100's Game", Some("gamescope -f -- %command%"))
        .with_shortcut("200", 222, "Account 200's Game", Some("SteamDeck=0 %command%"))
        .build();

    let mut state = AppState::new(Some(fixture.root_path()));
    assert!(state.startup_error.is_none(), "unexpected startup error: {:?}", state.startup_error);
    assert!(state.active_user.is_none(), "should not guess an account when there's more than one");
    assert_eq!(state.users.len(), 2);
    assert!(!state.games.iter().any(|g| g.source == GameSource::Shortcut), "no account chosen yet");

    let user_200 = state.users.iter().find(|u| u.steam_id3 == "200").unwrap().clone();
    state.select_user(user_200);

    assert_eq!(state.active_user.as_ref().map(|u| u.steam_id3.as_str()), Some("200"));
    assert!(state.games.iter().any(|g| g.name == "Account 200's Game"));
    assert!(
        !state.games.iter().any(|g| g.name == "Account 100's Game"),
        "shouldn't show a different account's shortcuts"
    );
}
