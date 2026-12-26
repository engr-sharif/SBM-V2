// What a press on the glass amounts to: the arithmetic of the hand, with no page in it.
//
// Everything here is decided from the EVENTS' own clock and places: a press is
// a tap, a hold or a drag by what its events said, never by when the page got
// round to handling them — a slow frame between a finger going down and coming
// up must not turn a tap into a hold. `touch.ts` wires these to the page;
// `test/gesture.test.mjs` runs them in node.

/** A finger held still on the view with no tool in hand: sent to the page with where, in the view's pixels (`{x, y}`). */
export const PRESS = "sbv2:press";

/** What is pointing: the kinds a pointer event names. */
export type Pointer = "mouse" | "pen" | "touch";
export const pointerOf = (type: string): Pointer => (type === "touch" ? "touch" : type === "pen" ? "pen" : "mouse");

/** A press let go within this long, where it went down, is a click (the view's own rule, for every pointer). */
export const TAP_MS = 350;
/** A finger held still this long with a tool in hand is placing a point under the magnifier.
 *  The same instant a tap stops being one: every lift of a still finger does something. */
export const HOLD_MS = TAP_MS;
/** A finger held still this long with no tool in hand is asking what is there. */
export const PRESS_MS = 500;
/** A finger that arrives while the pencil is down, or this soon after it lifted, is the hand resting: not a gesture. */
export const PALM_MS = 150;

/** How far a pointer may drift, pixels, and still be where it went down: a fingertip rolls as it lifts, a mouse and a pen's tip do not. */
export const slop = (p: Pointer): number => (p === "touch" ? 10 : 4);
/** How blunt a pointer is: what every nearness measured in pixels is multiplied by (a fingertip is twice a mouse). */
export const blunt = (p: Pointer): number => (p === "touch" ? 2 : 1);

export type At = { x: number; y: number; t: number };
export type Verdict = "wait" | "tap" | "hold" | "drag";

/** A press, from the event that began it to one of its own later events (or to a clock's tick, with `lifted` false).
 *  `strayed`: it has at some time been further than its slop from where it began (see `strays`). */
export function verdict(down: At, now: At, lifted: boolean, strayed: boolean, holdMs: number): Verdict {
  if (strayed) return "drag";
  if (now.t - down.t >= holdMs) return "hold";
  return lifted ? "tap" : "wait";
}
export const strays = (down: At, now: At, p: Pointer): boolean => Math.hypot(now.x - down.x, now.y - down.y) > slop(p);

/** A timer that was to ring at `due` and rang at `now`: when it is this late the page was held up, and
 *  events that happened meanwhile (the lift that makes the press a tap) may still be waiting their turn. */
export const LATE_MS = 40;
export const heldUp = (due: number, now: number): boolean => now - due > LATE_MS;

/** The pencil and the palm: which touches are the hand resting beside the tip. */
export class Palm {
  private down = 0;
  private lifted = -Infinity;
  penDown(): void { this.down++; }
  penUp(t: number): void { this.down = Math.max(0, this.down - 1); if (!this.down) this.lifted = t; }
  /** A touch that begins at `t` is the palm. */
  rests(t: number): boolean { return this.down > 0 || t - this.lifted < PALM_MS; }
}

/** The magnifier: its width on the glass, how much it enlarges, and how far its centre stands off the fingertip. */
export const LOUPE_PX = 120, LOUPE_ZOOM = 2.5, LOUPE_OFF = 96;
/** Where the magnifier's centre goes for a finger at (x, y) on a view w by h: straight above the fingertip,
 *  clear of the finger; where there is no room above, beside it on the side with more room (the hand comes
 *  from below, so never under); always whole inside the view. */
export function loupeAt(x: number, y: number, w: number, h: number): [number, number] {
  const r = LOUPE_PX / 2, edge = 6;
  const keep = (v: number, max: number) => Math.min(Math.max(v, r + edge), Math.max(r + edge, max - r - edge));
  if (y - LOUPE_OFF - r >= edge) return [keep(x, w), y - LOUPE_OFF];
  const side = x > w / 2 ? -1 : 1;
  return [keep(x + side * LOUPE_OFF, w), keep(y - r / 2, h)];
}
/** The square of the view's own picture the magnifier shows, in the picture's pixels (`scale` of them to a
 *  CSS pixel): `[x, y, side]`, centred on the fingertip. It may hang over the picture's edge. */
export function loupeSource(x: number, y: number, scale: number): [number, number, number] {
  const side = (LOUPE_PX / LOUPE_ZOOM) * scale;
  return [x * scale - side / 2, y * scale - side / 2, side];
}

/** What the tool in hand is, as the bar under the thumb needs to know it. */
export type InHand = { kind: string; points: number } | null;
/** The bar's three buttons: absent, there, or there but not yet (`"wait"`: the sketch is not yet enough to keep). */
export type Bar = { done: boolean | "wait"; undo: boolean; cancel: boolean };
/** The fewest points a sketch is kept with. */
const ENOUGH: Record<string, number> = { distance: 2, area: 3, fence: 2 };
/** What is done to a feature rather than drawn: begun from its card, so only the bar puts it down. */
const OPS = new Set(["move", "copy", "rotate", "mirror", "offset"]);
/** The bar for what is in hand; null when there is nothing a thumb could finish, take back or put down
 *  (a tool with no point placed yet is put down by its own button). */
export function barFor(hand: InHand, editing: boolean): Bar | null {
  if (editing) return { done: true, undo: false, cancel: false };
  if (!hand) return null;
  if (OPS.has(hand.kind)) return { done: false, undo: hand.points > 0, cancel: true };
  if (hand.points < 1) return null;
  const need = ENOUGH[hand.kind];
  return { done: need === undefined ? false : hand.points >= need ? true : "wait", undo: true, cancel: true };
}
