use egui::{Button, CentralPanel, Color32, Context, ScrollArea, TopBottomPanel};

use crate::app::AppState;
use crate::gamescope::{Category, GamescopeInvocation};
use crate::ui::widgets;
use crate::{launchopts, util};

const CATEGORY_ORDER: [Category; 8] = [
    Category::Window,
    Category::Scaling,
    Category::Performance,
    Category::Hdr,
    Category::Input,
    Category::SteamIntegration,
    Category::Vr,
    Category::Advanced,
];

/// Right panel (README §6.2): master enable toggle, one Bottles-style
/// grouped card per category, a "Custom gamescope options" escape hatch, a
/// live command preview, and Save/Revert.
///
/// The preview + Save/Revert bar is a `TopBottomPanel::bottom`, added
/// *before* the scrollable category list, so it always stays visible and
/// reachable — previously it was placed after an unbounded `ScrollArea` in
/// the same panel, which could grow tall enough (the catalog has ~70 rows,
/// none of the categories actually collapse yet) to push the buttons below
/// the window with no way to scroll down to them.
pub fn show(ctx: &Context, state: &mut AppState) {
    let Some(appid) = state.selected_appid.clone() else {
        CentralPanel::default().show(ctx, |ui| {
            ui.label("Select a game on the left.");
        });
        return;
    };

    if !state.editors.contains_key(&appid) {
        CentralPanel::default().show(ctx, |ui| {
            // `ensure_editor_loaded` (called on row click) is synchronous and
            // always inserts an entry when it has an install + active user,
            // so reaching this with neither set means the load never even
            // attempted — surface that distinctly instead of an indefinite
            // "Loading…" that would otherwise never resolve.
            if state.install.is_none() {
                ui.label("No Steam install selected.");
            } else if state.users.len() > 1 && state.active_user.is_none() {
                // Not an error: the account picker is up (README: multi-account support).
                ui.label("Choose a Steam account above to continue.");
            } else if state.active_user.is_none() {
                ui.colored_label(
                    Color32::RED,
                    "No Steam user account detected in loginusers.vdf — cannot load Launch Options.",
                );
            } else {
                ui.label("Loading…");
            }
        });
        return;
    }

    // TODO: avoid cloning the whole catalog every frame once this needs to
    // be fast; fine for a scaffold since it's a few dozen entries.
    let catalog = state.catalog.clone();

    let dirty = state.editors[&appid].dirty;
    let preview = launchopts::build(&state.editors[&appid].parsed, &catalog);

    TopBottomPanel::bottom("detail_actions_panel").show(ctx, |ui| {
        ui.add_space(4.0);
        ui.monospace(&preview);
        ui.horizontal(|ui| {
            if ui.add_enabled(dirty, Button::new("Revert")).clicked() {
                state.revert_selected();
            }
            if ui.add_enabled(dirty, Button::new("Save")).clicked() {
                state.save_selected();
            }
        });
        ui.add_space(4.0);
    });

    CentralPanel::default().show(ctx, |ui| {
        let game_name = state
            .games
            .iter()
            .find(|g| g.appid == appid)
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "Unknown game".to_string());

        let editor = state.editors.get_mut(&appid).expect("checked above");

        ui.horizontal(|ui| {
            ui.heading(&game_name);
            let mut enabled = editor.parsed.gamescope.is_some();
            if ui.checkbox(&mut enabled, "Gamescope").changed() {
                editor.parsed.gamescope = if enabled {
                    Some(GamescopeInvocation::default())
                } else {
                    None
                };
                editor.dirty = true;
            }
        });
        ui.separator();

        let mut changed_any = false;

        if let Some(invocation) = &mut editor.parsed.gamescope {
            ScrollArea::vertical().show(ui, |ui| {
                for category in CATEGORY_ORDER {
                    let specs: Vec<_> = catalog.iter().filter(|s| s.category == category).collect();
                    if specs.is_empty() {
                        continue;
                    }

                    widgets::group(ui, category.title(), None, |ui| {
                        for spec in specs {
                            if widgets::option_row(ui, spec, invocation) {
                                changed_any = true;
                            }
                        }
                    });
                }

                widgets::group(
                    ui,
                    "Custom gamescope options",
                    Some("Anything not covered above is appended as-is (README §5/§6)."),
                    |ui| {
                        let mut raw = invocation.raw_extra.join(" ");
                        if ui.text_edit_singleline(&mut raw).changed() {
                            if let Ok(tokens) = util::validate_shell_tokens(&raw) {
                                invocation.raw_extra = tokens;
                                changed_any = true;
                            }
                            // Invalid intermediate input (e.g. an unmatched
                            // quote mid-typing) is left as-is until it parses.
                        }
                    },
                );
            });
        } else {
            ui.label("Gamescope is disabled for this game.");
        }

        if changed_any {
            editor.dirty = true;
        }
    });
}
