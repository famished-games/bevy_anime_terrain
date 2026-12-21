//! Settings of what is selected: landforms, props and shafts of sunlight.

use super::*;

/// Settings of what is selected.
pub(super) fn selected(
    ui: &mut Ui,
    editor: &mut Editor,
    document: &mut Document,
    assets: &AssetFolder,
) {
    let terrain = &mut document.map.terrain;
    let plan = &mut terrain.road_plan;
    let title = |ui: &mut Ui, text: &str| {
        ui.add_space(6.0);
        ui.separator();
        ui.label(RichText::new(text).strong().size(15.0));
    };
    match editor.selection {
        Selection::Landform(i) | Selection::Rim(i) => {
            let Some(landform) = terrain.landforms.get_mut(i) else {
                return;
            };
            title(ui, landform_name(landform.kind));
            landform_settings(ui, landform);
        }
        Selection::Prop(i) => {
            let Some(prop) = terrain.props.get_mut(i) else {
                return;
            };
            title(ui, &pretty(&prop.asset));
            prop_settings(ui, prop, &assets.models);
        }
        Selection::Shaft(i) => {
            let Some(shaft) = terrain.light_shafts.get_mut(i) else {
                return;
            };
            title(ui, "Rayons de soleil");
            shaft_settings(ui, shaft);
        }
        Selection::Node(i) => {
            let roads = plan.degree(i);
            let Some(node) = plan.nodes.get_mut(i) else {
                return;
            };
            title(
                ui,
                if roads > 2 {
                    "Carrefour"
                } else {
                    "Point de route"
                },
            );
            ui.horizontal_wrapped(|ui| {
                for (name, kind) in NODE_KINDS {
                    let same = std::mem::discriminant(&node.kind) == std::mem::discriminant(&kind);
                    let useful = !matches!(kind, PlanNodeKind::DeadEnd { .. }) || roads == 1;
                    if ui
                        .add_enabled(useful, egui::Button::selectable(same, name))
                        .clicked()
                        && !same
                    {
                        node.kind = kind;
                    }
                }
            });
            if let PlanNodeKind::Roundabout { radius } | PlanNodeKind::DeadEnd { radius } =
                &mut node.kind
            {
                slider(ui, "Rayon", radius, 5.0..=50.0);
            }
            for arrow in tools::arrows(Selection::Node(i), terrain) {
                if let Selection::Arrow(road, point, forward) = arrow {
                    arrow_settings(ui, &mut terrain.road_plan, road, point, forward);
                }
            }
        }
        Selection::Road(i) | Selection::Via(i, _) | Selection::Arrow(i, ..) => {
            let Some(road) = plan.roads.get_mut(i) else {
                return;
            };
            title(ui, "Route");
            ui.horizontal(|ui| {
                for (name, kind) in [
                    ("Sur le sol", None),
                    ("Pont", Some(Structure::Bridge)),
                    ("Tunnel", Some(Structure::Tunnel)),
                ] {
                    ui.selectable_value(&mut road.structure, kind, name);
                }
            })
            .response
            .on_hover_text(
                "Toute la route entre ses deux bouts. Pour un pont ou un tunnel sur une partie \
                 seulement, coupez-la aux points où il commence et finit.",
            );
            ui.push_id("road", |ui| profile(ui, &mut road.profile, false));
            if let Selection::Via(_, k) = editor.selection
                && ui
                    .button("Couper la route ici")
                    .on_hover_text("Ce point devient un bout de route : un pont ou un tunnel peut commencer là")
                    .clicked()
            {
                let position = plan.roads[i].via[k];
                let node = plan.split(PlanHit {
                    road: i,
                    position,
                    distance: 0.0,
                    segment: k,
                });
                editor.selection = Selection::Node(node);
                return;
            }
            match editor.selection {
                Selection::Via(_, k) => arrow_settings(ui, plan, i, k + 1, true),
                Selection::Arrow(_, k, forward) => arrow_settings(ui, plan, i, k, forward),
                _ => {}
            }
            ui.weak(
                "Tirez sur la route pour la courber, ou sur ses flèches pour régler les angles.",
            );
        }
        Selection::Nothing => return,
    }
    if ui.button("Supprimer").on_hover_text("Suppr").clicked() {
        std::mem::take(&mut editor.selection).delete(&mut document.map.terrain);
    }
}

fn landform_settings(ui: &mut Ui, landform: &mut Landform) {
    egui::ComboBox::from_label("Forme")
        .selected_text(landform_name(landform.kind))
        .show_ui(ui, |ui| {
            for kind in LandformKind::ALL {
                ui.selectable_value(&mut landform.kind, kind, landform_name(kind));
            }
        });
    wide(ui, "Rayon", &mut landform.radius, 2.0..=2000.0);
    slider(ui, "Hauteur", &mut landform.height, -100.0..=400.0);
    slider(ui, "Irrégularité", &mut landform.roughness, 0.0..=1.0);
    slider(ui, "Allongement", &mut landform.stretch, 0.2..=5.0);
    let mut degrees = landform.rotation.to_degrees();
    if slider(ui, "Rotation", &mut degrees, -180.0..=180.0).changed() {
        landform.rotation = degrees.to_radians();
    }
    if ui.button("Autre forme").clicked() {
        landform.seed = landform.seed.wrapping_add(1);
    }
}

fn shaft_settings(ui: &mut Ui, shaft: &mut LightShaft) {
    wide(ui, "Largeur au sol", &mut shaft.radius, 0.2..=100.0);
    wide(ui, "Longueur", &mut shaft.length, 2.0..=400.0);
    slider(ui, "Intensité", &mut shaft.strength, 0.0..=3.0);
    ui.add(egui::Slider::new(&mut shaft.beams, 1..=LightShaft::MAX_BEAMS).text("Nombre de rayons"));
    slider(
        ui,
        "Hauteur au-dessus du sol",
        &mut shaft.lift,
        -10.0..=50.0,
    );
    if ui.button("Autre disposition").clicked() {
        shaft.seed = shaft.seed.wrapping_add(1);
    }
}

fn prop_settings(ui: &mut Ui, prop: &mut Prop, models: &[String]) {
    egui::ComboBox::from_label("Modèle")
        .selected_text(pretty(&prop.asset))
        .show_ui(ui, |ui| {
            model_list(ui, models, &mut prop.asset);
        });
    wide(ui, "Échelle", &mut prop.scale, 0.05..=20.0);
    let mut degrees = prop.yaw.rem_euclid(TAU).to_degrees();
    if slider(ui, "Orientation", &mut degrees, 0.0..=360.0).changed() {
        prop.yaw = degrees.to_radians();
    }
    slider(ui, "Hauteur au-dessus du sol", &mut prop.lift, -10.0..=50.0);
    ui.checkbox(&mut prop.align, "Suivre la pente");
}
