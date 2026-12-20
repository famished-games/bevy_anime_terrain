//! The cube in the corner of the view: click a face to look straight at it, drag it to
//! turn around.

use bevy::prelude::*;
use bevy_egui::egui::{
    self, Align2, Color32, FontId, Pos2, Sense, Shape, Stroke, Ui, epaint::TextShape,
};

use crate::camera::{Face, Rig};

const SIDE: f32 = 118.0;
/// Half an edge, in pixels.
const HALF: f32 = 31.0;

/// For each face: where it looks, then the right and the top of its name.
fn frame(face: Face) -> [Vec3; 3] {
    match face {
        Face::Top => [Vec3::Y, Vec3::X, Vec3::NEG_Z],
        Face::Front => [Vec3::Z, Vec3::X, Vec3::Y],
        Face::Back => [Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y],
        Face::Right => [Vec3::X, Vec3::NEG_Z, Vec3::Y],
        Face::Left => [Vec3::NEG_X, Vec3::Z, Vec3::Y],
    }
}

fn name(face: Face) -> &'static str {
    match face {
        Face::Top => "DESSUS",
        Face::Front => "FACE",
        Face::Back => "ARRIÈRE",
        Face::Right => "DROITE",
        Face::Left => "GAUCHE",
    }
}

/// On the screen, from the centre of the cube.
fn flat(p: Vec3, view: Quat) -> egui::Vec2 {
    let p = view.inverse() * p;
    egui::vec2(p.x, -p.y) * HALF
}

/// Corners of the faces turned towards the camera.
fn faces(view: Quat) -> impl Iterator<Item = (Face, [egui::Vec2; 4])> {
    Face::ALL.into_iter().filter_map(move |face| {
        let [normal, right, up] = frame(face);
        let corner = |x: f32, y: f32| flat(normal + right * x + up * y, view);
        let toward = (view.inverse() * normal).z;
        (toward > 0.02).then(|| {
            (
                face,
                [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ],
            )
        })
    })
}

/// Whether a point is in a convex shape.
fn inside(p: egui::Vec2, corners: &[egui::Vec2; 4]) -> bool {
    let side = |i: usize| {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
    };
    (0..4).all(|i| side(i) >= 0.0) || (0..4).all(|i| side(i) <= 0.0)
}

pub fn face_at(p: egui::Vec2, view: Quat) -> Option<Face> {
    faces(view)
        .find(|(_, corners)| inside(p, corners))
        .map(|(face, _)| face)
}

pub fn show(ctx: &egui::Context, corner: Pos2, rig: &mut Rig) {
    egui::Area::new("cube".into())
        .fixed_pos(corner + egui::vec2(-10.0, 10.0))
        .pivot(Align2::RIGHT_TOP)
        .show(ctx, |ui| {
            draw(ui, rig);
            ui.vertical_centered(|ui| {
                ui.set_max_width(SIDE);
                let text = if rig.is_flat() {
                    "Orthographique"
                } else {
                    "Perspective"
                };
                if ui
                    .small_button(text)
                    .on_hover_text("Changer de projection (pavé numérique 5)")
                    .clicked()
                {
                    rig.toggle_flat();
                }
            });
        });
}

fn draw(ui: &mut Ui, rig: &mut Rig) {
    let (area, response) = ui.allocate_exact_size(egui::Vec2::splat(SIDE), Sense::click_and_drag());
    let response = response
        .on_hover_text("Cliquer une face : vue fixe   Glisser : tourner\nPavé numérique : 7 dessus, 1 face, 3 droite, Ctrl pour l'opposé");
    if response.dragged() {
        let by = response.drag_delta();
        rig.orbit(Vec2::new(by.x, by.y) * 0.012);
    }
    let view = rig.rotation();
    let center = area.center();
    let hovered = response.hover_pos().and_then(|p| face_at(p - center, view));
    if response.clicked()
        && let Some(face) = response
            .interact_pointer_pos()
            .and_then(|p| face_at(p - center, view))
    {
        rig.look_from(face);
    }

    let painter = ui.painter();
    painter.circle_filled(center, SIDE * 0.5, Color32::from_black_alpha(70));
    // The axes, named as in Blender, along the edges around one corner.
    let start = Vec3::new(-1.0, -1.0, 1.0);
    let axes = [
        ("X", Vec3::X, [Vec3::NEG_Y, Vec3::Z], [0xFF, 0x45, 0x54]),
        (
            "Y",
            Vec3::NEG_Z,
            [Vec3::NEG_Y, Vec3::NEG_X],
            [0x8C, 0xDB, 0x1A],
        ),
        ("Z", Vec3::Y, [Vec3::Z, Vec3::NEG_X], [0x40, 0x99, 0xFF]),
    ];
    let axes = axes.map(|(name, axis, sides, [r, g, b])| {
        let ends = [flat(start, view), flat(start + axis * 2.0, view)];
        let visible = sides.iter().any(|side| (view.inverse() * *side).z > 0.02);
        (name, ends, visible, Color32::from_rgb(r, g, b))
    });
    let edge = |[from, to]: [egui::Vec2; 2], color| {
        painter.line_segment([center + from, center + to], Stroke::new(2.5, color));
    };
    axes.iter()
        .filter(|axis| !axis.2)
        .for_each(|axis| edge(axis.1, axis.3));
    for (face, corners) in faces(view) {
        let [normal, right, up] = frame(face);
        let fill = if hovered == Some(face) {
            Color32::from_rgb(0xD9, 0x88, 0x1E)
        } else {
            // Lit from the camera, for the edges to show.
            let light = (view.inverse() * normal).z;
            Color32::from_gray((70.0 + 70.0 * light) as u8)
        };
        let points = corners.iter().map(|p| center + *p).collect();
        painter.add(Shape::convex_polygon(
            points,
            fill,
            Stroke::new(1.5, Color32::from_gray(210)),
        ));
        // The name lies along the face, and goes when it is too slanted to be read.
        let (across, rise) = (flat(right, view), flat(up, view));
        let slant = (across.x * rise.y - across.y * rise.x).abs() / (HALF * HALF);
        if slant > 0.3 {
            let size = 11.5 * (across.length() / HALF).clamp(0.6, 1.0);
            let galley = painter.layout_no_wrap(
                name(face).into(),
                FontId::proportional(size),
                Color32::WHITE,
            );
            let middle = center + flat(normal, view);
            let angle = across.angle();
            let shift = egui::emath::Rot2::from_angle(angle) * (galley.size() * 0.5);
            painter.add(TextShape::new(middle - shift, galley, Color32::WHITE).with_angle(angle));
        }
    }
    for (name, [from, to], visible, color) in axes {
        if !visible || (to - from).length() < 4.0 {
            continue;
        }
        edge([from, to], color);
        let tip = center + to + (to - from).normalized() * 8.0;
        painter.text(
            tip,
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(12.0),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_are_where_they_are_drawn() {
        for face in Face::ALL {
            let (yaw, pitch) = face.angles();
            let view = Quat::from_euler(EulerRot::YXZ, yaw, -pitch, 0.0);
            assert_eq!(face_at(egui::Vec2::ZERO, view), Some(face));
            assert_eq!(face_at(egui::vec2(HALF + 2.0, 0.0), view), None);
            // Their names are straight, and not mirrored.
            let [_, right, up] = frame(face);
            assert!(flat(right, view).x > HALF * 0.99 && flat(up, view).y < -HALF * 0.99);
        }
        let corner = Quat::from_euler(EulerRot::YXZ, 0.7, -0.6, 0.0);
        assert_eq!(faces(corner).count(), 3);
        assert_eq!(face_at(egui::vec2(0.0, -25.0), corner), Some(Face::Top));
    }
}
