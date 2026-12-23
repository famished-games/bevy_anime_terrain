// Enlarges the drawing in the corner of a view to the whole of it. After EASU, the first
// half of FSR 1 by AMD (MIT licence): each pixel is a mean of twelve texels, taken along the
// edge it is on, if any, so that edges stay sharp and smooth.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

// Mirrors `Enlarged` in quality.rs.
struct Enlarged {
    view: vec4<f32>,
    drawn: vec2<f32>,
}

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;
@group(0) @binding(2) var<uniform> enlarged: Enlarged;

// As the eye sees them: the light goes up fast in the brightest ones.
fn texel(at: vec2<f32>) -> vec4<f32> {
    let inside = clamp(at, vec2<f32>(0.0), enlarged.drawn - 1.0) + enlarged.view.xy;
    let color = textureLoad(screen, vec2<i32>(inside), 0);
    return vec4<f32>(sqrt(max(color.rgb, vec3<f32>(0.0))), color.a);
}

fn luma(color: vec4<f32>) -> f32 {
    return dot(color.rgb, vec3<f32>(0.5, 1.0, 0.5));
}

struct Edge {
    // across it, then how much of an edge it is
    way: vec2<f32>,
    much: f32,
}

// What the cross around a texel says of the edge there: above, left, itself, right, below.
fn edge_at(up: f32, left: f32, here: f32, right: f32, down: f32) -> Edge {
    let way = vec2<f32>(right - left, down - up);
    let most = max(max(abs(vec2<f32>(right, down) - here), abs(here - vec2<f32>(left, up))),
        vec2<f32>(1e-5));
    let much = clamp(abs(way) / most, vec2<f32>(0.0), vec2<f32>(1.0));
    return Edge(way, dot(much, much));
}

struct Sum {
    color: vec4<f32>,
    weight: f32,
}

struct Kernel {
    way: vec2<f32>,
    // narrower across the edge, and longer along it
    stretch: vec2<f32>,
    lobe: f32,
}

fn add(sum: ptr<function, Sum>, kernel: Kernel, away: vec2<f32>, color: vec4<f32>) {
    let turned = vec2<f32>(dot(away, kernel.way), dot(away, vec2<f32>(-kernel.way.y, kernel.way.x)))
        * kernel.stretch;
    // Close to a Lanczos window, which ends at `1 / lobe`.
    let d = min(dot(turned, turned), 1.0 / kernel.lobe);
    let base = 0.4 * d - 1.0;
    let window = kernel.lobe * d - 1.0;
    let weight = (1.5625 * base * base - 0.5625) * window * window;
    (*sum).color += color * weight;
    (*sum).weight += weight;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let place = in.position.xy - enlarged.view.xy;
    // Another view may share the target.
    if (any(place < vec2<f32>(0.0)) || any(place > enlarged.view.zw)) {
        return textureLoad(screen, vec2<i32>(in.position.xy), 0);
    }
    let at = place * enlarged.drawn / enlarged.view.zw - 0.5;
    let corner = floor(at);
    let part = at - corner;

    //     b c
    //   e f g h
    //   i j k l
    //     n o
    let f = texel(corner);
    let g = texel(corner + vec2<f32>(1.0, 0.0));
    let j = texel(corner + vec2<f32>(0.0, 1.0));
    let k = texel(corner + vec2<f32>(1.0, 1.0));
    let least = min(min(f, g), min(j, k));
    let most = max(max(f, g), max(j, k));
    // Flat paint, most of a picture here.
    if (all(most.rgb - least.rgb < vec3<f32>(0.004))) {
        let color = mix(mix(f, g, part.x), mix(j, k, part.x), part.y);
        return vec4<f32>(color.rgb * color.rgb, color.a);
    }
    let b = texel(corner + vec2<f32>(0.0, -1.0));
    let c = texel(corner + vec2<f32>(1.0, -1.0));
    let e = texel(corner + vec2<f32>(-1.0, 0.0));
    let h = texel(corner + vec2<f32>(2.0, 0.0));
    let i = texel(corner + vec2<f32>(-1.0, 1.0));
    let l = texel(corner + vec2<f32>(2.0, 1.0));
    let n = texel(corner + vec2<f32>(0.0, 2.0));
    let o = texel(corner + vec2<f32>(1.0, 2.0));

    // The edge at each of the four texels around, by how close they are.
    let lf = luma(f);
    let lg = luma(g);
    let lj = luma(j);
    let lk = luma(k);
    let edges = array<Edge, 4>(
        edge_at(luma(b), luma(e), lf, lg, lj),
        edge_at(luma(c), lf, lg, luma(h), lk),
        edge_at(lf, luma(i), lj, lk, luma(n)),
        edge_at(lg, lj, lk, luma(l), luma(o)),
    );
    let close = vec4<f32>((1.0 - part.x) * (1.0 - part.y), part.x * (1.0 - part.y),
        (1.0 - part.x) * part.y, part.x * part.y);
    var way = edges[0].way * close.x + edges[1].way * close.y + edges[2].way * close.z
        + edges[3].way * close.w;
    var much = dot(vec4<f32>(edges[0].much, edges[1].much, edges[2].much, edges[3].much), close);
    let long = dot(way, way);
    way = select(way * inverseSqrt(max(long, 1e-9)), vec2<f32>(1.0, 0.0), long < 1.0 / 32768.0);
    much = much * much * 0.25;
    let diagonal = 1.0 / max(abs(way.x), abs(way.y));
    let kernel = Kernel(way, vec2<f32>(1.0 + (diagonal - 1.0) * much, 1.0 - 0.5 * much),
        0.5 - 0.29 * much);

    var sum = Sum(vec4<f32>(0.0), 0.0);
    add(&sum, kernel, vec2<f32>(0.0, -1.0) - part, b);
    add(&sum, kernel, vec2<f32>(1.0, -1.0) - part, c);
    add(&sum, kernel, vec2<f32>(-1.0, 0.0) - part, e);
    add(&sum, kernel, -part, f);
    add(&sum, kernel, vec2<f32>(1.0, 0.0) - part, g);
    add(&sum, kernel, vec2<f32>(2.0, 0.0) - part, h);
    add(&sum, kernel, vec2<f32>(-1.0, 1.0) - part, i);
    add(&sum, kernel, vec2<f32>(0.0, 1.0) - part, j);
    add(&sum, kernel, vec2<f32>(1.0, 1.0) - part, k);
    add(&sum, kernel, vec2<f32>(2.0, 1.0) - part, l);
    add(&sum, kernel, vec2<f32>(0.0, 2.0) - part, n);
    add(&sum, kernel, vec2<f32>(1.0, 2.0) - part, o);
    // No halo beside an edge.
    let color = clamp(sum.color / sum.weight, least, most);
    return vec4<f32>(color.rgb * color.rgb, color.a);
}
