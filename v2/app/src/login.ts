// What is seen while the password is asked for, and as it is let go of.
//
// gate.ts owns every rule: who is let in, for how long, and what hears a key. This is only the picture in front of it:
// the site, scanned into being by a line of light out of its own lidar (login.scene.ts, drawn in a worker of its own);
// a ring of light through the ground for each key; a shudder for the wrong password; and for the right one the way
// down through the points, which let go of the ground as the app shows through it. It is started only when the gate
// goes up, and everything it took (the thread, the graphics, the canvas) is given back when the gate comes down.

import "./tokens.css";
import "./login.css";
import Drawer from "./login.worker.ts?worker&inline";
import type { FromScene, ToScene } from "./login.worker.ts";
import { DIVE, HANDOVER } from "./login.scene.ts";
import { drawStill } from "./login.still.ts";
import { BODY } from "./login.relief.ts";

export type Login = {
  /** The gate has gone up (`again`: back from being locked, which is the shorter way in). */
  arrive(again: boolean): void;
  /** How the app's own start is going, in the gate's words. "Ready" when there is something to go to. */
  status(text: string): void;
  wrong(): void;
  /** Let in: go, as soon as there is something to go to. Says when the app begins to show (it moves from then on), and when it is over. */
  leave(shows: () => void, done: () => void): void;
};

/** As fine as it is worth drawing: points of light gain nothing past this, and a large screen would pay for it in every frame. */
const fineness = (w: number, h: number) => Math.min(devicePixelRatio || 1, w < 900 ? 2 : 1.5, Math.max(1, Math.sqrt(3.7e6 / Math.max(1, w * h))));

export function login(cover: HTMLElement): Login {
  const input = cover.querySelector("input")!, field = cover.querySelector<HTMLElement>(".field")!;
  const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
  let canvas: HTMLCanvasElement | null = null, meanwhile: HTMLCanvasElement | null = null, worker: Worker | null = null, watch: ResizeObserver | null = null;
  let drawn = false, ready = false, going = false, waiting: (() => void) | null = null, shows: (() => void) | null = null, over: (() => void) | null = null, length = 0;
  let heard: (() => void) | null = null;
  const say = (m: ToScene, give: Transferable[] = []) => worker?.postMessage(m, give);
  // (the gate is the window: asking the page for its size would have it laid out before it has to be)
  const box = () => { const w = Math.max(1, innerWidth), h = Math.max(1, innerHeight); return { w, h, dpr: fineness(w, h) }; };

  /** A canvas beneath the scene's own, for a picture to be going on with. */
  const under = () => { const c = document.createElement("canvas"); c.setAttribute("aria-hidden", "true"); cover.prepend(c); return c; };
  const still = (c: HTMLCanvasElement) => { const { w, h, dpr } = box(); try { drawStill(c, BODY, w, h, dpr); } catch { c.remove(); } };
  const sheet = () => {
    canvas?.remove();
    canvas = document.createElement("canvas");
    canvas.setAttribute("aria-hidden", "true");
    cover.prepend(canvas);
    return canvas;
  };
  /** No WebGL2, or no thread to draw it in: the same ground, drawn once. */
  const flat = () => {
    worker?.terminate();
    worker = null;
    meanwhile?.remove();
    meanwhile = null;
    still(sheet());
    cover.classList.add("flat");
  };
  const begin = (again: boolean) => {
    const c = sheet(), { w, h, dpr } = box();
    drawn = false;
    if (typeof Worker === "undefined" || !("transferControlToOffscreen" in c)) { flat(); return; }
    try {
      const mine = worker = new Drawer();
      mine.onmessage = (e: MessageEvent<FromScene>) => {
        if (worker !== mine) return;
        if (e.data.t === "drawn") { drawn = true; cover.classList.add("drawn"); const m = meanwhile; meanwhile = null; if (m) setTimeout(() => m.remove(), 700); }
        else if (e.data.t === "later") still(meanwhile ??= under());
        else if (e.data.t === "none") flat();
        else heard?.();
      };
      mine.onerror = () => { if (worker === mine && !drawn) flat(); };
      const off = c.transferControlToOffscreen();
      say({ t: "start", canvas: off, body: BODY, width: Math.round(w * dpr), height: Math.round(h * dpr), dpr, still: calm(), brief: again, ready }, [off]);
    } catch { flat(); }
  };

  const place = () => {
    // a keyboard on the glass takes the lower half of it: the field stands above it, wherever the browser has put the page
    const v = visualViewport, whole = innerHeight, foot = v ? Math.min(whole, v.offsetTop + v.height) : whole;
    cover.style.setProperty("--foot", `${Math.max(0, Math.round(whole - foot))}px`);
    cover.classList.toggle("keyed", whole - foot > 120);
    cover.classList.toggle("low", foot - (v?.offsetTop ?? 0) < 420);
  };
  const resize = () => {
    place();
    const { w, h, dpr } = box();
    if (meanwhile) still(meanwhile);
    if (worker) say({ t: "size", width: Math.round(w * dpr), height: Math.round(h * dpr), dpr });
    else if (cover.classList.contains("flat")) flat();
  };

  const show = () => { const f = shows; shows = null; f?.(); };
  const clear = () => {
    watch?.disconnect();
    watch = null;
    if (worker) { const w = worker; say({ t: "free" }); worker = null; setTimeout(() => w.terminate(), 500); }
    canvas?.remove();
    meanwhile?.remove();
    canvas = meanwhile = null;
    going = false;
    over = waiting = shows = null;
  };
  const finish = () => { const f = over; if (!f) return; show(); clear(); f(); };

  const go = (done: () => void) => {
    going = true;
    over = done;
    cover.classList.remove("holding");
    const flight = worker !== null && drawn && !calm();
    cover.classList.add("leaving", ...(flight ? ["down"] : []));
    if (flight) say({ t: "leave" });
    const mine = over;
    if (flight) setTimeout(() => { if (over === mine) show(); }, HANDOVER * DIVE * 1000); else show();
    setTimeout(() => { if (over === mine) finish(); }, flight ? DIVE * 1000 : calm() ? 200 : 420);
  };

  // in a hurry: any key or press while it is on its way is the end of it
  const skip = (e: Event) => { if (going && !(e instanceof KeyboardEvent && e.repeat)) { cover.classList.add("cut"); show(); const mine = over; setTimeout(() => { if (over === mine) finish(); }, 130); } };
  for (const t of ["keydown", "pointerdown"]) document.addEventListener(t, skip, { capture: true, passive: true });

  // the hand over the ground
  let hand: { x: number; y: number; on: boolean } | null = null;
  const point = (e: PointerEvent, on: boolean) => {
    if (!worker || going) return;
    const send = hand === null, { w, h } = box();
    hand = { x: (e.clientX / w) * 2 - 1, y: 1 - (e.clientY / h) * 2, on };
    if (send) requestAnimationFrame(() => { if (hand) say({ t: "hand", ...hand }); hand = null; });
  };
  cover.addEventListener("pointermove", e => point(e, true));
  cover.addEventListener("pointerdown", e => point(e, true));
  cover.addEventListener("pointerleave", e => point(e, false));
  cover.addEventListener("pointerup", e => { if (e.pointerType !== "mouse") point(e, false); });

  // each key is felt in the ground under the field, along it as the word grows
  const strike = (hard: number) => {
    const r = field.getBoundingClientRect(), { w, h } = box();
    say({ t: "strike", x: ((r.left + Math.min(r.width - 60, 20 + length * 12)) / w) * 2 - 1, y: 1 - ((r.top + r.height / 2) / h) * 2, hard });
  };
  input.addEventListener("input", () => {
    const n = input.value.length, more = n > length;
    length = n;
    cover.classList.toggle("typed", n > 0);
    strike(more ? 0.75 : 0.35);
  });

  addEventListener("visibilitychange", () => say({ t: "sleep", on: document.hidden }), true);
  visualViewport?.addEventListener("resize", () => { if (!cover.hidden) place(); });
  visualViewport?.addEventListener("scroll", () => { if (!cover.hidden) place(); });

  // for pictures of a moment: the scene held at a time (and, `gone`, let in at another)
  Object.assign(cover, { clock: (at: number | null, gone?: number) => new Promise<void>(r => { heard = r; say({ t: "clock", at, ...(gone === undefined ? {} : { gone }) }); if (at === null || !worker) r(); }) });

  return {
    arrive(again) {
      clear();
      cover.classList.remove("leaving", "down", "cut", "holding", "wrong", "typed", "drawn", "flat");
      cover.classList.toggle("again", again);
      input.readOnly = false;
      length = 0;
      begin(again);
      place();
      let first = true;
      watch = new ResizeObserver(() => { if (first) first = false; else resize(); });
      watch.observe(cover);
    },
    status(text) {
      // what there is to say of the start is what has come: the page, the engine and the site's index, the first view
      ready = text === "Ready";
      const failed = !ready && !/^Loading/.test(text);
      cover.style.setProperty("--load", ready ? "1" : /\d/.test(text) ? "0.8" : "0.3");
      cover.classList.toggle("ready", ready);
      if (ready) say({ t: "begin" });
      if (waiting && (ready || failed)) { const f = waiting; waiting = null; if (ready) go(f); else { show(); clear(); f(); } }
    },
    wrong() {
      cover.classList.remove("wrong");
      void cover.offsetWidth;   // (from the start again)
      cover.classList.add("wrong");
      strike(-1);
    },
    leave(begins, done) {
      shows = begins;
      input.blur();
      input.readOnly = true;
      if (ready || document.getElementById("fatal")?.hidden === false) { go(done); return; }
      // let in before there is anything to go to: the line goes on over the ground until there is
      waiting = done;
      cover.classList.add("holding");
    },
  };
}
