//! Sanity check that `launchopts::parse`/`build` work through the crate's
//! public API from outside the crate. The exhaustive round-trip table from
//! README §4 lives as unit tests next to the code
//! (`src/launchopts/parser.rs`, `src/launchopts/builder.rs`) since it needs
//! no filesystem access; this file only proves the public surface is wired
//! up the same way.

use steam_gamescope_tool::gamescope::catalog;
use steam_gamescope_tool::launchopts;

#[test]
fn preserves_pre_env_and_suffix_across_a_disable_enable_round_trip() {
    let specs = catalog::load_embedded().expect("catalog must load");

    let input = r#"WINEDLLOVERRIDES="dxgi=n,d3d11=n" %command% -novid"#;
    let mut parsed = launchopts::parse(input, &specs).expect("should parse");
    assert!(parsed.gamescope.is_none());

    let mut invocation = steam_gamescope_tool::gamescope::GamescopeInvocation::default();
    invocation
        .values
        .insert("fullscreen".to_string(), steam_gamescope_tool::gamescope::OptionValue::Bool(true));
    parsed.gamescope = Some(invocation);

    // `build` always emits long-form flags, never short ones.
    let enabled = launchopts::build(&parsed, &specs);
    assert_eq!(
        enabled,
        r#"WINEDLLOVERRIDES="dxgi=n,d3d11=n" gamescope --fullscreen -- %command% -novid"#
    );

    let reparsed = launchopts::parse(&enabled, &specs).unwrap();
    let disabled_parsed = launchopts::ParsedLaunchOptions {
        gamescope: None,
        ..reparsed
    };
    let disabled = launchopts::build(&disabled_parsed, &specs);
    assert_eq!(disabled, input);
}
