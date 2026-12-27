// The fence diagram: a section through the subsurface along a line, with each
// boring drawn as a column at its own station and its own elevation, the
// class bands correlated between neighbouring holes, and the three horizons
// every log states (the native contact, the top of bedrock, the water level)
// joined hole to hole.
//
// A port of the current app's own fence, and its output is the reference:
// the same projection, the same ground samples, the same plot, CSV and DXF.
// (The plot — bands, links, horizons, ground, columns — is held to it element
// for element. The words round the plot are set differently, because the
// current app's land on each other: the holes' headings are laid out so that
// every hole is named and none is on another or on a neighbour's column,
// nothing is under 10 px, and the foot is as tall as what it holds.)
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
//
// And one of its own. A hole that is on the line but whose log could not be
// read is not left out — the holes either side of it would then be correlated
// straight across it, a drawing that is wrong and does not look it. It stands
// at its station as what it is, a log not loaded; nothing is joined to it or
// across it, and the card, the CSV and the DXF say so.

import { famOf, classColor, classWord, fmt, type Hole, type Stratum } from "./borelog.ts";
import { boxOf, MONO, NIGHT, SANS, widthOf } from "./ink.ts";
import { core, CORE_DEFS } from "./logdraw.ts";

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
  /** the holes on the line whose logs could not be read, by id (left out when there are none) */
  lost?: string[];
};
/** Where a hole stands whose log could not be read. */
export type LostHole = { id: string; x: number; y: number };
const NOT_LOADED = "log not loaded";
const isLost = (f: Fence, q: { id: string }): boolean => !!f.lost?.includes(q.id);
/** Neighbours with a log each: what a span can be correlated between. */
const joined = (f: Fence): number => f.holes.filter((q, i) => i > 0 && !isLost(f, q) && !isLost(f, f.holes[i - 1]!)).length;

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
const hzColor = (tone: string): string => tone === "water" ? NIGHT.water : tone === "bedrock" ? NIGHT.rock : classColor(tone);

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
export function derive(spec: FenceSpec, holes: Hole[] | HoleIndex, ground: Ground, lost: LostHole[] = []): Fence | null {
  // (a hole with no log is one with nothing logged in it, its collar put at the ground there: it has a place and no more)
  const blank = (l: LostHole): Hole => ({ id: l.id, x: l.x, y: l.y, elev: ground(l.x, l.y) ?? NaN, depth: 0, strata: [], contacts: {} }) as unknown as Hole;
  const H = lost.length ? indexHoles(asIndex(holes).holes.concat(lost.map(blank))) : asIndex(holes);
  const pts = spec.pts;
  if (!pts || pts.length < 2) return null;
  const swath_ft = spec.swath_ft ?? DEFAULTS.swath_ft;
  const ve = spec.ve ?? DEFAULTS.ve;
  const ground_step_ft = spec.ground_step_ft ?? DEFAULTS.ground_step_ft;
  const total = lineLength(pts);
  const hs = H.holes.length ? projectHoles(H, pts, swath_ft, spec.through) : [];
  const gp = groundProfile(pts, ground, ground_step_ft);
  const gone = lost.length ? hs.filter(q => lost.some(l => l.id === q.id)).map(q => q.id) : [];
  // (off the survey there is no ground to stand it on: it is stood where its neighbours are)
  for (const q of hs) if (!Number.isFinite(q.elev)) {
    const near = hs.filter(o => Number.isFinite(o.elev)).sort((a, b) => Math.abs(a.sta - q.sta) - Math.abs(b.sta - q.sta))[0];
    q.elev = near?.elev ?? 0;
    const h = H.byId(q.id);
    if (h) h.elev = q.elev;
  }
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
  return { props, total, holes: hs, ground: gp, zTop, zBot, gLo, gHi, by: H, ...(gone.length ? { lost: gone } : {}) };
}

// ---- the drawing ---------------------------------------------------------------------------

// The foot of the drawing is two bands. The first is the station axis: its
// line and ticks, the stations, and the true hole-to-hole distance of each
// span (on a second row where two would meet). The drawer keeps that band in
// sight while the plot scrolls under it. Under it is the key band — the scale
// bar and the exaggeration, the class key, the horizon key, the TEM scale
// where the model is behind, and the rule — laid out by what each needs at
// this width, so its height is worked out, not fixed.
export const FOOT = { axis: 12, staLab: 30, spanRule: 44, span: 48, spanLine: 14, row: 19, noteLine: 16 } as const;
const PADL = 52, PADR = 46, HEADROOM = 34, CW = 78;
/** A hole on the section: half its core's width, and how far right of it N is drawn, from and to. */
const HALF = 17, STEMS = [23, 49] as const;
/** Nothing in the drawing is set smaller than this, px; a hole's id is a size up. */
const FS = 11, FS_ID = 12.5;
const C = { ink: NIGHT.text, ax: NIGHT.faint, hd: NIGHT.dim, grid: NIGHT.rule,
            ground: NIGHT.text, tick: NIGHT.text, plate: NIGHT.ground } as const;
// A section standing in the ground is a cut face: a paper the colour of the
// ground it is cut through, lighter where it is weathered near the top.
const EARTH = { top: "#B7A58B", foot: "#91816B", grid: "rgba(24,17,10,.26)" } as const;

// The order texts are placed in, the higher first: the holes' headings (a
// name is never left out), the drawing's furniture (keys, the rule, the
// scales), the elevation axes, the span distances, the stations, the bar's own words.
const PRI = { head: 10, furn: 9, elev: 8, span: 6, staEnd: 5.5, sta: 5, barFt: 3 } as const;
type Box = { x0: number; x1: number; y0: number; y1: number };
// Two texts may share at most this much of a box, px, in both directions.
const SLACK = 1;
const hits = (a: Box, b: Box, slack: number = SLACK): boolean =>
  Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0) > slack && Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0) > slack;
/** Words are set in the reading face, and every number in the figures' one. */
const faceOf = (s: string): "sans" | "mono" => (/^[\d.,+·\s–-]+( ft)?$/.test(s) ? "mono" : "sans");
/** How wide a text is, px. */
const wide = (s: string, size: number): number => widthOf(s, size, faceOf(s) === "mono" ? "mono" : "bold");
const textBox = (x: number, y: number, s: string, size: number, anchor: string | null): Box => boxOf(x, y, s, size, faceOf(s) === "mono" ? "mono" : "bold", (anchor ?? "start") as "start" | "middle" | "end");
type Own = { head: string; notes: string[] };
type Txt = { x: number; y: number; s: string; col: string; size: number; anchor: string | null; extra: string; pri: number; owner: Own | null };
/** Which band of the drawing a part is in: the plot, the station axis, the keys. */
type Band = 0 | 1 | 2;
type Part = ({ k: "raw"; s: string } | { k: "text"; t: Txt } | { k: "own"; o: Own }) & { b: Band };

/** The colours a backdrop is painted in, for the scale drawn under the section: the stops evenly along it, and what its two ends and its middle are. */
export type BackdropScale = { stops: readonly string[]; ends: [string, string]; mid: string; what: string; unit: string };
/** A picture of the TEM model along the fence's own ground, elevation down
 *  the page, transparent above the ground and below the deepest layer. */
export type Backdrop = (ground: Sample[], zTop: number, zBot: number) =>
  { url: string; covered: number; label: string; scale?: BackdropScale } | null;

export type DrawOpts = {
  /** the drawing's width, px (360 at least, 900 by default) */
  w?: number;
  /** the plate behind the drawing: a colour, or false for none */
  bg?: string | false;
  /** the section as a cut face, for the wall that stands in the ground: a
   *  paper the colour of earth instead of the plate, and the class bands
   *  stronger on it. A dark plate there reads as a hole in the ground. */
  face?: boolean;
  /** the TEM model behind the section, when the fence asks for it */
  backdrop?: Backdrop;
};
export type Drawing = {
  svg: string;
  /** The same drawing as three, cut across: the plot, the station axis under it, the keys. A drawer shows them one under
   *  the other and holds the axis in sight. `cuts` is where the two cuts are, px down the drawing. */
  parts: { plot: string; axis: string; key: string }; cuts: [number, number];
  /** the texts left out because they would have landed on another */
  left: string[]; w: number; h: number; drawH: number; hppf: number; vppf: number;
  xOf: (sta: number) => number; yOf: (z: number) => number;
  zTop: number; zBot: number; total: number; links: Record<string, number>; holes: Projected[];
  bands: number; units: number; pinch: number; spans: number;
  /** how each hole's heading is set: over its collar, or moved up beside a leader; and how much of it is said */
  heads: { id: string; how: "over" | "flag"; says: "all" | "station" | "name"; lift: number }[];
  padTop: number; padBot: number; padLeft: number; padRight: number;
};

// ---- the headings ------------------------------------------------------------------------------
//
// A hole's heading is its id and, under it, its station and its offset from
// the line. Where it has the room it stands over its own collar. Where holes
// are close — their headings would land on each other, or on a neighbour's
// column — the heading is a flag instead: one line beside a leader that rises
// from the collar, as high as it must to clear what is beside it. A run of
// close holes flies its flags outward from its middle, the left half to the
// left and the right half to the right, each placed from the outside in, so
// the run reads as steps up to its middle and is half as tall as steps one
// way. A flag that would have to climb too far says less — the offset goes
// first, then the station — and the id is never left out.
type Head = {
  q: Projected; x: number; y0: number; how: "over" | "flag"; says: "all" | "station" | "name"; lift: number;
  /** the texts of it, y relative to the top of the plot (negative: in the margin above) */
  texts: { x: number; y: number; s: string; size: number; anchor: string | null; id: boolean }[];
  /** the leader's top, relative to the top of the plot; null where there is none */
  pole: number | null;
};
const FLAG_ROW = 15, FLAG_MOST = 6;

/** Two headings side by side on one line read as one: they keep this much between them, px. */
const HEAD_GAP = 10;
const beside = (a: Box, b: Box): boolean => Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0) > -HEAD_GAP && Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0) > 0;

function headings(holes: Projected[], B: HoleIndex, ground: Sample[], xOf: (s: number) => number, yRel: (z: number) => number, vppf: number, left: number, right: number, through: boolean, lost: string[] = []): Head[] {
  // the ground line may rise beside a collar, and so may the top of a band, which runs straight from one collar to
  // the next: a heading's words are kept above both
  const gx = ground.filter(g => isFinite(g.z)).map(g => [xOf(g.sta), yRel(g.z)] as [number, number]);
  for (let i = 0; i + 1 < holes.length; i++) {
    const [a, b] = [B.byId(holes[i]!.id), B.byId(holes[i + 1]!.id)];
    if (!a || !b || a.elev == null || b.elev == null) continue;
    const [xa, xb, ya, yb] = [xOf(holes[i]!.sta), xOf(holes[i + 1]!.sta), yRel(a.elev), yRel(b.elev)];
    for (let k = 0, n = Math.max(1, Math.ceil((xb - xa) / 4)); k <= n; k++) gx.push([xa + (xb - xa) * k / n, ya + (yb - ya) * k / n]);
  }
  // (by the pixel across the drawing: the question is asked for every place a flag is tried at)
  const tops = new Float64Array(Math.ceil(right) + 64).fill(Infinity);
  for (const [x, y] of gx) { const k = Math.round(x); if (k >= 0 && k < tops.length && y < tops[k]!) tops[k] = y; }
  /** The highest the ground line stands between two x (the least y); +Infinity where it has none there. */
  const groundTop = (x0: number, x1: number): number => { let top = Infinity; for (let k = Math.max(0, Math.floor(x0)), n = Math.min(tops.length - 1, Math.ceil(x1)); k <= n; k++) if (tops[k]! < top) top = tops[k]!; return top; };
  const at = holes.map(q => {
    const h = B.byId(q.id);
    const x = xOf(q.sta), y0 = h && h.elev != null ? yRel(h.elev) : 0;
    const off = `${fmt0(Math.abs(q.off))} ft${sideOf(q.off) ? " " + sideOf(q.off) : ""}`;
    // (a fence through named holes has every hole on its line: an offset of nothing is not said)
    const sub = lost.includes(q.id) ? NOT_LOADED : through ? staLabel(q.sta) : `${staLabel(q.sta)} · ${off}`;
    // the column as drawn: its class band to its sample boxes, the collar down to the hole's foot
    const col: Box | null = h && h.elev != null ? { x0: x - HALF - 6, x1: x + STEMS[1] + 3, y0, y1: y0 + (h.depth || 0) * vppf } : null;
    const half = Math.max(wide(q.id, FS_ID), wide(sub, FS)) / 2;
    const over: Box = { x0: x - half, x1: x + half, y0: y0 - 22 - 0.8 * FS_ID, y1: y0 - 4 };
    return { q, x, y0, sub, col, over };
  });
  // a heading stands over its collar only where it lands on nothing: not a neighbour's column or its heading, nor the
  // air above a neighbour's collar (where that neighbour's leader would have to rise through it)
  const crowded = at.map((a, i) => a.over.x0 < left || a.over.x1 > right || groundTop(a.over.x0, a.over.x1) < a.y0 - 7 || at.some((b, j) => j !== i && (
    (b.col && hits(a.over, b.col, 0)) || beside(a.over, b.over) || (b.x > a.over.x0 - 3 && b.x < a.over.x1 + 3 && b.y0 >= a.over.y0))));
  const out: Head[] = new Array(at.length);
  // what is set so far: the words, and the leaders (a flag is not set on a leader, nor a leader through words; two
  // leaders may run together, as those of two holes a few feet apart along the line must)
  const placed: Box[] = [], poles: Box[] = [];
  at.forEach((a, i) => {
    if (crowded[i]) return;
    out[i] = { q: a.q, x: a.x, y0: a.y0, how: "over", says: "all", lift: 0, pole: null, texts: [
      { x: a.x, y: a.y0 - 22, s: a.q.id, size: FS_ID, anchor: "middle", id: true },
      { x: a.x, y: a.y0 - 8, s: a.sub, size: FS, anchor: "middle", id: false }] };
    placed.push(a.over);
  });
  const cols = at.map(a => a.col);
  /** The close holes whose flags are still to be set: the air above each one's collar is kept clear for its leader. */
  const todo = new Set<number>(at.map((_, i) => i).filter(i => crowded[i]));
  /** One flag: the lowest row at which it and its leader land on nothing, to one side of the leader. */
  const flag = (i: number, rest: string, side: 1 | -1, most: number): { k: number; box: Box; pole: Box; side: 1 | -1 } | null => {
    const a = at[i]!;
    const w = wide(a.q.id, FS_ID) + (rest ? 7 + wide(rest, FS) : 0);
    if (side > 0 ? a.x + 5 + w > right : a.x - 5 - w < left) return null;
    for (let k = 0; k <= most; k++) {
      const yb = a.y0 - 7 - k * FLAG_ROW;
      const box: Box = side > 0 ? { x0: a.x + 3, x1: a.x + 6 + w, y0: yb - 0.8 * FS_ID, y1: yb + 2.5 } : { x0: a.x - 6 - w, x1: a.x - 3, y0: yb - 0.8 * FS_ID, y1: yb + 2.5 };
      const pole: Box = { x0: a.x - 2, x1: a.x + 2, y0: box.y0, y1: a.y0 - 1 };
      if (cols.some((c, j) => j !== i && c && hits(box, c, 0))) continue;
      if (placed.some(o => beside(box, o) || hits(pole, o, 0)) || poles.some(o => hits(box, o, 0))) continue;
      if (groundTop(box.x0, box.x1) < yb - 1) continue;
      if ([...todo].some(j => j !== i && at[j]!.x > box.x0 - 3 && at[j]!.x < box.x1 + 3)) continue;
      return { k, box, pole, side };
    }
    return null;
  };
  const fly = (i: number, pref: 1 | -1): void => {
    const a = at[i]!, station = a.sub === NOT_LOADED ? NOT_LOADED : staLabel(a.q.sta), wId = wide(a.q.id, FS_ID);
    const other = (pref > 0 ? -1 : 1) as 1 | -1;
    let says: Head["says"] = "all", rest = a.sub;
    let got = flag(i, rest, pref, FLAG_MOST) ?? flag(i, rest, other, FLAG_MOST);
    if (!got && a.sub !== station) { says = "station"; rest = station; got = flag(i, rest, pref, FLAG_MOST) ?? flag(i, rest, other, FLAG_MOST); }
    if (!got) { says = "name"; rest = ""; got = flag(i, rest, pref, FLAG_MOST) ?? flag(i, rest, other, FLAG_MOST) ?? flag(i, rest, pref, 400) ?? flag(i, rest, other, 400); }
    // (nothing is in the way a long way up: this is only for a drawing too narrow to hold an id beside its own leader)
    got ??= { k: 0, side: 1, box: { x0: a.x + 3, x1: a.x + 6 + wId, y0: a.y0 - 7 - 0.8 * FS_ID, y1: a.y0 - 4.5 }, pole: { x0: a.x - 2, x1: a.x + 2, y0: a.y0 - 16, y1: a.y0 - 1 } };
    const yb = a.y0 - 7 - got.k * FLAG_ROW;
    // the id is beside the leader, whichever side the flag flies
    const texts: Head["texts"] = got.side > 0
      ? [{ x: a.x + 5, y: yb, s: a.q.id, size: FS_ID, anchor: null, id: true }]
      : [{ x: a.x - 5, y: yb, s: a.q.id, size: FS_ID, anchor: "end", id: true }];
    if (rest) texts.push(got.side > 0 ? { x: a.x + 5 + wId + 7, y: yb, s: rest, size: FS, anchor: null, id: false }
                                      : { x: a.x - 5 - wId - 7, y: yb, s: rest, size: FS, anchor: "end", id: false });
    out[i] = { q: a.q, x: a.x, y0: a.y0, how: "flag", says, lift: got.k, pole: got.box.y0, texts };
    placed.push(got.box);
    poles.push(got.pole);
    todo.delete(i);
  };
  // each run of close holes: its right half from the right, then its left half from the left
  for (let i = 0; i < at.length; i++) {
    if (!crowded[i]) continue;
    let j = i;
    while (j + 1 < at.length && crowded[j + 1]) j++;
    const mid = i + Math.floor((j - i + 1) / 2);
    for (let k = j; k >= mid; k--) fly(k, 1);
    for (let k = i; k < mid; k++) fly(k, -1);
    i = j;
  }
  return out;
}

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
  const xOf = (s: number): number => PADL + inset + s * hppf;
  // the headings are laid out first: the room they need above the plot is the top margin
  // (kept clear of the two axes' own headings in the top corners)
  const heads = headings(R.holes, B, R.ground, xOf, z => (R.zTop - z) * vppf, vppf, PADL - 2, W - PADR - 4, !!pr.through, f.lost);
  const headTop = Math.min(0, ...heads.flatMap(h => h.texts.map(t => t.y - 0.8 * t.size)));
  const PADT = Math.max(HEADROOM, Math.ceil(8 - headTop));
  const yOf = (z: number): number => PADT + (R.zTop - z) * vppf;
  const foot = PADT + drawH;
  const p: Part[] = [], defs: string[] = [], keyDefs: string[] = [];
  let band: Band = 0;
  const raw = (str: string): void => { p.push({ k: "raw", s: str, b: band }); };
  // a shape that can carry the words of a text left out
  const own = (str: string): Own => {
    const o: Own = { head: str.replace(/\/>$/, ""), notes: [] };
    p.push({ k: "own", o, b: band });
    return o;
  };
  // obstacles drawn inside a column (its USCS symbols), placed before anything
  const fixed: Box[] = [];
  const line = (x1: number, y1: number, x2: number, y2: number, col: string, w: number, dash: string | null = null, cls: string | null = null, at = ""): string =>
    `<line${cls ? ` class="${cls}"` : ""} x1="${x1.toFixed(1)}" y1="${y1.toFixed(1)}"`
    + ` x2="${x2.toFixed(1)}" y2="${y2.toFixed(1)}" stroke="${col}" stroke-width="${w || 1}"`
    + `${dash ? ` stroke-dasharray="${dash}"` : ""}${at}/>`;
  const text = (x: number, y: number, s: string, col: string, size: number, anchor: string | null, extra: string, pri: number, owner: Own | null): void => {
    p.push({ k: "text", t: { x, y, s, col, size, anchor, extra, pri, owner }, b: band });
  };
  const face = !!o.face;
  const plate = face ? EARTH.foot : C.plate;
  const HALO = ` stroke="${plate}" stroke-width="2.6" paint-order="stroke" stroke-linejoin="round"`;
  const gridInk = face ? EARTH.grid : C.grid;

  // ---- the elevation grid and the two elevation axes
  const stepFt = vppf >= 6 ? 5 : vppf >= 2.4 ? 10 : vppf >= 1 ? 25 : vppf >= 0.3 ? 50 : 100;
  for (let z = Math.ceil(R.zBot / stepFt) * stepFt; z <= R.zTop; z += stepFt) {
    const y = yOf(z);
    const g = own(line(PADL - 6, y, W - PADR + 6, y, gridInk, .6));
    text(PADL - 9, y + 3.5, fmt0(z), C.ax, FS, "end", "", PRI.elev, g);
    text(W - PADR + 9, y + 3.5, fmt0(z), C.ax, FS, null, "", PRI.elev, g);
  }
  // ---- the TEM model behind the section, when the fence asks for it
  let temNote: string | null = null, temScale: BackdropScale | null = null;
  if (pr.tem && o.backdrop) {
    const img = o.backdrop(R.ground, R.zTop, R.zBot);
    if (img && img.url) {
      raw(`<image class="fntem" href="${img.url}" x="${xOf(0).toFixed(1)}" y="${yOf(R.zTop).toFixed(1)}"`
        + ` width="${(xOf(total) - xOf(0)).toFixed(1)}" height="${(yOf(R.zBot) - yOf(R.zTop)).toFixed(1)}"`
        + ` preserveAspectRatio="none" opacity=".78" data-covered="${img.covered.toFixed(2)}"/>`);
      // (with its scale drawn under the section, the rule has nothing to add about it)
      if (img.scale) temScale = img.scale; else temNote = "TEM " + img.label.trim() + " behind";
    } else temNote = "outside the TEM survey";
  }
  // (each over its own axis, and set from the drawing's edge: the words are wider than the axis's numbers)
  text(6, 13, "Elev, ft", C.hd, FS, null, "", PRI.furn, null);
  text(W - 6, 13, "Elev, ft", C.hd, FS, "end", "", PRI.furn, null);

  // ---- the station axis along the bottom: a station no closer than its own words are wide
  band = 1;
  const yAx = foot + FOOT.axis;
  raw(line(PADL, yAx, W - PADR, yAx, C.ax, 1));
  const staFit = [25, 50, 100, 200, 500, 1000, 2000, 5000].find(s2 => s2 * hppf >= 46) ?? 10000;
  const staStep = Math.max(staFit, total > 4000 ? 500 : total > 1600 ? 200 : total > 700 ? 100 : total > 240 ? 50 : 25);
  // (the end of the line is a station worth saying: a round one that would crowd it is a tick without its words)
  const endSta = total % staStep > staStep * 0.35;
  for (let s = 0; s <= total + 1e-6; s += staStep) {
    const tk = own(line(xOf(s), yAx, xOf(s), yAx + 4, C.ax, 1));
    if (endSta && (total - s) * hppf < wide(staLabel(total), FS) + 10) { tk.notes.push(staLabel(s)); continue; }
    text(xOf(s), foot + FOOT.staLab, staLabel(s), C.ax, FS, "middle", "", PRI.sta, tk);
  }
  if (endSta) {
    const tk = own(line(xOf(total), yAx, xOf(total), yAx + 4, C.ax, 1));
    text(xOf(total), foot + FOOT.staLab, staLabel(total), C.ax, FS, "middle", "", PRI.staEnd, tk);
  }
  band = 0;

  // ---- the class bands, one filled polygon per class per span; a band that
  // stops at a hole's own bottom carries a dashed base
  const spans: { a: Projected; b: Projected; co: Correlation }[] = [];
  for (let i = 0; i + 1 < R.holes.length; i++) {
    const a = R.holes[i]!, b = R.holes[i + 1]!;
    const co = spanCorrelation(B.byId(a.id), B.byId(b.id));
    if (!co) continue;
    spans.push({ a, b, co });
  }
  // (what is over the ground is air: the straight line between two collars is not the ground, and a band is not drawn above it)
  let sky = "";
  {
    const runs: XY[][] = [];
    let run: XY[] = [];
    for (const g of R.ground) { if (isFinite(g.z)) run.push([xOf(g.sta), yOf(g.z)]); else if (run.length) { runs.push(run); run = []; } }
    if (run.length) runs.push(run);
    const low = foot + 2, whole = runs.length === 1 && R.ground.every(g => isFinite(g.z));
    // where a stretch of the line has no ground read under it, nothing says where the air ends: all of it is let through
    const d = whole ? `M${runs[0]!.map(q => q[0].toFixed(1) + " " + q[1].toFixed(1)).join("L")}L${(W - PADR + 6).toFixed(1)} ${runs[0]![runs[0]!.length - 1]![1].toFixed(1)}V${low.toFixed(1)}H${(PADL - 6).toFixed(1)}V${runs[0]![0]![1].toFixed(1)}Z` : "";
    if (d) {
      defs.push(`<clipPath id="fnunder"><path d="${d}"/></clipPath>`);
      sky = ` clip-path="url(#fnunder)"`;
      if (!face) raw(`<path class="fnbody" d="${d}" fill="${C.hd}" fill-opacity=".06"/>`);
    }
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
        + ` fill="${col}" fill-opacity="${face ? (bd.cls === "bedrock" ? ".40" : ".46") : ".20"}"`
        + ` stroke="none"${sky}/>`);
      raw(line(xa, yOf(bd.a.top), xb, yOf(bd.b.top), col, 1.1, null, "fnbandedge", ` stroke-opacity=".55"${sky}`));
      raw(line(xa, yOf(bd.a.base), xb, yOf(bd.b.base), col, 1.1,
        bd.ended ? "3 4" : null, "fnbandedge",
        ` data-ended="${bd.ended ? 1 : 0}" stroke-opacity=".55"${sky}`));
      nBands++;
    }
    // the units inside a band, matched in order by USCS family
    for (const u of sp.co.units) {
      raw(line(xa, yOf(u.za), xb, yOf(u.zb), C.hd, u.sure ? 1 : .8,
        u.sure ? null : "2 3", "fnunit",
        ` data-cls="${esc(u.cls)}" data-sure="${u.sure ? 1 : 0}"`
        + ` data-uscs="${esc(u.uscs || "")}" stroke-opacity="${face ? ".6" : ".42"}"${sky}`));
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
        + ` stroke-opacity="${face ? ".8" : ".5"}"${sky}/>`);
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
      if (isLost(f, a) || isLost(f, b)) continue;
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
  const ticks = new Map<string, Own>();
  for (const q of R.holes) {
    const h = B.byId(q.id);
    if (!h) continue;
    const x = xOf(q.sta);
    // a hole whose log could not be read: where it is, and how far down nobody here can say
    if (isLost(f, q)) {
      ticks.set(q.id, own(line(x, yOf(h.elev), x, foot, C.hd, 1.2, "2 5", "fnlost", ` data-hole="${esc(q.id)}" data-sta="${q.sta.toFixed(2)}"`)));
      continue;
    }
    // the surveyed collar against the lidar: a disagreement is shown, not corrected
    if (h.elev != null) {
      const yz = yOf(h.elev);
      ticks.set(q.id, own(line(x - 7, yz, x + 7, yz, C.tick, 1.6, null, "fnelevtick",
        ` data-hole="${esc(q.id)}" data-elev="${h.elev}"`)));
    }
    // its core, where its own ground is on the one datum; N beside it, 0 to 50; and its horizons across it
    const yd = (ft: number): number => yOf(h.elev - ft), y0 = yd(0);
    const c = core(h, { x: x - HALF, w: HALF * 2, yOf: yd, fine: true, symbols: true, clear: HZ.flatMap(hz => hz.ft(h) ?? []) });
    for (const t of c.texts) fixed.push(boxOf(t.x, t.y, t.s, t.size, t.face, t.anchor));
    let stems = "", heads2 = "", stops = "";
    const [n0, n1] = [x + STEMS[0], x + STEMS[1]], quiet = face ? "#1E1710" : NIGHT.data;
    for (const s of h.spt) {
      if (s.n == null && !s.n_text) continue;
      const y = yd((s.top + s.base) / 2), full = s.refusal || s.n == null, xn = full ? n1 : n0 + (n1 - n0) * Math.min(1, s.n! / 50);
      stems += `M${n0.toFixed(1)} ${y.toFixed(1)}H${xn.toFixed(1)}`;
      if (full) stops += `M${xn.toFixed(1)} ${(y - 2.4).toFixed(1)}v4.8`; else heads2 += `M${xn.toFixed(1)} ${y.toFixed(1)}h.01`;
    }
    const across = HZ.flatMap(hz => { const ft = hz.ft(h); if (ft == null) return []; const y = yd(ft).toFixed(1), d = `M${(x - HALF - 6).toFixed(1)} ${y}H${(x + HALF + 3).toFixed(1)}`; return [`<path class="fnhz" data-hz="${hz.key}" data-ft="${ft}" d="${d}" stroke="#1B1611" stroke-opacity=".8" stroke-width="${hz.w + 2}" fill="none"/><path d="${d}" stroke="${hzColor(hz.tone)}" stroke-width="${hz.w + 0.2}" fill="none"/>`]; }).join("");
    raw(`<g class="fncol" data-hole="${esc(q.id)}" data-y0="${y0.toFixed(2)}"`
      + ` data-elev="${h.elev == null ? "" : h.elev}" data-sta="${q.sta.toFixed(2)}"`
      + ` data-off="${q.off.toFixed(2)}">`
      // (the core is set off from what is drawn behind it)
      + `<rect x="${(x - HALF - 7).toFixed(1)}" y="${y0.toFixed(1)}" width="${HALF * 2 + 9}" height="${(yd(h.depth) - y0 + 1).toFixed(1)}" fill="${plate}" fill-opacity="${face ? ".35" : ".75"}"/>`
      + c.g
      + `<path d="M${n0.toFixed(1)} ${y0.toFixed(1)}V${yd(h.depth).toFixed(1)}" stroke="${quiet}" stroke-opacity=".3" fill="none"/><path class="fnn" d="${stems}" stroke="${quiet}" stroke-opacity=".6" fill="none"/><path d="${stops}" stroke="${quiet}" stroke-width="1.4" fill="none"/><path d="${heads2}" stroke="${quiet}" stroke-width="3.6" stroke-linecap="round" fill="none"/>`
      + across + `</g>`);
  }
  // ---- the headings, over the columns: a leader first where one was moved off its collar
  for (const hd of heads) {
    if (hd.pole != null)
      raw(line(hd.x, PADT + hd.y0 - 1, hd.x, PADT + hd.pole, C.hd, .9, null, "fnlead", ` data-hole="${esc(hd.q.id)}"`));
    for (const t of hd.texts)
      text(t.x, PADT + t.y, t.s, t.id ? C.ink : C.hd, t.size, t.anchor,
        ` class="fnhead" data-hole="${esc(hd.q.id)}"` + (t.id ? ' font-weight="700"' : "") + HALO, PRI.head, ticks.get(hd.q.id) ?? null);
  }

  // ---- the true hole-to-hole distance, once per span: on a second row where it would meet the one before
  band = 1;
  let spanRows = 0;
  {
    const rows: Box[][] = [[], []];
    for (const sp of spans) {
      const d = Math.hypot(sp.a.x - sp.b.x, sp.a.y - sp.b.y);
      const xm = (xOf(sp.a.sta) + xOf(sp.b.sta)) / 2, words = `${fmt0(d)} ft`;
      const x0 = xOf(sp.a.sta), x1 = xOf(sp.b.sta), half = wide(words, FS) / 2 + 7, yr = foot + FOOT.spanRule;
      if (x1 - x0 > half * 2 + 8) raw(`<path d="M${x0.toFixed(1)} ${yr - 3.5}v7M${x0.toFixed(1)} ${yr}H${(xm - half).toFixed(1)}M${(xm + half).toFixed(1)} ${yr}H${x1.toFixed(1)}M${x1.toFixed(1)} ${yr - 3.5}v7" stroke="${NIGHT.rule2}" fill="none"/>`);
      const rule = own(line(x0 + 4, yr, x0 + 4, yr, C.grid, 1));
      const boxAt = (k: number): Box => textBox(xm, foot + FOOT.span + k * FOOT.spanLine, words, FS, "middle");
      const k = rows[0]!.some(b => hits(b, boxAt(0), -3)) && !rows[1]!.some(b => hits(b, boxAt(1), -3)) ? 1 : 0;
      rows[k]!.push(boxAt(k));
      spanRows = Math.max(spanRows, k + 1);
      text(xm, foot + FOOT.span + k * FOOT.spanLine, words, C.hd, FS, "middle", ` class="fnspan"`
        + ` data-a="${esc(sp.a.id)}" data-b="${esc(sp.b.id)}" data-ft="${d.toFixed(1)}"`, PRI.span, rule);
    }
  }
  // the axis band ends under what it holds, and the keys begin there
  const cutAxis = Math.round(foot + 5);
  const cutKey = Math.round(foot + (spanRows ? FOOT.span + (spanRows - 1) * FOOT.spanLine + 8 : FOOT.staLab + 8));
  band = 2;
  let y = cutKey + 16;
  const RIGHT = W - PADR;
  /** Key entries set along a row, each as wide as it is, onto another row where the drawing is too narrow. */
  const flow = (items: { w: number; put: (x: number, y: number) => void }[]): void => {
    let x = PADL;
    for (const it of items) {
      if (x > PADL && x + it.w > RIGHT) { x = PADL; y += FOOT.row; }
      it.put(x, y);
      x += it.w + 20;
    }
    if (items.length) y += FOOT.row;
  };

  // ---- the scale bar: both scales, because a fence is exaggerated
  {
    const barFt = staStep, barPx = barFt * hppf;
    const words = `${fmt0(barFt)} ft horizontal`;
    const scales = `${ve}× vertical exaggeration · 1 in = ${fmt0(96 / hppf)} ft H · 1 in = ${fmt0(96 / vppf)} ft V`;
    const bar = own(line(PADL, y - 3, PADL + barPx, y - 3, C.ax, 2));
    raw(line(PADL, y - 6, PADL, y, C.ax, 2));
    raw(line(PADL + barPx, y - 6, PADL + barPx, y, C.ax, 2));
    text(PADL + barPx + 8, y, words, C.ax, FS, null, "", PRI.barFt, bar);
    // the two scales in words: at the right of the bar's row where there is room, else on a row of their own
    if (PADL + barPx + 8 + wide(words, FS) + 18 + wide(scales, FS) <= RIGHT) text(RIGHT, y, scales, C.ax, FS, "end", "", PRI.furn, bar);
    else { y += FOOT.row; text(PADL, y, scales, C.ax, FS, null, "", PRI.furn, bar); }
    y += FOOT.row;
  }

  // ---- the keys: what is on the drawing, and nothing that is not. A fence with no boring has no class and no
  // horizon to explain; a horizon no hole on it states is said to be none.
  if (R.holes.length) {
    // (the classes, then the horizons: on one row where the drawing is wide enough for both)
    flow(CLASS_ORDER.map(cls => ({
      w: 22 + wide(classWord(cls), FS),
      put: (x: number, yy: number) => {
        raw(`<rect x="${x}" y="${(yy - 8).toFixed(1)}" width="16" height="8"`
          + ` fill="${classColor(cls)}" fill-opacity=".5" stroke="${classColor(cls)}"`
          + ` stroke-width=".8"/>`);
        text(x + 22, yy, classWord(cls), C.ax, FS, null, "", PRI.furn, null);
      },
    })).concat(HZ.map(hz => {
      const stated = R.holes.some(q => horizonZ(hz, B.byId(q.id)) != null);
      const words = hz.label + (stated ? "" : " — none");
      return {
        w: 24 + wide(words, FS),
        put: (x: number, yy: number) => {
          const k = own(line(x, yy - 3.5, x + 18, yy - 3.5, hzColor(hz.tone), hz.w, hz.dash || ""));
          text(x + 24, yy, words, C.ax, FS, null, ` class="fnkey" data-hz="${hz.key}"`, PRI.furn, k);
        },
      };
    })));
  }
  // ---- the TEM model's colours: a bar with its two ends and its middle, in the drawing
  if (temScale) {
    const sc = temScale, title = `TEM ${sc.what} behind`;
    const bx = PADL + wide(title, FS) + 12, bw = Math.max(90, Math.min(190, RIGHT - bx - 8 - wide(sc.unit, FS)));
    keyDefs.push(`<linearGradient id="fntemscale" x1="0" y1="0" x2="1" y2="0">`
      + sc.stops.map((c, i) => `<stop offset="${(i / Math.max(1, sc.stops.length - 1)).toFixed(3)}" stop-color="${c}"/>`).join("")
      + `</linearGradient>`);
    y += 2;
    text(PADL, y, title, C.ax, FS, null, "", PRI.furn, null);
    raw(`<rect class="fntemscale" x="${bx.toFixed(1)}" y="${(y - 8.5).toFixed(1)}" width="${bw.toFixed(1)}" height="9"`
      + ` fill="url(#fntemscale)" fill-opacity=".78" stroke="${C.ax}" stroke-width=".6"/>`);
    if (sc.unit && bx + bw + 8 + wide(sc.unit, FS) <= RIGHT) text(bx + bw + 8, y, sc.unit, C.ax, FS, null, "", PRI.furn, null);
    for (const [fx, anchor, words] of [[0, null, sc.ends[0]], [0.5, "middle", sc.mid], [1, "end", sc.ends[1]]] as const) {
      raw(line(bx + bw * fx, y + 0.5, bx + bw * fx, y + 4, C.ax, 1));
      text(bx + bw * fx, y + 15, words, C.ax, FS, anchor, ` class="fntemtick"`, PRI.furn, null);
    }
    y += 15 + FOOT.row;
  }
  // ---- the one `·` line that says what the drawing means, on as many lines as this width needs
  {
    const rule = (spans.length ? ["class bands correlated linearly between adjacent holes",
                                   "units matched by USCS family", "pinch-outs at mid-span"] : [])
      .concat(["lidar ground Jan 2024"], temNote ? [temNote] : [], f.lost ? [`${f.lost.join(", ")}: ${NOT_LOADED}, nothing joined across`] : []);
    const rows: string[] = [];
    for (const part of rule) {
      const last = rows[rows.length - 1];
      if (last !== undefined && wide(`${last} · ${part}`, FS) <= RIGHT - PADL) rows[rows.length - 1] = `${last} · ${part}`;
      else rows.push(part);
    }
    rows.forEach((r2, k) =>
      text(PADL, y + k * FOOT.noteLine, r2, C.ax, FS, null, ` class="fnnote"`, PRI.furn, null));
    y += (rows.length - 1) * FOOT.noteLine;
  }
  const H = Math.ceil(y + 12);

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
    // (the headings were laid out against each other and the columns already: they are what the rest gives way to)
    if (t.pri !== PRI.head && boxes.some(o2 => hits(o2, b))) { if (t.owner) t.owner.notes.push(t.s); left.push(t.s); continue; }
    boxes.push(b);
    kept.add(t);
  }
  const mark = (q: Part): string => {
    if (q.k === "raw") return q.s;
    if (q.k === "own") {
      const o2 = q.o;
      return o2.notes.length ? `${o2.head}><title>${esc(o2.notes.join(" · "))}</title></line>` : `${o2.head}/>`;
    }
    const t = q.t;
    if (!kept.has(t)) return "";
    return `<text x="${t.x.toFixed(1)}" y="${t.y.toFixed(1)}" fill="${face && t.extra.includes("fnhead") ? "#FFFFFF" : face ? "#2A2118" : t.col}" font-size="${t.size || FS}"${faceOf(t.s) === "sans" ? ` font-family="${SANS}"` : ""}`
      + `${t.anchor ? ` text-anchor="${t.anchor}"` : ""}${t.extra}>${esc(t.s)}</text>`;
  };
  if (face) defs.push(`<linearGradient id="fnearth" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${EARTH.top}"/><stop offset="1" stop-color="${EARTH.foot}"/></linearGradient>`);
  defs.push(CORE_DEFS);
  const TYPE = ` font-family="${MONO}"`;
  const paper = face
    // the earth runs from the top of the plot to its foot; the margins round it are the foot's colour
    ? `<rect x="0" y="0" width="${W}" height="${H}" fill="${EARTH.foot}"/><rect x="0" y="${PADT}" width="${W}" height="${drawH.toFixed(1)}" fill="url(#fnearth)"/>`
    : o.bg === false ? "" : `<rect x="0" y="0" width="${W}" height="${H}" fill="${o.bg || C.plate}"/>`;
  // (the patterns are the plot's, the TEM scale's colours the key's: each cut carries its own)
  const defsOf = (d: string[]): string => `<defs>${d.join("").replace(/<\/?defs>/g, "")}</defs>`;
  const cut = (cls: string, part: string, b: Band, y0: number, y1: number): string =>
    `<svg class="fnsvg ${cls}" data-part="${part}" viewBox="0 ${y0} ${W} ${y1 - y0}" width="${W}" height="${y1 - y0}"`
    + ` xmlns="http://www.w3.org/2000/svg"${b ? ` aria-hidden="true"` : ` role="img"`}${TYPE}>` + paper
    + (b === 0 ? defsOf(defs) : b === 2 && keyDefs.length ? defsOf(keyDefs) : "") + p.filter(q => q.b === b).map(mark).join("") + `</svg>`;

  const svg = `<svg class="fnsvg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}"`
    + ` xmlns="http://www.w3.org/2000/svg" role="img"${TYPE}>` + paper + defsOf(defs.concat(keyDefs))
    + p.map(mark).join("") + `</svg>`;
  return { svg, left, w: W, h: H, drawH, hppf, vppf, xOf, yOf,
           parts: { plot: cut("fnplot", "plot", 0, 0, cutAxis), axis: cut("fnaxis", "axis", 1, cutAxis, cutKey), key: cut("fnkey", "key", 2, cutKey, H) },
           cuts: [cutAxis, cutKey],
           zTop: R.zTop, zBot: R.zBot, total, links, holes: R.holes,
           bands: nBands, units: nUnits, pinch: nPinch, spans: spans.length,
           heads: heads.map(h => ({ id: h.q.id, how: h.how, says: h.says, lift: h.lift })),
           padTop: PADT, padBot: H - foot, padLeft: PADL, padRight: PADR };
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
  if (f.lost) rows.push(["Log not loaded", f.lost.join(", "), "nothing is joined to it, or across it"]);
  rows.push(["Class bands", `${bands} over ${f.lost ? joined(f) : Math.max(0, R.holes.length - 1)} spans`,
    "waste, native and bedrock, where both holes of a span state one"]);
  rows.push(["Units correlated", `${units}`,
    pinch ? `${pinch} pinch out at mid-span` : "none pinch out"]);
  rows.push(["Native contact", `${nat} of ${R.holes.length - (f.lost?.length ?? 0)} holes`]);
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
  let out = CSV_HEAD + (f.lost ? ",note" : "") + "\n";
  for (const q of R.holes) {
    const h = isLost(f, q) ? null : B.byId(q.id);
    const bd = bandsOf(h) || {};
    const bn = (k: BandCls): string => { const b = bd[k]; return b ? `${n(b.top)},${n(b.base)}` : ","; };
    out += `${q.sta.toFixed(2)},${staLabel(q.sta)},${q.id},${Math.abs(q.off).toFixed(2)},`
      + `${sideOf(q.off)},${n(gAt(q.sta))},${n(h ? h.elev : null)},`
      + `${n(horizonZ(HZ[0]!, h))},${n(horizonZ(HZ[1]!, h))},${n(horizonZ(HZ[2]!, h))},`
      + `${n(h ? h.depth : null)},${bn("waste")},${bn("native")},${bn("bedrock")}${f.lost ? `,${h ? "" : NOT_LOADED}` : ""}\n`;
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

/** The holes in runs with no lost one in them: what a line may be carried through. */
const runs = (f: Fence): Projected[][] => {
  const out: Projected[][] = [[]];
  for (const q of f.holes) if (isLost(f, q)) out.push([]); else out[out.length - 1]!.push(q);
  return out.filter(r => r.length);
};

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
    rock: ["FENCE-BEDROCK", classColor("bedrock")],
    water: ["FENCE-WATER", "#55C1FF"],
  };
  for (const hz of HZ) {
    const [ln, lc] = HL[hz.key]!;
    for (const some of runs(f)) {
      const pts: XY[] = [];
      for (const q of some) {
        const z = horizonZ(hz, B.byId(q.id));
        if (z != null) pts.push([q.sta, z]);
      }
      if (pts.length > 1) ents.push({ kind: "polyline", layer: lay(ln, lc), pts });
      else if (pts.length === 1) ents.push({ kind: "point", layer: lay(ln, lc), point: pts[0]! });
    }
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
  for (const some of runs(f)) {
    const nat = HZ[0]!;
    const have = some.filter(q => horizonZ(nat, B.byId(q.id)) != null);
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
    if (isLost(f, q)) { ents.push({ kind: "text", layer: name, point: [q.sta + 4, h.elev + 3], h: 4, text: `${q.id} - ${NOT_LOADED}` }); continue; }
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
