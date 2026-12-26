// The hand on glass: a fingertip and a pencil, and what they need that a mouse does not.
//
// A fingertip covers the point it is placing, cannot hover, and has no Enter,
// Backspace or Esc under it. So, for a touch and only for a touch:
//
//   - with a tool in hand, a finger held still raises a magnifier above itself
//     with a crosshair on the exact point; the finger slides, and the point is
//     placed where it LIFTS, snapped as a click would be. A second finger drops
//     the placement and the two become the view's own pinch;
//   - with no tool in hand, a finger held still asks what is there (`PRESS`):
//     a feature's card, or the ground's own at that point;
//   - while there is something to finish, take back or put down, a bar under
//     the thumb says Done / Undo point / Cancel;
//   - while a pencil is down, and for a moment after, a touch is the hand
//     resting beside it and is nobody's gesture.
//
// Everything is decided event by event, from the event's own pointer type and
// its own clock (`gesture.ts`): the same screen is a blunt pointer under a
// thumb and a fine one under a pencil or a mouse a second later, and a slow
// frame between two events changes nothing about what the hand did. A mouse
// never reaches any of it: the desktop is as it was.
//
// This file stands IN FRONT of the view's other listeners (it listens on the
// window, in the capture phase) so that it can keep an event from all of them
// at once: the palm's, and a finger's once its press has been taken. What it
// takes from the hand that moves the view it takes by sending that hand the
// pointer's own `pointercancel`; what it gives back, by a `pointerdown`.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Tools } from "./tools.ts";
import { DRAWER } from "./table.ts";
import { type At, type InHand, type Pointer, HOLD_MS, LOUPE_PX, PRESS, PRESS_MS, Palm, barFor, blunt, heldUp, loupeAt, loupeSource, pointerOf, strays, verdict } from "./gesture.ts";

export type Touch = {
  /** A frame of the view was drawn: the magnifier, while it is up, copies its part of it. */
  frame(): void;
  /** What pointed last. */
  pointer(): Pointer;
  /** What the hand is doing, for the harness and the console. */
  state(): { pointer: Pointer; blunt: number; loupe: boolean; at: [number, number] | null; centre: [number, number] | null; snapped: boolean; bar: boolean; copies: number; copyMs: number };
};

type Hand = (NonNullable<InHand> & { snap?: string | null }) | null;

// The stylesheet's touch rules hang on this class. It starts as the device says its own first pointer is
// (before anything is drawn), and then follows the hand: a finger sets it, a mouse takes it away.
const COARSE = "(pointer: coarse)";
if (typeof document !== "undefined") document.body.classList.toggle("touch", matchMedia(COARSE).matches);

export function attachTouch(canvas: HTMLCanvasElement, engine: Engine, tools: Tools, kick: () => void): Touch {
  const body = document.body;
  const local = (e: { clientX: number; clientY: number }): [number, number] => { const r = canvas.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  /** The tool in hand as the engine says it (none, for a tool that is the page's own: the raindrop, the trace). */
  const inHand = (): Hand => JSON.parse(engine.tool_state()) as Hand;

  // ---- whose hand it is, event by event ----------------------------------------
  let last: Pointer = body.classList.contains("touch") ? "touch" : "mouse";
  let bluntNow = 1;
  /** How wide every nearness on the view is: the engine is told only when it changes. */
  const setBlunt = (k: number) => { if (k !== bluntNow) { bluntNow = k; engine.set_finger(k); } };
  setBlunt(blunt(last));
  const seen = (e: PointerEvent) => {
    const p = pointerOf(e.pointerType);
    if (p === last) return;
    last = p;
    // (a pencil is somebody who also has fingers on the glass: it leaves the class as it is)
    if (p !== "pen" && body.classList.contains("touch") !== (p === "touch")) { body.classList.toggle("touch", p === "touch"); syncBar(); }
    if (!placing) setBlunt(blunt(p));
  };

  // ---- the magnifier -----------------------------------------------------------
  const lens = document.createElement("div");
  lens.id = "loupe";
  lens.hidden = true;
  lens.setAttribute("aria-hidden", "true");
  const glass = document.createElement("canvas");
  lens.append(glass);
  body.append(lens);
  const ink = glass.getContext("2d")!;
  let centre: [number, number] | null = null;
  let copies = 0, copyMs = 0, snapped = false;
  /** Copy the view's own picture round the fingertip into the glass, enlarged, and draw the crosshair on the point. */
  const copy = () => {
    if (!placing) return;
    const t0 = performance.now();
    const ratio = Math.min(devicePixelRatio || 1, 3), W = Math.round(LOUPE_PX * ratio);
    if (glass.width !== W) glass.width = glass.height = W;
    const [sx, sy, side] = loupeSource(placing.x, placing.y, canvas.width / Math.max(1, canvas.clientWidth));
    ink.fillStyle = "#0b1013";
    ink.fillRect(0, 0, W, W);
    // the part of that square that is on the picture (at the view's edge some of it is not)
    const [x0, y0, x1, y1] = [Math.max(0, sx), Math.max(0, sy), Math.min(canvas.width, sx + side), Math.min(canvas.height, sy + side)];
    ink.imageSmoothingEnabled = true;
    ink.imageSmoothingQuality = "high";
    if (x1 > x0 && y1 > y0) ink.drawImage(canvas, x0, y0, x1 - x0, y1 - y0, ((x0 - sx) / side) * W, ((y0 - sy) / side) * W, ((x1 - x0) / side) * W, ((y1 - y0) / side) * W);
    // the crosshair: four arms that stop short of the point itself, dark under light so it reads on any ground
    const c = W / 2, [a, b] = [5 * ratio, 15 * ratio];
    for (const [wide, colour] of [[3.2 * ratio, "rgba(8, 12, 15, 0.8)"], [1.4 * ratio, snapped ? "#ffd166" : "#ffffff"]] as [number, string][]) {
      ink.lineWidth = wide;
      ink.strokeStyle = colour;
      ink.lineCap = "round";
      ink.beginPath();
      for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]] as [number, number][]) { ink.moveTo(c + dx * a, c + dy * a); ink.lineTo(c + dx * b, c + dy * b); }
      ink.stroke();
    }
    copies++;
    copyMs = performance.now() - t0;
    // (the glass is shown with its first picture, never empty)
    lens.hidden = false;
  };
  const lensTo = (x: number, y: number) => {
    const r = canvas.getBoundingClientRect();
    centre = loupeAt(x, y, r.width, r.height);
    lens.style.transform = `translate(${Math.round(r.left + centre[0] - LOUPE_PX / 2)}px, ${Math.round(r.top + centre[1] - LOUPE_PX / 2)}px)`;
  };

  // ---- a point being placed under the magnifier ----------------------------------
  let placing: { id: number; x: number; y: number } | null = null;
  /** The sketch follows the fingertip; the next frame is drawn whatever else, and copied into the glass. */
  const aim = (x: number, y: number) => {
    if (!placing) return;
    placing.x = x; placing.y = y;
    tools.move(x, y);
    // (a point the crosshair has snapped to is said by the ring, as the tool's line says it by name)
    snapped = !!inHand()?.snap;
    lens.classList.toggle("snap", snapped);
    lensTo(x, y);
    engine.redraw();
    kick();
  };
  const place = (id: number, x: number, y: number) => {
    placing = { id, x, y };
    // under the crosshair the aim is as fine as a mouse's: what it snaps to is what is seen in the glass
    setBlunt(1);
    aim(x, y);
  };
  /** The placement ends: with its point, where the finger lifted, or with none. */
  const placed = (keep: boolean) => {
    const p = placing;
    if (!p) return;
    if (keep) tools.click(p.x, p.y);
    placing = null;
    centre = null;
    snapped = false;
    lens.hidden = true;
    lens.classList.remove("snap");
    setBlunt(blunt(last));
    kick();
  };

  // ---- a press: a finger down on the view, until it is known what it is -----------
  type Press = { id: number; down: At; now: At; strayed: boolean; armed: boolean; ms: number; timer: number; due: number; again: number };
  let press: Press | null = null;
  /** The touches on the view that are somebody's gesture, and where each went down. */
  const fingers = new Map<number, At>();
  /** Pointers whose events nobody is to see again until they lift: the palm's, and a finger's whose press was taken. */
  const spent = new Set<number>();
  const palm = new Palm();
  /** An event this file sent itself is on its way past. */
  let own = false;
  /** Tell the view's own listeners that a finger has gone (`pointercancel`) or is theirs again (`pointerdown`). */
  const send = (type: "pointerdown" | "pointercancel", id: number, x: number, y: number) => {
    const r = canvas.getBoundingClientRect();
    own = true;
    try { canvas.dispatchEvent(new PointerEvent(type, { pointerId: id, pointerType: "touch", isPrimary: true, button: 0, buttons: type === "pointerdown" ? 1 : 0, clientX: x + r.left, clientY: y + r.top, bubbles: true, cancelable: true })); }
    catch { /* a pointer the browser has already let go cannot be handed back: the view simply does not have it */ }
    finally { own = false; }
  };
  const drop = () => { if (press) { clearTimeout(press.timer); press = null; } };
  /** The press is a hold: the finger is taken from the hand that moves the view, and is the magnifier's or the question's. */
  const held = (p: Press, lifted: boolean) => {
    drop();
    send("pointercancel", p.id, p.now.x, p.now.y);
    try { navigator.vibrate?.(8); } catch { /* no buzz: nothing depends on it */ }
    if (p.armed) {
      place(p.id, p.now.x, p.now.y);
      // (a hold the page only heard of at the lift: the point goes where the finger was, with no glass to show)
      if (lifted) placed(true);
    } else {
      if (!lifted) spent.add(p.id);
      document.dispatchEvent(new CustomEvent(PRESS, { detail: { x: p.now.x, y: p.now.y } }));
    }
  };
  /** Events the browser has taken in and not yet handed to the page (where it will say). */
  const waiting = (): boolean => { try { return !!(navigator as unknown as { scheduling?: { isInputPending?(o: { includeContinuous: boolean }): boolean } }).scheduling?.isInputPending?.({ includeContinuous: true }); } catch { return false; } };
  const ring = () => {
    const p = press;
    if (!p) return;
    // a timer that rings late rang because the page was busy, and the lift or the move that makes this a tap
    // or a drag may be waiting behind it: the events are let through (two frames' worth) before the clock is believed
    if ((p.again === 0 && heldUp(p.due, performance.now())) || (p.again < 4 && waiting())) { p.again++; p.timer = window.setTimeout(ring, 34); return; }
    held(p, false);
  };

  const onView = (e: PointerEvent) => e.target === canvas;
  const eat = (e: Event) => { e.stopImmediatePropagation(); };
  // A tap belongs to what was under the finger when it went down. A tap on the view can raise a card under
  // that very finger, and the browser sends the tap's `click` afterwards, to whatever is there by then: a
  // button of the card that nobody pressed. A finger that went down on the view clicks the view or nothing.
  let downOnView = false;
  addEventListener("click", e => {
    if ((e as PointerEvent).pointerType === "touch" && downOnView && e.target !== canvas) { eat(e); e.preventDefault(); }
  }, true);
  addEventListener("pointerdown", e => {
    if (own) return;
    seen(e);
    if (e.pointerType === "touch" && e.isPrimary) downOnView = onView(e);
    if (e.pointerType === "pen") {
      // the tip is down: every finger on the view is the hand that holds it
      palm.penDown();
      placed(false);
      drop();
      for (const [id, at] of fingers) { send("pointercancel", id, at.x, at.y); spent.add(id); }
      fingers.clear();
      return;
    }
    if (e.pointerType !== "touch" || !onView(e)) return;
    if (palm.rests(e.timeStamp)) { spent.add(e.pointerId); eat(e); return; }
    const [x, y] = local(e), at = { x, y, t: e.timeStamp };
    const hand = inHand();
    // a redline is one finger's stroke: a second finger is not another
    if (hand?.kind === "redline" && fingers.size) { spent.add(e.pointerId); eat(e); return; }
    fingers.set(e.pointerId, at);
    if (fingers.size > 1) {
      // two fingers are the view's: a press is not one, and a placement is dropped and its finger given back
      drop();
      const p = placing;
      if (p) { placed(false); send("pointerdown", p.id, p.x, p.y); }
      return;
    }
    if (hand?.kind === "redline" || tools.editing()) return;
    const armed = tools.active();
    const ms = armed ? HOLD_MS : PRESS_MS;
    press = { id: e.pointerId, down: at, now: at, strayed: false, armed, ms, due: at.t + ms, again: 0, timer: window.setTimeout(ring, Math.max(0, at.t + ms - performance.now())) };
  }, true);
  addEventListener("pointermove", e => {
    if (own) return;
    seen(e);
    if (spent.has(e.pointerId)) { eat(e); return; }
    if (placing?.id === e.pointerId) { aim(...local(e)); eat(e); return; }
    const p = press;
    if (!p || p.id !== e.pointerId) return;
    const [x, y] = local(e);
    p.now = { x, y, t: e.timeStamp };
    p.strayed ||= strays(p.down, p.now, "touch");
    const v = verdict(p.down, p.now, false, p.strayed, p.ms);
    if (v === "drag") drop();
    else if (v === "hold") { held(p, false); eat(e); }
  }, true);
  const lift = (e: PointerEvent) => {
    if (own) return;
    if (e.pointerType === "pen") { palm.penUp(e.timeStamp); return; }
    fingers.delete(e.pointerId);
    if (spent.delete(e.pointerId)) { eat(e); return; }
    if (placing?.id === e.pointerId) {
      if (e.type === "pointerup") { const [x, y] = local(e); placing.x = x; placing.y = y; }
      placed(e.type === "pointerup");
      eat(e);
      return;
    }
    const p = press;
    if (!p || p.id !== e.pointerId) return;
    const [x, y] = local(e);
    p.now = { x, y, t: e.timeStamp };
    p.strayed ||= strays(p.down, p.now, "touch");
    // by the glass's own clock: a finger that was still for long enough was holding, whenever the page heard of it
    if (e.type === "pointerup" && verdict(p.down, p.now, true, p.strayed, p.ms) === "hold") { held(p, true); eat(e); }
    else drop();
  };
  addEventListener("pointerup", lift, true);
  addEventListener("pointercancel", lift, true);

  // ---- the bar under the thumb ---------------------------------------------------
  const bar = document.createElement("nav");
  bar.id = "done";
  bar.className = "glass";
  bar.hidden = true;
  bar.setAttribute("aria-label", "The sketch in hand");
  const button = (cls: string, text: string, title: string, act: () => void) => {
    const b = document.createElement("button");
    b.className = cls;
    b.textContent = text;
    b.title = title;
    b.onclick = act;
    bar.append(b);
    return b;
  };
  const stopBtn = button("stop", "Cancel", "Put the tool down: what was not finished is dropped", () => tools.stop());
  const backBtn = button("back", "Undo point", "Take back the last point", () => { tools.back(); });
  // (a sketch that is not yet enough is refused in words, by the tool itself)
  const doneBtn = button("go", "Done", "Finish", () => { if (tools.editing()) tools.edit(-1); else tools.finish(); });
  body.append(bar);
  function syncBar(): void {
    const b = body.classList.contains("touch") ? barFor(inHand(), tools.editing()) : null;
    bar.hidden = !b;
    body.classList.toggle("sketching", !!b);
    if (!b) return;
    stopBtn.hidden = !b.cancel;
    backBtn.hidden = !b.undo;
    doneBtn.hidden = b.done === false;
    doneBtn.setAttribute("aria-disabled", String(b.done === "wait"));
  }
  // the tool's own line is written whenever what is in hand changes: the bar follows it
  new MutationObserver(syncBar).observe(document.getElementById("mode")!, { attributes: true, childList: true, characterData: true, subtree: true });
  new MutationObserver(syncBar).observe(canvas, { attributes: true, attributeFilter: ["class"] });
  syncBar();

  // ---- the tools' bar, where it is wider than the glass: it scrolls, and the tool in hand is in sight
  const tb = document.getElementById("tools")!;
  const edges = () => { tb.toggleAttribute("data-more", tb.hasAttribute("data-scroll") && tb.scrollLeft > 2); };
  tb.addEventListener("scroll", edges, { passive: true });
  // (whether it scrolls at all is the stylesheet's to know: only then are undo and redo pinned over its end.
  // Pinning takes the bar's own 4 px of padding there, so it is un-pinned only with that much to spare.)
  const fits = () => {
    // (under a mouse the bar is as it always was: nothing is marked on it)
    const over = body.classList.contains("touch") ? tb.scrollWidth - tb.clientWidth : -Infinity;
    if (tb.hasAttribute("data-scroll") ? over < -4 : over > 1) tb.toggleAttribute("data-scroll");
    edges();
  };
  new ResizeObserver(fits).observe(tb);
  new MutationObserver(fits).observe(body, { attributes: true, attributeFilter: ["class"] });
  new MutationObserver(() => {
    const on = tb.querySelector<HTMLElement>('[aria-pressed="true"]');
    if (!on || !tb.hasAttribute("data-scroll")) return;
    // (the last two buttons are pinned over the bar's right end: in sight means clear of them)
    const pinned = [...tb.querySelectorAll<HTMLElement>("#undo, #redo")].reduce((w, b) => w + (getComputedStyle(b).position === "sticky" ? b.offsetWidth : 0), 0);
    const [l, r] = [on.offsetLeft - 8, on.offsetLeft + on.offsetWidth + 8 + pinned];
    if (l < tb.scrollLeft) tb.scrollLeft = l;
    else if (r > tb.scrollLeft + tb.clientWidth) tb.scrollLeft = r - tb.clientWidth;
  }).observe(tb, { attributes: true, attributeFilter: ["aria-pressed"], subtree: true });

  // ---- where the view's own buttons end, for the stylesheet: on a phone they stand in the top corner, and a card
  // or a drawer rising from the foot stops short of them however many they are
  const nav = document.getElementById("nav")!;
  const foot = () => {
    if (body.classList.contains("touch")) body.style.setProperty("--nav-foot", `${Math.ceil(nav.getBoundingClientRect().bottom)}px`);
    else body.style.removeProperty("--nav-foot");
  };
  new ResizeObserver(foot).observe(nav);
  new MutationObserver(foot).observe(body, { attributes: true, attributeFilter: ["class"] });
  addEventListener("resize", foot);
  foot();

  // ---- a drawer on a phone takes the foot of the screen: the layers panel is not left standing over the rest
  const phone = matchMedia("(max-width: 600px)");
  document.addEventListener(DRAWER, () => {
    const panel = document.getElementById("layers")!;
    if (body.classList.contains("touch") && phone.matches && !panel.hidden) document.getElementById("layersBtn")!.click();
  });

  return {
    frame: copy,
    pointer: () => last,
    state: () => ({ pointer: last, blunt: bluntNow, loupe: !lens.hidden, at: placing ? [placing.x, placing.y] : null, centre, snapped, bar: !bar.hidden, copies, copyMs }),
  };
}
