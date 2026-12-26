// What is kept of the view between visits, and what is believed of it when
// it is read back: nothing here touches the page, so it runs in node too
// (test/viewstore.test.mjs).
//
// A remembered view is a convenience and must never be why the app opens on
// nothing. So a record is taken only when every number in it is finite and
// its place and its distance are ones this site can show; anything else is
// no record, and the view opens on the whole site.

/** Where the view is: its target (State Plane feet), the compass bearing looked along and the angle looked down at (degrees), and the eye's distance (feet).
 *  One stood on (`stand`) is the place itself, at eye level: its angle may look up (below nothing), and its distance is
 *  only the engine's own measure of such a view. */
export type Pose = { x: number; y: number; az: number; el: number; range: number; stand?: true };
export type Named = Pose & { name: string };
/** The site, as far as a view of it goes: the box of the surveyed ground, and the range the whole of it is seen from. */
export type Site = { box: [number, number, number, number]; far: number };

/** A target this far outside the surveyed box is still the site; further is another datum, or another site's record. */
export const PAD_FT = 4000;
/** The rig's own limits (sbmm-core, rig.rs): no nearer, and no flatter. */
export const NEAR_FT = 20;
export const LOW_DEG = 2.5;
/** On foot (sbmm-core, walk.rs): how far up and down one looks, degrees, and the distance such a view is said to be seen from, feet. */
export const LOOK_DEG: [number, number] = [-80.3, 59.6];
export const STAND_FT = 250;
/** Straight down, as the page tells plan from 3D. */
export const PLAN_DEG = 89.9;
/** How many named views are kept, and how long a name may be. */
export const MOST = 12;
export const NAME_MAX = 40;

const num = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const turn = (deg: number): number => ((deg % 360) + 360) % 360;

/** A pose as it is kept: feet to the hundredth, degrees to the thousandth, and `plan` said outright. */
export function record(p: Pose): Pose & { plan: boolean } {
  const r = (v: number, k: number) => Math.round(v * k) / k;
  if (p.stand) return { x: r(p.x, 100), y: r(p.y, 100), az: r(turn(p.az), 1000), el: r(p.el, 1000), range: STAND_FT, plan: false, stand: true };
  return { x: r(p.x, 100), y: r(p.y, 100), az: r(turn(p.az), 1000), el: r(p.el, 1000), range: r(p.range, 100), plan: p.el > PLAN_DEG };
}

/** What was kept, if it is a view of this site; else null. A record that says `plan` is straight down whatever else it says. */
export function poseOf(v: unknown, site: Site): Pose | null {
  if (!v || typeof v !== "object") return null;
  const o = v as Record<string, unknown>;
  const { x, y, az, el, range } = o;
  if (!num(x) || !num(y) || !num(az) || !num(el) || !num(range)) return null;
  if ("plan" in o && typeof o["plan"] !== "boolean") return null;
  const [x0, y0, x1, y1] = site.box;
  if (x < x0 - PAD_FT || x > x1 + PAD_FT || y < y0 - PAD_FT || y > y1 + PAD_FT) return null;
  if (o["stand"] === true) return el < LOOK_DEG[0] || el > LOOK_DEG[1] ? null : { x, y, az: turn(az), el, range: STAND_FT, stand: true };
  // nearer than the rig goes, or so far that the site is a dot: not a view anyone left
  if (range < NEAR_FT || range > site.far * 4) return null;
  if (el < LOW_DEG || el > 90) return null;
  return { x, y, az: turn(az), el: o["plan"] === true ? 90 : el, range };
}

/** The kept view, from the text in the store. */
export function readPose(text: string | null, site: Site): Pose | null {
  if (!text) return null;
  try { return poseOf(JSON.parse(text), site); } catch { return null; }
}

/** A view named in the address: `x,y,az,el,range` (`stand` for the range: on foot there), or `home` for the whole site. Null for anything else. */
export function urlPose(text: string | null, site: Site): Pose | "home" | null {
  if (!text) return null;
  if (text.trim().toLowerCase() === "home") return "home";
  const stand = /,\s*stand\s*$/.test(text);
  const n = text.replace(/,\s*stand\s*$/, `,${STAND_FT}`).split(",").map(s => (s.trim() === "" ? NaN : Number(s)));
  if (n.length !== 5) return null;
  if (stand) return poseOf({ x: n[0], y: n[1], az: n[2], el: n[3], range: n[4], stand: true }, site);
  return poseOf({ x: n[0], y: n[1], az: n[2], el: n[3], range: n[4] }, site);
}

/** Two poses that are one view: within a foot in a thousand of the range, and a twentieth of a degree. */
export function same(a: Pose, b: Pose): boolean {
  if (!a.stand !== !b.stand) return false;
  const tol = Math.max(0.5, Math.max(a.range, b.range) * 1e-3);
  // straight down, the bearing is only which way is up: it still counts
  const daz = Math.abs(((a.az - b.az + 540) % 360) - 180);
  return Math.hypot(a.x - b.x, a.y - b.y) <= tol && Math.abs(a.range - b.range) <= tol && Math.abs(a.el - b.el) <= 0.05 && daz <= 0.05;
}

/** A name as it is kept: trimmed, one line, no longer than a name is. */
export const nameOf = (text: string): string => text.replace(/\s+/g, " ").trim().slice(0, NAME_MAX);

/** The named views, from the text in the store: every one that is a view of this site, the first of each name, a dozen at most. */
export function readViews(text: string | null, site: Site): Named[] {
  let raw: unknown;
  try { raw = JSON.parse(text ?? "null"); } catch { return []; }
  return viewsOf(raw, site);
}
export function viewsOf(raw: unknown, site: Site): Named[] {
  if (!Array.isArray(raw)) return [];
  const out: Named[] = [];
  for (const v of raw as unknown[]) {
    const p = poseOf(v, site);
    const name = p && typeof (v as { name?: unknown }).name === "string" ? nameOf((v as { name: string }).name) : "";
    if (p && name && !out.some(o => o.name === name)) out.push({ name, ...p });
    if (out.length === MOST) break;
  }
  return out;
}

/** The list as text for the store. */
export const writeViews = (list: Named[]): string => JSON.stringify(list.map(v => ({ name: v.name, ...record(v) })));

/**
 * Keep a view under a name. A name already there is that view again, where it
 * stood in the list; a thirteenth is refused in words (none is dropped to make
 * room: a view somebody named is theirs to remove).
 */
export function withView(list: Named[], name: string, pose: Pose): { list: Named[]; why: string } {
  const n = nameOf(name);
  if (!n) return { list, why: "A view needs a name." };
  const at = list.findIndex(v => v.name === n);
  if (at >= 0) return { list: list.map((v, i) => (i === at ? { name: n, ...pose } : v)), why: "" };
  if (list.length >= MOST) return { list, why: `${MOST} views are kept: remove one first.` };
  return { list: [...list, { name: n, ...pose }], why: "" };
}

/** The first "View n" that is not taken. */
export function nextName(list: Named[]): string {
  for (let i = list.length + 1; ; i++) if (!list.some(v => v.name === `View ${i}`)) return `View ${i}`;
}

/** The views a drawing board has: straight down, along each of the four winds at one tilt, and the south-west isometric. */
export const STANDARD: { id: string; label: string; title: string; az: number; el: number }[] = [
  { id: "top", label: "Top", title: "Plan: straight down, north up", az: 0, el: 90 },
  { id: "n", label: "N", title: "Looking north", az: 0, el: 26 },
  { id: "e", label: "E", title: "Looking east", az: 90, el: 26 },
  { id: "s", label: "S", title: "Looking south", az: 180, el: 26 },
  { id: "w", label: "W", title: "Looking west", az: 270, el: 26 },
  // from the south-west, looking north-east, down the diagonal of a cube: atan(1/√2)
  { id: "iso", label: "Iso", title: "Isometric: from the south-west", az: 45, el: 35.264 },
];

/**
 * How far round (0 to 1) the view has turned after a share `u` of the time: a
 * soft start and a soft stop (each a share `r` of the time), steady between.
 */
export function turned(u: number, r = 0.08): number {
  const t = Math.min(1, Math.max(0, u));
  const a = 1 / (1 - r);
  return t < r ? (a * t * t) / (2 * r) : t > 1 - r ? 1 - (a * (1 - t) * (1 - t)) / (2 * r) : a * (t - r / 2);
}
