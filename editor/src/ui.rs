//! Panels: files on top, tools on the left, settings on the right, help at the bottom.

use std::{f32::consts::TAU, path::PathBuf};

use bevy::{diagnostic::FrameTimeDiagnosticsPlugin, prelude::*, window::WindowCloseRequested};
use bevy_anime_terrain::{
    AnimeTerrain, AnimeTerrainStyle, CenterLine, GrassSource, Habitat, HeightSource, Landform,
    LandformKind, PlanNodeKind, PlantMesh, Prop, RoadProfile, ScatterLayer, Shading, Surface,
    SurfaceRules, TerrainData,
};
use bevy_egui::{
    egui::{self, Align, Color32, DragValue, Layout, RichText, Slider, Ui, UiBuilder},
    EguiContexts,
};

use crate::{
    camera::{Rig, Sun},
    document::{pretty, AssetFolder, Document, FileDialogs, Map, Purpose},
    tools::{Draft, Editor, Sculpt, Selection, Tool, NODE_KINDS},
};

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
}

type Template = (&'static str, &'static str, f32, fn() -> Map);

/// A name on a button, and what it makes.
type Preset<T> = (&'static str, fn() -> T);

fn map(terrain: AnimeTerrain, style: AnimeTerrainStyle) -> Map {
    Map { terrain, style }
}

/// Name, description and usual size of the maps to start from.
const TEMPLATES: [Template; 7] = [
    ("Plaine vide", "Un sol plat couvert d'herbe, pour tout modeler soi-même.", 200.0, || {
        map(
            AnimeTerrain {
                height: HeightSource::Flat,
                grass: GrassSource::Everywhere,
                surfaces: SurfaceRules { rock_slope: Some(0.8), ..default() },
                ..default()
            },
            AnimeTerrainStyle::meadow(),
        )
    }),
    ("Prairie", "Collines douces, chemins de terre et fleurs.", 200.0, || {
        map(AnimeTerrain::default(), AnimeTerrainStyle::meadow())
    }),
    ("Montagnes", "Crêtes, falaises, sommets enneigés et sapins.", 600.0, || {
        map(AnimeTerrain::mountains(), AnimeTerrainStyle::alpine())
    }),
    ("Îles", "Mer, plages et falaises.", 500.0, || {
        map(AnimeTerrain::islands(), AnimeTerrainStyle::coast())
    }),
    ("Hiver", "Collines sous la neige.", 300.0, || {
        map(AnimeTerrain::winter(), AnimeTerrainStyle::winter())
    }),
    ("Coquelicots", "Une mer de fleurs rouges.", 200.0, || {
        map(AnimeTerrain::poppy_field(), AnimeTerrainStyle::poppies())
    }),
    ("Champ de bataille", "Boue, cratères, tranchées et barbelés.", 200.0, || {
        map(AnimeTerrain::battlefield(), AnimeTerrainStyle::battlefield())
    }),
];

const STYLES: [Preset<AnimeTerrainStyle>; 8] = [
    ("Prairie", AnimeTerrainStyle::meadow),
    ("Ensoleillé", AnimeTerrainStyle::sunny),
    ("Automne", AnimeTerrainStyle::autumn),
    ("Montagne", AnimeTerrainStyle::alpine),
    ("Côte", AnimeTerrainStyle::coast),
    ("Hiver", AnimeTerrainStyle::winter),
    ("Coquelicots", AnimeTerrainStyle::poppies),
    ("Champ de bataille", AnimeTerrainStyle::battlefield),
];

const PROFILES: [Preset<RoadProfile>; 4] = [
    ("Campagne", RoadProfile::country),
    ("Rue", RoadProfile::street),
    ("Avenue", RoadProfile::avenue),
    ("Voie étroite", RoadProfile::lane),
];

const PLANTS: [Preset<ScatterLayer>; 10] = [
    ("Herbe", ScatterLayer::grass),
    ("Fleurs", ScatterLayer::flowers),
    ("Coquelicots", ScatterLayer::poppies),
    ("Arbres", ScatterLayer::trees),
    ("Sapins", ScatterLayer::pines),
    ("Sapins enneigés", ScatterLayer::snowy_pines),
    ("Rochers", ScatterLayer::rocks),
    ("Arbres morts", ScatterLayer::dead_trees),
    ("Barbelés", ScatterLayer::barbed_wire),
    ("Objets", ScatterLayer::objects),
];

fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "Sélection",
        Tool::Sculpt => "Sculpter",
        Tool::Landform => "Reliefs",
        Tool::Surface => "Sol",
        Tool::Road => "Routes",
        Tool::Plants => "Plantes",
        Tool::Props => "Objets",
    }
}

fn surface_name(surface: Surface) -> &'static str {
    match surface {
        Surface::Grass => "Herbe",
        Surface::Dirt => "Terre",
        Surface::Rock => "Roche",
        Surface::Snow => "Neige",
        Surface::Sand => "Sable",
    }
}

fn landform_name(kind: LandformKind) -> &'static str {
    match kind {
        LandformKind::Hill => "Colline",
        LandformKind::Mountain => "Montagne",
        LandformKind::Plateau => "Plateau à falaises",
        LandformKind::Basin => "Cuvette",
    }
}

fn habitat_name(habitat: Habitat) -> &'static str {
    match habitat {
        Habitat::Grass => "Herbe",
        Habitat::BareGround => "Terre et sable",
        Habitat::Soil => "Herbe, terre et neige",
        Habitat::Rock => "Roche",
        Habitat::Snow => "Neige",
        Habitat::Sand => "Sable",
        Habitat::Anywhere => "Partout",
    }
}

fn mesh_name(mesh: &PlantMesh) -> String {
    match mesh {
        PlantMesh::Grass | PlantMesh::GrassFar => "Herbe".into(),
        PlantMesh::Flower => "Fleurs".into(),
        PlantMesh::Poppy | PlantMesh::PoppyMiddle | PlantMesh::PoppyFar => "Coquelicots".into(),
        PlantMesh::DeadTree => "Arbres morts".into(),
        PlantMesh::BarbedWire | PlantMesh::BarbedWireFar => "Barbelés".into(),
        PlantMesh::Pine | PlantMesh::PineFar => "Sapins".into(),
        PlantMesh::SnowyPine | PlantMesh::SnowyPineFar => "Sapins enneigés".into(),
        PlantMesh::Tree | PlantMesh::TreeFar => "Arbres".into(),
        PlantMesh::Rock => "Rochers".into(),
        PlantMesh::File(path) if path.is_empty() => "(choisir un modèle)".into(),
        PlantMesh::File(path) => pretty(path),
        PlantMesh::Custom(_) => "Maillage du jeu".into(),
    }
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
    mut sun: ResMut<Sun>,
    mut rig: Single<&mut Rig>,
    mut closing: MessageReader<WindowCloseRequested>,
    mut exit: MessageWriter<AppExit>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    terrain: Option<Single<&TerrainData>>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let (editor, document, windows) = (&mut *editor, &mut *document, &mut *windows);

    let mut next = None;
    let save = |document: &mut Document, dialogs: &mut FileDialogs, root: &PathBuf, editor: &mut Editor| {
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
        (key(egui::Key::S), input.modifiers.shift, key(egui::Key::O), key(egui::Key::N))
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
        UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.viewport_rect()),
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
            if ui.button("Enregistrer sous…").on_hover_text("Ctrl+Maj+S").clicked() {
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
                    ui.weak(format!("x {:.0}   z {:.0}   hauteur {height:.1} m", p.x, p.y));
                }
                if let (Some(draft), Some(p)) = (&editor.draft, editor.hover) {
                    let (length, slope) = measure(draft, p, &document.map.terrain);
                    let color = if slope > 12.0 { Color32::from_rgb(0xFF, 0x9A, 0x5A) } else { Color32::LIGHT_GREEN };
                    ui.colored_label(color, format!("{length:.0} m, pente {slope:.0} %"));
                }
            });
        });
    });

    egui::Panel::left("tools").resizable(false).default_size(118.0).show(&mut root, |ui| {
        ui.add_space(6.0);
        for (i, tool) in Tool::ALL.into_iter().enumerate() {
            let text = RichText::new(format!("{}  {}", i + 1, tool_name(tool))).size(14.5);
            let button = egui::Button::selectable(editor.tool == tool, text);
            if ui.add_sized([ui.available_width(), 34.0], button).clicked() {
                editor.choose(tool, document);
            }
        }
    });

    egui::Panel::right("settings").resizable(true).default_size(310.0).show(&mut root, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading(tool_name(editor.tool));
            tool_settings(ui, editor, document, &mut assets, &mut dialogs);
            selected(ui, editor, document, &assets);
            ui.add_space(8.0);
            ui.separator();
            let map = &mut document.map;
            section(ui, "Terrain", false, |ui| terrain_settings(ui, &mut map.terrain));
            section(ui, "Eau, neige et falaises", false, |ui| cover_settings(ui, &mut map.terrain));
            // Already shown by the tool itself.
            if editor.tool != Tool::Plants {
                section(ui, "Plantes", false, |ui| {
                    plant_list(ui, editor, &mut map.terrain, &assets.models)
                });
            }
            section(ui, "Ambiance", false, |ui| ambience(ui, &mut map.style, &mut sun));
        });
    });
    let center = root.available_rect_before_wrap();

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
            ui.label(format!("« {} » a changé depuis le dernier enregistrement.", document.name()));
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
                    if ui.add_sized([150.0, 30.0], egui::Button::new(text)).clicked() {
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

    let floating = |p| ctx.layer_id_at(p).is_some_and(|l| l.order != egui::Order::Background);
    editor.over_ui = windows.new
        || windows.unsaved.is_some()
        || ctx.egui_is_using_pointer()
        || ctx.pointer_latest_pos().is_none_or(|p| !center.contains(p) || floating(p));
    editor.typing = ctx.egui_wants_keyboard_input();
    if editor.is_idle() && !buttons.any_pressed([MouseButton::Left, MouseButton::Right]) {
        document.commit();
    }
    Ok(())
}

fn replace(new: Document, document: &mut Document, editor: &mut Editor, rig: &mut Rig) {
    *document = new;
    editor.draft = None;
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
    if size >= 1000.0 { format!("{} km", size / 1000.0) } else { format!("{size:.0} m") }
}

fn help(editor: &Editor) -> &'static str {
    match editor.tool {
        Tool::Select => "Clic : choisir   Glisser : déplacer   Suppr : effacer   Ctrl+D : dupliquer   F : cadrer",
        Tool::Sculpt => "Glisser : sculpter   Maj : inverser   Ctrl : lisser   PgPréc/PgSuiv : taille",
        Tool::Landform => "Clic : poser   Glisser depuis le centre : choisir la taille",
        Tool::Surface => "Glisser : peindre   Maj : rendre au relief   PgPréc/PgSuiv : taille",
        Tool::Road if editor.draft.is_some() => {
            "Clic : point suivant   Double-clic ou Entrée : finir   Retour arrière : dernier point   Échap : abandonner"
        }
        Tool::Road => "Clic : commencer une route. Près d'une autre, elle s'y raccorde.",
        Tool::Plants => "Glisser : planter   Maj : arracher   Ctrl : rendre au hasard",
        Tool::Props => "Clic : poser   Glisser : orienter",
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

fn section(ui: &mut Ui, title: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(title).strong().size(15.0)).default_open(open).show(ui, add);
}

fn slider(ui: &mut Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>) -> egui::Response {
    ui.add(Slider::new(value, range).text(name).max_decimals(2))
}

/// For values that span several orders of magnitude.
fn wide(ui: &mut Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>) -> egui::Response {
    ui.add(Slider::new(value, range).text(name).logarithmic(true).max_decimals(3))
}

fn color(ui: &mut Ui, name: &str, value: &mut Color) {
    ui.horizontal(|ui| {
        color_button(ui, value);
        ui.label(name);
    });
}

fn color_button(ui: &mut Ui, value: &mut Color) {
    let [r, g, b, _] = value.to_srgba().to_u8_array();
    let mut srgb = [r, g, b];
    if ui.color_edit_button_srgb(&mut srgb).changed() {
        *value = Color::srgb_u8(srgb[0], srgb[1], srgb[2]);
    }
}

fn model_list(ui: &mut Ui, models: &[String], chosen: &mut String) {
    if models.is_empty() {
        ui.weak("Aucun modèle .glb dans le dossier assets.");
    }
    for model in models {
        let name = ui.selectable_label(chosen == model, pretty(model));
        if name.on_hover_text(model).clicked() {
            chosen.clone_from(model);
        }
    }
}

fn brush(ui: &mut Ui, editor: &mut Editor) {
    ui.add(Slider::new(&mut editor.radius, 1.0..=150.0).text("Taille").logarithmic(true).suffix(" m").max_decimals(1));
    slider(ui, "Force", &mut editor.strength, 0.02..=1.0);
    slider(ui, "Douceur", &mut editor.softness, 0.0..=1.0);
}

fn tool_settings(
    ui: &mut Ui,
    editor: &mut Editor,
    document: &mut Document,
    assets: &mut AssetFolder,
    dialogs: &mut FileDialogs,
) {
    match editor.tool {
        Tool::Select => {
            if editor.selection == Selection::Nothing {
                ui.label("Cliquez sur une route, un relief ou un objet pour le déplacer ou le régler.");
            }
        }
        Tool::Sculpt => {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut editor.sculpt, Sculpt::Raise, "Monter");
                ui.selectable_value(&mut editor.sculpt, Sculpt::Lower, "Creuser");
                ui.selectable_value(&mut editor.sculpt, Sculpt::Smooth, "Lisser");
                ui.selectable_value(&mut editor.sculpt, Sculpt::Flatten, "Aplanir");
            });
            brush(ui, editor);
            let sculpt = &mut document.map.terrain.sculpt;
            if ui.add_enabled(!sculpt.is_empty(), egui::Button::new("Effacer toute la sculpture")).clicked() {
                sculpt.clear();
            }
        }
        Tool::Landform => {
            ui.horizontal_wrapped(|ui| {
                for kind in LandformKind::ALL {
                    ui.selectable_value(&mut editor.landform, kind, landform_name(kind));
                }
            });
        }
        Tool::Surface => {
            ui.horizontal_wrapped(|ui| {
                for surface in Surface::ALL {
                    ui.selectable_value(&mut editor.surface, Some(surface), surface_name(surface));
                }
                ui.selectable_value(&mut editor.surface, None, "Automatique")
                    .on_hover_text("Efface la peinture : le sol suit de nouveau le relief");
            });
            brush(ui, editor);
            let paint = &mut document.map.terrain.paint;
            if ui.add_enabled(!paint.is_empty(), egui::Button::new("Effacer toute la peinture")).clicked() {
                paint.clear();
            }
        }
        Tool::Road => profile(ui, &mut editor.profile, true),
        Tool::Plants => {
            let layers = &document.map.terrain.layers;
            if layers.is_empty() {
                ui.label("Ajoutez une plante ci-dessous.");
            }
            ui.horizontal_wrapped(|ui| {
                for (i, layer) in layers.iter().enumerate() {
                    ui.selectable_value(&mut editor.layer, i, mesh_name(&layer.mesh));
                }
            });
            brush(ui, editor);
            ui.separator();
            plant_list(ui, editor, &mut document.map.terrain, &assets.models);
        }
        Tool::Props => {
            ui.horizontal(|ui| {
                if ui.button("Importer…").on_hover_text("Copie un modèle dans assets/models").clicked() {
                    dialogs.ask(Purpose::Import, &assets.root, "");
                }
                if ui.button("Actualiser").on_hover_text("Relit le dossier assets").clicked() {
                    assets.refresh();
                }
            });
            model_list(ui, &assets.models, &mut editor.prop);
            wide(ui, "Échelle", &mut editor.prop_scale, 0.05..=20.0);
            ui.checkbox(&mut editor.random_yaw, "Orientation au hasard");
        }
    }
}

fn profile(ui: &mut Ui, profile: &mut RoadProfile, open: bool) {
    ui.horizontal_wrapped(|ui| {
        for (name, make) in PROFILES {
            let preset = make();
            if ui.selectable_label(*profile == preset, name).clicked() {
                *profile = preset;
            }
        }
    });
    egui::CollapsingHeader::new("Détails").default_open(open).show(ui, |ui| {
        ui.add(Slider::new(&mut profile.lanes, 1..=8).text("Voies"));
        slider(ui, "Largeur d'une voie", &mut profile.lane_width, 2.0..=6.0);
        slider(ui, "Trottoirs", &mut profile.sidewalk, 0.0..=6.0);
        slider(ui, "Écart des lampadaires", &mut profile.lamp_spacing, 0.0..=60.0);
        slider(ui, "Rayon des coins", &mut profile.corner_radius, 1.0..=20.0);
        slider(ui, "Lissage du relief", &mut profile.smoothing, 1.0..=80.0)
            .on_hover_text("Plus il est grand, plus la route creuse et remblaie le terrain");
        egui::ComboBox::from_label("Ligne centrale")
            .selected_text(line_name(profile.center_line))
            .show_ui(ui, |ui| {
                for line in [CenterLine::None, CenterLine::Dashed, CenterLine::Solid, CenterLine::Double] {
                    ui.selectable_value(&mut profile.center_line, line, line_name(line));
                }
            });
        ui.checkbox(&mut profile.edge_lines, "Lignes de bord");
        ui.checkbox(&mut profile.crosswalks, "Passages piétons");
    });
}

fn line_name(line: CenterLine) -> &'static str {
    match line {
        CenterLine::None => "aucune",
        CenterLine::Dashed => "pointillés",
        CenterLine::Solid => "continue",
        CenterLine::Double => "double",
    }
}

/// Settings of what is selected.
fn selected(ui: &mut Ui, editor: &mut Editor, document: &mut Document, assets: &AssetFolder) {
    let terrain = &mut document.map.terrain;
    let plan = &mut terrain.road_plan;
    let title = |ui: &mut Ui, text: &str| {
        ui.add_space(6.0);
        ui.separator();
        ui.label(RichText::new(text).strong().size(15.0));
    };
    match editor.selection {
        Selection::Landform(i) | Selection::Rim(i) => {
            let Some(landform) = terrain.landforms.get_mut(i) else { return };
            title(ui, landform_name(landform.kind));
            landform_settings(ui, landform);
        }
        Selection::Prop(i) => {
            let Some(prop) = terrain.props.get_mut(i) else { return };
            title(ui, &pretty(&prop.asset));
            prop_settings(ui, prop, &assets.models);
        }
        Selection::Node(i) => {
            let roads = plan.degree(i);
            let Some(node) = plan.nodes.get_mut(i) else { return };
            title(ui, if roads > 2 { "Carrefour" } else { "Point de route" });
            ui.horizontal_wrapped(|ui| {
                for (name, kind) in NODE_KINDS {
                    let same = std::mem::discriminant(&node.kind) == std::mem::discriminant(&kind);
                    let useful = !matches!(kind, PlanNodeKind::DeadEnd { .. }) || roads == 1;
                    if ui.add_enabled(useful, egui::Button::selectable(same, name)).clicked() && !same {
                        node.kind = kind;
                    }
                }
            });
            if let PlanNodeKind::Roundabout { radius } | PlanNodeKind::DeadEnd { radius } = &mut node.kind {
                slider(ui, "Rayon", radius, 5.0..=50.0);
            }
        }
        Selection::Road(i) | Selection::Via(i, _) => {
            let Some(road) = plan.roads.get_mut(i) else { return };
            title(ui, "Route");
            profile(ui, &mut road.profile, false);
            ui.weak("Tirez sur la route pour la courber.");
        }
        Selection::Nothing => return,
    }
    if ui.button("Supprimer").on_hover_text("Suppr").clicked() {
        std::mem::take(&mut editor.selection).delete(&mut document.map.terrain);
    }
}

fn landform_settings(ui: &mut Ui, landform: &mut Landform) {
    egui::ComboBox::from_label("Forme").selected_text(landform_name(landform.kind)).show_ui(ui, |ui| {
        for kind in LandformKind::ALL {
            ui.selectable_value(&mut landform.kind, kind, landform_name(kind));
        }
    });
    wide(ui, "Rayon", &mut landform.radius, 2.0..=2000.0);
    slider(ui, "Hauteur", &mut landform.height, -100.0..=400.0);
    slider(ui, "Irrégularité", &mut landform.roughness, 0.0..=1.0);
    slider(ui, "Allongement", &mut landform.stretch, 0.2..=5.0);
    let mut degrees = landform.rotation.to_degrees();
    if slider(ui, "Rotation", &mut degrees, -180.0..=180.0).changed() {
        landform.rotation = degrees.to_radians();
    }
    if ui.button("Autre forme").clicked() {
        landform.seed = landform.seed.wrapping_add(1);
    }
}

fn prop_settings(ui: &mut Ui, prop: &mut Prop, models: &[String]) {
    egui::ComboBox::from_label("Modèle").selected_text(pretty(&prop.asset)).show_ui(ui, |ui| {
        model_list(ui, models, &mut prop.asset);
    });
    wide(ui, "Échelle", &mut prop.scale, 0.05..=20.0);
    let mut degrees = prop.yaw.rem_euclid(TAU).to_degrees();
    if slider(ui, "Orientation", &mut degrees, 0.0..=360.0).changed() {
        prop.yaw = degrees.to_radians();
    }
    slider(ui, "Hauteur au-dessus du sol", &mut prop.lift, -10.0..=50.0);
    ui.checkbox(&mut prop.align, "Suivre la pente");
}

fn terrain_settings(ui: &mut Ui, terrain: &mut AnimeTerrain) {
    ui.horizontal(|ui| {
        ui.label("Taille");
        ui.add(DragValue::new(&mut terrain.size.x).range(20.0..=8000.0).suffix(" m").update_while_editing(false));
        ui.label("×");
        ui.add(DragValue::new(&mut terrain.size.y).range(20.0..=8000.0).suffix(" m").update_while_editing(false));
    });
    ui.horizontal(|ui| {
        ui.label("Graine");
        ui.add(DragValue::new(&mut terrain.seed));
        if ui.button("Autre terrain").clicked() {
            terrain.seed = terrain.seed.wrapping_add(1);
        }
    });
    let sources: [Preset<HeightSource>; 5] = [
        ("Plat", || HeightSource::Flat),
        ("Collines", || HeightSource::Hills { amplitude: 7.0, wavelength: 45.0 }),
        ("Montagnes", || HeightSource::Mountains { amplitude: 130.0, wavelength: 260.0 }),
        ("Îles", || HeightSource::Islands { amplitude: 34.0, wavelength: 190.0 }),
        ("Champ de bataille", || AnimeTerrain::battlefield().height),
    ];
    ui.label("Relief de base");
    ui.horizontal_wrapped(|ui| {
        for (name, make) in sources {
            let source = make();
            let same = std::mem::discriminant(&terrain.height) == std::mem::discriminant(&source);
            if ui.selectable_label(same, name).clicked() && !same {
                terrain.height = source;
            }
        }
    });
    match &mut terrain.height {
        HeightSource::Hills { amplitude, wavelength }
        | HeightSource::Mountains { amplitude, wavelength }
        | HeightSource::Islands { amplitude, wavelength } => {
            wide(ui, "Hauteur", amplitude, 0.5..=500.0);
            wide(ui, "Étendue", wavelength, 10.0..=2000.0);
        }
        HeightSource::Battlefield { amplitude, wavelength, crater_radius, trench_depth, trench_spacing } => {
            slider(ui, "Hauteur", amplitude, 0.0..=20.0);
            wide(ui, "Étendue", wavelength, 10.0..=500.0);
            slider(ui, "Cratères", crater_radius, 0.5..=12.0);
            slider(ui, "Profondeur des tranchées", trench_depth, 0.0..=4.0);
            slider(ui, "Écart des tranchées", trench_spacing, 20.0..=200.0);
        }
        _ => {}
    }
    let sources: [Preset<GrassSource>; 4] = [
        ("Partout", || GrassSource::Everywhere),
        ("Avec des chemins", || GrassSource::Paths { width: 2.6, spacing: 38.0 }),
        ("Par plaques", || GrassSource::Patches { coverage: 0.5, size: 15.0 }),
        ("Nulle part", || GrassSource::Nowhere),
    ];
    ui.label("Herbe");
    ui.horizontal_wrapped(|ui| {
        for (name, make) in sources {
            let source = make();
            let same = std::mem::discriminant(&terrain.grass) == std::mem::discriminant(&source);
            if ui.selectable_label(same, name).clicked() && !same {
                terrain.grass = source;
            }
        }
    });
    match &mut terrain.grass {
        GrassSource::Paths { width, spacing } => {
            slider(ui, "Largeur des chemins", width, 0.5..=10.0);
            wide(ui, "Écart des chemins", spacing, 10.0..=500.0);
        }
        GrassSource::Patches { coverage, size } => {
            slider(ui, "Part du sol", coverage, 0.0..=1.0);
            wide(ui, "Taille des plaques", size, 2.0..=200.0);
        }
        _ => {}
    }
    egui::CollapsingHeader::new("Finesse").show(ui, |ui| {
        wide(ui, "Maille du sol", &mut terrain.cell_size, 0.2..=4.0);
        wide(ui, "Maille de la peinture", &mut terrain.map_texel, 0.08..=2.0);
        ui.checkbox(&mut terrain.ground_casts_shadows, "Le relief projette des ombres");
    });
}

/// A setting that can be turned off.
fn optional(ui: &mut Ui, name: &str, value: &mut Option<f32>, usual: f32, range: std::ops::RangeInclusive<f32>) {
    let mut on = value.is_some();
    if ui.checkbox(&mut on, name).changed() {
        *value = on.then_some(usual);
    }
    if let Some(value) = value {
        ui.indent(name, |ui| ui.add(Slider::new(value, range).max_decimals(2)));
    }
}

fn cover_settings(ui: &mut Ui, terrain: &mut AnimeTerrain) {
    optional(ui, "Eau, jusqu'à la hauteur", &mut terrain.water_level, 0.0, -50.0..=100.0);
    if terrain.water_level.is_some() {
        ui.checkbox(&mut terrain.sea, "Mer ouverte, avec des vagues");
        slider(ui, "Plages", &mut terrain.surfaces.beach, 0.0..=10.0);
    }
    optional(ui, "Neige, à partir de la hauteur", &mut terrain.surfaces.snow_line, 20.0, -50.0..=400.0);
    let mut degrees = terrain.surfaces.rock_slope.map(f32::to_degrees);
    let before = degrees;
    optional(ui, "Roche, au-delà d'une pente de (degrés)", &mut degrees, 42.0, 10.0..=80.0);
    if degrees != before {
        terrain.surfaces.rock_slope = degrees.map(f32::to_radians);
    }
    slider(ui, "Falaises", &mut terrain.cliffs, 0.0..=1.0);
    if terrain.cliffs > 0.0 {
        slider(ui, "Hauteur des falaises", &mut terrain.cliff_height, 2.0..=60.0);
    }
}

fn plant_list(ui: &mut Ui, editor: &mut Editor, terrain: &mut AnimeTerrain, models: &[String]) {
    let mut removed = None;
    for (i, layer) in terrain.layers.iter_mut().enumerate() {
        let title = RichText::new(mesh_name(&layer.mesh));
        egui::CollapsingHeader::new(title).id_salt(("layer", i)).show(ui, |ui| {
            layer_settings(ui, layer, models);
            if ui.button("Retirer cette plante").clicked() {
                removed = Some(i);
            }
        });
    }
    if let Some(i) = removed {
        terrain.layers.remove(i);
    }
    ui.menu_button("Ajouter…", |ui| {
        let mut added = None;
        for (name, make) in PLANTS {
            if name != "Objets" && ui.button(name).clicked() {
                added = Some(make());
            }
        }
        ui.separator();
        if models.is_empty() {
            ui.weak("Vos modèles .glb du dossier assets apparaîtront ici.");
        }
        for model in models {
            if ui.button(pretty(model)).on_hover_text(model).clicked() {
                added = Some(ScatterLayer {
                    mesh: PlantMesh::File(model.clone()),
                    far_mesh: None,
                    habitat: Habitat::Soil,
                    density: 0.2,
                    max_distance: 250.0,
                    ..ScatterLayer::objects()
                });
            }
        }
        if let Some(layer) = added {
            terrain.layers.push(layer);
            editor.layer = terrain.layers.len() - 1;
            ui.close();
        }
    });
}

fn layer_settings(ui: &mut Ui, layer: &mut ScatterLayer, models: &[String]) {
    if let PlantMesh::File(path) = &mut layer.mesh {
        egui::ComboBox::from_label("Modèle").selected_text(pretty(path)).show_ui(ui, |ui| {
            model_list(ui, models, path);
        });
        let mut far = match &layer.far_mesh {
            Some(PlantMesh::File(path)) => path.clone(),
            _ => String::new(),
        };
        let before = far.clone();
        let text = if far.is_empty() { "le même".into() } else { pretty(&far) };
        egui::ComboBox::from_label("Modèle de loin").selected_text(text).show_ui(ui, |ui| {
            ui.selectable_value(&mut far, String::new(), "le même");
            model_list(ui, models, &mut far);
        });
        if far != before {
            layer.far_mesh = (!far.is_empty()).then_some(PlantMesh::File(far));
        }
    }
    wide(ui, "Densité (par m²)", &mut layer.density, 0.001..=60.0);
    wide(ui, "Hauteur", &mut layer.height, 0.05..=10.0);
    wide(ui, "Largeur", &mut layer.width, 0.05..=10.0);
    slider(ui, "Variation", &mut layer.size_variation, 0.0..=0.9);
    slider(ui, "Part du sol", &mut layer.coverage, 0.0..=1.0)
        .on_hover_text("À 0, seulement là où vous en peignez");
    if layer.coverage > 0.0 && layer.coverage < 1.0 {
        wide(ui, "Taille des massifs", &mut layer.patch_size, 1.0..=200.0);
    }
    egui::ComboBox::from_label("Pousse sur").selected_text(habitat_name(layer.habitat)).show_ui(ui, |ui| {
        for habitat in Habitat::ALL {
            ui.selectable_value(&mut layer.habitat, habitat, habitat_name(habitat));
        }
    });
    if layer.mesh != PlantMesh::Grass {
        ui.horizontal(|ui| {
            layer.tints.iter_mut().for_each(|tint| color_button(ui, tint));
            color_button(ui, &mut layer.center);
            ui.label("Couleurs");
        });
        let name = |shading| match shading {
            Shading::Flat => "Plat",
            Shading::Relief => "Suit le relief",
            Shading::Faceted => "Objet à facettes",
        };
        egui::ComboBox::from_label("Éclairage").selected_text(name(layer.shading)).show_ui(ui, |ui| {
            for shading in [Shading::Flat, Shading::Relief, Shading::Faceted] {
                ui.selectable_value(&mut layer.shading, shading, name(shading));
            }
        });
    }
    slider(ui, "Vent", &mut layer.wind_response, 0.0..=1.5);
    wide(ui, "Visible jusqu'à", &mut layer.max_distance, 10.0..=3000.0);
    wide(ui, "Dense jusqu'à", &mut layer.full_density_distance, 2.0..=500.0);
    slider(ui, "Densité au loin", &mut layer.min_density, 0.01..=1.0);
    if !layer.painted.is_empty() && ui.button("Effacer ce qui est peint").clicked() {
        layer.painted.clear();
    }
}

fn ambience(ui: &mut Ui, style: &mut AnimeTerrainStyle, sun: &mut Sun) {
    ui.horizontal_wrapped(|ui| {
        for (name, make) in STYLES {
            if ui.button(name).clicked() {
                *style = make();
            }
        }
    });
    let mut end = style.haze_range.y;
    if wide(ui, "Distance de vue", &mut end, 50.0..=4000.0)
        .on_hover_text("Le premier réglage à baisser si le jeu rame")
        .changed()
    {
        let start = style.haze_range.x / style.haze_range.y.max(1.0);
        style.haze_range = Vec2::new(end * start, end);
    }
    color(ui, "Ciel et brume", &mut style.haze);
    egui::CollapsingHeader::new("Couleurs").show(ui, |ui| {
        let ([grass, light_grass], [dirt, dark_dirt]) = (&mut style.grass, &mut style.dirt);
        let [rock, strata] = &mut style.rock;
        for (name, value) in [
            ("Herbe sombre", grass),
            ("Herbe claire", light_grass),
            ("Ombre de l'herbe", &mut style.grass_shadow),
            ("Lumière de l'herbe", &mut style.grass_highlight),
            ("Terre claire", dirt),
            ("Terre sombre", dark_dirt),
            ("Ombre de la terre", &mut style.dirt_shadow),
            ("Roche", rock),
            ("Strates", strata),
            ("Ombre de la roche", &mut style.rock_shadow),
            ("Neige", &mut style.snow),
            ("Ombre de la neige", &mut style.snow_shadow),
            ("Sable", &mut style.sand),
            ("Ombre du sable", &mut style.sand_shadow),
            ("Eau", &mut style.water),
            ("Eau peu profonde", &mut style.shallow_water),
            ("Écume", &mut style.foam),
            ("Bitume", &mut style.asphalt),
            ("Ombre du bitume", &mut style.asphalt_shadow),
            ("Peinture des routes", &mut style.road_lines),
            ("Trottoirs", &mut style.sidewalk),
        ] {
            color(ui, name, value);
        }
    });
    egui::CollapsingHeader::new("Ombres et vent").show(ui, |ui| {
        slider(ui, "Seuil de l'ombre", &mut style.shadow_threshold, 0.0..=1.0);
        slider(ui, "Seuil de la lumière", &mut style.highlight_threshold, 0.0..=1.2);
        slider(ui, "Adoucissement", &mut style.softness, 0.0..=0.4);
        slider(ui, "Coups de pinceau", &mut style.brush, 0.0..=0.6);
        slider(ui, "Humidité", &mut style.wetness, 0.0..=1.0);
        slider(ui, "Force du vent", &mut style.wind_strength, 0.0..=1.5);
        slider(ui, "Vitesse du vent", &mut style.wind_speed, 0.0..=20.0);
        slider(ui, "Longueur des vagues", &mut style.wind_wavelength, 2.0..=60.0);
    });
    ui.add_space(4.0);
    ui.weak("Soleil de l'éditeur (non enregistré)");
    let mut moved = false;
    let (mut around, mut height) = (sun.around, sun.height);
    moved |= slider(ui, "Direction", &mut around, -180.0..=180.0).changed();
    moved |= slider(ui, "Hauteur du soleil", &mut height, 5.0..=90.0).changed();
    if moved {
        (sun.around, sun.height) = (around, height);
    }
}
