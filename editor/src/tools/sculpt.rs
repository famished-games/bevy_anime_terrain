//! The sculpt brush.

use super::*;

/// Raises, smooths or flattens the ground under the brush.
pub(super) fn sculpt(
    editor: &mut Editor,
    terrain: &mut AnimeTerrain,
    center: Vec2,
    mode: Sculpt,
    dt: f32,
) {
    let (radius, softness) = (editor.radius, editor.softness);
    let cells: Vec<_> = terrain.sculpt.around(center, radius).collect();
    let speed = editor.strength * (2.0 + radius * 0.6);
    if let Sculpt::Raise | Sculpt::Lower = mode {
        let sign = if mode == Sculpt::Raise { 1.0 } else { -1.0 };
        for (at, p) in cells {
            let change = sign * speed * dt * brush_falloff(p.distance(center), radius, softness);
            terrain.sculpt.set(at, terrain.sculpt.get(at) + change);
        }
        return;
    }

    let step = terrain.sculpt.cell();
    let base = &mut editor.base;
    let mut height = |at: IVec2| {
        let p = at.as_vec2() * step;
        let sculpted = terrain.sculpt.sample(p);
        let base = base
            .entry(at)
            .or_insert_with(|| terrain.ground_height(p) - sculpted);
        *base + sculpted
    };
    let rate = 1.0 - (-dt * (1.0 + editor.strength * 14.0)).exp();
    let changes: Vec<_> = cells
        .into_iter()
        .map(|(at, p)| {
            let here = height(at);
            let goal = if mode == Sculpt::Flatten {
                editor.level
            } else {
                // Further neighbours under a large brush, or it would barely show.
                let d = ((radius / step * 0.12).round() as i32).max(1);
                let around =
                    [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y].map(|n| height(at + n * d));
                around.into_iter().sum::<f32>() * 0.25
            };
            (
                at,
                (goal - here) * rate * brush_falloff(p.distance(center), radius, softness),
            )
        })
        .collect();
    for (at, change) in changes {
        terrain.sculpt.set(at, terrain.sculpt.get(at) + change);
    }
}
