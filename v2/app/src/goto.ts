// Go to a coordinate: a pair of numbers typed where a place is looked for.
//
//   6371500, 2129300        State Plane feet, easting then northing
//   39.0057, -122.6627      latitude, longitude (WGS84)
//
// The reading is a pure function (test/goto.test.mjs). It is as forgiving as
// the current app's `parseCoord` (js/proj.js) — spaces, commas and semicolons
// between the two, either order where the numbers themselves say which is
// which — and a little more: thousands written with commas, a letter that
// says which number it is (E, N, W, S), the units written after it. It is
// stricter in one thing: the text must be two numbers and nothing else, so a
// name with numbers in it ("SB-9 10") is never taken for a place.

import type { Engine } from "./pkg/sbmm_web.js";

export type Place = { kind: "plane"; x: number; y: number } | { kind: "lonlat"; lon: number; lat: number };
export type Box = [number, number, number, number];

/** Words that may stand beside a number and say nothing the number does not. */
const UNITS = /(?:\b|(?<=\d))(?:us\s*survey\s*feet|usft|feet|ft|deg(?:rees)?)\b|[°′']/g;
const AXES: [RegExp, string][] = [[/\beasting\b/g, " e "], [/\bnorthing\b/g, " n "], [/\blat(?:itude)?\b/g, " n "], [/\blon(?:g(?:itude)?)?\b/g, " e "]];

export function parseCoord(text: string): Place | null {
  let s = text.toLowerCase().replace(/[−–]/g, "-").replace(UNITS, " ");
  for (const [re, to] of AXES) s = s.replace(re, to);
  // 6,371,500 is one number: a comma between groups of three digits is not a separator
  s = s.replace(/(?<![\d.])\d{1,3}(?:,\d{3})+(?![\d])/g, m => m.replace(/,/g, ""));
  const parts = s.split(/[\s,;:=|]+/).filter(Boolean);
  // each number, and the letter that says which it is: before it (E 6371500) or after it (122.66 W)
  const nums: { v: number; tag: string }[] = [];
  let lead = "";
  for (const p of parts) {
    const m = /^([nsewxy])?([-+]?(?:\d+\.?\d*|\.\d+))([nsew])?$/.exec(p);
    if (m) {
      if ((m[1] ?? lead) && m[3]) return null;
      nums.push({ v: Number(m[2]), tag: m[1] ?? m[3] ?? lead });
      lead = "";
    } else if (/^[nsewxy]$/.test(p)) {
      const prev = nums[nums.length - 1];
      if (lead) return null;
      if (prev && !prev.tag && p !== "x" && p !== "y") prev.tag = p;
      else lead = p;
    } else return null;
  }
  if (nums.length !== 2 || lead) return null;
  const [a, b] = nums as [{ v: number; tag: string }, { v: number; tag: string }];
  const isX = (t: string) => t === "e" || t === "w" || t === "x";
  const isY = (t: string) => t === "n" || t === "s" || t === "y";
  // two letters that say the same thing leave nothing to go by
  if (a.tag && b.tag && isX(a.tag) === isX(b.tag)) return null;
  /** Which of the two the letters say is the easting (or the longitude): 0, 1, or -1 when they do not say. */
  const xFirst = isX(a.tag) || isY(b.tag) ? 0 : isY(a.tag) || isX(b.tag) ? 1 : -1;
  const signed = (n: { v: number; tag: string }) => (n.tag === "w" || n.tag === "s" ? -Math.abs(n.v) : n.v);
  const [p, q] = [Math.abs(a.v), Math.abs(b.v)];

  // State Plane feet: both large. Without letters, the easting is the one over six million (as the current app reads it)
  if (a.v > 1e5 && b.v > 1e5) {
    if (a.tag === "w" || a.tag === "s" || b.tag === "w" || b.tag === "s") return null;
    const first = xFirst >= 0 ? xFirst === 0 : a.v > 6e6;
    return first ? { kind: "plane", x: a.v, y: b.v } : { kind: "plane", x: b.v, y: a.v };
  }
  // degrees: a latitude is at most 90, and a longitude here is more
  if (p <= 180 && q <= 180) {
    const first = xFirst >= 0 ? xFirst === 0 : p > 90 && q <= 90 ? true : q > 90 && p <= 90 ? false : null;
    if (first === null) return null;
    const [lon, lat] = first ? [signed(a), signed(b)] : [signed(b), signed(a)];
    if (Math.abs(lat) > 90) return null;
    return { kind: "lonlat", lon, lat };
  }
  return null;
}

const inside = (x: number, y: number, box: Box | null): boolean => !box || (x >= box[0] && x <= box[2] && y >= box[1] && y <= box[3]);

/**
 * A place as feet on this site: `toPlane` is the site's own affine (the
 * engine's `to_plane`; empty when the pack does not say where the site is).
 * A longitude typed without its minus is taken as west when only that puts it
 * on the site. Null when a longitude and latitude cannot be turned into feet.
 */
export function resolve(p: Place, toPlane: (lon: number, lat: number) => number[], box: Box | null): { x: number; y: number; inside: boolean; place: Place } | null {
  if (p.kind === "plane") return { x: p.x, y: p.y, inside: inside(p.x, p.y, box), place: p };
  const as = (lon: number) => { const r = toPlane(lon, p.lat); return r.length >= 2 && Number.isFinite(r[0]) && Number.isFinite(r[1]) ? { x: r[0]!, y: r[1]!, inside: inside(r[0]!, r[1]!, box), place: { kind: "lonlat", lon, lat: p.lat } as Place } : null; };
  const typed = as(p.lon);
  if (!typed) return null;
  if (!typed.inside && p.lon > 0 && box) { const west = as(-p.lon); if (west?.inside) return west; }
  return typed;
}

const n0 = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });
const n1 = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 });
const feet = (v: number) => (Number.isInteger(v) ? n0 : n1).format(v);
const deg = (v: number) => v.toFixed(4).replace("-", "−");

/** How a place is said: `E 6,371,500 N 2,129,300`. */
export const said = (x: number, y: number): string => `E ${feet(Math.round(x * 10) / 10)} N ${feet(Math.round(y * 10) / 10)}`;

/** The box of the surveyed ground (the pack's own): a place outside it is not gone to, because the view's target cannot leave it. */
let site: Box | null = null;
export const siteIs = (box: Box | null): void => { site = box; };
/** A place gone to is seen from no further than this (feet, eye to ground); a view already closer stays as close. */
const CLOSE_FT = 900;

/**
 * What the find box shows for a typed coordinate, or null when the text is
 * not one: a first result that flies the view there and drops nothing; or,
 * for a place off the surveyed ground, a line that says so.
 */
export function coordRow(text: string, engine: Engine, kick: () => void): HTMLElement | null {
  const p = parseCoord(text);
  if (!p) return null;
  const at = resolve(p, (lon, lat) => Array.from(engine.to_plane(lon, lat)), site);
  const sec = document.createElement("section");
  sec.className = "places coord";
  const h = document.createElement("h4");
  h.textContent = "Coordinate";
  sec.append(h);
  const note = (words: string) => { const n = document.createElement("p"); n.className = "none"; n.textContent = words; sec.append(n); return sec; };
  if (!at) return note("This site's data does not say where on the earth it is.");
  const typed = at.place.kind === "lonlat" ? `${deg(at.place.lat)}, ${deg(at.place.lon)}` : "State Plane feet";
  if (!at.inside) return note(`${at.place.kind === "lonlat" ? `${typed} (${said(at.x, at.y)})` : said(at.x, at.y)} is outside the surveyed ground.`);
  const b = document.createElement("button");
  b.className = "place";
  const name = document.createElement("span"), kind = document.createElement("em");
  name.textContent = `Go to ${said(at.x, at.y)}`;
  kind.textContent = typed;
  b.append(name, kind);
  b.onclick = () => {
    // on a phone the panel is over the place being gone to: it steps aside
    const panel = document.getElementById("layers");
    if (matchMedia("(max-width: 600px)").matches && panel && !panel.hidden) document.getElementById("layersBtn")?.click();
    engine.fly(at.x, at.y, NaN, NaN, Math.min(engine.camera()[5] ?? CLOSE_FT, CLOSE_FT), NaN);
    kick();
  };
  sec.append(b);
  return sec;
}
