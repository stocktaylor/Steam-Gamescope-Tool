use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    steam_gamescope_tool::run(parse_steam_root_flag())
}

/// Recognizes `--steam-root <path>` (README §3, §8): same override seam as
/// `STEAM_GAMESCOPE_TOOL_ROOT`, checked first.
fn parse_steam_root_flag() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--steam-root" {
            return args.next().map(PathBuf::from);
        }
    }
    None
}
