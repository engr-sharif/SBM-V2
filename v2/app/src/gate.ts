// The password gate.
//
// A DETERRENT, NOT SECURITY: the whole app is in the files the browser opens,
// and so is this check. It keeps the app from being used by whoever a link or
// a folder gets passed on to, which is what it is for. Nothing may be built on
// it as if it were more.
//
// It is the same gate as the current app's (js/gate.js), key for key, so a
// browser unlocked there is unlocked here: SHA-256(SALT + password) against a
// hash taken from that file at build time; a remembered unlock for 30 days;
// and an idle lock (5 minutes unless changed) that a reload cannot step round.
// The app starts underneath while the password is typed.

import type { Login } from "./login.ts";
import { sha256Here } from "./sha.ts";

declare const __GATE_HASH__: string;

const SALT = "SBMM/OU1/gate/v1|";
const KEY = "sbmm.gate.v1";
const IDLE_KEY = "sbmm.gate.idle";
const ACTIVE_KEY = "sbmm.gate.active";
const REMEMBER_MS = 30 * 86400e3;

const store = {
  get(k: string): string | null { try { return localStorage.getItem(k); } catch { return null; } },
  set(k: string, v: string): void { try { localStorage.setItem(k, v); } catch { /* a private window: the unlock lasts the visit */ } },
  del(k: string): void { try { localStorage.removeItem(k); } catch { /* nothing to forget */ } },
};

async function sha256(text: string): Promise<string> {
  try {
    const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
    return [...new Uint8Array(d)].map(b => b.toString(16).padStart(2, "0")).join("");
  } catch { return sha256Here(text); }
}

const idleMinutes = (): number => { const v = parseFloat(store.get(IDLE_KEY) ?? ""); return Number.isFinite(v) && v >= 0 ? v : 5; };

function remembered(): boolean {
  try {
    const r = JSON.parse(store.get(KEY) ?? "null") as { h?: string; t?: number } | null;
    if (!r || r.h !== __GATE_HASH__ || Date.now() - (r.t ?? 0) > REMEMBER_MS) return false;
    // idle for longer than the limit, by the last input this browser recorded: ask again
    const lim = idleMinutes(), last = parseFloat(store.get(ACTIVE_KEY) ?? "");
    return !(lim > 0 && Number.isFinite(last) && Date.now() - last > lim * 60000);
  } catch {
    return false;
  }
}

/** When this browser last had a hand on the app, by what any of its tabs recorded (never later than now: a clock put back must not hold the lock off). */
const lastAnywhere = (own: number): number => { const v = parseFloat(store.get(ACTIVE_KEY) ?? ""); return Math.max(own, Number.isFinite(v) ? Math.min(v, Date.now()) : 0); };

export type Gate = { readonly locked: boolean; lock(): void; status(text: string): void; unlocked: Promise<void>; /** Milliseconds since anyone last touched the app, in this tab or another. */ idle(): number };

/** `look`: what is seen while it is up (login.ts), handed in so that the check itself runs anywhere. */
export function gate(look: (cover: HTMLElement) => Login): Gate {
  const cover = document.getElementById("gate")!;
  const form = cover.querySelector("form")!;
  const input = cover.querySelector("input")!;
  const note = cover.querySelector<HTMLElement>(".note")!;
  const state = cover.querySelector<HTMLElement>(".state")!;
  let locked = !remembered();
  let open: () => void = () => {};
  const unlocked = new Promise<void>(r => { open = r; });

  // what is seen while it is up, and how it goes (login.ts): a picture, which has no say in any of this
  const scene = look(cover);
  const show = (again: boolean) => { cover.hidden = false; input.value = ""; note.textContent = ""; scene.arrive(again); requestAnimationFrame(() => input.focus()); };
  // (whoever waits for `unlocked` is told as the app begins to show, so that it is moving by the time it is seen)
  const hide = () => scene.leave(open, () => { if (!locked) cover.hidden = true; });
  const stamp = () => store.set(ACTIVE_KEY, String(Date.now()));

  if (locked) show(false);
  else { cover.hidden = true; stamp(); open(); }

  form.addEventListener("submit", e => {
    e.preventDefault();
    const pw = input.value;
    if (!pw) return;
    void sha256(SALT + pw).then(h => {
      if (h !== __GATE_HASH__) {
        note.textContent = "That is not the password.";
        scene.wrong();
        input.select();
        return;
      }
      store.set(KEY, JSON.stringify({ h, t: Date.now() }));
      stamp();
      locked = false;
      hide();
    });
  });

  // while it is up, nothing behind it hears a key or a pointer
  const stop = (e: Event) => { if (locked && !cover.contains(e.target as Node)) { e.stopImmediatePropagation(); e.preventDefault(); } };
  for (const t of ["keydown", "keyup", "keypress", "pointerdown", "wheel", "contextmenu"]) document.addEventListener(t, stop, { capture: true, passive: false });
  // (a press on the picture is no reason to stop typing: the field is the only thing there is to type in)
  cover.addEventListener("mousedown", e => { if (!(e.target as Element).closest("input, button, a, label")) { e.preventDefault(); input.focus({ preventScroll: true }); } });
  document.addEventListener("keydown", e => { if (locked && document.activeElement !== input && e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) input.focus({ preventScroll: true }); }, true);
  document.addEventListener("focusin", e => { if (locked && !cover.contains(e.target as Node)) input.focus(); }, true);

  // the idle lock
  let last = Date.now(), stamped = 0;
  const active = () => { last = Date.now(); if (!locked && last - stamped > 15000) { stamped = last; stamp(); } };
  for (const t of ["pointerdown", "pointermove", "keydown", "wheel", "touchstart"]) addEventListener(t, active, { capture: true, passive: true });
  const lock = () => { if (locked) return; locked = true; store.del(KEY); show(true); };
  // (counted over every tab: the one in use keeps the others open, and is not locked by one left behind it)
  const idle = () => Date.now() - lastAnywhere(last);
  setInterval(() => { const lim = idleMinutes(); if (!locked && lim > 0 && idle() > lim * 60000) lock(); }, 5000);

  return { idle, get locked() { return locked; }, lock, status: text => { state.textContent = text; scene.status(text); }, unlocked };
}
