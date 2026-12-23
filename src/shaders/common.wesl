// Shared by the ground and the plants, so both always get the same colours.

import bevy_pbr::render::mesh_view_bindings::{globals, lights, view};
import bevy_pbr::render::mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT;
import bevy_pbr::render::shadows::{fetch_directional_shadow, get_cascade_index, sample_directional_cascade};

// Mirrors `StyleUniform` in material.rs.
struct Style {
    grass_a: vec4<f32>,
    grass_b: vec4<f32>,
    grass_shadow: vec4<f32>,
    grass_highlight: vec4<f32>,
    dirt_a: vec4<f32>,
    dirt_b: vec4<f32>,
    dirt_shadow: vec4<f32>,
    haze: vec4<f32>,
    // shadow threshold, highlight threshold, softness, brush
    cel: vec4<f32>,
    // direction (xy), strength, speed
    wind: vec4<f32>,
    // wavelength, flutter, shade, root darkening
    wind_detail: vec4<f32>,
    // terrain size (xy), haze start, haze end
    extent: vec4<f32>,
    water: vec4<f32>,
    // wetness, water level, distance where `far_tint` replaces the plants, 1 for a sea
    wet: vec4<f32>,
    // colour of a sea of flowers too far to be drawn, and how much it covers
    far_tint: vec4<f32>,
    asphalt: vec4<f32>,
    asphalt_shadow: vec4<f32>,
    road_lines: vec4<f32>,
    sidewalk: vec4<f32>,
    shallow_water: vec4<f32>,
    foam: vec4<f32>,
    rock_a: vec4<f32>,
    rock_b: vec4<f32>,
    rock_shadow: vec4<f32>,
    snow: vec4<f32>,
    snow_shadow: vec4<f32>,
    sand: vec4<f32>,
    sand_shadow: vec4<f32>,
    // then how many clouds
    sky: vec4<f32>,
    // height of what is painted on the horizon, 0 for nothing, then 1 if it
    // stands on the sea, 1 if on snow; then what to show, see inspect.wesl
    horizon: vec4<f32>,
    // how low the sun is, light of the sky in the shadows, sun through the leaves, warmth
    light: vec4<f32>,
    // night, rain, falling snow, storm
    weather: vec4<f32>,
    // snow lying, how much the clouds hide the sky, gusts
    cover: vec4<f32>,
    // 1 if the light is the moon's, then how much of the direct light is missing: it fades
    // out and back in while the sun hands over to the moon, see light.rs
    moon: vec4<f32>,
}

// Which flash of lightning it is, and how bright it is now: 0 most of the time.
fn lightning_at(style: Style) -> vec2<f32> {
    let storm = style.weather.w;
    if (storm <= 0.0) {
        return vec2<f32>(0.0);
    }
    let period = mix(13.0, 4.5, storm);
    let k = floor(globals.time / period);
    let start = (k + hash(vec2<f32>(k, 3.7)) * 0.75) * period;
    let dt = globals.time - start;
    if (dt < 0.0 || dt > 1.2) {
        return vec2<f32>(k, 0.0);
    }
    // A strike, then another one just after.
    let first = exp(-dt * 13.0);
    let second = select(0.0, exp(-(dt - 0.24) * 9.0) * 0.85, dt > 0.24);
    let happens = step(hash(vec2<f32>(k, 9.1)), 0.35 + storm * 0.65);
    return vec2<f32>(k, clamp(first + second, 0.0, 1.0) * happens);
}

// What the direct light of the sun is worth under the clouds.
fn clouded(style: Style) -> f32 {
    return (1.0 - style.cover.y * 0.8) * (1.0 - style.moon.y);
}

// Night, grey weather and lightning, over any colour of the scene.
fn weathered(style: Style, color: vec3<f32>) -> vec3<f32> {
    let grey = dot(color, vec3<f32>(0.3, 0.59, 0.11));
    let overcast = style.cover.y;
    var c = mix(color, vec3<f32>(grey) * vec3<f32>(0.94, 0.98, 1.04), overcast * 0.3) * (1.0 - overcast * 0.18);
    // Under the moon: blue, and fewer colours.
    c = mix(c, mix(c, vec3<f32>(grey), 0.4) * vec3<f32>(0.22, 0.29, 0.48), style.weather.x);
    let flash = lightning_at(style).y;
    return c + (c * 1.6 + vec3<f32>(0.04, 0.05, 0.08)) * flash * 0.6;
}

// Snow lying on what faces the sky, all the more as there is more of it. `spots` makes
// its border ragged.
fn snowed(style: Style, light: Light, color: vec3<f32>, normal: vec3<f32>, spots: f32) -> vec3<f32> {
    let amount = style.cover.x;
    if (amount <= 0.0) {
        return color;
    }
    let lying = smoothstep(0.4, 0.5, amount + (normal.y - 1.0) * 1.6 + (spots - 0.5) * 0.32);
    let white = cel(style, light, (spots - 0.5) * 0.4, style.snow.rgb, style.snow_shadow.rgb, vec3<f32>(1.0));
    return mix(color, white, lying);
}

// What a wet, flat surface reflects of the air.
fn reflection(style: Style, position: vec3<f32>) -> vec3<f32> {
    let way = normalize(position - view.world_position);
    return air(style, vec3<f32>(way.x, -way.y, way.z));
}

// Rings of the drops falling in a puddle: 1 on a ring.
fn drops(p: vec2<f32>, time: f32) -> f32 {
    let q = p * 1.4;
    let cell = floor(q);
    let h = hash(cell);
    let t = fract(time * 0.8 + h);
    let center = vec2<f32>(hash(cell + 1.3), hash(cell + 7.1)) * 0.6 + 0.2;
    let r = length(q - cell - center);
    let width = max(fwidth(r), 0.01);
    return smoothstep(width * 1.5, 0.0, abs(r - t * 0.35)) * (1.0 - t);
}

// Where the water stands on flat ground, when it rains.
fn puddles(style: Style, position: vec3<f32>, normal: vec3<f32>) -> f32 {
    let p = turned(position.xz);
    let n = value_noise(p * 0.21 + 5.0) * 0.65 + value_noise(p * 0.9) * 0.35;
    return smoothstep(0.64, 0.67, n + (style.weather.y - 1.0) * 0.12) * smoothstep(0.96, 0.99, normal.y) * style.weather.y;
}

// A puddle: the sky in it, rippled by the drops.
fn puddle(style: Style, color: vec3<f32>, position: vec3<f32>) -> vec3<f32> {
    let rings = drops(position.xz, globals.time) * style.weather.y;
    return mix(reflection(style, position) * 0.62, color * 0.7, 0.4) + rings * 0.1;
}

// The baked map: r = grass, g = colour variation, ba = normal xz.
fn decode_normal(map: vec4<f32>) -> vec3<f32> {
    let xz = map.ba * 2.0 - 1.0;
    return vec3<f32>(xz.x, sqrt(max(1.0 - dot(xz, xz), 0.0)), xz.y);
}

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

// Waves of several sizes travelling across the field, 0..1. They move the blades and tint
// them. Small ones only come with a gust, and cannot be told apart from `away` metres:
// the same spots all over a hill would look like a pattern.
fn wind_wave(style: Style, world_xz: vec2<f32>, time: f32, away: f32) -> f32 {
    let direction = style.wind.xy;
    let across = vec2<f32>(-direction.y, direction.x);
    let size = style.wind_detail.x;
    let run = style.wind.w * time;
    let p = vec2<f32>(dot(world_xz, direction), dot(world_xz, across)) / size;
    // Gusts are faster than the waves they push, and never follow the same line.
    let gust_at = vec2<f32>(p.x - run / size * 1.35, p.y * 0.6);
    let wide = value_noise(gust_at * 0.17 + 3.1);
    let gust = wide * 0.6 + value_noise(turned(gust_at) * 0.47 + wide * 1.5) * 0.4;
    let blowing = smoothstep(0.34, 0.66, gust);
    let far = smoothstep(size * 4.0, size * 20.0, away);
    if (far >= 1.0) {
        return max(blowing * 0.7, squall(style, world_xz, time));
    }
    // Stretched across the wind, so waves look like fronts rather than dots. Bent by the gust.
    let q = vec2<f32>(p.x - run / size + gust * 1.6, p.y * 0.45 + wide * 1.2);
    let n = value_noise(q * 2.0) * 0.65 + value_noise(turned(q) * 4.3 + 7.7) * 0.35;
    let wave = smoothstep(0.3, 0.75, n) * mix(0.3, 1.15, blowing);
    return clamp(max(mix(wave, blowing * 0.7, far), squall(style, world_xz, time)), 0.0, 1.0);
}

// A gust front: a long band across the wind, running twice as fast as the waves, which
// lays the grass down as it passes. 0 without gusts.
fn squall(style: Style, world_xz: vec2<f32>, time: f32) -> f32 {
    let gusts = style.cover.z;
    if (gusts <= 0.0) {
        return 0.0;
    }
    let direction = style.wind.xy;
    let size = style.wind_detail.x;
    let along = (dot(world_xz, direction) - style.wind.w * time * 2.2) / size;
    let across = dot(world_xz, vec2<f32>(-direction.y, direction.x)) / size;
    // Ragged along its length, so it never looks ruled.
    let at = vec2<f32>(along * 0.3 + value_noise(vec2<f32>(across * 0.25, 5.0)) * 1.2, across * 0.06);
    let band = value_noise(at + 11.3) * 0.75 + value_noise(turned(at) * 3.0 + 2.9) * 0.25;
    // Stronger gusts are wider, and come more often.
    let edge = mix(0.76, 0.64, gusts);
    return smoothstep(edge, edge + 0.08, band) * mix(0.7, 1.0, gusts);
}

// Grass laid down by a gust shows the pale side of its blades.
fn gust_sheen(style: Style, color: vec3<f32>, gust: f32) -> vec3<f32> {
    return mix(color, color * vec3<f32>(1.22, 1.26, 1.12) + vec3<f32>(0.035, 0.045, 0.03), gust * 0.75);
}

// So that the grids of two noises never line up.
fn turned(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(p.x * 0.8 - p.y * 0.6, p.x * 0.6 + p.y * 0.8);
}

// Which of the two greens: the small patches of the map near the camera, then whole
// meadows further away.
fn meadow(variation: f32, world_xz: vec2<f32>, away: f32) -> f32 {
    let p = turned(world_xz);
    let broad = value_noise(p / 210.0 + 11.0);
    let middle = value_noise(world_xz / 58.0 + broad * 2.0);
    let wide = smoothstep(0.25, 0.75, broad * 0.55 + middle * 0.45) - 0.5;
    let small = (variation - 0.5) * mix(0.85, 0.3, smoothstep(60.0, 400.0, away));
    return clamp(0.5 + small + wide * 1.0, 0.0, 1.0);
}

struct Light {
    // 0.5 on flat ground, whatever the elevation of the sun.
    value: f32,
    shadow: f32,
    tint: vec3<f32>,
    direction: vec3<f32>,
    // How much wider than usual the border of the shade is.
    blur: f32,
    // What makes the shade lighter or darker here and there.
    shade: vec3<f32>,
}

// What the drifting clouds let through: 1 in the sun.
fn cloud_shadow(style: Style, world_xz: vec2<f32>, time: f32) -> f32 {
    let amount = style.sky.w;
    if (amount <= 0.0) {
        return 1.0;
    }
    let p = (world_xz - style.wind.xy * style.wind.w * 0.8 * time) / 130.0;
    let n = value_noise(p) * 0.62 + value_noise(p * 2.3 + 5.0) * 0.28 + value_noise(p * 7.0 + 9.0) * 0.1;
    let edge = mix(0.86, 0.5, amount);
    // Under a grey sky, none of them stands out.
    return mix(1.0 - 0.75 * smoothstep(edge - 0.035, edge + 0.035, n), 1.0, style.cover.y);
}

// What the shadow maps let through, looked for `away` metres closer to the sun.
fn sun_reaching(position: vec3<f32>, away: f32, frag_coord: vec2<f32>) -> f32 {
    let up = vec3<f32>(0.0, 1.0, 0.0);
    let view_z = (view.view_from_world * vec4<f32>(position, 1.0)).z;
    if (away <= 0.0) {
        return fetch_directional_shadow(0u, vec4<f32>(position, 1.0), up, view_z, frag_coord);
    }
    // As sharp as around the plant, if that map goes this far. Each begins, on the side of the
    // sun, with what it shows: before that, nothing would ever be in the shade.
    let light = &lights.directional_lights[0];
    let at = vec4<f32>(position + (*light).direction_to_light * away, 1.0);
    for (var i = get_cascade_index(0u, view_z); i < (*light).num_cascades; i++) {
        if (((*light).cascades[i].clip_from_world * at).z < 0.995) {
            return sample_directional_cascade(0u, i, at, up, frag_coord);
        }
    }
    return 1.0;
}

// Uses the first directional light of the scene. Shadows are looked for `away` metres
// closer to the sun, for what must not be in its own.
fn sun(normal: vec3<f32>, position: vec3<f32>, frag_coord: vec2<f32>, away: f32) -> Light {
    var light: Light;
    light.value = 0.5;
    light.blur = 1.0;
    light.shade = vec3<f32>(1.0);
    light.shadow = 1.0;
    light.tint = vec3<f32>(1.0);
    light.direction = vec3<f32>(0.0, 1.0, 0.0);
    if (lights.n_directional_lights > 0u) {
        let direction = lights.directional_lights[0].direction_to_light;
        let color = lights.directional_lights[0].color.rgb;
        light.direction = direction;
        light.value = dot(normal, direction) - direction.y + 0.5;
        light.tint = color / max(max(color.r, max(color.g, color.b)), 1e-5);
        // A coloured light is not a dimmer one.
        light.tint *= 1.0 + 0.55 * (1.0 - dot(light.tint, vec3<f32>(0.3, 0.59, 0.11)));
        if ((lights.directional_lights[0].flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u) {
            light.shadow = sun_reaching(position, away, frag_coord);
        }
    }
    return light;
}

// A tone in the shade: the colour itself, under the blue of the sky, shows through the
// painted one. In the evening, it turns to lilac.
fn shaded(style: Style, base: vec3<f32>, shadow: vec3<f32>) -> vec3<f32> {
    let sky = mix(vec3<f32>(0.40, 0.50, 0.62), vec3<f32>(0.46, 0.42, 0.56), style.light.x);
    return mix(shadow * mix(vec3<f32>(1.0), vec3<f32>(1.06, 0.9, 1.04), style.light.x),
        base * sky, style.light.y * 0.7);
}

// Along the border of a shadow, where the light only grazes, colours are the richest.
fn grazing_light(style: Style, lit: f32) -> vec3<f32> {
    return mix(vec3<f32>(1.0), vec3<f32>(1.22, 1.0, 0.72), lit * (1.0 - lit) * 4.0 * 0.6 * style.light.w);
}

// What comes through a leaf or a blade, seen against the sun.
fn through_leaf(style: Style, light: Light, color: vec3<f32>, position: vec3<f32>) -> vec3<f32> {
    let way = normalize(position - view.world_position);
    let against = clamp(dot(way, light.direction) * 0.6 + 0.4, 0.0, 1.0);
    return color * vec3<f32>(1.25, 1.1, 0.35) * light.tint
        * (against * against * against * style.light.z * 1.5);
}

// The tones of painted leaves, for the trees and for what else has leaves. The whole plant
// has a light and a dark side, by `normal`, and the `tone` of each leaf moves the border
// between them. `lit`: what the shadows and the clouds let through. Same tones in
// pictures.rs.
fn leaf_color(style: Style, light: Light, petal: vec3<f32>, tone: f32, random: f32, normal: vec3<f32>, position: vec3<f32>, lit: f32) -> vec3<f32> {
    let v = dot(normal, light.direction) * 0.5 + 0.5 + (tone - 0.5) * 0.6 + (random - 0.5) * 0.05;
    let sky = mix(0.82, 1.12, smoothstep(-0.5, 0.7, normal.y));
    // Teal in the shade, deeper in the hollows, with the top of each bunch still drawn.
    let dark = petal * vec3<f32>(0.27, 0.47, 0.56) * sky
        * mix(0.72, 1.0, smoothstep(0.16, 0.2, v)) * mix(1.0, 1.28, smoothstep(0.56, 0.6, v));
    let middle = petal * mix(vec3<f32>(0.58, 0.76, 0.74), vec3<f32>(0.96, 0.98, 0.9), smoothstep(0.54, 0.58, v));
    let bright = petal * vec3<f32>(1.16, 1.12, 0.96) + vec3<f32>(0.035, 0.035, 0.0);
    let sunny = smoothstep(0.37, 0.41, v) * lit;
    let warm = light.tint * grazing_light(style, sunny);
    var color = mix(shaded(style, petal, dark) * sky, middle * warm, sunny);
    color = mix(color, bright * light.tint, smoothstep(0.77, 0.81, v) * lit);
    // The thin edges of the crown let more of it through than its heart.
    return color + through_leaf(style, light, petal, position) * lit * (0.35 + 0.65 * tone);
}

// 0 under `edge` and 1 over it, with a border as wide as a pixel: `pixel` is how much `v`
// changes from one to the next.
fn above(edge: f32, v: f32, pixel: f32) -> f32 {
    return clamp((v - edge) / max(pixel, 0.0001) + 0.5, 0.0, 1.0);
}

// Stone, and whatever has flat faces: three tones in the sun, three in the shade, as for the
// leaves of the trees. `sun`: how much the face looks at it, `middle` for most of them.
// `side`: over 0 on the side of the sun. `sky`: how much the face looks at the sky, 0 for
// most. `lit`: what the shadows and the clouds let through.
fn stone_color(style: Style, light: Light, base: vec3<f32>, shadow: vec3<f32>, sun: f32, middle: vec2<f32>, side: f32, sky: f32, lit: f32) -> vec3<f32> {
    let in_sun = max(fwidth(sun), 0.001);
    let in_sky = max(fwidth(sky), 0.001);
    let deep = shaded(style, base, shadow);
    var dark = mix(deep, deep * vec3<f32>(1.38, 1.22, 1.16), above(-0.18, sky, in_sky));
    dark = mix(dark, deep * vec3<f32>(1.95, 1.62, 1.36), above(0.22, sky, in_sky));
    var sunny = mix(base * vec3<f32>(0.72, 0.69, 0.75), base, above(middle.x, sun, in_sun));
    sunny = mix(sunny, base * vec3<f32>(1.24, 1.19, 1.07), above(middle.y, sun, in_sun));
    // No two faces are quite the same.
    sunny *= 1.0 + clamp(sun - middle.y, -0.3, 0.3) * 0.25;
    let shown = lit * above(0.0, side, max(fwidth(side), 0.001));
    return mix(dark, sunny * light.tint * grazing_light(style, shown), shown);
}

// The colour of the air in a direction: golden around a low sun.
fn air(style: Style, way: vec3<f32>) -> vec3<f32> {
    var to_sun = vec3<f32>(0.0, 1.0, 0.0);
    if (lights.n_directional_lights > 0u) {
        to_sun = lights.directional_lights[0].direction_to_light;
    }
    let low = style.light.x;
    let toward = clamp(dot(way, to_sun) * 0.5 + 0.5, 0.0, 1.0);
    // Painted rather than computed: blue times gold would be a dull green.
    let light = dot(style.haze.rgb, vec3<f32>(0.3, 0.5, 0.2));
    let lilac = vec3<f32>(0.80, 0.66, 0.92);
    let cream = mix(vec3<f32>(1.24, 1.0, 0.56), vec3<f32>(1.36, 0.84, 0.36), low * low);
    let evening = mix(lilac, cream, smoothstep(0.15, 0.95, toward)) * (light * 1.06 + 0.05);
    let glow = pow(toward, 10.0) * mix(0.05, 0.14, low) * style.light.w;
    var color = mix(style.haze.rgb, evening, low * 0.85) + vec3<f32>(1.0, 0.8, 0.45) * glow;
    // Grey under the clouds.
    let grey = dot(color, vec3<f32>(0.3, 0.59, 0.11));
    color = mix(color, vec3<f32>(grey) * vec3<f32>(0.9, 0.95, 1.0) * 0.9, style.cover.y * 0.75);
    // Night: deep blue, lighter toward the moon and along the horizon.
    let up = clamp(way.y, 0.0, 1.0);
    let moonlit = pow(toward, 6.0) * 0.06 * (1.0 - style.cover.y * 0.7);
    let night = mix(vec3<f32>(0.05, 0.075, 0.14), vec3<f32>(0.02, 0.032, 0.075), smoothstep(0.0, 0.5, up))
        + vec3<f32>(0.5, 0.58, 0.75) * moonlit;
    color = mix(color, night * mix(1.0, 0.75, style.cover.y), style.weather.x);
    return color + vec3<f32>(0.55, 0.6, 0.75) * lightning_at(style).y * 0.45;
}

fn cel(style: Style, light: Light, jitter: f32, base: vec3<f32>, shadow: vec3<f32>, highlight: vec3<f32>) -> vec3<f32> {
    let v = light.value + jitter * style.cel.w;
    let soft = max(style.cel.z, 0.001) * light.blur;
    let lit = smoothstep(style.cel.x - soft, style.cel.x + soft, v)
        * smoothstep(0.25, 0.75, light.shadow) * clouded(style);
    let bright = smoothstep(style.cel.y - soft, style.cel.y + soft, v);
    let sunny = mix(base, highlight, bright) * light.tint * grazing_light(style, lit);
    return mix(shaded(style, base, shadow) * light.shade, sunny, lit);
}

// Light finds its way into the shade in places: lighter and darker clumps of grass, which
// melt together far away.
fn dapple(world_xz: vec2<f32>, away: f32) -> f32 {
    let wide = value_noise(turned(world_xz) / 8.5 + 2.0);
    let n = wide * 0.5 + value_noise(world_xz / 2.6 + wide * 2.0) * 0.5;
    return mix(mix(0.84, 1.3, smoothstep(0.32, 0.68, n)), 1.07, smoothstep(70.0, 320.0, away));
}

// The country under the horizon, far below in the mist: what surrounds the map fades to it.
fn beneath(style: Style, way: vec3<f32>) -> vec3<f32> {
    let mist = air(style, way);
    if (style.horizon.x <= 0.0) {
        return mist;
    }
    let p = view.world_position.xz + way.xz / max(-way.y, 0.02) * 700.0;
    let wide = value_noise(p / 900.0 + 5.0);
    let banks = wide * 0.55 + value_noise(turned(p) / 330.0 + wide * 2.0) * 0.3 + value_noise(p / 120.0) * 0.15;
    var land = mix(style.grass_shadow.rgb, style.grass_a.rgb, 0.4);
    land = mix(land, style.snow_shadow.rgb, style.horizon.z);
    land = weathered(style, mix(land, style.water.rgb, style.horizon.y));
    let clear = smoothstep(0.62, 0.4, banks) * 0.3 * smoothstep(0.02, 0.3, -way.y);
    let bright = mix(mist, vec3<f32>(1.0), 0.22 * smoothstep(0.5, 0.72, banks) * smoothstep(0.0, 0.2, -way.y));
    return mix(bright, land, clear);
}

// Every bump of a far hill has its own border between sun and shade: too sharp, they
// are specks.
fn far_blur(away: f32) -> f32 {
    return mix(1.0, 4.0, smoothstep(80.0, 500.0, away));
}

fn grass_color(style: Style, light: Light, jitter: f32, variation: f32) -> vec3<f32> {
    let base = mix(style.grass_a.rgb, style.grass_b.rgb, variation);
    let shadow = style.grass_shadow.rgb * mix(0.85, 1.3, variation);
    return cel(style, light, jitter, base, shadow, style.grass_highlight.rgb);
}

fn apply_haze(style: Style, color: vec3<f32>, position: vec3<f32>) -> vec3<f32> {
    return hazed(style, weathered(style, color), position);
}

// The same, for a colour which already went through `weathered`.
fn hazed(style: Style, color: vec3<f32>, position: vec3<f32>) -> vec3<f32> {
    let d = distance(position, view.world_position);
    let hidden = smoothstep(style.extent.z, style.extent.w, d);
    if (hidden <= 0.0) {
        return color;
    }
    return mix(color, air(style, (position - view.world_position) / max(d, 1e-3)), hidden);
}
