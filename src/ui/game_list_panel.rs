use egui::{Color32, Context, ScrollArea, SidePanel};

use crate::app::AppState;
use crate::steam::GameSource;

/// Left panel (README §6.2): search box + scrollable game list. Rows use a
/// controller-glyph badge for gamescope-enabled games and a trailing chevron,
/// Bottles-style.
///
/// NOTE: the badge only reflects games whose editor state has already been
/// loaded (i.e. clicked at least once this session) — eagerly reading every
/// game's `LaunchOptions` at startup just to populate badges is more I/O than
/// this scaffold does; a real implementation might prefetch it.
pub fn show(ctx: &Context, state: &mut AppState) {
    SidePanel::left("game_list_panel").min_width(220.0).show(ctx, |ui| {
        ui.add_space(4.0);
        ui.text_edit_singleline(&mut state.search_query);
        ui.separator();

        if let Some(err) = &state.startup_error {
            ui.colored_label(Color32::RED, err);
            return;
        }
        // Non-fatal: shown as a note, doesn't hide the installed-games list
        // that (unlike shortcuts.vdf) loaded fine.
        if let Some(warning) = &state.shortcuts_warning {
            ui.colored_label(Color32::YELLOW, warning);
            ui.separator();
        }

        let query = state.search_query.to_lowercase();
        let mut clicked_appid = None;

        ScrollArea::vertical().show(ui, |ui| {
            for game in &state.games {
                if !query.is_empty() && !game.name.to_lowercase().contains(&query) {
                    continue;
                }

                let has_gamescope = state
                    .editors
                    .get(&game.appid)
                    .map(|e| e.parsed.gamescope.is_some())
                    .unwrap_or(false);
                let gamescope_badge = if has_gamescope { "\u{1F3AE} " } else { "" };
                // Non-Steam ("shortcut") games are a different kind of
                // entry entirely (own file, own identifier scheme, README
                // roadmap) — flag them so it's obvious why one might behave
                // differently (e.g. before its LaunchOptions has loaded).
                let source_badge = match game.source {
                    GameSource::Installed => "",
                    GameSource::Shortcut => "\u{1F517} ", // link glyph
                };
                let selected = state.selected_appid.as_deref() == Some(game.appid.as_str());

                let response = ui.selectable_label(
                    selected,
                    format!("{source_badge}{gamescope_badge}{} \u{25B8}", game.name),
                );
                if response.clicked() {
                    clicked_appid = Some(game.appid.clone());
                }
            }
        });

        if let Some(appid) = clicked_appid {
            state.ensure_editor_loaded(&appid);
            state.selected_appid = Some(appid);
        }
    });
}
