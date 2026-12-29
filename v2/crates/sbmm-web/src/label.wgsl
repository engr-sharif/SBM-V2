// Names on the view: one quad a label, cut from a picture of the layer's names.
//
// The text is drawn by the page (a browser sets type better than anything
// written here would) into an atlas: light letters on a dark halo,
// straight alpha. The engine only says which names are shown and where
// (sbmm-core/src/labels.rs). Positions and sizes are CSS pixels.
// `common.wgsl` is prepended.

@group(0) @binding(1) var A: texture_2d<f32>;
@group(0) @binding(2) var A_s: sampler;

struct LabelOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) tint: vec4<f32>,
}

@vertex
fn vs(@location(0) corner: vec2<f32>, @location(1) rect: vec4<f32>, @location(2) uvr: vec4<f32>, @location(3) tint: vec4<f32>, @location(4) turn: vec2<f32>) -> LabelOut {
    // the picture's pixels on the screen's pixels: the corner is snapped, and the
    // size is a whole number of them already
    let size = rect.zw * G.full.z;
    var px = round(rect.xy * G.full.z - size * 0.5) + (corner * 0.5 + 0.5) * size;
    // a name that runs along its line is turned about its middle
    if (turn.y != 0.0) {
        let c = corner * 0.5 * size;
        px = rect.xy * G.full.z + vec2<f32>(c.x * turn.x - c.y * turn.y, c.x * turn.y + c.y * turn.x);
    }
    var o: LabelOut;
    o.pos = vec4<f32>(px.x / G.full.x * 2.0 - 1.0, 1.0 - px.y / G.full.y * 2.0, 0.5, 1.0);
    o.uv = uvr.xy + (corner * 0.5 + 0.5) * uvr.zw;
    o.tint = tint;
    return o;
}

@fragment
fn fs(i: LabelOut) -> @location(0) vec4<f32> {
    let t = textureSampleLevel(A, A_s, i.uv, 0.0);
    if (t.a < 0.004) { discard; }
    // as the page drew it, in display space, which is how the browser itself
    // would lay it over the view; the picture's alpha is straight
    let a = t.a * i.tint.a;
    return vec4<f32>(t.rgb * i.tint.rgb * a, a);
}
