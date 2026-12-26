// What the ground wears: the photograph, or a reading of the lidar itself —
// relief, slope, the way it faces, elevation — with contours over any of them.
// All of it is worked out in the shader from the heights that are drawn, so a
// change is the next frame, and the sun relights it.

import { asked } from "./link.ts";
import type { Engine } from "./pkg/sbmm_web.js";
import { typingIn } from "./typing.ts";

export type Wear = "photo" | "relief" | "slope" | "aspect" | "elevation";
type Said = { wear: Wear; contours: boolean; interval: number; lo: number; hi: number };
export type Ground = { said(): Said; set(wear: Wear, contours: boolean): void; frame(): void; /** Whether water moves on the view. */ flow(): boolean; setFlow(on: boolean): void };

const STORE = "sbv2.ground.v1";
const WEARS: [Wear, string, string][] = [
  ["photo", "Photo", "The aerial photograph"],
  ["relief", "Relief", "The lidar's own shape, lit by the sun"],
  ["slope", "Slope", "How steep the ground is, 0 to 45 degrees and over"],
  ["aspect", "Facing", "The compass direction the ground falls towards"],
  ["elevation", "Elevation", "Height above the datum (NAVD88), low to high"],
];
// the legend's stops: the same numbers the shader mixes
const SLOPE = ["#2e593a", "#7aa852", "#dec754", "#e2853e", "#cc4239", "#83367a"];
const HYPSO = ["#265469", "#40826d", "#8da65c", "#d8bb7a", "#be8a60", "#ece8e3"];
const WHEEL = Array.from({ length: 13 }, (_, i) => `hsl(${i * 30} 55% 55%)`);
const n0 = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });

/** `moves`: whether water moves when nothing has been chosen (not on a renderer that cannot keep up, nor where motion is unwelcome). */
export function attachGround(engine: Engine, kick: () => void, moves: boolean): Ground {
  const panel = document.getElementById("layers")!;
  const sec = document.createElement("section");
  sec.id = "ground";
  sec.innerHTML = `<div class="pick" role="radiogroup" aria-label="What the ground wears"></div><div class="lg" hidden><i></i><div class="t"></div></div><label class="ct"><input type="checkbox"><span>Contours at this zoom</span><em></em></label><label class="ct mv"><input type="checkbox"><span>Moving water</span></label>`;
  panel.insertBefore(sec, panel.querySelector(".body"));
  const pick = sec.querySelector<HTMLElement>(".pick")!;
  const lg = sec.querySelector<HTMLElement>(".lg")!;
  const box = sec.querySelector<HTMLInputElement>("input")!;
  const mv = sec.querySelector<HTMLInputElement>(".mv input")!;
  const every = sec.querySelector<HTMLElement>(".ct em")!;

  const said = (): Said => JSON.parse(engine.ground()) as Said;
  let shown = "";
  const draw = () => {
    const g = said();
    const key = `${g.wear}|${g.contours}|${g.interval}|${g.lo}|${g.hi}`;
    if (key === shown) return;
    shown = key;
    for (const b of pick.querySelectorAll<HTMLButtonElement>("button")) b.setAttribute("aria-checked", String(b.dataset["wear"] === g.wear));
    box.checked = g.contours;
    every.textContent = g.contours ? `every ${n0.format(g.interval)} ft` : "";
    const scale = g.wear === "slope" ? [SLOPE, ["0°", "15°", "30°", "45°+"]] : g.wear === "aspect" ? [WHEEL, ["N", "E", "S", "W", "N"]] : g.wear === "elevation" ? [HYPSO, [`${n0.format(g.lo)} ft`, `${n0.format((g.lo + g.hi) / 2)}`, `${n0.format(g.hi)} ft`]] : null;
    lg.hidden = !scale;
    if (scale) {
      lg.querySelector<HTMLElement>("i")!.style.background = `linear-gradient(90deg, ${scale[0]!.join(", ")})`;
      lg.querySelector<HTMLElement>(".t")!.innerHTML = scale[1]!.map(t => `<span>${t}</span>`).join("");
    }
  };
  const set = (wear: Wear, contours: boolean) => {
    if (!engine.set_ground(wear, contours)) return;
    keep();
    draw();
    kick();
  };
  // water moving: a choice of its own, kept with the rest; until it is made, the page's own answer stands
  let flow: boolean | null = null;
  const keep = () => {
    const g = said();
    try { localStorage.setItem(STORE, JSON.stringify({ wear: g.wear, contours: g.contours, ...(flow === null ? {} : { flow }) })); } catch { /* not kept */ }
  };
  const setFlow = (on: boolean) => {
    flow = on;
    engine.set_flow(on);
    mv.checked = on;
    keep();
    kick();
  };
  mv.onchange = () => setFlow(mv.checked);
  mv.parentElement!.title = "A raindrop's run carries light downhill, and its legs through the pipes march";

  for (const [wear, label, title] of WEARS) {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = label;
    b.title = title;
    b.dataset["wear"] = wear;
    b.setAttribute("role", "radio");
    b.onclick = () => set(wear, said().contours);
    pick.append(b);
  }
  box.onchange = () => set(said().wear, box.checked);
  box.parentElement!.title = "Contour lines the view draws from the lidar ground, at an interval that follows the zoom (C) · the survey's own contours, at 10 ft and 2 ft, are layers under Base";

  // G: the next thing to wear; C: contours
  addEventListener("keydown", e => {
    if (e.ctrlKey || e.metaKey || e.altKey || typingIn(e)) return;
    const k = e.key.toLowerCase();
    const g = said();
    if (k === "g") set(WEARS[(WEARS.findIndex(w => w[0] === g.wear) + (e.shiftKey ? WEARS.length - 1 : 1)) % WEARS.length]![0], g.contours);
    else if (k === "c") set(g.wear, !g.contours);
  });

  // what was worn last time
  try {
    const was = JSON.parse(localStorage.getItem(STORE) ?? "null") as { wear?: Wear; contours?: boolean; flow?: boolean } | null;
    const link = asked(location.search).ground;
    if (link) engine.set_ground(link.wear, link.contours);
    else if (was && typeof was.wear === "string") engine.set_ground(was.wear, was.contours === true);
    if (was && typeof was.flow === "boolean") flow = was.flow;
  } catch { /* nothing kept */ }
  mv.checked = flow ?? moves;
  engine.set_flow(mv.checked);
  draw();
  kick();
  // the interval follows the zoom: the label is looked at again each frame, and written only when it changed
  return { said, set, frame: draw, flow: () => mv.checked, setFlow };
}
