//! Keyboard shortcuts.

use super::*;

#[allow(clippy::too_many_arguments)]
pub fn shortcuts(
    mut editor: ResMut<Editor>,
    mut document: ResMut<Document>,
    keys: Res<ButtonInput<Key>>,
    codes: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut rig: Single<&mut Rig>,
    terrain: Option<Single<&TerrainData>>,
) {
    let (editor, document) = (&mut *editor, &mut *document);
    if editor.typing || editor.swallow || editor.modal.is_some() {
        return;
    }
    let control = codes.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = codes.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    // By their letter: these keys move from one keyboard to another.
    let letter = |c: &str| {
        [c.to_lowercase(), c.to_uppercase()]
            .into_iter()
            .any(|c| keys.just_pressed(Key::Character(c.into())))
    };
    if control && !buttons.pressed(MouseButton::Left) {
        if letter("y") || (shift && letter("z")) {
            editor.draft = None;
            document.redo();
        } else if letter("z") {
            if !undo_point(editor, document) {
                document.undo();
            }
        } else if letter("d") {
            editor.selection = editor.selection.duplicate(&mut document.map.terrain);
        }
    }
    if control {
        return;
    }

    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    if let Some(i) = digits.iter().position(|digit| codes.just_pressed(*digit)) {
        editor.choose(Tool::ALL[i], document);
    }
    if codes.just_pressed(KeyCode::Enter) {
        editor.finish_road(document);
    }
    if codes.just_pressed(KeyCode::Escape) {
        if let Some(draft) = editor.draft.take() {
            document.map.terrain.road_plan = draft.before;
        } else {
            editor.selection = Selection::Nothing;
        }
    }
    if codes.just_pressed(KeyCode::Backspace) && editor.draft.is_some() {
        undo_point(editor, document);
    } else if codes.any_just_pressed([KeyCode::Delete, KeyCode::Backspace])
        // While dragging, X is an axis.
        || (letter("x") && editor.takes_letters() && !editor.active)
    {
        std::mem::take(&mut editor.selection).delete(&mut document.map.terrain);
    }
    if (letter("f") || codes.just_pressed(KeyCode::NumpadDecimal))
        && let Some(data) = terrain
    {
        let at = position(editor.selection, &document.map.terrain).or(editor.hover);
        if let Some(at) = at {
            rig.look_at(Vec3::new(at.x, data.height_at(at), at.y));
        }
    }
    let grow = codes.any_just_pressed([KeyCode::BracketRight, KeyCode::PageUp, KeyCode::NumpadAdd]);
    let shrink = codes.any_just_pressed([
        KeyCode::BracketLeft,
        KeyCode::PageDown,
        KeyCode::NumpadSubtract,
    ]);
    if grow || shrink {
        editor.radius = (editor.radius * if grow { 1.25 } else { 0.8 }).clamp(1.0, 150.0);
    }
}

/// Takes back the last point of the road being drawn.
pub(super) fn undo_point(editor: &mut Editor, document: &mut Document) -> bool {
    let profile = editor.profile;
    let Some(draft) = &mut editor.draft else {
        return false;
    };
    draft.points.pop();
    draft.tangents.truncate(draft.points.len());
    document.map.terrain.road_plan = draft.plan(None, profile);
    if draft.points.is_empty() {
        editor.draft = None;
    }
    true
}
