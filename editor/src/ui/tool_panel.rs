//! Settings of the current tool: brush, selection filter, road arrows and profile.

use super::*;

fn brush(ui: &mut Ui, editor: &mut Editor) {
    ui.add(
        Slider::new(&mut editor.radius, 1.0..=150.0)
            .text("Taille")
            .logarithmic(true)
            .suffix(" m")
            .max_decimals(1),
    );
    slider(ui, "Force", &mut editor.strength, 0.02..=1.0);
    slider(ui, "Douceur", &mut editor.softness, 0.0..=1.0);
}

pub(super) fn tool_settings(
    ui: &mut Ui,
    editor: &mut Editor,
    document: &mut Document,
    assets: &mut AssetFolder,
    dialogs: &mut FileDialogs,
) {
    match editor.tool {
        Tool::Select => {
            selection_filter(ui, &mut editor.filter, &document.map.terrain);
            if editor.selection == Selection::Nothing {
                ui.label(
                    "Cliquez sur une route, un relief ou un objet pour le déplacer ou le régler.",
                );
            }
        }
        Tool::Sculpt => {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut editor.sculpt, Sculpt::Raise, "Monter");
                ui.selectable_value(&mut editor.sculpt, Sculpt::Lower, "Creuser");
                ui.selectable_value(&mut editor.sculpt, Sculpt::Smooth, "Lisser");
                ui.selectable_value(&mut editor.sculpt, Sculpt::Flatten, "Aplanir");
            });
            brush(ui, editor);
            let sculpt = &mut document.map.terrain.sculpt;
            if ui
                .add_enabled(
                    !sculpt.is_empty(),
                    egui::Button::new("Effacer toute la sculpture"),
                )
                .clicked()
            {
                sculpt.clear();
            }
        }
        Tool::Shafts => {
            ui.label(
                "Des rayons de soleil qui traversent l'air jusqu'au sol, là où vous cliquez. \
                 Ils viennent toujours du soleil : changez son heure dans Ambiance.",
            );
            ui.weak("Ils pâlissent sous les nuages et disparaissent la nuit.");
        }
        Tool::Landform => {
            ui.horizontal_wrapped(|ui| {
                for kind in LandformKind::ALL {
                    ui.selectable_value(&mut editor.landform, kind, landform_name(kind));
                }
            });
        }
        Tool::Surface => {
            ui.horizontal_wrapped(|ui| {
                for surface in Surface::ALL {
                    ui.selectable_value(&mut editor.surface, Some(surface), surface_name(surface));
                }
                ui.selectable_value(&mut editor.surface, None, "Automatique")
                    .on_hover_text("Efface la peinture : le sol suit de nouveau le relief");
            });
            brush(ui, editor);
            let paint = &mut document.map.terrain.paint;
            if ui
                .add_enabled(
                    !paint.is_empty(),
                    egui::Button::new("Effacer toute la peinture"),
                )
                .clicked()
            {
                paint.clear();
            }
        }
        Tool::Road => {
            ui.weak("Pour les prochaines routes");
            ui.push_id("next", |ui| profile(ui, &mut editor.profile, true));
        }
        Tool::Plants => {
            let layers = &document.map.terrain.layers;
            if layers.is_empty() {
                ui.label("Ajoutez une plante ci-dessous.");
            }
            ui.horizontal_wrapped(|ui| {
                for (i, layer) in layers.iter().enumerate() {
                    ui.selectable_value(&mut editor.layer, i, layer_name(layer));
                }
            });
            brush(ui, editor);
            ui.separator();
            plant_list(ui, editor, &mut document.map.terrain, &assets.models);
        }
        Tool::Trees => {
            trees::list(ui, &mut document.map.terrain, &mut editor.layer);
            let chosen = document.map.terrain.layers.get_mut(editor.layer);
            if let Some(layer) = chosen.filter(|layer| trees::is_tree(layer)) {
                ui.separator();
                ui.strong("Brosse");
                brush(ui, editor);
                ui.separator();
                trees::settings(ui, layer);
            } else {
                ui.weak("Créez un arbre, puis plantez-le à la brosse dans la vue.");
            }
        }
        Tool::Props => {
            ui.horizontal(|ui| {
                if ui
                    .button("Importer…")
                    .on_hover_text("Copie un modèle dans assets/models")
                    .clicked()
                {
                    dialogs.ask(Purpose::Import, &assets.root, "");
                }
                if ui
                    .button("Actualiser")
                    .on_hover_text("Relit le dossier assets")
                    .clicked()
                {
                    assets.refresh();
                }
            });
            model_list(ui, &assets.models, &mut editor.prop);
            wide(ui, "Échelle", &mut editor.prop_scale, 0.05..=20.0);
            ui.checkbox(&mut editor.random_yaw, "Orientation au hasard");
        }
    }
}

/// A box to tick, and a button to keep only that. Returns what changed.
fn filter_row(ui: &mut Ui, name: &str, on: bool) -> (Option<bool>, bool) {
    let mut ticked = on;
    let mut only = false;
    ui.horizontal(|ui| {
        ui.checkbox(&mut ticked, name);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            only = ui
                .small_button("seul")
                .on_hover_text("Ne sélectionner que ça")
                .clicked();
        });
    });
    ((ticked != on).then_some(ticked), only)
}

/// As in KiCad: what the mouse can select.
fn selection_filter(ui: &mut Ui, filter: &mut Filter, terrain: &AnimeTerrain) {
    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.strong("Filtre de sélection");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let all = egui::Button::new("Tout").small();
                if ui.add_enabled(!filter.is_everything(), all).clicked() {
                    *filter = Filter::default();
                }
            });
        });
        for kind in Kind::ALL {
            let name = match kind {
                Kind::Roads => "Routes",
                Kind::RoadPoints => "Points et flèches des routes",
                Kind::Landforms => "Reliefs",
                Kind::Props => "Bâtiments et objets",
            };
            let (changed, only) = filter_row(ui, name, filter.has(kind));
            if let Some(on) = changed {
                filter.set(kind, on);
            }
            if only {
                filter.only(kind);
            }
        }
        // Each model of the map on its own.
        ui.indent("models", |ui| {
            for model in models(terrain) {
                let count = terrain
                    .props
                    .iter()
                    .filter(|prop| prop.asset == model)
                    .count();
                let name = format!("{} ({count})", pretty(&model));
                let (changed, only) = filter_row(ui, &name, filter.has_model(&model));
                if let Some(on) = changed {
                    if on {
                        filter.set(Kind::Props, true);
                    }
                    filter.set_model(&model, on);
                }
                if only {
                    filter.only_model(&model, terrain);
                }
            }
        });
    });
}

/// The arrow of a point of a road, in numbers.
pub(super) fn arrow_settings(
    ui: &mut Ui,
    plan: &mut RoadPlan,
    road: usize,
    point: usize,
    forward: bool,
) {
    let Some(arrow) = plan.arrow(road, point, forward) else {
        return;
    };
    let (mut degrees, mut length) = (tools::degrees(arrow), arrow.length());
    let set = plan.roads[road].tangent(point).is_some();
    let (mut changed, mut reset) = (false, false);
    ui.horizontal(|ui| {
        ui.label("Flèche");
        changed |= ui
            .add(DragValue::new(&mut degrees).suffix("°").max_decimals(1))
            .changed();
        let length = DragValue::new(&mut length)
            .range(0.5..=2000.0)
            .suffix(" m")
            .max_decimals(1);
        changed |= ui
            .add(length)
            .on_hover_text("Plus elle est longue, plus la route garde cet angle")
            .changed();
        let auto = ui.add_enabled(set, egui::Button::new("Auto"));
        reset = auto.on_hover_text("Rend l'angle automatique").clicked();
    });
    if changed {
        let arrow = tools::from_degrees(degrees) * length;
        plan.set_tangent(road, point, Some(if forward { arrow } else { -arrow }));
    }
    if reset {
        plan.set_tangent(road, point, None);
    }
}

pub(super) fn profile(ui: &mut Ui, profile: &mut RoadProfile, open: bool) {
    ui.horizontal_wrapped(|ui| {
        for (name, make) in PROFILES {
            let preset = make();
            if ui.selectable_label(*profile == preset, name).clicked() {
                *profile = preset;
            }
        }
    });
    egui::CollapsingHeader::new("Détails")
        .default_open(open)
        .show(ui, |ui| {
            ui.add(Slider::new(&mut profile.lanes, 1..=8).text("Voies"));
            slider(ui, "Largeur d'une voie", &mut profile.lane_width, 2.0..=6.0);
            slider(ui, "Trottoirs", &mut profile.sidewalk, 0.0..=6.0);
            slider(
                ui,
                "Écart des lampadaires",
                &mut profile.lamp_spacing,
                0.0..=60.0,
            );
            slider(
                ui,
                "Rayon des coins",
                &mut profile.corner_radius,
                1.0..=20.0,
            );
            slider(ui, "Lissage du relief", &mut profile.smoothing, 1.0..=80.0)
                .on_hover_text("Plus il est grand, plus la route creuse et remblaie le terrain");
            egui::ComboBox::from_label("Ligne centrale")
                .selected_text(line_name(profile.center_line))
                .show_ui(ui, |ui| {
                    for line in [
                        CenterLine::None,
                        CenterLine::Dashed,
                        CenterLine::Solid,
                        CenterLine::Double,
                    ] {
                        ui.selectable_value(&mut profile.center_line, line, line_name(line));
                    }
                });
            egui::ComboBox::from_label("Glissières de sécurité")
                .selected_text(rails_name(profile.guard_rails))
                .show_ui(ui, |ui| {
                    for rails in [GuardRails::None, GuardRails::Drops, GuardRails::Both] {
                        ui.selectable_value(&mut profile.guard_rails, rails, rails_name(rails));
                    }
                });
            ui.checkbox(&mut profile.edge_lines, "Lignes de bord");
            ui.checkbox(&mut profile.crosswalks, "Passages piétons");
        });
}
