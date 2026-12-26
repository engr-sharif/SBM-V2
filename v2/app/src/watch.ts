// Watch it happen: the impoundment filling, a storm over the site, a pit filled
// and capped. One bar at the foot of the view: what is happening, a button that
// runs it, and its own chart to be pulled along by hand.
//
// What happens at each moment is scenes.ts's, off the table an analysis has
// answered; this turns it into the view (the engine stands the water at a level,
// builds the fill up to another) and puts everything back when it is closed.
// Nothing of it is kept: it is a way of seeing an analysis, not one.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Compute } from "./compute.ts";
import type { StormDrawer } from "./storm.ts";
import type { Tools } from "./tools.ts";
import type { Cap } from "./cap.ts";
import type { StageRow } from "./stagechart.ts";
import { CAP_LAYER, CAP_SURFACE } from "./cap.ts";
import { DRAWER } from "./table.ts";
import { whyOf } from "./load.ts";
import { capping, filling, storming, track, type Rain, type Script, type StormRun } from "./scenes.ts";

/** Asked for from elsewhere on the page: `{ what: "fill" | "storm" | "cap", id?, ring?, name? }`. */
export const WATCH = "sbv2:watch";
export type Asked = { what: "fill" | "storm" | "cap"; /** The storm to run. */ id?: string; /** The water to fill (none: the impoundment). */ ring?: number[][]; name?: string };

type Body = { name: string; level: number; ring: number[][]; at: [number, number] };
type Overtop = {
  stage: (StageRow & { rings: number[][][] })[]; rim: number | null; conduit: { stage_level: number } | null; note: string;
  marks: { kind: string; level: number; x: number; y: number; name: string; id?: string; barrels?: number; through?: string }[];
  levels?: { name: string; level: number }[];
};
/** A scene on the view: its script, what a moment of it is there, and how it is put back. */
type Scene = { script: Script; show(u: number): void; end(): void; look: { x: number; y: number; az: number; el: number; range: number } };

export type Watch = { open(a: Asked): Promise<string>; close(): void; /** What is on, and how far along (for the harness). */ state(): { id: string; u: number; playing: boolean; lead: string; more: string } | null; seek(u: number): void };

const SPEEDS = [1, 2, 0.5];

export function attachWatch(engine: Engine, compute: Compute, tools: Tools, storm: StormDrawer, cap: () => Cap | undefined, kick: () => void, switched: () => void): Watch {
  const el = document.createElement("section");
  el.id = "watch";
  el.className = "glass";
  el.hidden = true;
  el.setAttribute("aria-label", "Watch it happen");
  el.innerHTML =
    `<header><b></b><span class="lead"></span><span class="more"></span><button class="speed" title="How fast it runs">1×</button><button class="close" aria-label="Close" title="Close, and put the view back [Esc]">×</button></header>` +
    `<div class="run"><button class="go" aria-label="Play" title="Play or pause [Space]"><svg viewBox="0 0 16 16" aria-hidden="true"><path class="play" d="M4 2.5v11l9-5.5z"/><path class="stop" d="M4 3h3v10H4zM9 3h3v10H9z"/></svg></button>` +
    `<div class="track"><div class="chart"></div><i class="at"></i><input type="range" min="0" max="1000" step="1" value="0" aria-label="How far along"></div></div><p class="note"></p>`;
  document.body.append(el);
  const $ = <T extends HTMLElement>(s: string) => el.querySelector<T>(s)!;
  const [name, lead, more, speed, go, chart, at, range, note] = [$("b"), $(".lead"), $(".more"), $<HTMLButtonElement>(".speed"), $<HTMLButtonElement>(".go"), $(".chart"), $(".at"), $<HTMLInputElement>("input"), $(".note")];
  const calm = matchMedia("(prefers-reduced-motion: reduce)");

  let on: Scene | null = null;
  /** The list of layers was open, and is opened again afterwards: the view is what is being watched. */
  let listed = false;
  let u = 0, playing = false, last = 0, rate = 1, asked = 0;

  const paint = () => {
    if (!on) return;
    const s = on.script.say(u);
    lead.textContent = s.lead;
    more.textContent = s.more;
    at.style.left = `${(u * 100).toFixed(3)}%`;
    if (document.activeElement !== range || playing) range.value = String(Math.round(u * 1000));
    range.setAttribute("aria-valuetext", `${s.lead}, ${s.more}`);
    on.show(u);
    kick();
  };
  const draw = () => { if (on) { const w = Math.max(120, Math.round(chart.clientWidth)); chart.innerHTML = track(on.script, w, 58); } };
  /** It starts by itself a moment after it is opened, unless a hand has been on it by then. */
  let begins = 0;
  const set = (p: boolean) => {
    clearTimeout(begins);
    playing = p && !!on;
    el.classList.toggle("playing", playing);
    go.setAttribute("aria-label", playing ? "Pause" : "Play");
    if (playing) { last = 0; requestAnimationFrame(step); }
  };
  const step = (t: number) => {
    if (!playing || !on) return;
    // a frame that took long moves it on no further than a tenth of a second would
    if (last) u = Math.min(1, u + (Math.min(t - last, 100) / 1000 / on.script.seconds) * rate);
    last = t;
    paint();
    if (u >= 1) { set(false); return; }
    requestAnimationFrame(step);
  };
  const seek = (v: number) => { u = Math.min(1, Math.max(0, v)); paint(); };

  const close = () => {
    asked++;
    set(false);
    if (on) { on.end(); on = null; kick(); }
    if (el.hidden) return;
    el.hidden = true;
    document.body.classList.remove("watching");
    if (listed) { listed = false; if (document.getElementById("layers")?.hidden) document.getElementById("layersBtn")?.click(); }
  };

  /** Layers put on for a scene, and what is to be put back. */
  const dress = (want: (id: string) => { on: boolean; opacity?: number } | null) => {
    const was: [string, boolean, number][] = [];
    for (const l of (JSON.parse(engine.layers()) as { layers: { id: string; on: boolean; opacity: number }[] }).layers) {
      const w = want(l.id);
      if (!w || (w.on === l.on && (w.opacity ?? l.opacity) === l.opacity)) continue;
      was.push([l.id, l.on, l.opacity]);
      engine.set_layer(l.id, w.on, w.opacity ?? l.opacity);
    }
    return () => { for (const [id, o, a] of was) engine.set_layer(id, o, a); };
  };
  /** The storm drains, on for a scene, and water run in the ones named and in every pipe theirs goes on to. */
  const DRAINS = /^framework\/storm_(cad|inferred)$/;
  const running = (from: [string, number][]) => {
    const w: Record<string, number> = {};
    for (const [id, full] of from) for (let k: string | null = id, n = 0; k && n < 40 && !((w[k] ?? 0) >= full); n++) {
      w[k] = full;
      const p: string = engine.pipe(k);
      k = p ? (JSON.parse(p) as { next: string | null }).next : null;
    }
    engine.run_pipes(JSON.stringify(w));
  };
  const bodies = (): Body[] => JSON.parse(engine.still_water()) as Body[];
  const box = (r: number[][]) => r.reduce((b, p) => [Math.min(b[0]!, p[0]!), Math.min(b[1]!, p[1]!), Math.max(b[2]!, p[0]!), Math.max(b[3]!, p[1]!)], [Infinity, Infinity, -Infinity, -Infinity]);
  /** A look at a place from low enough to see the water's edge move, and far enough to see all of it. */
  const lookAt = (r: number[][], az: number, tilt: number, k = 1.35) => {
    const b = box(r), range = Math.max(b[2]! - b[0]!, b[3]! - b[1]!) * k, a = (az * Math.PI) / 180;
    // the bar has the foot of the view: what is watched stands a little over the middle of it
    const back = range * 0.13;
    return { x: (b[0]! + b[2]!) / 2 - Math.sin(a) * back, y: (b[1]! + b[3]!) / 2 - Math.cos(a) * back, az, el: tilt, range };
  };

  const make: Record<Asked["what"], (a: Asked) => Promise<Scene | string>> = {
    // water brought up to its first way out, and on to its rim
    fill: async a => {
      const found = a.ring ? null : bodies().find(b => /herman/i.test(b.name));
      const ring = a.ring ?? found?.ring, water = a.name ?? found?.name;
      if (!ring || !water) return "the pack has no impoundment to fill";
      const r = await compute.run<Overtop>({ kind: "overtop", ring, ...tools.water() });
      const first = r.marks.find(m => m.kind === "conduit");
      const s = filling({
        water, stage: r.stage, rim: r.rim, levels: r.levels ?? [], note: `${r.note} · filled at a steady rate: no time is implied`,
        out: r.conduit && first ? { level: r.conduit.stage_level, through: first.through ?? first.name } : null,
      });
      if (!s) return "its table is too short to play";
      const reach = r.stage.at(-1)!.rings;
      const mid = bodies().find(b => b.name === water)?.at ?? inner(ring);
      const names = r.marks.filter(m => m.kind === "conduit" || m.kind === "rim").map(m => ({ x: m.x, y: m.y, name: `${m.kind === "rim" ? "over the rim" : m.through ?? m.name} · ${m.level.toFixed(2)} ft` }));
      engine.set_notes("watch", JSON.stringify({ marks: names }));
      // the pipes it leaves by: the first way out, and the barrel beside it where there are two
      const id = first?.id, out = id ? [id, ...((first?.barrels ?? 1) > 1 ? [id.replace(/_[ns]$/, m => (m === "_s" ? "_n" : "_s"))] : [])] : [];
      const back = dress(k => (DRAINS.test(k) ? { on: true } : null));
      return { script: s, look: lookAt(ring, -35, 26, 1.05), show: v => { engine.raise_water(JSON.stringify([{ at: mid, level: s.level(v), rings: reach }])); running(r.conduit && s.level(v) >= r.conduit.stage_level - 1e-6 ? out.map(k => [k, Math.min(1, 0.35 + (s.level(v) - r.conduit!.stage_level) / 2)]) : []); }, end: () => { engine.raise_water(""); running([]); back(); engine.set_notes("watch", ""); } };
    },
    // a storm by the clock
    storm: async a => {
      if (!storm.data()) { const why = await storm.load(); if (why) return why; }
      const all = storm.all(), r = (all.find(x => x.id === (a.id ?? storm.data()?.default)) ?? all[0]) as (StormRun & { rain?: number[] }) | undefined;
      if (!r) return "no design storm in this pack";
      const c = r.rain, rain: Rain | null = c && c.length > 1 ? share => { const k = Math.min(1, Math.max(0, share)) * (c.length - 1), i = Math.min(Math.floor(k), c.length - 2); return c[i]! + (c[i + 1]! - c[i]!) * (k - i); } : null;
      const s = storming(r, rain, `NRCS runoff, ponds routed level-pool off the lidar${storm.data()?.provisional ? " · rainfall provisional" : ""} · planning-level`);
      if (!s) return "that storm has no runoff to show";
      const water = bodies();
      const STREAMS = "framework/accum_streams";
      const back = dress(id => (id === STREAMS ? { on: true, opacity: 0.1 } : DRAINS.test(id) ? { on: true } : null));
      const ponds = s.ponds(0).map(p => water.find(b => b.name === p.name)).filter(b => !!b);
      const ring = ponds.flatMap(b => b.ring);
      return {
        script: s, look: ring.length ? lookAt(ring, -20, 32, 1.1) : { x: NaN, y: NaN, az: NaN, el: 32, range: NaN },
        show: v => {
          const up = s.ponds(v).flatMap(p => { const b = water.find(q => q.name === p.name); return b ? [{ at: b.at, level: b.level + (p.level - (r.ponds.find(q => q.name === p.name)?.start_ft ?? p.level)), rings: [b.ring] }] : []; });
          engine.raise_water(JSON.stringify(up));
          // the streams carry what is running off: they come up with it and go down again
          engine.set_layer(STREAMS, true, 0.08 + 0.92 * Math.sqrt(s.flow(v) / Math.max(r.site.peak_cfs, 1e-9)));
          // the road's grates take what runs off past them; a pond's pipe runs while the pond stands at it
          const f = s.flow(v) / Math.max(r.site.peak_cfs, 1e-9);
          running([...(f > 0.01 ? [["road_drain_8_9", Math.sqrt(f)] as [string, number]] : []), ...s.ponds(v).flatMap(p => (p.out ? [[p.out, 0.8] as [string, number]] : []))]);
          document.dispatchEvent(new CustomEvent("sbv2:rain", { detail: s.raining(v) }));
        },
        end: () => { engine.raise_water(""); running([]); back(); document.dispatchEvent(new CustomEvent("sbv2:rain", { detail: 0 })); },
      };
    },
    // the pit filled and capped
    cap: async () => {
      const c = cap(), i = await c?.info();
      if (!c || !i) return "the cap design could not be had";
      const f = await c.fill();
      if (typeof f === "string") return f;
      const s = capping("Northwest Pit, filled and capped", f.lifts, `Concept ${i.rev} · level lifts, an order of work assumed here and not in the design · shown seeded · volumes on the January 2024 lidar`);
      if (!s) return "there is no fill under that cap";
      const b = i.surface, rect = [[b.x0, b.y0], [b.x0 + (b.w - 1) * b.cell, b.y0 + (b.h - 1) * b.cell]];
      const back = dress(id => (id === CAP_SURFACE ? { on: true, opacity: 1 } : id.startsWith(CAP_LAYER) || id === "framework/dus" || id === "framework/piles" ? { on: false } : null));
      return { script: s, look: lookAt(rect, 30, 34, 1.25), show: v => { const n = s.built(v); engine.cap_built(n.level, n.over); }, end: () => { engine.cap_built(NaN, 0); back(); switched(); } };
    },
  };

  const open = async (a: Asked): Promise<string> => {
    close();
    const turn = ++asked;
    document.dispatchEvent(new CustomEvent(DRAWER, { detail: "watch" }));
    let s: Scene | string;
    tools.say("Working it out…", 60000);
    try { s = await make[a.what](a); } catch (e) { console.warn("watch:", e); s = whyOf(e); }
    if (turn !== asked) { if (typeof s !== "string") s.end(); return ""; }
    if (typeof s === "string") { tools.say(`Nothing to watch: ${s}.`, 6000); return s; }
    tools.say("");
    on = s;
    switched();
    u = 0;
    name.textContent = s.script.title;
    note.textContent = s.script.note;
    el.dataset["scene"] = s.script.id;
    el.hidden = false;
    document.body.classList.add("watching");
    if (!document.getElementById("layers")?.hidden && innerWidth > 700) { listed = true; document.getElementById("layersBtn")?.click(); }
    draw();
    const l = s.look;
    engine.fly(l.x, l.y, l.az, l.el, l.range, calm.matches ? 0 : 1.6);
    paint();
    go.focus({ preventScroll: true });
    if (!calm.matches) begins = window.setTimeout(() => set(true), 1300);
    return "";
  };

  go.onclick = () => { if (!playing && u >= 1) u = 0; set(!playing); };
  range.oninput = () => { set(false); seek(Number(range.value) / 1000); };
  speed.onclick = () => { rate = SPEEDS[(SPEEDS.indexOf(rate) + 1) % SPEEDS.length]!; speed.textContent = `${rate === 0.5 ? "½" : rate}×`; };
  $(".close").onclick = close;
  el.addEventListener("keydown", e => {
    if (e.key === "Escape") { close(); e.stopPropagation(); }
    else if (e.key === " " && e.target !== go && e.target !== speed) { go.click(); e.preventDefault(); e.stopPropagation(); }
  });
  document.addEventListener(DRAWER, e => { if ((e as CustomEvent).detail !== "watch") close(); });
  document.addEventListener(WATCH, e => void open((e as CustomEvent<Asked>).detail));
  new ResizeObserver(draw).observe(chart);
  return { open, close, seek: v => { set(false); seek(v); }, state: () => (on ? { id: on.script.id, u, playing, ...on.script.say(u) } : null) };
}

/** A place inside a ring: on the middle row of it, halfway across its widest crossing. */
export function inner(ring: number[][]): [number, number] {
  const ys = ring.map(p => p[1]!), y = (Math.min(...ys) + Math.max(...ys)) / 2 + 1e-6;
  const xs = ring.flatMap((p, i) => { const q = ring[(i + 1) % ring.length]!; return p[1]! > y !== q[1]! > y ? [p[0]! + ((q[0]! - p[0]!) * (y - p[1]!)) / (q[1]! - p[1]!)] : []; }).sort((a, b) => a - b);
  let best: [number, number] = [ring[0]![0]!, ring[0]![1]!], wide = -1;
  for (let i = 0; i + 1 < xs.length; i += 2) if (xs[i + 1]! - xs[i]! > wide) { wide = xs[i + 1]! - xs[i]!; best = [(xs[i]! + xs[i + 1]!) / 2, y]; }
  return best;
}
