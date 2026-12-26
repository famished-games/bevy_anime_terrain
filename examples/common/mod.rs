//! What the examples share: the camera, the sun, and pictures taken without any window.
//!
//! In the environment:
//! - `SHOT=file.png` saves pictures and quits;
//! - `VIEW="x y z tx ty tz"`: the camera and what it looks at, in metres. Several views,
//!   with their names, give several pictures: `"far: 0 9 60 0 6 0; near: 0 2 9 0 1 0"` saves
//!   `file_far.png` and `file_near.png`;
//! - `SIZE=1600x900`: of the pictures;
//! - `SUN="around height"`, in degrees: under 0, it is night;
//! - `WEATHER="rain snowfall snow storm"`: how much of each, from 0 to 1, the third for the
//!   snow already lying;
//! - `QUALITY=low` or `medium`: see `TerrainQuality`; `low` also halves the `Msaa`;
//! - `FILM=folder` saves numbered pictures instead, 20 for each second, for `SECONDS=6`: the camera
//!   goes from one `VIEW` to the next, and the sun and the weather towards `SUN_END` and
//!   `WEATHER_END`;
//! - `TIMES=1` also says how long the graphics card takes, for each view;
//! - `WATCH=1` does not quit, and takes them again each time a shader of the plugin is
//!   saved: to be used with `--features bevy/embedded_watcher`;
//! - `SHADERS=src/shaders` uses the shaders of this folder rather than those built in the
//!   program: no need to build again to try a change.

// Each example only uses a part of it.
#![allow(dead_code)]

use std::{
    collections::VecDeque,
    env, fs,
    path::Path,
    time::{Duration, Instant},
};

use bevy::{
    app::ScheduleRunnerPlugin,
    asset::io::embedded::EmbeddedAssetRegistry,
    camera::RenderTarget,
    core_pipeline::tonemapping::Tonemapping,
    diagnostic::DiagnosticsStore,
    light::CascadeShadowConfigBuilder,
    prelude::*,
    render::{
        RenderPlugin,
        diagnostic::RenderDiagnosticsPlugin,
        render_resource::{PollType, TextureFormat, TextureUsages},
        renderer::RenderDevice,
        view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    },
    time::TimeUpdateStrategy,
    window::ExitCondition,
    winit::WinitPlugin,
};
use bevy_anime_terrain::prelude::*;

/// Seconds the wind has been blowing when a picture is taken.
const BEFORE: f32 = 110.0;
/// A picture is taken once nothing has been loaded or built for this long.
const QUIET: Duration = Duration::from_millis(700);
/// Frames measured for each view.
const MEASURED: u32 = 120;

/// Whether pictures are asked for, rather than a window.
pub fn pictures() -> bool {
    env::var("SHOT").is_ok() || filming()
}

/// Whether a film is asked for.
pub fn filming() -> bool {
    env::var("FILM").is_ok()
}

/// Bevy with a window; or without any to take pictures, the time then standing still, for
/// the same picture each time.
pub fn app(title: &str) -> App {
    let mut app = App::new();
    if pictures() {
        let plugins = DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            // Nothing is drawn without its shader: nothing missing from the picture.
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<WinitPlugin>();
        app.add_plugins((plugins, ScheduleRunnerPlugin::run_loop(Duration::ZERO)))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
            .add_systems(Startup, |mut time: ResMut<Time<Virtual>>| {
                time.advance_by(Duration::from_secs_f32(BEFORE));
            })
            .init_resource::<Shots>()
            .add_systems(PreUpdate, wait_for_card)
            .add_systems(
                PostUpdate,
                (listen, film.run_if(filming), shoot.run_if(not(filming))).chain(),
            );
        if env::var("TIMES").is_ok() {
            app.add_plugins(RenderDiagnosticsPlugin);
        }
    } else {
        app.add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: title.into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }));
    }
    app.add_plugins(AnimeTerrainPlugin)
        .insert_resource(match env::var("QUALITY").as_deref() {
            Ok("low") => TerrainQuality::LOW,
            Ok("medium") => TerrainQuality::MEDIUM,
            _ => TerrainQuality::HIGH,
        })
        .add_systems(PreUpdate, set_weather);
    if env::var("SHADERS").is_ok() {
        app.add_systems(Startup, replace_shaders);
    }
    app
}

/// No window sets the pace: a slow graphics card would be given more and more frames, until
/// it has no memory left.
fn wait_for_card(device: Res<RenderDevice>) {
    let _ = device.poll(PollType::wait_indefinitely());
}

/// Those of the plugin, by those of a folder.
fn replace_shaders(registry: Res<EmbeddedAssetRegistry>, server: Res<AssetServer>) {
    let folder = env::var("SHADERS").unwrap_or_default();
    for file in fs::read_dir(folder)
        .expect("no such folder of shaders")
        .flatten()
    {
        let name = format!("bevy_anime_terrain/shaders/{}", file.file_name().display());
        let text = fs::read(file.path()).expect("a shader cannot be read");
        registry.insert_asset(file.path(), Path::new(&name), text);
        // Most of them are loaded already.
        server.reload(format!("embedded://{name}"));
    }
}

/// The numbers of a text, if there are as many as asked.
pub fn numbers<const N: usize>(text: &str) -> Option<[f32; N]> {
    let numbers: Vec<f32> = text
        .split([' ', ',', 'x'])
        .filter_map(|n| n.parse().ok())
        .collect();
    numbers.try_into().ok()
}

/// The camera, and what it looks at.
pub type View = [Vec3; 2];

/// The views asked for, with their names.
pub fn views() -> Vec<(String, View)> {
    let text = env::var("VIEW").unwrap_or_default();
    text.split(';')
        .filter_map(|view| {
            let (name, place) = view.split_once(':').unwrap_or(("", view));
            let [x, y, z, tx, ty, tz] = numbers(place)?;
            let view = [Vec3::new(x, y, z), Vec3::new(tx, ty, tz)];
            Some((name.trim().to_string(), view))
        })
        .collect()
}

/// The sun and the weather asked for, whatever the style of the terrain says.
fn set_weather(mut styles: Query<&mut AnimeTerrainStyle, Added<AnimeTerrainStyle>>) {
    for mut style in &mut styles {
        if let Some([around, height]) = given("SUN") {
            style.sun = Vec2::new(around, height);
        }
        if let Some([rain, snowfall, snow, storm]) = given("WEATHER") {
            (style.rain, style.snowfall) = (rain, snowfall);
            (style.snow_cover, style.storm) = (snow, storm);
        }
    }
}

/// The numbers of a variable of the environment.
fn given<const N: usize>(name: &str) -> Option<[f32; N]> {
    env::var(name).ok().and_then(|text| numbers(&text))
}

/// The sun, its shadows as sharp as in a game that shows this far.
pub fn sun(distance: f32) -> impl Bundle {
    (
        DirectionalLight {
            shadow_maps_enabled: true,
            illuminance: 6000.0,
            ..default()
        },
        CascadeShadowConfigBuilder {
            maximum_distance: distance,
            ..default()
        }
        .build(),
        StyledSun,
    )
}

/// A camera for the terrain, which draws in a picture when there is no window.
pub fn camera(commands: &mut Commands, images: &mut Assets<Image>, transform: Transform) -> Entity {
    let mut camera = commands.spawn((
        Camera3d::default(),
        Tonemapping::Linear,
        StyledView::default(),
        AmbientLight {
            brightness: 900.0,
            ..default()
        },
        transform,
    ));
    if env::var("QUALITY").as_deref() == Ok("low") {
        camera.insert(Msaa::Sample2);
    }
    if pictures() {
        let [width, height] = given("SIZE").unwrap_or([1600.0, 900.0]).map(|n| n as u32);
        let mut image =
            Image::new_target_texture(width, height, TextureFormat::Rgba8UnormSrgb, None);
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let image = images.add(image);
        camera.insert(RenderTarget::Image(image.clone().into()));
        let camera = camera.id();
        commands.insert_resource(Picture(image));
        return camera;
    }
    camera.id()
}

/// What the camera draws in, when there is no window.
#[derive(Resource)]
struct Picture(Handle<Image>);

/// The pictures left to take.
#[derive(Resource)]
pub struct Shots {
    all: Vec<(String, View)>,
    left: VecDeque<(String, View)>,
    /// When something was last loaded or built.
    busy: Instant,
    /// Since the camera is there.
    frames: u32,
    /// Since the measure began.
    measured: Option<u32>,
    /// Whether the picture being taken is not saved yet.
    saving: bool,
    /// Steps of the film since it began, three for each picture.
    pub filmed: Option<u32>,
}

impl Default for Shots {
    fn default() -> Self {
        Self {
            all: views(),
            left: views().into(),
            busy: Instant::now(),
            frames: 0,
            measured: None,
            saving: false,
            filmed: None,
        }
    }
}

impl Shots {
    /// Something still moves: no picture yet.
    pub fn wait(&mut self) {
        self.busy = Instant::now();
    }

    /// What to show when no view was asked for.
    pub fn or_else(&mut self, views: impl FnOnce() -> Vec<(String, View)>) {
        if self.all.is_empty() {
            self.all = views();
            self.left = self.all.clone().into();
        }
    }
}

fn listen(
    mut shots: ResMut<Shots>,
    mut meshes: MessageReader<AssetEvent<Mesh>>,
    mut images: MessageReader<AssetEvent<Image>>,
    mut grounds: MessageReader<AssetEvent<bevy_anime_terrain::GroundMaterial>>,
    mut shaders: MessageReader<AssetEvent<Shader>>,
) {
    if shaders
        .read()
        .any(|event| matches!(event, AssetEvent::Modified { .. }))
    {
        shots.busy = Instant::now();
        if env::var("WATCH").is_ok() {
            shots.left = shots.all.clone().into();
            (shots.frames, shots.measured) = (0, None);
        }
    }
    if meshes.read().count() + images.read().count() + grounds.read().count() > 0 {
        shots.busy = Instant::now();
    }
}

/// Saves a film, once everything is there: time goes on by 1/60 s, and one step out of three is
/// saved.
#[allow(clippy::too_many_arguments)]
fn film(
    mut commands: Commands,
    mut shots: ResMut<Shots>,
    picture: Option<Res<Picture>>,
    built: Query<(), With<TerrainData>>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut styles: Query<&mut AnimeTerrainStyle>,
    mut strategy: ResMut<TimeUpdateStrategy>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(picture) = picture.filter(|_| !built.is_empty()) else {
        return;
    };
    let steps = (given::<1>("SECONDS").map_or(6.0, |[s]| s) * 60.0) as u32;
    let step = shots.filmed.unwrap_or(0);
    let done = step as f32 / steps as f32;
    if let Some(last) = shots.all.len().checked_sub(1) {
        let place = (done * last as f32).min(last as f32);
        let from = (place as usize).min(last.saturating_sub(1));
        let part = place - from as f32;
        let to = (from + 1).min(last);
        let [eye, target] = [0, 1].map(|i| shots.all[from].1[i].lerp(shots.all[to].1[i], part));
        **camera = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    }
    if shots.filmed.is_none() {
        shots.frames += 1;
        if shots.frames < 12 || shots.busy.elapsed() < QUIET {
            return;
        }
        *strategy = TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(1.0 / 60.0));
    }
    // The last ones are still being saved.
    if step > steps + 12 {
        std::thread::sleep(Duration::from_secs(1));
        exit.write(AppExit::Success);
        return;
    }
    shots.filmed = Some(step + 1);
    if step > steps {
        return;
    }
    let mix = |from: f32, to: f32| from + (to - from) * done;
    for mut style in &mut styles {
        if let (Some([a, h]), Some([b, i])) = (given("SUN"), given("SUN_END")) {
            style.sun = Vec2::new(mix(a, b), mix(h, i));
        }
        if let (Some(a), Some(b)) = (given::<4>("WEATHER"), given::<4>("WEATHER_END")) {
            (style.rain, style.snowfall) = (mix(a[0], b[0]), mix(a[1], b[1]));
            (style.snow_cover, style.storm) = (mix(a[2], b[2]), mix(a[3], b[3]));
        }
    }
    if step.is_multiple_of(3) {
        let folder = env::var("FILM").unwrap_or_default();
        fs::create_dir_all(&folder).expect("the folder of the film cannot be made");
        commands
            .spawn(Screenshot::image(picture.0.clone()))
            .observe(save_to_disk(format!("{folder}/{:04}.png", step / 3)));
    }
}

/// Takes them one after the other, each once everything is there.
fn shoot(
    mut commands: Commands,
    mut shots: ResMut<Shots>,
    picture: Option<Res<Picture>>,
    built: Query<(), With<TerrainData>>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut diagnostics: ResMut<DiagnosticsStore>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(picture) = picture.filter(|_| !built.is_empty() && !shots.saving) else {
        return;
    };
    let Some((name, [eye, target])) = shots.left.front().cloned() else {
        if env::var("WATCH").is_err() {
            exit.write(AppExit::Success);
        }
        std::thread::sleep(Duration::from_millis(200));
        return;
    };
    let view = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    if shots.frames == 0 {
        **camera = view;
        shots.busy = Instant::now();
    }
    shots.frames += 1;
    if shots.frames < 12 || shots.busy.elapsed() < QUIET {
        return;
    }
    if env::var("TIMES").is_ok() {
        match &mut shots.measured {
            None => {
                diagnostics.iter_mut().for_each(|d| d.clear_history());
                shots.measured = Some(0);
                return;
            }
            Some(frames) if *frames < MEASURED => {
                *frames += 1;
                return;
            }
            _ => tell(&name, &diagnostics),
        }
    }
    let path = path(&name);
    if let Some(folder) = Path::new(&path).parent() {
        fs::create_dir_all(folder).expect("the folder of the pictures cannot be made");
    }
    commands
        .spawn(Screenshot::image(picture.0.clone()))
        .observe(save_to_disk(path))
        .observe(|_: On<ScreenshotCaptured>, mut shots: ResMut<Shots>| {
            shots.left.pop_front();
            (shots.frames, shots.measured, shots.saving) = (0, None, false);
        });
    shots.saving = true;
}

/// Where the picture of a view goes.
fn path(name: &str) -> String {
    let path = env::var("SHOT").unwrap_or_default();
    if name.is_empty() {
        return path;
    }
    match path.rsplit_once('.') {
        Some((stem, kind)) => format!("{stem}_{name}.{kind}"),
        None => format!("{path}_{name}.png"),
    }
}

/// The time of each pass on the graphics card, in milliseconds: the median of the frames.
fn tell(name: &str, diagnostics: &DiagnosticsStore) {
    let mut times: Vec<(String, f64)> = diagnostics
        .iter()
        .filter(|d| d.path().as_str().ends_with("elapsed_gpu"))
        .filter_map(|d| {
            let mut values: Vec<f64> = d.values().copied().collect();
            values.sort_by(f64::total_cmp);
            let pass = d.path().as_str();
            let pass = pass.replace("render/", "").replace("/elapsed_gpu", "");
            Some((pass, *values.get(values.len() / 2)?))
        })
        .collect();
    times.sort_by(|a, b| b.1.total_cmp(&a.1));
    let total: f64 = times.iter().map(|(_, time)| time).sum();
    let list: Vec<String> = times
        .iter()
        .filter(|(_, time)| *time >= 0.01)
        .map(|(pass, time)| format!("{pass} {time:.2}"))
        .collect();
    info!("times {name}: {total:.2} ms = {}", list.join(", "));
}
