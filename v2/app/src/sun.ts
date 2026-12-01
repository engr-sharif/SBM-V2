// Where the sun is. The photograph was taken with the sun in the south, a
// third of the way up; the view is lit the same way until the sun is moved,
// and then the photograph is relit, the relief and the solids are lit, and the
// sky follows. The control is the sky seen from above, north up: the middle is
// overhead, the rim is the horizon, and the dot is the sun.

import type { Engine } from "./pkg/sbmm_web.js";

const STORE = "sbv2.sun.v1";
const PHOTO: [number, number] = [180, 33];
const LOW = 4; // the engine's own floor: a sun on the horizon lights nothing
const WINDS = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

export type Sun = { said(): { az: number; el: number; photo: boolean }; set(az: number, el: number): void };

export function attachSun(engine: Engine, kick: () => void): Sun {
  const host = document.getElementById("ground")!;
  const row = document.createElement("div");
  row.className = "sun";
  row.innerHTML = `<div class="dome" role="slider" tabindex="0" aria-label="Where the sun is"><i></i></div><div class="st"><b></b><button type="button">As photographed</button></div>`;
  host.append(row);
  const dome = row.querySelector<HTMLElement>(".dome")!;
  const dot = row.querySelector<HTMLElement>(".dome i")!;
  const text = row.querySelector<HTMLElement>("b")!;
  const back = row.querySelector<HTMLButtonElement>("button")!;
  dome.title = "The sky from above, north up: drag the sun. Arrow keys turn and raise it";
  back.title = "The sun where it was when the photograph was taken: the south, 33 degrees up";

  const said = () => {
    const [az, el, photo] = engine.sun() as unknown as [number, number, number];
    return { az, el, photo: photo === 1 };
  };
  const draw = () => {
    const s = said();
    const r = ((90 - s.el) / (90 - LOW)) * 50;
    const a = (s.az * Math.PI) / 180;
    dot.style.left = `${50 + r * Math.sin(a)}%`;
    dot.style.top = `${50 - r * Math.cos(a)}%`;
    const az = Math.round(s.az) % 360;
    text.textContent = `${WINDS[Math.round(az / 45) % 8]} ${az}° · ${Math.round(s.el)}° up`;
    dome.setAttribute("aria-valuetext", text.textContent);
    back.hidden = s.photo;
  };
  const set = (az: number, el: number) => {
    engine.set_sun(((az % 360) + 360) % 360, Math.max(LOW, Math.min(90, el)));
    const s = said();
    try {
      if (s.photo) localStorage.removeItem(STORE);
      else localStorage.setItem(STORE, JSON.stringify([Math.round(s.az * 10) / 10, Math.round(s.el * 10) / 10]));
    } catch { /* not kept */ }
    draw();
    kick();
  };

  const at = (e: PointerEvent) => {
    const b = dome.getBoundingClientRect();
    const x = (e.clientX - b.left) / b.width - 0.5;
    const y = (e.clientY - b.top) / b.height - 0.5;
    set((Math.atan2(x, -y) * 180) / Math.PI, 90 - Math.min(1, Math.hypot(x, y) * 2) * (90 - LOW));
  };
  // the drag is the dome's own until the button comes up, wherever the pointer goes
  let held = -1;
  dome.addEventListener("pointerdown", e => {
    held = e.pointerId;
    try { dome.setPointerCapture(e.pointerId); } catch { /* a pointer that cannot be held still sets the sun where it pressed */ }
    at(e);
  });
  dome.addEventListener("pointermove", e => { if (e.pointerId === held) at(e); });
  for (const end of ["pointerup", "pointercancel", "lostpointercapture"]) dome.addEventListener(end, () => { held = -1; });
  dome.addEventListener("keydown", e => {
    const s = said();
    const step = e.shiftKey ? 15 : 5;
    if (e.key === "ArrowLeft") set(s.az - step, s.el);
    else if (e.key === "ArrowRight") set(s.az + step, s.el);
    else if (e.key === "ArrowUp") set(s.az, s.el + step);
    else if (e.key === "ArrowDown") set(s.az, s.el - step);
    else if (e.key === "Home") set(...PHOTO);
    else return;
    e.preventDefault();
    e.stopPropagation();
  });
  back.onclick = () => set(...PHOTO);

  // where it was left
  try {
    const was = JSON.parse(localStorage.getItem(STORE) ?? "null") as unknown;
    if (Array.isArray(was) && typeof was[0] === "number" && typeof was[1] === "number") engine.set_sun(was[0], was[1]);
  } catch { /* nothing kept */ }
  draw();
  kick();
  return { said, set };
}
