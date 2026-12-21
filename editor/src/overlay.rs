//! Outlines and handles drawn over the terrain.

use bevy::prelude::*;
use bevy_anime_terrain::{AnimeTerrain, Landform, RoadPlan, TerrainData};

use crate::{
    camera::Rig,
    document::Document,
    filter::Kind,
    tools::{Editor, Selection, Tool, arrows, position},
    transform::Action,
};

const ACCENT: Color = Color::srgb(1.0, 0.72, 0.2);
const QUIET: Color = Color::srgba(1.0, 1.0, 1.0, 0.75);
const ROAD: Color = Color::srgb(0.35, 0.85, 1.0);
/// Arrows that are set, and the ones that only show the automatic smoothing.
const ARROW: Color = Color::srgb(1.0, 0.35, 0.75);
const SMOOTH: Color = Color::srgba(1.0, 0.65, 0.88, 0.7);

pub fn setup(mut store: ResMut<GizmoConfigStore>) {
    let (config, _) = store.config_mut::<DefaultGizmoConfigGroup>();
    // Handles must be seen through the hills.
    config.depth_bias = -1.0;
    config.line.width = 2.5;
}

struct Pen<'a, 'w, 's> {
    gizmos: Gizmos<'w, 's>,
    data: &'a TerrainData,
    eye: Vec3,
    rig: &'a Rig,
}

impl Pen<'_, '_, '_> {
    fn ground(&self, p: Vec2) -> Vec3 {
        Vec3::new(p.x, self.data.height_at(p) + 0.15, p.y)
    }

    fn line(&mut self, points: impl IntoIterator<Item = Vec2>, color: Color) {
        let points: Vec<_> = points.into_iter().map(|p| self.ground(p)).collect();
        self.gizmos.linestrip(points, color);
    }

    fn ring(&mut self, center: Vec2, radius: f32, color: Color) {
        let steps = (radius * 2.0).clamp(32.0, 160.0) as u32;
        let angle = |i: u32| i as f32 / steps as f32 * std::f32::consts::TAU;
        self.line(
            (0..=steps).map(|i| center + Vec2::from_angle(angle(i)) * radius),
            color,
        );
    }

    /// As large on the screen from near and from afar.
    fn handle(&mut self, p: Vec2, color: Color) {
        let at = self.ground(p);
        let radius = self.rig.depth(at, self.eye) * 0.009;
        self.gizmos.sphere(at, radius, color);
    }

    /// From a point of a road to the tip that can be pulled.
    fn arrow(&mut self, from: Vec2, to: Vec2, color: Color) {
        let (from, to) = (self.ground(from), self.ground(to));
        let size = self.rig.depth(to, self.eye) * 0.022;
        self.gizmos.arrow(from, to, color).with_tip_length(size);
        self.gizmos.sphere(to, size * 0.3, color);
    }

    fn landform(&mut self, landform: &Landform, color: Color) {
        let along = landform.stretch.clamp(0.1, 10.0);
        let turn = Vec2::from_angle(landform.rotation);
        self.line(
            (0..=96).map(|i| {
                let p = Vec2::from_angle(i as f32 / 96.0 * std::f32::consts::TAU);
                landform.center + turn.rotate(p * Vec2::new(along, 1.0)) * landform.radius
            }),
            color,
        );
    }

    fn road(&mut self, plan: &RoadPlan, road: usize, color: Color) {
        self.line(plan.curve(road).into_iter().map(|(p, _)| p), color);
    }
}

pub fn draw(
    gizmos: Gizmos,
    editor: Res<Editor>,
    document: Res<Document>,
    terrain: Option<Single<&TerrainData>>,
    camera: Single<(&GlobalTransform, &Rig)>,
) {
    let Some(data) = terrain else { return };
    let (camera, rig) = *camera;
    let mut pen = Pen {
        gizmos,
        data: &data,
        eye: camera.translation(),
        rig,
    };
    let map: &AnimeTerrain = &document.map.terrain;
    let plan = &map.road_plan;

    if editor.tool.has_brush()
        && let Some(hover) = editor.hover
    {
        pen.ring(hover, editor.radius, ACCENT);
        let inner = editor.radius * (1.0 - editor.softness);
        if inner > 0.5 {
            pen.ring(hover, inner, QUIET);
        }
    }

    // Only what can be selected has handles.
    let shown = |kind| editor.tool != Tool::Select || editor.filter.has(kind);
    if matches!(editor.tool, Tool::Select | Tool::Landform) && shown(Kind::Landforms) {
        for landform in &map.landforms {
            pen.handle(landform.center, QUIET);
        }
    }
    if matches!(editor.tool, Tool::Select | Tool::Props) {
        for prop in &map.props {
            if editor.tool == Tool::Props || editor.filter.has_model(&prop.asset) {
                pen.handle(prop.position, QUIET);
            }
        }
    }
    if editor.tool == Tool::Shafts || editor.tool == Tool::Select && shown(Kind::Props) {
        for shaft in &map.light_shafts {
            pen.handle(shaft.position, QUIET);
        }
    }
    if matches!(editor.tool, Tool::Select | Tool::Road) && shown(Kind::RoadPoints) {
        for node in &plan.nodes {
            pen.handle(node.position, ROAD);
        }
    }
    if editor.tool == Tool::Select && shown(Kind::RoadPoints) {
        for via in plan.roads.iter().flat_map(|road| &road.via) {
            pen.handle(*via, QUIET);
        }
    }

    match editor.selection {
        Selection::Landform(i) | Selection::Rim(i) if i < map.landforms.len() => {
            pen.landform(&map.landforms[i], ACCENT);
            if let Some(rim) = position(Selection::Rim(i), map) {
                pen.handle(rim, ACCENT);
            }
        }
        Selection::Road(i) | Selection::Via(i, _) | Selection::Arrow(i, ..)
            if i < plan.roads.len() =>
        {
            pen.road(plan, i, ACCENT);
        }
        Selection::Shaft(i) if i < map.light_shafts.len() => {
            let shaft = &map.light_shafts[i];
            pen.ring(shaft.position, shaft.radius, ACCENT);
        }
        Selection::Prop(i) if i < map.props.len() => {
            let prop = &map.props[i];
            let ahead = Vec2::new(prop.yaw.sin(), prop.yaw.cos());
            pen.ring(prop.position, 2.0 * prop.scale, ACCENT);
            pen.line(
                [prop.position, prop.position + ahead * 3.5 * prop.scale],
                ACCENT,
            );
        }
        _ => {}
    }
    if matches!(editor.tool, Tool::Select | Tool::Road) && shown(Kind::RoadPoints) {
        for arrow in arrows(editor.selection, map) {
            let Selection::Arrow(road, point, _) = arrow else {
                continue;
            };
            let Some(tip) = position(arrow, map) else {
                continue;
            };
            let set = plan.roads[road].tangent(point).is_some();
            let color = match arrow == editor.selection {
                true => ACCENT,
                false if set => ARROW,
                false => SMOOTH,
            };
            pen.arrow(plan.point(road, point), tip, color);
        }
    }
    if !matches!(editor.selection, Selection::Arrow(..))
        && let Some(at) = position(editor.selection, map)
    {
        pen.handle(at, ACCENT);
    }
    if let Some(modal) = &editor.modal {
        let depth = rig.depth(modal.origin, pen.eye);
        if let Some(axis) = modal.axis {
            let reach = axis.direction() * depth * 4.0;
            pen.gizmos
                .line(modal.origin - reach, modal.origin + reach, axis.color());
        } else if modal.action != Action::Grab {
            pen.ring(modal.origin.xz(), depth * 0.08, QUIET);
        }
    }

    if editor.tool == Tool::Road
        && let Some(hover) = editor.hover
    {
        let profile = editor.profile;
        let draft = editor.draft.as_ref();
        let snap = match draft {
            Some(draft) => draft.snapped(hover, &profile),
            None => crate::tools::snapped(plan, hover, &profile),
        };
        let at = snap.unwrap_or(hover);
        pen.ring(
            at,
            profile.half_width(),
            if snap.is_some() { ACCENT } else { QUIET },
        );
        if let Some(draft) = draft {
            for (point, arrow) in draft.points.iter().zip(&draft.tangents) {
                if let Some(arrow) = arrow {
                    pen.line([*point, *point - *arrow], SMOOTH);
                    pen.arrow(*point, *point + *arrow, ARROW);
                }
            }
            // What the next click would give, unless an arrow is being pulled.
            let next = draft.plan((!editor.is_active()).then_some(at), profile);
            for road in 0..next.roads.len() {
                if !plan.roads.contains(&next.roads[road]) {
                    pen.road(&next, road, ACCENT);
                }
            }
        }
    }
}
