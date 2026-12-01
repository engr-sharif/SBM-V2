// Locking the app by hand, and choosing when it locks itself.
//
// A padlock beside the "?" puts the gate back at once; a line in the "?"
// panel chooses how long the app may sit idle before the gate does it (the
// current app's choices: 5, 15, 30, 60 minutes, or never); and for the last
// thirty seconds before it does, one quiet line says so — a lock that falls
// on someone reading with their hands off the mouse is rude.
//
// NOTHING HERE OPENS ANYTHING. The gate (gate.ts) is used as it is: this file
// calls its `lock()` and writes the one setting the gate already reads — the
// idle limit, under the key the current app shares. Turning the idle lock off
// is a setting, not a way round the gate: it unlocks nothing.

import type { Gate } from "./gate.ts";

/** The gate's own key for the idle limit, in minutes ("0": never). Read by gate.ts and by the current app's js/gate.js. */
const IDLE_KEY = "sbmm.gate.idle";
const CHOICES: [number, string][] = [[5, "5 minutes"], [15, "15 minutes"], [30, "30 minutes"], [60, "1 hour"], [0, "never"]];
/** The line is shown for this long before the lock, and only when the limit is long enough for that to be a warning. */
const WARN_MS = 30000;

const minutes = (): number => {
  let text: string | null = null;
  try { text = localStorage.getItem(IDLE_KEY); } catch { /* a private window: the gate's own default */ }
  const v = parseFloat(text ?? "");
  return Number.isFinite(v) && v >= 0 ? v : 5;
};

export type Lock = { now(): void; limit(): number; setLimit(min: number): void };

export function attachLock(gate: Gate, panel: HTMLElement): Lock {
  const b = document.createElement("button");
  b.id = "lockBtn";
  b.title = "Lock the app now";
  b.setAttribute("aria-label", "Lock the app");
  b.innerHTML = `<svg viewBox="0 0 24 24" width="11" height="11" aria-hidden="true"><rect x="5" y="11" width="14" height="10" rx="2" fill="currentColor"/><path d="M8 11V8a4 4 0 0 1 8 0v3" fill="none" stroke="currentColor" stroke-width="2.400" stroke-linecap="round"/></svg>`;
  b.onclick = () => gate.lock();
  document.getElementById("brand")!.append(b);

  const h = document.createElement("h3");
  h.textContent = "Lock";
  const row = document.createElement("label");
  row.className = "lock";
  const pick = document.createElement("select");
  const fill = () => {
    const cur = minutes();
    pick.replaceChildren();
    // a limit set elsewhere that is none of the choices is shown as it is, not as one of them
    const all: [number, string][] = CHOICES.some(([m]) => m === cur) ? CHOICES : [[cur, `${cur} minutes`], ...CHOICES];
    for (const [m, words] of all) { const o = document.createElement("option"); o.value = String(m); o.textContent = words; o.selected = m === cur; pick.append(o); }
  };
  const setLimit = (min: number) => {
    if (!Number.isFinite(min) || min < 0) return;
    try { localStorage.setItem(IDLE_KEY, String(min)); } catch { /* a private window: the limit stays the gate's default */ }
    last = Date.now();
    fill();
  };
  pick.onchange = () => setLimit(Number(pick.value));
  row.append("Lock when idle for ", pick);
  panel.append(h, row);
  fill();

  // the last hand on the app, as the gate counts it: the same events, heard the same way
  let last = Date.now();
  const chip = document.createElement("div");
  chip.id = "idleWarn";
  chip.className = "glass";
  chip.setAttribute("role", "status");
  chip.hidden = true;
  document.body.append(chip);
  for (const t of ["pointerdown", "pointermove", "keydown", "wheel", "touchstart"]) addEventListener(t, () => { last = Date.now(); if (!chip.hidden) chip.hidden = true; }, { capture: true, passive: true });
  setInterval(() => {
    const lim = minutes() * 60000;
    const left = lim - (Date.now() - last);
    if (gate.locked || !(lim > 0)) { chip.hidden = true; return; }
    // the gate looks every five seconds; the line counts to nought, so the lock falls when it says
    if (left <= 0) { chip.hidden = true; gate.lock(); return; }
    if (left <= WARN_MS && lim > WARN_MS * 1.5) { chip.textContent = `Locking in ${Math.ceil(left / 1000)} s — move the pointer or press a key to stay`; chip.hidden = false; }
    else chip.hidden = true;
  }, 1000);

  return { now: () => gate.lock(), limit: minutes, setLimit };
}
