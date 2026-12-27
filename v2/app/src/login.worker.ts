// Draws the login's scene (login.scene.ts) on a canvas handed over by the page, in a thread of its own: the app starts
// up on the page meanwhile, and neither waits for the other.

import { createScene, graphics, DIVE, type Scene } from "./login.scene.ts";

export type ToScene =
  | { t: "start"; canvas: OffscreenCanvas; body: string; width: number; height: number; dpr: number; still: boolean; brief: boolean; ready: boolean }
  | { t: "size"; width: number; height: number; dpr: number }
  | { t: "hand"; x: number; y: number; on: boolean }
  | { t: "strike"; x: number; y: number; hard: number }
  /** The app has started: a renderer in software may have the processors now. */
  | { t: "begin" }
  | { t: "leave" }
  | { t: "free" }
  | { t: "sleep"; on: boolean }
  /** Hold the clock at a moment (seconds), or let it run again: for pictures of a moment. */
  | { t: "clock"; at: number | null; gone?: number };
export type FromScene = { t: "drawn"; ms: number; software: boolean } | { t: "none" } | { t: "later" } | { t: "at"; at: number };

const say = (m: FromScene) => postMessage(m);
const ask: (f: () => void) => void = typeof requestAnimationFrame === "function" ? f => { requestAnimationFrame(f); } : f => { setTimeout(f, 16); };

let scene: Scene | null = null;
let begin: (() => void) | null = null;
let still = false, brief = false, asleep = false, asked = false, told = false;
let t = 0, was = 0, gone: number | undefined, held: number | null = null, born = 0;
// what the window is, and how much of it is drawn: both come down on a machine that cannot keep up
let win = { width: 1, height: 1, dpr: 1 }, fine = 1, share = 1;
let slow = 0, seen = 0;
/** Drawn until this moment of the scene's, and then left as it is until a hand or a key is felt: a login nobody is at takes nothing from the machine. */
let until = 90;

const resize = () => scene!.size({ width: Math.round(win.width * fine), height: Math.round(win.height * fine), dpr: win.dpr * fine });
const quality = (f: number, s: number) => { if (f !== fine) { fine = f; resize(); } share = s; scene!.budget(s); };

function draw(): void {
  asked = false;
  if (!scene || asleep) return;
  const now = performance.now(), dt = was ? (now - was) / 1000 : 0;
  // (a stall is not made up for by a jump, until it is time to go: that is by the clock)
  if (held === null) t += gone === undefined ? Math.min(dt, scene.software ? 0.25 : 0.1) : dt;
  was = now;
  scene.draw({ t: held ?? t, gone, still, brief });
  if (!told) { told = true; say({ t: "drawn", ms: performance.now() - born, software: scene.software }); }
  if (held !== null) { say({ t: "at", at: held }); return; }
  if (still) return;
  if (gone !== undefined && t > gone + DIVE) { scene.free(); scene = null; return; }
  // a machine that draws this slower than it can be watched is given less to draw, a step at a time
  if (dt > 0 && dt < 1 && !scene.software) {
    seen++;
    slow = slow * 0.9 + dt * 0.1;
    if (seen > 30 && slow > 0.024 && share > 0.15) { quality(Math.max(0.6, fine * 0.85), share * 0.6); seen = 0; slow = 0; }
  }
  next();
}
function next(): void {
  if (asked || asleep || !scene) return;
  asked = true;
  // (a renderer in software shares the processors with the app: a few frames a second are enough)
  if (held === null && gone === undefined && t > until) { asked = false; return; }
  if (scene.software && held === null && gone === undefined) setTimeout(draw, 70); else ask(draw);
}
const wake = () => { if (!asked) was = 0; until = Math.max(until, t + (scene?.software ? 2.5 : 90)); next(); };

addEventListener("message", (e: MessageEvent<ToScene>) => {
  const m = e.data;
  switch (m.t) {
    case "start":
      born = performance.now();
      ({ still, brief } = m);
      win = { width: m.width, height: m.height, dpr: m.dpr };
      {
        const on = graphics(m.canvas);
        if (!on) { say({ t: "none" }); return; }
        begin = () => {
          begin = null;
          try { scene = createScene(m.canvas, m.body, on); } catch { scene = null; }
          if (!scene) { say({ t: "none" }); return; }
          if (scene.software && !still) { fine = Math.min(1, 0.75 / win.dpr); share = 0.2; until = 9; scene.budget(share); }
          resize();
          draw();
        };
        // (in software it would cost the app a third of its start: the page shows a still picture until that is done)
        if (on.software && !m.ready) say({ t: "later" }); else begin();
      }
      break;
    case "begin": begin?.(); break;
    case "size": win = { width: m.width, height: m.height, dpr: m.dpr }; if (scene) { resize(); draw(); } break;
    case "hand": scene?.hand(m.x, m.y, m.on); if (!still) wake(); break;
    case "strike": if (scene && !still) { scene.strike(held ?? t, m.x, m.y, m.hard); wake(); } break;
    case "leave": if (scene) { was = performance.now(); gone = t; next(); } break;
    case "free": scene?.free(); scene = null; close(); break;
    case "sleep": asleep = m.on; if (!m.on) wake(); break;
    case "clock":
      held = m.at;
      gone = m.at === null ? undefined : m.gone;
      if (held !== null && scene) { if (scene.software) quality(1, 1); draw(); } else wake();
      break;
  }
});
