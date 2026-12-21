//! Applies the chosen tool where the mouse is, and snaps roads being drawn.

use super::*;

type View<'w, 's> = Single<'w, 's, (&'static Camera, &'static GlobalTransform, &'static Rig)>;

#[allow(clippy::too_many_arguments)]
pub fn use_tools(
    mut editor: ResMut<Editor>,
    mut document: ResMut<Document>,
    pointer: Res<Pointer>,
    buttons: Res<ButtonInput<MouseButton>>,
    codes: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    view: View,
    terrain: Option<Single<&TerrainData>>,
    mut last_click: Local<f32>,
) {
    let (editor, document) = (&mut *editor, &mut *document);
    let Some(data) = terrain else { return };
    if !editor.selection.is_valid(&document.map.terrain) {
        editor.selection = Selection::Nothing;
    }
    editor.layer = editor
        .layer
        .min(document.map.terrain.layers.len().saturating_sub(1));

    let (camera, transform, rig) = *view;
    let ray = pointer
        .0
        .and_then(|p| camera.viewport_to_world(transform, p).ok());
    let sight = rig.sight(data.size());
    let hit = ray
        .and_then(|ray| data.raycast(ray, sight))
        .map(|hit| hit.xz());
    editor.hover = hit.filter(|_| !editor.over_ui || editor.active);
    if editor.swallow || editor.modal.is_some() {
        return;
    }
    if editor.tool == Tool::Select
        && !editor
            .filter
            .allows(editor.selection, &document.map.terrain)
    {
        editor.selection = Selection::Nothing;
    }

    if !buttons.pressed(MouseButton::Left) && editor.active {
        editor.active = false;
        editor.grabbed = None;
        editor.label = None;
        editor.base.clear();
        release(editor, document);
    }
    let pressed = buttons.just_pressed(MouseButton::Left) && !editor.over_ui;
    let shift = codes.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let control = codes.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let screen = |p: Vec2| {
        let p = Vec3::new(p.x, data.height_at(p), p.y);
        camera.world_to_viewport(transform, p).ok()
    };
    if pressed && editor.tool == Tool::Select {
        let map = &document.map.terrain;
        editor.selection = pick(
            editor.selection,
            map,
            &editor.filter,
            pointer.0,
            hit,
            screen,
        );
        editor.grabbed = pointer.0.map(|p| (map.clone(), p));
        if hit.is_none() {
            // From the side, there may be no ground under the mouse: handles still work.
            editor.active = true;
            editor.start = position(editor.selection, map).unwrap_or_default();
        }
    }
    let Some(hit) = hit else { return };
    if pressed {
        editor.active = true;
        editor.start = hit;
        editor.grip = Vec2::ZERO;
    }
    if !editor.active {
        return;
    }
    let dt = time.delta_secs().min(0.1);

    match editor.tool {
        Tool::Select => {
            if pressed {
                let at = position(editor.selection, &document.map.terrain);
                editor.grip = at.map_or(Vec2::ZERO, |p| p - hit);
            } else if hit.distance(editor.start) > 0.6 && !rig.is_level() {
                let road = matches!(editor.selection, Selection::Road(_));
                drag(editor, &mut document.map.terrain, hit, control);
                if road && let Some((before, _)) = &mut editor.grabbed {
                    // The road has a new point, which is the one that moves.
                    *before = document.map.terrain.clone();
                }
            }
        }
        Tool::Sculpt => {
            if pressed {
                editor.level = document.map.terrain.ground_height(hit);
            }
            let mode = match editor.sculpt {
                _ if control => Sculpt::Smooth,
                Sculpt::Raise if shift => Sculpt::Lower,
                Sculpt::Lower if shift => Sculpt::Raise,
                mode => mode,
            };
            sculpt(editor, &mut document.map.terrain, hit, mode, dt);
        }
        Tool::Surface => {
            let surface = if shift || control {
                None
            } else {
                editor.surface
            };
            let paint = &mut document.map.terrain.paint;
            for (at, p) in paint.around(hit, editor.radius) {
                let falloff = brush_falloff(p.distance(hit), editor.radius, editor.softness);
                let amount = falloff * (0.5 + editor.strength * 12.0) * dt;
                paint.set(at, blend_surface(paint.get(at), surface, amount));
            }
        }
        Tool::Plants | Tool::Trees => {
            let Some(layer) = document.map.terrain.layers.get_mut(editor.layer) else {
                return;
            };
            if editor.tool == Tool::Trees && !is_tree(layer) {
                return;
            }
            for (at, p) in layer.painted.around(hit, editor.radius) {
                let falloff = brush_falloff(p.distance(hit), editor.radius, editor.softness);
                let change = falloff * (0.5 + editor.strength * 10.0) * dt * 127.0;
                if change < 0.01 {
                    continue;
                }
                let now = layer.painted.get(at) as f32;
                let goal = if control {
                    0.0
                } else if shift {
                    -127.0
                } else {
                    127.0
                };
                let step = change.ceil().min((goal - now).abs());
                layer
                    .painted
                    .set(at, (now + (goal - now).signum() * step) as i8);
            }
        }
        Tool::Landform => {
            let landforms = &mut document.map.terrain.landforms;
            if pressed {
                landforms.push(Landform {
                    seed: 1 + landforms.len() as u32 * 7,
                    ..Landform::new(editor.landform, hit)
                });
                editor.selection = Selection::Landform(landforms.len() - 1);
            } else if let Selection::Landform(i) = editor.selection
                && hit.distance(editor.start) > 4.0
                && let Some(landform) = landforms.get_mut(i)
            {
                // Drawn from its centre to its edge, with the usual proportions.
                let usual = Landform::new(landform.kind, landform.center);
                landform.radius = hit.distance(editor.start);
                landform.height = usual.height * (landform.radius / usual.radius).powf(0.8);
            }
        }
        Tool::Props => {
            let props = &mut document.map.terrain.props;
            if pressed && editor.prop.is_empty() {
                editor.active = false;
                editor.say("Choisissez d'abord un modèle dans le panneau de droite.");
            } else if pressed {
                let turn = if editor.random_yaw {
                    editor.next_random()
                } else {
                    0.0
                };
                let yaw = turn * std::f32::consts::TAU;
                let (asset, scale) = (editor.prop.clone(), editor.prop_scale);
                props.push(Prop {
                    asset,
                    position: hit,
                    yaw,
                    scale,
                    ..default()
                });
                editor.selection = Selection::Prop(props.len() - 1);
            } else if let Selection::Prop(i) = editor.selection
                && hit.distance(editor.start) > 1.5
                && let Some(prop) = props.get_mut(i)
            {
                let d = hit - editor.start;
                prop.yaw = d.x.atan2(d.y);
            }
        }
        Tool::Shafts => {
            let shafts = &mut document.map.terrain.light_shafts;
            if pressed {
                shafts.push(LightShaft {
                    seed: shafts.len() as u32 * 7 + 1,
                    ..LightShaft::new(hit)
                });
                editor.selection = Selection::Shaft(shafts.len() - 1);
            } else if let Selection::Shaft(i) = editor.selection
                && hit.distance(editor.start) > 1.0
                && let Some(shaft) = shafts.get_mut(i)
            {
                // Drawn from its middle to its edge.
                shaft.radius = hit.distance(editor.start);
            }
        }
        Tool::Road => {
            let profile = editor.profile;
            if !pressed {
                if let Some(draft) = &mut editor.draft {
                    // Pulled from its point, as a pen tool does.
                    if hit.distance(editor.start) > 3.0
                        && let Some(point) = draft.points.last()
                    {
                        let arrow = stepped(hit - point, control);
                        editor.label = Some(arrow_text(arrow));
                        draft.tangents.resize(draft.points.len() - 1, None);
                        draft.tangents.push(Some(arrow));
                        document.map.terrain.road_plan = draft.plan(None, profile);
                    }
                } else if matches!(editor.selection, Selection::Arrow(..))
                    && hit.distance(editor.start) > 0.3
                {
                    drag(editor, &mut document.map.terrain, hit, control);
                }
                return;
            }
            if editor.draft.is_none() {
                let map = &document.map.terrain;
                // The arrows of the last road come before a new one.
                let near = arrows(editor.selection, map)
                    .into_iter()
                    .filter_map(|arrow| {
                        let tip = position(arrow, map).and_then(screen)?;
                        let distance = tip.distance(pointer.0?);
                        (distance < 14.0).then_some((distance, arrow))
                    });
                let near = near.min_by(|a, b| a.0.total_cmp(&b.0));
                editor.selection = near.map_or(Selection::Nothing, |(_, arrow)| arrow);
                if near.is_some() {
                    editor.grip = position(editor.selection, map).map_or(Vec2::ZERO, |p| p - hit);
                    return;
                }
            }
            let now = time.elapsed_secs();
            let before = &document.map.terrain.road_plan;
            let draft = editor.draft.get_or_insert_with(|| Draft {
                before: before.clone(),
                points: vec![],
                tangents: vec![],
            });
            let far = draft
                .points
                .last()
                .is_none_or(|last| last.distance(hit) > 2.0);
            // Joining a road, or clicking twice, ends this one.
            let joins = !draft.points.is_empty() && snapped(&draft.before, hit, &profile).is_some();
            let twice = !far && now - *last_click < 0.4;
            *last_click = now;
            if far {
                let at = snapped(&draft.before, hit, &profile).unwrap_or(hit);
                draft.points.push(at);
                document.map.terrain.road_plan = draft.plan(None, profile);
            }
            if joins || twice {
                editor.finish_road(document);
            }
        }
    }
}

/// Where a road drawn to `p` gets attached, if it does.
pub fn snapped(plan: &RoadPlan, p: Vec2, profile: &RoadProfile) -> Option<Vec2> {
    let snap = snap_distance(profile);
    if let Some((node, _)) = plan.nearest_node(p).filter(|(_, d)| *d <= snap) {
        return Some(plan.nodes[node].position);
    }
    plan.nearest_road(p)
        .filter(|hit| hit.distance <= snap)
        .map(|hit| hit.position)
}

impl Draft {
    pub fn snapped(&self, p: Vec2, profile: &RoadProfile) -> Option<Vec2> {
        snapped(&self.before, p, profile)
    }
}
