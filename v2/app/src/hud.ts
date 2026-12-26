// The chrome over the view: compass, plan/3D, zoom, the scale bar, the
// coordinates under the pointer, and (on request) the numbers of the frame.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import { typingIn } from "./typing.ts";
import { CAP_DEPTH } from "./cap.ts";
import { BODY } from "./underground.ts";

const $ = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T;
const n0 = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });
const n1 = new Intl.NumberFormat("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
/** A value read off a layer's scale is good to two figures. */
export const sig2 = new Intl.NumberFormat("en-US", { maximumSignificantDigits: 2 });
/** A number that was worked out, as it is said: three figures, and every figure of a whole number. */
const sig3 = new Intl.NumberFormat("en-US", { maximumSignificantDigits: 3 });
export const exactly = (v: number): string => (Math.abs(v) >= 100 ? n0.format(v) : sig3.format(v));
/** What a layer of values says under the pointer: sent to the page each time the pointer is read (`[]` for nothing). */
export const READ = "sbv2:read";
export type Reading = { layer: string; label: string; value: number; unit: string; along: number; /** What kind of thing, for a layer of kinds (land cover); `null` for an amount. */ name: string | null; /** The value is the number itself (an analysis's answer), not a step of the layer's scale. */ exact: boolean };

const COMPASS = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

export type Hud = { frame(stats: Float64Array | number[], ms: number): void; idle(): void };

export function attachHud(canvas: HTMLCanvasElement, engine: Engine, stream: Stream, kick: () => void, backend: string, timings: Record<string, number>): Hud {
  const centre = (): [number, number] => [canvas.clientWidth / 2, canvas.clientHeight / 2];
  const plan = () => (engine.camera()[4] ?? 0) > 89.9;

  $("compass").onclick = () => { engine.fly(NaN, NaN, 0, NaN, NaN, NaN); kick(); };
  $("tilt").onclick = () => { engine.set_plan(!plan()); kick(); };
  $("zin").onclick = () => { engine.zoom(...centre(), -0.7); kick(); };
  $("zout").onclick = () => { engine.zoom(...centre(), 0.7); kick(); };
  $("home").onclick = () => { engine.home(); kick(); };

  addEventListener("keydown", e => {
    if (e.ctrlKey || e.metaKey || e.altKey || typingIn(e)) return;
    const k = e.key;
    if (k === "n" || k === "N") $("compass").click();
    else if (k === "3") $("tilt").click();
    else if (k === "+" || k === "=") $("zin").click();
    else if (k === "-" || k === "_") $("zout").click();
    else if (k === "Home" || k === "h" || k === "H") $("home").click();
    else if (k === "`") { perf.hidden = !perf.hidden; draw(); }
    else if (k.startsWith("Arrow")) {
      // a third of the view, along the screen's own axes
      const [x, y, , az = 0, , , ftPx = 1] = engine.camera();
      const a = (az * Math.PI) / 180;
      const step = (ftPx * canvas.clientHeight) / 3;
      const [dx, dy] = k === "ArrowLeft" ? [-1, 0] : k === "ArrowRight" ? [1, 0] : k === "ArrowUp" ? [0, 1] : [0, -1];
      engine.fly(x! + (dx * Math.cos(a) + dy * Math.sin(a)) * step, y! + (-dx * Math.sin(a) + dy * Math.cos(a)) * step, NaN, NaN, NaN, 0.25);
      kick();
    } else return;
    e.preventDefault();
  });

  // the ground under the pointer, read at most once a frame
  const coords = $("coords");
  let at: [number, number] | null = null;
  let asked = false;
  const read = () => {
    asked = false;
    // (gone from the view: nothing is read, and the scales lose their mark)
    if (!at) { coords.textContent = "—"; document.dispatchEvent(new CustomEvent<Reading[]>(READ, { detail: [] })); return; }
    let p = engine.pick(at[0], at[1]);
    // the cap, while any of it is on: where it is what the pointer meets, the place read is on it, and the ground is the ground under it
    const cap = engine.cap_under(at[0], at[1]);
    if (cap[5] === 1) p = new Float64Array([cap[0]!, cap[1]!, cap[3]!, 1, NaN, NaN]);
    // beyond the survey the ground is public data: the reading says so
    // and while the ground wears a reading of itself, the reading at the pointer
    const wear = (JSON.parse(engine.ground()) as { wear: string }).wear;
    const [slope = NaN, facing = NaN] = [p[4], p[5]];
    const more = !p.length || isNaN(slope) ? "" : wear === "slope" ? `  ·  <b>${n1.format(slope)}°</b> (${n0.format(Math.tan((slope * Math.PI) / 180) * 100)} %)` : wear === "aspect" ? (slope < 1 ? "  ·  level" : `  ·  faces <b>${COMPASS[Math.round(facing / 45) % 8]}</b> ${n0.format(facing)}°`) : "";
    // and what any layer of values that is on says there (a value is a step of its scale: about, or at an end of it)
    const said = p.length ? engine.values_at(p[0]!, p[1]!) : "";
    let vals = (said ? JSON.parse(said) : []) as Reading[];
    // (a layer drawn as a surface under the ground is read where the pointer is on that surface, not on the ground over it)
    const sunk = engine.under_at(at[0], at[1]);
    if (sunk.length) vals = [...vals.filter(v => v.layer !== BODY), ...(JSON.parse(engine.values_at(sunk[0]!, sunk[1]!) || "[]") as Reading[]).filter(v => v.layer === BODY)];
    document.dispatchEvent(new CustomEvent<Reading[]>(READ, { detail: vals }));
    const also = vals.map(v => (v.name !== null ? `  ·  ${v.name}` : v.exact ? `  ·  <b>${exactly(v.value)}</b> ${v.unit}` : `  ·  ${v.along <= 0 ? "≤" : v.along >= 1 ? "≥" : "≈"} <b>${sig2.format(v.value)}</b> ${v.unit}`)).join("");
    const capped = !cap.length ? "" : `  ·  cap <b>${n1.format(cap[2]!)}</b> ft${vals.some(v => v.layer === CAP_DEPTH) || isNaN(cap[4]!) ? "" : `, fill <b>${n1.format(cap[4]!)}</b> ft`}`;
    coords.innerHTML = p.length ? `E <b>${n0.format(p[0]!)}</b>  N <b>${n0.format(p[1]!)}</b>  ·  <b>${n1.format(p[2]!)}</b> ft${more}${capped}${also}${p[3] ? "" : "  · USGS 3DEP"}` : "—";
  };
  const ask = () => { if (!asked) { asked = true; requestAnimationFrame(read); } };
  canvas.addEventListener("pointermove", e => { const r = canvas.getBoundingClientRect(); at = [e.clientX - r.left, e.clientY - r.top]; ask(); });
  canvas.addEventListener("pointerleave", () => { at = null; ask(); });

  const needle = document.getElementById("needle")!;
  const tilt = $("tilt");
  const bar = $("scale").querySelector("i")!;
  const barText = $("scale").querySelector("b")!;
  const perf = $("perf");
  const progress = $("progress");
  perf.hidden = !new URLSearchParams(location.search).has("perf");

  let last: number[] = [];
  let lastMs = 0;
  let shown = { az: NaN, plan: null as boolean | null, scale: "" };
  const draw = () => {
    const [, , , az = 0, el = 0, , ftPx = 1] = engine.camera();
    if (az !== shown.az) { needle.style.transform = `rotate(${-az}deg)`; shown.az = az; }
    const isPlan = el > 89.9;
    if (isPlan !== shown.plan) { tilt.textContent = isPlan ? "3D" : "2D"; shown.plan = isPlan; }
    // a round length between 60 and 150 px
    const want = ftPx * 110;
    const mag = 10 ** Math.floor(Math.log10(want));
    const len = [1, 2, 5, 10].map(m => m * mag).reduce((a, b) => (Math.abs(b - want) < Math.abs(a - want) ? b : a));
    const label = `${len >= 5280 * 2 ? n1.format(len / 5280) + " mi" : n0.format(len) + " ft"}|${Math.round(len / ftPx)}`;
    if (label !== shown.scale) { bar.style.width = `${Math.round(len / ftPx)}px`; barText.textContent = label.split("|")[0]!; shown.scale = label; }
    progress.classList.toggle("on", stream.inFlight + stream.waiting > 0);
    if (!perf.hidden && last.length) {
      perf.innerHTML =
        `<b>${backend}</b>\n` +
        `frame <b>${lastMs.toFixed(1)}</b> ms   engine <b>${last[3]!.toFixed(2)}</b> ms\n` +
        `${n0.format(last[0]!)} patches   <b>${n0.format(last[1]! / 1000)}k</b> triangles\n` +
        `tiles ${last[6]} height · ${last[7]} image   wanted ${last[8]}\n` +
        `net <b>${(stream.net.bytes / 1e6).toFixed(2)}</b> MB in ${stream.net.files} files\n` +
        `first frame <b>${(timings["total"] ?? 0).toFixed(0)}</b> ms`;
    }
    if (at) ask();
  };

  return {
    frame(stats, ms) { last = Array.from(stats); lastMs = ms; draw(); },
    idle() { progress.classList.toggle("on", stream.inFlight + stream.waiting > 0); },
  };
}
