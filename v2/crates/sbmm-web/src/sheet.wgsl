// A surface that someone has designed, over the ground: the top of a cap. A
// mesh of the design's own nodes (`sheet.rs`), drawn with the ground, against
// its depth, so that ground in front of it hides it; and see-through, as much
// as its layer's opacity says.
//
// SEE-THROUGH IS A SCREEN OF DOTS, the one the trees come in by: a pixel is
// the sheet or it is what lies under it, never a mixture. So the sheet needs
// no order to be drawn in and no blending (which WebGL2 cannot give one target
// and not the other), and it says of each pixel it has whose it is: below
// zero, as everything that stands does. What is laid on the ground is then not
// drawn over the sheet, and is seen through it at the pixels it leaves. The
// screen is another each time a view at rest is drawn, so at rest it is a wash.
//
// It is lit as the ground is: by the sun and the sky as they are, with the
// hills' shadows and what stands on the ground casting on it.
//
// `common.wgsl` and `light.wgsl` are prepended.

struct Sheet {
    tint: vec4<f32>,  // its colour, linear; w = feet of the design still to be laid over what is built (the cap's own layers, over the fill)
    how: vec4<f32>,   // x = how much of it is drawn, 0 to 1; y = 1 when it wears the values at its nodes (how deep the fill is); z = 1 while it is being built, up to w, an elevation
}

@group(0) @binding(1) var<uniform> P: Sheet;

struct TOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) up: f32,         // feet over the ground there
    @location(3) worn: vec4<f32>,
    @location(4) top: f32,        // feet still to be built there
}

const UP: f32 = 256.0;   // feet over the ground that a corner's fourth byte is a share of (sheet.rs)

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) n: vec4<f32>, @location(2) worn: vec4<f32>) -> TOut {
    var z = p.z;
    if (P.how.z > 0.5) { z = min(z - P.tint.w, P.how.w); }
    let world = vec3<f32>(p.xy, z * G.hq.w);
    var o: TOut;
    o.pos = G.view_proj * vec4<f32>(world, 1.0);
    o.world = world;
    // a direction on a shape made taller: divided by the stretch
    o.n = normalize(vec3<f32>(n.xy, n.z / G.hq.w));
    o.up = max(n.w * UP - (p.z - z), 0.0);
    o.top = max(p.z - P.tint.w - z, 0.0);
    o.worn = vec4<f32>(pow(worn.rgb, vec3<f32>(2.2)), worn.a);
    return o;
}

struct TFrag {
    @location(0) color: vec4<f32>,
    // the second target is the GROUND's depth: a sheet over the ground is not ground, and says so
    @location(1) depth: vec4<f32>,
}

@fragment
fn fs(i: TOut) -> TFrag {
    if (screen(i.pos.xy) >= P.how.x || in_cut(i.world.xy)) { discard; }
    var n = normalize(i.n);
    // while it is being built, what is still to come up is a level working surface of fill, tracked by what spreads it
    let working = select(0.0, smoothstep(0.02, 0.4, i.top), P.how.z > 0.5);
    n = normalize(mix(n, vec3<f32>(0.0, 0.0, 1.0), working));
    // seen from under it (from down in the pit it covers) it is the same sheet, and darker
    var under = 1.0;
    if (dot(n, G.eye.xyz - i.world) < 0.0) { n = -n; under = 0.7; }
    let amb = G.sun.w;
    let stands = light_at(i.world.xy);
    let sun = past_hills(stands, i.up) * past_things(i.world + n, i.pos.xy);
    let now = (amb * mix(1.0, stands.y, G.full.w) + (1.0 - amb) * sun * max(dot(n, G.sun.xyz), 0.0) / max(G.sun.z, 0.15)) * under;
    // the tracks of what spreads it, faint, wandering, and gone where they are finer than a pixel; and its dampness in lumps
    let px = max(length(dpdx(i.world.xy)), length(dpdy(i.world.xy)));
    let along = i.world.y * 0.96 - i.world.x * 0.28;
    let across = i.world.x * 0.96 + i.world.y * 0.28 + 2.2 * sin(along / 61.0) + 1.1 * sin(along / 23.0 + 1.7);
    let track = sin(across * 0.45) * (1.0 - smoothstep(1.5, 5.0, px));
    let lumps = sin(i.world.x / 37.0 + 1.3 * sin(i.world.y / 53.0)) * sin(i.world.y / 41.0 + 1.1 * sin(i.world.x / 67.0));
    let fill = vec3<f32>(0.215, 0.165, 0.112) * (1.0 + 0.035 * track + 0.06 * lumps);
    let bare = max(working, select(0.0, smoothstep(0.0, 0.6, P.tint.w), P.how.z > 0.5));
    // (built and finished it is shown seeded: grass, in patches, thin where it is steep)
    let sown = mix(vec3<f32>(0.095, 0.130, 0.040), vec3<f32>(0.185, 0.175, 0.075), clamp(0.45 + 0.4 * lumps + 0.12 * track + 1.6 * (1.0 - normalize(i.n).z), 0.0, 1.0));
    var col = mix(select(P.tint.rgb, sown, P.how.z > 0.5), fill, bare) * clamp(now, 0.2, 1.4) * hue(1.0 - amb * mix(1.0, stands.y, G.full.w) * under / max(now, 0.001));
    if (P.how.y > 0.5 && bare < 0.5) {
        // a colour that means a value takes the relief lightly, as the ground's does
        col = mix(col, i.worn.rgb * mix(1.0, clamp(now, 0.42, 1.28), 0.5), i.worn.a);
    }
    let far = max(distance(G.eye.xyz, i.world) - G.cam_f.w, 0.0);
    col = mix(col, haze_to(i.world), veil(i.world, far));
    var o: TFrag;
    o.color = vec4<f32>(encode(col), 1.0);
    o.depth = vec4<f32>(-dot(i.world - G.eye.xyz, G.cam_f.xyz), 0.0, 0.0, 1.0);
    return o;
}
