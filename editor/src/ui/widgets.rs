//! Small widgets shared by the panels: sections, sliders, colours, lists.

use super::*;

pub(super) fn section(ui: &mut Ui, title: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(title).strong().size(15.0))
        .default_open(open)
        .show(ui, add);
}

pub fn slider(
    ui: &mut Ui,
    name: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
) -> egui::Response {
    ui.add(Slider::new(value, range).text(name).max_decimals(2))
}

/// For values that span several orders of magnitude.
pub fn wide(
    ui: &mut Ui,
    name: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
) -> egui::Response {
    ui.add(
        Slider::new(value, range)
            .text(name)
            .logarithmic(true)
            .max_decimals(3),
    )
}

pub(super) fn color(ui: &mut Ui, name: &str, value: &mut Color) {
    ui.horizontal(|ui| {
        color_button(ui, value);
        ui.label(name);
    });
}

pub fn color_button(ui: &mut Ui, value: &mut Color) {
    let [r, g, b, _] = value.to_srgba().to_u8_array();
    let mut srgb = [r, g, b];
    if ui.color_edit_button_srgb(&mut srgb).changed() {
        *value = Color::srgb_u8(srgb[0], srgb[1], srgb[2]);
    }
}

pub(super) fn model_list(ui: &mut Ui, models: &[String], chosen: &mut String) {
    if models.is_empty() {
        ui.weak("Aucun modèle .glb dans le dossier assets.");
    }
    for model in models {
        let name = ui.selectable_label(chosen == model, pretty(model));
        if name.on_hover_text(model).clicked() {
            chosen.clone_from(model);
        }
    }
}

/// A setting that can be turned off.
pub(super) fn optional(
    ui: &mut Ui,
    name: &str,
    value: &mut Option<f32>,
    usual: f32,
    range: std::ops::RangeInclusive<f32>,
) {
    let mut on = value.is_some();
    if ui.checkbox(&mut on, name).changed() {
        *value = on.then_some(usual);
    }
    if let Some(value) = value {
        ui.indent(name, |ui| ui.add(Slider::new(value, range).max_decimals(2)));
    }
}
