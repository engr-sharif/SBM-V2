// Clear Lake and the Herman Impoundment: the two waters the site's groundwater
// lies between, and how the wells stand against them.
//
// The lake's level is the USGS's (`g/lake`, daily since 1913; the days since the
// wells began come with the wells, `g/gwater`). The impoundment's is its staff
// gauge's, and what is added here: readings pasted in are kept on this computer
// and used as the pack's own are. No page in it but two cards' parts and what
// they draw: `gwater.ts` puts them up.

import * as W from "./wells.ts";

export const LAKE = "Clear Lake", HIGH = "Herman Impoundment";
/** Wells no farther than this from the shore are beside the lake, feet; and a level this near the lake's is level with it: the gauge's zero is known no better. The worker's own (gwater.rs). */
export const BESIDE_FT = 500, WITHIN_FT = 0.16;
/** Further below the usual water than this, a screen's first foot, and a well reads the water under pressure at depth (watertable.rs). */
const DEEP_FT = 25;
/** What the readings added here are said to be by. */
export const ADDED = "added on this computer";
const KEEP = "sbv2.impoundment.v1";

/** The USGS record as the pack has it: `h` a day each from `first`, hundredths of a foot over the gauge's zero (it has stood under it), null where there is none. */
export type LakeRecord = { station: string; name: string; of: string; zero: number; zero_within: number; zero_by: string; read: string; first: string; last: string; provisional_from: string | null; h: (number | null)[] };
export type Level = [day: number, z: number];
/** The impoundment's logger, a day at a time: `[day, conductance µS/cm, water °C]`; the weather station's rain, `[day, inches]`; and what of the record is left out, with how many. */
export type HighRecord = { by: string[]; surveyed: { day: string; z: number }; left_out: Record<string, number>; levels: [number, number, number][]; logger: [day: number, cond: number | null, temp: number | null][]; rain: Level[] };
/** What is read at the impoundment beside its level: how each is said, and its days. */
export const LOGGED: { key: string; name: string; unit: string; dp: number; of(r: HighRecord): Level[] }[] = [
  { key: "cond", name: "Conductance", unit: "µS/cm", dp: 0, of: r => r.logger.flatMap(l => (l[1] === null ? [] : [[l[0], l[1]] as Level])) },
  { key: "temp", name: "Water", unit: "°C", dp: 1, of: r => r.logger.flatMap(l => (l[2] === null ? [] : [[l[0], l[2]] as Level])) },
  { key: "rain", name: "Rain", unit: "in", dp: 2, of: r => r.rain },
];
export const lakeLevels = (r: LakeRecord): Level[] => { const d0 = Date.parse(r.first) / 86400000; return r.h.flatMap((h, i) => (h === null ? [] : [[d0 + i, Math.round(r.zero * 100 + h) / 100] as Level])); };

/** The reading nearest a day, no farther from it than so many days (of two as near, the earlier). */
export function nearLevel(v: readonly Level[], day: number, within: number): Level | null {
  let [a, b] = [0, v.length];
  while (a < b) { const m = (a + b) >> 1; if (v[m]![0] < day) a = m + 1; else b = m; }
  const [p, q] = [v[a - 1], v[a]], best = p && (!q || day - p[0] <= q[0] - day) ? p : q;
  return best && Math.abs(best[0] - day) <= within ? best : null;
}

// ------------------------------------------------------------ the readings added here

/** Lines of a date and a level, as they are typed or pasted from a sheet: what was read of them, and what was not, with why.
 *  `zero`: the elevation of the gauge's zero, where what was read is the staff. */
export function readLevels(text: string, zero: number | null, today: number): { levels: Level[]; not: string[] } {
  const got = new Map<number, number>(), not: string[] = [];
  for (const line of text.split(/\r?\n/)) {
    const t = line.trim();
    if (!t) continue;
    const iso = /^"?(\d{4})-(\d{1,2})-(\d{1,2})/.exec(t), us = /^"?(\d{1,2})\/(\d{1,2})\/(\d{4}|\d{2})(?!\d)/.exec(t), m = iso ?? us;
    // (a sheet's own first line)
    if (!m) { if (!/^"?[a-z]/i.test(t) || not.length || got.size) not.push(`“${t.slice(0, 40)}”: no date`); continue; }
    const [y, mo, d] = iso ? [Number(iso[1]), Number(iso[2]), Number(iso[3])] : [Number(us![3]) + (us![3]!.length === 2 ? 2000 : 0), Number(us![1]), Number(us![2])];
    const day = W.dayOf(y, mo, d), said = t.slice(0, 40);
    if (new Date(day * 86400000).getUTCMonth() !== mo - 1) { not.push(`“${said}”: no such date`); continue; }
    if (day > today) { not.push(`“${said}”: not yet`); continue; }
    // the level: the first number after the date, past a time of day
    const rest = t.slice(m[0].length).replace(/^[T\s]*\d{1,2}:\d{2}(:\d{2})?\s*([ap]m)?/i, ""), n = /-?\d{1,3}(?:,\d{3})+(?:\.\d+)?|-?\d+(?:\.\d+)?|-?\.\d+/.exec(rest);
    if (!n) { not.push(`“${said}”: no level`); continue; }
    const v = Number(n[0].replace(/,/g, ""));
    const z = v < 200 ? (zero === null ? NaN : zero + v) : v;
    if (Number.isNaN(z)) { not.push(`“${said}”: a staff reading. The elevation of the gauge's zero is needed`); continue; }
    if (z < 1300 || z > 1360) { not.push(`“${said}”: ${W.ft(z, 2)} ft is not a level the impoundment could stand at`); continue; }
    got.set(day, Math.round(z * 100) / 100);
  }
  return { levels: [...got].sort((a, b) => a[0] - b[0]), not };
}
export function keptLevels(): Level[] {
  try { const v = JSON.parse(localStorage.getItem(KEEP) ?? "[]") as Level[]; return Array.isArray(v) ? v.filter(l => Array.isArray(l) && Number.isFinite(l[0]) && Number.isFinite(l[1])) : []; } catch { return []; }
}
/** Answers whether they could be kept for the next visit. */
export const keepLevels = (v: Level[]): boolean => { try { if (v.length) localStorage.setItem(KEEP, JSON.stringify(v)); else localStorage.removeItem(KEEP); return true; } catch { return false; } };

// ------------------------------------------------------------ the wells beside the lake

const off = (ring: [number, number][], x: number, y: number): number => {
  let best = Infinity;
  for (let i = 0; i < ring.length; i++) {
    const [a, b] = [ring[i]!, ring[(i + 1) % ring.length]!], [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    const t = Math.max(0, Math.min(1, ((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy || 1)));
    best = Math.min(best, Math.hypot(a[0] + dx * t - x, a[1] + dy * t - y));
  }
  return best;
};
const middle = (a: number[]): number => { const s = [...a].sort((p, q) => p - q), n = s.length; return n ? (s[(n - 1) >> 1]! + s[n >> 1]!) / 2 : NaN; };
/** A well beside the lake: how far off the shore, whether its screen is deep under its water, and at each reading how far its water stood over the lake that day. */
export type Shore = { well: W.Well; off: number; deep: boolean; over: { day: number; z: number; by: number }[]; usual: number };
/** The wells by the shore, the nearest first, each against the lake on the days it was read. */
export function shoreWells(g: W.Groundwater): Shore[] {
  const ring = g.open?.find(o => o.name === LAKE)?.ring, lake = new Map(g.waters.find(w => w.name === LAKE)?.levels ?? []);
  if (!ring || !lake.size) return [];
  return g.wells.flatMap(well => {
    const d = off(ring, well.x, well.y);
    if (d > BESIDE_FT) return [];
    const over = well.levels.flatMap(l => { const z = lake.get(l[0]); return l[2] === null || z === undefined ? [] : [{ day: l[0], z: l[2], by: l[2] - z }]; });
    if (!over.length) return [];
    return [{ well, off: d, deep: well.top !== undefined && middle(over.map(o => o.z)) - (well.ground - well.top) > DEEP_FT, over, usual: middle(over.map(o => o.by)) }];
  }).sort((a, b) => a.off - b.off);
}
/** What the shallow wells beside the lake say of it: how many of their readings stood over it, level with it and under it, and how far over at the middle. */
export function shoreSays(s: Shore[]): { wells: number; readings: number; over: number; level: number; under: number; usual: number } {
  const all = s.filter(w => !w.deep).flatMap(w => w.over.map(o => o.by));
  const over = all.filter(v => v > WITHIN_FT).length, under = all.filter(v => v < -WITHIN_FT).length;
  return { wells: s.filter(w => !w.deep).length, readings: all.length, over, under, level: all.length - over - under, usual: middle(all) };
}

/** How much of the time the lake has stood over each of some levels since a day: of the whole year, and of October to December. */
export function exceeds(all: Level[], from: number, at: number[]): { z: number; year: number; autumn: number }[] {
  const v = all.filter(l => l[0] >= from), a = v.filter(l => new Date(l[0] * 86400000).getUTCMonth() >= 9);
  return at.map(z => ({ z, year: v.filter(l => l[1] > z).length / Math.max(1, v.length), autumn: a.filter(l => l[1] > z).length / Math.max(1, a.length) }));
}

// ------------------------------------------------------------ what is drawn

/** A line through levels, broken where there is none for `gap` days; of more levels than there are places across, the lowest and highest of each place. */
export function path(pts: Level[], x: (d: number) => number, y: (z: number) => number, gap = 500): string {
  const at = (px: number, z: number) => `${px.toFixed(1)} ${y(z).toFixed(1)}`;
  let d = "";
  if (pts.length < 900) { pts.forEach((p, i) => { d += (i && p[0] - pts[i - 1]![0] <= gap ? "L" : "M") + at(x(p[0]), p[1]); }); return d; }
  const place = (p: Level) => Math.round(x(p[0]) * 1.5) / 1.5;
  for (let i = 0, j = 0; i < pts.length; i = j) {
    const px = place(pts[i]!), joined = i > 0 && pts[i]![0] - pts[i - 1]![0] <= gap;
    let [lo, hi] = [pts[i]![1], pts[i]![1]];
    for (j = i; j < pts.length && place(pts[j]!) === px && (j === i || pts[j]![0] - pts[j - 1]![0] <= gap); j++) { lo = Math.min(lo, pts[j]![1]); hi = Math.max(hi, pts[j]![1]); }
    // (the end it came in by first)
    const up = pts[i]![1] - lo <= hi - pts[i]![1];
    d += `${joined ? "L" : "M"}${at(px, up ? lo : hi)}L${at(px, up ? hi : lo)}`;
  }
  return d;
}

/** Lines of levels on one axis of elevation. */
export type Line = { key: "lake" | "hi" | "shore"; name: string; pts: Level[]; dots?: boolean };
export const CHART = { w: 356, h: 216, l: 46, r: 8, t: 14, b: 26 };
/** `out`: where the impoundment first runs out, drawn where it is near enough to be on the chart. */
export function levelLines(name: string, lines: Line[], d0: number, d1: number, at: number | null, out: number | null = null): { svg: string; x(d: number): number; y(z: number): number } | null {
  const seen = lines.map(l => ({ ...l, pts: l.pts.filter(p => p[0] >= d0 && p[0] <= d1) })).filter(l => l.pts.length);
  if (!seen.length || d1 <= d0) return null;
  const { w, h, l, r, t, b } = CHART;
  let [lo, hi] = [Infinity, -Infinity];
  for (const s of seen) for (const p of s.pts) { lo = Math.min(lo, p[1]); hi = Math.max(hi, p[1]); }
  if (out !== null && out > hi && out - hi < 4) hi = out;
  const pad = Math.max(0.4, (hi - lo) * 0.08), [z0, z1] = [lo - pad, hi + pad];
  const x = (d: number) => l + ((d - d0) / (d1 - d0)) * (w - l - r), y = (z: number) => t + (1 - (z - z0) / (z1 - z0)) * (h - t - b);
  let s = "";
  for (const v of W.ticks(z0, z1, 5)) s += `<line class="g" x1="${l}" x2="${w - r}" y1="${y(v).toFixed(1)}" y2="${y(v).toFixed(1)}"/><text x="${l - 6}" y="${(y(v) + 4).toFixed(1)}" text-anchor="end">${W.ft(v, z1 - z0 < 4 ? 1 : 0)}</text>`;
  for (const [day, text] of W.timeTicks(d0, d1)) { const px = x(day), half = text.length * 3.4; s += `<line class="tk" x1="${px.toFixed(1)}" x2="${px.toFixed(1)}" y1="${h - b}" y2="${h - b + 4}"/><text x="${Math.max(half, Math.min(w - half, px)).toFixed(1)}" y="${h - b + 17}" text-anchor="middle">${text}</text>`; }
  if (out !== null && out < z1) s += `<line class="out" x1="${l}" x2="${w - r}" y1="${y(out).toFixed(1)}" y2="${y(out).toFixed(1)}"/><text class="u" x="${w - r}" y="${(y(out) - 4).toFixed(1)}" text-anchor="end">the discharge pipes, ${W.ft(out, 2)} ft</text>`;
  if (at !== null && at >= d0 && at <= d1) s += `<line class="now" x1="${x(at).toFixed(1)}" x2="${x(at).toFixed(1)}" y1="${t}" y2="${h - b}"/>`;
  for (const q of seen) {
    const few = q.dots || q.pts.length < 3;
    if (!few) s += `<path class="wl ${q.key}" d="${path(q.pts, x, y)}"/>`;
    if (few || (q.key === "hi" && q.pts.length < 400)) for (const p of q.pts) s += `<circle class="wp ${q.key}" cx="${x(p[0]).toFixed(1)}" cy="${y(p[1]).toFixed(1)}" r="${q.key === "hi" ? 2 : 1.7}"/>`;
  }
  return { x, y, svg: `<svg viewBox="0 0 ${w} ${h}" role="img" tabindex="0" aria-label="${name}: ${W.dayText(d0)} to ${W.dayText(d1)}, ${W.ft(lo)} to ${W.ft(hi)} ft">${s}<line class="ax" x1="${l}" x2="${w - r}" y1="${h - b}" y2="${h - b}"/><g class="c" visibility="hidden"><line y1="${t}" y2="${h - b}"/><circle r="3.6"/></g></svg>` };
}

/** Something the logger reads, a day at a time: a line, or — of rain — a bar a day. */
export function loggedChart(name: string, pts: Level[], bars: boolean, d0: number, d1: number, dp: number): { svg: string; x(d: number): number; y(v: number): number } | null {
  const v = pts.filter(p => p[0] >= d0 && p[0] <= d1);
  if (v.length < 2) return null;
  const { w, l, r, t, b } = CHART, h = 150;
  const [lo, hi] = [bars ? 0 : Math.min(...v.map(p => p[1])), Math.max(...v.map(p => p[1]))], pad = (hi - lo || 1) * 0.08, [z0, z1] = [bars ? 0 : lo - pad, hi + pad];
  const x = (d: number) => l + ((d - d0) / (d1 - d0)) * (w - l - r), y = (z: number) => t + (1 - (z - z0) / (z1 - z0)) * (h - t - b);
  let s = "";
  for (const q of W.ticks(z0, z1, 4)) s += `<line class="g" x1="${l}" x2="${w - r}" y1="${y(q).toFixed(1)}" y2="${y(q).toFixed(1)}"/><text x="${l - 6}" y="${(y(q) + 4).toFixed(1)}" text-anchor="end">${W.ft(q, z1 - z0 < 4 ? 1 : 0)}</text>`;
  for (const [day, text] of W.timeTicks(d0, d1)) { const px = x(day), half = text.length * 3.4; s += `<line class="tk" x1="${px.toFixed(1)}" x2="${px.toFixed(1)}" y1="${h - b}" y2="${h - b + 4}"/><text x="${Math.max(half, Math.min(w - half, px)).toFixed(1)}" y="${h - b + 17}" text-anchor="middle">${text}</text>`; }
  if (bars) s += `<path class="rain" d="${v.filter(p => p[1] > 0).map(p => `M${x(p[0]).toFixed(1)} ${h - b}V${y(p[1]).toFixed(1)}`).join("")}"/>`;
  else s += `<path class="wl hi" d="${path(v, x, y, 5)}"/>`;
  return { x, y, svg: `<svg viewBox="0 0 ${w} ${h}" role="img" tabindex="0" aria-label="${name}: ${W.dayText(d0)} to ${W.dayText(d1)}, ${W.ft(lo, dp)} to ${W.ft(hi, dp)}">${s}<line class="ax" x1="${l}" x2="${w - r}" y1="${h - b}" y2="${h - b}"/><g class="c" visibility="hidden"><line y1="${t}" y2="${h - b}"/><circle r="3.6"/></g></svg>` };
}
/** The water year a day is of: from October, called by the year it ends in. */
export const waterYear = (d: number): number => { const t = new Date(d * 86400000); return t.getUTCFullYear() + (t.getUTCMonth() >= 9 ? 1 : 0); };

export const lakeCsv = (r: LakeRecord): string => {
  const from = r.provisional_from ? Date.parse(r.provisional_from) / 86400000 : Infinity;
  return ["date,elevation_ft_navd88,gauge_height_ft,status", ...lakeLevels(r).map(([d, z]) => `${W.isoDay(d)},${z.toFixed(2)},${(z - r.zero).toFixed(2)},${d >= from ? "provisional" : "approved"}`)].join("\n") + "\n";
};
export const shoreCsv = (s: Shore[]): string => ["well,date,water_ft_navd88,clear_lake_ft_navd88,over_lake_ft,ft_from_shore,screen", ...s.flatMap(w => w.over.map(o => `${w.well.id},${W.isoDay(o.day)},${o.z.toFixed(2)},${(o.z - o.by).toFixed(2)},${o.by.toFixed(2)},${w.off.toFixed(0)},${w.deep ? "deep" : "shallow"}`))].join("\n") + "\n";
export const highCsv = (levels: Level[], by: (day: number) => string, r: HighRecord | null): string => {
  const at = new Map(r?.logger.map(l => [l[0], l]) ?? []), rain = new Map(r?.rain ?? []);
  return ["date,elevation_ft_navd88,by,conductance_us_cm,water_c,rain_in", ...levels.map(([d, z]) => { const l = at.get(d); return `${W.isoDay(d)},${z.toFixed(2)},"${by(d)}",${l?.[1] ?? ""},${l?.[2] ?? ""},${rain.get(d) ?? ""}`; })].join("\n") + "\n";
};
