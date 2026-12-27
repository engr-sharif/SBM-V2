// The hand: pointer, wheel, touch and keys, turned into the rig's gestures.
//
// Every gesture is timed by the EVENT's own clock (`timeStamp`), never by when
// it was handled: a slow frame between two events must not change how fast the
// hand was moving when it let go.

import type { Engine } from "./pkg/sbmm_web.js";
import { PRESS, slop } from "./gesture.ts";

/** A dozen listeners ask where the view is on the page at every move of the pointer, and each asking makes the browser
 *  lay the whole page out again if anything on it was written since. It hardly ever moves: it is asked for real when
 *  the window or the view has changed size, and twice a second in case it was moved by something else. */
export function holdPlace(canvas: HTMLCanvasElement): void {
  const real = canvas.getBoundingClientRect.bind(canvas);
  let was = real(), when = performance.now();
  const forget = () => { when = -1e9; };
  addEventListener("resize", forget);
  addEventListener("scroll", forget, true);
  canvas.addEventListener("pointerdown", forget, true);
  new ResizeObserver(forget).observe(canvas);
  canvas.getBoundingClientRect = () => {
    const now = performance.now();
    if (now - when > 500) { was = real(); when = now; }
    return was;
  };
}

const GRAB = 0, DRAG = 1, RELEASE = 2, ORBIT = 3, ORBIT_DRAG = 4;

export function attachInput(canvas: HTMLCanvasElement, engine: Engine, kick: () => void): void {
  const at = (e: { clientX: number; clientY: number }): [number, number] => {
    const r = canvas.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  const touches = new Map<number, [number, number]>();
  /** Where the right button went down, while it has not moved. */
  let asks: [number, number] | null = null;
  let mode: "none" | "pan" | "orbit" | "pinch" = "none";

  const pinchNow = (): [number, number, number, number] => {
    const [a, b] = [...touches.values()] as [[number, number], [number, number]];
    return [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, Math.hypot(b[0] - a[0], b[1] - a[1]), Math.atan2(b[1] - a[1], b[0] - a[0])];
  };

  canvas.addEventListener("pointerdown", e => {
    // (a mouse the view holds cannot be captured as well: walk.ts)
    try { canvas.setPointerCapture(e.pointerId); } catch { /* it goes on without */ }
    const [x, y] = at(e);
    asks = e.button === 2 && e.pointerType === "mouse" ? [x, y] : null;
    if (e.pointerType === "touch") {
      touches.set(e.pointerId, [x, y]);
      if (touches.size === 2) {
        if (mode !== "none") engine.pointer(RELEASE, x, y, e.timeStamp);
        mode = "pinch";
        engine.pinch(true, ...pinchNow());
        kick();
        return;
      }
      if (touches.size > 2) return;
    }
    const orbit = e.button === 2 || e.button === 1 || (e.button === 0 && (e.ctrlKey || e.shiftKey));
    mode = orbit ? "orbit" : "pan";
    engine.pointer(orbit ? ORBIT : GRAB, x, y, e.timeStamp);
    canvas.classList.toggle("orbiting", orbit);
    canvas.classList.toggle("grabbing", !orbit);
    kick();
  });

  canvas.addEventListener("pointermove", e => {
    const [x, y] = at(e);
    if (asks && Math.hypot(x - asks[0], y - asks[1]) > slop("mouse")) asks = null;
    if (e.pointerType === "touch" && touches.has(e.pointerId)) touches.set(e.pointerId, [x, y]);
    if (mode === "pinch" && touches.size === 2) engine.pinch(false, ...pinchNow());
    else if (mode === "pan") engine.pointer(DRAG, x, y, e.timeStamp);
    else if (mode === "orbit") engine.pointer(ORBIT_DRAG, x, y, e.timeStamp);
    else return;
    kick();
  });

  const up = (e: PointerEvent) => {
    touches.delete(e.pointerId);
    if (mode === "none") return;
    const [x, y] = at(e);
    engine.pointer(RELEASE, x, y, e.timeStamp);
    mode = "none";
    // one finger left on the glass carries on as a pan
    if (touches.size === 1) {
      const [p] = [...touches.values()] as [[number, number]];
      mode = "pan";
      engine.pointer(GRAB, p[0], p[1], e.timeStamp);
    }
    canvas.classList.remove("orbiting", "grabbing");
    // a right click that went nowhere asks what is there, as a finger held still does: the ground's own card, or a thing's
    if (asks && e.type === "pointerup" && !canvas.classList.contains("tool")) document.dispatchEvent(new CustomEvent(PRESS, { detail: { x, y } }));
    asks = null;
    kick();
  };
  canvas.addEventListener("pointerup", up);
  canvas.addEventListener("pointercancel", up);
  canvas.addEventListener("contextmenu", e => e.preventDefault());

  canvas.addEventListener(
    "wheel",
    e => {
      e.preventDefault();
      const [x, y] = at(e);
      // a line is ~16 px; ctrl+wheel is a trackpad pinch, which reports small deltas
      const px = e.deltaY * (e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 400 : 1);
      const amount = Math.max(-0.7, Math.min(0.7, px * (e.ctrlKey ? 0.012 : 0.0018)));
      engine.zoom(x, y, amount);
      kick();
    },
    { passive: false },
  );

  canvas.addEventListener("dblclick", e => {
    // with a tool in hand a double-click finishes its sketch (tools.ts)
    if (canvas.classList.contains("tool")) return;
    const [x, y] = at(e);
    // on foot there is nothing to come closer to: one goes there
    if (engine.walk().length) {
      if (engine.walk_there(x, y, matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : NaN)) document.getElementById("card")!.hidden = true;
      kick();
      return;
    }
    engine.zoom(x, y, e.shiftKey ? 0.9 : -0.9);
    kick();
  });
}
