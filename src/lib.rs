//! Anime-style terrain for Bevy.
//!
//! ```no_run
//! use bevy::prelude::*;
//! use bevy_anime_terrain::prelude::*;
//!
//! App::new()
//!     .add_plugins((DefaultPlugins, AnimeTerrainPlugin))
//!     .add_systems(Startup, |mut commands: Commands| {
//!         commands.spawn((AnimeTerrain::default(), AnimeTerrainStyle::sunny()));
//!     })
//!     .run();
//! ```
//!
//! The shaders output final colours: give the camera `Tonemapping::Linear`,
//! or a tone curve will wash them out.

mod cull;
mod data;
mod generate;
mod ground;
mod material;
mod noise;
mod plants;
mod road_mesh;
mod roads;
mod style;
mod upload;

use std::{fmt, sync::Arc};

use bevy::{
    asset::embedded_asset, prelude::*, shader::load_shader_library, transform::TransformSystems,
};

pub use data::TerrainData;
pub use material::GroundMaterial;
pub use noise::{fbm, noise};
pub use road_mesh::RoadMaterial;
pub use roads::{CenterLine, RoadEnd, RoadNetwork, RoadPen, RoadProfile};
pub use style::AnimeTerrainStyle;

pub mod prelude {
    pub use crate::{
        AnimeTerrain, AnimeTerrainPlugin, AnimeTerrainStyle, CenterLine, GrassSource, Habitat,
        HeightSource, PlantMesh, RoadEnd, RoadNetwork, RoadProfile, ScatterLayer, Shading,
        TerrainData,
    };
}

pub struct AnimeTerrainPlugin;

impl Plugin for AnimeTerrainPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "shaders/common.wesl");
        load_shader_library!(app, "shaders/plant_field.wesl");
        embedded_asset!(app, "shaders/ground.wesl");
        embedded_asset!(app, "shaders/cull.wesl");
        embedded_asset!(app, "shaders/road.wesl");
        embedded_asset!(app, "shaders/plant.wesl");
        embedded_asset!(app, "meshes/grass.glb");
        embedded_asset!(app, "meshes/grass_far.glb");
        embedded_asset!(app, "meshes/flower.glb");
        embedded_asset!(app, "meshes/poppy.glb");
        embedded_asset!(app, "meshes/poppy_middle.glb");
        embedded_asset!(app, "meshes/poppy_far.glb");
        embedded_asset!(app, "meshes/dead_tree.glb");
        embedded_asset!(app, "meshes/barbed_wire.glb");
        embedded_asset!(app, "meshes/barbed_wire_far.glb");

        app.add_plugins((
            MaterialPlugin::<GroundMaterial>::default(),
            MaterialPlugin::<RoadMaterial>::default(),
            cull::plugin,
            upload::plugin,
        ))
        .init_resource::<BuiltinPlants>()
        .add_systems(
            PostUpdate,
            (
                generate::mark_changed,
                generate::start_builds,
                generate::finish_builds,
                (generate::apply_painting, generate::apply_style),
                ground::refine_ground,
            )
                .chain()
                .before(TransformSystems::Propagate),
        );
    }
}

#[derive(Resource)]
pub(crate) struct BuiltinPlants {
    grass: Handle<Mesh>,
    grass_far: Handle<Mesh>,
    flower: Handle<Mesh>,
    poppy: Handle<Mesh>,
    poppy_middle: Handle<Mesh>,
    poppy_far: Handle<Mesh>,
    dead_tree: Handle<Mesh>,
    barbed_wire: Handle<Mesh>,
    barbed_wire_far: Handle<Mesh>,
}

impl FromWorld for BuiltinPlants {
    fn from_world(world: &mut World) -> Self {
        let server = world.resource::<AssetServer>();
        let load = |name: &str| {
            server.load(format!("embedded://bevy_anime_terrain/meshes/{name}.glb#Mesh0/Primitive0"))
        };
        Self {
            grass: load("grass"),
            grass_far: load("grass_far"),
            flower: load("flower"),
            poppy: load("poppy"),
            poppy_middle: load("poppy_middle"),
            poppy_far: load("poppy_far"),
            dead_tree: load("dead_tree"),
            barbed_wire: load("barbed_wire"),
            barbed_wire_far: load("barbed_wire_far"),
        }
    }
}

/// A function of a position on the terrain, in metres from its centre.
pub type TerrainFunction = Arc<dyn Fn(Vec2) -> f32 + Send + Sync>;

/// A terrain, generated as children of its entity.
///
/// Changing this component rebuilds everything (and drops what was painted), in the
/// background: the previous terrain stays until the new one is ready. Use
/// [`AnimeTerrainStyle`] for what must change live, and [`TerrainData::paint`] to
/// edit the grass. [`TerrainData`] appears on the entity once the terrain is built.
#[derive(Component, Clone, Debug)]
#[require(AnimeTerrainStyle, Transform, Visibility)]
pub struct AnimeTerrain {
    /// Extent along X and Z, in metres.
    pub size: Vec2,
    pub seed: u32,
    pub height: HeightSource,
    /// Where grass grows, and where the ground is bare.
    pub grass: GrassSource,
    /// No grass on slopes steeper than this, in radians.
    pub max_grass_slope: f32,
    /// Floods everything below this height with still water, where nothing grows.
    /// [`TerrainData::height_at`] then returns the surface of the water.
    pub water_level: Option<f32>,
    /// What grows on the grass.
    pub layers: Vec<ScatterLayer>,
    /// Modern roads. The ground is cut and filled around them, and nothing grows there.
    pub roads: RoadNetwork,

    /// Size and height, in metres, of the lumps painted in the grass by the shading.
    /// They only exist in the normals: the ground itself stays smooth.
    pub relief_size: f32,
    pub relief_height: f32,
    /// How much of that relief also shows on bare ground, from 0 to 1.
    pub bare_relief: f32,
    /// Size of the patches of the two grass colours.
    pub color_patch_size: f32,

    /// Size of a ground quad.
    pub cell_size: f32,
    /// Size of a texel of the grass mask and of the shading, in metres. Enlarged if
    /// needed so that the texture stays within 4096 texels.
    pub map_texel: f32,
    /// Size of the tiles of plants, used for culling and level of detail.
    pub chunk_size: f32,
    pub ground_casts_shadows: bool,
}

impl Default for AnimeTerrain {
    fn default() -> Self {
        Self {
            size: Vec2::splat(100.0),
            seed: 1,
            height: HeightSource::Hills { amplitude: 7.0, wavelength: 45.0 },
            grass: GrassSource::Paths { width: 2.6, spacing: 38.0 },
            max_grass_slope: 0.85,
            water_level: None,
            layers: vec![ScatterLayer::grass(), ScatterLayer::flowers()],
            roads: RoadNetwork::default(),
            relief_size: 6.5,
            relief_height: 1.6,
            bare_relief: 0.0,
            color_patch_size: 13.0,
            cell_size: 0.5,
            map_texel: 0.2,
            chunk_size: 10.0,
            ground_casts_shadows: false,
        }
    }
}

impl AnimeTerrain {
    /// A sea of red poppies. Goes with [`AnimeTerrainStyle::poppies`].
    pub fn poppy_field() -> Self {
        Self {
            height: HeightSource::Hills { amplitude: 5.0, wavelength: 55.0 },
            grass: GrassSource::Paths { width: 1.7, spacing: 62.0 },
            layers: vec![
                ScatterLayer { density: 12.0, ..ScatterLayer::grass() },
                ScatterLayer::poppies(),
            ],
            relief_size: 8.0,
            ..Self::default()
        }
    }

    /// Mud, flooded shell holes, trenches, torn trees and barbed wire. Goes with
    /// [`AnimeTerrainStyle::battlefield`].
    pub fn battlefield() -> Self {
        Self {
            height: HeightSource::Battlefield {
                amplitude: 1.6,
                wavelength: 40.0,
                crater_radius: 4.2,
                trench_depth: 1.9,
                trench_spacing: 60.0,
            },
            grass: GrassSource::Patches { coverage: 0.3, size: 9.0 },
            max_grass_slope: 0.45,
            water_level: Some(-1.0),
            layers: vec![
                ScatterLayer {
                    density: 16.0,
                    height: 0.34,
                    width: 0.5,
                    size_variation: 0.5,
                    ..ScatterLayer::grass()
                },
                ScatterLayer::dead_trees(),
                ScatterLayer::barbed_wire(),
                // The few that came back.
                ScatterLayer {
                    density: 0.5,
                    coverage: 0.22,
                    patch_size: 6.0,
                    height: 0.5,
                    width: 0.6,
                    ..ScatterLayer::poppies()
                },
            ],
            relief_size: 2.6,
            relief_height: 0.5,
            bare_relief: 0.8,
            cell_size: 0.35,
            map_texel: 0.13,
            ..Self::default()
        }
    }
}

#[derive(Clone)]
pub enum HeightSource {
    Flat,
    Hills { amplitude: f32, wavelength: f32 },
    /// Low hills torn by shell holes of all sizes, up to `crater_radius`, and crossed
    /// by winding trenches (none if `trench_depth` is 0). All in metres.
    Battlefield {
        amplitude: f32,
        wavelength: f32,
        crater_radius: f32,
        trench_depth: f32,
        trench_spacing: f32,
    },
    /// Red channel of an image stretched over the terrain, 0 to 1, times `amplitude`.
    /// Use a 16-bit or float image: 8 bits make visible steps.
    Image { image: Handle<Image>, amplitude: f32 },
    /// Any function returning a height in metres.
    Function(TerrainFunction),
}

#[derive(Clone)]
pub enum GrassSource {
    Everywhere,
    /// Grass crossed by winding paths. Both values are in metres.
    Paths { width: f32, spacing: f32 },
    /// Bare ground with patches of grass of about `size` metres.
    Patches { coverage: f32, size: f32 },
    /// Red channel of an image stretched over the terrain: white is grass.
    Image(Handle<Image>),
    /// Any function returning 0 (bare) to 1 (grass).
    Function(TerrainFunction),
}

impl fmt::Debug for HeightSource {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Flat => "Flat",
            Self::Hills { .. } => "Hills",
            Self::Battlefield { .. } => "Battlefield",
            Self::Image { .. } => "Image",
            Self::Function(_) => "Function",
        })
    }
}

impl fmt::Debug for GrassSource {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Everywhere => "Everywhere",
            Self::Paths { .. } => "Paths",
            Self::Patches { .. } => "Patches",
            Self::Image(_) => "Image",
            Self::Function(_) => "Function",
        })
    }
}

#[derive(Clone, Debug)]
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
    /// Root at the origin, +Y up, about 1 m tall, as few triangles as possible.
    /// UV.x selects the colour: 0 = grass, 0.5 = `center`, 1 = `tints`.
    Custom(Handle<Mesh>),
}

/// Where a [`ScatterLayer`] is allowed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Habitat {
    #[default]
    Grass,
    BareGround,
    Anywhere,
}

/// How light falls on the `tints` and `center` parts of a plant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
#[derive(Clone, Debug)]
pub struct ScatterLayer {
    pub mesh: PlantMesh,
    /// Cheaper meshes, used beyond about 0.75 and 2.5 times `full_density_distance`.
    pub middle_mesh: Option<PlantMesh>,
    pub far_mesh: Option<PlantMesh>,
    pub habitat: Habitat,
    pub shading: Shading,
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

impl ScatterLayer {
    pub fn grass() -> Self {
        Self {
            mesh: PlantMesh::Grass,
            middle_mesh: None,
            far_mesh: Some(PlantMesh::GrassFar),
            habitat: Habitat::Grass,
            shading: Shading::Flat,
            density: 22.0,
            height: 0.48,
            width: 0.55,
            size_variation: 0.35,
            coverage: 1.0,
            patch_size: 1.0,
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

    /// Rigid, at the scale of the mesh, and never thinned out with distance.
    fn objects() -> Self {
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
