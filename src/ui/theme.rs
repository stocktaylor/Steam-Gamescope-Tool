use egui::{Color32, Context};

/// Bottles-inspired visual setup (README §6.1): neutral surfaces everywhere,
/// with a single accent color reserved for primary actions and active toggle
/// state — not a decorative theme, just enough to match that restraint.
pub fn apply(ctx: &Context) {
    let mut visuals = ctx.style().visuals.clone();
    let accent = Color32::from_rgb(0x35, 0x84, 0xe4);
    visuals.selection.bg_fill = accent;
    visuals.hyperlink_color = accent;
    ctx.set_visuals(visuals);
}
