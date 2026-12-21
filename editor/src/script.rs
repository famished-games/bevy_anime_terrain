//! Plays back mouse and keyboard, to check the whole editor without a hand on the mouse:
//!
//! ```text
//! SCRIPT=steps.txt cargo run -p terrain_editor --features script
//! ```
//!
//! One command per line: `wait frames`, `move x y`, `glide x y frames`, `down`, `up`,
//! `click x y`, `key Enter`, `hold ShiftLeft`, `release ShiftLeft`, `ctrl z`,
//! `view x y z distance yaw pitch`, `save path`, `open path`, `shot path`, `gpu name`, `sun around height`, `clouds amount`, `rain`, `snowfall`, `snow_cover`, `storm` and `gusts` with an amount, `horizon index`, `quit`.

use std::{collections::VecDeque, path::PathBuf};

use bevy::{
    diagnostic::DiagnosticsStore,
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
        mouse::MouseButtonInput,
    },
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    window::{CursorMoved, PrimaryWindow, WindowEvent},
};
use bevy_anime_terrain::{AnimeTerrain, TerrainData};

use crate::{camera::Rig, document::Document, tools::Editor, trees::layer_of};

#[derive(Resource)]
struct Script {
    lines: VecDeque<String>,
    wait: u32,
    at: Vec2,
    glide: Option<(Vec2, Vec2, u32, u32)>,
}

pub fn plugin(app: &mut App) {
    let Ok(path) = std::env::var("SCRIPT") else {
        return;
    };
    let text = std::fs::read_to_string(&path).expect("readable script");
    let lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    app.insert_resource(Script {
        lines: lines.map(Into::into).collect(),
        wait: 90,
        at: Vec2::ZERO,
        glide: None,
    })
    .add_systems(First, play)
    .add_systems(Last, measure);
}

/// Time from a change of the recipe to the new terrain.
fn measure(
    asked: Query<(), Changed<AnimeTerrain>>,
    built: Query<(), Changed<TerrainData>>,
    time: Res<Time<Real>>,
    mut since: Local<Option<f32>>,
) {
    let now = time.elapsed_secs();
    if !built.is_empty()
        && let Some(start) = since.take()
    {
        info!("terrain ready after {:.0} ms", (now - start) * 1000.0);
    }
    if !asked.is_empty() {
        since.get_or_insert(now);
    }
}

fn code(name: &str) -> (KeyCode, Key) {
    match name {
        "Enter" => (KeyCode::Enter, Key::Enter),
        "Escape" => (KeyCode::Escape, Key::Escape),
        "Delete" => (KeyCode::Delete, Key::Delete),
        "Backspace" => (KeyCode::Backspace, Key::Backspace),
        "ShiftLeft" => (KeyCode::ShiftLeft, Key::Shift),
        "ControlLeft" => (KeyCode::ControlLeft, Key::Control),
        "1" => (KeyCode::Digit1, Key::Character("1".into())),
        "2" => (KeyCode::Digit2, Key::Character("2".into())),
        "3" => (KeyCode::Digit3, Key::Character("3".into())),
        "4" => (KeyCode::Digit4, Key::Character("4".into())),
        "5" => (KeyCode::Digit5, Key::Character("5".into())),
        "6" => (KeyCode::Digit6, Key::Character("6".into())),
        "7" => (KeyCode::Digit7, Key::Character("7".into())),
        "8" => (KeyCode::Digit8, Key::Character("8".into())),
        "9" => (KeyCode::Digit9, Key::Character("9".into())),
        // As on a French keyboard, where Z is at the place of W.
        "z" => (KeyCode::KeyW, Key::Character("z".into())),
        "y" => (KeyCode::KeyY, Key::Character("y".into())),
        "g" => (KeyCode::KeyG, Key::Character("g".into())),
        "r" => (KeyCode::KeyR, Key::Character("r".into())),
        "x" => (KeyCode::KeyX, Key::Character("x".into())),
        "F3" => (KeyCode::F3, Key::F3),
        "F4" => (KeyCode::F4, Key::F4),
        "Numpad1" => (KeyCode::Numpad1, Key::Character("1".into())),
        "Numpad3" => (KeyCode::Numpad3, Key::Character("3".into())),
        "Numpad5" => (KeyCode::Numpad5, Key::Character("5".into())),
        "Numpad7" => (KeyCode::Numpad7, Key::Character("7".into())),
        "s" => (KeyCode::KeyS, Key::Character("s".into())),
        "d" => (KeyCode::KeyD, Key::Character("d".into())),
        other => panic!("unknown key {other}"),
    }
}

#[allow(clippy::too_many_arguments)]
fn play(
    mut commands: Commands,
    mut script: ResMut<Script>,
    window: Single<Entity, With<PrimaryWindow>>,
    mut moves: MessageWriter<CursorMoved>,
    mut clicks: MessageWriter<MouseButtonInput>,
    mut keys: MessageWriter<KeyboardInput>,
    // The panels listen to these instead.
    mut events: MessageWriter<WindowEvent>,
    mut exit: MessageWriter<AppExit>,
    mut document: ResMut<Document>,
    mut rig: Single<&mut Rig>,
    mut editor: ResMut<Editor>,
    data: Query<(), With<TerrainData>>,
    diagnostics: Res<DiagnosticsStore>,
) {
    if data.is_empty() {
        return;
    }
    let window = *window;
    let mut go = |script: &mut Script, position: Vec2| {
        let delta = Some(position - script.at);
        script.at = position;
        let message = CursorMoved {
            window,
            position,
            delta,
        };
        events.write(WindowEvent::CursorMoved(message.clone()));
        moves.write(message);
    };
    if let Some((from, to, frame, frames)) = script.glide {
        go(
            &mut script,
            from.lerp(to, (frame + 1) as f32 / frames as f32),
        );
        script.glide = (frame + 1 < frames).then_some((from, to, frame + 1, frames));
        return;
    }
    if script.wait > 0 {
        script.wait -= 1;
        return;
    }
    let mut inputs = vec![];
    let mut mouse = |state| {
        let message = MouseButtonInput {
            button: MouseButton::Left,
            state,
            window,
        };
        inputs.push(WindowEvent::MouseButtonInput(message));
        clicks.write(message);
    };
    let mut pressed = vec![];
    let mut press = |name: &str, state| {
        let (key_code, logical_key) = code(name);
        let message = KeyboardInput {
            key_code,
            logical_key,
            state,
            text: None,
            repeat: false,
            window,
        };
        pressed.push(WindowEvent::KeyboardInput(message.clone()));
        keys.write(message);
    };
    let Some(line) = script.lines.pop_front() else {
        return;
    };
    let words: Vec<&str> = line.split_whitespace().collect();
    let number = |i: usize| -> f32 { words[i].parse().expect("a number") };
    // Leaves a frame for each change to be seen.
    script.wait = 2;
    match words[0] {
        "wait" => script.wait = number(1) as u32,
        "move" => go(&mut script, Vec2::new(number(1), number(2))),
        "glide" => {
            script.glide = Some((
                script.at,
                Vec2::new(number(1), number(2)),
                0,
                number(3) as u32,
            ));
        }
        "down" => mouse(ButtonState::Pressed),
        "up" => mouse(ButtonState::Released),
        "click" => {
            go(&mut script, Vec2::new(number(1), number(2)));
            script.lines.push_front("up".into());
            script.lines.push_front("down".into());
        }
        "hold" => press(words[1], ButtonState::Pressed),
        "release" => press(words[1], ButtonState::Released),
        "key" => {
            press(words[1], ButtonState::Pressed);
            script.lines.push_front(format!("release {}", words[1]));
        }
        "ctrl" => {
            press("ControlLeft", ButtonState::Pressed);
            script.lines.push_front("release ControlLeft".into());
            script.lines.push_front(format!("key {}", words[1]));
        }
        "view" => rig.set(std::array::from_fn(|i| number(i + 1))),
        // Average time of each pass on the graphics card.
        "gpu" => {
            let mut times: Vec<_> = diagnostics
                .iter()
                .filter(|d| d.path().as_str().ends_with("elapsed_gpu"))
                .filter_map(|d| Some((d.path().as_str().to_owned(), d.average()?)))
                .filter(|(_, time)| *time > 0.02)
                .collect();
            times.sort_by(|a, b| b.1.total_cmp(&a.1));
            let total: f64 = times.iter().map(|(_, time)| time).sum();
            let name = |path: &str| path.replace("render/", "").replace("/elapsed_gpu", "");
            let list: Vec<_> = times
                .iter()
                .map(|(p, t)| format!("{} {t:.2}", name(p)))
                .collect();
            info!("gpu {}: {total:.2} ms = {}", words[1], list.join(", "));
        }
        "radius" => editor.radius = number(1),
        // Around, then height.
        "sun" => document.map.style.sun = Vec2::new(number(1), number(2)),
        "clouds" => document.map.style.clouds = number(1),
        "rain" => document.map.style.rain = number(1),
        "snowfall" => document.map.style.snowfall = number(1),
        "snow_cover" => document.map.style.snow_cover = number(1),
        "storm" => document.map.style.storm = number(1),
        "gusts" => document.map.style.gusts = number(1),
        "horizon" => {
            document.map.style.horizon = bevy_anime_terrain::Horizon::ALL[number(1) as usize];
        }
        // Which preset, then where, and how far around.
        "tree" => {
            let mut layer = layer_of(number(1) as usize);
            for (at, _) in layer
                .painted
                .around(Vec2::new(number(2), number(3)), number(4))
            {
                layer.painted.set(at, 127);
            }
            document.map.terrain.layers.push(layer);
            editor.layer = document.map.terrain.layers.len() - 1;
        }
        "prop" => editor.prop = words[1].into(),
        "save" => document.save(PathBuf::from(words[1])).expect("saved"),
        "open" => *document = Document::open(PathBuf::from(words[1])).expect("opened"),
        "log" => {
            let terrain = &document.map.terrain;
            let plan = &terrain.road_plan;
            info!("{:?} {:?}", terrain.props, plan.roads);
            info!(
                "{}: {} nodes, {} roads, {} landforms, {} props, sculpted {}, painted {}, \
                 modified {}, over ui {}, hover {:?}, selection {:?}",
                words[1..].join(" "),
                plan.nodes.len(),
                plan.roads.len(),
                terrain.landforms.len(),
                terrain.props.len(),
                !terrain.sculpt.is_empty(),
                !terrain.paint.is_empty(),
                document.is_modified(),
                editor.over_ui,
                editor.hover,
                editor.selection,
            );
        }
        "shot" => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(String::from(words[1])));
            script.wait = 20;
        }
        "quit" => {
            exit.write(AppExit::Success);
        }
        other => panic!("unknown command {other}"),
    }
    events.write_batch(inputs.into_iter().chain(pressed));
}
