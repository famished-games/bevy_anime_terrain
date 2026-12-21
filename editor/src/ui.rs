//! Panels: files on top, tools on the left, settings on the right, help at the bottom.

use std::{f32::consts::TAU, path::PathBuf};

use bevy::{diagnostic::FrameTimeDiagnosticsPlugin, prelude::*, window::WindowCloseRequested};
use bevy_anime_terrain::{
    AnimeTerrain, AnimeTerrainStyle, CenterLine, GrassSource, GuardRails, Habitat, HeightSource,
    Horizon, Landform, LandformKind, LightShaft, PlanHit, PlanNodeKind, PlantMesh, Prop, RoadPlan,
    RoadProfile, ScatterLayer, Shading, Structure, Surface, SurfaceRules, TerrainData, TerrainView,
};
use bevy_egui::{
    EguiContexts,
    egui::{self, Align, Color32, DragValue, Layout, RichText, Slider, Ui, UiBuilder},
};

use crate::{
    camera::Rig,
    cube,
    document::{AssetFolder, Document, FileDialogs, Map, Purpose, pretty},
    filter::{Filter, Kind, models},
    inspect,
    tools::{self, Draft, Editor, NODE_KINDS, Sculpt, Selection, Tool},
    transform::Action,
    trees,
};

mod ambience;
mod names;
mod plants;
mod presets;
mod selected;
mod terrain;
mod tool_panel;
mod widgets;

use ambience::*;
use names::*;
pub use plants::*;
use presets::*;
use selected::*;
use terrain::*;
use tool_panel::*;
pub use widgets::*;

/// What to do once the changes are saved, or given up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    New,
    Open,
    Quit,
}

#[derive(Resource, Default)]
pub struct Windows {
    /// Asks for the template of a new map.
    new: bool,
    unsaved: Option<Next>,
    /// What waits for the end of a save.
    after_save: Option<Next>,
    size: Option<f32>,
    trees: trees::Preview,
}

pub fn style(mut contexts: EguiContexts) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(0x1F, 0x23, 0x2A);
    visuals.window_fill = Color32::from_rgb(0x26, 0x2B, 0x33);
    visuals.extreme_bg_color = Color32::from_rgb(0x15, 0x18, 0x1D);
    visuals.selection.bg_fill = Color32::from_rgb(0xB8, 0x6E, 0x12);
    visuals.selection.stroke.color = Color32::WHITE;
    visuals.override_text_color = Some(Color32::from_rgb(0xE6, 0xE8, 0xEC));
    ctx.set_visuals_of(egui::Theme::Dark, visuals);
    ctx.set_theme(egui::Theme::Dark);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(9.0, 5.0);
        style.spacing.slider_width = 130.0;
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    mut contexts: EguiContexts,
    mut editor: ResMut<Editor>,
    mut document: ResMut<Document>,
    mut windows: ResMut<Windows>,
    mut dialogs: ResMut<FileDialogs>,
    mut assets: ResMut<AssetFolder>,
    mut rig: Single<&mut Rig>,
    mut closing: MessageReader<WindowCloseRequested>,
    mut exit: MessageWriter<AppExit>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    terrain: Option<Single<&TerrainData>>,
    (mut view, figures): (ResMut<TerrainView>, Res<inspect::Figures>),
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let (editor, document, windows) = (&mut *editor, &mut *document, &mut *windows);

    let mut next = None;
    let save = |document: &mut Document,
                dialogs: &mut FileDialogs,
                root: &PathBuf,
                editor: &mut Editor| {
        match document.path.clone() {
            Some(path) => save_to(document, path, editor),
            None => {
                dialogs.ask(Purpose::Save, root, "ma carte");
                false
            }
        }
    };
    let keys = ctx.input(|input| {
        let command = input.modifiers.command;
        let key = |key| command && input.key_pressed(key);
        (
            key(egui::Key::S),
            input.modifiers.shift,
            key(egui::Key::O),
            key(egui::Key::N),
        )
    });
    let (save_key, shift, open_key, new_key) = keys;
    if save_key && shift {
        dialogs.ask(Purpose::Save, &assets.root, &document.name());
    } else if save_key {
        save(document, &mut dialogs, &assets.root, editor);
    }

    let mut root = Ui::new(
        ctx.clone(),
        "editor".into(),
        UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::top("files").show(&mut root, |ui| {
        ui.horizontal(|ui| {
            if ui.button("Nouveau").on_hover_text("Ctrl+N").clicked() || new_key {
                next = Some(Next::New);
            }
            if ui.button("Ouvrir").on_hover_text("Ctrl+O").clicked() || open_key {
                next = Some(Next::Open);
            }
            if ui.button("Enregistrer").on_hover_text("Ctrl+S").clicked() {
                save(document, &mut dialogs, &assets.root, editor);
            }
            if ui
                .button("Enregistrer sous…")
                .on_hover_text("Ctrl+Maj+S")
                .clicked()
            {
                dialogs.ask(Purpose::Save, &assets.root, &document.name());
            }
            ui.separator();
            let idle = editor.draft.is_none();
            let undo = ui.add_enabled(idle && document.can_undo(), egui::Button::new("Annuler"));
            if undo.on_hover_text("Ctrl+Z").clicked() {
                document.undo();
            }
            let redo = ui.add_enabled(idle && document.can_redo(), egui::Button::new("Rétablir"));
            if redo.on_hover_text("Ctrl+Y").clicked() {
                document.redo();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let fps = diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS);
                if let Some(fps) = fps.and_then(|fps| fps.smoothed()) {
                    ui.weak(format!("{fps:.0} images/s"));
                }
                if ui.button("Vue d'ensemble").clicked() {
                    **rig = Rig::over(document.map.terrain.size);
                }
                inspect::menu(ui, &mut view);
                let mark = if document.is_modified() { " •" } else { "" };
                ui.strong(format!("{}{mark}", document.name()));
            });
        });
    });

    egui::Panel::bottom("help").show(&mut root, |ui| {
        ui.horizontal(|ui| {
            ui.label(help(editor));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let Some(data) = &terrain else {
                    ui.label("Construction du terrain…");
                    return;
                };
                if let Some(p) = editor.hover {
                    let height = data.height_at(p);
                    ui.weak(format!("X {:.0}   Y {:.0}   Z {height:.1} m", p.x, -p.y));
                }
                if let (Some(draft), Some(p)) = (&editor.draft, editor.hover) {
                    let (length, slope) = measure(draft, p, &document.map.terrain);
                    let color = if slope > 12.0 {
                        Color32::from_rgb(0xFF, 0x9A, 0x5A)
                    } else {
                        Color32::LIGHT_GREEN
                    };
                    ui.colored_label(color, format!("{length:.0} m, pente {slope:.0} %"));
                }
            });
        });
    });

    egui::Panel::left("tools")
        .resizable(false)
        .default_size(118.0)
        .show(&mut root, |ui| {
            ui.add_space(6.0);
            for (i, tool) in Tool::ALL.into_iter().enumerate() {
                let text = RichText::new(format!("{}  {}", i + 1, tool_name(tool))).size(14.5);
                let button = egui::Button::selectable(editor.tool == tool, text);
                if ui.add_sized([ui.available_width(), 34.0], button).clicked() {
                    editor.choose(tool, document);
                }
            }
        });

    egui::Panel::right("settings")
        .resizable(true)
        .default_size(310.0)
        .show(&mut root, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.heading(tool_name(editor.tool));
                    tool_settings(ui, editor, document, &mut assets, &mut dialogs);
                    selected(ui, editor, document, &assets);
                    ui.add_space(8.0);
                    ui.separator();
                    let map = &mut document.map;
                    section(ui, "Terrain", false, |ui| {
                        terrain_settings(ui, &mut map.terrain)
                    });
                    section(ui, "Eau, neige et falaises", false, |ui| {
                        cover_settings(ui, &mut map.terrain)
                    });
                    // Already shown by the tool itself.
                    if !matches!(editor.tool, Tool::Plants | Tool::Trees) {
                        section(ui, "Plantes", false, |ui| {
                            plant_list(ui, editor, &mut map.terrain, &assets.models)
                        });
                    }
                    section(ui, "Ambiance", false, |ui| ambience(ui, &mut map.style));
                });
        });
    if editor.tool == Tool::Trees
        && let Some(layer) = document
            .map
            .terrain
            .layers
            .get(editor.layer)
            .filter(|l| trees::is_tree(l))
    {
        egui::Panel::bottom("trees")
            .resizable(true)
            .default_size(270.0)
            .size_range(150.0..=520.0)
            .show(&mut root, |ui| windows.trees.show(ui, layer));
    }
    let center = root.available_rect_before_wrap();
    cube::show(&ctx, center.right_top(), &mut rig);
    inspect::panel(&ctx, center.left_top(), *view, &figures, &diagnostics);
    if let (Some(label), Some(at)) = (&editor.label, ctx.pointer_latest_pos()) {
        egui::Area::new("label".into())
            .fixed_pos(at + egui::vec2(18.0, 14.0))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(&ctx, |ui| {
                let text = RichText::new(label).strong().size(15.0);
                egui::Frame::popup(ui.style())
                    .show(ui, |ui| ui.add(egui::Label::new(text).extend()));
            });
    }

    if let Some((message, left)) = &mut editor.message {
        egui::Area::new("message".into())
            .fixed_pos(egui::pos2(center.center().x, center.top() + 14.0))
            .pivot(egui::Align2::CENTER_TOP)
            .interactable(false)
            .show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(message.as_str()));
            });
        *left -= time.delta_secs();
        if *left < 0.0 {
            editor.message = None;
        }
    }

    if closing.read().last().is_some() {
        next = Some(Next::Quit);
    }
    if next.is_some() && document.is_modified() {
        windows.unsaved = next.take();
    }
    if let Some(asked) = windows.unsaved {
        let modal = egui::Modal::new("unsaved".into()).show(&ctx, |ui| {
            ui.set_width(340.0);
            ui.heading("Enregistrer les modifications ?");
            ui.label(format!(
                "« {} » a changé depuis le dernier enregistrement.",
                document.name()
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Enregistrer").strong()).clicked() {
                    windows.unsaved = None;
                    if save(document, &mut dialogs, &assets.root, editor) {
                        next = Some(asked);
                    } else {
                        windows.after_save = Some(asked);
                    }
                }
                if ui.button("Ne pas enregistrer").clicked() {
                    windows.unsaved = None;
                    next = Some(asked);
                }
                if ui.button("Annuler").clicked() {
                    windows.unsaved = None;
                }
            });
        });
        if modal.should_close() {
            windows.unsaved = None;
        }
    }

    if let Some((purpose, path)) = dialogs.answer() {
        match purpose {
            Purpose::Open => match Document::open(path) {
                Ok(opened) => replace(opened, document, editor, &mut rig),
                Err(error) => editor.say(format!("Carte illisible : {error}")),
            },
            Purpose::Save => {
                if save_to(document, path, editor) {
                    next = next.or(windows.after_save.take());
                }
            }
            Purpose::Import => match assets.import(&path) {
                Ok(path) => {
                    editor.say(format!("« {} » ajouté.", pretty(&path)));
                    editor.prop = path;
                }
                Err(error) => editor.say(format!("Import impossible : {error}")),
            },
        }
    }

    match next {
        Some(Next::New) => windows.new = true,
        Some(Next::Open) => dialogs.ask(Purpose::Open, &assets.root, ""),
        Some(Next::Quit) => {
            exit.write(AppExit::Success);
        }
        None => {}
    }
    if windows.new {
        let modal = egui::Modal::new("new".into()).show(&ctx, |ui| {
            ui.set_width(430.0);
            ui.heading("Nouvelle carte");
            ui.horizontal(|ui| {
                ui.label("Côté :");
                ui.selectable_value(&mut windows.size, None, "habituel");
                for size in [200.0, 500.0, 1000.0, 2000.0, 4000.0] {
                    ui.selectable_value(&mut windows.size, Some(size), metres(size));
                }
            });
            ui.add_space(6.0);
            let mut chosen = None;
            for (name, description, size, make) in TEMPLATES {
                let side = windows.size.unwrap_or(size);
                let text = RichText::new(name).strong().size(15.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_sized([150.0, 30.0], egui::Button::new(text))
                        .clicked()
                    {
                        let mut map = make();
                        map.terrain.size = Vec2::splat(side);
                        chosen = Some(map);
                    }
                    ui.label(description);
                });
            }
            ui.add_space(6.0);
            let cancel = ui.button("Annuler").clicked();
            (chosen, cancel)
        });
        let (chosen, cancel) = &modal.inner;
        if let Some(map) = chosen {
            replace(Document::new(map.clone(), None), document, editor, &mut rig);
        }
        if chosen.is_some() || *cancel || modal.should_close() {
            windows.new = false;
        }
    }

    let floating = |p| {
        let order = ctx.layer_id_at(p).map(|layer| layer.order);
        order.is_some_and(|o| !matches!(o, egui::Order::Background | egui::Order::Tooltip))
    };
    editor.over_ui = windows.new
        || windows.unsaved.is_some()
        || ctx.egui_is_using_pointer()
        || ctx
            .pointer_latest_pos()
            .is_none_or(|p| !center.contains(p) || floating(p));
    editor.typing = ctx.egui_wants_keyboard_input();
    if editor.is_idle() && !buttons.any_pressed([MouseButton::Left, MouseButton::Right]) {
        document.commit();
    }
    Ok(())
}

fn replace(new: Document, document: &mut Document, editor: &mut Editor, rig: &mut Rig) {
    *document = new;
    editor.draft = None;
    editor.modal = None;
    editor.label = None;
    editor.selection = Selection::Nothing;
    *rig = Rig::over(document.map.terrain.size);
}

fn save_to(document: &mut Document, path: PathBuf, editor: &mut Editor) -> bool {
    match document.save(path) {
        Ok(()) => {
            editor.say(format!("« {} » enregistrée.", document.name()));
            true
        }
        Err(error) => {
            editor.say(format!("Enregistrement impossible : {error}"));
            false
        }
    }
}

fn metres(size: f32) -> String {
    if size >= 1000.0 {
        format!("{} km", size / 1000.0)
    } else {
        format!("{size:.0} m")
    }
}

fn help(editor: &Editor) -> &'static str {
    if let Some(modal) = &editor.modal {
        return match modal.action {
            Action::Grab => {
                "X, Y, Z : rester sur un axe   Chiffres : distance   Ctrl : pas de 1 m   Clic : valider   Échap : abandonner"
            }
            Action::Rotate => {
                "Chiffres : degrés   Ctrl : pas de 5°   Clic : valider   Échap : abandonner"
            }
            Action::Scale => {
                "Chiffres : facteur   Ctrl : pas de 0,1   Clic : valider   Échap : abandonner"
            }
        };
    }
    match editor.tool {
        Tool::Select if editor.selection != Selection::Nothing => {
            "G : déplacer, puis X, Y ou Z   R : tourner   S : échelle   Maj+D : dupliquer   X : effacer   F : cadrer   Échap : lâcher"
        }
        Tool::Select => {
            "Clic : choisir   Glisser : déplacer   ZQSD, flèches : avancer   Pavé numérique 7, 1, 3 : vues fixes"
        }
        Tool::Sculpt => {
            "Glisser : sculpter   Maj : inverser   Ctrl : lisser   PgPréc/PgSuiv : taille"
        }
        Tool::Landform => "Clic : poser   Glisser depuis le centre : choisir la taille",
        Tool::Surface => "Glisser : peindre   Maj : rendre au relief   PgPréc/PgSuiv : taille",
        Tool::Road if editor.draft.is_some() => {
            "Clic : point suivant   Cliquer-glisser : tirer sa flèche (Ctrl : 15°)   Double-clic ou Entrée : finir   Retour arrière : dernier point"
        }
        Tool::Road if editor.selection != Selection::Nothing => {
            "Tirez les flèches pour régler les angles (Ctrl : 15°)   Clic ailleurs : nouvelle route   Échap : lâcher"
        }
        Tool::Road => "Clic : commencer une route. Près d'une autre, elle s'y raccorde.",
        Tool::Plants | Tool::Trees => {
            "Glisser : planter   Maj : arracher   Ctrl : rendre au hasard"
        }
        Tool::Props => "Clic : poser   Glisser : orienter",
        Tool::Shafts => "Clic : poser des rayons de soleil   Glisser : leur largeur",
    }
}

/// Length of the road being drawn, and its steepest slope on the raw ground, in percent.
fn measure(draft: &Draft, to: Vec2, terrain: &AnimeTerrain) -> (f32, f32) {
    let points: Vec<_> = draft.points.iter().copied().chain([to]).collect();
    let (mut length, mut steepest) = (0.0, 0.0_f32);
    for w in points.windows(2) {
        let distance = w[0].distance(w[1]);
        let steps = (distance / 12.0).ceil().clamp(1.0, 60.0) as u32;
        let heights: Vec<_> = (0..=steps)
            .map(|i| terrain.ground_height(w[0].lerp(w[1], i as f32 / steps as f32)))
            .collect();
        for h in heights.windows(2) {
            steepest = steepest.max((h[1] - h[0]).abs() / (distance / steps as f32).max(1.0));
        }
        length += distance;
    }
    (length, steepest * 100.0)
}
