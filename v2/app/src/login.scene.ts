// The scene behind the password: the site itself, as points of light over its own lidar.
//
// One WebGL2 canvas with nothing in it but arithmetic: no library, no picture, no vertex buffer. A point's number is
// its place (a row, and how far along it), its place is where it stands on the ground, and the ground is the relief in
// login.relief.ts. Four things are drawn:
//
//   the sky      what light there is, low over the hills across the lake
//   the ground   dark, with its contours: it is what hides the far side of a hill, so that the points read as land
//   the points   ~300,000 of them, in rows, as an aircraft's scanner lays them down
//   the water    the same points again, upside down under the level of the lake and of the impoundment, and kept only
//                where the line of sight to them meets that water
//
// and one line of light goes out over all of it. It runs in a worker of its own (login.worker.ts), so that the app
// starting up on the page cannot make it stumble, nor it the app. Time is handed in: the same moment is the same picture.

import { HEAD } from "./login.relief.ts";

type Head = typeof HEAD.site;
type Field = { head: Head; z: Float32Array; what: Uint8Array };

// ---- the relief ----

/** Raw deflate, undone (RFC 1951). The browser's own takes a stream and a promise; this is a hundredth of a second and is there everywhere. */
export function inflate(src: Uint8Array, size: number): Uint8Array {
  const out = new Uint8Array(size);
  let at = 0, bits = 0, held = 0, n = 0;
  const take = (k: number): number => {
    while (held < k) { bits |= src[at++]! << held; held += 8; }
    const v = bits & ((1 << k) - 1);
    bits >>>= k; held -= k;
    return v;
  };
  type Tree = { count: Uint16Array; symbol: Uint16Array };
  const tree = (lengths: ArrayLike<number>): Tree => {
    const count = new Uint16Array(16), offs = new Uint16Array(16), symbol = new Uint16Array(lengths.length);
    for (let i = 0; i < lengths.length; i++) count[lengths[i]!]!++;
    count[0] = 0;
    for (let i = 1; i < 16; i++) offs[i] = offs[i - 1]! + count[i - 1]!;
    for (let i = 0; i < lengths.length; i++) if (lengths[i]) symbol[offs[lengths[i]!]!++] = i;
    return { count, symbol };
  };
  const read = (t: Tree): number => {
    let code = 0, first = 0, index = 0;
    for (let len = 1; len < 16; len++) {
      code |= take(1);
      const c = t.count[len]!;
      if (code - first < c) return t.symbol[index + code - first]!;
      index += c; first = (first + c) << 1; code <<= 1;
    }
    throw new Error("the relief is spoiled");
  };
  const LEN = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
  const LEX = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
  const DIST = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
  const DEX = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
  for (let last = 0; !last;) {
    last = take(1);
    const type = take(2);
    if (type === 0) {
      bits = held = 0;
      const len = src[at]! | (src[at + 1]! << 8);
      out.set(src.subarray(at + 4, at + 4 + len), n);
      at += 4 + len; n += len;
      continue;
    }
    let lit: Tree, dist: Tree;
    if (type === 1) {
      const l = new Uint8Array(288).fill(8, 0, 144).fill(9, 144, 256).fill(7, 256, 280).fill(8, 280);
      lit = tree(l); dist = tree(new Uint8Array(30).fill(5));
    } else {
      const nl = take(5) + 257, nd = take(5) + 1, nc = take(4) + 4, l = new Uint8Array(nl + nd), cl = new Uint8Array(19);
      [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15].slice(0, nc).forEach(i => { cl[i] = take(3); });
      const ct = tree(cl);
      for (let i = 0; i < nl + nd;) {
        const s = read(ct);
        if (s < 16) { l[i++] = s; continue; }
        const prev = s === 16 ? l[i - 1]! : 0, times = s === 16 ? 3 + take(2) : s === 17 ? 3 + take(3) : 11 + take(7);
        l.fill(prev, i, i + times);
        i += times;
      }
      lit = tree(l.subarray(0, nl)); dist = tree(l.subarray(nl));
    }
    for (;;) {
      const s = read(lit);
      if (s < 256) { out[n++] = s; continue; }
      if (s === 256) break;
      const len = LEN[s - 257]! + take(LEX[s - 257]!), d = read(dist), back = DIST[d]! + take(DEX[d]!);
      for (let i = 0; i < len; i++, n++) out[n] = out[n - back]!;
    }
  }
  return out;
}

/** The two grids of the relief, their heights in feet over the lake. */
export function relief(body: string): { site: Field; world: Field } {
  const packed = Uint8Array.from(atob(body), c => c.charCodeAt(0));
  const size = (h: Head) => h.w * h.h * 3;
  const all = inflate(packed, size(HEAD.site) + size(HEAD.world));
  const field = (head: Head, from: number): Field => {
    const { w, h, zmin, step } = head, n = w * h, q = new Int32Array(n), z = new Float32Array(n), what = new Uint8Array(n);
    for (let j = 0, o = 0; j < h; j++) for (let i = 0; i < w; i++, o++) {
      const f = all[from + o]! | (all[from + n + o]! << 8), d = f & 1 ? -(f + 1) / 2 : f / 2;
      q[o] = d + (i ? q[o - 1]! : 0) + (j ? q[o - w]! : 0) - (i && j ? q[o - w - 1]! : 0);
      z[o] = zmin + q[o]! * step - HEAD.lake;
      what[o] = all[from + 2 * n + o]! ^ (i ? what[o - 1]! : 0);
    }
    return { head, z, what };
  };
  return { site: field(HEAD.site, 0), world: field(HEAD.world, size(HEAD.site)) };
}

// ---- where things are, in feet from the middle of the impoundment, over the lake's level ----

const OX = 6372800, OY = 2127830;
/** How much the heights are stood up. The app's own view opens steeper than this. */
const RELIEF = 1.35;
/** The impoundment's water by the lidar's own flat return, over the lake. */
const HERMAN = 1336.6 - HEAD.lake;
/** The nearest row of points, from under where it is seen from (as in the shaders). */
const R0 = 520;

type V3 = [number, number, number];
type Pose = { eye: V3; yaw: number; pitch: number; fov: number };
const mix = (a: number, b: number, t: number) => a + (b - a) * t;
const clamp = (v: number, a = 0, b = 1) => Math.min(b, Math.max(a, v));
const smooth = (a: number, b: number, v: number) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };

/** The ground's height over the lake, stood up, at a place. */
function groundOf(site: Field, world: Field): (x: number, y: number) => number {
  const read = (f: Field, x: number, y: number): number => {
    const u = (x + OX - f.head.x0) / f.head.cell, v = (y + OY - f.head.y0) / f.head.cell, i = Math.floor(u), j = Math.floor(v), { w, h } = f.head;
    if (i < 0 || j < 0 || i >= w - 1 || j >= h - 1) return NaN;
    const a = u - i, b = v - j, o = j * w + i;
    return ((f.z[o]! * (1 - a) + f.z[o + 1]! * a) * (1 - b) + (f.z[o + w]! * (1 - a) + f.z[o + w + 1]! * a) * b) * RELIEF;
  };
  return (x, y) => { const z = read(site, x, y), q = z === z ? z : read(world, x, y); return q === q ? q : 0; };
}

/** Where it is seen from: low over the hills east of the pits, looking west over the ponds and the impoundment to the lake, and Mount Konocti across it. */
const standing = (w: number, h: number): Pose =>
  h > w ? { eye: [3350, 1150, 860], yaw: 247, pitch: -14, fov: 50 } : { eye: [2850, 1050, 640], yaw: 243, pitch: -7.6, fov: 40 };

/** The same view for a picture drawn once, without the graphics card (login.still.ts). */
export function viewpoint(site: Field, world: Field, w: number, h: number) {
  const { eye, yaw, pitch, fov } = standing(w, h), rad = Math.PI / 180, f = h / 2 / Math.tan((fov * rad) / 2), cy = Math.cos(yaw * rad), sy = Math.sin(yaw * rad), cp = Math.cos(pitch * rad), sp = Math.sin(pitch * rad);
  const project = (x: number, y: number, z: number): [number, number] => {
    const dx = x - eye[0], dy = y - eye[1], dz = z - eye[2], along = sy * dx + cy * dy, deep = Math.max(1, along * cp + dz * sp);
    return [w / 2 + ((cy * dx - sy * dy) / deep) * f, h / 2 - ((dz * cp - along * sp) / deep) * f];
  };
  return { at: { eye, yaw: yaw * rad, half: Math.atan(w / 2 / f), project, horizon: h / 2 + Math.tan(pitch * rad) * f }, height: groundOf(site, world), wet: (x: number, y: number) => { for (const { head: { x0, y0, cell, w: n, h: m }, what } of [site, world]) { const i = Math.round((x + OX - x0) / cell), j = Math.round((y + OY - y0) / cell); if (i >= 0 && j >= 0 && i < n && j < m) return what[j * n + i]! > 1; } return false; } };
}

/** Where the way down ends, as the app's own camera would say it (camera.rs: what it looks at, the way it looks, how far
 *  down, from how far, through its open lens): the app starts there, so that the points settle onto the ground they are of. */
export const LANDING = { x: 6371950, y: 2128200, z: 1348.4, az: 246, el: 15, range: 2400, fov: 55 };
/** How far along the way down (0 to 1) the app begins to show, and is let go. */
export const HANDOVER = 0.5;
const landed = (): Pose => {
  const L = LANDING, a = (L.az * Math.PI) / 180, e = (L.el * Math.PI) / 180;
  return { eye: [L.x - OX - L.range * Math.sin(a) * Math.cos(e), L.y - OY - L.range * Math.cos(a) * Math.cos(e), L.z - HEAD.lake + L.range * Math.sin(e)], yaw: L.az, pitch: -L.el, fov: L.fov };
};

// ---- the shaders ----

const COMMON = `#version 300 es
precision highp float; precision highp int; precision highp sampler2D;
uniform mat4 VP; uniform vec3 eye; uniform vec2 px; uniform float dpr;
uniform float T, still, veil, dive, up, wide;   // (up: how much of the heights' standing up is left; wide: how much farther to the sides the rows run, on the way down)
uniform vec4 fan;      // the middle of the rows: x, y, heading, half its width
uniform vec4 siteAt, worldAt;   // a grid's south-west corner, its cell, 1 / its size (square cells: x and y differ below)
uniform vec4 inv;      // 1 / (w, h) of the site grid, of the world grid
uniform sampler2D siteZ, siteN, worldZ, worldN;
uniform vec4 pulse[6]; // x, y, when, how hard (below nought: the wrong password)
uniform vec4 beam;     // x, y, how bright, how wide
uniform vec4 sweep;    // when the last line of light set out, how bright, how fast (in e-folds of distance a second), when the first did
const float R0 = 520., R1 = 60000., TILT = .85;
const vec3 VOID = vec3(.0196, .0314, .0392), ICE = vec3(.66, .84, .88), LIDAR = vec3(.373, .878, .827), CINNABAR = vec3(1., .33, .21);
float hash(float n) { uint x = uint(n) * 747796405u + 2891336453u; x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u; return float((x >> 22u) ^ x) / 4294967295.; }
float hash2(vec2 p) { return fract(52.9829189 * fract(dot(p, vec2(.06711056, .00583715)))); }
// a grid read smoothly, not in facets: a cubic from four of the card's own straight-line reads
float cubic(sampler2D s, vec2 uv, vec2 i) {
  vec2 p = uv / i - .5, f = fract(p); p -= f;
  vec2 f2 = f * f, f3 = f2 * f, a = (1. - 3. * f + 3. * f2 - f3) / 6., b = (4. - 6. * f2 + 3. * f3) / 6., d = f3 / 6., c = 1. - a - b - d;
  vec2 g0 = a + b, g1 = c + d, h0 = (p - .5 + b / g0) * i, h1 = (p + 1.5 + d / g1) * i;
  return g0.y * (g0.x * texture(s, h0).r + g1.x * texture(s, vec2(h1.x, h0.y)).r) + g1.y * (g0.x * texture(s, vec2(h0.x, h1.y)).r + g1.x * texture(s, h1).r);
}
vec2 uvS(vec2 p) { return ((p - siteAt.xy) / siteAt.z + .5) * inv.xy; }
vec2 uvW(vec2 p) { return ((p - worldAt.xy) / worldAt.z + .5) * inv.zw; }
float onSite(vec2 p) { vec2 u = uvS(p), e = min(u, 1. - u); return smoothstep(0., .05, min(e.x, e.y)); }
float ground(vec2 p) { float k = onSite(p), z = 0.; if (k < 1.) z = cubic(worldZ, uvW(p), inv.zw); if (k > 0.) z = mix(z, cubic(siteZ, uvS(p), inv.xy), k); return z * up; }
// which way it faces (x, y), whether it was surveyed, whether it is water
vec4 what(vec2 p) { float k = onSite(p); vec4 v = texture(worldN, uvW(p)); if (k > 0.) v = mix(v, texture(siteN, uvS(p)), k); return vec4(v.xy * 2. - 1., v.zw); }
// how long ago the line passed a place: it goes out from under the aircraft, slantwise, as fast as the eye sees it go
float passed(float r, float a) { return (log(r / R0) + TILT * (a / fan.w * .5 + .5)) / sweep.z; }
vec3 air(vec3 d) {   // the light low over the far hills, and the dark above it
  float up = max(d.z, 0.), w = exp((dot(normalize(d.xy), vec2(sin(fan.z + .12), cos(fan.z + .12))) - 1.) * 7.);
  return VOID * .55 + vec3(.052, .118, .138) * exp(-up * 7.) * (.26 + .95 * w) + vec3(.070, .085, .080) * exp(-up * 26.) * w;
}
// the air between: more of it with distance, and it lies low
float haze(float d, float z) { return (1. - exp(-max(d - 2500., 0.) / 24000.)) * mix(.30, 1., exp(-max(z, 0.) / 1500.)); }
`;

const SKY = [COMMON + `out vec2 ndc; void main() { ndc = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 4. - 1.; gl_Position = vec4(ndc, 1., 1.); }`,
COMMON + `in vec2 ndc; uniform mat4 back; out vec4 o;
void main() { vec4 h = back * vec4(ndc, 1., 1.); vec3 d = normalize(h.xyz / h.w - eye); vec3 c = air(d);
  c += (hash2(gl_FragCoord.xy) - .5) / 200.; o = vec4(max(c, 0.) * veil, veil); }`] as const;

const GROUND = [COMMON + `uniform vec2 net; out vec3 p; out vec2 ra;
void main() {
  float row = float(gl_InstanceID + (gl_VertexID & 1)) / net.y, col = float(gl_VertexID >> 1) / net.x;
  float r = 90. * pow(R1 / 90., row), a = (col * 2. - 1.) * fan.w * (1.15 * wide + 1.1 * exp(-r / 1200.));
  vec2 q = fan.xy + r * vec2(sin(fan.z + a), cos(fan.z + a));
  p = vec3(q, ground(q)); ra = vec2(r, a); gl_Position = VP * vec4(p, 1.);
}`,
COMMON + `in vec3 p; in vec2 ra; out vec4 o; uniform float feet;
float lines(float z, float every, float wide) { float f = z / every, d = fwidth(f), n = abs(fract(f - .5) - .5) / max(d, 1e-5); return (1. - smoothstep(wide * .4, wide, n)) * smoothstep(.55, .15, d); }
void main() {
  vec3 v = p - eye; float d = length(v), r = length(p.xy - fan.xy); vec3 dir = v / d; vec4 w = what(p.xy);
  float wet = smoothstep(.45, .6, w.w), far = haze(d, p.z);
  vec3 dark = VOID * .32, sky = air(vec3(dir.xy, 0.));
  float t = passed(max(ra.x, R0 * .4), ra.y), age = T - sweep.w - t, seen = still > .5 ? 1. : smoothstep(0., .5, age);
  // the contours, as faint as frost
  float near = exp(-r / 5200.), z = p.z / feet;
  float c = lines(z, 10., 1.1 * dpr) * .055 * near * w.z + lines(z, 50., 1.25 * dpr) * .10 * exp(-r / 9000.);
  vec3 land = dark + (ICE * .8) * c * (.15 + .85 * seen) * (1. - wet);
  // still water: the sky again, more of it the flatter it is looked along
  float graze = pow(1. - clamp(-dir.z, 0., 1.), 5.);
  vec3 up = vec3(dir.xy, max(-dir.z, .002)), seenIn = air(up); float hid = 0.;
  if (wet > .5) { float s = 900.; for (int i = 0; i < 15; i++) { s *= 1.33; vec3 q = p + up * s; float over = textureLod(worldZ, uvW(q.xy), 0.).r - q.z; if (over > 0.) { hid = smoothstep(0., 60., over); seenIn = mix(seenIn, mix(dark, sky * .86, haze(s + d, q.z)), hid); break; } } }
  vec3 lake = VOID * .22 + vec3(.008, .022, .027) + seenIn * (.30 + .62 * graze);
  vec3 col = mix(land, lake, wet);
  col = mix(col, sky * .86, far * (1. - wet * .55));
  // the edge of the water
  float e = w.w, ed = fwidth(e); col += LIDAR * .07 * seen * smoothstep(1.6 * dpr, 0., abs(e - .5) / max(ed, 1e-4)) * exp(-d / 9000.);
  // the line itself, and what it lights in going by
  for (int k = 0; k < 2; k++) {
    float a = k == 0 ? age : T - sweep.x - t, s = k == 0 ? 1. : sweep.y;
    if (still > .5 || (k == 1 && sweep.x == sweep.w)) continue;
    float g = fwidth(a), core = smoothstep(1.7 * dpr, .2 * dpr, abs(a) / max(g, 1e-5));
    float halo = exp(-abs(a) * (a > 0. ? 9. : 34.));
    col += s * (1. - wet * .45) * (CINNABAR * (core * .95 + halo * .16) + vec3(1., .75, .62) * core * core * .35);
  }
  // under the hand, a pool of light
  if (beam.z > 0.) { float b = length(p.xy - beam.xy) / beam.w; col += LIDAR * beam.z * (.10 * exp(-b * b * 1.6) + .22 * smoothstep(.035, 0., abs(b - 1.))) * (1. - wet * .5); }
  for (int i = 0; i < 6; i++) { float q = T - pulse[i].z; if (q < 0. || q > 2.2) continue;
    float D = length(p.xy - pulse[i].xy), R = 260. + 3600. * q; vec3 h = pulse[i].w < 0. ? CINNABAR : LIDAR;
    col += h * abs(pulse[i].w) * exp(-q * 1.9) * (.20 * exp(-abs(D - R) / (40. + R * .045)) + (pulse[i].w < 0. ? .07 : .025) * smoothstep(R, R * .3, D)) * (1. - wet * .4); }
  col += (hash2(gl_FragCoord.xy) - .5) / 200.;
  o = vec4(max(col, 0.) * veil, veil);
}`] as const;

const POINTS = [COMMON + `uniform vec2 rows; uniform float mirror, lvl, big, streak; uniform mat4 VPwas; out vec4 tint; out float soft;
void main() {
  float id = float(streak > 0. ? gl_VertexID >> 1 : gl_VertexID), row = floor(id / rows.x), nth = id - row * rows.x;
  float j = hash(id), k = hash(id + 7e6), m = hash(id + 13e6);
  // nearer together the farther off, so that on the screen the rows stand about as far apart everywhere
  float t = (row + .5 + (j - .5) * .55) / rows.y, y = pow(max(1. - t / .74, 0.), 1.4), r = t < .74 ? R0 / mix(R0 / 14000., 1., y) : 14000. * pow(R1 / 14000., (t - .74) / .26);
  float a = ((nth + .5 + (k - .5) * .9) / rows.x * 2. - 1.) * fan.w * (1.1 * wide + .8 * exp(-r / 1000.));
  vec2 q = fan.xy + r * vec2(sin(fan.z + a), cos(fan.z + a));
  vec4 w = what(q); float z = ground(q);
  float lift = 0., bright = 1., hot = 0., cool = 0.;
  // it is not there until the line has been over it; then it leaps, and settles
  float tp = passed(r, a), age = T - sweep.w - tp;
  if (still < .5) {
    float leap = m * m * m;
    bright = smoothstep(-.01, .05, age);
    lift += (6. + r * .075 * leap) * exp(-max(age, 0.) * mix(2.2, 5., j)) * smoothstep(-.02, .1, age);
    hot = exp(-max(age, 0.) * 6.5) * bright;
    float again = T - sweep.x - tp;
    if (sweep.x > sweep.w && again > 0.) { float g = sweep.y * exp(-again * 5.); hot = max(hot, g * .9); lift += r * .018 * leap * sweep.y * exp(-again * 3.) * smoothstep(0., .12, again); }
    bright *= 1. + .9 * exp(-max(age, 0.) * 2.);
  }
  for (int i = 0; i < 6; i++) { float p = T - pulse[i].z; if (p < 0. || p > 2.2) continue;
    float D = length(q - pulse[i].xy), R = 260. + 3600. * p, s = abs(pulse[i].w), g = exp(-abs(D - R) / (70. + R * .07)) * exp(-p * 1.5) * s;
    if (pulse[i].w < 0.) { hot = max(hot, min(1.6 * g + .95 * exp(-p * 1.35) * s * smoothstep(R, R * .7, D), 1.)); lift += (sin(p * 74. + j * 6.28) * .010 + (m - .3) * .012 * g) * r * exp(-p * 4.5) * s; }
    else { cool = max(cool, g * 1.3); lift += r * .02 * g * (.25 + m); } }
  if (beam.z > 0.) { float b = length(q - beam.xy) / beam.w, g = beam.z * exp(-b * b * 1.3); cool = max(cool, g * 1.25); lift += beam.w * .07 * g * m; }
  float shimmer = still > .5 ? 1. : .84 + .16 * sin(T * mix(.7, 2.6, m) + j * 40.);
  // unlocked: the ground lets go of them on the way, and they are back on it at the end
  if (dive > 0.) { float g = sin(min(dive / .82, 1.) * 3.14159); g *= g; lift += g * (12. + 240. * m * m); q += g * 120. * (vec2(j, k) - .5); }
  vec3 p = vec3(q, max(z, lvl > -1. ? z : 0.) + lift + 1.5);
  float d = length(p - eye);
  // lit from low on the right, across the slopes
  vec3 n = normalize(vec3(w.xy * 2.6, 1.)); float lam = max(dot(n, normalize(vec3(-.30, .86, .34))), 0.);
  float lum = .46 + 2.7 * lam * lam + .38 * smoothstep(.1, .5, length(w.xy));
  lum *= mix(.66, 1.14, w.z) * exp(-max(d - 1500., 0.) / 30000.) * mix(.45, 1., smoothstep(700., 2400., d)) + .05;
  float dry = 1. - smoothstep(.4, .6, w.w);
  float keep = step(mix(.42, 0., w.z), k) * dry;
  vec4 c = VP * vec4(p, 1.);
  if (mirror > .5) {
    // seen in the water: where the line of sight to it, upside down, goes through the level of that water
    vec3 u = vec3(p.xy, 2. * lvl - p.z); float f = (eye.z - lvl) / max(eye.z - u.z, 1e-3); vec3 s = mix(eye, u, f);
    float in_ = smoothstep(.55, .7, what(s.xy).w) * step(lvl + 1., p.z) * step(length(s.xy) , lvl > 1. ? 1500. : 1e6) * step(lvl > 1. ? 0. : 900., length(s.xy));
    float ds = length(s - eye); s.x += 0.; u.x += sin(T * .9 + s.y * .02 + s.x * .013) * (p.z - lvl) * .025; u.z -= (hash(id + 3e6)) * (p.z - lvl) * .10;
    c = VP * vec4(u, 1.); vec4 cs = VP * vec4(mix(s, eye, .012), 1.); c.z = cs.z / cs.w * c.w;
    lum *= in_ * .75 * exp(-(p.z - lvl) / 2200.); hot *= .5; cool *= .5;
  } else if (streak > 0. && (gl_VertexID & 1) == 1) { c = VPwas * vec4(p, 1.); }
  else { vec4 e = VP * vec4(mix(p, eye, .011), 1.); c.z = e.z / e.w * c.w; }
  gl_Position = c;
  float size = clamp(big * 2300. / d, 1.45, 26.) * mix(.72, 1.28, m) * (1. + .55 * hot + .5 * cool);
  soft = smoothstep(4., 14., size); size *= dpr; gl_PointSize = max(size, 1.);
  // a point as large as the one before the lens is a dim disc of light, not a lamp
  lum *= mix(1., .16, soft) * keep * bright * shimmer;
  vec3 col = mix(mix(LIDAR * .8, ICE, clamp(lum * .85, 0., 1.)), vec3(1.), clamp((lum - 1.1) * .6, 0., .5));
  col = col * lum * (1. - .45 * smoothstep(0., .4, dive)) + LIDAR * cool * keep * bright * (.35 + lum) * 1.1 * mix(1., .3, soft);
  col = mix(col, (CINNABAR * 1.15 + vec3(.0, .10, .06) * m) * (.34 + .75 * min(lum, 1.1)) * keep * bright * mix(1., .3, soft), clamp(hot, 0., 1.));
  col *= smoothstep(60., mix(420., 700., dive), d) * (1. - smoothstep(.74, 1., dive));
  // going down through them, each is the line it draws across the eye
  if (streak > 0.) {
    vec4 now = VP * vec4(p, 1.), was = VPwas * vec4(p, 1.); float far = length((now.xy / now.w - was.xy / was.w) * px) * .5;   // (the longer, the fainter: it is the same light)
    col *= (gl_VertexID & 1) == 1 ? 0. : streak * min(1., 9. / max(far, 1.)) * step(1., was.w); soft = 2.;
  }
  tint = vec4(col, 1.);
  if (keep * bright <= 0. || (streak <= 0. && max(col.r, max(col.g, col.b)) < .004)) gl_Position = vec4(2., 2., 2., 1.);
}`,
COMMON + `in vec4 tint; in float soft; out vec4 o;
void main() { if (soft > 1.5) { o = vec4(tint.rgb, 0.); return; } float d = length(gl_PointCoord * 2. - 1.), f = mix(smoothstep(1.05, .25, d), smoothstep(1., .82, d) * (.65 + .35 * d), soft); o = vec4(tint.rgb * f, 0.); }`] as const;

// the light standing up from the line, as a scanner's beam stands in dust
const CURTAIN = [COMMON + `uniform vec2 net; uniform vec2 line; out vec2 h;
void main() {
  float col = float(gl_VertexID >> 1) / net.x, up = float(gl_VertexID & 1), a = (col * 2. - 1.) * fan.w * 1.7;
  float r = R0 * exp(line.x * sweep.z - TILT * (a / fan.w * .5 + .5));
  vec2 q = fan.xy + r * vec2(sin(fan.z + a), cos(fan.z + a)); h = vec2(up, r > R0 * .6 && r < R1 ? 1. : 0.);
  vec3 p = vec3(q, max(ground(q), 0.) + up * (30. + r * .085)); gl_Position = VP * vec4(p, 1.);
}`,
COMMON + `in vec2 h; uniform vec2 line; out vec4 o; void main() { float u = 1. - h.x; o = vec4(CINNABAR * line.y * h.y * (u * u * .16 + pow(u, 9.) * .22) * veil, 0.); }`] as const;

// ---- the scene ----

export type Look = { width: number; height: number; dpr: number };
export type Marks = {
  /** Seconds since the scene began. */ t: number;
  /** Unlocked at (seconds), if it has been. */ gone?: number | undefined;
  /** Drawn once and left: everything scanned, nothing moving. */ still?: boolean;
  /** Back from the idle lock: the short way in. */ brief?: boolean;
};

export type Scene = {
  size(l: Look): void;
  draw(m: Marks): void;
  /** Where the hand is, in -1..1 across and up, or nothing. */
  hand(x: number, y: number, on: boolean): void;
  /** A key (or, `hard` below nought, a wrong password), from the ground under a place on the screen. */
  strike(t: number, x: number, y: number, hard: number): void;
  /** How much is drawn, of all there is: 0..1. */
  budget(k: number): void;
  readonly software: boolean;
  free(): void;
};

/** How long the way down takes, in seconds. */
export const DIVE = 1.4;

/** The graphics for it, and whether they are the computer's own: a renderer in software works on the same processors the app is starting on. */
export function graphics(canvas: OffscreenCanvas | HTMLCanvasElement): { gl: WebGL2RenderingContext; software: boolean } | null {
  const gl = canvas.getContext("webgl2", { alpha: true, premultipliedAlpha: true, antialias: false, depth: true, stencil: false, powerPreference: "high-performance", preserveDrawingBuffer: false }) as WebGL2RenderingContext | null;
  if (!gl) return null;
  const named = gl.getExtension("WEBGL_debug_renderer_info");
  return { gl, software: /swiftshader|llvmpipe|softpipe|basic render|software/i.test(String(gl.getParameter(named ? named.UNMASKED_RENDERER_WEBGL : gl.RENDERER))) };
}

export function createScene(canvas: OffscreenCanvas | HTMLCanvasElement, body: string, on = graphics(canvas)): Scene | null {
  if (!on) return null;
  const { gl, software } = on;

  // the programs, all asked for before any is waited on
  const make = ([v, f]: readonly [string, string]) => {
    const p = gl.createProgram()!;
    for (const [t, s] of [[gl.VERTEX_SHADER, v], [gl.FRAGMENT_SHADER, f]] as const) { const o = gl.createShader(t)!; gl.shaderSource(o, s); gl.compileShader(o); gl.attachShader(p, o); gl.deleteShader(o); }
    gl.linkProgram(p);
    const at = new Map<string, WebGLUniformLocation | null>();
    return { p, u: (n: string) => { let l = at.get(n); if (l === undefined) at.set(n, l = gl.getUniformLocation(p, n)); return l; } };
  };
  const [sky, land, points, curtain] = [make(SKY), make(GROUND), make(POINTS), make(CURTAIN)];
  for (const { p } of [sky, land, points, curtain]) if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
    const why = gl.getAttachedShaders(p)!.map(s => gl.getShaderInfoLog(s)).join("\n") + gl.getProgramInfoLog(p);
    if (!gl.isContextLost()) console.warn("login scene", why);
    return null;
  }
  gl.bindVertexArray(gl.createVertexArray());

  // the relief, as two pictures a grid: how high, and what it is
  const { site, world } = relief(body);
  const upload = (f: Field, unit: number) => {
    const { w, h, cell } = f.head, face = new Uint8Array(w * h * 4), z = new Float32Array(w * h);
    for (let j = 0, o = 0; j < h; j++) for (let i = 0; i < w; i++, o++) {
      const e = i < w - 1 ? o + 1 : o, W = i ? o - 1 : o, n = j < h - 1 ? o + w : o, s = j ? o - w : o;
      z[o] = f.z[o]! * RELIEF;
      face[o * 4] = clamp(0.5 - (f.z[e]! - f.z[W]!) / (4 * cell)) * 255;
      face[o * 4 + 1] = clamp(0.5 - (f.z[n]! - f.z[s]!) / (4 * cell)) * 255;
      face[o * 4 + 2] = f.what[o]! & 1 ? 255 : 0;
      face[o * 4 + 3] = f.what[o]! >> 1 ? 255 : 0;
    }
    const tex = (k: number, set: () => void) => {
      gl.activeTexture(gl.TEXTURE0 + k); gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
      for (const [p, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]] as const) gl.texParameteri(gl.TEXTURE_2D, p, v);
      set();
    };
    tex(unit, () => gl.texImage2D(gl.TEXTURE_2D, 0, gl.R16F, w, h, 0, gl.RED, gl.FLOAT, z));
    tex(unit + 1, () => gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, face));
  };
  upload(site, 0);
  upload(world, 2);
  const height = groundOf(site, world);

  let W = 1, H = 1, dpr = 1, share = 1;
  const pulses = new Float32Array(24);
  for (let i = 0; i < 6; i++) pulses[i * 4 + 2] = -99;
  let next = 0;
  const hand = { x: 0, y: 0, on: false, px: 0, py: 0, glow: 0, gx: 0, gy: 0, was: 0 };
  const vp = new Float32Array(16), vpWas = new Float32Array(16), back = new Float32Array(16);
  let pose: Pose = { eye: [0, 0, 0], yaw: 0, pitch: 0, fov: 40 };

  const place = (m: Marks): { dive: number; veil: number; up: number } => {
    const b = standing(W, H), t = m.t, rad = Math.PI / 180;
    let [x, y, z] = b.eye, yaw = b.yaw, pitch = b.pitch, fov = b.fov;
    if (!m.still) {
      // coming in, and then never quite at rest
      const c = 1 - Math.pow(1 - clamp(t / (m.brief ? 1.6 : 4.2)), 3), far = (1 - c) * (m.brief ? 260 : 620);
      x += far * 0.86; y += far * 0.5; z += (1 - c) * (m.brief ? 60 : 190);
      x += 150 * Math.sin(t * 0.052); y += -210 * Math.sin(t * 0.041); z += 40 * Math.sin(t * 0.067);
      yaw += 1.5 * Math.sin(t * 0.041) + hand.px * 1.5; pitch += hand.py * 0.7;
      x += hand.px * -60; y += hand.px * 105; z += hand.py * 55;
    }
    let dive = 0, veil = 1, up = 1;
    if (m.gone !== undefined) {
      const g = clamp((t - m.gone) / DIVE), q = clamp(g / 0.82), run = q * q * q * (q * (q * 6 - 15) + 10), low = Math.sin(Math.PI * run), L = landed();
      dive = g;
      veil = 1 - smooth(HANDOVER, 0.86, g);
      up = mix(1, 1 / RELIEF, run);
      // down until the ground goes by under it, and up to where the app is waiting
      x = mix(x, L.eye[0], run); y = mix(y, L.eye[1], run);
      z = Math.max(mix(z, L.eye[2], run) - 340 * low * low, height(x, y) * up + 80);
      yaw = mix(yaw, L.yaw, run); pitch = mix(pitch, L.pitch, run) - 9 * low; fov = mix(fov, L.fov, run) + 14 * low;
    }
    // a wrong password shakes the ground it is all standing on
    for (let i = 0; i < 6; i++) { const q = t - pulses[i * 4 + 2]!; if (pulses[i * 4 + 3]! < 0 && q > 0 && q < 0.9) { const s = Math.exp(-q * 6) * -pulses[i * 4 + 3]!; yaw += Math.sin(q * 58) * 0.42 * s; pitch += Math.sin(q * 71 + 1) * 0.3 * s; } }
    pose = { eye: [x, y, z], yaw: yaw * rad, pitch: pitch * rad, fov: fov * rad };
    // the matrices, by hand: x east, y north, z up
    const f = 1 / Math.tan(pose.fov / 2), asp = W / H, n = 40, F = 110000, cy = Math.cos(pose.yaw), sy = Math.sin(pose.yaw), cp = Math.cos(pose.pitch), sp = Math.sin(pose.pitch);
    const R: V3 = [cy, -sy, 0], D: V3 = [sy * cp, cy * cp, sp], U: V3 = [-sy * sp, -cy * sp, cp];
    const dot = (a: V3) => a[0] * x + a[1] * y + a[2] * z, k = (F + n) / (F - n), l = (2 * F * n) / (F - n);
    const v = [R, U, D].map(a => -dot(a)) as V3;
    for (let i = 0; i < 3; i++) { vp[i * 4] = (R[i]! * f) / asp; vp[i * 4 + 1] = U[i]! * f; vp[i * 4 + 2] = D[i]! * k; vp[i * 4 + 3] = D[i]!; }
    vp[12] = (v[0] * f) / asp; vp[13] = v[1] * f; vp[14] = v[2] * k - l; vp[15] = v[2];
    // and back: a place on the far plane, for the sky (only its direction is used)
    const s = (Math.tan(pose.fov / 2));
    for (let i = 0; i < 3; i++) { back[i] = R[i]! * s * asp; back[4 + i] = U[i]! * s; back[8 + i] = 0; back[12 + i] = D[i]! + pose.eye[i]!; }
    back[3] = back[7] = back[11] = 0; back[15] = 1;
    return { dive, veil, up };
  };

  /** The ground under a place on the screen: walked out along the line of sight until it is under it. */
  const under = (nx: number, ny: number): [number, number, number] | null => {
    const { eye, yaw, pitch, fov } = pose, s = Math.tan(fov / 2), a = nx * s * (W / H), b = ny * s;
    const cy = Math.cos(yaw), sy = Math.sin(yaw), cp = Math.cos(pitch), sp = Math.sin(pitch);
    const d: V3 = [sy * cp + cy * a - sy * sp * b, cy * cp - sy * a - cy * sp * b, sp + cp * b], n = Math.hypot(...d);
    let was = 0;
    for (let r = 200; r < 40000; r *= 1.035) {
      const x = eye[0] + (d[0] / n) * r, y = eye[1] + (d[1] / n) * r, z = eye[2] + (d[2] / n) * r;
      if (z < height(x, y)) {
        let lo = was, hi = r;
        for (let i = 0; i < 8; i++) { const q = (lo + hi) / 2; if (eye[2] + (d[2] / n) * q < height(eye[0] + (d[0] / n) * q, eye[1] + (d[1] / n) * q)) hi = q; else lo = q; }
        return [eye[0] + (d[0] / n) * hi, eye[1] + (d[1] / n) * hi, hi];
      }
      was = r;
    }
    return null;
  };

  const FIRST = 0.12;
  const EVERY = 7.5;

  return {
    software,
    size(l) { W = Math.max(1, l.width); H = Math.max(1, l.height); dpr = l.dpr; canvas.width = W; canvas.height = H; },
    budget(k) { share = clamp(k, 0.08, 1); },
    hand(x, y, on) { hand.x = x; hand.y = y; hand.on = on; },
    strike(t, x, y, hard) {
      const g = under(x, y) ?? [0, 0, 0];
      pulses.set([g[0], g[1], t, hard], next * 4);
      next = (next + 1) % 6;
    },
    draw(m) {
      const t = m.t, dt = clamp(t - hand.was, 0, 0.1), slow = 1 - Math.exp(-dt * 3.2);
      hand.was = t;
      hand.px += (hand.x - hand.px) * slow; hand.py += (hand.y - hand.py) * slow;
      const was = m.gone !== undefined && t > m.gone;
      if (was) { place({ ...m, t: Math.max(m.gone!, t - 0.05) }); vpWas.set(vp); }
      const { dive, veil, up } = place(m);
      const hit = hand.on && !m.still && dive === 0 ? under(hand.x, hand.y) : null, quick = 1 - Math.exp(-dt * 11);
      if (hit) { if (hand.glow < 0.02) { hand.gx = hit[0]; hand.gy = hit[1]; } hand.gx += (hit[0] - hand.gx) * quick; hand.gy += (hit[1] - hand.gy) * quick; }
      hand.glow += ((hit ? 1 : 0) - hand.glow) * (1 - Math.exp(-dt * 6));
      const wide = 90 + 0.055 * Math.hypot(hand.gx - pose.eye[0], hand.gy - pose.eye[1]);

      // the first line, and those that go out after it for as long as anyone is here
      const speed = m.brief ? 4.6 : 2.15, wait = m.brief ? 4 : EVERY, first = FIRST;
      const nth = Math.floor((t - first) / wait), last = nth > 0 ? first + nth * wait : first;
      const b = standing(W, H), heading = (b.yaw * Math.PI) / 180, half = Math.atan(Math.tan((b.fov * Math.PI) / 360) * (W / H)) + 0.07;

      gl.viewport(0, 0, W, H);
      gl.clearColor(0, 0, 0, 0);
      gl.depthMask(true);   // (or the depth is not cleared)
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      const use = ({ p, u }: ReturnType<typeof make>) => {
        gl.useProgram(p);
        gl.uniformMatrix4fv(u("VP"), false, vp);
        gl.uniform3fv(u("eye"), pose.eye);
        gl.uniform2f(u("px"), W, H);
        const f = (n: string, ...v: number[]) => { const l = u(n); if (l) (v.length === 1 ? gl.uniform1f(l, v[0]!) : gl.uniform4fv(l, v)); };
        f("dpr", dpr); f("T", t); f("still", m.still ? 1 : 0); f("veil", veil); f("dive", dive); f("up", up); f("wide", 1 + (H > W ? 0.9 : 0.75) * smooth(0, 0.55, dive));
        f("fan", b.eye[0], b.eye[1], heading, half);
        f("siteAt", site.head.x0 - OX, site.head.y0 - OY, site.head.cell, 0);
        f("worldAt", world.head.x0 - OX, world.head.y0 - OY, world.head.cell, 0);
        f("inv", 1 / site.head.w, 1 / site.head.h, 1 / world.head.w, 1 / world.head.h);
        f("beam", hand.gx, hand.gy, hand.glow * (hand.glow > 0.02 ? 1 : 0), wide);
        f("sweep", last, 0.62, speed, first);
        gl.uniform4fv(u("pulse"), pulses);
        for (const [n, k] of [["siteZ", 0], ["siteN", 1], ["worldZ", 2], ["worldN", 3]] as const) { const l = u(n); if (l) gl.uniform1i(l, k); }
        return u;
      };

      gl.disable(gl.BLEND);
      gl.disable(gl.DEPTH_TEST);
      let u = use(sky);
      gl.uniformMatrix4fv(u("back"), false, back);
      gl.drawArrays(gl.TRIANGLES, 0, 3);

      gl.enable(gl.DEPTH_TEST);
      gl.depthFunc(gl.LEQUAL);
      gl.depthMask(true);
      const coarse = share < 0.5, net: [number, number] = coarse ? [200, 170] : [420, 330];
      u = use(land);
      gl.uniform2f(u("net"), ...net);
      gl.uniform1f(u("feet"), RELIEF);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 2 * (net[0] + 1), net[1]);

      gl.enable(gl.BLEND);
      gl.blendFunc(gl.ONE, gl.ONE);
      gl.depthMask(false);
      if (!m.still) {
        u = use(curtain);
        gl.uniform2f(u("net"), 240, 1);
        for (const [when, how] of last > first ? [[last, 0.5]] as const : [[first, 1]] as const) { gl.uniform2f(u("line"), t - when, how); gl.drawArrays(gl.TRIANGLE_STRIP, 0, 2 * 241); }
      }
      // as many along a row as the window is wide, and rows for its height
      const k = Math.sqrt(share), along = Math.round(clamp((W / dpr) * 0.86, 600, 1500) * k), rows = Math.round(clamp((H / dpr) * 0.36, 210, 420) * k);
      u = use(points);
      gl.uniform2f(u("rows"), along, rows);
      gl.uniform1f(u("big"), clamp(1 / Math.pow(share, 0.3), 1, 1.8) * (H > W ? 1.25 : 1));
      gl.uniform1f(u("mirror"), 0);
      gl.uniform1f(u("streak"), 0);
      gl.uniform1f(u("lvl"), 0);
      gl.drawArrays(gl.POINTS, 0, along * rows);
      if (was) {
        gl.uniformMatrix4fv(u("VPwas"), false, vpWas);
        gl.uniform1f(u("streak"), 0.9 * smooth(0.05, 0.4, dive));
        gl.drawArrays(gl.LINES, 0, 2 * along * rows);
        gl.uniform1f(u("streak"), 0);
      }
      // in the water, only the rows that stand beyond it: a number is a place, so they are a run of numbers
      const upTo = (r: number) => Math.round(rows * 0.74 * (1 - Math.pow(clamp((R0 / r - R0 / 14000) / (1 - R0 / 14000)), 1 / 1.4))) * along;
      gl.uniform1f(u("mirror"), 1);
      gl.drawArrays(gl.POINTS, upTo(3600), along * rows - upTo(3600));
      gl.uniform1f(u("lvl"), HERMAN * RELIEF * up);
      gl.drawArrays(gl.POINTS, upTo(1700), upTo(6500) - upTo(1700));
    },
    free() { gl.getExtension("WEBGL_lose_context")?.loseContext(); },
  };
}
