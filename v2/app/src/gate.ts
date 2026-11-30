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
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(d)].map(b => b.toString(16).padStart(2, "0")).join("");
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

export type Gate = { readonly locked: boolean; lock(): void; status(text: string): void; unlocked: Promise<void> };

export function gate(): Gate {
  const cover = document.getElementById("gate")!;
  const form = cover.querySelector("form")!;
  const input = cover.querySelector("input")!;
  const note = cover.querySelector<HTMLElement>(".note")!;
  const state = cover.querySelector<HTMLElement>(".state")!;
  let locked = !remembered();
  let open: () => void = () => {};
  const unlocked = new Promise<void>(r => { open = r; });

  const show = () => { cover.hidden = false; cover.classList.remove("leaving"); input.value = ""; note.textContent = ""; requestAnimationFrame(() => input.focus()); };
  const hide = () => { cover.classList.add("leaving"); setTimeout(() => { if (!locked) cover.hidden = true; }, 420); };
  const stamp = () => store.set(ACTIVE_KEY, String(Date.now()));

  if (locked) show();
  else { cover.hidden = true; stamp(); open(); }

  form.addEventListener("submit", e => {
    e.preventDefault();
    const pw = input.value;
    if (!pw) return;
    void sha256(SALT + pw).then(h => {
      if (h !== __GATE_HASH__) {
        note.textContent = "That is not the password.";
        cover.classList.remove("wrong");
        void cover.offsetWidth;   // restart the shake
        cover.classList.add("wrong");
        input.select();
        return;
      }
      store.set(KEY, JSON.stringify({ h, t: Date.now() }));
      stamp();
      locked = false;
      hide();
      open();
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
  const lock = () => { if (locked) return; locked = true; store.del(KEY); show(); };
  setInterval(() => { const lim = idleMinutes(); if (!locked && lim > 0 && Date.now() - last > lim * 60000) lock(); }, 5000);

  return { get locked() { return locked; }, lock, status: text => { state.textContent = text; }, unlocked };
}
