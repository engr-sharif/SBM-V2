// A point typed in, as it is read.
//
// With a tool in hand that takes points, the next one can be typed instead of
// clicked, in the forms the current app's dynamic input takes (js/draw.js
// `parseTyped`) and its coordinate box (js/proj.js `parseCoord`):
//
//   6371500, 2128900     an easting and a northing, State Plane feet
//   39.0057, -122.6627   a latitude and a longitude (either way round)
//   @150,75              east and north of the last point
//   @150<45              a distance and an angle from the last point
//   150                  that far along the line from the last point to the pointer
//
// An angle is in degrees COUNTER-CLOCKWISE FROM EAST — the current app's rule
// and a drafting program's default — so @150<90 is 150 ft due north.
//
// Pure: nothing here knows of the page or the engine. What is not a point is
// refused in words, and the words are for the user.

export type Ctx = {
  /** The last point placed, world feet: what a relative point is measured from. */
  from?: readonly [number, number] | null;
  /** The way the pointer lies from it, a unit vector: what a bare distance goes along. */
  dir?: readonly [number, number] | null;
  /** A longitude and latitude as world feet (the engine's `to_plane`); empty where the site does not say. */
  toPlane?: (lon: number, lat: number) => ArrayLike<number>;
};
export type How = "absolute" | "lonlat" | "relative" | "polar" | "distance";
export type Typed = { ok: true; x: number; y: number; how: How; said: string } | { ok: false; why: string };

/** A number as it is written: plain, or with commas between its thousands; a decimal point is enough to begin one. */
const N = String.raw`-?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d*)?|-?\.\d+`;
/** The same with no thousands in it: where a comma is what parts two numbers. */
const P = String.raw`-?(?:\d+(?:\.\d*)?|\.\d+)`;
const num = (s: string): number => Number(s.replace(/,/g, ""));

const ABSOLUTE = new RegExp(String.raw`^(?:E\s*)?(${N})\s*(?:E\s*)?(?:,\s*|\s+)(?:N\s*)?(${N})\s*N?$`, "i");
const NORTH_FIRST = new RegExp(String.raw`^N\s*(${N})\s*(?:,\s*|\s+)E\s*(${N})$`, "i");
/** Thousands parted by spaces, as some write them: only with a comma between the two numbers. */
const SPACED = String.raw`-?\d{1,3}(?: \d{3})+(?:\.\d*)?`;
const ABSOLUTE_SPACED = new RegExp(String.raw`^(${SPACED}|${P})\s*,\s*(${SPACED}|${P})$`);
const RELATIVE = new RegExp(String.raw`^@\s*(${P})\s*(?:,\s*|\s+)(${P})$`);
const POLAR = new RegExp(String.raw`^@?\s*(${N})\s*<\s*(${P})\s*°?$`);
const BARE = new RegExp(String.raw`^(${P})$`);

/** The unit vector of an angle, degrees counter-clockwise from east; the four directions of the axes exactly. */
export function heading(deg: number): [number, number] {
  const d = ((deg % 360) + 360) % 360;
  if (d === 0) return [1, 0];
  if (d === 90) return [0, 1];
  if (d === 180) return [-1, 0];
  if (d === 270) return [0, -1];
  const r = (d * Math.PI) / 180;
  return [Math.cos(r), Math.sin(r)];
}

const ft = (v: number): string => v.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
/** A place as it is said back: the way the point tool writes one. */
export const place = (x: number, y: number): string => `E ${ft(x)}  N ${ft(y)}`;

const HOW = "an easting and northing (6371500, 2128900), @east,north, @distance<angle, or a distance";
const NO_LAST = "There is no last point to measure from: type an easting and a northing.";

/** Read what was typed as a point. */
export function parseTyped(text: string, ctx: Ctx = {}): Typed {
  const s = text.trim().replace(/\s+/g, " ");
  if (!s) return { ok: false, why: "Nothing typed." };
  const at = (x: number, y: number, how: How): Typed =>
    Number.isFinite(x) && Number.isFinite(y) ? { ok: true, x, y, how, said: place(x, y) } : { ok: false, why: `"${s}" is not a point: type ${HOW}.` };
  let m: RegExpExecArray | null;

  // a distance and an angle from the last point (the @ may be left off, as the current app lets it be)
  if ((m = POLAR.exec(s))) {
    if (!ctx.from) return { ok: false, why: NO_LAST };
    const d = num(m[1]!), c = heading(Number(m[2]));
    return at(ctx.from[0] + d * c[0], ctx.from[1] + d * c[1], "polar");
  }
  // east and north of the last point
  if ((m = RELATIVE.exec(s))) {
    if (!ctx.from) return { ok: false, why: NO_LAST };
    return at(ctx.from[0] + Number(m[1]), ctx.from[1] + Number(m[2]), "relative");
  }
  if (s.startsWith("@")) return { ok: false, why: `"${s}" is not a point: after @ type east,north or distance<angle.` };
  // that far along the line to the pointer
  if ((m = BARE.exec(s))) {
    if (!ctx.from) return { ok: false, why: NO_LAST };
    if (!ctx.dir) return { ok: false, why: "Point the way first: a distance goes along the line from the last point to the pointer." };
    const d = Number(m[1]);
    return at(ctx.from[0] + d * ctx.dir[0], ctx.from[1] + d * ctx.dir[1], "distance");
  }
  // two numbers: a place
  let pair: [number, number] | null = null;
  if ((m = NORTH_FIRST.exec(s))) pair = [num(m[2]!), num(m[1]!)];
  else if ((m = ABSOLUTE.exec(s))) pair = [num(m[1]!), num(m[2]!)];
  else if ((m = ABSOLUTE_SPACED.exec(s))) pair = [num(m[1]!.replace(/ /g, "")), num(m[2]!.replace(/ /g, ""))];
  if (!pair) return { ok: false, why: `"${s}" is not a point: type ${HOW}.` };
  const [a, b] = pair;
  // a latitude and a longitude, as the current app tells them from feet: one of the two is beyond 90 and is the longitude
  const lonlat: [number, number] | null =
    Math.abs(a) <= 90 && Math.abs(b) > 90 && Math.abs(b) <= 180 ? [b, a] : Math.abs(b) <= 90 && Math.abs(a) > 90 && Math.abs(a) <= 180 ? [a, b] : null;
  if (lonlat) {
    const p = ctx.toPlane?.(lonlat[0], lonlat[1]);
    if (!p || p.length < 2) return { ok: false, why: "This site does not say where a latitude and longitude fall on it." };
    return at(p[0]!, p[1]!, "lonlat");
  }
  return at(a, b, "absolute");
}

/** How far a point may be from where the view is looking and still be a place on this site, feet: thirty miles. */
export const FAR_FT = 30 * 5280;

/** Why a point is no place on this site — it is further than `FAR_FT` from where the view looks — or "" if it is one.
 *  It is said as it was typed (two small numbers may have been read as a longitude and a latitude: where that put
 *  them is no help), and two plain numbers were probably meant from the last point: the words say how that is typed. */
export function tooFar(p: { x: number; y: number }, view: readonly [number, number], typed = ""): string {
  const d = Math.hypot(p.x - view[0], p.y - view[1]);
  if (d <= FAR_FT) return "";
  const t = typed.trim().replace(/\s+/g, " "), bare = t.replace(/ /g, "");
  return `${t ? `"${t}"` : place(p.x, p.y)} is ${Math.round(d / 5280).toLocaleString("en-US")} miles from here` + (/^[-\d.]+,[-\d.]+$/.test(bare) ? `: for a point from the last one, type @${bare}.` : ": not a place on this site.");
}
