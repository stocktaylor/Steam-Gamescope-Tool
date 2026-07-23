use std::time::{Duration, Instant};

use egui::{Align2, Context, Frame, Id};

pub struct Toast {
    pub message: String,
    shown_at: Instant,
}

/// Auto-dismissing save confirmations/errors (README §6.2), instead of a
/// blocking dialog on every save.
#[derive(Default)]
pub struct ToastQueue {
    active: Vec<Toast>,
}

const TOAST_TTL: Duration = Duration::from_secs(3);

impl ToastQueue {
    pub fn push(&mut self, message: impl Into<String>) {
        self.active.push(Toast {
            message: message.into(),
            shown_at: Instant::now(),
        });
    }

    pub fn show(&mut self, ctx: &Context) {
        self.active.retain(|t| t.shown_at.elapsed() < TOAST_TTL);
        if self.active.is_empty() {
            return;
        }

        egui::Area::new(Id::new("toast_area"))
            .anchor(Align2::CENTER_BOTTOM, egui::vec2(0.0, -12.0))
            .show(ctx, |ui| {
                for toast in &self.active {
                    Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(toast.message.as_str());
                    });
                }
            });

        // Keep repainting so toasts disappear on their own once expired.
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}
