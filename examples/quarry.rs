//! The quarry: every ground of the plugin side by side, among the grass, the bushes and the
//! pines, to judge the paintings without playing.
//!
//! From left to right: a sheer wall, ledges, then a bare slope, with snow above it. Before
//! them, boulders on the grass, a path of dirt, and a pond in the sand. The sun comes from
//! the left, from behind the camera.
//!
//! `cargo run --release --example quarry` opens a window, the camera going from one view to
//! the next. `SHOT=quarry.png` saves them all instead, or only `ONLY=wall,near`: see
//! [`VIEWS`], and `common/mod.rs` for the rest. `STYLE=alpine` takes the colours of another
//! style.

use std::{env, sync::Arc};

use bevy::prelude::*;
use bevy_anime_terrain::{
    Crown, EditGrid, SurfaceWeights, blend_surface, brush_falloff, noise, prelude::*,
};

mod common;

/// What to look at, from where.
const VIEWS: [(&str, [f32; 6]); 10] = [
    ("wide", [-4.0, 13.0, 58.0, -2.0, 6.0, -10.0]),
    ("wall", [-46.0, 3.2, 17.0, -38.0, 8.5, -14.0]),
    ("near", [-31.0, 3.4, -3.5, -36.0, 4.2, -14.0]),
    ("ledges", [-6.0, 5.0, 19.0, -5.0, 8.0, -14.0]),
    ("slope", [32.0, 5.0, 24.0, 37.0, 8.0, -14.0]),
    ("boulders", [-13.0, 2.6, 23.5, -12.0, 0.7, 14.0]),
    ("ground", [15.0, 5.5, 37.0, 21.0, 0.0, 20.0]),
    ("snow", [22.0, 24.0, -22.0, 40.0, 16.0, -46.0]),
    ("above", [0.0, 62.0, 48.0, 0.0, 0.0, -2.0]),
    ("far", [60.0, 46.0, 260.0, 0.0, 8.0, 0.0]),
];
/// Seconds spent on each, in the window.
const STAY: f32 = 9.0;

fn main() -> AppExit {
    common::app("bevy_anime_terrain")
        .add_systems(Startup, setup)
        .add_systems(Update, visit)
        .run()
}

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    shots: Option<ResMut<common::Shots>>,
) {
    let style = match env::var("STYLE").as_deref() {
        Ok("sunny") => AnimeTerrainStyle::sunny(),
        Ok("autumn") => AnimeTerrainStyle::autumn(),
        Ok("alpine") => AnimeTerrainStyle::alpine(),
        Ok("coast") => AnimeTerrainStyle::coast(),
        Ok("winter") => AnimeTerrainStyle::winter(),
        _ => AnimeTerrainStyle::meadow(),
    };
    commands.insert_resource(ClearColor(style.haze));
    let haze_range = Vec2::new(200.0, 900.0);
    commands.spawn((
        terrain(),
        AnimeTerrainStyle {
            haze_range,
            ..style
        },
    ));
    commands.spawn(common::sun(160.0));
    common::camera(&mut commands, &mut images, Transform::default());
    if let Some(mut shots) = shots {
        shots.or_else(|| {
            let only = env::var("ONLY").unwrap_or_default();
            VIEWS
                .into_iter()
                .filter(|(name, _)| only.is_empty() || only.split(',').any(|o| o == *name))
                .map(|(name, view)| (name.to_string(), place(view)))
                .collect()
        });
    }
}

fn place([x, y, z, tx, ty, tz]: [f32; 6]) -> common::View {
    [Vec3::new(x, y, z), Vec3::new(tx, ty, tz)]
}

/// In the window, from one view to the next.
fn visit(mut camera: Single<&mut Transform, With<Camera3d>>, time: Res<Time>) {
    if common::pictures() {
        return;
    }
    let at = time.elapsed_secs() / STAY;
    let [from, to] = [0, 1].map(|next| place(VIEWS[(at as usize + next) % VIEWS.len()].1));
    let t = smooth(0.7, 1.0, at.fract());
    **camera = Transform::from_translation(from[0].lerp(to[0], t))
        .looking_at(from[1].lerp(to[1], t), Vec3::Y);
}

fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A plain, then the rock behind it.
fn height(p: Vec2) -> f32 {
    let plain = noise(p / 31.0, 1) * 0.7 - 1.7 * smooth(9.0, 2.0, p.distance(POND));
    // Its foot wanders.
    let foot =
        -11.0 + noise(Vec2::new(p.x / 19.0, 0.5), 3) * 5.0 + noise(p / Vec2::new(5.0, 9.0), 4);
    let behind = foot - p.y;
    let top = 17.0 + noise(Vec2::new(p.x / 26.0, 7.5), 5) * 4.0 + noise(p / 21.0, 6) * 1.2;
    let up = |run: f32| (behind / run).clamp(0.0, 1.0);
    let wall = smooth(0.0, 1.0, up(6.0));
    let steps = up(15.0) * 3.0;
    let ledges = (steps.floor() + smooth(0.0, 0.42, steps.fract())) / 3.0;
    let slope = up(20.0) + noise(p / 6.0, 8) * 0.05 * smooth(0.0, 0.2, up(20.0));
    let rock = wall
        .lerp(ledges.min(1.0), smooth(-26.0, -20.0, p.x))
        .lerp(slope, smooth(11.0, 19.0, p.x));
    plain + top * rock
}

const POND: Vec2 = Vec2::new(27.0, 19.0);

fn terrain() -> AnimeTerrain {
    let mut paint = EditGrid::<SurfaceWeights>::new(0.5);
    let mut cover = |center: Vec2, radius: f32, surface: Surface| {
        for (cell, p) in paint.around(center, radius) {
            let away = p.distance(center) + noise(p / 4.0, 9) * radius * 0.2;
            let amount = brush_falloff(away, radius, 0.3);
            paint.set(cell, blend_surface(paint.get(cell), Some(surface), amount));
        }
    };
    cover(POND, 15.0, Surface::Sand);
    cover(Vec2::new(44.0, -48.0), 26.0, Surface::Snow);
    cover(Vec2::new(18.0, -52.0), 20.0, Surface::Snow);

    AnimeTerrain {
        size: Vec2::splat(140.0),
        seed: 9,
        height: HeightSource::Function(Arc::new(height)),
        grass: GrassSource::Function(Arc::new(|p| {
            // A path, from the camera to the foot of the ledges.
            let middle = 4.0 + (p.y * 0.09).sin() * 5.0;
            let bare = smooth(2.1, 1.1, (p.x - middle).abs()) * smooth(-9.0, -5.0, p.y);
            1.0 - bare
        })),
        surfaces: SurfaceRules {
            rock_slope: Some(0.68),
            ..default()
        },
        max_grass_slope: 0.75,
        paint,
        water_level: Some(-1.0),
        layers: vec![
            ScatterLayer {
                density: 18.0,
                height: 0.42,
                ..default()
            },
            ScatterLayer::flowers(),
            around(
                &[(Vec2::new(-12.0, 13.0), 4.5), (Vec2::new(36.0, 6.0), 6.0)],
                0.16,
                ScatterLayer {
                    size_variation: 0.6,
                    height: 1.5,
                    width: 1.6,
                    ..ScatterLayer::rocks()
                },
            ),
            around(
                &[
                    (Vec2::new(-19.0, 11.0), 1.6),
                    (Vec2::new(12.0, 6.0), 2.0),
                    (Vec2::new(-27.0, 24.0), 2.0),
                    (Vec2::new(39.0, 27.0), 2.0),
                ],
                0.35,
                ScatterLayer {
                    tints: [0x2F6E3C, 0x3B7D40, 0x2A6438].map(hex),
                    center: hex(0x6A4C3A),
                    ..ScatterLayer::tree(BUSH)
                },
            ),
            around(
                &[
                    (Vec2::new(-46.0, -34.0), 16.0),
                    (Vec2::new(-2.0, -46.0), 12.0),
                    (Vec2::new(56.0, 26.0), 12.0),
                ],
                0.035,
                ScatterLayer::spruces(),
            ),
        ],
        cell_size: 0.5,
        map_texel: 0.2,
        chunk_size: 14.0,
        ..default()
    }
}

const BUSH: TreeDesign = TreeDesign {
    crown: Crown::Round,
    height: 1.8,
    trunk: 0.1,
    trunk_radius: 0.08,
    lean: 0.2,
    width: 2.6,
    widest: 0.3,
    clumps: 7,
    clump_size: 0.6,
    roughness: 0.4,
    leaves: 0.8,
    seed: 2,
};

/// A layer which only grows within these circles.
fn around(places: &[(Vec2, f32)], density: f32, layer: ScatterLayer) -> ScatterLayer {
    let mut painted = EditGrid::new(0.5);
    for (center, radius) in places {
        for (cell, _) in painted.around(*center, *radius) {
            painted.set(cell, 127);
        }
    }
    ScatterLayer {
        density,
        coverage: 0.0,
        painted,
        ..layer
    }
}

fn hex(color: u32) -> Color {
    let [_, r, g, b] = color.to_be_bytes();
    Color::srgb_u8(r, g, b)
}
