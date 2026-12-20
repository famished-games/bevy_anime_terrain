//! Shows a map saved by the editor: `cargo run --example map`.

use bevy::{core_pipeline::tonemapping::Tonemapping, prelude::*};
use bevy_anime_terrain::prelude::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, AnimeTerrainPlugin))
        .insert_resource(ClearColor(AnimeTerrainStyle::default().haze))
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.spawn(TerrainScene(asset_server.load("maps/example.terrain")));
    commands.spawn((
        Camera3d::default(),
        Tonemapping::Linear,
        Transform::from_xyz(30.0, 45.0, 80.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-6.0, 6.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}
