// Standing on the site and walking it: the button and the key, what the hand
// on the keys and on the glass asks for, and the one quiet line that says
// where one stands. The walker itself is the engine's (sbmm-core, walk.rs).
//
// While one is on foot the letters are the feet's: W A S D and the arrows are
// heard here first and go no further. Everything else is as it is from above —
// what the pointer is on is named, a click opens its card, a tool in hand
// takes its points — because the view is the same view.

import type { Engine } from "./pkg/sbmm_web.js";
import { typingIn } from "./typing.ts";
import { type Stick, stickOf } from "./walkhand.ts";

/** Something on a card asks to stand there: a place, or a thing to stand beside. */
export const STAND = "sbv2:stand";
export type StandAt = { x: number; y: number; off?: number } | { layer: string; feature: number };

export type Walk = {
  /** Down to a place (none: where the pointer is, else the middle of the view). False when it was refused, which is said. */
  start(at?: { x: number; y: number; az?: number; down?: number }): boolean;
  at(a: StandAt): boolean;
  stop(): void;
  toggle(): void;
  on(): boolean;
  /** A frame was drawn. */
  frame(): void;
  state(): { on: boolean; landed: boolean; held: boolean; line: string; wish: [number, number, number, boolean] };
};

/** What each key asks for: right, forward, up. */
const KEYS: Record<string, [number, number, number]> = {
  KeyW: [0, 1, 0], ArrowUp: [0, 1, 0], KeyS: [0, -1, 0], ArrowDown: [0, -1, 0], KeyA: [-1, 0, 0], ArrowLeft: [-1, 0, 0], KeyD: [1, 0, 0], ArrowRight: [1, 0, 0],
  Space: [0, 0, 1], KeyE: [0, 0, 1], PageUp: [0, 0, 1], KeyQ: [0, 0, -1], PageDown: [0, 0, -1],
};
const BAR = ["", "the water’s edge", "the end of the survey", "a building", "too steep"];
const COMPASS = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
const ft = new Intl.NumberFormat("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const PERSON = `<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"><circle cx="12.500" cy="4.600" r="2" fill="none" stroke="currentColor" stroke-width="1.700"/><path d="M8.500 11.500 11 8.500h2.600l1.600 3.300 2.600 1M12 8.800l-.7 5.200 3 2.800.9 4M11.200 14l-1.400 3.300L7.200 20.500" fill="none" stroke="currentColor" stroke-width="1.700" stroke-linecap="round" stroke-linejoin="round"/></svg>`;

export function attachWalk(canvas: HTMLCanvasElement, engine: Engine, kick: () => void, o: { say(text: string, ms?: number): void; /** Esc has something else to put away first. */ busy(): boolean }): Walk {
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  /** How long a flight takes: the rig's own choice, or none at all. */
  const secs = () => (calm.matches ? 0 : NaN);

  const btn = document.createElement("button");
  btn.id = "walkBtn";
  btn.title = "Stand on the site and walk it (V)";
  btn.setAttribute("aria-label", "Stand on the site");
  btn.setAttribute("aria-pressed", "false");
  btn.innerHTML = PERSON;
  document.getElementById("tilt")!.after(btn);

  // ---- the line on the glass
  const el = document.createElement("div");
  el.id = "walk";
  el.className = "glass";
  el.hidden = true;
  el.setAttribute("role", "status");
  const line = document.createElement("span");
  line.className = "line";
  const bar = document.createElement("em");
  const button = (cls: string, text: string, title: string, act: () => void) => {
    const b = document.createElement("button");
    b.className = cls;
    b.type = "button";
    b.textContent = text;
    b.title = title;
    b.onclick = () => { act(); b.blur(); };
    return b;
  };
  const holdBtn = button("hold", "Mouse look", "The mouse turns the look without a button held, until Esc", () => hold(true));
  const leaveBtn = button("leave", "Leave", "Back to where the view was (Esc)", () => stop());
  // (a finger has no Space and no Q: these are held down, beside the stick)
  const rise = document.createElement("div");
  rise.id = "riser";
  rise.hidden = true;
  for (const [text, title, up] of [["▲", "Rise", 1], ["▼", "Come down", -1]] as const) {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = text;
    b.title = title;
    b.setAttribute("aria-label", title);
    b.onpointerdown = e => { b.setPointerCapture(e.pointerId); lifted = up; send(); };
    b.onpointerup = b.onpointercancel = () => { lifted = 0; send(); };
    rise.append(b);
  }
  el.append(line, bar, holdBtn, leaveBtn);
  const dot = document.createElement("div");
  dot.id = "reticle";
  dot.hidden = true;
  dot.setAttribute("aria-hidden", "true");
  // ---- the stick, under a left thumb
  const stick = document.createElement("div");
  stick.id = "stick";
  stick.hidden = true;
  stick.setAttribute("aria-label", "Walk");
  const knob = document.createElement("i");
  stick.append(knob);
  document.body.append(el, dot, stick, rise);

  // ---- what is asked for, from the keys, the stick and the two buttons
  const down = new Set<string>();
  let shift = false, lifted = 0, thumb: Stick = { x: 0, y: 0, run: false };
  let sent = "";
  const wish = (): [number, number, number, boolean] => {
    let [r, f, u] = [thumb.x, thumb.y, lifted];
    for (const k of down) { const v = KEYS[k]!; r += v[0]; f += v[1]; u += v[2]; }
    const c = (v: number) => Math.max(-1, Math.min(1, v));
    return [c(r), c(f), c(u), shift || thumb.run];
  };
  const send = (again = false) => {
    const w = wish(), text = w.join();
    if (text === sent && !again) return;
    sent = text;
    engine.walk_move(...w);
    kick();
  };
  const let_go = () => { down.clear(); shift = false; lifted = 0; thumb = { x: 0, y: 0, run: false }; knob.style.transform = ""; send(); };
  addEventListener("blur", let_go);
  document.addEventListener("visibilitychange", () => { if (document.hidden) let_go(); });

  let was = 0;
  const now = () => engine.walk();
  const on = () => now().length > 0;
  /** The page's chrome follows whether one is on foot, however that changed. */
  const paint = () => {
    const w = now(), at = w[0] ?? 0;
    if (at !== was) {
      was = at;
      document.body.classList.toggle("walking", at > 0);
      btn.setAttribute("aria-pressed", String(at > 0));
      el.hidden = dot.hidden = stick.hidden = rise.hidden = at < 2;
      if (at < 2) hold(false);
      if (at === 0) let_go();
      // (a key held on the way down is walking as soon as one lands)
      if (at === 2) send(true);
    }
    if (at < 2) return;
    const [, z = NaN, az = 0, , speed = 0, pace = 0, lift = 0, stop = 0] = w;
    const going = speed > 0.3 ? `<b>${speed.toFixed(speed < 10 ? 1 : 0)}</b> ft/s` : `pace <b>${pace.toFixed(pace < 10 ? 1 : 0)}</b> ft/s`;
    const text = `${Number.isFinite(z) ? `<b>${ft.format(z)}</b> ft` : "—"}<i></i>${COMPASS[Math.round(az / 45) % 8]} <b>${Math.round(az) % 360}°</b><i></i>${going}${lift > 0.5 ? `<i></i><b>${lift.toFixed(0)}</b> ft up` : ""}`;
    if (line.innerHTML !== text) line.innerHTML = text;
    if (bar.textContent !== BAR[stop]) bar.textContent = BAR[stop] ?? "";
  };

  // ---- down, and back
  let at: [number, number] | null = null;
  canvas.addEventListener("pointermove", e => { if (e.pointerType !== "touch") { const r = canvas.getBoundingClientRect(); at = [e.clientX - r.left, e.clientY - r.top]; } });
  canvas.addEventListener("pointerleave", () => { at = null; });
  const said = (why: string): boolean => { if (why) o.say(why, 3600); kick(); return !why; };
  const start: Walk["start"] = a => said(engine.walk_start(a?.x ?? NaN, a?.y ?? NaN, a?.az ?? NaN, a?.down ?? NaN, secs()));
  const standAt = (a: StandAt): boolean => said("layer" in a ? engine.walk_by(a.layer, a.feature, secs()) : a.off ? engine.walk_beside(a.x, a.y, a.off, secs()) : engine.walk_start(a.x, a.y, NaN, NaN, secs()));
  const stop = () => { hold(false); engine.walk_stop(secs()); kick(); };
  btn.onclick = () => { btn.blur(); if (on()) stop(); else start(); };
  const toggle = () => {
    if (on()) { stop(); return; }
    // the key stands where the pointer is
    const p = at ? engine.pick(at[0], at[1]) : [];
    start(p.length && p[3] ? { x: p[0]!, y: p[1]! } : undefined);
  };
  document.addEventListener(STAND, e => { standAt((e as CustomEvent<StandAt>).detail); });

  // ---- the keys
  document.addEventListener("keydown", e => {
    if (e.ctrlKey || e.metaKey || e.altKey || typingIn(e)) return;
    if (e.code === "KeyV" && !e.repeat) { toggle(); e.preventDefault(); e.stopPropagation(); return; }
    if (!on()) return;
    // (Esc puts down what is in front of the view first: a tool, a card, a panel)
    if (e.key === "Escape") { if (!o.busy()) { stop(); e.stopPropagation(); } return; }
    if (e.key === "Shift") { shift = true; send(); return; }
    if (!(e.code in KEYS)) return;
    // (Space on a button that has the keyboard is that button's)
    if (e.code === "Space" && e.target instanceof HTMLButtonElement) return;
    down.add(e.code);
    shift = e.shiftKey;
    send();
    e.preventDefault();
    e.stopPropagation();
  }, true);
  addEventListener("keyup", e => {
    if (e.key === "Shift") shift = false;
    else if (!down.delete(e.code)) return;
    send();
  }, true);

  // ---- the mouse held by the view: it turns the look with no button down. The pointer is then the mark in the
  // middle of the view, for everything that asks what it is on
  let held = false;
  function hold(want: boolean): void {
    if (want && on()) void Promise.resolve(canvas.requestPointerLock() as unknown).catch(() => o.say("The browser would not hold the mouse.", 3000));
    else if (!want && document.pointerLockElement === canvas) document.exitPointerLock();
  }
  document.addEventListener("pointerlockchange", () => {
    held = document.pointerLockElement === canvas;
    document.body.classList.toggle("heldmouse", held);
    holdBtn.setAttribute("aria-pressed", String(held));
  });
  for (const type of ["pointerdown", "pointermove", "pointerup"] as const) canvas.addEventListener(type, e => {
    if (!held || !e.isTrusted) return;
    e.stopImmediatePropagation();
    if (type === "pointermove") { engine.walk_look(e.movementX, e.movementY); kick(); }
    const r = canvas.getBoundingClientRect();
    canvas.dispatchEvent(new PointerEvent(type, { pointerId: e.pointerId, pointerType: e.pointerType, isPrimary: true, button: e.button, buttons: e.buttons, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, bubbles: true, cancelable: true }));
  }, true);

  // ---- the stick: it stands where the thumb falls, and pushed past its rim one runs
  let finger = -1;
  const push = (e: PointerEvent) => {
    const r = stick.getBoundingClientRect();
    thumb = stickOf(e.clientX - r.left - r.width / 2, e.clientY - r.top - r.height / 2, r.width / 2);
    knob.style.transform = `translate(${(thumb.x * r.width * 0.32).toFixed(1)}px, ${(-thumb.y * r.width * 0.32).toFixed(1)}px)`;
    stick.classList.toggle("run", thumb.run);
    send();
  };
  stick.addEventListener("pointerdown", e => { finger = e.pointerId; stick.setPointerCapture(e.pointerId); push(e); e.preventDefault(); });
  stick.addEventListener("pointermove", e => { if (e.pointerId === finger) push(e); });
  const off = (e: PointerEvent) => { if (e.pointerId !== finger) return; finger = -1; thumb = { x: 0, y: 0, run: false }; knob.style.transform = ""; stick.classList.remove("run"); send(); };
  stick.addEventListener("pointerup", off);
  stick.addEventListener("pointercancel", off);

  return { start, at: standAt, stop, toggle, on, frame: paint, state: () => ({ on: on(), landed: now()[0] === 2, held, line: line.textContent ?? "", wish: wish() }) };
}
