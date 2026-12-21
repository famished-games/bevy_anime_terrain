//! Selection: positions, arrows, picking under the mouse, dragging and releasing.

use super::*;

pub fn position(selection: Selection, terrain: &AnimeTerrain) -> Option<Vec2> {
    let plan = &terrain.road_plan;
    match selection {
        Selection::Nothing | Selection::Road(_) => None,
        Selection::Landform(i) => terrain.landforms.get(i).map(|landform| landform.center),
        Selection::Rim(i) => terrain.landforms.get(i).map(rim),
        Selection::Prop(i) => terrain.props.get(i).map(|prop| prop.position),
        Selection::Shaft(i) => terrain.light_shafts.get(i).map(|shaft| shaft.position),
        Selection::Node(i) => plan.nodes.get(i).map(|node| node.position),
        Selection::Via(i, k) => plan.roads.get(i)?.via.get(k).copied(),
        Selection::Arrow(i, k, forward) => {
            plan.roads.get(i).filter(|road| k < road.points())?;
            Some(plan.point(i, k) + plan.arrow(i, k, forward)?)
        }
    }
}

/// Moves what has a position.
pub fn put(selection: Selection, terrain: &mut AnimeTerrain, to: Vec2) {
    let half = terrain.size * 0.5;
    let inside = to.clamp(-half, half);
    match selection {
        Selection::Nothing | Selection::Road(_) => {}
        Selection::Landform(i) => terrain.landforms[i].center = to,
        Selection::Rim(i) => {
            let landform = &mut terrain.landforms[i];
            let d = to - landform.center;
            landform.radius = (d.length() / landform.stretch.clamp(0.1, 10.0)).max(2.0);
            landform.rotation = d.to_angle();
        }
        Selection::Prop(i) => terrain.props[i].position = inside,
        Selection::Shaft(i) => terrain.light_shafts[i].position = inside,
        Selection::Node(i) => terrain.road_plan.nodes[i].position = inside,
        Selection::Via(i, k) => terrain.road_plan.roads[i].via[k] = inside,
        Selection::Arrow(i, k, forward) => {
            let plan = &mut terrain.road_plan;
            let arrow = to - plan.point(i, k);
            // Too short, it would have no direction.
            if arrow.length() > 0.5 {
                plan.set_tangent(i, k, Some(if forward { arrow } else { -arrow }));
            }
        }
    }
}

/// The arrows shown for a selection: the ones of its road, or of the roads at a node.
pub fn arrows(selection: Selection, terrain: &AnimeTerrain) -> Vec<Selection> {
    let plan = &terrain.road_plan;
    let mut points = Vec::new();
    match selection {
        Selection::Road(i) | Selection::Via(i, _) | Selection::Arrow(i, ..) => {
            let count = plan.roads.get(i).map_or(0, |road| road.points());
            points.extend((0..count).map(|k| (i, k)));
        }
        Selection::Node(node) => {
            for (i, road) in plan.roads.iter().enumerate() {
                if road.from == node {
                    points.push((i, 0));
                }
                if road.to == node {
                    points.push((i, road.points() - 1));
                }
            }
        }
        _ => {}
    }
    let sides = points
        .into_iter()
        .flat_map(|(i, k)| [(i, k, true), (i, k, false)]);
    let arrows = sides.filter(|(i, k, forward)| plan.arrow(*i, *k, *forward).is_some());
    arrows
        .map(|(i, k, forward)| Selection::Arrow(i, k, forward))
        .collect()
}

/// Angle of a direction on the map, in degrees: 0 along X, 90 along Y, as in Blender.
pub fn degrees(direction: Vec2) -> f32 {
    (-direction.y).atan2(direction.x).to_degrees()
}

/// The opposite of [`degrees`].
pub fn from_degrees(degrees: f32) -> Vec2 {
    Vec2::from_angle(-degrees.to_radians())
}

/// Every 15 degrees, if asked for.
pub(super) fn stepped(arrow: Vec2, steps: bool) -> Vec2 {
    if !steps {
        return arrow;
    }
    from_degrees((degrees(arrow) / 15.0).round() * 15.0) * arrow.length()
}

pub(super) fn arrow_text(arrow: Vec2) -> String {
    format!("{:.0}°   {:.0} m", degrees(arrow), arrow.length())
}

/// Handle on the edge of a landform.
fn rim(landform: &Landform) -> Vec2 {
    let reach = landform.radius * landform.stretch.clamp(0.1, 10.0);
    landform.center + Vec2::from_angle(landform.rotation) * reach
}

/// What is under the mouse: the handles first, then the roads, then the landforms.
pub(super) fn pick(
    selected: Selection,
    terrain: &AnimeTerrain,
    filter: &Filter,
    pointer: Option<Vec2>,
    hit: Option<Vec2>,
    screen: impl Fn(Vec2) -> Option<Vec2>,
) -> Selection {
    let mut best = (15.0, Selection::Nothing);
    let mut try_handle = |selection: Selection| {
        if !filter.allows(selection, terrain) {
            return;
        }
        let at = position(selection, terrain).and_then(&screen);
        if let (Some(at), Some(pointer)) = (at, pointer)
            && at.distance(pointer) < best.0
        {
            best = (at.distance(pointer), selection);
        }
    };
    let plan = &terrain.road_plan;
    if let Selection::Landform(i) | Selection::Rim(i) = selected {
        try_handle(Selection::Rim(i));
    }
    arrows(selected, terrain)
        .into_iter()
        .for_each(&mut try_handle);
    (0..terrain.props.len()).for_each(|i| try_handle(Selection::Prop(i)));
    (0..terrain.light_shafts.len()).for_each(|i| try_handle(Selection::Shaft(i)));
    (0..plan.nodes.len()).for_each(|i| try_handle(Selection::Node(i)));
    for (i, road) in plan.roads.iter().enumerate() {
        (0..road.via.len()).for_each(|k| try_handle(Selection::Via(i, k)));
    }
    (0..terrain.landforms.len()).for_each(|i| try_handle(Selection::Landform(i)));
    if best.1 != Selection::Nothing {
        return best.1;
    }
    let Some(hit) = hit else {
        return Selection::Nothing;
    };
    if filter.allows(Selection::Road(0), terrain)
        && let Some(near) = plan.nearest_road(hit)
        && near.distance < plan.roads[near.road].profile.half_width() + 1.0
    {
        return Selection::Road(near.road);
    }
    if !filter.allows(Selection::Landform(0), terrain) {
        return Selection::Nothing;
    }
    // The smallest one, which may stand on a larger one.
    let under = terrain.landforms.iter().enumerate();
    let under = under.filter(|(_, landform)| landform.center.distance(hit) < landform.radius * 0.8);
    under
        .min_by(|a, b| a.1.radius.total_cmp(&b.1.radius))
        .map_or(Selection::Nothing, |(i, _)| Selection::Landform(i))
}

pub(super) fn drag(editor: &mut Editor, terrain: &mut AnimeTerrain, hit: Vec2, steps: bool) {
    let to = hit + editor.grip;
    match editor.selection {
        Selection::Road(i) => {
            // Pulling on a road bends it there.
            let near = terrain.road_plan.nearest_road(editor.start);
            if let Some(near) = near.filter(|near| near.road == i) {
                terrain.road_plan.roads[i].insert_via(near.segment, hit);
                editor.selection = Selection::Via(i, near.segment);
                editor.grip = Vec2::ZERO;
            }
        }
        Selection::Arrow(i, k, _) => {
            let from = terrain.road_plan.point(i, k);
            let arrow = stepped(to - from, steps);
            editor.label = Some(arrow_text(arrow));
            put(editor.selection, terrain, from + arrow);
        }
        selection => put(selection, terrain, to),
    }
}

/// Once a road is where it should be, attaches it to the ones it touches.
pub(super) fn release(editor: &mut Editor, document: &mut Document) {
    let bent = editor.tool == Tool::Road && matches!(editor.selection, Selection::Arrow(..));
    if editor.tool != Tool::Select && !bent {
        return;
    }
    let plan = &mut document.map.terrain.road_plan;
    let nodes = plan.nodes.len();
    if let Selection::Node(node) = editor.selection
        && let Some(at) = plan.nodes.get(node).map(|node| node.position)
        && editor.start.distance(at) > 0.6
    {
        let near = plan.nodes.iter().enumerate();
        let near = near.filter(|(i, other)| *i != node && other.position.distance(at) < 5.0);
        let near = near.min_by(|a, b| {
            a.1.position
                .distance(at)
                .total_cmp(&b.1.position.distance(at))
        });
        if let Some((into, _)) = near {
            plan.merge(node, into);
            editor.selection = Selection::Nothing;
        }
    }
    if !matches!(
        editor.selection,
        Selection::Landform(_) | Selection::Rim(_) | Selection::Prop(_) | Selection::Shaft(_)
    ) {
        let before = plan.nodes.len();
        plan.join_crossings();
        if plan.nodes.len() != before {
            editor.selection = Selection::Nothing;
        }
    }
    if plan.nodes.len() != nodes {
        editor.say("Les routes qui se touchent ont été reliées par un carrefour.");
    }
}
