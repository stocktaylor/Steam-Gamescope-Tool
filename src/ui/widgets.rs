use egui::{DragValue, Slider, Ui};

use crate::gamescope::{GamescopeInvocation, OptionKind, OptionSpec, OptionValue};

/// Bottles-style titled card (README §6.1): a framed section with a title,
/// an optional one-line description, and rows inside — used for every
/// category group in the detail panel instead of a bare `CollapsingHeader`.
pub fn group(ui: &mut Ui, title: &str, description: Option<&str>, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.heading(title);
        if let Some(desc) = description {
            ui.small(desc);
        }
        ui.separator();
        add_contents(ui);
    });
    ui.add_space(8.0);
}

/// Render one catalog entry as a single label-left/control-right row
/// (README §6.1), reading from and writing into `invocation`. Returns `true`
/// if the value changed this frame.
pub fn option_row(ui: &mut Ui, spec: &OptionSpec, invocation: &mut GamescopeInvocation) -> bool {
    let mut changed = false;

    ui.horizontal(|ui| {
        ui.label(spec.label.as_str()).on_hover_text(spec.help.as_str());

        match &spec.kind {
            OptionKind::Bool => {
                let mut value = matches!(invocation.values.get(&spec.flag), Some(OptionValue::Bool(true)));
                if ui.checkbox(&mut value, "").changed() {
                    invocation.values.insert(spec.flag.clone(), OptionValue::Bool(value));
                    changed = true;
                }
            }
            OptionKind::Int { unit, .. } => {
                let mut value = match invocation.values.get(&spec.flag) {
                    Some(OptionValue::Int(v)) => *v,
                    _ => 0,
                };
                if ui.add(DragValue::new(&mut value)).changed() {
                    invocation.values.insert(spec.flag.clone(), OptionValue::Int(value));
                    changed = true;
                }
                if let Some(unit) = unit {
                    ui.label(unit.as_str());
                }
            }
            OptionKind::Float { min, max, unit } => {
                let mut value = match invocation.values.get(&spec.flag) {
                    Some(OptionValue::Float(v)) => *v,
                    _ => 0.0,
                };
                let response = match (min, max) {
                    (Some(min), Some(max)) => ui.add(Slider::new(&mut value, *min..=*max)),
                    _ => ui.add(DragValue::new(&mut value)),
                };
                if response.changed() {
                    invocation.values.insert(spec.flag.clone(), OptionValue::Float(value));
                    changed = true;
                }
                if let Some(unit) = unit {
                    ui.label(unit.as_str());
                }
            }
            OptionKind::Choice { variants } => {
                let mut selected = match invocation.values.get(&spec.flag) {
                    Some(OptionValue::Choice(v)) => v.clone(),
                    _ => variants.first().cloned().unwrap_or_default(),
                };
                let mut choice_changed = false;
                ui.push_id(&spec.flag, |ui| {
                    egui::ComboBox::from_label("")
                        .selected_text(selected.clone())
                        .show_ui(ui, |ui| {
                            for variant in variants {
                                if ui
                                    .selectable_value(&mut selected, variant.clone(), variant)
                                    .changed()
                                {
                                    choice_changed = true;
                                }
                            }
                        });
                });
                if choice_changed {
                    invocation.values.insert(spec.flag.clone(), OptionValue::Choice(selected));
                    changed = true;
                }
            }
            OptionKind::Text | OptionKind::Path => {
                let is_path = matches!(spec.kind, OptionKind::Path);
                let mut value = match invocation.values.get(&spec.flag) {
                    Some(OptionValue::Text(v)) | Some(OptionValue::Path(v)) => v.clone(),
                    _ => String::new(),
                };
                if ui.text_edit_singleline(&mut value).changed() {
                    let wrapped = if is_path {
                        OptionValue::Path(value)
                    } else {
                        OptionValue::Text(value)
                    };
                    invocation.values.insert(spec.flag.clone(), wrapped);
                    changed = true;
                }
            }
        }
    });

    changed
}
