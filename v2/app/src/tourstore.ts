// A tour as it is kept: an ordered list of views, how long each is dwelt on
// and what is said over it. Nothing here touches the page, so it runs in node
// too (test/tourstore.test.mjs).
//
// A stop holds the VIEW, not the name of one: a saved view put in a tour can be
// renamed or removed afterwards and the tour still goes where it went.

import { type Named, type Pose, type Site, nameOf, poseOf, record } from "./viewstore.ts";

export type Stop = Pose & { name: string; dwell: number; says: string };
export type Tour = { name: string; stops: Stop[] };

export const MOST_TOURS = 12;
export const MOST_STOPS = 40;
export const SAYS_MAX = 160;
/** How long a view is dwelt on, seconds: unless it is said, and the most and least it can be. */
export const DWELL = 4;
export const DWELLS: [number, number] = [0, 60];

const says = (v: unknown): string => (typeof v === "string" ? v.replace(/\s+/g, " ").trim().slice(0, SAYS_MAX) : "");
export const dwellOf = (v: unknown): number => (typeof v === "number" && Number.isFinite(v) ? Math.min(DWELLS[1], Math.max(DWELLS[0], Math.round(v * 10) / 10)) : DWELL);

export const stopOf = (v: Named): Stop => ({ ...v, dwell: DWELL, says: "" });

/** What was kept, as far as it is a tour of this site: every stop that is a view of it; none without two of them. */
export function tourOf(v: unknown, site: Site): Tour | null {
  const o = v as { name?: unknown; stops?: unknown } | null;
  if (!o || typeof o !== "object" || typeof o.name !== "string" || !Array.isArray(o.stops)) return null;
  const name = nameOf(o.name);
  const stops: Stop[] = [];
  for (const s of o.stops as unknown[]) {
    const p = poseOf(s, site), r = s as { name?: unknown; dwell?: unknown; says?: unknown };
    if (p) stops.push({ ...p, name: typeof r.name === "string" ? nameOf(r.name) : "", dwell: dwellOf(r.dwell), says: says(r.says) });
    if (stops.length === MOST_STOPS) break;
  }
  return name && stops.length ? { name, stops } : null;
}

export function toursOf(v: unknown, site: Site): Tour[] {
  const out: Tour[] = [];
  for (const t of Array.isArray(v) ? (v as unknown[]) : []) {
    const q = tourOf(t, site);
    if (q && !out.some(o => o.name === q.name)) out.push(q);
    if (out.length === MOST_TOURS) break;
  }
  return out;
}
export function readTours(text: string | null, site: Site): Tour[] {
  try { return toursOf(JSON.parse(text ?? "null"), site); } catch { return []; }
}
/** The list as it is written: a stop says nothing of a caption it does not have. */
export const plainTours = (list: Tour[]): unknown[] => list.map(t => ({ name: t.name, stops: t.stops.map(s => ({ ...(s.name ? { name: s.name } : {}), ...record(s), dwell: s.dwell, ...(s.says ? { says: s.says } : {}) })) }));
export const writeTours = (list: Tour[]): string => JSON.stringify(plainTours(list));

/** A stop moved by `by` places in its tour, held to its ends. */
export function moved<T>(list: T[], at: number, by: number): T[] {
  const to = Math.min(list.length - 1, Math.max(0, at + by));
  if (to === at || at < 0 || at >= list.length) return list;
  const out = [...list], [one] = out.splice(at, 1);
  out.splice(to, 0, one!);
  return out;
}

/** A file's list added to what is here: one of the same name and the same content is the one that is here; one of the
 *  same name and other content comes in beside it, under a name of its own. */
export function added<T extends { name: string }>(here: T[], more: T[], most: number, text: (v: T) => string): { list: T[]; took: number; left: number } {
  const list = [...here];
  let took = 0, left = 0;
  for (const v of more) {
    const twin = list.find(o => o.name === v.name);
    if (twin && text(twin) === text(v)) continue;
    if (list.length >= most) { left++; continue; }
    let name = v.name;
    for (let n = 2; list.some(o => o.name === name); n++) name = `${v.name.slice(0, 36)} ${n}`;
    list.push({ ...v, name });
    took++;
  }
  return { list, took, left };
}

/** What is said at `t` seconds and how plainly (0 to 1): each stop's words come up as it is reached and go as it is left.
 *  `times` is when each is reached and left, one after another. */
export function saidAt(times: ArrayLike<number>, t: number): { i: number; k: number } {
  const n = times.length / 2, LEAD = 0.9, FADE = 0.6;
  for (let i = 0; i < n; i++) {
    const a = times[i * 2]!, b = Math.max(times[i * 2 + 1]!, a + 0.4);
    if (t < a - LEAD || t > b + FADE) continue;
    // (at either end of the tour there is nothing to fade from or to)
    const up = i === 0 ? 1 : (t - (a - LEAD)) / FADE, down = i === n - 1 ? 1 : (b + FADE - t) / FADE;
    const k = Math.max(0, Math.min(1, up, down));
    return { i, k: k * k * (3 - 2 * k) };
  }
  return { i: -1, k: 0 };
}

/** 0:07, 1:32. */
export const clock = (s: number): string => { const n = Math.max(0, Math.round(s)); return `${Math.floor(n / 60)}:${String(n % 60).padStart(2, "0")}`; };

/**
 * The tours that come with the app: real places, and nothing said of them the
 * app does not say elsewhere (their cards, the overtopping, the storm network,
 * the piles' own table). `home` is the pose of the whole site.
 */
export function builtIn(home: Pose): Tour[] {
  const at = (name: string, says: string, x: number, y: number, az: number, el: number, range: number, dwell = 4): Stop => ({ name, says, x, y, az, el, range, dwell });
  const on = (name: string, says: string, x: number, y: number, az: number, el: number, dwell = 5): Stop => ({ name, says, x, y, az, el, range: 250, dwell, stand: true });
  return [
    { name: "The site in a minute", stops: [
      { ...home, name: "Sulphur Bank Mercury Mine", says: "Operable Unit 1 · lidar survey of January 2024", dwell: 4 },
      at("Herman Impoundment", "Water at 1,336.45 ft, surveyed August 2026", 6372760, 2127840, 62, 24, 2300, 4),
      at("Frog Pond and Green Pond", "Frog Pond leaves by its culvert at 1,415.74 ft, Green Pond by its outlet at 1,394.50 ft", 6374320, 2127960, 35, 38, 900, 4),
      at("Northwest Pit", "Water in the bottom at 1,343.96 ft on the lidar", 6371845, 2128850, 335, 52, 520, 4),
      at("The waste piles", "Piles 1 to 4 · 711, 1,097, 2,333 and 2,003 cu yd, best estimate", 6371690, 2128890, 22, 42, 800, 4),
      at("Clear Lake outfall", "812.2 ft of pipe from the impoundment", 6371290, 2127530, 292, 22, 800, 4),
      at("Sulphur Bank Mercury Mine", "", 6371900, 2128500, 48, 27, 5200, 2),
    ] },
    { name: "Water, from the ponds to the lake", stops: [
      at("Frog Pond", "Rim at 1,416.04 ft · leaves by its culvert at 1,415.74 ft", 6374588, 2128029, 285, 28, 620, 5),
      at("Green Pond", "Leaves by its outlet on the west shore at 1,394.50 ft", 6374000, 2127920, 262, 30, 520, 5),
      at("Herman Impoundment", "Water at 1,336.45 ft, surveyed August 2026", 6372900, 2127860, 262, 20, 1900, 5),
      at("The two discharge pipes", "First discharge at 1,341.55 ft · sandbag crest 1,343.54 ft · rim 1,343.84 ft", 6372040, 2127486, 285, 27, 190, 6),
      at("Clear Lake outfall", "812.2 ft of pipe from the impoundment", 6371300, 2127500, 278, 20, 520, 5),
    ] },
    { name: "On foot", stops: [
      at("Herman Impoundment", "", 6372200, 2127700, 80, 22, 1100, 2),
      on("The impoundment’s west shore", "Looking east over the water", 6371915, 2127700, 84, 1),
      on("The Northwest Pit", "Beside its water, at 1,343.96 ft on the lidar", 6371933, 2128905, 257, 7),
      on("Pile 1", "711 cu yd, best estimate", 6371665, 2129126, 240, 8),
      on("The residential lots", "", 6370933, 2129223, 226, 1),
      on("The shore of Clear Lake", "", 6371330, 2127470, 285, 1),
    ] },
  ];
}
