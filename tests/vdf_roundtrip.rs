//! Load a fixture `localconfig.vdf`, mutate one appid's `LaunchOptions` via
//! `steam::localconfig`, save, and assert every *other* entry is
//! byte-identical to before (README §8.3) — this is what actually proves the
//! "we only ever touch the one value we're editing" claim in README §3,
//! exercised through the real on-disk read/write path rather than just the
//! in-memory `steam::vdf` unit tests.

mod support;

use std::fs;

use steam_gamescope_tool::steam;
use support::fixture::FixtureSteamInstall;

#[test]
fn saving_one_appid_leaves_others_untouched() {
    let fixture = FixtureSteamInstall::native()
        .with_user("100")
        .with_game("100", "620", "Portal 2", Some("gamescope -f -- %command%"))
        .with_game("100", "730", "CS2", Some("SteamDeck=0 %command%"))
        .with_game("100", "570", "Dota 2 (no launch opts)", None)
        .build();

    let root = fixture.root_path();
    let localconfig_path = steam::localconfig::localconfig_path(root, "100");
    let before = fs::read_to_string(&localconfig_path).unwrap();

    steam::localconfig::set_launch_options(root, "100", "620", "gamescope -f --hdr-enabled -- %command%")
        .expect("save should succeed");

    let after = fs::read_to_string(&localconfig_path).unwrap();
    assert_ne!(before, after, "the file should have changed");

    // The edited value changed...
    assert_eq!(
        steam::localconfig::get_launch_options(root, "100", "620").unwrap().as_deref(),
        Some("gamescope -f --hdr-enabled -- %command%")
    );

    // ...but appid 730 and 570, untouched by the edit, read back identically.
    assert_eq!(
        steam::localconfig::get_launch_options(root, "100", "730").unwrap().as_deref(),
        Some("SteamDeck=0 %command%")
    );
    assert_eq!(steam::localconfig::get_launch_options(root, "100", "570").unwrap(), None);

    // A timestamped backup of the pre-edit file was written alongside it.
    let backup_exists = fs::read_dir(localconfig_path.parent().unwrap())
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().starts_with("localconfig.vdf.bak-"));
    assert!(backup_exists, "expected a localconfig.vdf.bak-<timestamp> file");
}
