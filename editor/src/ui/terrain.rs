//! Settings of the whole terrain and of what covers its ground.

use super::*;

pub(super) fn terrain_settings(ui: &mut Ui, terrain: &mut AnimeTerrain) {
    ui.horizontal(|ui| {
        ui.label("Taille");
        ui.add(
            DragValue::new(&mut terrain.size.x)
                .range(20.0..=8000.0)
                .suffix(" m")
                .update_while_editing(false),
        );
        ui.label("×");
        ui.add(
            DragValue::new(&mut terrain.size.y)
                .range(20.0..=8000.0)
                .suffix(" m")
                .update_while_editing(false),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Graine");
        ui.add(DragValue::new(&mut terrain.seed));
        if ui.button("Autre terrain").clicked() {
            terrain.seed = terrain.seed.wrapping_add(1);
        }
    });
    let sources: [Preset<HeightSource>; 5] = [
        ("Plat", || HeightSource::Flat),
        ("Collines", || HeightSource::Hills {
            amplitude: 7.0,
            wavelength: 45.0,
        }),
        ("Montagnes", || HeightSource::Mountains {
            amplitude: 130.0,
            wavelength: 260.0,
        }),
        ("Îles", || HeightSource::Islands {
            amplitude: 34.0,
            wavelength: 190.0,
        }),
        ("Champ de bataille", || AnimeTerrain::battlefield().height),
    ];
    ui.label("Relief de base");
    ui.horizontal_wrapped(|ui| {
        for (name, make) in sources {
            let source = make();
            let same = std::mem::discriminant(&terrain.height) == std::mem::discriminant(&source);
            if ui.selectable_label(same, name).clicked() && !same {
                terrain.height = source;
            }
        }
    });
    match &mut terrain.height {
        HeightSource::Hills {
            amplitude,
            wavelength,
        }
        | HeightSource::Mountains {
            amplitude,
            wavelength,
        }
        | HeightSource::Islands {
            amplitude,
            wavelength,
        } => {
            wide(ui, "Hauteur", amplitude, 0.5..=500.0);
            wide(ui, "Étendue", wavelength, 10.0..=2000.0);
        }
        HeightSource::Battlefield {
            amplitude,
            wavelength,
            crater_radius,
            trench_depth,
            trench_spacing,
        } => {
            slider(ui, "Hauteur", amplitude, 0.0..=20.0);
            wide(ui, "Étendue", wavelength, 10.0..=500.0);
            slider(ui, "Cratères", crater_radius, 0.5..=12.0);
            slider(ui, "Profondeur des tranchées", trench_depth, 0.0..=4.0);
            slider(ui, "Écart des tranchées", trench_spacing, 20.0..=200.0);
        }
        _ => {}
    }
    let sources: [Preset<GrassSource>; 4] = [
        ("Partout", || GrassSource::Everywhere),
        ("Avec des chemins", || GrassSource::Paths {
            width: 2.6,
            spacing: 38.0,
        }),
        ("Par plaques", || GrassSource::Patches {
            coverage: 0.5,
            size: 15.0,
        }),
        ("Nulle part", || GrassSource::Nowhere),
    ];
    ui.label("Herbe");
    ui.horizontal_wrapped(|ui| {
        for (name, make) in sources {
            let source = make();
            let same = std::mem::discriminant(&terrain.grass) == std::mem::discriminant(&source);
            if ui.selectable_label(same, name).clicked() && !same {
                terrain.grass = source;
            }
        }
    });
    match &mut terrain.grass {
        GrassSource::Paths { width, spacing } => {
            slider(ui, "Largeur des chemins", width, 0.5..=10.0);
            wide(ui, "Écart des chemins", spacing, 10.0..=500.0);
        }
        GrassSource::Patches { coverage, size } => {
            slider(ui, "Part du sol", coverage, 0.0..=1.0);
            wide(ui, "Taille des plaques", size, 2.0..=200.0);
        }
        _ => {}
    }
    egui::CollapsingHeader::new("Finesse").show(ui, |ui| {
        wide(ui, "Maille du sol", &mut terrain.cell_size, 0.2..=4.0);
        wide(
            ui,
            "Maille de la peinture",
            &mut terrain.map_texel,
            0.08..=2.0,
        );
        ui.checkbox(
            &mut terrain.ground_casts_shadows,
            "Le relief projette des ombres",
        );
    });
}

pub(super) fn cover_settings(ui: &mut Ui, terrain: &mut AnimeTerrain) {
    optional(
        ui,
        "Eau, jusqu'à la hauteur",
        &mut terrain.water_level,
        0.0,
        -50.0..=100.0,
    );
    if terrain.water_level.is_some() {
        ui.checkbox(&mut terrain.sea, "Mer ouverte, avec des vagues");
        slider(ui, "Plages", &mut terrain.surfaces.beach, 0.0..=10.0);
    }
    optional(
        ui,
        "Neige, à partir de la hauteur",
        &mut terrain.surfaces.snow_line,
        20.0,
        -50.0..=400.0,
    );
    let mut degrees = terrain.surfaces.rock_slope.map(f32::to_degrees);
    let before = degrees;
    optional(
        ui,
        "Roche, au-delà d'une pente de (degrés)",
        &mut degrees,
        42.0,
        10.0..=80.0,
    );
    if degrees != before {
        terrain.surfaces.rock_slope = degrees.map(f32::to_radians);
    }
    slider(ui, "Falaises", &mut terrain.cliffs, 0.0..=1.0);
    if terrain.cliffs > 0.0 {
        slider(
            ui,
            "Hauteur des falaises",
            &mut terrain.cliff_height,
            2.0..=60.0,
        );
    }
}
