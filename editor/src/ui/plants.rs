//! The list of plant layers and their settings.

use super::*;

pub(super) fn plant_list(
    ui: &mut Ui,
    editor: &mut Editor,
    terrain: &mut AnimeTerrain,
    models: &[String],
) {
    let mut removed = None;
    for (i, layer) in terrain.layers.iter_mut().enumerate() {
        let title = RichText::new(layer_name(layer));
        egui::CollapsingHeader::new(title)
            .id_salt(("layer", i))
            .show(ui, |ui| {
                layer_settings(ui, layer, models);
                if ui.button("Retirer cette plante").clicked() {
                    removed = Some(i);
                }
            });
    }
    if let Some(i) = removed {
        terrain.layers.remove(i);
    }
    ui.menu_button("Ajouter…", |ui| {
        let mut added = None;
        for (name, make) in PLANTS {
            if name != "Objets" && ui.button(name).clicked() {
                added = Some(make());
            }
        }
        ui.separator();
        if models.is_empty() {
            ui.weak("Vos modèles .glb du dossier assets apparaîtront ici.");
        }
        for model in models {
            if ui.button(pretty(model)).on_hover_text(model).clicked() {
                added = Some(ScatterLayer {
                    mesh: PlantMesh::File(model.clone()),
                    far_mesh: None,
                    habitat: Habitat::Soil,
                    density: 0.2,
                    max_distance: 250.0,
                    ..ScatterLayer::objects()
                });
            }
        }
        if let Some(layer) = added {
            terrain.layers.push(layer);
            editor.layer = terrain.layers.len() - 1;
            ui.close();
        }
    });
}

fn layer_settings(ui: &mut Ui, layer: &mut ScatterLayer, models: &[String]) {
    if let PlantMesh::File(path) = &mut layer.mesh {
        egui::ComboBox::from_label("Modèle")
            .selected_text(pretty(path))
            .show_ui(ui, |ui| {
                model_list(ui, models, path);
            });
        let text = layer.far_mesh.as_ref().map_or("le même".into(), mesh_name);
        egui::ComboBox::from_label("Modèle de loin")
            .selected_text(text)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut layer.far_mesh, None, "le même");
                ui.selectable_value(
                    &mut layer.far_mesh,
                    Some(PlantMesh::Picture),
                    "Image 2D automatique",
                );
                let mut far = match &layer.far_mesh {
                    Some(PlantMesh::File(path)) => path.clone(),
                    _ => String::new(),
                };
                let before = far.clone();
                model_list(ui, models, &mut far);
                if far != before {
                    layer.far_mesh = Some(PlantMesh::File(far));
                }
            });
        trees::distances(ui, layer);
    } else if trees::is_tree(layer) {
        ui.weak("Sa forme se règle dans l'outil Arbres.");
        trees::distances(ui, layer);
    }
    wide(ui, "Densité (par m²)", &mut layer.density, 0.001..=60.0);
    wide(ui, "Hauteur", &mut layer.height, 0.05..=10.0);
    wide(ui, "Largeur", &mut layer.width, 0.05..=10.0);
    slider(ui, "Variation", &mut layer.size_variation, 0.0..=0.9);
    slider(ui, "Part du sol", &mut layer.coverage, 0.0..=1.0)
        .on_hover_text("À 0, seulement là où vous en peignez");
    if layer.coverage > 0.0 && layer.coverage < 1.0 {
        wide(ui, "Taille des massifs", &mut layer.patch_size, 1.0..=200.0);
    }
    egui::ComboBox::from_label("Pousse sur")
        .selected_text(habitat_name(layer.habitat))
        .show_ui(ui, |ui| {
            for habitat in Habitat::ALL {
                ui.selectable_value(&mut layer.habitat, habitat, habitat_name(habitat));
            }
        });
    if layer.mesh != PlantMesh::Grass {
        ui.horizontal(|ui| {
            layer
                .tints
                .iter_mut()
                .for_each(|tint| color_button(ui, tint));
            color_button(ui, &mut layer.center);
            ui.label("Couleurs");
        });
        let name = |shading| match shading {
            Shading::Flat => "Plat",
            Shading::Relief => "Suit le relief",
            Shading::Faceted => "Objet à facettes",
        };
        egui::ComboBox::from_label("Éclairage")
            .selected_text(name(layer.shading))
            .show_ui(ui, |ui| {
                for shading in [Shading::Flat, Shading::Relief, Shading::Faceted] {
                    ui.selectable_value(&mut layer.shading, shading, name(shading));
                }
            });
    }
    slider(ui, "Vent", &mut layer.wind_response, 0.0..=1.5);
    shadows(ui, layer);
    if !matches!(layer.mesh, PlantMesh::File(_) | PlantMesh::Design(_)) {
        wide(
            ui,
            "Visible jusqu'à",
            &mut layer.max_distance,
            10.0..=3000.0,
        );
    }
    wide(
        ui,
        "Dense jusqu'à",
        &mut layer.full_density_distance,
        2.0..=500.0,
    );
    slider(ui, "Densité au loin", &mut layer.min_density, 0.01..=1.0);
    if !layer.painted.is_empty() && ui.button("Effacer ce qui est peint").clicked() {
        layer.painted.clear();
    }
}

pub fn shadows(ui: &mut Ui, layer: &mut ScatterLayer) {
    let mut on = layer.casts_shadows();
    if ui
        .checkbox(&mut on, "Ombre au sol")
        .on_hover_text("À garder pour les grandes plantes")
        .changed()
    {
        layer.shadows = Some(on);
    }
}
