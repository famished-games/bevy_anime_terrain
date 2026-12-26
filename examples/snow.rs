//! Playing in the snow: `cargo run --release --example snow`
//!
//! The keys are written on the screen. Whoever walks, rolls or falls here only has a
//! `SnowTracker`; the snowballs call `SnowTracks` where they break.
//!
//! `SHOT=snow.png` walks, runs, jumps and throws by itself, then saves pictures: see
//! `common/mod.rs`. `COVER=1` puts a thin layer of snow on a meadow instead.

use std::{env, f32::consts::TAU, time::Duration};

use bevy::{input::mouse::AccumulatedMouseMotion, prelude::*, time::TimeUpdateStrategy};
use bevy_anime_terrain::{TerrainArt, prelude::*};

mod common;

const WALK: f32 = 3.2;
const RUN: f32 = 8.0;
const GRAVITY: f32 = 16.0;
/// Seconds of what happens by itself before the pictures.
const PLAYED: f32 = 7.35;

fn main() -> AppExit {
    let mut app = common::app("Snow");
    app.add_systems(Startup, setup)
        .add_systems(Update, (appear, act, walk, fly, roll, follow).chain());
    if common::pictures() {
        app.add_systems(First, play_then_stop.before(bevy::time::TimeSystems));
    } else {
        app.add_systems(Startup, write_help);
    }
    app.run()
}

#[derive(Component, Default)]
struct Walker {
    up: f32,
    in_the_air: bool,
    stride: f32,
}

#[derive(Component)]
struct Leg(f32);

/// What the walker is asked to do.
#[derive(Resource, Default)]
struct Wish {
    way: Vec2,
    run: bool,
    jump: bool,
    throw: bool,
    push: bool,
}

/// The camera, around the walker.
#[derive(Resource)]
struct Around {
    yaw: f32,
    pitch: f32,
}

/// Seconds since the terrain is there.
#[derive(Resource, Default)]
struct Played(f32);

#[derive(Component)]
struct Thrown(Vec3);

#[derive(Component)]
struct Rolling {
    velocity: Vec2,
    radius: f32,
}

#[derive(Resource)]
struct Things {
    /// Never twice the same.
    balls: [Handle<Mesh>; 4],
    snow: Handle<PackedSnowMaterial>,
    made: usize,
}

impl Things {
    fn ball(&mut self) -> (Mesh3d, MeshMaterial3d<PackedSnowMaterial>) {
        self.made += 1;
        let mesh = self.balls[self.made % self.balls.len()].clone();
        (Mesh3d(mesh), MeshMaterial3d(self.snow.clone()))
    }
}

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    shots: Option<ResMut<common::Shots>>,
) {
    let mut style = AnimeTerrainStyle {
        sun: Vec2::new(-50.0, 34.0),
        ..AnimeTerrainStyle::winter()
    };
    let mut terrain = AnimeTerrain {
        height: HeightSource::Hills {
            amplitude: 9.0,
            wavelength: 85.0,
        },
        bare_relief: 0.15,
        ..AnimeTerrain::winter()
    };
    // Room to run.
    for layer in &mut terrain.layers {
        match layer.mesh {
            PlantMesh::SnowyPine => layer.coverage = 0.22,
            PlantMesh::Rock => layer.density *= 0.3,
            _ => {}
        }
    }
    if env::var("COVER").is_ok() {
        style.snow_cover = 1.0;
        terrain.surfaces.snow_line = None;
        terrain
            .layers
            .retain(|layer| layer.mesh != PlantMesh::Grass);
    }
    commands.insert_resource(ClearColor(style.haze));
    commands.spawn((terrain, style));
    commands.spawn(common::sun(90.0));
    common::camera(&mut commands, &mut images, Transform::default());
    commands.init_resource::<Wish>();
    commands.init_resource::<Played>();
    commands.insert_resource(Around {
        yaw: 0.6,
        pitch: 0.42,
    });
    if let Some(mut shots) = shots {
        if common::filming() {
            return;
        }
        shots.or_else(|| {
            let view = |name: &str, [a, b, c, d, e, f]: [f32; 6]| {
                (name.to_string(), [Vec3::new(a, b, c), Vec3::new(d, e, f)])
            };
            vec![
                view("steps", [-3.0, 2.2, 6.5, -3.0, 0.6, 3.8]),
                view("furrow", [2.0, 7.0, 10.0, 4.5, 0.0, 2.0]),
                view("ball", [11.5, 1.2, 13.2, 14.4, -0.2, 9.8]),
                view("landing", [3.5, 4.2, -12.0, 5.6, 0.6, -16.4]),
            ]
        });
    }
}

/// Once there is a ground to stand on.
fn appear(
    mut commands: Commands,
    terrain: Query<(&TerrainData, &AnimeTerrainStyle), Added<TerrainData>>,
    art: Res<TerrainArt>,
    mut snow: ResMut<Assets<PackedSnowMaterial>>,
    walkers: Query<(), With<Walker>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some((data, style)) = terrain.iter().next().filter(|_| walkers.is_empty()) else {
        return;
    };
    commands.insert_resource(Things {
        balls: [1, 2, 3, 4].map(|seed| meshes.add(snowball_mesh(seed))),
        snow: snow.add(PackedSnowMaterial::new(style, data, &art)),
        made: 0,
    });
    let mut paint = |color: u32| {
        let [_, r, g, b] = color.to_be_bytes();
        materials.add(StandardMaterial {
            base_color: Color::srgb_u8(r, g, b),
            perceptual_roughness: 1.0,
            ..default()
        })
    };
    let (coat, scarf, skin, trousers) = (
        paint(0xC8402F),
        paint(0xF0B93A),
        paint(0xF1C29A),
        paint(0x34405C),
    );
    let body = meshes.add(Capsule3d::new(0.26, 0.42));
    let neck = meshes.add(Torus::new(0.1, 0.24));
    let head = meshes.add(Sphere::new(0.2));
    let hat = meshes.add(Sphere::new(0.215));
    let leg = meshes.add(Capsule3d::new(0.095, 0.5));
    let start = Vec2::new(-6.0, 4.0);
    let part = |mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>, y: f32| {
        (
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_xyz(0.0, y, 0.0),
        )
    };
    commands
        .spawn((
            Walker::default(),
            // All it takes to leave prints.
            SnowTracker::steps(),
            Transform::from_xyz(start.x, data.height_at(start), start.y),
            Visibility::default(),
        ))
        .with_children(|walker| {
            walker.spawn(part(&body, &coat, 1.08));
            walker.spawn(part(&neck, &scarf, 1.42));
            walker.spawn(part(&head, &skin, 1.62));
            walker.spawn((
                Mesh3d(hat.clone()),
                MeshMaterial3d(scarf.clone()),
                Transform::from_xyz(0.0, 1.7, 0.03).with_scale(Vec3::new(1.0, 0.75, 1.0)),
            ));
            for side in [-1.0, 1.0] {
                walker
                    .spawn((
                        Leg(side),
                        Transform::from_xyz(side * 0.13, 0.78, 0.0),
                        Visibility::default(),
                    ))
                    .with_child(part(&leg, &trousers, -0.36));
            }
        });
}

/// From the keys, or from a script for the pictures.
fn act(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    around: Res<Around>,
    time: Res<Time>,
    walkers: Query<(), With<Walker>>,
    mut played: ResMut<Played>,
    mut wish: ResMut<Wish>,
) {
    if walkers.is_empty() {
        return;
    }
    let before = played.0;
    played.0 += time.delta_secs();
    if common::pictures() {
        let t = played.0;
        let at = |moment: f32| before < moment && t >= moment;
        *wish = Wish {
            way: Vec2::from_angle(match t {
                ..2.6 => -0.5 + t * 0.35,
                _ => 0.4 - (t - 2.6) * 0.75,
            }),
            run: t > 2.6,
            jump: at(5.0),
            throw: [1.0, 1.7, 3.0].into_iter().any(at),
            push: at(0.4),
        };
        return;
    }
    let pressed = |codes: [KeyCode; 2]| f32::from(codes.iter().any(|&code| keys.pressed(code)));
    let ahead =
        pressed([KeyCode::KeyW, KeyCode::ArrowUp]) - pressed([KeyCode::KeyS, KeyCode::ArrowDown]);
    let right = pressed([KeyCode::KeyD, KeyCode::ArrowRight])
        - pressed([KeyCode::KeyA, KeyCode::ArrowLeft]);
    let (sin, cos) = around.yaw.sin_cos();
    *wish = Wish {
        way: (Vec2::new(-sin, -cos) * ahead + Vec2::new(cos, -sin) * right).normalize_or_zero(),
        run: keys.pressed(KeyCode::ShiftLeft),
        jump: keys.just_pressed(KeyCode::Space),
        throw: buttons.just_pressed(MouseButton::Left),
        push: keys.just_pressed(KeyCode::KeyB),
    };
}

fn walk(
    mut commands: Commands,
    time: Res<Time>,
    wish: Res<Wish>,
    things: Option<ResMut<Things>>,
    mut walker: Single<(&mut Transform, &mut Walker), Without<Leg>>,
    mut legs: Query<(&mut Transform, &Leg)>,
    terrain: Single<(&TerrainData, &SnowTracks)>,
) {
    let Some(mut things) = things else {
        return;
    };
    let (transform, walker) = &mut *walker;
    let (data, tracks) = *terrain;
    let seconds = time.delta_secs().min(0.05);
    let speed = if wish.run { RUN } else { WALK };
    let mut p = transform.translation.xz() + wish.way * speed * seconds;
    p = p.clamp(-data.size() * 0.5 + 1.0, data.size() * 0.5 - 1.0);
    // As deep as its own prints.
    let ground = data.height_at(p) - tracks.depth_at(p).min(0.15) * 0.6;
    let mut y = transform.translation.y;
    if wish.jump && !walker.in_the_air {
        (walker.up, walker.in_the_air) = (6.5, true);
    }
    if walker.in_the_air {
        walker.up -= GRAVITY * seconds;
        y += walker.up * seconds;
        walker.in_the_air = y > ground;
    }
    if !walker.in_the_air {
        y = ground;
    }
    transform.translation = Vec3::new(p.x, y, p.y);
    let ahead = Vec3::new(wish.way.x, 0.0, wish.way.y);
    if ahead != Vec3::ZERO {
        let turned = Transform::default().looking_to(ahead, Vec3::Y).rotation;
        transform.rotation = transform.rotation.slerp(turned, (seconds * 12.0).min(1.0));
        walker.stride += speed * seconds / if wish.run { 2.5 } else { 1.5 } * TAU;
    }
    for (mut leg, Leg(side)) in &mut legs {
        let swing = if walker.in_the_air {
            0.9
        } else {
            walker.stride.sin() * 0.55
        };
        let swing = if ahead == Vec3::ZERO { 0.0 } else { swing };
        leg.rotation = Quat::from_rotation_x(swing * side);
    }
    let forward = *transform.forward();
    if wish.throw {
        commands.spawn((
            Thrown(forward * 9.0 + Vec3::Y * 4.0),
            things.ball(),
            Transform::from_translation(transform.translation + Vec3::Y * 1.4 + forward * 0.4)
                .with_scale(Vec3::splat(0.13)),
        ));
    }
    if wish.push {
        let radius = 0.22;
        let at = transform.translation + forward * 1.2;
        commands.spawn((
            Rolling {
                velocity: forward.xz() * 5.0,
                radius,
            },
            SnowTracker {
                height: radius,
                ..SnowTracker::furrow(radius * 1.5)
            },
            things.ball(),
            Transform::from_xyz(at.x, data.height_at(at.xz()) + radius, at.z)
                .with_scale(Vec3::splat(radius)),
        ));
    }
}

/// How something round turns when it goes that far.
fn turned(moved: Vec2, radius: f32) -> Quat {
    let axis = Vec3::new(moved.y, 0.0, -moved.x).normalize_or(Vec3::X);
    Quat::from_axis_angle(axis, moved.length() / radius)
}

/// The snowballs, which break where they fall.
fn fly(
    mut commands: Commands,
    time: Res<Time>,
    mut balls: Query<(Entity, &mut Transform, &mut Thrown)>,
    terrain: Option<Single<(&TerrainData, &mut SnowTracks)>>,
) {
    let Some(mut terrain) = terrain else {
        return;
    };
    let (data, tracks) = &mut *terrain;
    let seconds = time.delta_secs();
    for (entity, mut transform, mut thrown) in &mut balls {
        thrown.0.y -= GRAVITY * seconds;
        transform.translation += thrown.0 * seconds;
        transform.rotate(turned(thrown.0.xz() * seconds, 0.4));
        let p = transform.translation;
        let ground = data.height_at(p.xz());
        if p.y < ground {
            tracks.press(p.xz(), 0.24, 0.16);
            let bounce = Vec3::new(thrown.0.x, 6.0, thrown.0.z) * 0.25;
            tracks.puff(p.with_y(ground + 0.05), bounce, 0.45);
            commands.entity(entity).despawn();
        }
    }
}

/// The large ones, which roll down the slopes and grow.
fn roll(
    time: Res<Time>,
    mut balls: Query<(&mut Transform, &mut Rolling, &mut SnowTracker)>,
    terrain: Option<Single<&TerrainData>>,
) {
    let Some(data) = terrain else {
        return;
    };
    let seconds = time.delta_secs().min(0.05);
    for (mut transform, mut ball, mut tracker) in &mut balls {
        let down = data.normal_at(transform.translation.xz()).xz() * GRAVITY * 0.6;
        let slowed = ball.velocity * (1.0 - 0.45 * seconds);
        ball.velocity = slowed + down * seconds;
        if ball.velocity.length() < 0.25 {
            continue;
        }
        let moved = ball.velocity * seconds;
        ball.radius = (ball.radius + moved.length() * 0.022).min(1.1);
        let p = transform.translation.xz() + moved;
        if !data.contains(p) {
            continue;
        }
        // It sinks a little.
        tracker.height = ball.radius * 0.8;
        tracker.depth = ball.radius * 0.35;
        tracker.track = SnowTrack::Furrow {
            width: ball.radius * 1.5,
        };
        transform.translation = Vec3::new(p.x, data.height_at(p) + ball.radius * 0.8, p.y);
        transform.rotate(turned(moved, ball.radius));
        transform.scale = Vec3::splat(ball.radius);
    }
}

fn follow(
    walker: Single<&Transform, (With<Walker>, Without<Camera3d>)>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mouse: Res<AccumulatedMouseMotion>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut around: ResMut<Around>,
    terrain: Single<&TerrainData>,
) {
    if common::pictures() && !common::filming() {
        return;
    }
    if buttons.pressed(MouseButton::Right) {
        around.yaw -= mouse.delta.x * 0.005;
        around.pitch = (around.pitch + mouse.delta.y * 0.004).clamp(0.05, 1.3);
    }
    let target = walker.translation + Vec3::Y * 1.1;
    let turn = Quat::from_euler(EulerRot::YXZ, around.yaw, -around.pitch, 0.0);
    let mut eye = target + turn * Vec3::Z * 6.5;
    eye.y = eye.y.max(terrain.height_at(eye.xz()) + 0.4);
    **camera = Transform::from_translation(eye).looking_at(target, Vec3::Y);
}

/// Time only goes on until everything has happened.
fn play_then_stop(
    played: Option<Res<Played>>,
    walkers: Query<(), With<Walker>>,
    mut strategy: ResMut<TimeUpdateStrategy>,
    mut shots: ResMut<common::Shots>,
) {
    if common::filming() {
        if walkers.is_empty() {
            shots.wait();
        }
        return;
    }
    let playing = !walkers.is_empty() && played.is_some_and(|played| played.0 < PLAYED);
    if playing || walkers.is_empty() {
        shots.wait();
    }
    let step = if playing { 1.0 / 60.0 } else { 0.0 };
    *strategy = TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(step));
}

fn write_help(mut commands: Commands) {
    commands.spawn((
        Text::new(
            "WASD (ZQSD), arrows: walk    Shift: run    Space: jump\n\
             Left click: throw a snowball    B: push one, which grows down the slopes\n\
             Right drag: turn the camera",
        ),
        TextColor(Color::srgb(0.15, 0.2, 0.35)),
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(10),
            ..default()
        },
    ));
}
