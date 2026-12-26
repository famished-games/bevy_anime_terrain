//! Checks that what is written twice, once in Rust and once in a shader, still agrees.
//! A mismatch there gives wrong pictures without any error, hence these tests.

/// Fields of `struct name { .. }` in `source`, as (name, type) pairs, comments and
/// attributes left out. Works for Rust and WESL alike.
fn fields(source: &str, name: &str) -> Vec<(String, String)> {
    let start = [
        format!("struct {name} {{"),
        format!("pub(crate) struct {name} {{"),
        format!("pub struct {name} {{"),
    ]
    .iter()
    .filter_map(|head| {
        source
            .match_indices(head.as_str())
            .find(|(at, _)| *at == 0 || source.as_bytes()[at - 1] == b'\n')
            .map(|(at, _)| at + head.len())
    })
    .min()
    .unwrap_or_else(|| panic!("no struct {name}"));
    let body = &source[start..];
    let body = &body[..body
        .find("\n}")
        .unwrap_or_else(|| panic!("struct {name} not closed"))];
    let body: String = body
        .lines()
        .map(|line| line.split("//").next().unwrap().trim())
        .filter(|line| !line.is_empty() && !line.starts_with("#["))
        .collect::<Vec<_>>()
        .join(" ");
    // Split on the commas outside `<..>` and `[..]`.
    let mut items = vec![String::new()];
    let mut depth = 0;
    for c in body.chars() {
        match c {
            '<' | '[' | '(' => depth += 1,
            '>' | ']' | ')' => depth -= 1,
            ',' if depth == 0 => {
                items.push(String::new());
                continue;
            }
            _ => {}
        }
        items.last_mut().unwrap().push(c);
    }
    items
        .iter()
        .filter(|item| !item.trim().is_empty())
        .map(|item| {
            let (field, ty) = item.split_once(':').expect("field without a type");
            let field = field
                .trim()
                .trim_start_matches("pub(crate) ")
                .trim_start_matches("pub ");
            (field.trim().to_string(), normalize(ty))
        })
        .collect()
}

/// One spelling for both languages.
fn normalize(ty: &str) -> String {
    let ty: String = ty.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(inner) = ty.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        let (item, count) = inner.split_once(';').unwrap();
        return format!("array<{},{count}>", normalize(item));
    }
    if let Some(inner) = ty.strip_prefix("array<").and_then(|t| t.strip_suffix('>')) {
        let (item, count) = inner.rsplit_once(',').unwrap();
        return format!("array<{},{count}>", normalize(item));
    }
    match ty.as_str() {
        "Vec4" => "vec4<f32>",
        "Vec3" => "vec3<f32>",
        "Vec2" => "vec2<f32>",
        "UVec4" => "vec4<u32>",
        "UVec3" => "vec3<u32>",
        "UVec2" => "vec2<u32>",
        "IVec4" => "vec4<i32>",
        "Mat4" => "mat4x4<f32>",
        "StyleUniform" => "Style",
        "LayerUniform" => "Layer",
        _ => return ty,
    }
    .to_string()
}

fn same(rust: (&str, &str), wesl: (&str, &str)) {
    let r = fields(rust.0, rust.1);
    let w = fields(wesl.0, wesl.1);
    assert!(!r.is_empty(), "struct {} is empty", rust.1);
    assert_eq!(
        r, w,
        "`{}` in Rust and `{}` in its shader no longer agree",
        rust.1, wesl.1
    );
}

const MATERIAL: &str = include_str!("material.rs");
const COMMON: &str = include_str!("shaders/common.wesl");
const PLANT_FIELD: &str = include_str!("shaders/plant_field.wesl");

#[test]
fn style() {
    same((MATERIAL, "StyleUniform"), (COMMON, "Style"));
}

#[test]
fn portals() {
    same(
        (MATERIAL, "PortalUniform"),
        (include_str!("shaders/ground.wesl"), "Portals"),
    );
}

#[test]
fn shafts() {
    same(
        (include_str!("shafts.rs"), "ShaftUniform"),
        (include_str!("shaders/shafts.wesl"), "Shaft"),
    );
}

#[test]
fn layer() {
    same((MATERIAL, "LayerUniform"), (PLANT_FIELD, "Layer"));
}

#[test]
fn field() {
    same(
        (include_str!("cull.rs"), "FieldUniform"),
        (PLANT_FIELD, "Field"),
    );
}

#[test]
fn job() {
    let cull = include_str!("shaders/cull.wesl");
    same((include_str!("plants.rs"), "Job"), (cull, "Job"));
}

#[test]
fn road() {
    same(
        (include_str!("road_mesh.rs"), "RoadUniform"),
        (include_str!("shaders/road.wesl"), "Road"),
    );
}

#[test]
fn rays() {
    same(
        (include_str!("light.rs"), "StyledView"),
        (include_str!("shaders/rays.wesl"), "Rays"),
    );
}

#[test]
fn enlarged() {
    same(
        (include_str!("quality.rs"), "Enlarged"),
        (include_str!("shaders/enlarge.wesl"), "Enlarged"),
    );
}

#[test]
fn inspect() {
    same(
        (include_str!("inspect.rs"), "InspectUniform"),
        (include_str!("shaders/inspect_mesh.wesl"), "Inspect"),
    );
}

/// The values of `TerrainView` and the colours of its views, read in inspect.wesl.
#[test]
fn views() {
    use crate::TerrainView;
    let wesl = include_str!("shaders/inspect.wesl");
    let constant = |name: &str| -> f32 {
        let line = wesl
            .lines()
            .find(|line| line.starts_with(&format!("const {name}:")))
            .unwrap_or_else(|| panic!("no const {name} in inspect.wesl"));
        let value = line.split('=').nth(1).unwrap().trim().trim_end_matches(';');
        value.trim_end_matches('u').parse().unwrap()
    };
    assert_eq!(constant("WIREFRAME"), TerrainView::Wireframe as u32 as f32);
    assert_eq!(
        constant("TRIANGLES_VIEW"),
        TerrainView::Triangles as u32 as f32
    );
    assert_eq!(constant("NORMALS"), TerrainView::Normals as u32 as f32);
    assert_eq!(constant("LEVELS"), TerrainView::Levels as u32 as f32);
    assert_eq!(constant("LIGHT"), TerrainView::Light as u32 as f32);

    // The colours of a `switch`, in order.
    let colours = |function: &str| -> Vec<[f32; 3]> {
        let start = wesl.find(&format!("fn {function}(")).unwrap();
        let body = &wesl[start..];
        let body = &body[..body.find("\n}").unwrap()];
        body.lines()
            .filter_map(|line| {
                let inside = line.split("vec3<f32>(").nth(1)?;
                let inside = inside.split(')').next()?;
                let v: Vec<f32> = inside
                    .split(',')
                    .map(|x| x.trim().parse().unwrap())
                    .collect();
                Some([v[0], v[1], v[2]])
            })
            .collect()
    };
    let rgb = |c: &bevy::color::Srgba| [c.red, c.green, c.blue];
    assert_eq!(
        colours("part_color"),
        TerrainView::PARTS.iter().map(rgb).collect::<Vec<_>>(),
        "TerrainView::PARTS and part_color in inspect.wesl"
    );
    assert_eq!(
        colours("level_color"),
        TerrainView::DETAILS.iter().map(rgb).collect::<Vec<_>>(),
        "TerrainView::DETAILS and level_color in inspect.wesl"
    );
}

/// The marks in the snow.
#[test]
fn snow_tracks() {
    let number = |source: &str, name: &str| -> f32 {
        let start = source.find(&format!("const {name}: f32 = ")).expect(name);
        let line = source[start..].lines().next().unwrap();
        let value = line.split('=').nth(1).unwrap().trim().trim_end_matches(';');
        value
            .split('*')
            .map(|v| v.trim().parse::<f32>().unwrap())
            .product()
    };
    let (rust, wesl) = (include_str!("snow.rs"), include_str!("shaders/ground.wesl"));
    assert_eq!(number(rust, "DEEPEST"), number(wesl, "TRACK_DEEPEST"));
    assert_eq!(number(rust, "HIGHEST"), number(wesl, "TRACK_HIGHEST"));
    // 32 chunks of 64 texels.
    assert_eq!(number(rust, "TEXEL") * 2048.0, number(wesl, "SPAN"));
    assert!(rust.contains("const SIDE: u32 = 64;") && rust.contains("const WINDOW: i32 = 32;"));
}

/// The parser itself: a field changed on one side only is caught.
#[test]
fn catches_a_mismatch() {
    let rust = "struct A {\n    /// doc\n    a: Vec4,\n    b: [Vec4; 3],\n}\n";
    let wesl = "struct A {\n    // doc\n    a: vec4<f32>,\n    b: array<vec4<f32>, 3>,\n}\n";
    assert_eq!(fields(rust, "A"), fields(wesl, "A"));
    let moved = "struct A {\n    b: array<vec4<f32>, 3>,\n    a: vec4<f32>,\n}\n";
    assert_ne!(fields(rust, "A"), fields(moved, "A"));
}
