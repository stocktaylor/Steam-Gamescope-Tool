use egui::{Context, Window};

use crate::app::AppState;

/// Shown only when discovery found more than one Steam install and none has
/// been chosen yet (README §3, §6.2).
pub fn maybe_show(ctx: &Context, state: &mut AppState) {
    if state.install.is_some() || state.installs.len() < 2 {
        return;
    }

    Window::new("Choose a Steam install")
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label("More than one Steam install was found. Which one should be edited?");
            ui.separator();

            let mut chosen = None;
            for install in &state.installs {
                let label = format!("{:?} — {}", install.kind, install.root.display());
                if ui.button(label).clicked() {
                    chosen = Some(install.clone());
                }
            }

            if let Some(install) = chosen {
                state.select_install(install);
            }
        });
}
