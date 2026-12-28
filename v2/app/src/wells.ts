// The wells and what has been read in them: the pack's two tables as they
// arrive (`g/gwater`, `g/gwchem`), what they say on a date, and two charts —
// a well's water through time, and anything measured in its water. No page in
// it: text in, markup out.
//
// Whatever is drawn is a reading. Nothing is filled in between two but the
// line that joins them; a dry well is a mark and not a level; a result under
// its limit is hollow, at the limit, and never counted over a level.

import { widthOf } from "./ink.ts";

/** A reading: day since 1970, depth to water below the casing's top, the water's elevation, dry, source, and — where it was measured from another point — that point's elevation. */
export type Reading = [number, number | null, number | null, 0 | 1, number, number?];
export type Well = { id: string; x: number; y: number; ground: number; toc?: number; depth?: number; top?: number; bot?: number; casing_in?: number; unit?: string; installed?: string; up?: number; notes?: string[]; levels: Reading[] };
export type Groundwater = {
  sources: string[]; wells: Well[]; rounds: [number, number][];
  /** The open waters whose level was read: by a gauge, `[day, elevation]`. */
  waters: { name: string; by: string; note: string; at?: [number, number]; dry?: number; levels: [number, number][]; /** What read them, where that is more than one thing: a level's own third number says which. */ bys?: string[] }[];
  known: { name: string; /** What it runs out through first: the lower pipe's invert. */ out?: number; levels: { day: number; z: number; by: string }[] } | null;
  /** The open waters as they are drawn. */
  open?: { name: string; ring: [number, number][] }[];
};
export type Analyte = { name: string; sym?: string; unit: string; group: string };
export type Sample = { site: string; day: number; how: string; dup?: true; station?: string; src: number; codes: string[] };
/** A result: sample, analyte, dissolved, value (a non-detect's is its limit), qualifier, non-detect, split. */
export type Result = [number, number, 0 | 1, number, string, 0 | 1, 0 | 1];
export type Ions = { site: string; station?: string; day: number; how: string; src: number; ca: number; mg: number; na: number; k: number; other: number; hco3: number; so4: number; cl: number; ph?: number; tds?: number; balance: number };
export type Chemistry = { sources: string[]; levels: Record<"site" | "mcl", { name: string; of: string; at: Record<string, number> }>; analytes: Analyte[]; samples: Sample[]; results: Result[]; ions: Ions[] };

const DAY = 86400000;
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/** A day as it is written: 29 Sep 2025. */
export const dayText = (d: number): string => { const t = new Date(d * DAY); return `${t.getUTCDate()} ${MONTHS[t.getUTCMonth()]} ${t.getUTCFullYear()}`; };
export const isoDay = (d: number): string => new Date(d * DAY).toISOString().slice(0, 10);
export const dayOf = (y: number, m = 1, d = 1): number => Date.UTC(y, m - 1, d) / DAY;
/** A round's days: 29 Sep – 2 Oct 2025; 9 Feb 2000. */
export function spanText(a: number, b: number): string {
  if (a === b) return dayText(a);
  const [p, q] = [new Date(a * DAY), new Date(b * DAY)];
  const y = p.getUTCFullYear() === q.getUTCFullYear(), m = y && p.getUTCMonth() === q.getUTCMonth();
  return `${p.getUTCDate()}${m ? "" : ` ${MONTHS[p.getUTCMonth()]}`}${y ? "" : ` ${p.getUTCFullYear()}`} – ${dayText(b)}`;
}
export const ft = (v: number, dp = 1): string => v.toLocaleString("en-US", { minimumFractionDigits: dp, maximumFractionDigits: dp });
/** A concentration as it was reported: every figure it has, and thousands marked. */
export const conc = (v: number): string => (Math.abs(v) >= 1000 ? v.toLocaleString("en-US", { maximumFractionDigits: 1 }) : String(v));
const esc = (s: string) => s.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

/** Days either side of a date in which a well's reading still says how its water stood. */
export const NEAR_DAYS = 120;
/** The water in a well about a date: the last reading with a level of the round (`from` to `to`), or the nearest within `NEAR_DAYS`. */
export function levelAbout(w: Well, from: number, to: number, near = NEAR_DAYS): { z: number; day: number } | null {
  let best: { z: number; day: number } | null = null, gap = Infinity;
  for (const l of w.levels) {
    if (l[2] === null) continue;
    const g = l[0] < from ? from - l[0] : l[0] > to ? l[0] - to : 0;
    // (of two in the round itself, the later)
    if (g <= near && (g < gap || (g === gap && g === 0))) { best = { z: l[2], day: l[0] }; gap = g; }
  }
  return best;
}

/** How high the water of the whole site stands on each of some spans of days, against what is usual: the median over the
 *  wells read then of how far each stands over its own median, feet. */
export function standing(wells: Well[], spans: [number, number][]): (number | null)[] {
  const med = (a: number[]) => { const s = [...a].sort((p, q) => p - q), n = s.length; return n ? (s[(n - 1) >> 1]! + s[n >> 1]!) / 2 : null; };
  const usual = wells.map(w => med(w.levels.flatMap(l => (l[2] === null ? [] : [l[2]]))));
  return spans.map(([a, b]) => med(wells.flatMap((w, i) => { const l = levelAbout(w, a, b, 0); return l && usual[i] !== null && w.levels.length >= 8 ? [l.z - usual[i]!] : []; })));
}

// ------------------------------------------------------------ the hydrograph

// The well and its water are ONE drawing on ONE elevation axis: the pipe at the
// left, from its cap to its foot, and the water that has stood in it through
// the years beside it, so that a level on the chart is that height in the pipe.
// A deep well whose water moves a few feet would be all pipe, so the axis is
// drawn out where the water is and drawn in over and under it: each stretch
// that is drawn in is marked on the pipe with a break, as a draughtsman marks
// one, and no number is set in it but the depths that are in it.
export const HYDRO = { w: 356, h: 288, l: 130, r: 8, t: 20, b: 26 };
/** Where a tick's words are set: under it, and never off the drawing's own edge. */
const mid = (x: number, words: string, w: number): string => { const half = widthOf(words, 11, "mono") / 2; return Math.max(half, Math.min(w - half, x)).toFixed(1); };
/** A gap in the readings longer than this is a gap in the line, days. */
const GAP = 500;

/** A water to read a well's against: its levels through time, `[day, elevation]`. */
export type Beside = { name: string; key: string; pts: [number, number][] };
/** The levels of the site's waters over some days, thinned to what a chart can show: a month's middle one. */
export function besides(gw: Groundwater, d0: number, d1: number): Beside[] {
  return gw.waters.filter(w => w.name === "Herman Impoundment" || w.name === "Clear Lake").map(w => {
    const all: [number, number][] = [...w.levels, ...(gw.known?.name === w.name ? gw.known.levels.map(l => [l.day, l.z] as [number, number]) : [])].filter(p => p[0] >= d0 - 40 && p[0] <= d1 + 40).sort((a, b) => a[0] - b[0]);
    const by = new Map<number, [number, number][]>();
    for (const p of all) { const m = Math.floor(p[0] / 30.44); const q = by.get(m); if (q) q.push(p); else by.set(m, [p]); }
    return { name: w.name === "Clear Lake" ? "Clear Lake" : "impoundment", key: w.name === "Clear Lake" ? "lake" : "hi", pts: [...by.values()].map(q => q[q.length >> 1]!) };
  }).filter(b => b.pts.length > 0);
}

export type HydroGeom = { x(d: number): number; y(z: number): number; Y(z: number): number; d0: number; d1: number; z0: number; z1: number; Z0: number; Z1: number;
  /** The plot's own top and foot, px; and whether the axis is drawn in over it, and under it. */ top: number; foot: number; over: boolean; under: boolean };
/** Where the chart puts things. `x` and `y` are the plot's, whose heights are the water's own range; `Y` is the same axis, the whole of the well's height: over and under the plot, where that is much, drawn in. */
export function hydroGeom(w: Well, about: number[] = [], span: [number, number] | null = null): HydroGeom | null {
  const got = w.levels.filter(l => l[2] !== null);
  const foot = w.ground - Math.max(w.depth ?? 0, w.bot ?? 0);
  if (!w.levels.length) return null;
  const zs = got.map(l => l[2]!);
  // a well that has only ever been dry is drawn about the foot of its screen
  let lo = zs.length ? Math.min(...zs) : foot, hi = zs.length ? Math.max(...zs) : foot + 4;
  // a level given to compare with is taken in where it is near enough not to flatten the well's own
  const room = Math.max(8, (hi - lo) * 0.9), [low, high] = [lo, hi];
  for (const z of about) if (z > high && z - high < room) hi = Math.max(hi, z); else if (z < low && low - z < room) lo = Math.min(lo, z);
  const pad = Math.max((hi - lo) * 0.09, 0.6);
  const [z0, z1] = [lo - pad, hi + pad];
  const days = w.levels.map(l => l[0]);
  let [d0, d1] = [Math.min(...days), Math.max(...days)];
  if (span) [d0, d1] = span;
  if (d1 - d0 < 60) { d0 -= 30; d1 += 30; }
  const { w: W, h: H, l, r, t, b } = HYDRO;
  const head = Math.max(w.toc ?? w.ground, w.ground);
  const Z0 = Math.min(foot, z0), Z1 = Math.max(head, z1), all = H - t - b;
  // the most a stretch over or under the plot is given; one that needs less at the plot's own scale has what it needs, and no break
  const most = 62;
  let [a, c] = [0, 0];
  for (let k = 0; k < 40; k++) { const px = (all - a - c) / (z1 - z0); a = Math.min(most, (Z1 - z1) * px); c = Math.min(most, (z0 - Z0) * px); }
  const top = t + a, end = H - b - c, px = (end - top) / (z1 - z0);
  const y = (z: number) => top + (z1 - z) * px;
  return {
    d0, d1, z0, z1, Z0, Z1, top, foot: end, over: (Z1 - z1) * px > a + 0.5, under: (z0 - Z0) * px > c + 0.5,
    x: d => l + ((d - d0) / (d1 - d0)) * (W - l - r),
    y,
    Y: z => (z > z1 ? t + ((Z1 - z) / (Z1 - z1)) * a : z < z0 ? end + ((z0 - z) / (z0 - Z0)) * c : y(z)),
  };
}

/** Round numbers between two, `n` or so of them. */
export function ticks(lo: number, hi: number, n: number): number[] {
  const raw = (hi - lo) / n, mag = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 5, 10].map(m => m * mag).find(s => (hi - lo) / s <= n + 0.5) ?? 10 * mag;
  const out: number[] = [];
  for (let v = Math.ceil(lo / step - 1e-9) * step; v <= hi + 1e-9; v += step) out.push(Math.abs(v) < step * 1e-6 ? 0 : v);
  return out;
}
/** Years to mark along a time axis: every one, second, fifth or tenth. */
export function yearTicks(d0: number, d1: number, n = 6): number[] {
  const [a, b] = [new Date(d0 * DAY).getUTCFullYear(), new Date(d1 * DAY).getUTCFullYear()];
  const step = [1, 2, 5, 10, 20].find(s => (b - a) / s <= n) ?? 50;
  const out: number[] = [];
  for (let y = Math.ceil(a / step) * step; y <= b; y += step) if (dayOf(y) >= d0 && dayOf(y) <= d1) out.push(y);
  return out;
}

/** The well at the chart's left, on the chart's own axis: the ground, the pipe with its cap, its screen, the water in it as last read, and how far that has moved. */
function pipe(w: Well, g: HydroGeom): string {
  const x = 64, R = 8, foot = w.ground - Math.max(w.depth ?? 0, w.bot ?? 0), head = Math.max(w.toc ?? w.ground, w.ground);
  const n = (v: number) => v.toFixed(1), Y = (z: number) => n(g.Y(z)), W = x + R, base = HYDRO.h - HYDRO.b;
  const [yg, yh, yf] = [g.Y(w.ground), g.Y(head), g.Y(foot)];
  // the ground it is in, darker down, and its surface
  let s = `<defs><linearGradient id="wsoil" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#6E5C46"/><stop offset="1" stop-color="#2B2620"/></linearGradient></defs>`;
  s += `<path class="soil" fill="url(#wsoil)" d="M36 ${n(yg)}H${W + 20}V${n(base)}H36Z"/><path class="grd" d="M36 ${n(yg)}H${W + 20}"><title>ground ${ft(w.ground)} ft</title></path>`;
  // the pipe: a dark bore, its two walls, a cap over it
  s += `<path class="bore" d="M${x - R} ${n(yh)}V${n(yf)}H${W}V${n(yh)}Z"/>`;
  const zs = w.levels.flatMap(l => (l[2] === null ? [] : [l[2]])), last = zs[zs.length - 1];
  if (last !== undefined && last > foot) s += `<rect class="wat" x="${x - R + 1.5}" y="${Y(last)}" width="${R * 2 - 3}" height="${n(yf - g.Y(last))}"/><path class="top" d="M${x - R + 1.5} ${Y(last)}h${R * 2 - 3}"/>`;
  s += `<path class="case" d="M${x - R} ${n(yh)}V${n(yf)}M${W} ${n(yh)}V${n(yf)}"/><path class="cap" d="M${x - R - 2.5} ${n(yh)}h${R * 2 + 5}"/><path class="case" d="M${x - R} ${n(yf)}h${R * 2}"/>`;
  if (w.top !== undefined && w.bot !== undefined) {
    const [a, b] = [g.Y(w.ground - w.top), g.Y(w.ground - w.bot)];
    let slots = "";
    for (let y = a + 2; y < b - 1; y += 3.4) slots += `M${x - R - 1.5} ${n(y)}h6M${W + 1.5} ${n(y)}h-6`;
    s += `<g class="scr"><path d="M${x - R - 1.5} ${n(a)}V${n(b)}M${W + 1.5} ${n(a)}V${n(b)}"/><path class="slot" d="${slots}"/><title>screen ${ft(w.ground - w.top)} to ${ft(w.ground - w.bot)} ft</title></g>`;
  }
  // how far its water has moved, beside it
  if (zs.length > 1) { const [lo, hi] = [Math.min(...zs), Math.max(...zs)]; s += `<path class="wrng" d="M${W + 8} ${Y(hi)}V${Y(lo)}M${W + 5} ${Y(hi)}h6M${W + 5} ${Y(lo)}h6"><title>its water has stood from ${ft(lo)} to ${ft(hi)} ft</title></path>`; }
  // where the axis is drawn in, the pipe and the ground are broken
  const snap = (y: number) => `<g class="snap"><path class="gap" d="M32 ${n(y + 3)}l8-6 8 6 8-6 8 6 8-6 8 6 8-6 6 4.5"/><path d="M32 ${n(y + 0.5)}l8-6 8 6 8-6 8 6 8-6 8 6 8-6 6 4.5M32 ${n(y + 5.5)}l8-6 8 6 8-6 8 6 8-6 8 6 8-6 6 4.5"/></g>`;
  const clear = (a: number, b: number) => { // the middle of a drawn-in stretch, kept off the ground's line and the screen's ends
    const no = [yg, ...(w.top === undefined ? [] : [g.Y(w.ground - w.top)]), ...(w.bot === undefined ? [] : [g.Y(w.ground - w.bot)])];
    let best = (a + b) / 2, room = -1;
    for (let y = a + 9; y <= b - 9; y += 1) { const q = Math.min(...no.map(v => Math.abs(v - y)), 14) - Math.abs(y - (a + b) / 2) * 0.02; if (q > room) { room = q; best = y; } }
    return best;
  };
  if (g.over) s += snap(clear(Math.max(yg, HYDRO.t), g.top));
  if (g.under) s += snap(clear(g.foot, base));
  // its depths, feet below ground, at its left
  const said: [number, string][] = [[w.ground, "0"]];
  if (w.top !== undefined && w.bot !== undefined) said.push([w.ground - w.top, ft(w.top, w.top % 1 ? 1 : 0)], [w.ground - w.bot, ft(w.bot, w.bot % 1 ? 1 : 0)]);
  else said.push([foot, ft(w.ground - foot, 0)]);
  let at = -99;
  for (const [z, t] of said) if (g.Y(z) - at > 11) { s += `<text class="d" x="34" y="${n(g.Y(z) + 4)}" text-anchor="end">${t}</text>`; at = g.Y(z); }
  return s;
}

/** The elevations of the waters beside a well its chart is asked to take in: the lowest and the highest of each. */
export const aboutOf = (beside: Beside[]): number[] => beside.flatMap(b => { const z = b.pts.map(p => p[1]); return [Math.min(...z), Math.max(...z)]; });

/** A well's water through time. `beside`: the waters to read it against. `at`: the date looked at. `span`: the days across, where another chart's are to be kept to. The cursor is the `.c` group. */
export function hydrograph(w: Well, beside: Beside[] = [], at: number | null = null, span: [number, number] | null = null): string {
  const g = hydroGeom(w, aboutOf(beside), span);
  if (!g) return "";
  const { w: W, h: H, l, r } = HYDRO, [t, low] = [g.top, g.foot];
  const [x, y] = [(d: number) => g.x(d).toFixed(1), (z: number) => g.y(z).toFixed(1)];
  const inY = (z: number) => z > g.z0 && z < g.z1;
  let s = pipe(w, g);
  // the springs, when the water is up: a band each, where a year has the width for one
  if ((g.x(g.d0 + 365) - g.x(g.d0)) >= 7) for (let yr = new Date(g.d0 * DAY).getUTCFullYear(); dayOf(yr, 3) < g.d1; yr++) {
    const [p, q] = [Math.max(g.d0, dayOf(yr, 3)), Math.min(g.d1, dayOf(yr, 7))];
    if (q > p) s += `<rect class="spring" x="${x(p)}" y="${t.toFixed(1)}" width="${(g.x(q) - g.x(p)).toFixed(1)}" height="${(low - t).toFixed(1)}"/>`;
  }
  // the screen, where the water has been in it: a band across the plot
  if (w.top !== undefined && w.bot !== undefined) {
    const [a, c] = [Math.min(g.z1, w.ground - w.top), Math.max(g.z0, w.ground - w.bot)];
    if (a > c) s += `<rect class="band" x="${l}" y="${y(a)}" width="${W - l - r}" height="${(g.y(c) - g.y(a)).toFixed(1)}"/>`;
  }
  for (const v of ticks(g.z0, g.z1, 5)) s += `<line class="g" x1="${l}" x2="${W - r}" y1="${y(v)}" y2="${y(v)}"/><text class="z" x="${l - 5}" y="${(g.y(v) + 4).toFixed(1)}" text-anchor="end">${ft(v, 0)}</text>`;
  for (const yr of yearTicks(g.d0, g.d1, 5)) s += `<line class="tk" x1="${x(dayOf(yr))}" x2="${x(dayOf(yr))}" y1="${low.toFixed(1)}" y2="${(low + 4).toFixed(1)}"/><text x="${mid(g.x(dayOf(yr)), `${yr}`, W)}" y="${(low + 17).toFixed(1)}" text-anchor="middle">${yr}</text>`;
  if (inY(w.ground)) s += `<line class="grd" x1="${l}" x2="${W - r}" y1="${y(w.ground)}" y2="${y(w.ground)}"/>`;
  // the waters beside it, each its own line, broken where it was not read for half a year; named where there is room
  const names: { y: number; s: string; c: string }[] = inY(w.ground) ? [{ y: g.y(w.ground) - 5, s: "ground", c: "gn" }] : [];
  for (const q of beside) {
    let d = "", last = -1e9, end: [number, number] | null = null;
    for (const p of q.pts) {
      if (p[0] < g.d0 || p[0] > g.d1 || !inY(p[1])) { last = -1e9; continue; }
      d += `${p[0] - last > 190 ? "M" : "L"}${x(p[0])} ${y(p[1])}`;
      // (one reading alone is a dot: a line of no length with round ends)
      if (p[0] - last > 190) d += "h0.01";
      last = p[0];
      end = p;
    }
    if (!end) continue;
    s += `<path class="ref ${q.key}" d="${d}"/>`;
    // (its name stands clear of all of it at that end of the chart, not only of its last reading)
    const near = q.pts.filter(p => p[0] <= g.d1 && p[0] > g.d1 - (g.d1 - g.d0) * 0.3 && inY(p[1])).map(p => g.y(p[1]));
    names.push({ y: Math.min(g.y(end[1]), ...near) - 6, s: q.name, c: `rf ${q.key}` });
  }
  const placed: number[] = [];
  for (const n of names) {
    // over its line, else under it, else a line further up or down
    const want = [n.y, n.y + 20, n.y - 13, n.y + 33, n.y - 26].find(v => v > t + 9 && v < low - 3 && placed.every(p => Math.abs(p - v) >= 13));
    if (want === undefined) continue;
    placed.push(want);
    s += `<text class="${n.c}" x="${W - r - 2}" y="${want.toFixed(1)}" text-anchor="end">${esc(n.s)}</text>`;
  }
  if (at !== null && at >= g.d0 && at <= g.d1) s += `<line class="now" x1="${x(at)}" x2="${x(at)}" y1="${t.toFixed(1)}" y2="${low.toFixed(1)}"/>`;
  // the line joins readings, and stops where there are none for a year or two
  let d = "", last = -1e9;
  for (const q of w.levels) {
    if (q[2] === null) { if (q[3]) last = -1e9; continue; }
    d += `${q[0] - last > GAP ? "M" : "L"}${x(q[0])} ${y(q[2])}`;
    last = q[0];
  }
  s += `<path class="ln" d="${d}"/>`;
  const got = w.levels.filter(q => q[2] !== null), newest = got[got.length - 1];
  for (const q of w.levels) {
    if (q[2] !== null) s += `<circle class="pt" cx="${x(q[0])}" cy="${y(q[2])}" r="${w.levels.length > 60 ? 1.4 : 2}"/>`;
    else if (q[3]) s += `<path class="dry" d="M${(g.x(q[0]) - 3).toFixed(1)} ${(low - 7).toFixed(1)}h6l-3 5z"><title>${dayText(q[0])} · dry</title></path>`;
  }
  // its last level, from the pipe over to its last reading: one height
  if (newest) s += `<circle class="new" cx="${x(newest[0])}" cy="${y(newest[2]!)}" r="3.4"/><path class="same" d="M80 ${y(newest[2]!)}H${(g.x(newest[0]) - 5).toFixed(1)}"/>`;
  const zs = got.map(q => q[2]!);
  const said = zs.length ? `${zs.length} levels, ${ft(Math.min(...zs))} to ${ft(Math.max(...zs))} ft` : "never read with water in it";
  return `<svg viewBox="0 0 ${W} ${H}" role="img" tabindex="0" aria-label="${esc(`Water in ${w.id}, ${dayText(g.d0)} to ${dayText(g.d1)}: ${said}`)}">${s}<line class="ax" x1="${l}" x2="${W - r}" y1="${low.toFixed(1)}" y2="${low.toFixed(1)}"/><line class="also" y1="${t.toFixed(1)}" y2="${low.toFixed(1)}" visibility="hidden"/><g class="c" visibility="hidden"><line y1="${t.toFixed(1)}" y2="${low.toFixed(1)}"/><circle r="3.6"/></g></svg>`;
}

/** An open water's level through time: its gauge's readings, and what else measured it, a ring each. */
export function levelChart(name: string, gauge: [number, number][], measured: { day: number; z: number; by: string }[], at: number | null = null): { svg: string; x(d: number): number; y(z: number): number } | null {
  const all = [...gauge.map(p => ({ d: p[0], z: p[1] })), ...measured.map(m => ({ d: m.day, z: m.z }))].sort((a, b) => a.d - b.d);
  if (all.length < 2) return null;
  const { w, h, r, t, b } = TREND, l = 46;
  const zs = all.map(p => p.z), pad = Math.max(0.4, (Math.max(...zs) - Math.min(...zs)) * 0.08), [z0, z1] = [Math.min(...zs) - pad, Math.max(...zs) + pad], [d0, d1] = [all[0]!.d, all[all.length - 1]!.d];
  const x = (d: number) => l + ((d - d0) / (d1 - d0)) * (w - l - r), y = (z: number) => t + (1 - (z - z0) / (z1 - z0)) * (h - t - b);
  let s = "";
  for (const v of ticks(z0, z1, 4)) s += `<line class="g" x1="${l}" x2="${w - r}" y1="${y(v).toFixed(1)}" y2="${y(v).toFixed(1)}"/><text x="${l - 6}" y="${(y(v) + 4).toFixed(1)}" text-anchor="end">${ft(v, 0)}</text>`;
  for (const yr of yearTicks(d0, d1)) s += `<line class="tk" x1="${x(dayOf(yr)).toFixed(1)}" x2="${x(dayOf(yr)).toFixed(1)}" y1="${h - b}" y2="${h - b + 4}"/><text x="${mid(x(dayOf(yr)), `${yr}`, w)}" y="${h - b + 17}" text-anchor="middle">${yr}</text>`;
  if (at !== null && at >= d0 && at <= d1) s += `<line class="now" x1="${x(at).toFixed(1)}" x2="${x(at).toFixed(1)}" y1="${t}" y2="${h - b}"/>`;
  // a gauge read daily has more readings than the chart has places: the lowest and the highest of each place are drawn
  let d = "", last = -1e9;
  if (gauge.length > 1200) {
    const by = new Map<number, [number, number, number]>();
    for (const [q, z] of gauge) { const k = Math.round(x(q) * 1.5), o = by.get(k); if (o) { o[0] = Math.min(o[0], z); o[1] = Math.max(o[1], z); o[2] = q; } else by.set(k, [z, z, q]); }
    for (const [k, [a, c, q]] of by) { d += `${q - last > GAP ? "M" : "L"}${(k / 1.5).toFixed(1)} ${y(a).toFixed(1)}L${(k / 1.5).toFixed(1)} ${y(c).toFixed(1)}`; last = q; }
  } else for (const [q, z] of gauge) { d += `${q - last > GAP ? "M" : "L"}${x(q).toFixed(1)} ${y(z).toFixed(1)}`; last = q; }
  s += `<path class="ln" d="${d}"/>`;
  if (gauge.length <= 1200) for (const [q, z] of gauge) s += `<circle class="pt" cx="${x(q).toFixed(1)}" cy="${y(z).toFixed(1)}" r="1.7"/>`;
  for (const m of measured) s += `<circle class="srv" cx="${x(m.day).toFixed(1)}" cy="${y(m.z).toFixed(1)}" r="3.6"><title>${esc(`${ft(m.z, 2)} ft, ${m.by}`)}</title></circle>`;
  return { x, y, svg: `<svg viewBox="0 0 ${w} ${h}" role="img" tabindex="0" aria-label="${esc(`${name}: its level, ${dayText(d0)} to ${dayText(d1)}, ${ft(Math.min(...zs))} to ${ft(Math.max(...zs))} ft`)}">${s}<line class="ax" x1="${l}" x2="${w - r}" y1="${h - b}" y2="${h - b}"/><g class="c" visibility="hidden"><line y1="${t}" y2="${h - b}"/><circle r="3.4"/></g></svg>` };
}

/** A reading said: its day, its level, how far down, what it was measured by. */
export function readingText(w: Well, q: Reading, sources: string[]): string {
  const what = q[2] !== null ? `${ft(q[2], 2)} ft · ${ft(w.ground - q[2])} ft below ground` : q[3] ? "dry" : q[1] !== null ? `${ft(q[1], 2)} ft below the casing · casing not surveyed` : "visited, not read";
  return `${dayText(q[0])} · ${what} · ${sources[q[4]] ?? ""}`;
}

/** What a card says of a well's water: the last level, the range, how it moves in a year, the readings there are. */
export function levelRows(w: Well): [string, string, string?][] {
  const got = w.levels.filter(l => l[2] !== null);
  const rows: [string, string, string?][] = [];
  const last = got[got.length - 1];
  if (last) {
    rows.push(["Water, last read", `${ft(last[2]!)} ft · ${ft(w.ground - last[2]!)} ft down`, dayText(last[0])]);
    const zs = got.map(l => l[2]!);
    const [lo, hi] = [Math.min(...zs), Math.max(...zs)];
    const on = (z: number) => new Date(got[zs.indexOf(z)]![0] * DAY);
    if (got.length > 1) rows.push(["Range", `${ft(lo)} – ${ft(hi)} ft`, `lowest ${dayText(+on(lo) / DAY)} · highest ${dayText(+on(hi) / DAY)}`]);
  }
  const dry = w.levels.filter(l => l[3]).length;
  if (w.levels.length) rows.push(["Readings", `${got.length}${dry ? ` · ${dry} dry` : ""}`, `${dayText(w.levels[0]![0])} to ${dayText(w.levels[w.levels.length - 1]![0])}`]);
  if (w.top !== undefined && w.bot !== undefined) rows.push(["Screen", `${ft(w.top, w.top % 1 ? 1 : 0)} – ${ft(w.bot, w.bot % 1 ? 1 : 0)} ft down`, `${ft(w.ground - w.top)} to ${ft(w.ground - w.bot)} ft · ${w.unit ?? "unit not recorded"}`]);
  return rows;
}

const cell = (s: string | number | null | undefined): string => { const t = s === null || s === undefined ? "" : String(s); return /[",\n]/.test(t) ? `"${t.replace(/"/g, '""')}"` : t; };
/** Every reading of some wells, a row each. */
export function levelsCsv(wells: Well[], sources: string[]): string {
  const rows = wells.flatMap(w => w.levels.map(l => [w.id, isoDay(l[0]), l[1], l[5] ?? w.toc ?? null, l[2], l[3] ? "dry" : "", w.ground, w.top ?? null, w.bot ?? null, sources[l[4]] ?? ""].map(cell).join(",")));
  return ["well,date,depth_to_water_ft,measuring_point_ft,water_elev_ft,dry,ground_ft,screen_top_ft_bgs,screen_bottom_ft_bgs,source", ...rows].join("\n") + "\n";
}

// ------------------------------------------------------------ the chemistry

/** One plotted result: when, how much, and what it is. */
export type Dot = { day: number; v: number; diss: 0 | 1; nd: 0 | 1; q: string; how: string; dup: boolean; split: 0 | 1; sample: number; station?: string };
/** What a site has of an analyte, in order of day; what validation rejected is left out, and counted. */
export function dotsOf(c: Chemistry, site: string, analyte: number, span: [number, number] | null = null): { dots: Dot[]; rejected: number } {
  const dots: Dot[] = [];
  let rejected = 0;
  for (const [s, a, d, v, q, nd, split] of c.results) {
    const p = c.samples[s]!;
    if (a !== analyte || p.site !== site || (span && (p.day < span[0] || p.day > span[1]))) continue;
    if (q === "R") { rejected++; continue; }
    dots.push({ day: p.day, v, diss: d, nd, q, how: p.how, dup: !!p.dup, split, sample: s, ...(p.station ? { station: p.station } : {}) });
  }
  dots.sort((a, b) => a.day - b.day || a.diss - b.diss);
  return { dots, rejected };
}
/** When of the year: the water of the dam's wells stands high, and carries more dissolved mercury, in the spring. */
export type Season = "spring" | "autumn" | "all";
export const SEASONS: { key: Season; name: string; months: number[] }[] = [
  { key: "spring", name: "spring, Mar – Jun", months: [2, 3, 4, 5] },
  { key: "autumn", name: "autumn, Sep – Dec", months: [8, 9, 10, 11] },
  { key: "all", name: "the whole year", months: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] },
];
export const inSeason = (day: number, k: Season): boolean => SEASONS.find(q => q.key === k)!.months.includes(new Date(day * DAY).getUTCMonth());
/** What a line and a sentence are of: a day's routine samples as one (their median), of one fraction, in one season; a day all of whose samples are under their limits is one. */
export type Daily = { day: number; v: number; nd: boolean; n: number };
export function daily(dots: Dot[], diss: 0 | 1, season: Season = "all"): Daily[] {
  const by = new Map<number, Dot[]>();
  for (const d of lineOf(dots, diss)) if (inSeason(d.day, season)) { const q = by.get(d.day); if (q) q.push(d); else by.set(d.day, [d]); }
  return [...by].map(([day, q]) => { const v = q.map(d => d.v).sort((a, b) => a - b), n = v.length; return { day, v: (v[(n - 1) >> 1]! + v[n >> 1]!) / 2, nd: q.every(d => d.nd), n }; });
}
/** The season a well's rounds are first joined in: the one it was sampled in most, spring where that is no less; the whole year where neither has two. */
export function seasonOf(dots: Dot[]): Season {
  const n = (k: Season) => Math.max(daily(dots, 0, k).length, daily(dots, 1, k).length);
  const [sp, au] = [n("spring"), n("autumn")];
  return Math.max(sp, au) < 2 ? "all" : sp >= au ? "spring" : "autumn";
}

/** The results that make a site's line: its routine samples, no duplicate and no split; the analyst's own fraction. */
export const lineOf = (dots: Dot[], diss: 0 | 1): Dot[] => dots.filter(d => d.diss === diss && !d.dup && !d.split && !ASIDE.has(d.how));
/** Samples taken another way than the routine one: beside the line, not on it. */
export const ASIDE = new Set(["purge", "diffusion bag", "filter test", "at installation"]);

/** The analytes a site has anything of, most rounds first within each group; `n` how many days. */
export function analytesOf(c: Chemistry, site: string): { i: number; n: number }[] {
  const days = new Map<number, Set<number>>();
  for (const [s, a] of c.results) if (c.samples[s]!.site === site) { let d = days.get(a); if (!d) days.set(a, (d = new Set())); d.add(c.samples[s]!.day); }
  return [...days].map(([i, d]) => ({ i, n: d.size })).sort((a, b) => a.i - b.i);
}

export const TREND = { w: 356, h: 176, l: 46, r: 10, t: 22, b: 30 };
/** The left margin of a chart kept to the hydrograph over it. */
export const LEFT = HYDRO.l;
export type TrendGeom = { l: number; x(d: number): number; y(v: number): number; log: boolean; lo: number; hi: number; d0: number; d1: number };
/** Where the chart puts things. The scale is a logarithm's where the values run over more than thirty times. */
export function trendGeom(dots: Dot[], levels: number[], span: [number, number] | null = null): TrendGeom | null {
  if (!dots.length) return null;
  const vs = dots.map(d => d.v), pos = vs.filter(v => v > 0);
  const top = Math.max(...vs), low = pos.length ? Math.min(...pos) : 0;
  const log = low > 0 && Math.min(...vs) > 0 && top / low > 30;
  // a level is taken in where that does not push the results into a corner
  const near = levels.filter(v => (log ? v > low / 30 && v < top * 30 : v < top * 2.5));
  let lo = Math.min(low, ...near), hi = Math.max(top, ...near);
  if (log) { lo = 10 ** (Math.log10(lo) - 0.12); hi = 10 ** (Math.log10(hi) + 0.12); }
  else { const signed = Math.min(...vs) < 0; lo = signed ? Math.min(...vs) : 0; hi = hi === lo ? hi + 1 : hi; hi += (hi - lo) * 0.1; if (signed) lo -= (hi - lo) * 0.1; if (!signed && low > hi * 0.6) { lo = low - (hi - low) * 0.6; } }
  let [d0, d1] = [Math.min(...dots.map(d => d.day)), Math.max(...dots.map(d => d.day))];
  const wide = Math.max(d1 - d0, 240);
  d0 -= wide * 0.04 + (wide - (d1 - d0)) / 2;
  d1 += wide * 0.04 + (wide - (d1 + wide * 0.04 - d0)) / 2 * 0;
  if (d1 - d0 < 240) d1 = d0 + 260;
  if (span) [d0, d1] = span;
  const { w, h, r, t, b } = TREND, l = span ? LEFT : TREND.l, f = log ? Math.log10 : (v: number) => v;
  return { l, log, lo, hi, d0, d1, x: d => l + ((d - d0) / (d1 - d0)) * (w - l - r), y: v => t + (1 - (f(Math.max(v, log ? lo : -Infinity)) - f(lo)) / (f(hi) - f(lo))) * (h - t - b) };
}

/** Months or years along an axis of days. */
export function timeTicks(d0: number, d1: number): [number, string][] {
  if (d1 - d0 > 1100) return yearTicks(d0, d1).map(y => [dayOf(y), String(y)]);
  const step = d1 - d0 > 500 ? 6 : 3, out: [number, string][] = [];
  const a = new Date(d0 * DAY);
  for (let k = 0; k < 24; k++) {
    const m = Math.ceil(a.getUTCMonth() / step) * step + k * step, d = Date.UTC(a.getUTCFullYear(), m, 1) / DAY;
    if (d > d1) break;
    if (d >= d0) { const t = new Date(d * DAY); out.push([d, `${MONTHS[t.getUTCMonth()]} ${String(t.getUTCFullYear()).slice(2)}`]); }
  }
  return out;
}

/** A result's mark: round for the total, a diamond for the dissolved, square for a sample taken another way; hollow under its limit. */
function mark(d: Dot, x: number, y: number, k: number, off: boolean): string {
  const cls = `m ${d.diss ? "ds" : "tt"}${d.nd ? " nd" : ""}${d.dup || d.split ? " dup" : off ? " off" : ""}`;
  const at = `data-k="${k}"`;
  const s = d.diss ? `<path class="${cls}" ${at} d="M${x.toFixed(1)} ${(y - 4.2).toFixed(1)}l4.2 4.2-4.2 4.2-4.2-4.2z"/>` : ASIDE.has(d.how) ? `<rect class="${cls}" ${at} x="${(x - 3.2).toFixed(1)}" y="${(y - 3.2).toFixed(1)}" width="6.4" height="6.4"/>` : `<circle class="${cls}" ${at} cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="3.4"/>`;
  return d.nd ? s + `<path class="lt ${d.diss ? "ds" : "tt"}" d="M${x.toFixed(1)} ${(y + 5).toFixed(1)}v6m-2-2.2l2 2.2 2-2.2"/>` : s;
}

/** Anything measured in a site's water, through time: total and dissolved, with the levels it is read against. The line joins the samples of one `season`; the others are drawn, and not joined. */
export function trend(c: Chemistry, site: string, analyte: number, season: Season = "all", span: [number, number] | null = null): string {
  const { dots } = dotsOf(c, site, analyte, span);
  const a = c.analytes[analyte]!;
  const lev = (["site", "mcl"] as const).flatMap(k => { const v = c.levels[k].at[String(analyte)]; return v === undefined ? [] : [{ v, k, name: k === "site" ? "SBMM level" : "MCL" }]; });
  // (the two say the same more often than not: then it is said once)
  const lines = lev.length === 2 && lev[0]!.v === lev[1]!.v ? [{ ...lev[0]!, name: "SBMM level and MCL" }] : lev;
  const g = trendGeom(dots, lines.map(q => q.v), span);
  if (!g) return "";
  const { w, h, r, t, b } = TREND, l = g.l;
  let s = "";
  const decades: number[] = [];
  if (g.log) for (let p = Math.ceil(Math.log10(g.lo)); p <= Math.log10(g.hi); p++) decades.push(10 ** p);
  for (const v of g.log ? decades : ticks(g.lo, g.hi, 4)) s += `<line class="g" x1="${l}" x2="${w - r}" y1="${g.y(v).toFixed(1)}" y2="${g.y(v).toFixed(1)}"/><text x="${l - 6}" y="${(g.y(v) + 4).toFixed(1)}" text-anchor="end">${v >= 1e6 ? `${conc(v / 1e6)}M` : v >= 10000 ? `${conc(v / 1000)}k` : conc(+v.toPrecision(6))}</text>`;
  for (const [d, name] of timeTicks(g.d0, g.d1)) s += `<line class="tk" x1="${g.x(d).toFixed(1)}" x2="${g.x(d).toFixed(1)}" y1="${h - b}" y2="${h - b + 4}"/><text x="${mid(g.x(d), name, w)}" y="${h - 9}" text-anchor="middle">${name}</text>`;
  // the part over the site's own level is tinted, down to it
  const own = lines[0];
  if (own && own.k === "site" && g.y(own.v) > t && own.v >= g.lo) s += `<rect class="over" x="${l}" y="${t}" width="${w - l - r}" height="${Math.min(h - b - t, g.y(own.v) - t).toFixed(1)}"/>`;
  // (of two near one another the lower is named at the other end of its line)
  const low = lines.length === 2 && Math.abs(g.y(lines[0]!.v) - g.y(lines[1]!.v)) < 26 ? (lines[0]!.v < lines[1]!.v ? lines[0] : lines[1]) : null;
  for (const q of lines) {
    if (q.v < g.lo || q.v > g.hi) continue;
    s += `<line class="lv ${q.k}" x1="${l}" x2="${w - r}" y1="${g.y(q.v).toFixed(1)}" y2="${g.y(q.v).toFixed(1)}"/><text class="ln ${q.k}" x="${q === low ? l + 3 : w - r - 2}" y="${(g.y(q.v) + (g.y(q.v) < t + 9 ? 12 : -4)).toFixed(1)}" text-anchor="${q === low ? "start" : "end"}">${q.name} ${conc(q.v)}</text>`;
  }
  for (const f of [1, 0] as const) {
    const ln = daily(dots, f, season);
    if (ln.length > 1) s += `<path class="tl ${f ? "ds" : "tt"}" d="${ln.map((d, i) => `${i ? "L" : "M"}${g.x(d.day).toFixed(1)} ${g.y(d.v).toFixed(1)}`).join("")}"/>`;
  }
  // the season each was taken in, under the axis
  if (season !== "all") for (const day of new Set(dots.map(d => d.day))) { const k = inSeason(day, "spring") ? "sp" : inSeason(day, "autumn") ? "au" : "ot"; s += `<line class="sn ${k}" x1="${g.x(day).toFixed(1)}" x2="${g.x(day).toFixed(1)}" y1="${h - b + 1}" y2="${h - b + 6}"/>`; }
  // duplicates under, the total over the dissolved
  dots.map((d, k) => ({ d, k })).sort((p, q) => Number(q.d.dup || !!q.d.split) - Number(p.d.dup || !!p.d.split) || q.d.diss - p.d.diss).forEach(({ d, k }) => { s += mark(d, g.x(d.day), g.y(d.v), k, season !== "all" && !inSeason(d.day, season)); });
  const n = Math.max(daily(dots, 0).length, daily(dots, 1).length);
  return `<svg viewBox="0 0 ${w} ${h}" role="img" tabindex="0" aria-label="${esc(`${a.name} in ${site}, ${a.unit}: ${n} rounds`)}">${s}<line class="ax" x1="${l}" x2="${w - r}" y1="${h - b}" y2="${h - b}"/><text class="u" x="${l}" y="11">${esc(a.unit)}${g.log ? " · log" : ""}</text></svg>`;
}

/** What a trend says in a line. Of a well: its first and its last in ONE season, and the middle of each season — a rise from an autumn sample to a spring one is the season's, and is not said. */
export function trendSaid(c: Chemistry, site: string, analyte: number, season: Season = "all", span: [number, number] | null = null): string {
  const { dots, rejected } = dotsOf(c, site, analyte, span);
  const u = c.analytes[analyte]!.unit, lev = c.levels.site.at[String(analyte)];
  // (of the fraction there is more of: the two are never one series)
  const f: 0 | 1 = daily(dots, 0).length >= daily(dots, 1).length ? 0 : 1;
  const both = dots.some(d => d.diss) && dots.some(d => !d.diss);
  const all = daily(dots, f), ln = daily(dots, f, season);
  const said = (d: Daily) => `${d.nd ? "<" : ""}${conc(+d.v.toPrecision(4))}`;
  const yr = (d: Daily) => new Date(d.day * DAY).getUTCFullYear();
  const mid = (q: Daily[]) => { const v = q.map(d => d.v).sort((a, b) => a - b), n = v.length; return conc(+((v[(n - 1) >> 1]! + v[n >> 1]!) / 2).toPrecision(3)); };
  const parts: string[] = [];
  if (ln.length) parts.push(`${both ? (f ? "dissolved " : "total ") : ""}${season === "all" ? "" : `in ${season} `}${ln.length === 1 ? said(ln[0]!) : ln.length <= 3 ? ln.map(said).join(", ") : `${said(ln[0]!)} (${yr(ln[0]!)}) … ${said(ln[ln.length - 1]!)} (${yr(ln[ln.length - 1]!)})`} ${u}`);
  // (what runs off in storms is read by its worst, not by its first and last)
  if (season === "all" && all.length > 3 && all.some(d => !d.nd)) { const m = all.filter(d => !d.nd).reduce((a, b) => (b.v > a.v ? b : a)); parts.push(`highest ${said(m)} (${MONTHS[new Date(m.day * DAY).getUTCMonth()]} ${yr(m)})`); }
  if (season !== "all") {
    const [sp, au] = [daily(dots, f, "spring"), daily(dots, f, "autumn")];
    if (sp.length > 1 && au.length > 1) parts.push(`median of ${sp.length} springs ${mid(sp)}, of ${au.length} autumns ${mid(au)}`);
  }
  const found = all.filter(d => !d.nd);
  if (lev !== undefined && found.length) parts.push(`${found.filter(d => d.v > lev).length} of ${all.length} days over the level`);
  const nd = all.length - found.length;
  if (nd) parts.push(`${nd} under ${nd === 1 ? "its" : "their"} limit`);
  if (rejected) parts.push(`${rejected} rejected at validation, not shown`);
  return parts.join(" · ");
}
export function dotText(c: Chemistry, analyte: number, d: Dot): string {
  const a = c.analytes[analyte]!;
  return `${dayText(d.day)} · ${d.nd ? "<" : ""}${conc(d.v)} ${a.unit}${d.q ? ` ${d.q}` : ""} · ${d.diss ? "dissolved" : "total"} · ${d.how}${d.station ? ` · station ${d.station}` : ""}${d.dup ? " · duplicate" : ""}${d.split ? " · EPA split" : ""}`;
}

/** Every result of some sites, a row each. */
export function chemCsv(c: Chemistry, sites: Set<string> | null = null): string {
  const rows = c.results.filter(r => !sites || sites.has(c.samples[r[0]]!.site)).map(([s, a, d, v, q, nd]) => {
    const p = c.samples[s]!, n = c.analytes[a]!;
    return [p.site, p.station ?? p.site, isoDay(p.day), p.how, p.dup ? "duplicate" : "sample", n.name, n.unit, d ? "dissolved" : "total", nd ? "<" : "", v, q, c.levels.site.at[String(a)] ?? null, c.levels.mcl.at[String(a)] ?? null, p.codes.join(" "), c.sources[p.src] ?? ""].map(cell).join(",");
  });
  return ["site,station,date,method,type,analyte,unit,fraction,under_limit,value,qualifier,sbmm_level,epa_mcl,sample_ids,source", ...rows].join("\n") + "\n";
}
