use egui::{Context, Window};

use crate::app::AppState;

/// Shown when the selected Steam install has more than one account and none
/// has been chosen yet — lets the user pick which profile's games/launch
/// options to edit, rather than silently guessing (user request:
/// multi-account support, README §3/§6).
pub fn maybe_show(ctx: &Context, state: &mut AppState) {
    if state.install.is_none() || state.active_user.is_some() || state.users.len() < 2 {
        return;
    }

    Window::new("Choose a Steam account")
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label("More than one Steam account was found. Which one should be edited?");
            ui.separator();

            let mut chosen = None;
            for user in &state.users {
                let label = format!("{} ({})", user.account_name, user.steam_id3);
                if ui.button(label).clicked() {
                    chosen = Some(user.clone());
                }
            }

            if let Some(user) = chosen {
                state.select_user(user);
            }
        });
}
