//! Shows a map saved by the editor: `cargo run --example map`, or with the name of
//! another map in `assets/maps`: `cargo run --example map -- arboretum`, `-- stelvio`, `-- galibier` once imported, `-- falaises`.
//!
//! The camera turns slowly around the map. The sun, the sky and the shafts of sunlight
//! follow the style saved with the map. See `common/mod.rs` to take pictures instead.

use bevy::prelude::*;
use bevy_anime_terrain::prelude::*;

mod common;

/// Where the camera turns, for each map: around what, how far, how high, and where it
/// starts, in degrees. The maps that come with the crate look towards the sun at first,
/// to show their shafts of sunlight against it.
struct View {
    target: Vec3,
    distance: f32,
    height: f32,
    start: f32,
}

impl View {
    /// Where the camera is, once it has turned this much.
    fn from(&self, turned: f32) -> Vec3 {
        let around = Vec3::new(turned.sin(), 0.0, turned.cos()) * self.distance;
        self.target + around + Vec3::Y * self.height
    }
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

fn main() -> AppExit {
    let map = std::env::args().nth(1).unwrap_or_else(|| "example".into());
    common::app("bevy_anime_terrain")
        .insert_resource(ClearColor(AnimeTerrainStyle::default().haze))
        .insert_resource(Map(map))
        .add_systems(Startup, setup)
        .add_systems(Update, turn)
        .run()
}

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    asset_server: Res<AssetServer>,
    map: Res<Map>,
    shots: Option<ResMut<common::Shots>>,
) {
    commands.spawn(TerrainScene(
        asset_server.load(format!("maps/{}.terrain", map.0)),
    ));
    let view = view(&map.0);
    let start = view.start.to_radians();
    if let Some(mut shots) = shots {
        shots.or_else(|| vec![(String::new(), [view.from(start), view.target])]);
    }
    let camera = common::camera(&mut commands, &mut images, Transform::default());
    commands.entity(camera).insert(Turning(start));
    commands.spawn(common::sun(view.distance * 1.5));
}

fn turn(mut camera: Single<(&mut Transform, &mut Turning)>, map: Res<Map>, time: Res<Time>) {
    // Still for a picture.
    if common::pictures() {
        return;
    }
    let (transform, turning) = &mut *camera;
    turning.0 += time.delta_secs() * 0.04;
    let [eye, target] = common::views().first().map_or_else(
        || {
            let view = view(&map.0);
            [view.from(turning.0), view.target]
        },
        |(_, view)| *view,
    );
    **transform = Transform::from_translation(eye).looking_at(target, Vec3::Y);
}
