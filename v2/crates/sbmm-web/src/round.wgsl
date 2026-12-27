// WHAT IS ROUND (the holes' columns and the wells: `columns.wgsl`, `wells.wgsl`).
//
// A column is drawn as a twelve-sided prism, and is not one: the prism is only
// what the card is asked to colour. Which of its pixels are the column's, and
// which way the column faces at each, is worked out here from the ray through
// the pixel and the column's own axis, exactly. So a side is a smooth curve and
// an end a true ellipse, however near it is looked at.
//
// It is lit by a lamp of its own, over the shoulder of whoever looks: nothing
// down a hole is in sunlight.
//
// `common.wgsl` is before this.

const HULL: f32 = 1.0353;   // how much wider the prism is than what is in it: 1 / cos(pi / 12)
const EDGE: vec3<f32> = vec3<f32>(0.010, 0.014, 0.018);

struct Round {
    s: f32,          // how far from the axis it is seen, of the way to the silhouette: under 0 to the left; over 1, past it
    n: vec3<f32>,    // the way the surface faces
    lit: f32,        // how much of the lamp falls on it
    glint: f32,      // and how much of it is thrown back at the eye
    turn: f32,       // how far round it, radians
    z: f32,          // how much higher than the prism's own point the column's is, feet as drawn
}

// `end` says it is a flat end (looking up or down) that is asked about
fn round_at(world: vec3<f32>, axis: vec2<f32>, r: f32, end: f32) -> Round {
    var o: Round;
    let v = G.eye.xyz - world;
    let plan = max(length(v.xy), 1e-4);
    let across = v.xy / plan;                          // towards the eye, on the plan
    let side = vec2<f32>(-across.y, across.x);
    let p = world.xy - axis;
    if (abs(end) > 0.5) {
        o.s = length(p) / r;
        o.n = vec3<f32>(0.0, 0.0, end);
        o.turn = atan2(p.y, p.x);
        o.z = 0.0;
    } else {
        // the ray through this pixel passes the axis at the same distance all along it
        o.s = dot(p, side) / r;
        let c = sqrt(max(1.0 - o.s * o.s, 0.0));
        o.n = vec3<f32>(across * c + side * o.s, 0.0);
        o.turn = atan2(o.n.y, o.n.x);
        o.z = (c * r - dot(p, across)) * v.z / plan;
    }
    let lamp = normalize(vec3<f32>(across * 0.66 + side * -0.46, 0.60));
    let half_ = normalize(lamp + normalize(v));
    o.lit = 0.46 + 0.60 * max(dot(o.n, lamp), 0.0);
    o.glint = pow(max(dot(o.n, half_), 0.0), 36.0);
    return o;
}

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let w = q + dot(q, q.yx + 33.33);
    return fract((w.x + w.y) * w.x * 7.13);
}
