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

const K = [
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];
/** SHA-256 worked out here (js/gate.js's own `jsSha256`): a page on a plain http address is given no `crypto.subtle`, and the password must be asked and answered there all the same. */
export function sha256Here(text: string): string {
  const b = new TextEncoder().encode(text), total = Math.ceil((b.length + 9) / 64) * 64;
  const m = new Uint8Array(total), v = new DataView(m.buffer);
  m.set(b);
  m[b.length] = 0x80;
  v.setUint32(total - 8, Math.floor((b.length * 8) / 2 ** 32));
  v.setUint32(total - 4, (b.length * 8) >>> 0);
  const H = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
  const w = new Int32Array(64), rot = (x: number, n: number) => (x >>> n) | (x << (32 - n));
  for (let i = 0; i < total; i += 64) {
    for (let j = 0; j < 16; j++) w[j] = v.getInt32(i + j * 4);
    for (let j = 16; j < 64; j++) {
      const p = w[j - 15]!, q = w[j - 2]!;
      w[j] = w[j - 16]! + (rot(p, 7) ^ rot(p, 18) ^ (p >>> 3)) + w[j - 7]! + (rot(q, 17) ^ rot(q, 19) ^ (q >>> 10));
    }
    let [a, bb, c, d, e, f, g, h] = H as [number, number, number, number, number, number, number, number];
    for (let j = 0; j < 64; j++) {
      const t1 = (h + (rot(e, 6) ^ rot(e, 11) ^ rot(e, 25)) + ((e & f) ^ (~e & g)) + K[j]! + w[j]!) | 0;
      const t2 = ((rot(a, 2) ^ rot(a, 13) ^ rot(a, 22)) + ((a & bb) ^ (a & c) ^ (bb & c))) | 0;
      h = g; g = f; f = e; e = (d + t1) | 0; d = c; c = bb; bb = a; a = (t1 + t2) | 0;
    }
    [a, bb, c, d, e, f, g, h].forEach((x, k) => { H[k] = (H[k]! + x) | 0; });
  }
  return H.map(x => (x >>> 0).toString(16).padStart(8, "0")).join("");
}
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
