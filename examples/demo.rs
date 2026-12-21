//! Interactive demo: `cargo run --example demo`
//!
//! With `SHOT=file.png` in the environment, saves one picture and quits.
//! `VIEW=x,y,z,tx,ty,tz` places the camera, `SCENE=0..9` picks the scene,
//! `SIZE=1000` sets the side of the terrain in metres and `PAINT=1` digs a ring, to
//! check painting without a mouse. `SUN=-3` sets the height of the sun, in degrees.
//! `PREPASS=1` gives the camera depth, normal and motion prepasses, and ambient occlusion
//! read from them.

use std::env;

use bevy::{
    core_pipeline::{
        prepass::{DepthPrepass, MotionVectorPrepass, NormalPrepass},
        tonemapping::Tonemapping,
    },
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    light::CascadeShadowConfigBuilder,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    window::PresentMode,
};
use bevy_anime_terrain::prelude::*;

type Scene = (fn() -> AnimeTerrain, fn() -> AnimeTerrainStyle);

const SCENES: [Scene; 10] = [
    (AnimeTerrain::default, AnimeTerrainStyle::meadow),
    (AnimeTerrain::default, AnimeTerrainStyle::sunny),
    (AnimeTerrain::default, AnimeTerrainStyle::autumn),
    (AnimeTerrain::poppy_field, AnimeTerrainStyle::poppies),
    (AnimeTerrain::battlefield, AnimeTerrainStyle::battlefield),
    (roads, AnimeTerrainStyle::meadow),
    (AnimeTerrain::mountains, AnimeTerrainStyle::alpine),
    (AnimeTerrain::islands, AnimeTerrainStyle::coast),
    (AnimeTerrain::winter, AnimeTerrainStyle::winter),
    (bridges, AnimeTerrainStyle::sunny),
];
const ROADS: usize = 5;
/// The first scenes share their terrain, and only differ by their style.
const MEADOWS: usize = 3;

/// Sides of the terrain, in metres, that the G key goes through.
const SIZES: [f32; 3] = [100.0, 1000.0, 3000.0];

/// Every piece of road there is, on a terrain of at least 260 m.
fn roads() -> AnimeTerrain {
    let (country, street) = (RoadProfile::country(), RoadProfile::street());
    let mut roads = RoadNetwork::default();

    // In from the west, winding through the hills, to a roundabout.
    let west = RoadEnd::new(Vec2::new(-130.0, 30.0), Vec2::X, country);
    let [north, east, south] = roads
        .road(west)
        .straight(18.0)
        .left(50.0, 30.0)
        .right(50.0, 30.0)
        .straight(10.0)
        .roundabout(16.0, [-90.0, 0.0, 90.0]);

    // The town: a street, a crossroads, a T junction.
    let [up, ahead, down] = roads
        .road(east.with_profile(street))
        .straight(34.0)
        .crossroads();
    let [up_left, up_right] = roads.road(up).straight(40.0).t_junction();
    roads
        .road(up_right)
        .straight(16.0)
        .right(60.0, 14.0)
        .dead_end(8.0);
    // Back to the roundabout.
    roads.road(north).connect(up_left.with_profile(country));

    // An avenue to the east, with a narrow lane on its right.
    let [on, side] = roads
        .road(ahead.with_profile(RoadProfile::avenue()))
        .straight(34.0)
        .side_road_right();
    roads.road(on).straight(60.0);
    roads
        .road(side.with_profile(RoadProfile::lane()))
        .straight(10.0)
        .left(40.0, 25.0)
        .straight(60.0);

    // A fork, whose branches come back to the crossroads and leave the map.
    let [out, back] = roads
        .road(south)
        .straight(12.0)
        .left(30.0, 40.0)
        .junction([25.0, -35.0]);
    roads.road(out).straight(80.0);
    roads.road(back).connect(down.with_profile(country));

    AnimeTerrain {
        grass: GrassSource::Everywhere,
        roads,
        ..default()
    }
}

/// A river in a valley, then a ridge: a bridge, a tunnel, and a road that crosses the
/// river on a bridge of its own.
fn bridges() -> AnimeTerrain {
    let country = RoadProfile::country();
    let mut roads = RoadNetwork::default();
    let west = RoadEnd::new(Vec2::new(-128.0, 0.0), Vec2::X, country);
    roads
        .road(west)
        .straight(53.0)
        .bridge(|bridge| bridge.straight(70.0))
        .straight(25.0)
        .tunnel(|tunnel| tunnel.straight(40.0).left(20.0, 120.0))
        .straight(40.0);
    // Over the water only: the bridge comes by itself.
    let north = RoadEnd::new(Vec2::new(-128.0, 70.0), Vec2::X, RoadProfile::lane());
    roads.road(north).straight(110.0);

    let height = |p: Vec2| {
        let valley = 10.0 * (1.0 - smoothstep(12.0, 28.0, (p.x + 40.0).abs()));
        let ridge = 30.0 * (1.0 - smoothstep(8.0, 50.0, (p.x - 62.0).abs()));
        let hills = (p.x * 0.05).sin() * (p.y * 0.04).cos() * 1.5;
        4.0 - valley + ridge + hills
    };
    AnimeTerrain {
        size: Vec2::splat(260.0),
        height: HeightSource::Function(std::sync::Arc::new(height)),
        water_level: Some(-2.0),
        grass: GrassSource::Everywhere,
        roads,
        ..default()
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Resource)]
struct CurrentScene {
    index: usize,
    size: f32,
}

impl CurrentScene {
    fn terrain(&self) -> AnimeTerrain {
        let scene = SCENES[self.index].0();
        // Mountains and islands need their room.
        let least = if self.index == ROADS {
            260.0
        } else {
            scene.size.x
        };
        let mut light_shafts = scene.light_shafts.clone();
        if self.index < MEADOWS {
            // Sunlight through a gap, by the cube.
            light_shafts.extend([
                LightShaft::new(Vec2::new(-2.0, 2.0)),
                LightShaft {
                    radius: 2.5,
                    length: 22.0,
                    seed: 1,
                    ..LightShaft::new(Vec2::new(9.0, -4.0))
                },
            ]);
        }
        AnimeTerrain {
            size: Vec2::splat(self.size.max(least)),
            light_shafts,
            ..scene
        }
    }

    fn style(&self) -> AnimeTerrainStyle {
        let mut style = SCENES[self.index].1();
        // See further on large terrains, except in the fog of the battlefield.
        if self.index == ROADS || self.size > SIZES[0] && self.index <= MEADOWS {
            style.haze_range *= 3.0;
        }
        style
    }
}

fn main() {
    let shot = env::var("SHOT").ok();
    let window = Window {
        title: "bevy_anime_terrain".into(),
        resolution: (1280, 720).into(),
        present_mode: if shot.is_some() {
            PresentMode::AutoNoVsync
        } else {
            PresentMode::AutoVsync
        },
        ..default()
    };
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(window),
            ..default()
        }),
        FrameTimeDiagnosticsPlugin::default(),
        AnimeTerrainPlugin,
    ))
    .add_systems(Startup, setup)
    .add_systems(Update, (walk, orbit, paint, keys, place_cube, show_fps))
    .add_systems(
        PostUpdate,
        add_prepass.run_if(resource_exists::<PrepassCheck>),
    );
    if let Some(path) = shot {
        app.insert_resource(Shot(path))
            .add_systems(Update, take_shot);
    }
    app.run();
}

#[derive(Component)]
struct Orbit {
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
}

impl Orbit {
    fn looking(eye: Vec3, target: Vec3) -> Self {
        let d = eye - target;
        let distance = d.length();
        Self {
            target,
            distance,
            yaw: d.x.atan2(d.z),
            pitch: (d.y / distance).asin(),
        }
    }
}

#[derive(Component)]
struct Cube;

#[derive(Component)]
struct Fps;

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let scene = env::var("SCENE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
        % SCENES.len();
    let size = env::var("SIZE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(SIZES[0]);
    let current = CurrentScene { index: scene, size };
    commands.insert_resource(ClearColor(current.style().haze));
    let mut style = current.style();
    if let Some(height) = env::var("SUN").ok().and_then(|s| s.parse().ok()) {
        style.sun.y = height;
    }
    commands.spawn((current.terrain(), style));
    commands.insert_resource(current);

    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            illuminance: 6000.0,
            ..default()
        },
        CascadeShadowConfigBuilder {
            maximum_distance: 120.0,
            ..default()
        }
        .build(),
        StyledSun,
    ));
    commands.spawn((
        Cube,
        Mesh3d(meshes.add(Cuboid::from_length(2.5))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb_u8(0xF0, 0xB4, 0x36),
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            ..default()
        })),
        if scene < MEADOWS {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        },
        Transform::from_xyz(5.0, 0.0, 6.0).with_rotation(Quat::from_rotation_y(0.5)),
    ));

    let view: Vec<f32> = env::var("VIEW")
        .map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect())
        .unwrap_or_default();
    let orbit = match view[..] {
        [x, y, z, tx, ty, tz] => Orbit::looking(Vec3::new(x, y, z), Vec3::new(tx, ty, tz)),
        _ => Orbit::looking(Vec3::new(14.0, 12.0, 24.0), Vec3::ZERO),
    };
    commands.spawn((
        Camera3d::default(),
        Tonemapping::Linear,
        StyledView::default(),
        AmbientLight {
            brightness: 900.0,
            ..default()
        },
        orbit,
    ));
    if env::var("PREPASS").is_ok() {
        commands.insert_resource(PrepassCheck);
    }

    if env::var("SHOT").is_err() {
        commands.spawn((
            Text::new(
                "Left click: grow grass    Shift + left click: dig a path\n\
                 Right drag: orbit    Middle drag, arrows: move    Wheel: zoom\n\
                 1 2 3: meadows    4: poppies    5: battlefield\n\
                 6: roads    7: mountains    8: islands    9: winter    0: bridges and tunnels\n\
                 R: new terrain    G: size of the terrain (100 m, 1 km, 3 km)",
            ),
            Node {
                position_type: PositionType::Absolute,
                top: px(10),
                left: px(10),
                ..default()
            },
        ));
        commands.spawn((
            Fps,
            Text::default(),
            Node {
                position_type: PositionType::Absolute,
                top: px(10),
                right: px(10),
                ..default()
            },
        ));
    }
}

/// Moves the target of the camera with the arrows, along the ground.
fn walk(
    mut orbit: Single<&mut Orbit>,
    keyboard: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    terrain: Option<Single<&TerrainData>>,
) {
    let axis = |plus, minus| f32::from(keyboard.pressed(plus)) - f32::from(keyboard.pressed(minus));
    let step = Vec3::new(
        axis(KeyCode::ArrowRight, KeyCode::ArrowLeft),
        0.0,
        axis(KeyCode::ArrowDown, KeyCode::ArrowUp),
    );
    let Some(terrain) = terrain else { return };
    if step == Vec3::ZERO {
        return;
    }
    let speed = orbit.distance * 1.5 * time.delta_secs();
    let turn = Quat::from_rotation_y(orbit.yaw);
    orbit.target += turn * step.normalize() * speed;
    orbit.target.y = terrain.height_at(orbit.target.xz());
}

fn orbit(
    camera: Single<(&mut Orbit, &mut Transform)>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
) {
    let (mut orbit, mut transform) = camera.into_inner();
    if buttons.pressed(MouseButton::Right) {
        orbit.yaw -= motion.delta.x * 0.005;
        orbit.pitch = (orbit.pitch + motion.delta.y * 0.005).clamp(0.03, 1.5);
    }
    if buttons.pressed(MouseButton::Middle) {
        let turn = Quat::from_rotation_y(orbit.yaw);
        let step = orbit.distance * 0.0015;
        orbit.target += turn * Vec3::new(-motion.delta.x, 0.0, -motion.delta.y) * step;
    }
    let zoom = 1.0 - scroll.delta.y.clamp(-3.0, 3.0) * 0.1;
    orbit.distance = (orbit.distance * zoom).clamp(2.0, 200.0);
    let rotation = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -orbit.pitch, 0.0);
    *transform = Transform::from_translation(orbit.target + rotation * Vec3::Z * orbit.distance)
        .with_rotation(rotation);
}

fn paint(
    buttons: Res<ButtonInput<MouseButton>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform)>,
    terrain: Single<(&mut TerrainData, &GlobalTransform)>,
) {
    if !buttons.pressed(MouseButton::Left) {
        return;
    }
    let (camera, view) = *camera;
    let (mut data, transform) = terrain.into_inner();
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(view, cursor) else {
        return;
    };
    let to_local = transform.affine().inverse();
    let Ok(direction) = Dir3::new(to_local.transform_vector3(*ray.direction)) else {
        return;
    };
    let local = Ray3d::new(to_local.transform_point3(ray.origin), direction);
    if let Some(hit) = data.raycast(local, 400.0) {
        let sign = if keyboard.pressed(KeyCode::ShiftLeft) {
            -1.0
        } else {
            1.0
        };
        data.paint(hit.xz(), 2.0, sign * 5.0 * time.delta_secs());
    }
}

fn keys(
    keyboard: Res<ButtonInput<KeyCode>>,
    terrain: Single<(&mut AnimeTerrain, &mut AnimeTerrainStyle)>,
    mut sky: ResMut<ClearColor>,
    mut current: ResMut<CurrentScene>,
    mut cube: Single<&mut Visibility, With<Cube>>,
) {
    let (mut terrain, mut style) = terrain.into_inner();
    if keyboard.just_pressed(KeyCode::KeyR) {
        terrain.seed += 1;
    }
    use KeyCode::{Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9};
    let digits = [
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
    ];
    let previous = current.index;
    let resize = keyboard.just_pressed(KeyCode::KeyG);
    if resize {
        let next = SIZES
            .iter()
            .position(|size| *size > current.size)
            .unwrap_or(0);
        current.size = SIZES[next];
    }
    if let Some(next) = digits
        .into_iter()
        .position(|key| keyboard.just_pressed(key))
    {
        current.index = next;
    } else if !resize {
        return;
    }
    *style = current.style();
    sky.0 = style.haze;
    // Between two meadows, keep the terrain and what was painted on it.
    if resize || current.index != previous && current.index.max(previous) >= MEADOWS {
        *terrain = current.terrain();
    }
    **cube = if current.index < MEADOWS {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
}

/// Keeps the cube on the ground, as a game would do with a character.
fn place_cube(
    terrain: Single<&TerrainData, Changed<TerrainData>>,
    mut cube: Single<&mut Transform, With<Cube>>,
) {
    cube.translation.y = terrain.height_at(cube.translation.xz()) + 0.9;
}

fn show_fps(diagnostics: Res<DiagnosticsStore>, mut text: Single<&mut Text, With<Fps>>) {
    if let Some(fps) = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
    {
        text.0 = format!("{fps:.0} FPS");
    }
}

#[derive(Resource)]
struct Shot(String);

/// See `PREPASS` above.
#[derive(Resource)]
struct PrepassCheck;

fn add_prepass(mut commands: Commands, cameras: Query<Entity, Added<Camera3d>>) {
    for camera in &cameras {
        commands.entity(camera).insert((
            DepthPrepass,
            NormalPrepass,
            MotionVectorPrepass,
            Msaa::Off,
            bevy::pbr::ScreenSpaceAmbientOcclusion::default(),
        ));
    }
}

fn take_shot(
    mut commands: Commands,
    shot: Res<Shot>,
    mut terrain: Single<&mut TerrainData>,
    diagnostics: Res<DiagnosticsStore>,
    mut frames: Local<u32>,
) {
    // Only runs once the terrain is built. Leaves time for the pipelines to
    // compile and for the frame rate to settle.
    *frames += 1;
    if *frames == 60 && env::var("PAINT").is_ok() {
        for i in 0..64 {
            let p = Vec2::from_angle(i as f32 / 64.0 * std::f32::consts::TAU) * 7.0;
            terrain.paint(p, 1.2, -1.0);
        }
    }
    if *frames == 400 {
        let fps = diagnostics
            .get(&FrameTimeDiagnosticsPlugin::FPS)
            .and_then(|d| d.smoothed());
        info!("frame rate without vsync: {:.0}", fps.unwrap_or(0.0));
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(shot.0.clone()))
            .observe(
                |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                    exit.write(AppExit::Success);
                },
            );
    }
}
