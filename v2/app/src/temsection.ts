// The TEM model behind a fence's section.
//
// A fence's drawing can carry the resistivity model behind its columns: the
// model read straight down the fence's own ground profile, elevation down the
// page, transparent above the ground, below the deepest layer and where the
// model does not reach. The current app paints it this way (js/geophys.js
// `sectionImage`, which the handover file describes under "The fence (phase
// 5)"), and what is here is a port of that arithmetic, held to it by
// test/temsection.test.mjs: the gridded model read anywhere (`gridValue`, plan
// bilinear inside a layer and the blend between layer mid-depths), the colour
// of a value on the slice's own scale, and the picture as pixels.
//
// The model is the worker's `temgrid` answer — the whole gridded model, the
// same grid the slice on the view is read off — decoded once and kept. What is
// tested is pure: numbers in, numbers out. Only `pixelsUrl` (the pixels as a
// PNG through a canvas) and `backdropOf` (which calls it) need a page.

import type { Backdrop, BackdropScale, Sample } from "./fence.ts";

/** The `temgrid` answer as the worker sends it. */
export type GridAnswer = { nx: number; ny: number; x0: number; y0: number; dx: number; nl: number; top_ft: number[]; bot_ft: number[]; method: string; surf: string; mask: string; log: string };

/**
 * The gridded model. Node (i, j) is at (x0 + i·dx, y0 + j·dx) and is entry
 * `j·nx + i` of a layer: the SOUTH row first, as the kernel grids it (the
 * worker reverses the rows only for what it hands the engine). `log` is
 * layer-major, `log[l·nx·ny + id]`, log10 of ohm-m, NaN outside the model's
 * reach.
 */
export type Model = { nx: number; ny: number; x0: number; y0: number; dx: number; nl: number; top_ft: number[]; bot_ft: number[]; method: string; surf: Float32Array; mask: Uint8Array; log: Float32Array };

const bytesOf = (b64: string): Uint8Array => Uint8Array.from(atob(b64), c => c.charCodeAt(0));

/** The answer decoded: the three arrays out of their base64 (little-endian, as the worker writes them). */
export function decodeGrid(g: GridAnswer): Model {
  const f32 = (b64: string) => { const b = bytesOf(b64); return new Float32Array(b.buffer, b.byteOffset, b.byteLength >> 2); };
  return { nx: g.nx, ny: g.ny, x0: g.x0, y0: g.y0, dx: g.dx, nl: g.nl, top_ft: g.top_ft, bot_ft: g.bot_ft, method: g.method, surf: f32(g.surf), mask: bytesOf(g.mask), log: f32(g.log) };
}

// ---- the model anywhere ------------------------------------------------------

/** js/geophys.js `bilin`: bilinear inside a layer, over the corners that have
 *  a value; none at all when the node nearest the point has none (the
 *  blanking edge stays where it is rather than being smeared outward). */
export function bilin(f: ArrayLike<number>, nx: number, ny: number, gx: number, gy: number): number {
  const ix = Math.max(0, Math.min(nx - 2, Math.floor(gx))), iy = Math.max(0, Math.min(ny - 2, Math.floor(gy)));
  const fx = gx - ix, fy = gy - iy;
  const near = f[Math.round(gy) * nx + Math.round(gx)]!;
  if (!isFinite(near)) return NaN;
  const v = [f[iy * nx + ix]!, f[iy * nx + ix + 1]!, f[(iy + 1) * nx + ix]!, f[(iy + 1) * nx + ix + 1]!];
  const w = [(1 - fx) * (1 - fy), fx * (1 - fy), (1 - fx) * fy, fx * fy];
  let s = 0, sw = 0;
  for (let k = 0; k < 4; k++) if (isFinite(v[k]!)) { s += v[k]! * w[k]!; sw += w[k]!; }
  return sw > 0 ? s / sw : NaN;
}

/** js/geophys.js `layerAt`: the layer a depth is in (the first whose bottom is below it). */
export function layerAt(m: Model, d: number): number {
  const B = m.bot_ft;
  let l = 0;
  while (l < B.length - 1 && d >= B[l]!) l++;
  return l;
}
const midFt = (m: Model, l: number): number => (m.top_ft[l]! + m.bot_ft[l]!) / 2;

/** js/geophys.js `blendOf`: the two layers a depth is read from and how far
 *  from the first to the second — its own layer alone with the blend off,
 *  else between the middles of the two layers it lies between. */
export function blendOf(m: Model, depth: number, blend: boolean): [number, number, number] {
  const nl = m.nl;
  if (!blend) { const l = layerAt(m, depth); return [l, l, 0]; }
  if (depth <= midFt(m, 0)) return [0, 0, 0];
  if (depth >= midFt(m, nl - 1)) return [nl - 1, nl - 1, 0];
  let l = 0;
  while (l < nl - 2 && depth >= midFt(m, l + 1)) l++;
  return [l, l + 1, (depth - midFt(m, l)) / (midFt(m, l + 1) - midFt(m, l))];
}

/** One subarray a layer, made once per model (js/geophys.js `layerViews`). */
const views = new WeakMap<Model, Float32Array[]>();
function layerViews(m: Model): Float32Array[] {
  let V = views.get(m);
  if (!V) {
    const N = m.nx * m.ny;
    V = [];
    for (let l = 0; l < m.nl; l++) V.push(m.log.subarray(l * N, (l + 1) * N));
    views.set(m, V);
  }
  return V;
}

/** js/geophys.js `gridValue`: log10 ohm-m at grid coordinates (gx, gy) and a
 *  depth below ground; NaN off the grid or where the model has nothing. */
export function gridValue(m: Model, gx: number, gy: number, depth: number, blend: boolean): number {
  if (gx < 0 || gy < 0 || gx > m.nx - 1 || gy > m.ny - 1) return NaN;
  const V = layerViews(m), [l0, l1, f] = blendOf(m, depth, blend);
  const a = bilin(V[l0]!, m.nx, m.ny, gx, gy);
  if (l1 === l0 || !(f > 0)) return a;
  const b = bilin(V[l1]!, m.nx, m.ny, gx, gy);
  return a * (1 - f) + b * f;
}

// ---- colour --------------------------------------------------------------------

/** The current app's "Hydrogeophysics" colour map (js/geophys.js `CMAPS.hydro`),
 *  which is also the slice's: the worker's `HYDRO`, least resistive first. */
export const HYDRO = ["#1b2a8f", "#1f5fc9", "#27a0e3", "#3ec8b4", "#7fd857", "#d9e23a", "#f6b42c", "#ec6a1f", "#c8232a", "#9e1068", "#6f2a8c"] as const;

let LUT: Uint8Array | null = null;
/** js/geophys.js `lut`, for the hydrogeophysics map the right way round: 256
 *  colours evenly along the stops. */
function lut(): Uint8Array {
  if (LUT) return LUT;
  const st = HYDRO.map(h => [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16)] as const);
  const L = new Uint8Array(256 * 3);
  for (let i = 0; i < 256; i++) {
    const p = i / 255 * (st.length - 1), a = Math.min(Math.floor(p), st.length - 2), f = p - a;
    for (let c = 0; c < 3; c++) L[i * 3 + c] = Math.round(st[a]![c]! * (1 - f) + st[a + 1]![c]! * f);
  }
  return (LUT = L);
}
/** js/geophys.js `tRaw` for resistivity (a log scale): where a value sits between the range's two ends. */
function tRaw(v: number, range: readonly [number, number]): number {
  const [lo, hi] = range;
  if (!isFinite(v)) return NaN;
  if (v <= 0 || lo <= 0 || hi <= 0) return NaN;
  return (Math.log10(v) - Math.log10(lo)) / (Math.log10(hi) - Math.log10(lo));
}
/** js/geophys.js `tCol` with no classes: the colour's place in the table. */
const tCol = (t: number): number => Math.round(Math.max(0, Math.min(1, t)) * 255) * 3;

/** The colour of a resistivity (ohm-m) on the slice's scale — js/geophys.js
 *  `colorOf` with its defaults: hydrogeophysics, not reversed, no classes. */
export function colourOf(v: number, range: readonly [number, number]): [number, number, number] | null {
  const t = tRaw(v, range);
  if (!isFinite(t)) return null;
  const L = lut(), c = tCol(t);
  return [L[c]!, L[c + 1]!, L[c + 2]!];
}

// ---- the picture -------------------------------------------------------------------

/** How a section is read: blended as the slice is, on the slice's range (ohm-m, low and high). */
export type SectionOpts = { blend: boolean; range: readonly [number, number] };

/** The size the current app paints a section at: a column a ground sample, 480 at most, and 220 rows. */
export const sectionSize = (ground: Sample[]): { w: number; h: number } => ({ w: Math.min(480, ground.length), h: 220 });

/**
 * js/geophys.js `sectionImage`, as pixels: `w` columns across the stations
 * (each the ground sample nearest its share of the profile), `h` rows down
 * the elevations from `zTop` to `zBot`; each pixel the model at its depth
 * below that sample's ground, coloured on the slice's scale, opaque. Above
 * the ground, below the deepest layer and where the model does not reach it
 * is transparent (all four bytes 0). `covered` is the share of columns the
 * model reaches 5 ft down. Null for a profile of fewer than two samples or a
 * window upside down; no pixels at all where no column is reached (the
 * drawing then says the fence is outside the survey).
 *
 * The current app paints with its contour edges off and no fading here, so
 * neither is ported.
 */
export function sectionPixels(m: Model, ground: Sample[], zTop: number, zBot: number, w: number, h: number, o: SectionOpts): { rgba: Uint8ClampedArray | null; covered: number; w: number; h: number } | null {
  if (!ground || ground.length < 2 || !(zTop > zBot) || !(w >= 2) || !(h >= 1)) return null;
  const DM = m.bot_ft[m.nl - 1]!, cols = w, rows = h;
  const gxOf = (x: number) => (x - m.x0) / m.dx, gyOf = (y: number) => (y - m.y0) / m.dx;
  const samp: (Sample | undefined)[] = [];
  for (let c = 0; c < cols; c++) samp.push(ground[Math.round(c / (cols - 1) * (ground.length - 1))]);
  let hit = 0;
  for (const q of samp) if (q && isFinite(q.z) && isFinite(gridValue(m, gxOf(q.x), gyOf(q.y), 5, o.blend))) hit++;
  if (!hit) return { rgba: null, covered: 0, w: cols, h: rows };
  // js/geophys.js `paintCanvas` with contours off and no alpha: a colour per pixel, or nothing
  const px = new Uint8ClampedArray(cols * rows * 4), L = lut();
  for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) {
    const q = samp[c];
    let v = NaN;
    if (q && isFinite(q.z)) {
      const z = zTop - (r + 0.5) / rows * (zTop - zBot), d = q.z - z;
      if (!(d < 0 || d > DM)) v = Math.pow(10, gridValue(m, gxOf(q.x), gyOf(q.y), d, o.blend));
    }
    const t = tRaw(v, o.range);
    if (!isFinite(t)) continue;
    const k = tCol(t), i = (r * cols + c) * 4;
    px[i] = L[k]!; px[i + 1] = L[k + 1]!; px[i + 2] = L[k + 2]!; px[i + 3] = 255;
  }
  return { rgba: px, covered: hit / cols, w: cols, h: rows };
}

/** js/geophys.js `fmtV`: a value as the legend says it. */
export const fmtV = (v: number): string => (!isFinite(v) ? "—" : Math.abs(v) >= 100 ? v.toFixed(0) : Math.abs(v) >= 10 ? v.toFixed(1) : Math.abs(v) >= 1 ? v.toFixed(2) : v.toPrecision(2));

/** What the drawing's rule line says of the picture behind it (the current app's label). */
export const sectionLabel = (range: readonly [number, number]): string => `resistivity ${fmtV(range[0])}–${fmtV(range[1])} Ω·m`;

/** The picture's colours as a scale the drawing can set under it: the map's own stops, the range's two ends and — the
 *  scale being even in the logarithm — the value at its middle, their geometric mean. */
export const sectionScale = (range: readonly [number, number]): BackdropScale =>
  ({ stops: HYDRO, ends: [fmtV(range[0]), fmtV(range[1])], mid: fmtV(Math.sqrt(range[0] * range[1])), what: "resistivity", unit: "Ω·m" });

// ---- on a page -------------------------------------------------------------------------

/** Pixels as a PNG data URL, through a canvas. */
export function pixelsUrl(rgba: Uint8ClampedArray, w: number, h: number): string {
  const cv = document.createElement("canvas");
  cv.width = w;
  cv.height = h;
  const g = cv.getContext("2d")!;
  const im = g.createImageData(w, h);
  im.data.set(rgba);
  g.putImageData(im, 0, 0);
  return cv.toDataURL("image/png");
}

/** The backdrop the fence's drawing asks for, over one model read one way. `seen` hears how much of each picture the model reached. */
export function backdropOf(m: Model, o: SectionOpts, seen?: (covered: number) => void): Backdrop {
  return (ground, zTop, zBot) => {
    const { w, h } = sectionSize(ground);
    const p = sectionPixels(m, ground, zTop, zBot, w, h, o);
    seen?.(p ? p.covered : 0);
    if (!p) return null;
    return { url: p.rgba ? pixelsUrl(p.rgba, p.w, p.h) : "", covered: p.covered, label: sectionLabel(o.range), scale: sectionScale(o.range) };
  };
}
