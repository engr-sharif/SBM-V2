// The fence diagram: a section through the subsurface along a line, with each
// boring drawn as a column at its own station and its own elevation, the
// class bands correlated between neighbouring holes, and the three horizons
// every log states (the native contact, the top of bedrock, the water level)
// joined hole to hole.
//
// A port of the current app's own fence, and its output is the reference:
// the same projection, the same ground samples, the same drawing, CSV and DXF.
// It is PURE — the holes, the ground and the options in, plain data and
// strings out, nothing read from a page or a global.
//
// Three rules it keeps from the original:
//   * a hole's OFFSET is its distance to the alignment itself, not to a
//     segment's infinite line (a hole past the end has its foot clamped to the
//     endpoint, and the distance to the extension would let it into a swath
//     it is not in); the sign is the cross product, positive to the RIGHT
//     looking up-station;
//   * the shared datum of the drawing is set by zTop and nothing else — every
//     column starts at the same y and each hole's ground falls where it is;
//   * the class bands come from the LOGGED CONTACTS and nothing else, and the
//     correlation is straight lines between neighbours: nothing interpolates a
//     contact no hole states.

import { column, famOf, classColor, classWord, fmt, textBox, type Hole, type Stratum } from "./borelog.ts";

// ---- formatting, as the current app formats ------------------------------------

const fmt0 = (v: number | null | undefined): string =>
  v == null || isNaN(v) ? "—" : Math.round(v).toLocaleString("en-US");
const clamp = (v: number, a: number, b: number): number => v < a ? a : v > b ? b : v;
const ESC: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const esc = (s: string): string => String(s).replace(/[&<>"']/g, c => ESC[c] ?? c);
const dist2d = (a: XY, b: XY): number => Math.hypot(a[0] - b[0], a[1] - b[1]);
function lineLength(p: XY[]): number {
  let s = 0;
  for (let i = 1; i < p.length; i++) s += dist2d(p[i - 1]!, p[i]!);
  return s;
}

/** CAD stationing: 1350 ft is "13+50". Rounded to the foot FIRST, then split,
 *  or 1399.6 prints "13+100". */
export function staLabel(s: number): string {
  const sign = s < 0 ? "-" : "";
  const f = Math.round(Math.abs(s));
  const hun = Math.floor(f / 100), rem = f - hun * 100;
  return `${sign}${hun}+${String(rem).padStart(2, "0")}`;
}
// a hole ON the alignment has no side: anything that rounds to 0 ft is "0 ft"
const sideOf = (off: number): string => Math.abs(off) < 0.5 ? "" : (off < 0 ? "L" : "R");

// ---- types ---------------------------------------------------------------------

export type XY = [number, number];
/** The lidar ground at a point, ft NAVD88; null or NaN where there is none. */
export type Ground = (x: number, y: number) => number | null;

/** What a fence is made from. The swath is a HALF width ("150 ft either side
 *  of the line"); `through` names the holes instead, and then there is none. */
export type FenceSpec = {
  pts: XY[];
  swath_ft?: number;
  ve?: number;
  ground_step_ft?: number;
  through?: string[];
  /** draw the TEM model behind the section (through `backdrop`) */
  tem?: boolean;
};
export type FenceProps = {
  swath_ft: number; ve: number; ground_step_ft: number;
  through?: string[]; tem?: boolean;
  // derived, and what a saved fence carries
  length_ft: number; n_holes: number;
  holes: { id: string; sta: number; off: number }[];
  datum_top_ft: number; datum_bot_ft: number;
};
export type Projected = {
  id: string; sta: number; off: number; x: number; y: number;
  /** the foot of the perpendicular, on the alignment */
  px: number; py: number; elev: number; depth: number;
};
export type Sample = { sta: number; x: number; y: number; z: number };
export type Fence = {
  props: FenceProps;
  total: number; holes: Projected[]; ground: Sample[];
  zTop: number; zBot: number; gLo: number; gHi: number;
  /** the holes, by normalised id */
  by: HoleIndex;
};

export const DEFAULTS = { swath_ft: 150, ve: 2, ground_step_ft: 2 } as const;
export const VE_CHOICES = [1, 2, 5] as const;

// ---- the holes, by id ------------------------------------------------------------

/** "9", "sb9", "SB-9" and "sb-6a" all name a hole. */
export function normId(v: unknown): string {
  let s = String(v == null ? "" : v).trim().toUpperCase().replace(/\s+/g, "");
  if (/^\d+[A-Z]?$/.test(s)) s = "SB-" + s;
  return s.replace(/^SB[-_]?/, "SB-");
}
export type HoleIndex = { holes: Hole[]; byId(id: string): Hole | null };
export function indexHoles(holes: Hole[]): HoleIndex {
  const by = new Map(holes.map(h => [h.id, h]));
  return { holes, byId: id => by.get(normId(id)) ?? null };
}
const asIndex = (h: Hole[] | HoleIndex): HoleIndex => Array.isArray(h) ? indexHoles(h) : h;

// ---- geometry: the projection and the ground -------------------------------------

export type Projection = { d: number; sta: number; off: number; x: number; y: number; seg: number; ux: number; uy: number };

/** Station along the alignment and offset from it (positive RIGHT looking up-station). */
export function projectPoint(pts: XY[], x: number, y: number): Projection | null {
  let best: Projection | null = null, sta0 = 0;
  for (let i = 0; i + 1 < pts.length; i++) {
    const a = pts[i]!, b = pts[i + 1]!;
    const dx = b[0] - a[0], dy = b[1] - a[1];
    const len = Math.hypot(dx, dy);
    if (len < 1e-9) continue;
    const ux = dx / len, uy = dy / len;
    const t = clamp((x - a[0]) * ux + (y - a[1]) * uy, 0, len);
    const px = a[0] + ux * t, py = a[1] + uy * t;
    const d = Math.hypot(x - px, y - py);
    // the magnitude is the distance to the nearest point ON the alignment; at
    // an end that is longer than the distance to the segment's extension
    const cross = (x - a[0]) * (-uy) + (y - a[1]) * ux;
    if (!best || d < best.d - 1e-9)
      best = { d, sta: sta0 + t, off: (cross > 0 ? -1 : 1) * d, x: px, y: py, seg: i, ux, uy };
    sta0 += len;
  }
  return best;
}

/** Every logged hole inside the swath, in station order — or, with `through`,
 *  exactly the named holes (an id that names no hole is dropped). */
export function projectHoles(holes: Hole[] | HoleIndex, pts: XY[], halfFt?: number, through?: string[]): Projected[] {
  const H = asIndex(holes);
  if (!H.holes.length || !pts || pts.length < 2) return [];
  const half = through ? Infinity : Math.max(1, halfFt || DEFAULTS.swath_ft);
  const list = through
    ? through.map(v => H.byId(v)).filter((h): h is Hole => !!h)
    : H.holes;
  const out: Projected[] = [];
  for (const h of list) {
    if (h.x == null || h.y == null) continue;
    const pr = projectPoint(pts, h.x, h.y);
    if (!pr || Math.abs(pr.off) > half) continue;
    out.push({ id: h.id, sta: pr.sta, off: pr.off, x: h.x, y: h.y,
               px: pr.x, py: pr.y, elev: h.elev, depth: h.depth });
  }
  out.sort((a, b) => a.sta - b.sta);
  return out;
}

/** The ground along the alignment: every `step` ft, and every vertex is a sample. */
export function groundProfile(pts: XY[], ground: Ground, step?: number): Sample[] {
  const st = Math.max(0.5, step || DEFAULTS.ground_step_ft);
  const out: Sample[] = [];
  let sta = 0;
  const push = (s: number, x: number, y: number): void => {
    let z = NaN;
    try { const g = ground(x, y); z = g == null ? NaN : g; } catch { z = NaN; }
    out.push({ sta: s, x, y, z: isFinite(z) ? z : NaN });
  };
  for (let i = 0; i + 1 < pts.length; i++) {
    const a = pts[i]!, b = pts[i + 1]!;
    const len = dist2d(a, b);
    if (len < 1e-9) continue;
    const n = Math.max(1, Math.round(len / st));
    for (let k = 0; k < n; k++) {
      const t = k / n;
      push(sta + t * len, a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
    }
    sta += len;
  }
  const last = pts[pts.length - 1]!;
  push(sta, last[0], last[1]);
  return out;
}

// ---- the horizons ------------------------------------------------------------------

export type Horizon = { key: "native" | "rock" | "water"; label: string; tone: string; dash: string | null; w: number; ft(h: Hole): number | null };
export const HZ: readonly Horizon[] = [
  { key: "native", label: "native contact", tone: "contact", dash: null, w: 2,
    ft: h => (h.contacts || {}).native_contact ?? null },
  { key: "rock", label: "top of bedrock", tone: "bedrock", dash: "6 3", w: 1.5,
    ft: h => (h.contacts || {}).bedrock_top ?? null },
  { key: "water", label: "water level", tone: "water", dash: "4 2", w: 1.3,
    ft: h => (h.water && h.water.encountered && h.water.depth != null ? h.water.depth : null) },
];
const hzColor = (tone: string): string => tone === "water" ? "#55C1FF" : classColor(tone);

/** The horizon a hole states, as an ELEVATION; null when it states none. */
export function horizonZ(hz: Horizon, h: Hole | null): number | null {
  if (!h || h.elev == null) return null;
  const ft = hz.ft(h);
  return ft == null ? null : h.elev - ft;
}

// ---- the correlation -----------------------------------------------------------------

export const CLASS_ORDER = ["waste", "native", "bedrock"] as const;
export type BandCls = typeof CLASS_ORDER[number];
export type ClassBand = { top: number; base: number; ended: boolean };
export type Bands = Partial<Record<BandCls, ClassBand>>;

/** One hole's class bands, as elevations: waste is ground to the logger's
 *  native contact, native that to the top of bedrock, bedrock that to the
 *  bottom of the hole. `ended` = the band stops at the hole's own bottom. */
export function bandsOf(h: Hole | null): Bands | null {
  if (!h || h.elev == null || h.depth == null) return null;
  const c = h.contacts || {};
  const g = h.elev, tdz = h.elev - h.depth;
  const nc = c.native_contact != null ? h.elev - c.native_contact : null;
  const rk = c.bedrock_top != null ? h.elev - c.bedrock_top : null;
  const out: Bands = {};
  if (nc != null && nc < g - 0.01) out.waste = { top: g, base: nc, ended: false };
  const nTop = nc != null ? nc : g;
  const nBase = rk != null ? rk : tdz;
  if (nBase < nTop - 0.01) out.native = { top: nTop, base: nBase, ended: rk == null };
  if (rk != null && tdz < rk - 0.01) out.bedrock = { top: rk, base: tdz, ended: true };
  return out;
}

export type Unit = { top: number; base: number; fam: string; uscs: string };

/** The primary units inside one class band, top down, with their pattern family. */
export function unitsIn(h: Hole | null, cls: BandCls): Unit[] {
  const b = (bandsOf(h) || {})[cls];
  if (!h || !b) return [];
  const out: Unit[] = [];
  for (const s2 of (h.strata || []) as Stratum[]) {
    if (!s2.primary) continue;
    const zt = h.elev - s2.top, zb = h.elev - s2.base;
    const mid = (zt + zb) / 2;
    if (mid > b.top + 0.01 || mid < b.base - 0.01) continue;
    out.push({ top: Math.min(zt, b.top), base: Math.max(zb, b.base),
               fam: famOf(s2), uscs: String(s2.uscs || "").trim() });
  }
  out.sort((x, y2) => y2.top - x.top);
  return out;
}

export type Match = { pairs: { a: number; b: number; sure: boolean }[]; loneA: number[]; loneB: number[] };

/** In-order matching by pattern family: a longest common subsequence, so it
 *  never crosses two links and cannot match a sand to a clay. `sure` = the
 *  full USCS symbol agrees too. A unit with no family is neither matched nor
 *  pinched out: a wedge for it would be a statement about undrilled ground. */
export function matchUnits(A: Unit[], B: Unit[]): Match {
  const n = A.length, m = B.length;
  const L = Array.from({ length: n + 1 }, () => new Int32Array(m + 1));
  const at = (i: number, j: number): number => L[i]![j]!;
  for (let i = n - 1; i >= 0; i--)
    for (let j = m - 1; j >= 0; j--)
      L[i]![j] = A[i]!.fam === B[j]!.fam && A[i]!.fam !== "none"
        ? at(i + 1, j + 1) + 1
        : Math.max(at(i + 1, j), at(i, j + 1));
  const pairs: Match["pairs"] = [];
  const usedA = new Set<number>(), usedB = new Set<number>();
  let i = 0, j = 0;
  while (i < n && j < m) {
    const a = A[i]!, b = B[j]!;
    if (a.fam === b.fam && a.fam !== "none") {
      pairs.push({ a: i, b: j, sure: !!a.uscs && a.uscs === b.uscs });
      usedA.add(i); usedB.add(j); i++; j++;
    } else if (at(i + 1, j) >= at(i, j + 1)) i++;
    else j++;
  }
  const real = (arr: Unit[], used: Set<number>): number[] => arr.map((_u, k) => k)
    .filter(k => !used.has(k) && arr[k]!.fam !== "none");
  return { pairs, loneA: real(A, usedA), loneB: real(B, usedB) };
}

export type Correlation = {
  bands: { cls: BandCls; a: ClassBand; b: ClassBand; ended: boolean }[];
  units: { cls: BandCls; sure: boolean; za: number; zb: number; uscs: string }[];
  pinch: { cls: BandCls; side: "a" | "b"; u: Unit }[];
};

/** One span's whole correlation, as data: the drawing, the CSV and the DXF
 *  all read this rather than each working it out again. */
export function spanCorrelation(ha: Hole | null, hb: Hole | null): Correlation | null {
  const ba = bandsOf(ha), bb = bandsOf(hb);
  if (!ba || !bb) return null;
  const out: Correlation = { bands: [], units: [], pinch: [] };
  for (const cls of CLASS_ORDER) {
    const a = ba[cls], b = bb[cls];
    if (!a || !b) continue;
    out.bands.push({ cls, a, b, ended: a.ended || b.ended });
    const UA = unitsIn(ha, cls), UB = unitsIn(hb, cls);
    const m = matchUnits(UA, UB);
    for (const p of m.pairs)
      out.units.push({ cls, sure: p.sure, za: UA[p.a]!.top, zb: UB[p.b]!.top,
                       uscs: UA[p.a]!.uscs || UB[p.b]!.uscs });
    for (const k of m.loneA) out.pinch.push({ cls, side: "a", u: UA[k]! });
    for (const k of m.loneB) out.pinch.push({ cls, side: "b", u: UB[k]! });
  }
  return out;
}

// ---- derive ----------------------------------------------------------------------------

/** Everything a drawing, a card or an export needs from an alignment. Null
 *  when the alignment has fewer than two points. */
export function derive(spec: FenceSpec, holes: Hole[] | HoleIndex, ground: Ground): Fence | null {
  const H = asIndex(holes);
  const pts = spec.pts;
  if (!pts || pts.length < 2) return null;
  const swath_ft = spec.swath_ft ?? DEFAULTS.swath_ft;
  const ve = spec.ve ?? DEFAULTS.ve;
  const ground_step_ft = spec.ground_step_ft ?? DEFAULTS.ground_step_ft;
  const total = lineLength(pts);
  const hs = H.holes.length ? projectHoles(H, pts, swath_ft, spec.through) : [];
  const gp = groundProfile(pts, ground, ground_step_ft);
  let gLo = Infinity, gHi = -Infinity;
  for (const g of gp) if (isFinite(g.z)) { if (g.z < gLo) gLo = g.z; if (g.z > gHi) gHi = g.z; }
  let deepest = Infinity, tallest = -Infinity;
  for (const q of hs) {
    if (q.elev == null) continue;
    if (q.elev - q.depth < deepest) deepest = q.elev - q.depth;
    if (q.elev > tallest) tallest = q.elev;
  }
  if (!isFinite(gLo)) { gLo = isFinite(deepest) ? deepest : 0; gHi = isFinite(tallest) ? tallest : 100; }
  const zTop = Math.max(gHi, isFinite(tallest) ? tallest : -Infinity) + 5;
  const zBot = Math.min(gLo, isFinite(deepest) ? deepest : Infinity) - 10;
  // the key order is the original's: the defaults, what was asked, what was derived
  const { pts: _pts, ...asked } = spec;
  const props: FenceProps = {
    ...DEFAULTS, ...asked, swath_ft, ve, ground_step_ft,
    length_ft: +total.toFixed(1),
    n_holes: hs.length,
    holes: hs.map(q => ({ id: q.id, sta: +q.sta.toFixed(2), off: +q.off.toFixed(2) })),
    datum_top_ft: +zTop.toFixed(2), datum_bot_ft: +zBot.toFixed(2),
  };
  if (spec.through) props.through = spec.through.slice();
  return { props, total, holes: hs, ground: gp, zTop, zBot, gLo, gHi, by: H };
}

// ---- the drawing ---------------------------------------------------------------------------

// The footer is SIX stacked rows, each at its own offset from the foot of the
// plot: the station axis and its labels, the per-span distances, the scale
// bar, the class key, the horizon key and the one-line rule. All at one y is
// what an early cut drew; PADB is the last row plus a line, and it reserves
// the rule's second line whether or not this width wraps it.
export const FOOT = { axis: 12, staLab: 26, spanRule: 40, span: 50, bar: 68,
                      keyClass: 88, keyHz: 104, note: 120, noteLine: 11 } as const;
const PADL = 52, PADR = 46, PADT = 34, PADB = 144, CW = 78;
const C = { ink: "#E8EEF1", ax: "#6C7F8A", hd: "#8FA3AE", grid: "rgba(44,59,69,.55)",
            ground: "#E8EEF1", tick: "#FFD34D", plate: "#0D1215" } as const;

// The order texts are placed in, the higher first: the drawing's furniture
// (headings, keys, the rule, the scales), the elevation axes, the hole ids,
// the span distances, the stations, the holes' station lines, the bar's own words.
const PRI = { furn: 9, elev: 8, id: 7, span: 6, sta: 5, holeSta: 4, barFt: 3 } as const;
type Box = { x0: number; x1: number; y0: number; y1: number };
// Two texts may share at most this much of a box, px, in both directions. A
// pixel, not the strip log's half: the key's three horizon words, each with
// " — none", meet at 0.7 px of the (deliberately wide) estimated box at every
// width, and leaving a key entry out for that is a loss with nothing gained.
const SLACK = 1;
const hits = (a: Box, b: Box): boolean =>
  Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0) > SLACK && Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0) > SLACK;
type Own = { head: string; notes: string[] };
type Txt = { x: number; y: number; s: string; col: string; size: number; anchor: string | null; extra: string; pri: number; owner: Own | null };
type Part = { k: "raw"; s: string } | { k: "text"; t: Txt } | { k: "own"; o: Own };

/** A picture of the TEM model along the fence's own ground, elevation down
 *  the page, transparent above the ground and below the deepest layer. */
export type Backdrop = (ground: Sample[], zTop: number, zBot: number) =>
  { url: string; covered: number; label: string } | null;

export type DrawOpts = {
  /** the drawing's width, px (360 at least, 900 by default) */
  w?: number;
  /** the plate behind the drawing: a colour, or false for none. The 3D strip
   *  asks for a translucent one: an opaque section standing in the terrain
   *  reads as a black wall. */
  bg?: string | false;
  /** the TEM model behind the section, when the fence asks for it */
  backdrop?: Backdrop;
};
export type Drawing = {
  svg: string;
  /** the texts left out because they would have landed on another */
  left: string[]; w: number; h: number; drawH: number; hppf: number; vppf: number;
  xOf: (sta: number) => number; yOf: (z: number) => number;
  zTop: number; zBot: number; total: number; links: Record<string, number>; holes: Projected[];
  bands: number; units: number; pinch: number; spans: number;
  padTop: number; padBot: number; padLeft: number; padRight: number;
};

/** The fence as one SVG string. Every colour is a presentation attribute:
 *  the drawing is serialised into an image and a stylesheet does not travel. */
export function drawFence(f: Fence, opts: DrawOpts = {}): Drawing {
  const o = opts;
  const R = f, pr = f.props, B = f.by;
  // 360 is the floor: the margins and a column at each end are 184 px before
  // a single station is drawn
  const W = Math.max(360, Math.round(o.w || 900));
  const ve = pr.ve || 1;
  const total = Math.max(1, R.total);
  // the plot starts half a column in: a hole at 0+00 is the commonest fence
  const inset = CW / 2 + 4;
  const hppf = Math.max(1e-6, (W - PADL - PADR - 2 * inset) / total);
  const vppf = hppf * ve;
  const drawH = (R.zTop - R.zBot) * vppf;
  const H = Math.ceil(PADT + drawH + PADB);
  const xOf = (s: number): number => PADL + inset + s * hppf;
  const yOf = (z: number): number => PADT + (R.zTop - z) * vppf;
  const p: Part[] = [], defs: string[] = [];
  const raw = (str: string): void => { p.push({ k: "raw", s: str }); };
  // a shape that can carry the words of a text left out
  const own = (str: string): Own => {
    const o: Own = { head: str.replace(/\/>$/, ""), notes: [] };
    p.push({ k: "own", o });
    return o;
  };
  // obstacles drawn inside a column (its USCS symbols), placed before anything
  const fixed: Box[] = [];
  const line = (x1: number, y1: number, x2: number, y2: number, col: string, w: number, dash: string | null = null, cls: string | null = null, at = ""): string =>
    `<line${cls ? ` class="${cls}"` : ""} x1="${x1.toFixed(1)}" y1="${y1.toFixed(1)}"`
    + ` x2="${x2.toFixed(1)}" y2="${y2.toFixed(1)}" stroke="${col}" stroke-width="${w || 1}"`
    + `${dash ? ` stroke-dasharray="${dash}"` : ""}${at}/>`;
  const text = (x: number, y: number, s: string, col: string, size: number, anchor: string | null, extra: string, pri: number, owner: Own | null): void => {
    p.push({ k: "text", t: { x, y, s, col, size, anchor, extra, pri, owner } });
  };
  const HALO = ` stroke="${C.plate}" stroke-width="2.6" paint-order="stroke" stroke-linejoin="round"`;

  // ---- the elevation grid and the two elevation axes
  const stepFt = vppf >= 6 ? 5 : vppf >= 2.4 ? 10 : vppf >= 1 ? 25 : 50;
  for (let z = Math.ceil(R.zBot / stepFt) * stepFt; z <= R.zTop; z += stepFt) {
    const y = yOf(z);
    const g = own(line(PADL - 6, y, W - PADR + 6, y, C.grid, .6));
    text(PADL - 9, y + 3, fmt0(z), C.ax, 9, "end", "", PRI.elev, g);
    text(W - PADR + 9, y + 3, fmt0(z), C.ax, 9, null, "", PRI.elev, g);
  }
  // ---- the TEM model behind the section, when the fence asks for it
  let temNote: string | null = null;
  if (pr.tem && o.backdrop) {
    const img = o.backdrop(R.ground, R.zTop, R.zBot);
    if (img && img.url) {
      raw(`<image class="fntem" href="${img.url}" x="${xOf(0).toFixed(1)}" y="${yOf(R.zTop).toFixed(1)}"`
        + ` width="${(xOf(total) - xOf(0)).toFixed(1)}" height="${(yOf(R.zBot) - yOf(R.zTop)).toFixed(1)}"`
        + ` preserveAspectRatio="none" opacity=".78" data-covered="${img.covered.toFixed(2)}"/>`);
      temNote = "TEM " + img.label.trim() + " behind";
    } else temNote = "outside the TEM survey";
  }
  text(PADL - 9, PADT - 16, "ELEV ft", C.hd, 8, "end", ' letter-spacing=".06em"', PRI.furn, null);
  text(W - PADR + 9, PADT - 16, "ELEV ft", C.hd, 8, null, ' letter-spacing=".06em"', PRI.furn, null);

  // ---- the station axis along the bottom
  const yAx = PADT + drawH + FOOT.axis;
  raw(line(PADL, yAx, W - PADR, yAx, C.ax, 1));
  const staStep = total > 4000 ? 500 : total > 1600 ? 200 : total > 700 ? 100 : total > 240 ? 50 : 25;
  for (let s = 0; s <= total + 1e-6; s += staStep) {
    const tk = own(line(xOf(s), yAx, xOf(s), yAx + 4, C.ax, 1));
    text(xOf(s), PADT + drawH + FOOT.staLab, staLabel(s), C.ax, 8.5, "middle", "", PRI.sta, tk);
  }
  if (total % staStep > staStep * 0.35) {
    const tk = own(line(xOf(total), yAx, xOf(total), yAx + 4, C.ax, 1));
    text(xOf(total), PADT + drawH + FOOT.staLab, staLabel(total), C.ax, 8.5, "middle", "", PRI.sta, tk);
  }

  // ---- the class bands, one filled polygon per class per span; a band that
  // stops at a hole's own bottom carries a dashed base
  const spans: { a: Projected; b: Projected; co: Correlation }[] = [];
  for (let i = 0; i + 1 < R.holes.length; i++) {
    const a = R.holes[i]!, b = R.holes[i + 1]!;
    const co = spanCorrelation(B.byId(a.id), B.byId(b.id));
    if (!co) continue;
    spans.push({ a, b, co });
  }
  let nBands = 0, nUnits = 0, nPinch = 0;
  for (const sp of spans) {
    const xa = xOf(sp.a.sta), xb = xOf(sp.b.sta);
    for (const bd of sp.co.bands) {
      const col = classColor(bd.cls);
      const pts4: XY[] = [[xa, yOf(bd.a.top)], [xb, yOf(bd.b.top)],
                          [xb, yOf(bd.b.base)], [xa, yOf(bd.a.base)]];
      raw(`<polygon class="fnband" data-cls="${esc(bd.cls)}"`
        + ` data-a="${esc(sp.a.id)}" data-b="${esc(sp.b.id)}"`
        + ` data-ended="${bd.ended ? 1 : 0}" points="${pts4.map(q => q[0].toFixed(1) + "," + q[1].toFixed(1)).join(" ")}"`
        + ` fill="${col}" fill-opacity="${bd.cls === "bedrock" ? ".13" : ".17"}"`
        + ` stroke="none"/>`);
      raw(line(xa, yOf(bd.a.top), xb, yOf(bd.b.top), col, 1.1, null, "fnbandedge"));
      raw(line(xa, yOf(bd.a.base), xb, yOf(bd.b.base), col, 1.1,
        bd.ended ? "3 4" : null, "fnbandedge",
        ` data-ended="${bd.ended ? 1 : 0}"`));
      nBands++;
    }
    // the units inside a band, matched in order by USCS family
    for (const u of sp.co.units) {
      raw(line(xa, yOf(u.za), xb, yOf(u.zb), C.hd, u.sure ? 1 : .8,
        u.sure ? null : "2 3", "fnunit",
        ` data-cls="${esc(u.cls)}" data-sure="${u.sure ? 1 : 0}"`
        + ` data-uscs="${esc(u.uscs || "")}"`));
      nUnits++;
    }
    // a unit only one hole logged pinches out to a POINT at mid-span
    const xm = (xa + xb) / 2;
    for (const pn of sp.co.pinch) {
      const x0 = pn.side === "a" ? xa : xb;
      const u = pn.u, ym = yOf((u.top + u.base) / 2);
      raw(`<path class="fnpinch" data-cls="${esc(pn.cls)}" data-side="${pn.side}"`
        + ` d="M${x0.toFixed(1)} ${yOf(u.top).toFixed(1)} L${xm.toFixed(1)} ${ym.toFixed(1)}`
        + ` L${x0.toFixed(1)} ${yOf(u.base).toFixed(1)}" fill="none"`
        + ` stroke="${classColor(pn.cls)}" stroke-width=".9" stroke-dasharray="2 3"`
        + ` stroke-opacity=".8"/>`);
      nPinch++;
    }
  }

  // ---- the horizons, one segment per neighbouring pair; dashed and level
  // where the far hole never reached it (it does not pretend to measure it)
  const links: Record<string, number> = {};
  for (const hz of HZ) {
    links[hz.key] = 0;
    const col = hzColor(hz.tone);
    for (let i = 0; i + 1 < R.holes.length; i++) {
      const a = R.holes[i]!, b = R.holes[i + 1]!;
      const za = horizonZ(hz, B.byId(a.id)), zb = horizonZ(hz, B.byId(b.id));
      if (za == null && zb == null) continue;
      const miss = za == null || zb == null;
      const y1 = yOf((za == null ? zb : za)!), y2 = yOf((zb == null ? za : zb)!);
      raw(line(xOf(a.sta), y1, xOf(b.sta), y2, col, miss ? 1 : hz.w,
        miss ? "3 4" : (hz.dash || ""), "fncorr",
        ` data-hz="${hz.key}" data-miss="${miss ? 1 : 0}"`
        + ` data-a="${esc(a.id)}" data-b="${esc(b.id)}"`));
      links[hz.key]!++;
    }
  }

  // ---- the lidar ground, over the bands and under the columns; a sample
  // with no ground breaks the line
  {
    let d = "", pen = false;
    for (const g of R.ground) {
      if (!isFinite(g.z)) { pen = false; continue; }
      d += (pen ? "L" : "M") + xOf(g.sta).toFixed(1) + " " + yOf(g.z).toFixed(1) + " ";
      pen = true;
    }
    if (d) raw(`<path class="fnground" d="${d.trim()}" fill="none" stroke="${C.ground}"`
      + ` stroke-width="1.8" stroke-linejoin="round"/>`);
  }

  // ---- each hole: its own logged ground as a tick, then its column
  for (const q of R.holes) {
    const h = B.byId(q.id);
    if (!h) continue;
    const x = xOf(q.sta);
    // the surveyed collar against the lidar: a disagreement is shown, not corrected
    let tick: Own | null = null;
    if (h.elev != null) {
      const yz = yOf(h.elev);
      tick = own(line(x - 7, yz, x + 7, yz, C.tick, 1.6, null, "fnelevtick",
        ` data-hole="${esc(q.id)}" data-elev="${h.elev}"`));
    }
    const r = column(h, { tier: "stick", w: CW, ppf: vppf, datum: "elev",
      zTop: R.zTop, zBot: R.zBot, padTop: PADT, axes: false });
    defs.push(r.defs);
    const y0 = r.yOf(0);
    for (const t of r.texts) fixed.push(textBox(x - CW / 2 + t.x, t.y, t.s, t.size, t.anchor));
    raw(`<g class="fncol" data-hole="${esc(q.id)}" data-y0="${y0.toFixed(2)}"`
      + ` data-elev="${h.elev == null ? "" : h.elev}" data-sta="${q.sta.toFixed(2)}"`
      + ` data-off="${q.off.toFixed(2)}" transform="translate(${(x - CW / 2).toFixed(1)},0)">`
      + r.g + `</g>`);
    // the id and the station above the collar, on a plate
    text(x, Math.max(11, y0 - 14), q.id, C.ink, 10.5, "middle",
      ' font-weight="700"' + HALO, PRI.id, tick);
    text(x, Math.max(22, y0 - 3),
      `${staLabel(q.sta)} · ${fmt0(Math.abs(q.off))} ft${sideOf(q.off) ? " " + sideOf(q.off) : ""}`,
      C.hd, 8.2, "middle", HALO, PRI.holeSta, tick);
  }

  // ---- the true hole-to-hole distance, once per span
  for (const sp of spans) {
    const d = Math.hypot(sp.a.x - sp.b.x, sp.a.y - sp.b.y);
    const xm = (xOf(sp.a.sta) + xOf(sp.b.sta)) / 2;
    const rule = own(line(xOf(sp.a.sta) + 4, PADT + drawH + FOOT.spanRule,
      xOf(sp.b.sta) - 4, PADT + drawH + FOOT.spanRule, C.grid, 1));
    text(xm, PADT + drawH + FOOT.span, `${fmt0(d)} ft`, C.hd, 8.5, "middle", ` class="fnspan"`
      + ` data-a="${esc(sp.a.id)}" data-b="${esc(sp.b.id)}" data-ft="${d.toFixed(1)}"`, PRI.span, rule);
  }

  // ---- the scale bar: both scales, because a fence is exaggerated
  {
    const y = PADT + drawH + FOOT.bar;
    const barFt = staStep;
    const bar = own(line(PADL, y, PADL + barFt * hppf, y, C.ax, 2));
    raw(line(PADL, y - 3, PADL, y + 3, C.ax, 2));
    raw(line(PADL + barFt * hppf, y - 3, PADL + barFt * hppf, y + 3, C.ax, 2));
    // the exaggeration line carries both scales, so the bar's own words give way to it
    text(PADL + barFt * hppf + 8, y + 3, `${fmt0(barFt)} ft horizontal`, C.ax, 8.5, null, "", PRI.barFt, bar);
    text(W - PADR, y + 3, `${ve}× vertical exaggeration · `
      + `1 in = ${fmt0(96 / hppf)} ft H · 1 in = ${fmt0(96 / vppf)} ft V`, C.ax, 8.5, "end", "", PRI.furn, bar);
  }

  // ---- the keys, then the one `·` line that says what the drawing means
  {
    const yC = PADT + drawH + FOOT.keyClass;
    let x = PADL;
    for (const cls of CLASS_ORDER) {
      raw(`<rect x="${x}" y="${(yC - 6).toFixed(1)}" width="16" height="7"`
        + ` fill="${classColor(cls)}" fill-opacity=".45" stroke="${classColor(cls)}"`
        + ` stroke-width=".8"/>`);
      text(x + 20, yC, classWord(cls), C.ax, 8.5, null, "", PRI.furn, null);
      x += 108;
    }
    const yH = PADT + drawH + FOOT.keyHz;
    x = PADL;
    for (const hz of HZ) {
      const k = own(line(x, yH - 3, x + 18, yH - 3, hzColor(hz.tone), hz.w, hz.dash || ""));
      text(x + 22, yH, hz.label + (links[hz.key] ? "" : " — none"), C.ax, 8.5, null, "", PRI.furn, k);
      x += 110;
    }
  }
  {
    const rule = ["class bands correlated linearly between adjacent holes",
                  "units matched by USCS family", "pinch-outs at mid-span",
                  "lidar ground Jan 2024"].concat(temNote ? [temNote] : []);
    const rows = W >= 900 ? [rule.join(" · ")]
                          : [rule.slice(0, 2).join(" · "), rule.slice(2).join(" · ")];
    const y0 = PADT + drawH + FOOT.note;
    rows.forEach((r2, k) =>
      text(PADL, y0 + k * FOOT.noteLine, r2, C.ax, 8.5, null, ` class="fnnote"`, PRI.furn, null));
  }

  // place the texts: the column's own symbols first, then the most important;
  // a text that would land on one already placed is left out and its words go
  // to the <title> of the shape it belongs to
  const texts = p.flatMap(q => q.k === "text" ? [q.t] : []);
  const order = texts.map((t, i) => ({ t, i })).sort((a, b) => b.t.pri - a.t.pri || a.i - b.i);
  const kept = new Set<Txt>();
  const boxes: Box[] = fixed.slice();
  const left: string[] = [];
  for (const { t } of order) {
    const b = textBox(t.x, t.y, t.s, t.size, t.anchor);
    if (boxes.some(o2 => hits(o2, b))) { if (t.owner) t.owner.notes.push(t.s); left.push(t.s); continue; }
    boxes.push(b);
    kept.add(t);
  }
  const body = p.map(q => {
    if (q.k === "raw") return q.s;
    if (q.k === "own") {
      const o2 = q.o;
      return o2.notes.length ? `${o2.head}><title>${esc(o2.notes.join(" · "))}</title></line>` : `${o2.head}/>`;
    }
    const t = q.t;
    if (!kept.has(t)) return "";
    return `<text x="${t.x.toFixed(1)}" y="${t.y.toFixed(1)}" fill="${t.col}" font-size="${t.size || 9}"`
      + `${t.anchor ? ` text-anchor="${t.anchor}"` : ""}${t.extra}>${esc(t.s)}</text>`;
  }).join("");

  const svg = `<svg class="fnsvg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}"`
    + ` xmlns="http://www.w3.org/2000/svg" role="img">`
    + `<style>text{font-family:"SF Mono",ui-monospace,Consolas,Menlo,monospace}</style>`
    + (o.bg === false ? "" : `<rect x="0" y="0" width="${W}" height="${H}" fill="${o.bg || "#12181C"}"/>`)
    + `<defs>${defs.join("").replace(/<\/?defs>/g, "")}</defs>`
    + body + `</svg>`;
  return { svg, left, w: W, h: H, drawH, hppf, vppf, xOf, yOf,
           zTop: R.zTop, zBot: R.zBot, total, links, holes: R.holes,
           bands: nBands, units: nUnits, pinch: nPinch, spans: spans.length,
           padTop: PADT, padBot: PADB, padLeft: PADL, padRight: PADR };
}

// ---- the card ------------------------------------------------------------------------------

/** A card row; the optional third element is the row's tooltip. */
export type FenceRow = [string, string] | [string, string, string];

/** The rows a fence's card shows, in the card's order and words. */
export function fenceRows(f: Fence | null): FenceRow[] {
  if (!f) return [["Fence", "no alignment"]];
  const R = f, pr = f.props, B = f.by;
  const nat = R.holes.filter(q => horizonZ(HZ[0]!, B.byId(q.id)) != null).length;
  let bands = 0, units = 0, pinch = 0;
  for (let i = 0; i + 1 < R.holes.length; i++) {
    const co = spanCorrelation(B.byId(R.holes[i]!.id), B.byId(R.holes[i + 1]!.id));
    if (!co) continue;
    bands += co.bands.length; units += co.units.length; pinch += co.pinch.length;
  }
  const rows: FenceRow[] = [
    [pr.through ? "Holes on the line" : "Holes in the swath", `${R.holes.length}`,
     R.holes.map(q => `${q.id} ${staLabel(q.sta)} ${fmt0(Math.abs(q.off))} ft${sideOf(q.off) ? " " + sideOf(q.off) : ""}`).join(" · ")],
    ["Alignment", `${fmt(R.total, 1)} ft (${staLabel(0)} – ${staLabel(R.total)})`],
  ];
  rows.push(pr.through ? ["Drawn", "through the named holes"]
                       : ["Swath", `${fmt0(pr.swath_ft)} ft either side`]);
  rows.push(["Class bands", `${bands} over ${Math.max(0, R.holes.length - 1)} spans`,
    "waste, native and bedrock, where both holes of a span state one"]);
  rows.push(["Units correlated", `${units}`,
    pinch ? `${pinch} pinch out at mid-span` : "none pinch out"]);
  rows.push(["Native contact", `${nat} of ${R.holes.length} holes`]);
  rows.push(["Datum", `${fmt0(R.zBot)} – ${fmt0(R.zTop)} ft NAVD88`]);
  rows.push(["Vertical exaggeration", `${pr.ve}×`]);
  return rows;
}

// ---- CSV -----------------------------------------------------------------------------------

// the class-band elevations travel with the horizons: a reader who wants the
// shaded body in a spreadsheet wants the numbers it was drawn from
const CSV_HEAD = "station_ft,station,hole,offset_ft,side,ground_lidar_ft,ground_logged_ft,"
  + "native_contact_elev_ft,bedrock_elev_ft,water_elev_ft,total_depth_ft,"
  + "waste_top_ft,waste_base_ft,native_top_ft,native_base_ft,bedrock_top_ft,bedrock_base_ft";

/** Station, offset, ground and every horizon and class band, per hole. */
export function fenceCsv(f: Fence | null): string {
  if (!f) return "";
  const R = f, B = f.by;
  const gAt = (s: number): number | null => {
    let best: Sample | null = null;
    for (const g of R.ground) if (!best || Math.abs(g.sta - s) < Math.abs(best.sta - s)) best = g;
    return best && isFinite(best.z) ? best.z : null;
  };
  const n = (v: number | null | undefined): string => v == null || !isFinite(v) ? "" : v.toFixed(2);
  let out = CSV_HEAD + "\n";
  for (const q of R.holes) {
    const h = B.byId(q.id);
    const bd = bandsOf(h) || {};
    const bn = (k: BandCls): string => { const b = bd[k]; return b ? `${n(b.top)},${n(b.base)}` : ","; };
    out += `${q.sta.toFixed(2)},${staLabel(q.sta)},${q.id},${Math.abs(q.off).toFixed(2)},`
      + `${sideOf(q.off)},${n(gAt(q.sta))},${n(h ? h.elev : null)},`
      + `${n(horizonZ(HZ[0]!, h))},${n(horizonZ(HZ[1]!, h))},${n(horizonZ(HZ[2]!, h))},`
      + `${n(h ? h.depth : null)},${bn("waste")},${bn("native")},${bn("bedrock")}\n`;
  }
  return out;
}

// ---- DXF, in SECTION coordinates: X = station ft, Y = elevation ft ----------------------------
//
// Not State Plane, deliberately: this is the file that goes into a Civil 3D
// section view, where the drawing IS a station / elevation grid.

export type DxfLayer = { name: string; color: string };
export type DxfEntity =
  | { kind: "polyline"; layer: string; pts: XY[]; closed?: boolean }
  | { kind: "line"; layer: string; a: XY; b: XY }
  | { kind: "point"; layer: string; point: XY }
  | { kind: "text"; layer: string; point: XY; h: number; text: string; rot?: number };

/** The fence as DXF layers and entities. */
export function fenceDxfEntities(f: Fence | null): { layers: DxfLayer[]; entities: DxfEntity[] } | null {
  if (!f) return null;
  const R = f, B = f.by;
  const ents: DxfEntity[] = [], layers = new Map<string, string>();
  const lay = (n: string, c: string): string => { if (!layers.has(n)) layers.set(n, c); return n; };
  const cWaste = classColor("waste");
  // the ground, broken where there is none
  const run: XY[] = [];
  const flush = (): void => {
    if (run.length > 1) ents.push({ kind: "polyline", layer: lay("FENCE-GROUND", "#E8EEF1"), pts: run.slice() });
    run.length = 0;
  };
  for (const g of R.ground) { if (isFinite(g.z)) run.push([g.sta, g.z]); else flush(); }
  flush();
  // the horizons, one polyline through the holes that state them
  const HL: Record<string, [string, string]> = {
    native: ["FENCE-CONTACT", hzColor("contact")],
    rock: ["FENCE-BEDROCK", hzColor("bedrock")],
    water: ["FENCE-WATER", hzColor("water")],
  };
  for (const hz of HZ) {
    const pts: XY[] = [];
    for (const q of R.holes) {
      const z = horizonZ(hz, B.byId(q.id));
      if (z != null) pts.push([q.sta, z]);
    }
    const [ln, lc] = HL[hz.key]!;
    if (pts.length > 1) ents.push({ kind: "polyline", layer: lay(ln, lc), pts });
    else if (pts.length === 1) ents.push({ kind: "point", layer: lay(ln, lc), point: pts[0]! });
  }
  // the class bands, one CLOSED polyline per class per span on a layer per
  // class (what a drafter hatches), the links and the wedges on one layer
  const BANDLAY: Record<BandCls, string> = { waste: "FENCE-BAND-WASTE", native: "FENCE-BAND-NATIVE",
                                            bedrock: "FENCE-BAND-BEDROCK" };
  for (let i = 0; i + 1 < R.holes.length; i++) {
    const a = R.holes[i]!, b = R.holes[i + 1]!;
    const co = spanCorrelation(B.byId(a.id), B.byId(b.id));
    if (!co) continue;
    for (const bd of co.bands)
      ents.push({ kind: "polyline", closed: true,
                  layer: lay(BANDLAY[bd.cls], classColor(bd.cls)),
                  pts: [[a.sta, bd.a.top], [b.sta, bd.b.top],
                        [b.sta, bd.b.base], [a.sta, bd.a.base]] });
    for (const u of co.units)
      ents.push({ kind: "line", layer: lay("FENCE-UNITS", "#8FA3AE"),
                  a: [a.sta, u.za], b: [b.sta, u.zb] });
    const xm = (a.sta + b.sta) / 2;
    for (const pn of co.pinch) {
      const s0 = pn.side === "a" ? a.sta : b.sta;
      ents.push({ kind: "polyline", layer: lay("FENCE-UNITS", "#8FA3AE"),
                  pts: [[s0, pn.u.top], [xm, (pn.u.top + pn.u.base) / 2], [s0, pn.u.base]] });
    }
  }
  // the waste outline against the LIDAR ground: the surface a drafter cuts to
  {
    const nat = HZ[0]!;
    const have = R.holes.filter(q => horizonZ(nat, B.byId(q.id)) != null);
    if (have.length > 1) {
      const top: XY[] = [], bot: XY[] = [];
      for (const g of R.ground) {
        if (g.sta < have[0]!.sta - 1e-6 || g.sta > have[have.length - 1]!.sta + 1e-6) continue;
        if (!isFinite(g.z)) continue;
        top.push([g.sta, g.z]);
      }
      for (const q of have) bot.push([q.sta, horizonZ(nat, B.byId(q.id))!]);
      if (top.length > 1)
        ents.push({ kind: "polyline", closed: true, layer: lay("FENCE-WASTE", cWaste),
                    pts: top.concat(bot.reverse()) });
    }
  }
  // one layer per hole: the column as a line with a tick at every primary
  // stratum boundary, and the id as text at the collar
  for (const q of R.holes) {
    const h = B.byId(q.id);
    if (!h || h.elev == null) continue;
    const name = lay("FENCE-" + String(q.id).toUpperCase().replace(/[^A-Z0-9_\-$.]/g, "_"), "#8FA3AE");
    ents.push({ kind: "line", layer: name, a: [q.sta, h.elev], b: [q.sta, h.elev - h.depth] });
    const seen = new Set<string>();
    for (const s of (h.strata || [])) {
      if (!s.primary) continue;
      for (const ft of [s.top, s.base]) {
        const k = ft.toFixed(2);
        if (seen.has(k)) continue;
        seen.add(k);
        ents.push({ kind: "line", layer: name, a: [q.sta - 3, h.elev - ft], b: [q.sta + 3, h.elev - ft] });
      }
    }
    ents.push({ kind: "text", layer: name, point: [q.sta + 4, h.elev + 3], h: 4, text: q.id });
  }
  // the stations, as text on the ground line
  const staStep = R.total > 1600 ? 200 : R.total > 700 ? 100 : 50;
  for (let s = 0; s <= R.total + 1e-6; s += staStep) {
    let z: number | null = null;
    for (const g of R.ground) if (isFinite(g.z) && (z == null || Math.abs(g.sta - s) < 1)) {
      if (Math.abs(g.sta - s) <= 1) { z = g.z; break; }
    }
    if (z == null) continue;
    ents.push({ kind: "text", layer: lay("FENCE-STATION", "#6C7F8A"),
                point: [s, z + 6], h: 4, text: staLabel(s) });
  }
  return { layers: [...layers].map(([name, color]) => ({ name, color })), entities: ents };
}

// ---- the DXF R12 writer (the current app's writeEntities, and what it needs) ----------------

// The real AutoCAD colour table, generated: ACI 10–249 is 24 hues × 5 values
// × 2 saturations in that order, so the nearest-RGB index is the true colour.
const ACI: Record<number, number[]> = (() => {
  const t: Record<number, number[]> = {};
  const std: Record<number, number[]> = { 1: [255, 0, 0], 2: [255, 255, 0], 3: [0, 255, 0], 4: [0, 255, 255],
    5: [0, 0, 255], 6: [255, 0, 255], 7: [255, 255, 255], 8: [128, 128, 128], 9: [192, 192, 192] };
  for (const k in std) t[k] = std[k]!;
  const hsv = (h: number, s: number, v: number): number[] => {
    const c = v * s, x = c * (1 - Math.abs((h / 60) % 2 - 1)), m = v - c;
    const seg = [[c, x, 0], [x, c, 0], [0, c, x], [0, x, c], [x, 0, c], [c, 0, x]][Math.floor(h / 60) % 6]!;
    return seg.map(u => Math.round((u + m) * 255));
  };
  const VALS = [255, 165, 127, 76, 38];
  for (let h = 0; h < 24; h++) for (let k = 0; k < 5; k++) {
    const idx = 10 + h * 10 + k * 2;
    t[idx] = hsv(h * 15, 1, VALS[k]! / 255);
    t[idx + 1] = hsv(h * 15, 0.5, VALS[k]! / 255);
  }
  for (let g = 0; g < 6; g++) { const v = [51, 91, 132, 173, 214, 255][g]!; t[250 + g] = [v, v, v]; }
  return t;
})();
function hexRgb(c: string | null | undefined): number[] {
  if (!c) return [255, 255, 255];
  let m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(String(c).trim());
  if (m) return [parseInt(m[1]!, 16), parseInt(m[2]!, 16), parseInt(m[3]!, 16)];
  m = /rgba?\((\d+)[,\s]+(\d+)[,\s]+(\d+)/i.exec(String(c));
  if (m) return [+m[1]!, +m[2]!, +m[3]!];
  return [255, 255, 255];
}
/** The nearest AutoCAD colour index to a CSS colour. */
export function toACI(color: string): number {
  const [r = 255, g = 255, b = 255] = hexRgb(color);
  let best = 7, bd = Infinity;
  for (const k in ACI) {
    const c = ACI[k]!;
    const d = (c[0]! - r) ** 2 + (c[1]! - g) ** 2 + (c[2]! - b) ** 2;
    if (d < bd) { bd = d; best = +k; }
  }
  return best;
}

const N = (v: number): string => (Math.round(v * 1e6) / 1e6).toFixed(6);
type W2 = (c: number, v: string | number) => void;
function dxfLine(w: W2, lay: string, a: XY, b: XY): void {
  w(0, "LINE"); w(8, lay);
  w(10, N(a[0])); w(20, N(a[1])); w(30, "0.0");
  w(11, N(b[0])); w(21, N(b[1])); w(31, "0.0");
}
function dxfPolyline(w: W2, lay: string, pts: XY[], closed: boolean): void {
  w(0, "POLYLINE"); w(8, lay); w(66, 1); w(70, closed ? 1 : 0);
  w(10, "0.0"); w(20, "0.0"); w(30, "0.0");
  for (const p of pts) {
    w(0, "VERTEX"); w(8, lay); w(10, N(p[0])); w(20, N(p[1])); w(30, "0.0");
  }
  w(0, "SEQEND"); w(8, lay);
}
function dxfText(w: W2, lay: string, p: XY, h: number, s: string, rotDeg: number): void {
  w(0, "TEXT"); w(8, lay);
  w(10, N(p[0])); w(20, N(p[1])); w(30, "0.0");
  w(40, N(h));
  w(1, String(s).replace(/[\r\n]+/g, " "));
  w(50, N(rotDeg || 0));
}

/** An explicit entity list as ASCII DXF R12 (AC1009), CRLF line ends. */
export function writeEntities(layerSpec: DxfLayer[], entities: DxfEntity[]): string {
  const o: string[] = [];
  const w: W2 = (c, v) => { o.push(String(c)); o.push(String(v)); };
  const layers = new Map<string, number>();
  for (const l of (layerSpec || [])) layers.set(l.name, toACI(l.color || "#FFFFFF"));
  for (const e of (entities || [])) if (e.layer && !layers.has(e.layer)) layers.set(e.layer, 7);
  if (!layers.size) layers.set("SBMM", 7);

  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  const see = (q: XY | undefined): void => {
    if (!q) return;
    if (q[0] < x0) x0 = q[0]; if (q[0] > x1) x1 = q[0];
    if (q[1] < y0) y0 = q[1]; if (q[1] > y1) y1 = q[1];
  };
  for (const e of (entities || [])) {
    if (e.kind === "polyline") e.pts.forEach(see);
    if (e.kind === "line") { see(e.a); see(e.b); }
    if (e.kind === "point" || e.kind === "text") see(e.point);
  }
  if (!isFinite(x0)) { x0 = y0 = 0; x1 = y1 = 1; }

  w(0, "SECTION"); w(2, "HEADER");
  w(9, "$ACADVER"); w(1, "AC1009");
  w(9, "$EXTMIN"); w(10, N(x0)); w(20, N(y0)); w(30, N(0));
  w(9, "$EXTMAX"); w(10, N(x1)); w(20, N(y1)); w(30, N(0));
  w(9, "$LUNITS"); w(70, 2);
  w(0, "ENDSEC");

  w(0, "SECTION"); w(2, "TABLES");
  w(0, "TABLE"); w(2, "LTYPE"); w(70, 1);
  w(0, "LTYPE"); w(2, "CONTINUOUS"); w(70, 0); w(3, "Solid line"); w(72, 65); w(73, 0); w(40, "0.0");
  w(0, "ENDTAB");
  w(0, "TABLE"); w(2, "LAYER"); w(70, layers.size);
  for (const [name, aci] of layers) { w(0, "LAYER"); w(2, name); w(70, 0); w(62, aci); w(6, "CONTINUOUS"); }
  w(0, "ENDTAB");
  w(0, "ENDSEC");

  w(0, "SECTION"); w(2, "ENTITIES");
  for (const e of (entities || [])) {
    const lay = e.layer || "SBMM";
    if (e.kind === "polyline" && e.pts && e.pts.length > 1) dxfPolyline(w, lay, e.pts, !!e.closed);
    else if (e.kind === "line" && e.a && e.b) dxfLine(w, lay, e.a, e.b);
    else if (e.kind === "point" && e.point) { w(0, "POINT"); w(8, lay); w(10, N(e.point[0])); w(20, N(e.point[1])); w(30, "0.0"); }
    else if (e.kind === "text" && e.point) dxfText(w, lay, e.point, e.h || 4, e.text || "", e.rot || 0);
  }
  w(0, "ENDSEC");
  w(0, "EOF");
  return o.join("\r\n") + "\r\n";
}

/** The fence as a section-coordinate DXF; "" when there is no alignment. */
export function fenceDxf(f: Fence | null): string {
  const spec = fenceDxfEntities(f);
  return spec ? writeEntities(spec.layers, spec.entities) : "";
}
