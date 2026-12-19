//! Outlines and handles drawn over the terrain.

use bevy::prelude::*;
use bevy_anime_terrain::{AnimeTerrain, Landform, RoadPlan, TerrainData};

use crate::{
    document::Document,
    tools::{position, Editor, Selection, Tool},
};

const ACCENT: Color = Color::srgb(1.0, 0.72, 0.2);
const QUIET: Color = Color::srgba(1.0, 1.0, 1.0, 0.75);
const ROAD: Color = Color::srgb(0.35, 0.85, 1.0);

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
        self.line((0..=steps).map(|i| center + Vec2::from_angle(angle(i)) * radius), color);
    }

    /// As large on the screen from near and from afar.
    fn handle(&mut self, p: Vec2, color: Color) {
        let at = self.ground(p);
        let radius = at.distance(self.eye) * 0.009;
        self.gizmos.sphere(at, radius, color);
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
    camera: Single<&GlobalTransform, With<Camera3d>>,
) {
    let Some(data) = terrain else { return };
    let mut pen = Pen { gizmos, data: &data, eye: camera.translation() };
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

    if matches!(editor.tool, Tool::Select | Tool::Landform) {
        for landform in &map.landforms {
            pen.handle(landform.center, QUIET);
        }
    }
    if matches!(editor.tool, Tool::Select | Tool::Props) {
        for prop in &map.props {
            pen.handle(prop.position, QUIET);
        }
    }
    if matches!(editor.tool, Tool::Select | Tool::Road) {
        for node in &plan.nodes {
            pen.handle(node.position, ROAD);
        }
    }
    if editor.tool == Tool::Select {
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
        Selection::Road(i) | Selection::Via(i, _) if i < plan.roads.len() => {
            pen.road(plan, i, ACCENT);
        }
        Selection::Prop(i) if i < map.props.len() => {
            let prop = &map.props[i];
            let ahead = Vec2::new(prop.yaw.sin(), prop.yaw.cos());
            pen.ring(prop.position, 2.0 * prop.scale, ACCENT);
            pen.line([prop.position, prop.position + ahead * 3.5 * prop.scale], ACCENT);
        }
        _ => {}
    }
    if let Some(at) = position(editor.selection, map) {
        pen.handle(at, ACCENT);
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
        pen.ring(at, profile.half_width(), if snap.is_some() { ACCENT } else { QUIET });
        if let Some(draft) = draft {
            // What the next click would give.
            let next = draft.plan(Some(at), profile);
            for road in 0..next.roads.len() {
                if !plan.roads.contains(&next.roads[road]) {
                    pen.road(&next, road, ACCENT);
                }
            }
        }
    }
}
