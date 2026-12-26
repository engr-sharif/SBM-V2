// THE SKY WITH ITS CLOUDS. Fair-weather clouds are heaps on a level floor: a layer a few thousand
// feet up and half as deep, in which how much cloud the picture has over a place is how high the
// heap there stands. A ray is walked through the layer a few steps, starting a different part of
// a step in at every pixel (and on every sample of a view at rest, which makes them smooth); each
// step that is in a heap takes the light of its height and of the side it is on. They lie over the
// GROUND, so they pass each other as the eye moves and their shadows are where they are.
//
// `common.wgsl` and `light.wgsl` are prepended: the clear sky, and the picture (`Y`).

const CLOUD_DEEP: f32 = 2700.0;
const CLOUD_STEPS: i32 = 20;
const BILLOW_WIDE: f32 = 11000.0;

// where in its first step a ray starts, 0 to 1: a pixel of the sky says (sky.wgsl); a ray off a water surface is left to chance
var<private> cloud_start: f32 = -1.0;

fn fair(d: vec3<f32>, behind: vec3<f32>) -> vec3<f32> {
    let el = d.z + 0.006;   // (the layer curves down with the earth: at the horizon it is far off, not nowhere)
    let clear = smoothstep(0.004, 0.05, d.z);
    if (clear <= 0.0) { return behind; }
    let t0 = CLOUD_UP / el;
    let dt = CLOUD_DEEP / el / f32(CLOUD_STEPS);
    // the picture is read as coarsely as a pixel is wide there
    let px = 2.0 * length(G.cam_u.xyz) / G.fog.w * t0;
    // (and off water, whose face is rough, more coarsely still)
    let rough = select(0.0, 1.7, cloud_start < 0.0);
    let lod = clamp(log2(max(px * 2.0, dt * 0.36) * 256.0 / CLOUD_WIDE) + rough, 0.0, 5.0);
    // (and as coarsely as a step is long: what falls between two steps is only grain)
    let lod_b = clamp(log2(max(px * 2.0, dt * 0.36) * 256.0 / BILLOW_WIDE) + rough, 1.0, 6.0);
    let q0 = fract(d.xy * vec2<f32>(913.1, 771.7) + d.z * 631.3);
    let q = q0 + dot(q0, q0.yx + 33.33);
    let start = select(fract((q.x + q.y) * q.x + G.jit.z * 0.618034), cloud_start, cloud_start >= 0.0);

    let day = clamp(G.beam.g * 1.4, 0.0, 1.0);
    // (once the sun has set, its last colour goes off them as the light goes)
    let gone = 1.0 - smoothstep(-0.10, 0.0, G.heaven.z);
    let sunny = mix(mix(G.glow.rgb, G.horizon.rgb, 0.36 + 0.50 * gone) * vec3<f32>(0.95, 0.82, 0.90), G.beam.rgb * vec3<f32>(0.99, 0.98, 0.96), day);
    let air = rim(d.xy);
    // (their shaded side is grey under a high sun: as blue as the sky it would be a hole in the cloud)
    let high = smoothstep(0.10, 0.45, G.heaven.z);
    var dim = mix(air * mix(0.68, 0.76, high), G.zenith.rgb, mix(0.30, 0.22, high)) * mix(0.85, 1.0, day);
    dim = mix(dim, vec3<f32>(0.98, 1.0, 1.06) * dot(dim, vec3<f32>(0.30, 0.55, 0.15)), 0.62 * high);
    let to = G.heaven.xy / max(length(G.heaven.xy), 0.05);
    // with the sun low and ahead it is their dark side that is seen, with light round its edge
    let near = max(dot(d, G.heaven.xyz), 0.0);
    let lining = pow(near, 9.0) * mix(0.65, 0.10, smoothstep(0.08, 0.40, G.heaven.z));
    let ahead = near * near * (1.0 - smoothstep(0.1, 0.5, G.heaven.z)) * 0.58;

    var left = 1.0;
    var light = 0.0;
    for (var k = 0; k < CLOUD_STEPS; k++) {
        let s = f32(k) + start;
        let z = s / f32(CLOUD_STEPS);
        let p = G.eye.xy + d.xy * (t0 + s * dt);
        let m = textureSampleLevel(Y, Y_s, p / CLOUD_WIDE, lod).r;
        let tall = clamp((m - CLOUD_LEAST) * 3.4, 0.0, 1.0);
        if (tall <= 0.0) { continue; }
        let b = textureSampleLevel(Y, Y_s, (p + vec2<f32>(1500.0, 900.0) * z) / BILLOW_WIDE, lod_b).g;
        let inside = sqrt(tall) - z - (1.0 - b) * (0.26 + 0.40 * z);
        if (inside <= 0.0) { continue; }
        let thick = smoothstep(0.0, 0.26, inside) * smoothstep(0.0, 0.07, z);
        let a = 1.0 - exp(-thick * min(dt, 900.0) * 0.0075);
        // light: from above, and from the side the sun is on
        let m2 = textureSampleLevel(Y, Y_s, (p + to * 1300.0) / CLOUD_WIDE, lod).r;
        let lit = clamp(0.06 + 0.95 * z + (m - m2) * 2.8 + (b - 0.5) * 0.50, 0.0, 1.0);
        light += lit * (a * left);
        left *= 1.0 - a;
        if (left < 0.02) { break; }
    }
    // (the dark of the side turned away, and the light round its edge, go by how much cloud there was along the whole
    // way: gone by at each step, they would show which step came first)
    let all = 1.0 - left;
    let sum = mix(dim, sunny, light / max(all, 0.001) * (1.0 - ahead * all)) * all + sunny * (lining * all * (1.0 - 0.85 * all));
    // the far ones are in the haze: they pale into it, and only the last of them are seen through
    let far = 1.0 - exp(-t0 / 120000.0);
    let c = mix(sum, mix(air, behind, 0.5) * (1.0 - left), far * 0.8);
    return mix(behind, soft(c + behind * left), clear * mix(1.0, 0.6, far) * G.zenith.w);
}

// one layer over all of it, thicker here and thinner there
fn overcast(d: vec3<f32>, c: vec3<f32>) -> vec3<f32> {
    let p = G.eye.xy + d.xy * (CLOUD_UP / (d.z + 0.05));
    let far = clamp(log2(8.0 / (d.z * 10.0 + 0.6)), 0.0, 5.0);
    let a = textureSampleLevel(Y, Y_s, p / 61000.0, far).r;
    let b = textureSampleLevel(Y, Y_s, (p + 4000.0 * a) / vec2<f32>(23000.0, 17000.0), far).g;
    let t = (a - 0.5) * 0.62 + (b - 0.5) * 0.30;
    return c * (1.0 + t * G.horizon.w * smoothstep(0.0, 0.10, d.z));
}

// the sky along a direction (unit vector, z up)
fn sky(d: vec3<f32>) -> vec3<f32> {
    var c = clear_sky(d);
    if (SKIES) {
        if (d.z > 0.0) {
            if (G.horizon.w > 0.0) { c = overcast(d, c); }
            if (G.zenith.w > 0.0) { c = fair(d, c); }
        }
    }
    return beyond(c, d);
}
