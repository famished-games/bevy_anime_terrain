//! Looking at the triangles, the shaders and what they cost.

use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
};
use bevy_anime_terrain::TerrainView;
use bevy_egui::egui::{self, Color32, Pos2, RichText, Sense, Ui};

/// Whether the figures show in the normal view too.
#[derive(Resource, Default)]
pub struct Figures(pub bool);

pub fn keys(
    codes: Res<ButtonInput<KeyCode>>,
    mut view: ResMut<TerrainView>,
    mut figures: ResMut<Figures>,
) {
    if codes.just_pressed(KeyCode::F3) {
        let back = codes.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        *view = view.step(if back { -1 } else { 1 });
    }
    if codes.just_pressed(KeyCode::F4) {
        figures.0 = !figures.0;
    }
}

fn name(view: TerrainView) -> &'static str {
    match view {
        TerrainView::Normal => "Normale",
        TerrainView::Wireframe => "Image + triangles",
        TerrainView::Triangles => "Triangles",
        TerrainView::Normals => "Orientation des faces",
        TerrainView::Levels => "Niveaux de détail",
        TerrainView::Light => "Lumière et ombres",
        TerrainView::Shaders => "Shaders",
    }
}

fn explanation(view: TerrainView) -> &'static str {
    match view {
        TerrainView::Normal => "",
        TerrainView::Wireframe => "Les bords des triangles, par-dessus l'image",
        TerrainView::Triangles => "Une couleur au hasard par triangle",
        TerrainView::Normals => "Rouge : vers l'est. Vert : vers le haut. Bleu : vers le sud",
        TerrainView::Levels => "Quelle version est dessinée, de la plus fine à la plus simple",
        TerrainView::Light => "Le soleil et les ombres, sur de l'argile blanche",
        TerrainView::Shaders => "Quelle partie des shaders dessine quoi",
    }
}

/// The choice of the view, in the bar at the top.
pub fn menu(ui: &mut Ui, view: &mut ResMut<TerrainView>) {
    let mut chosen = **view;
    let menu = egui::ComboBox::from_id_salt("view")
        .width(160.0)
        .selected_text(name(chosen))
        .show_ui(ui, |ui| {
            for view in TerrainView::ALL {
                ui.selectable_value(&mut chosen, view, name(view))
                    .on_hover_text(explanation(view));
            }
        });
    menu.response
        .on_hover_text("F3 : vue suivante   Maj+F3 : précédente   F4 : mesures");
    ui.label("Vue");
    // Every change makes the materials again.
    view.set_if_neq(chosen);
}

/// Sum of one measure over all passes.
fn total(diagnostics: &DiagnosticsStore, what: &str) -> f64 {
    diagnostics
        .iter()
        .filter(|d| d.path().as_str().ends_with(what))
        .filter_map(|d| d.smoothed())
        .sum()
}

/// 12 345 678 as 12,3 M.
fn short(count: f64) -> String {
    let text = match count {
        1e6.. => format!("{:.1} M", count / 1e6),
        1e3.. => format!("{:.0} k", count / 1e3),
        _ => format!("{count:.0}"),
    };
    text.replace('.', ",")
}

fn milliseconds(time: f64) -> String {
    format!("{time:.2} ms").replace('.', ",")
}

/// None for the many small steps which prepare the others.
fn pass_name(path: &str) -> Option<&'static str> {
    let name = match path {
        "main_opaque_pass_3d" => "Image",
        "main_transparent_pass_3d" => "Transparence",
        "plant_shadows" => "Ombres des arbres",
        "plant_culling" => "Tri des plantes",
        "per_view_shadow_pass" | "shadow_pass" => "Ombres des objets",
        "clustering" => "Lampes",
        _ => return None,
    };
    Some(name)
}

fn legend(ui: &mut Ui, colors: &[Srgba], names: &[&str]) {
    for (color, name) in colors.iter().zip(names) {
        ui.horizontal(|ui| {
            let (area, _) = ui.allocate_exact_size(egui::Vec2::splat(13.0), Sense::hover());
            let [r, g, b, _] = color.to_u8_array();
            ui.painter()
                .rect_filled(area, 3.0, Color32::from_rgb(r, g, b));
            ui.label(*name);
        });
    }
}

/// What the view means, and what it costs, in a corner of the view.
pub fn panel(
    ctx: &egui::Context,
    corner: Pos2,
    view: TerrainView,
    figures: &Figures,
    diagnostics: &DiagnosticsStore,
) {
    if view == TerrainView::Normal && !figures.0 {
        return;
    }
    let area = egui::Area::new("inspect".into()).fixed_pos(corner + egui::vec2(10.0, 10.0));
    area.show(ctx, |ui| {
        egui::Frame::window(ui.style()).show(ui, |ui| {
            ui.set_max_width(270.0);
            ui.label(RichText::new(name(view)).strong().size(16.0));
            if view != TerrainView::Normal {
                ui.weak(explanation(view));
            }
            match view {
                TerrainView::Levels => legend(
                    ui,
                    &TerrainView::DETAILS,
                    &[
                        "Tout le détail",
                        "Plante moyenne, sol 2× plus simple",
                        "Plante lointaine, sol 4×",
                        "Sol 8×",
                        "Sol 16×",
                        "Sol 32×",
                    ],
                ),
                TerrainView::Shaders => legend(
                    ui,
                    &TerrainView::PARTS,
                    &[
                        "Sol et eau",
                        "Routes",
                        "Herbe et fleurs",
                        "Feuillages",
                        "Bois et rochers",
                        "Arbres lointains (images 2D)",
                        "Objets",
                    ],
                ),
                _ => {}
            }
            ui.separator();
            let of = |path| {
                diagnostics
                    .get(path)
                    .and_then(|d| d.smoothed())
                    .unwrap_or_default()
            };
            let fps = of(&FrameTimeDiagnosticsPlugin::FPS);
            egui::Grid::new("figures").num_columns(2).show(ui, |ui| {
                let mut row = |name: &str, value: String| {
                    ui.label(name);
                    ui.monospace(value);
                    ui.end_row();
                };
                row("Images par seconde", format!("{fps:.0}"));
                row(
                    "Triangles envoyés",
                    short(total(diagnostics, "/clipper_invocations")),
                );
                row(
                    "Triangles à l'écran",
                    short(total(diagnostics, "/clipper_primitives_out")),
                );
                row(
                    "Pixels calculés",
                    short(total(diagnostics, "/fragment_shader_invocations")),
                );
                row(
                    "Carte graphique",
                    milliseconds(total(diagnostics, "/elapsed_gpu")),
                );
                let mut passes: Vec<_> = diagnostics
                    .iter()
                    .filter_map(|d| {
                        let path = d.path().as_str().strip_suffix("/elapsed_gpu")?;
                        Some((pass_name(path.rsplit('/').next()?)?, d.smoothed()?))
                    })
                    .collect();
                passes.sort_by(|a, b| b.1.total_cmp(&a.1));
                for (name, time) in passes.into_iter().filter(|(_, time)| *time > 0.05).take(5) {
                    row(&format!("   {name}"), milliseconds(time));
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_short() {
        assert_eq!(
            ["0", "950", "12 k", "3,4 M"],
            [0.0, 950.0, 12_300.0, 3_420_000.0].map(short)
        );
    }
}
