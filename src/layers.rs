//! Plant layers scattered over a terrain: their meshes, where they grow, and how they are shaded.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{Crown, EditGrid, TreeDesign};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PlantMesh {
    /// Four blades, 16 triangles.
    Grass,
    /// The same with 4 triangles.
    GrassFar,
    Flower,
    Poppy,
    PoppyMiddle,
    PoppyFar,
    /// A torn trunk, 4 m tall.
    DeadTree,
    /// Three stakes and their wire, 3.5 m long.
    BarbedWire,
    BarbedWireFar,
    /// 7 m tall.
    Pine,
    PineFar,
    /// `tints` is the snow, `center` the needles.
    SnowyPine,
    SnowyPineFar,
    /// A round, leafy tree, 6 m tall.
    Tree,
    TreeFar,
    /// 1 m wide.
    Rock,
    /// Any glTF file of the game, such as `plants/fern.glb`: root at the origin, as few
    /// triangles as possible. Materials called `grass`, `center` and `tint` take the
    /// colours of the layer. The others keep their base colour, without textures. Without
    /// any material, UV.x selects the colour as below.
    File(String),
    /// A tree made from a few settings. It comes with its own `middle_mesh`.
    Design(TreeDesign),
    /// For `far_mesh` only: a single card, with pictures of `mesh` taken from all around.
    Picture,
    /// Root at the origin, +Y up, as few triangles as possible. UV.x selects the colour:
    /// 0 = grass, 0.5 = `center`, 1 = `tints`. Cannot be saved.
    #[serde(skip)]
    Custom(Handle<Mesh>),
}

impl PlantMesh {
    /// All those that come with the plugin.
    pub const BUILTIN: [Self; 16] = [
        Self::Grass,
        Self::GrassFar,
        Self::Flower,
        Self::Poppy,
        Self::PoppyMiddle,
        Self::PoppyFar,
        Self::DeadTree,
        Self::BarbedWire,
        Self::BarbedWireFar,
        Self::Pine,
        Self::PineFar,
        Self::SnowyPine,
        Self::SnowyPineFar,
        Self::Tree,
        Self::TreeFar,
        Self::Rock,
    ];

    /// Name of its file, without the extension. Empty for those of the game.
    pub fn builtin_name(&self) -> &'static str {
        match self {
            Self::Grass => "grass",
            Self::GrassFar => "grass_far",
            Self::Flower => "flower",
            Self::Poppy => "poppy",
            Self::PoppyMiddle => "poppy_middle",
            Self::PoppyFar => "poppy_far",
            Self::DeadTree => "dead_tree",
            Self::BarbedWire => "barbed_wire",
            Self::BarbedWireFar => "barbed_wire_far",
            Self::Pine => "pine",
            Self::PineFar => "pine_far",
            Self::SnowyPine => "snowy_pine",
            Self::SnowyPineFar => "snowy_pine_far",
            Self::Tree => "tree",
            Self::TreeFar => "tree_far",
            Self::Rock => "rock",
            Self::File(_) | Self::Design(_) | Self::Picture | Self::Custom(_) => "",
        }
    }
}

/// Where a [`ScatterLayer`] is allowed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Habitat {
    #[default]
    Grass,
    /// Dirt and sand.
    BareGround,
    /// Grass, dirt and snow: where a tree can stand.
    Soil,
    Rock,
    Snow,
    Sand,
    Anywhere,
}

impl Habitat {
    pub const ALL: [Self; 7] = [
        Self::Grass,
        Self::BareGround,
        Self::Soil,
        Self::Rock,
        Self::Snow,
        Self::Sand,
        Self::Anywhere,
    ];
}

/// How light falls on the `tints` and `center` parts of a plant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shading {
    /// Only darkened by cast shadows: bright dots of colour.
    #[default]
    Flat,
    /// Follows the painted relief of the grass, with two-tone petals: for flowers dense
    /// enough to make a surface of their own. Beyond their `max_distance`, the ground
    /// takes their colour.
    Relief,
    /// One tone per face: for solid objects.
    Faceted,
}

/// One kind of plant, or object, spread over the terrain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScatterLayer {
    /// Only there for you to recognise it.
    pub name: String,
    pub mesh: PlantMesh,
    /// Cheaper meshes, used beyond `middle_from` and `far_from`.
    pub middle_mesh: Option<PlantMesh>,
    pub far_mesh: Option<PlantMesh>,
    /// In metres. By default, about 0.75 and 2.5 times `full_density_distance`.
    pub middle_from: Option<f32>,
    pub far_from: Option<f32>,
    pub habitat: Habitat,
    pub shading: Shading,
    /// Whether its shadow falls on the ground and on the other plants. By default, only
    /// trees and boulders have one.
    pub shadows: Option<bool>,
    /// Plants per square metre.
    pub density: f32,
    /// Scale of the mesh, vertical and horizontal.
    pub height: f32,
    pub width: f32,
    /// 0.3 means sizes from 70 % to 130 %.
    pub size_variation: f32,
    /// Fraction of the habitat that gets this plant, in patches of `patch_size` metres.
    pub coverage: f32,
    pub patch_size: f32,
    /// Added by hand to these patches: 127 for the plant everywhere, -127 for nowhere.
    pub painted: EditGrid<i8>,
    /// Petal colours, picked at random.
    pub tints: [Color; 3],
    pub center: Color,
    /// 0 for a rigid plant, 1 for grass.
    pub wind_response: f32,
    /// Beyond this distance plants get sparser and wider, down to `min_density`.
    pub full_density_distance: f32,
    pub min_density: f32,
    /// Beyond this distance the layer is not drawn.
    pub max_distance: f32,
}

impl Default for ScatterLayer {
    fn default() -> Self {
        Self::grass()
    }
}

impl ScatterLayer {
    pub fn casts_shadows(&self) -> bool {
        use PlantMesh::{DeadTree, Design, Pine, Rock, SnowyPine, Tree};
        let large = matches!(
            self.mesh,
            Design(_) | Tree | Pine | SnowyPine | DeadTree | Rock
        );
        self.shadows.unwrap_or(large)
    }

    pub fn grass() -> Self {
        Self {
            name: String::new(),
            mesh: PlantMesh::Grass,
            middle_mesh: None,
            far_mesh: Some(PlantMesh::GrassFar),
            middle_from: None,
            far_from: None,
            habitat: Habitat::Grass,
            shading: Shading::Flat,
            shadows: None,
            density: 22.0,
            height: 0.48,
            width: 0.55,
            size_variation: 0.35,
            coverage: 1.0,
            patch_size: 1.0,
            painted: EditGrid::new(1.0),
            tints: [Color::WHITE; 3],
            center: Color::WHITE,
            wind_response: 1.0,
            full_density_distance: 22.0,
            min_density: 0.18,
            max_distance: 300.0,
        }
    }

    /// Patches of white, yellow and pink flowers.
    pub fn flowers() -> Self {
        Self {
            mesh: PlantMesh::Flower,
            far_mesh: None,
            density: 2.5,
            height: 0.62,
            width: 0.5,
            coverage: 0.16,
            patch_size: 9.0,
            tints: [
                Color::srgb_u8(0xF4, 0xF4, 0xF0),
                Color::srgb_u8(0xFA, 0xCB, 0x62),
                Color::srgb_u8(0xF5, 0x9F, 0xD8),
            ],
            center: Color::srgb_u8(0xF2, 0xB2, 0x2E),
            wind_response: 0.5,
            max_distance: 120.0,
            ..Self::grass()
        }
    }

    /// Red poppies, dense enough to hide the grass.
    pub fn poppies() -> Self {
        Self {
            mesh: PlantMesh::Poppy,
            middle_mesh: Some(PlantMesh::PoppyMiddle),
            far_mesh: Some(PlantMesh::PoppyFar),
            shading: Shading::Relief,
            density: 18.0,
            height: 0.74,
            width: 0.74,
            size_variation: 0.35,
            tints: [
                Color::srgb_u8(0xE0, 0x1B, 0x14),
                Color::srgb_u8(0xC9, 0x10, 0x16),
                Color::srgb_u8(0xF0, 0x36, 0x1C),
            ],
            center: Color::srgb_u8(0x1C, 0x10, 0x18),
            wind_response: 0.6,
            full_density_distance: 26.0,
            min_density: 0.22,
            ..Self::grass()
        }
    }

    /// A few shell-torn trunks.
    pub fn dead_trees() -> Self {
        Self {
            mesh: PlantMesh::DeadTree,
            far_mesh: None,
            density: 0.01,
            coverage: 0.45,
            patch_size: 25.0,
            tints: [
                Color::srgb_u8(0x4A, 0x42, 0x3C),
                Color::srgb_u8(0x3D, 0x37, 0x34),
                Color::srgb_u8(0x55, 0x4A, 0x40),
            ],
            ..Self::objects()
        }
    }

    pub fn barbed_wire() -> Self {
        Self {
            mesh: PlantMesh::BarbedWire,
            far_mesh: Some(PlantMesh::BarbedWireFar),
            density: 0.04,
            coverage: 0.45,
            patch_size: 18.0,
            size_variation: 0.15,
            tints: [Color::srgb_u8(0x50, 0x44, 0x38); 3],
            center: Color::srgb_u8(0x45, 0x3A, 0x36),
            ..Self::objects()
        }
    }

    /// A forest of pines.
    pub fn pines() -> Self {
        Self {
            mesh: PlantMesh::Pine,
            far_mesh: Some(PlantMesh::PineFar),
            tints: [
                Color::srgb_u8(0x2E, 0x6B, 0x4A),
                Color::srgb_u8(0x3A, 0x7C, 0x4E),
                Color::srgb_u8(0x27, 0x5C, 0x48),
            ],
            center: Color::srgb_u8(0x6A, 0x4C, 0x3A),
            ..Self::trees()
        }
    }

    pub fn snowy_pines() -> Self {
        Self {
            mesh: PlantMesh::SnowyPine,
            far_mesh: Some(PlantMesh::SnowyPineFar),
            tints: [
                Color::srgb_u8(0xF1, 0xF6, 0xFB),
                Color::srgb_u8(0xE4, 0xEE, 0xF8),
                Color::srgb_u8(0xF8, 0xFA, 0xFC),
            ],
            center: Color::srgb_u8(0x35, 0x62, 0x58),
            ..Self::trees()
        }
    }

    /// Groves of round trees.
    pub fn trees() -> Self {
        Self {
            mesh: PlantMesh::Tree,
            far_mesh: Some(PlantMesh::TreeFar),
            habitat: Habitat::Soil,
            density: 0.03,
            coverage: 0.35,
            patch_size: 45.0,
            size_variation: 0.35,
            tints: [
                Color::srgb_u8(0x5E, 0xA6, 0x3C),
                Color::srgb_u8(0x7C, 0xB8, 0x40),
                Color::srgb_u8(0x48, 0x92, 0x40),
            ],
            center: Color::srgb_u8(0x7A, 0x58, 0x40),
            wind_response: 0.06,
            full_density_distance: 40.0,
            max_distance: 900.0,
            ..Self::objects()
        }
    }

    /// A tree of your own: a mesh up close, a simpler one further, and a picture far away.
    pub fn tree(design: TreeDesign) -> Self {
        Self {
            mesh: PlantMesh::Design(design),
            far_mesh: Some(PlantMesh::Picture),
            middle_from: Some(45.0),
            far_from: Some(130.0),
            max_distance: 2500.0,
            ..Self::trees()
        }
    }

    /// A forest of spruces covered with needles.
    pub fn spruces() -> Self {
        let pines = Self::pines();
        Self {
            tints: pines.tints,
            center: pines.center,
            ..Self::tree(TreeDesign {
                crown: Crown::Cone,
                height: 9.5,
                trunk: 0.9,
                trunk_radius: 0.18,
                lean: 0.1,
                width: 4.2,
                widest: 0.4,
                clumps: 8,
                clump_size: 0.5,
                roughness: 0.35,
                leaves: 0.7,
                seed: 1,
            })
        }
    }

    /// Boulders.
    pub fn rocks() -> Self {
        Self {
            mesh: PlantMesh::Rock,
            far_mesh: None,
            density: 0.02,
            coverage: 0.5,
            patch_size: 20.0,
            size_variation: 0.7,
            tints: [
                // The stone of the cliffs of the default style.
                Color::srgb_u8(0xA3, 0x9C, 0x93),
                Color::srgb_u8(0xB1, 0xA9, 0x9D),
                Color::srgb_u8(0xBE, 0xB5, 0xA6),
            ],
            ..Self::objects()
        }
    }

    /// Rigid, at the scale of the mesh, and never thinned out with distance.
    pub fn objects() -> Self {
        Self {
            habitat: Habitat::Anywhere,
            shading: Shading::Faceted,
            height: 1.0,
            width: 1.0,
            wind_response: 0.0,
            min_density: 1.0,
            ..Self::grass()
        }
    }
}
