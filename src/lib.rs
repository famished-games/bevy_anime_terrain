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

mod art;
mod cull;
mod data;
mod edits;
mod file;
mod generate;
mod ground;
mod horizon;
mod inspect;
mod landforms;
mod light;
mod material;
mod noise;
mod pictures;
mod plants;
mod props;
mod repair;
mod road_mesh;
mod road_plan;
mod roads;
mod site;
mod sky;
mod style;
mod surroundings;
mod trees;
mod upload;
mod weather;

use std::{fmt, sync::Arc};

use bevy::{
    asset::embedded_asset, platform::collections::HashMap, prelude::*, shader::load_shader_library,
    transform::TransformSystems,
};
use serde::{Deserialize, Serialize};

pub use art::TerrainArt;
pub use data::TerrainData;
pub use edits::{EditGrid, EditValue, Surface, SurfaceWeights, blend_surface, brush_falloff};
pub use file::{TerrainFile, TerrainFileError, TerrainScene};
pub use horizon::Horizon;
pub use inspect::TerrainView;
pub use landforms::{Landform, LandformKind};
pub use light::{StyledSun, StyledView};
pub use material::GroundMaterial;
pub use noise::{fbm, noise};
pub use pictures::draw_plant;
pub use props::Prop;
pub use road_mesh::RoadMaterial;
pub use road_plan::{PlanHit, PlanNode, PlanNodeKind, PlanRoad, RoadPlan};
pub use roads::{CenterLine, GuardRails, RoadEnd, RoadNetwork, RoadPen, RoadProfile};
pub use style::AnimeTerrainStyle;
pub use trees::{Crown, TreeDesign, TreeDetail};

pub mod prelude {
    pub use crate::{
        AnimeTerrain, AnimeTerrainPlugin, AnimeTerrainStyle, CenterLine, GrassSource, GuardRails,
        Habitat, HeightSource, Horizon, Landform, LandformKind, PlantMesh, Prop, RoadEnd,
        RoadNetwork, RoadPlan, RoadProfile, ScatterLayer, Shading, StyledSun, StyledView, Surface,
        SurfaceRules, TerrainData, TerrainFile, TerrainScene, TerrainView, TreeDesign,
    };
}

pub struct AnimeTerrainPlugin;

impl Plugin for AnimeTerrainPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "shaders/common.wesl");
        load_shader_library!(app, "shaders/plant_field.wesl");
        load_shader_library!(app, "shaders/inspect.wesl");
        embedded_asset!(app, "shaders/inspect_mesh.wesl");
        embedded_asset!(app, "shaders/ground.wesl");
        embedded_asset!(app, "shaders/cull.wesl");
        embedded_asset!(app, "shaders/road.wesl");
        embedded_asset!(app, "shaders/plant.wesl");
        embedded_asset!(app, "shaders/plant_shadow.wesl");
        embedded_asset!(app, "shaders/sky.wesl");
        embedded_asset!(app, "shaders/rays.wesl");
        embedded_asset!(app, "shaders/fall.wesl");
        embedded_asset!(app, "meshes/grass.glb");
        embedded_asset!(app, "meshes/grass_far.glb");
        embedded_asset!(app, "meshes/flower.glb");
        embedded_asset!(app, "meshes/poppy.glb");
        embedded_asset!(app, "meshes/poppy_middle.glb");
        embedded_asset!(app, "meshes/poppy_far.glb");
        embedded_asset!(app, "meshes/dead_tree.glb");
        embedded_asset!(app, "meshes/barbed_wire.glb");
        embedded_asset!(app, "meshes/barbed_wire_far.glb");
        embedded_asset!(app, "meshes/pine.glb");
        embedded_asset!(app, "meshes/pine_far.glb");
        embedded_asset!(app, "meshes/snowy_pine.glb");
        embedded_asset!(app, "meshes/snowy_pine_far.glb");
        embedded_asset!(app, "meshes/tree.glb");
        embedded_asset!(app, "meshes/tree_far.glb");
        embedded_asset!(app, "meshes/rock.glb");

        app.add_plugins((
            MaterialPlugin::<GroundMaterial>::default(),
            MaterialPlugin::<RoadMaterial>::default(),
            MaterialPlugin::<sky::SkyMaterial>::default(),
            MaterialPlugin::<weather::FallMaterial>::default(),
            MaterialPlugin::<inspect::InspectMaterial>::default(),
            cull::plugin,
            light::plugin,
            upload::plugin,
        ))
        .init_resource::<BuiltinPlants>()
        .init_resource::<TerrainView>()
        .init_resource::<TerrainArt>()
        .init_resource::<plants::PlantFiles>()
        .init_asset::<TerrainFile>()
        .init_asset_loader::<file::TerrainFileLoader>()
        .add_systems(
            PostUpdate,
            (
                inspect::check_view,
                inspect::cover_meshes,
                file::spawn_scenes,
                generate::mark_changed,
                generate::start_builds,
                generate::finish_builds,
                (
                    generate::apply_painting,
                    generate::apply_style,
                    props::place_props,
                ),
                ground::refine_ground,
                surroundings::refresh,
            )
                .chain()
                .before(TransformSystems::Propagate),
        );
    }
}

#[derive(Resource)]
pub(crate) struct BuiltinPlants(HashMap<&'static str, Handle<Mesh>>);

impl FromWorld for BuiltinPlants {
    fn from_world(world: &mut World) -> Self {
        let server = world.resource::<AssetServer>();
        let load = |mesh: PlantMesh| {
            let name = mesh.builtin_name();
            let path = format!("embedded://bevy_anime_terrain/meshes/{name}.glb#Mesh0/Primitive0");
            (name, server.load(path))
        };
        Self(PlantMesh::BUILTIN.map(load).into_iter().collect())
    }
}

/// A function of a position on the terrain, in metres from its centre.
pub type TerrainFunction = Arc<dyn Fn(Vec2) -> f32 + Send + Sync>;

/// A terrain, generated as children of its entity.
///
/// It is built in layers, each one following what is below: `height`, `landforms`,
/// `cliffs`, `sculpt`, then the roads, what covers the ground, the plants and the props.
/// None of them overwrites another, so anything can still be moved or removed.
///
/// Changing this component updates the terrain in the background; the previous one stays
/// meanwhile. Moving a landform or a road, sculpting, painting or changing a layer only
/// builds again what changed. The rest rebuilds everything. [`AnimeTerrainStyle`] holds
/// what can change live, and [`TerrainData`] appears on the entity once it is built.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[require(AnimeTerrainStyle, Transform, Visibility)]
pub struct AnimeTerrain {
    /// Extent along X and Z, in metres.
    pub size: Vec2,
    pub seed: u32,
    pub height: HeightSource,
    /// Shapes placed on it, applied in order.
    pub landforms: Vec<Landform>,
    /// Cuts what is above the water into steep steps of `cliff_height` metres: from 0, as
    /// it is, to 1.
    pub cliffs: f32,
    pub cliff_height: f32,
    /// Height added by hand, in metres.
    pub sculpt: EditGrid<f32>,
    /// Where grass grows, and where the ground is bare.
    pub grass: GrassSource,
    /// No grass on slopes steeper than this, in radians.
    pub max_grass_slope: f32,
    /// Where rock, snow and sand cover the ground.
    pub surfaces: SurfaceRules,
    /// What is painted by hand over these rules: see [`blend_surface`].
    pub paint: EditGrid<SurfaceWeights>,
    /// Floods everything below this height with still water, where nothing grows.
    /// [`TerrainData::height_at`] then returns the surface of the water.
    pub water_level: Option<f32>,
    /// Makes that water a sea: it has waves, and goes on beyond the terrain.
    pub sea: bool,
    /// What grows on the grass.
    pub layers: Vec<ScatterLayer>,
    /// Modern roads. The ground is cut and filled around them, and nothing grows there.
    pub roads: RoadNetwork,
    /// The same, for roads made of points that can be edited. Both can be used together.
    pub road_plan: RoadPlan,
    /// Objects placed one by one.
    pub props: Vec<Prop>,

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
            height: HeightSource::Hills {
                amplitude: 7.0,
                wavelength: 45.0,
            },
            landforms: Vec::new(),
            cliffs: 0.0,
            cliff_height: 9.0,
            sculpt: EditGrid::new(1.0),
            grass: GrassSource::Paths {
                width: 2.6,
                spacing: 38.0,
            },
            max_grass_slope: 0.85,
            surfaces: SurfaceRules::default(),
            paint: EditGrid::new(0.5),
            water_level: None,
            sea: false,
            layers: vec![ScatterLayer::grass(), ScatterLayer::flowers()],
            roads: RoadNetwork::default(),
            road_plan: RoadPlan::default(),
            props: Vec::new(),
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
    /// Height of the ground at a point before the roads cut and fill it. Nothing has to be
    /// built for that. Images count as flat.
    pub fn ground_height(&self, p: Vec2) -> f32 {
        site::Site::new(self, None, None).natural(p)
    }

    /// A sea of red poppies. Goes with [`AnimeTerrainStyle::poppies`].
    pub fn poppy_field() -> Self {
        Self {
            height: HeightSource::Hills {
                amplitude: 5.0,
                wavelength: 55.0,
            },
            grass: GrassSource::Paths {
                width: 1.7,
                spacing: 62.0,
            },
            layers: vec![
                ScatterLayer {
                    density: 12.0,
                    ..ScatterLayer::grass()
                },
                ScatterLayer::poppies(),
            ],
            relief_size: 8.0,
            ..Self::default()
        }
    }

    /// Cliffs, snowy peaks and pine forests. Goes with [`AnimeTerrainStyle::alpine`].
    pub fn mountains() -> Self {
        Self {
            size: Vec2::splat(600.0),
            height: HeightSource::Mountains {
                amplitude: 130.0,
                wavelength: 260.0,
            },
            // Whatever the seed, there are summits to look at.
            landforms: vec![
                Landform {
                    radius: 150.0,
                    height: 105.0,
                    ..Landform::new(LandformKind::Mountain, Vec2::new(-90.0, -150.0))
                },
                Landform {
                    height: 75.0,
                    seed: 5,
                    ..Landform::new(LandformKind::Mountain, Vec2::new(150.0, -60.0))
                },
            ],
            cliffs: 0.55,
            cliff_height: 14.0,
            grass: GrassSource::Paths {
                width: 2.4,
                spacing: 90.0,
            },
            max_grass_slope: 0.8,
            surfaces: SurfaceRules {
                rock_slope: Some(0.72),
                snow_line: Some(62.0),
                beach: 0.0,
            },
            layers: vec![
                ScatterLayer::grass(),
                ScatterLayer::flowers(),
                ScatterLayer {
                    habitat: Habitat::Grass,
                    ..ScatterLayer::spruces()
                },
                ScatterLayer {
                    habitat: Habitat::Snow,
                    density: 0.012,
                    ..ScatterLayer::snowy_pines()
                },
                ScatterLayer::rocks(),
            ],
            cell_size: 1.0,
            map_texel: 0.3,
            chunk_size: 12.0,
            ..Self::default()
        }
    }

    /// Islands with beaches and cliffs in the open sea. Goes with
    /// [`AnimeTerrainStyle::coast`].
    pub fn islands() -> Self {
        Self {
            size: Vec2::splat(500.0),
            height: HeightSource::Islands {
                amplitude: 34.0,
                wavelength: 190.0,
            },
            cliffs: 0.5,
            cliff_height: 8.0,
            grass: GrassSource::Paths {
                width: 2.2,
                spacing: 70.0,
            },
            surfaces: SurfaceRules {
                rock_slope: Some(0.75),
                snow_line: None,
                beach: 1.6,
            },
            water_level: Some(0.0),
            sea: true,
            layers: vec![
                ScatterLayer::grass(),
                ScatterLayer::flowers(),
                ScatterLayer {
                    habitat: Habitat::Grass,
                    ..ScatterLayer::tree(TreeDesign::default())
                },
                ScatterLayer {
                    density: 0.012,
                    ..ScatterLayer::rocks()
                },
            ],
            cell_size: 0.8,
            map_texel: 0.25,
            chunk_size: 12.0,
            ..Self::default()
        }
    }

    /// Hills under the snow. Goes with [`AnimeTerrainStyle::winter`].
    pub fn winter() -> Self {
        Self {
            size: Vec2::splat(200.0),
            height: HeightSource::Hills {
                amplitude: 10.0,
                wavelength: 70.0,
            },
            grass: GrassSource::Everywhere,
            surfaces: SurfaceRules {
                rock_slope: Some(0.7),
                snow_line: Some(-6.0),
                beach: 0.0,
            },
            layers: vec![
                ScatterLayer {
                    density: 12.0,
                    height: 0.34,
                    ..ScatterLayer::grass()
                },
                ScatterLayer {
                    coverage: 0.45,
                    patch_size: 30.0,
                    ..ScatterLayer::snowy_pines()
                },
                ScatterLayer::rocks(),
            ],
            bare_relief: 0.5,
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
            grass: GrassSource::Patches {
                coverage: 0.3,
                size: 9.0,
            },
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

/// Rules that cover the ground from its shape. See [`Surface`] to paint over them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceRules {
    /// Bare rock on the slopes steeper than this, in radians.
    pub rock_slope: Option<f32>,
    /// Snow above this height, in metres, except on the steepest slopes.
    pub snow_line: Option<f32>,
    /// Height of the beaches above the water, in metres.
    pub beach: f32,
}

impl SurfaceRules {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub enum HeightSource {
    Flat,
    Hills {
        amplitude: f32,
        wavelength: f32,
    },
    /// Ranges of sharp ridges, up to about `amplitude`, and their valleys.
    Mountains {
        amplitude: f32,
        wavelength: f32,
    },
    /// Land that rises from [`AnimeTerrain::water_level`], always under it at the border.
    Islands {
        amplitude: f32,
        wavelength: f32,
    },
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
    /// Use a 16-bit or float image: 8 bits make visible steps. Cannot be saved.
    #[serde(skip)]
    Image {
        image: Handle<Image>,
        amplitude: f32,
    },
    /// Any function returning a height in metres. Cannot be saved.
    #[serde(skip)]
    Function(TerrainFunction),
}

#[derive(Clone, Serialize, Deserialize)]
pub enum GrassSource {
    Nowhere,
    Everywhere,
    /// Grass crossed by winding paths. Both values are in metres.
    Paths {
        width: f32,
        spacing: f32,
    },
    /// Bare ground with patches of grass of about `size` metres.
    Patches {
        coverage: f32,
        size: f32,
    },
    /// Red channel of an image stretched over the terrain: white is grass. Cannot be saved.
    #[serde(skip)]
    Image(Handle<Image>),
    /// Any function returning 0 (bare) to 1 (grass). Cannot be saved.
    #[serde(skip)]
    Function(TerrainFunction),
}

impl PartialEq for HeightSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Flat, Self::Flat) => true,
            (
                Self::Hills {
                    amplitude: a,
                    wavelength: b,
                },
                Self::Hills {
                    amplitude: c,
                    wavelength: d,
                },
            )
            | (
                Self::Mountains {
                    amplitude: a,
                    wavelength: b,
                },
                Self::Mountains {
                    amplitude: c,
                    wavelength: d,
                },
            )
            | (
                Self::Islands {
                    amplitude: a,
                    wavelength: b,
                },
                Self::Islands {
                    amplitude: c,
                    wavelength: d,
                },
            ) => (a, b) == (c, d),
            (
                Self::Battlefield {
                    amplitude: a,
                    wavelength: b,
                    crater_radius: c,
                    trench_depth: d,
                    trench_spacing: e,
                },
                Self::Battlefield {
                    amplitude,
                    wavelength,
                    crater_radius,
                    trench_depth,
                    trench_spacing,
                },
            ) => {
                (a, b, c, d, e)
                    == (
                        amplitude,
                        wavelength,
                        crater_radius,
                        trench_depth,
                        trench_spacing,
                    )
            }
            (
                Self::Image {
                    image: a,
                    amplitude: b,
                },
                Self::Image {
                    image: c,
                    amplitude: d,
                },
            ) => (a, b) == (c, d),
            (Self::Function(a), Self::Function(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl PartialEq for GrassSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Nowhere, Self::Nowhere) | (Self::Everywhere, Self::Everywhere) => true,
            (
                Self::Paths {
                    width: a,
                    spacing: b,
                },
                Self::Paths {
                    width: c,
                    spacing: d,
                },
            )
            | (
                Self::Patches {
                    coverage: a,
                    size: b,
                },
                Self::Patches {
                    coverage: c,
                    size: d,
                },
            ) => (a, b) == (c, d),
            (Self::Image(a), Self::Image(b)) => a == b,
            (Self::Function(a), Self::Function(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl fmt::Debug for HeightSource {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Flat => "Flat",
            Self::Hills { .. } => "Hills",
            Self::Mountains { .. } => "Mountains",
            Self::Islands { .. } => "Islands",
            Self::Battlefield { .. } => "Battlefield",
            Self::Image { .. } => "Image",
            Self::Function(_) => "Function",
        })
    }
}

impl fmt::Debug for GrassSource {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Nowhere => "Nowhere",
            Self::Everywhere => "Everywhere",
            Self::Paths { .. } => "Paths",
            Self::Patches { .. } => "Patches",
            Self::Image(_) => "Image",
            Self::Function(_) => "Function",
        })
    }
}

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
    /// trees have one.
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
        use PlantMesh::{DeadTree, Design, Pine, SnowyPine, Tree};
        let tree = matches!(self.mesh, Design(_) | Tree | Pine | SnowyPine | DeadTree);
        self.shadows.unwrap_or(tree)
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
                Color::srgb_u8(0xA8, 0xA0, 0x96),
                Color::srgb_u8(0x98, 0x94, 0x90),
                Color::srgb_u8(0xB8, 0xAE, 0xA0),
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
