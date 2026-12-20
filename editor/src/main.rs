//! Editor for the maps of `bevy_anime_terrain`.
//!
//! ```text
//! cargo run --release -p terrain_editor -- [assets folder of the game] [map.terrain]
//! ```

mod camera;
mod cube;
mod document;
mod filter;
mod inspect;
mod overlay;
#[cfg(feature = "script")]
mod script;
mod tools;
mod transform;
mod trees;
mod ui;

use std::path::PathBuf;

use bevy::{
    diagnostic::FrameTimeDiagnosticsPlugin, input::InputSystems, prelude::*,
    render::diagnostic::RenderDiagnosticsPlugin, window::PresentMode,
};
use bevy_anime_terrain::{AnimeTerrain, AnimeTerrainPlugin, AnimeTerrainStyle};
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};

use document::{AssetFolder, Document, FileDialogs, Map};

fn main() -> AppExit {
    let (mut root, mut map) = (None, None);
    for argument in std::env::args().skip(1).map(PathBuf::from) {
        if argument
            .extension()
            .is_some_and(|extension| extension == "terrain")
        {
            map = Some(argument);
        } else {
            root = Some(argument);
        }
    }
    let root = root.unwrap_or_else(|| "assets".into());
    let root = std::path::absolute(&root).unwrap_or(root);
    if let Err(error) = std::fs::create_dir_all(&root) {
        eprintln!(
            "cannot use {} as the assets folder: {error}",
            root.display()
        );
        return AppExit::error();
    }
    let document = match map.map(Document::open) {
        Some(Ok(document)) => document,
        Some(Err(error)) => {
            eprintln!("cannot open the map: {error}");
            return AppExit::error();
        }
        None => Document::new(Map::default(), None),
    };

    let window = Window {
        title: "Éditeur de terrain".into(),
        resolution: (1600, 900).into(),
        present_mode: PresentMode::AutoVsync,
        ..default()
    };
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(window),
                // Asks to save first.
                close_when_requested: false,
                ..default()
            })
            .set(AssetPlugin {
                file_path: root.to_string_lossy().into_owned(),
                ..default()
            }),
        FrameTimeDiagnosticsPlugin::default(),
        RenderDiagnosticsPlugin,
        EguiPlugin::default(),
        AnimeTerrainPlugin,
    ))
    .insert_resource(document)
    .insert_resource(AssetFolder::new(root))
    .init_resource::<FileDialogs>()
    .init_resource::<tools::Editor>()
    .init_resource::<tools::Pointer>()
    .init_resource::<ui::Windows>()
    .init_resource::<camera::Sun>()
    .init_resource::<inspect::Figures>()
    .add_systems(Startup, (spawn_terrain, camera::setup, overlay::setup))
    .add_systems(PreUpdate, tools::follow_pointer.after(InputSystems))
    .add_systems(
        EguiPrimaryContextPass,
        (ui::style.run_if(run_once), ui::show).chain(),
    )
    .add_systems(
        Update,
        (
            inspect::keys,
            transform::run,
            tools::shortcuts,
            camera::fly,
            tools::use_tools,
            camera::place_sun,
            update_terrain,
            overlay::draw,
            title,
        )
            .chain(),
    );
    #[cfg(feature = "script")]
    app.add_plugins(script::plugin);
    app.run()
}

fn spawn_terrain(mut commands: Commands, document: Res<Document>) {
    commands.spawn((document.map.terrain.clone(), document.map.style.clone()));
}

/// Hands the changes over to the plugin, which only builds what differs.
fn update_terrain(
    document: Res<Document>,
    terrain: Single<(&mut AnimeTerrain, &mut AnimeTerrainStyle)>,
    rig: Single<&camera::Rig>,
    mut sky: ResMut<ClearColor>,
) {
    let (mut terrain, mut style) = terrain.into_inner();
    if *terrain != document.map.terrain {
        *terrain = document.map.terrain.clone();
    }
    let mut shown = document.map.style.clone();
    shown.haze_range += rig.haze_shift();
    style.set_if_neq(shown);
    if sky.0 != document.map.style.haze {
        sky.0 = document.map.style.haze;
    }
}

fn title(document: Res<Document>, mut window: Single<&mut Window>) {
    let mark = if document.is_modified() { "*" } else { "" };
    let title = format!("{}{mark} - Éditeur de terrain", document.name());
    if window.title != title {
        window.title = title;
    }
}
