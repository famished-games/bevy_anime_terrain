//! The tree editor: settings on the right, and what the tree looks like from near, from
//! further and from far away under the view.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use bevy_anime_terrain::{
    AnimeTerrain, Crown, PlantMesh, ScatterLayer, TreeDesign, TreeDetail, draw_plant,
};
use bevy_egui::egui::{
    self, Align, Color32, ColorImage, Image as Picture, Layout, RichText, Sense, Slider,
    TextureHandle, TextureOptions, Ui, load::SizedTexture,
};

use crate::ui::{color_button, shadows, slider, wide};

/// Pixels of the previews, on a side.
const SIDE: usize = 256;

type Colors = [[u8; 3]; 4];

/// Name, leaves, then wood.
const PRESETS: [(&str, Colors, TreeDesign); 25] = [
    (
        "Chêne",
        [
            [0x5E, 0xA6, 0x3C],
            [0x7C, 0xB8, 0x40],
            [0x48, 0x92, 0x40],
            [0x7A, 0x58, 0x40],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 9.0,
            trunk: 2.2,
            trunk_radius: 0.34,
            lean: 0.5,
            width: 8.5,
            widest: 0.42,
            clumps: 18,
            clump_size: 0.48,
            roughness: 0.4,
            leaves: 0.7,
            seed: 3,
        },
    ),
    (
        "Bouleau",
        [
            [0x9C, 0xC4, 0x4A],
            [0xB4, 0xCE, 0x58],
            [0x86, 0xB4, 0x44],
            [0xDA, 0xD6, 0xCC],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 10.0,
            trunk: 3.0,
            trunk_radius: 0.15,
            lean: 0.8,
            width: 4.2,
            widest: 0.4,
            clumps: 15,
            clump_size: 0.5,
            roughness: 0.6,
            leaves: 1.0,
            seed: 5,
        },
    ),
    (
        "Peuplier",
        [
            [0x6E, 0xA8, 0x3E],
            [0x82, 0xB4, 0x44],
            [0x5C, 0x98, 0x3C],
            [0x86, 0x70, 0x58],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 15.0,
            trunk: 1.2,
            trunk_radius: 0.25,
            lean: 0.2,
            width: 3.2,
            widest: 0.4,
            clumps: 20,
            clump_size: 0.72,
            roughness: 0.35,
            leaves: 0.7,
            seed: 2,
        },
    ),
    (
        "Cerisier en fleurs",
        [
            [0xF6, 0xB4, 0xCC],
            [0xF9, 0xC8, 0xD8],
            [0xEE, 0x9E, 0xBE],
            [0x5E, 0x44, 0x40],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 6.0,
            trunk: 1.7,
            trunk_radius: 0.24,
            lean: 1.1,
            width: 7.5,
            widest: 0.5,
            clumps: 16,
            clump_size: 0.5,
            roughness: 0.5,
            leaves: 0.9,
            seed: 8,
        },
    ),
    (
        "Sapin",
        [
            [0x2F, 0x78, 0x4A],
            [0x3C, 0x86, 0x4E],
            [0x28, 0x68, 0x46],
            [0x6A, 0x4A, 0x36],
        ],
        TreeDesign {
            crown: Crown::Cone,
            height: 12.0,
            trunk: 1.2,
            trunk_radius: 0.22,
            lean: 0.1,
            width: 5.2,
            widest: 0.4,
            clumps: 8,
            clump_size: 0.5,
            roughness: 0.35,
            leaves: 0.7,
            seed: 1,
        },
    ),
    (
        "Mélèze",
        [
            [0xD8, 0x9A, 0x32],
            [0xE4, 0xB0, 0x40],
            [0xC4, 0x84, 0x2C],
            [0x72, 0x52, 0x3C],
        ],
        TreeDesign {
            crown: Crown::Cone,
            height: 14.0,
            trunk: 2.6,
            trunk_radius: 0.2,
            lean: 0.5,
            width: 4.4,
            widest: 0.25,
            clumps: 11,
            clump_size: 0.15,
            roughness: 0.8,
            leaves: 0.5,
            seed: 4,
        },
    ),
    (
        "Buisson",
        [
            [0x5A, 0x9A, 0x40],
            [0x70, 0xAA, 0x44],
            [0x4A, 0x88, 0x3E],
            [0x6E, 0x54, 0x3E],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 1.6,
            trunk: 0.0,
            trunk_radius: 0.05,
            lean: 0.0,
            width: 2.4,
            widest: 0.35,
            clumps: 8,
            clump_size: 0.6,
            roughness: 0.5,
            leaves: 0.8,
            seed: 6,
        },
    ),
    (
        "Arbre mort",
        [
            [0x8A, 0x80, 0x74],
            [0x7C, 0x72, 0x68],
            [0x96, 0x8A, 0x7C],
            [0x7E, 0x70, 0x62],
        ],
        TreeDesign {
            crown: Crown::Bare,
            height: 7.0,
            trunk: 1.8,
            trunk_radius: 0.24,
            lean: 1.0,
            width: 5.5,
            widest: 0.3,
            clumps: 10,
            clump_size: 0.5,
            roughness: 0.7,
            leaves: 0.6,
            seed: 7,
        },
    ),
    (
        "Camphrier géant",
        [
            [0x3E, 0x8A, 0x3A],
            [0x58, 0xA0, 0x40],
            [0x2F, 0x72, 0x38],
            [0x5E, 0x4A, 0x3A],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 18.0,
            trunk: 3.5,
            trunk_radius: 0.9,
            lean: 0.6,
            width: 17.0,
            widest: 0.4,
            clumps: 21,
            clump_size: 0.46,
            roughness: 0.45,
            leaves: 0.8,
            seed: 11,
        },
    ),
    (
        "Érable rouge",
        [
            [0xD8, 0x48, 0x2E],
            [0xE8, 0x69, 0x3A],
            [0xB8, 0x35, 0x2C],
            [0x5A, 0x40, 0x38],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 8.0,
            trunk: 2.0,
            trunk_radius: 0.26,
            lean: 0.7,
            width: 7.5,
            widest: 0.5,
            clumps: 16,
            clump_size: 0.5,
            roughness: 0.5,
            leaves: 0.9,
            seed: 12,
        },
    ),
    (
        "Ginkgo doré",
        [
            [0xE8, 0xC2, 0x3A],
            [0xF2, 0xD4, 0x5A],
            [0xD2, 0xA4, 0x2C],
            [0x6E, 0x58, 0x44],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 11.0,
            trunk: 2.5,
            trunk_radius: 0.3,
            lean: 0.3,
            width: 6.0,
            widest: 0.45,
            clumps: 15,
            clump_size: 0.5,
            roughness: 0.4,
            leaves: 0.8,
            seed: 13,
        },
    ),
    (
        "Pommier en fleurs",
        [
            [0xFB, 0xE2, 0xEA],
            [0xFF, 0xF2, 0xF4],
            [0xF2, 0xCA, 0xD8],
            [0x5A, 0x46, 0x40],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 5.0,
            trunk: 1.4,
            trunk_radius: 0.2,
            lean: 0.9,
            width: 6.5,
            widest: 0.55,
            clumps: 14,
            clump_size: 0.52,
            roughness: 0.55,
            leaves: 0.9,
            seed: 14,
        },
    ),
    (
        "Pin parasol",
        [
            [0x3F, 0x7A, 0x44],
            [0x52, 0x90, 0x4A],
            [0x2E, 0x64, 0x40],
            [0x7A, 0x5A, 0x44],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 11.0,
            trunk: 6.5,
            trunk_radius: 0.3,
            lean: 1.4,
            width: 10.0,
            widest: 0.7,
            clumps: 12,
            clump_size: 0.5,
            roughness: 0.35,
            leaves: 0.7,
            seed: 15,
        },
    ),
    (
        "Saule",
        [
            [0x9C, 0xBF, 0x52],
            [0xAF, 0xCB, 0x62],
            [0x84, 0xAE, 0x4A],
            [0x6E, 0x5A, 0x48],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 8.0,
            trunk: 1.5,
            trunk_radius: 0.32,
            lean: 0.6,
            width: 9.0,
            widest: 0.15,
            clumps: 20,
            clump_size: 0.45,
            roughness: 0.5,
            leaves: 1.0,
            seed: 16,
        },
    ),
    (
        "Olivier",
        [
            [0x8F, 0xA2, 0x7A],
            [0xA3, 0xB4, 0x8C],
            [0x77, 0x90, 0x6A],
            [0x7C, 0x70, 0x64],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 5.0,
            trunk: 1.2,
            trunk_radius: 0.3,
            lean: 1.3,
            width: 6.0,
            widest: 0.5,
            clumps: 13,
            clump_size: 0.45,
            roughness: 0.8,
            leaves: 0.9,
            seed: 17,
        },
    ),
    (
        "Cyprès",
        [
            [0x2E, 0x6A, 0x44],
            [0x3C, 0x7A, 0x48],
            [0x24, 0x5A, 0x3E],
            [0x5E, 0x4A, 0x3A],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 14.0,
            trunk: 0.6,
            trunk_radius: 0.2,
            lean: 0.1,
            width: 2.4,
            widest: 0.35,
            clumps: 18,
            clump_size: 0.8,
            roughness: 0.25,
            leaves: 0.6,
            seed: 18,
        },
    ),
    (
        "Hêtre pourpre",
        [
            [0xA8, 0x52, 0x34],
            [0xC2, 0x6A, 0x3C],
            [0x88, 0x3E, 0x2E],
            [0x6E, 0x66, 0x60],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 12.0,
            trunk: 2.5,
            trunk_radius: 0.38,
            lean: 0.4,
            width: 9.5,
            widest: 0.42,
            clumps: 18,
            clump_size: 0.48,
            roughness: 0.4,
            leaves: 0.8,
            seed: 19,
        },
    ),
    (
        "Jacaranda",
        [
            [0x9C, 0x7C, 0xD8],
            [0xB4, 0x96, 0xE6],
            [0x82, 0x64, 0xC4],
            [0x5A, 0x46, 0x3E],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 8.0,
            trunk: 2.4,
            trunk_radius: 0.24,
            lean: 0.8,
            width: 8.0,
            widest: 0.6,
            clumps: 15,
            clump_size: 0.5,
            roughness: 0.5,
            leaves: 0.9,
            seed: 20,
        },
    ),
    (
        "Tilleul de printemps",
        [
            [0x8C, 0xC8, 0x4A],
            [0xA6, 0xD8, 0x5A],
            [0x72, 0xB4, 0x40],
            [0x6E, 0x54, 0x40],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 10.0,
            trunk: 2.0,
            trunk_radius: 0.3,
            lean: 0.4,
            width: 7.0,
            widest: 0.45,
            clumps: 17,
            clump_size: 0.5,
            roughness: 0.4,
            leaves: 0.8,
            seed: 21,
        },
    ),
    (
        "Pin sylvestre",
        [
            [0x3A, 0x74, 0x48],
            [0x4A, 0x86, 0x50],
            [0x2C, 0x60, 0x40],
            [0xA0, 0x60, 0x3C],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 13.0,
            trunk: 7.0,
            trunk_radius: 0.26,
            lean: 1.0,
            width: 5.5,
            widest: 0.5,
            clumps: 10,
            clump_size: 0.55,
            roughness: 0.6,
            leaves: 0.7,
            seed: 22,
        },
    ),
    (
        "Sapin bleu",
        [
            [0x4A, 0x7E, 0x86],
            [0x5C, 0x90, 0x96],
            [0x3A, 0x6A, 0x76],
            [0x5E, 0x46, 0x36],
        ],
        TreeDesign {
            crown: Crown::Cone,
            height: 10.0,
            trunk: 0.8,
            trunk_radius: 0.2,
            lean: 0.1,
            width: 5.0,
            widest: 0.45,
            clumps: 9,
            clump_size: 0.55,
            roughness: 0.35,
            leaves: 0.7,
            seed: 23,
        },
    ),
    (
        "Bouleau d'automne",
        [
            [0xE6, 0xC4, 0x4A],
            [0xF0, 0xD4, 0x66],
            [0xD4, 0xAE, 0x3C],
            [0xDA, 0xD6, 0xCC],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 10.0,
            trunk: 3.0,
            trunk_radius: 0.15,
            lean: 0.8,
            width: 4.2,
            widest: 0.4,
            clumps: 15,
            clump_size: 0.5,
            roughness: 0.6,
            leaves: 0.9,
            seed: 24,
        },
    ),
    (
        "Jeune arbre",
        [
            [0x7C, 0xB8, 0x48],
            [0x92, 0xC8, 0x58],
            [0x68, 0xA4, 0x40],
            [0x6E, 0x54, 0x40],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 4.0,
            trunk: 1.5,
            trunk_radius: 0.1,
            lean: 0.3,
            width: 2.8,
            widest: 0.45,
            clumps: 8,
            clump_size: 0.55,
            roughness: 0.4,
            leaves: 0.8,
            seed: 25,
        },
    ),
    (
        "Hortensia",
        [
            [0x8A, 0xA6, 0xE8],
            [0xA2, 0xB8, 0xF0],
            [0x74, 0x90, 0xD8],
            [0x4E, 0x6A, 0x3E],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 1.4,
            trunk: 0.0,
            trunk_radius: 0.05,
            lean: 0.0,
            width: 2.0,
            widest: 0.4,
            clumps: 7,
            clump_size: 0.62,
            roughness: 0.5,
            leaves: 0.9,
            seed: 26,
        },
    ),
    (
        "Buisson roux",
        [
            [0xC8, 0x70, 0x2E],
            [0xDA, 0x8A, 0x3C],
            [0xB0, 0x5A, 0x2A],
            [0x5E, 0x46, 0x36],
        ],
        TreeDesign {
            crown: Crown::Round,
            height: 1.8,
            trunk: 0.0,
            trunk_radius: 0.05,
            lean: 0.0,
            width: 2.6,
            widest: 0.35,
            clumps: 8,
            clump_size: 0.6,
            roughness: 0.5,
            leaves: 0.8,
            seed: 27,
        },
    ),
];

pub fn layer_of(index: usize) -> ScatterLayer {
    let (name, colors, design) = PRESETS[index];
    let [a, b, c, wood] = colors.map(|[r, g, b]| Color::srgb_u8(r, g, b));
    ScatterLayer {
        name: name.into(),
        tints: [a, b, c],
        center: wood,
        // Only where they are planted.
        coverage: 0.0,
        ..ScatterLayer::tree(design)
    }
}

pub fn is_tree(layer: &ScatterLayer) -> bool {
    matches!(layer.mesh, PlantMesh::Design(_))
}

fn crown_name(crown: Crown) -> &'static str {
    match crown {
        Crown::Round => "Feuillu",
        Crown::Cone => "Conifère",
        Crown::Bare => "Sans feuilles",
    }
}

/// The trees of the map, to choose one or make another.
pub fn list(ui: &mut Ui, terrain: &mut AnimeTerrain, chosen: &mut usize) {
    let layers = &mut terrain.layers;
    if !layers.get(*chosen).is_some_and(is_tree)
        && let Some(first) = layers.iter().position(is_tree)
    {
        *chosen = first;
    }
    ui.horizontal_wrapped(|ui| {
        for (i, layer) in layers
            .iter()
            .enumerate()
            .filter(|(_, layer)| is_tree(layer))
        {
            let name = if layer.name.is_empty() {
                "Arbre"
            } else {
                &layer.name
            };
            ui.selectable_value(chosen, i, name);
        }
    });
    ui.horizontal(|ui| {
        ui.menu_button("Nouvel arbre…", |ui| {
            for (i, (name, ..)) in PRESETS.iter().enumerate() {
                if ui.button(*name).clicked() {
                    layers.push(layer_of(i));
                    *chosen = layers.len() - 1;
                    ui.close();
                }
            }
        });
        let Some(layer) = layers.get(*chosen).filter(|layer| is_tree(layer)) else {
            return;
        };
        if ui
            .button("Copier")
            .on_hover_text("Un autre arbre, à partir de celui-ci")
            .clicked()
        {
            let mut copy = layer.clone();
            copy.name = format!("{} 2", copy.name);
            copy.painted.clear();
            layers.push(copy);
            *chosen = layers.len() - 1;
        } else if ui
            .button("Retirer")
            .on_hover_text("Avec tous ceux qui sont plantés")
            .clicked()
        {
            layers.remove(*chosen);
        }
    });
}

pub fn settings(ui: &mut Ui, layer: &mut ScatterLayer) {
    let PlantMesh::Design(design) = &mut layer.mesh else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label("Nom");
        ui.add(egui::TextEdit::singleline(&mut layer.name).desired_width(150.0));
    });
    ui.horizontal(|ui| {
        for crown in Crown::ALL {
            ui.selectable_value(&mut design.crown, crown, crown_name(crown));
        }
    });
    if ui.button("Autre forme au hasard").clicked() {
        design.seed = design.seed.wrapping_add(1);
    }
    wide(ui, "Hauteur (m)", &mut design.height, 0.5..=40.0);
    slider(
        ui,
        "Bas du feuillage (m)",
        &mut design.trunk,
        0.0..=(design.height * 0.85),
    );
    wide(
        ui,
        "Épaisseur du tronc",
        &mut design.trunk_radius,
        0.02..=2.0,
    );
    slider(
        ui,
        "Penché (m)",
        &mut design.lean,
        0.0..=(design.height * 0.5),
    );
    wide(ui, "Largeur (m)", &mut design.width, 0.5..=30.0);
    let (widest, clumps, size, leaves) = match design.crown {
        Crown::Round => (
            "Plus large en bas / en haut",
            "Touffes",
            Some("Taille des touffes"),
            "Feuilles",
        ),
        Crown::Cone => (
            "Silhouette large / pointue",
            "Étages",
            Some("Recouvrement"),
            "Aiguilles",
        ),
        Crown::Bare => (
            "Plus large en bas / en haut",
            "Branches",
            None,
            "Brindilles",
        ),
    };
    slider(ui, widest, &mut design.widest, 0.05..=0.95);
    ui.add(Slider::new(&mut design.clumps, 1..=40).text(clumps));
    if let Some(size) = size {
        slider(ui, size, &mut design.clump_size, 0.1..=1.0);
    }
    slider(ui, "Irrégularité", &mut design.roughness, 0.0..=1.0);
    slider(ui, leaves, &mut design.leaves, 0.0..=1.0).on_hover_text("À 0, des volumes lisses");
    ui.horizontal(|ui| {
        layer
            .tints
            .iter_mut()
            .for_each(|tint| color_button(ui, tint));
        ui.label("Feuillage (une au hasard par arbre)");
    });
    ui.horizontal(|ui| {
        color_button(ui, &mut layer.center);
        ui.label("Bois");
    });

    ui.add_space(4.0);
    ui.separator();
    ui.strong("Distances");
    distances(ui, layer);
    ui.separator();
    ui.strong("Plantation");
    wide(ui, "Densité (par m²)", &mut layer.density, 0.001..=1.0);
    slider(
        ui,
        "Variation de taille",
        &mut layer.size_variation,
        0.0..=0.9,
    );
    slider(ui, "Semés au hasard", &mut layer.coverage, 0.0..=1.0)
        .on_hover_text("À 0, seulement là où vous en plantez");
    slider(ui, "Vent", &mut layer.wind_response, 0.0..=0.5);
    shadows(ui, layer);
    if !layer.painted.is_empty() && ui.button("Effacer ceux qui sont plantés").clicked() {
        layer.painted.clear();
    }
}

/// When to go from a mesh to the next, for the plants that have several.
pub fn distances(ui: &mut Ui, layer: &mut ScatterLayer) {
    let full = layer.full_density_distance;
    let has_middle = is_tree(layer) || layer.middle_mesh.is_some();
    if has_middle {
        let mut from = layer.middle_from.unwrap_or(full * 0.75);
        if wide(ui, "Moyen à partir de", &mut from, 5.0..=1000.0).changed() {
            layer.middle_from = Some(from);
            // They stay in order.
            layer.far_from = layer.far_from.map(|far| far.max(from));
        }
    }
    if layer.far_mesh.is_some() {
        let mut from = layer
            .far_from
            .unwrap_or(full * if has_middle { 2.5 } else { 2.0 });
        if wide(ui, "Loin à partir de", &mut from, 5.0..=2000.0).changed() {
            layer.far_from = Some(from);
            layer.middle_from = layer.middle_from.map(|middle| middle.min(from));
        }
    }
    if is_tree(layer) {
        let mut picture = layer.far_mesh.is_some();
        if ui
            .checkbox(&mut picture, "Image 2D au loin")
            .on_hover_text("Sinon, garde le modèle moyen")
            .changed()
        {
            layer.far_mesh = picture.then_some(PlantMesh::Picture);
        }
    }
    wide(
        ui,
        "Visible jusqu'à",
        &mut layer.max_distance,
        10.0..=4000.0,
    );
}

/// What the previews show, to draw them again only when it changes.
#[derive(Clone, PartialEq)]
struct Shown {
    design: TreeDesign,
    tint: Color,
    wood: Color,
    angles: (f32, f32),
}

pub struct Preview {
    angles: (f32, f32),
    shown: Option<Shown>,
    /// With their number of triangles.
    pictures: Vec<(TextureHandle, usize)>,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            angles: (0.4, 0.12),
            shown: None,
            pictures: Vec::new(),
        }
    }
}

impl Preview {
    /// The tree from near, from further and from far away. Drag them to turn around.
    pub fn show(&mut self, ui: &mut Ui, layer: &ScatterLayer) {
        let PlantMesh::Design(design) = layer.mesh else {
            return;
        };
        let angles = self.angles;
        let shown = Shown {
            design,
            tint: layer.tints[0],
            wood: layer.center,
            angles,
        };
        if self.shown.as_ref() != Some(&shown) {
            self.draw(ui, layer, &design);
            self.shown = Some(shown);
        }
        let far = layer.far_mesh.is_some();
        let [middle_from, far_from] =
            [layer.middle_from, layer.far_from].map(|d| d.unwrap_or_default());
        let end = if far { far_from } else { layer.max_distance };
        let titles = [
            ("Proche", format!("jusqu'à {middle_from:.0} m")),
            ("Moyen", format!("de {middle_from:.0} à {end:.0} m")),
            (
                "Loin : image 2D",
                format!("de {far_from:.0} à {:.0} m", layer.max_distance),
            ),
        ];
        // Nothing of the view must show below.
        ui.set_min_height(ui.available_height());
        let side = ((ui.available_width() - 40.0) / 3.0)
            .min(ui.available_height() - 46.0)
            .max(60.0);
        let width = side * 3.0 + 40.0;
        ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - width) * 0.5).max(0.0));
            for (i, ((name, range), (texture, triangles))) in
                titles.iter().zip(&self.pictures).enumerate()
            {
                ui.allocate_ui_with_layout(
                    egui::vec2(side, side + 40.0),
                    Layout::top_down(Align::Center),
                    |ui| {
                        ui.label(RichText::new(*name).strong());
                        let tint = if i == 2 && !far {
                            Color32::from_white_alpha(40)
                        } else {
                            Color32::WHITE
                        };
                        let picture = SizedTexture::new(texture.id(), egui::Vec2::splat(side));
                        let picture = Picture::new(picture)
                            .bg_fill(Color32::from_rgb(0x9F, 0xC4, 0xD8))
                            .tint(tint)
                            .sense(Sense::drag());
                        let picture = ui.add(picture).on_hover_text("Glisser pour tourner autour");
                        if picture.dragged() {
                            let motion = picture.drag_delta();
                            self.angles.0 = (self.angles.0 - motion.x * 0.012).rem_euclid(TAU);
                            self.angles.1 =
                                (self.angles.1 + motion.y * 0.012).clamp(-0.1, PI * 0.5);
                        }
                        let text = if i == 2 && !far {
                            "désactivé".into()
                        } else {
                            format!("{range}, {triangles} triangles")
                        };
                        ui.label(RichText::new(text).weak().size(12.0));
                    },
                );
            }
        });
    }

    fn draw(&mut self, ui: &Ui, layer: &ScatterLayer, design: &TreeDesign) {
        let [near, middle] =
            [TreeDetail::Near, TreeDetail::Middle].map(|detail| design.mesh(detail));
        let count = |mesh: &Mesh| mesh.indices().map_or(0, |indices| indices.len() / 3);
        let pictures = [
            (&near, false, count(&near)),
            (&middle, false, count(&middle)),
            (&near, true, 2),
        ];
        self.pictures.clear();
        for (i, (mesh, far, triangles)) in pictures.into_iter().enumerate() {
            let Ok((side, pixels)) = draw_plant(mesh, layer, self.angles, SIDE, far) else {
                continue;
            };
            let pixels = pixels.into_iter();
            let pixels = pixels.map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a));
            let image = ColorImage::new([side, side], pixels.collect());
            let texture = ui
                .ctx()
                .load_texture(format!("tree {i}"), image, TextureOptions::LINEAR);
            self.pictures.push((texture, triangles));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_light_enough() {
        for i in 0..PRESETS.len() {
            let layer = layer_of(i);
            let PlantMesh::Design(design) = layer.mesh else {
                panic!("not a tree")
            };
            let [near, middle] = [TreeDetail::Near, TreeDetail::Middle]
                .map(|detail| design.mesh(detail).indices().unwrap().len() / 3);
            assert!(
                near < 4000 && middle < 500,
                "{}: {near}, {middle}",
                layer.name
            );
            let (side, pixels) = draw_plant(
                &design.mesh(TreeDetail::Near),
                &layer,
                (0.0, 0.1),
                64,
                false,
            )
            .unwrap();
            assert!(side == 64 && pixels.iter().any(|p| p[3] == 255));
        }
    }
}
