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
mod broad;
mod cull;
mod data;
mod edits;
mod file;
mod generate;
mod ground;
mod horizon;
mod inspect;
mod landforms;
mod layers;
mod light;
mod material;
#[cfg(test)]
mod mirrors;
mod noise;
mod packed_snow;
mod pictures;
mod plants;
mod props;
mod quality;
mod recipe;
mod repair;
mod road_mesh;
mod road_plan;
mod roads;
mod shafts;
mod site;
mod sky;
mod snow;
#[cfg(test)]
mod state_tests;
mod structures;
mod style;
mod surroundings;
mod trees;
mod upload;
mod weather;

use bevy::{
    asset::embedded_asset, platform::collections::HashMap, prelude::*, shader::load_shader_library,
    transform::TransformSystems,
};

pub use art::TerrainArt;
pub use data::TerrainData;
pub use edits::{EditGrid, EditValue, Surface, SurfaceWeights, blend_surface, brush_falloff};
pub use file::{TerrainFile, TerrainFileError, TerrainScene};
pub use horizon::Horizon;
pub use inspect::TerrainView;
pub use landforms::{Landform, LandformKind};
pub use layers::{Habitat, PlantMesh, ScatterLayer, Shading};
pub use light::{StyledSun, StyledView};
pub use material::{GroundMaterial, StyleUniform};
pub use noise::{fbm, noise};
pub use packed_snow::{PackedSnowMaterial, snowball_mesh};
pub use pictures::draw_plant;
pub use props::Prop;
pub use quality::TerrainQuality;
pub use recipe::{AnimeTerrain, GrassSource, HeightSource, SurfaceRules, TerrainFunction};
pub use road_mesh::RoadMaterial;
pub use road_plan::{PlanHit, PlanNode, PlanNodeKind, PlanRoad, RoadPlan};
pub use roads::{CenterLine, GuardRails, RoadEnd, RoadNetwork, RoadPen, RoadProfile, Structure};
pub use shafts::LightShaft;
pub use snow::{SnowTrack, SnowTracker, SnowTracks};
pub use style::AnimeTerrainStyle;
pub use trees::{Crown, TreeDesign, TreeDetail};

pub mod prelude {
    pub use crate::{
        AnimeTerrain, AnimeTerrainPlugin, AnimeTerrainStyle, CenterLine, GrassSource, GuardRails,
        Habitat, HeightSource, Horizon, Landform, LandformKind, LightShaft, PackedSnowMaterial,
        PlantMesh, Prop, RoadEnd, RoadNetwork, RoadPlan, RoadProfile, ScatterLayer, Shading,
        SnowTrack, SnowTracker, SnowTracks, StyledSun, StyledView, Surface, SurfaceRules,
        TerrainData, TerrainFile, TerrainQuality, TerrainScene, TerrainView, TreeDesign,
        snowball_mesh,
    };
}

pub struct AnimeTerrainPlugin;

impl Plugin for AnimeTerrainPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "shaders/common.wesl");
        load_shader_library!(app, "shaders/strokes.wesl");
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
        embedded_asset!(app, "shaders/enlarge.wesl");
        embedded_asset!(app, "shaders/fall.wesl");
        embedded_asset!(app, "shaders/shafts.wesl");
        embedded_asset!(app, "shaders/powder.wesl");
        embedded_asset!(app, "shaders/packed_snow.wesl");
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
            MaterialPlugin::<shafts::ShaftMaterial>::default(),
            MaterialPlugin::<snow::PowderMaterial>::default(),
            MaterialPlugin::<packed_snow::PackedSnowMaterial>::default(),
            MaterialPlugin::<inspect::InspectMaterial>::default(),
            cull::plugin,
            light::plugin,
            quality::plugin,
            upload::plugin,
        ))
        .init_resource::<BuiltinPlants>()
        .init_resource::<TerrainView>()
        .init_resource::<TerrainArt>()
        .init_resource::<shafts::ShaftMesh>()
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
                    quality::apply,
                    props::place_props,
                    shafts::place_shafts,
                ),
                ground::refine_ground,
                surroundings::refresh,
            )
                .chain()
                .before(TransformSystems::Propagate),
        )
        .add_systems(
            PostUpdate,
            (snow::leave_tracks, snow::show_tracks, snow::blow_powder)
                .chain()
                .after(TransformSystems::Propagate),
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
