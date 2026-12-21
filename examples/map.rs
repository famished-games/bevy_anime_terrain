//! Shows a map saved by the editor: `cargo run --example map`, or with the name of
//! another map in `assets/maps`: `cargo run --example map -- arboretum`, `-- stelvio`, `-- galibier` once imported, `-- falaises`.
//!
//! The camera turns slowly around the map. The sun, the sky and the shafts of sunlight
//! follow the style saved with the map. With `SHOT=file.png` in the environment, saves
//! one picture and quits. `VIEW="x y z tx ty tz"` puts the camera at a point, looking at
//! another, in metres from the centre of the map.

use std::env;

use bevy::{
    core_pipeline::tonemapping::Tonemapping,
    light::CascadeShadowConfigBuilder,
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};
use bevy_anime_terrain::prelude::*;

/// Where the camera turns, for each map: around what, how far, how high, and where it
/// starts, in degrees. The maps that come with the crate look towards the sun at first,
/// to show their shafts of sunlight against it.
struct View {
    target: Vec3,
    distance: f32,
    height: f32,
    start: f32,
}

fn view(map: &str) -> View {
    match map {
        "arboretum" => View {
            target: Vec3::new(5.0, 6.0, 0.0),
            distance: 80.0,
            height: 16.0,
            start: 125.0,
        },
        // Over the downs, along the white cliffs.
        "falaises" => View {
            target: Vec3::new(-90.0, 25.0, -40.0),
            distance: 330.0,
            height: 110.0,
            start: 140.0,
        },
        // Around the pass, over its tunnel.
        "galibier" => View {
            target: Vec3::new(20.0, 300.0, -40.0),
            distance: 650.0,
            height: 260.0,
            start: 140.0,
        },
        "stelvio" => View {
            target: Vec3::new(0.0, 250.0, 0.0),
            distance: 1900.0,
            height: 700.0,
            start: 125.0,
        },
        _ => View {
            target: Vec3::new(0.0, 6.0, 0.0),
            distance: 60.0,
            height: 9.0,
            start: 125.0,
        },
    }
}

#[derive(Resource)]
struct Map(String);

#[derive(Component)]
struct Turning(f32);

fn main() {
    let map = env::args().nth(1).unwrap_or_else(|| "example".into());
    App::new()
        .add_plugins((DefaultPlugins, AnimeTerrainPlugin))
        .insert_resource(ClearColor(AnimeTerrainStyle::default().haze))
        .insert_resource(Map(map))
        .add_systems(Startup, setup)
        .add_systems(Update, (turn, shoot))
        .run();
}

fn setup(mut commands: Commands, asset_server: Res<AssetServer>, map: Res<Map>) {
    commands.spawn(TerrainScene(
        asset_server.load(format!("maps/{}.terrain", map.0)),
    ));
    let view = view(&map.0);
    commands.spawn((
        Camera3d::default(),
        Tonemapping::Linear,
        StyledView::default(),
        AmbientLight {
            brightness: 900.0,
            ..default()
        },
        Turning(view.start.to_radians()),
        Transform::default(),
    ));
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            illuminance: 6000.0,
            ..default()
        },
        CascadeShadowConfigBuilder {
            maximum_distance: view.distance * 1.5,
            ..default()
        }
        .build(),
        StyledSun,
    ));
}

fn turn(mut camera: Single<(&mut Transform, &mut Turning)>, map: Res<Map>, time: Res<Time>) {
    let (transform, turning) = &mut *camera;
    // Still for a picture.
    if env::var("SHOT").is_err() {
        turning.0 += time.delta_secs() * 0.04;
    }
    if let Some([eye, target]) = chosen_view() {
        **transform = Transform::from_translation(eye).looking_at(target, Vec3::Y);
        return;
    }
    let view = view(&map.0);
    let around = Vec3::new(turning.0.sin(), 0.0, turning.0.cos()) * view.distance;
    let eye = view.target + around + Vec3::Y * view.height;
    **transform = Transform::from_translation(eye).looking_at(view.target, Vec3::Y);
}

/// The camera and what it looks at, from `VIEW`.
fn chosen_view() -> Option<[Vec3; 2]> {
    let text = env::var("VIEW").ok()?;
    let numbers: Vec<f32> = text
        .split([' ', ','])
        .filter_map(|n| n.parse().ok())
        .collect();
    let [x, y, z, tx, ty, tz] = numbers[..] else {
        return None;
    };
    Some([Vec3::new(x, y, z), Vec3::new(tx, ty, tz)])
}

/// Once the terrain has been built and its plants placed.
fn shoot(
    mut commands: Commands,
    built: Query<(), With<TerrainData>>,
    mut frames: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = env::var("SHOT") else {
        return;
    };
    if built.is_empty() {
        return;
    }
    *frames += 1;
    if *frames == 240 {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
    } else if *frames == 270 {
        exit.write(AppExit::Success);
    }
}
