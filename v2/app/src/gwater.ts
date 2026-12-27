// The water under the site: the wells with the water in them, and the water
// table through them, on a date.
//
// The readings come with the pack (`g/gwater`). A round of them is a few days
// in which the wells were gauged; the surface through a round's shallow wells
// is worked out by the worker (the job `gwater`) the first time it is looked
// at. At rest what is drawn is always a round that was read: the date slides
// to the nearest, and between two — while it plays, or is dragged — the one
// surface turns into the other. A bar across the foot of the view has the
// date on it, over how the site's water has stood through the years.
//
// And what the water of a well is (`g/gwchem`): a well's card has its water
// through time and what was measured in it (wells.ts), and what its ions make
// it (piper.ts), alone and — in a drawer — with every other water of the site.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import type { Compute } from "./compute.ts";
import { DRAWER } from "./table.ts";
import { fromBase64 } from "./pack.ts";
import { gridZip } from "./gridout.ts";
import { READ, type Reading as Read } from "./hud.ts";
import { tried, tryAgain, whyOf } from "./load.ts";
import * as W from "./wells.ts";
import * as P from "./piper.ts";
import "./tokens.css";
import "./wells.css";

export const TABLE = "invest/water_table";
export const WELLS = "invest/monitoring_wells";
/** Where the waters standing and running on the mine were sampled. */
export const SAMPLED = "invest/surface_water_samples";
/** The waters that are drawn as an outline too, whose own card says what was found in them. */
const NAMED = /^(Herman Impoundment|Clear Lake|Northwest Pit|Frog Pond|Green Pond)/;
const KEEP = "sbv2.gwater.v1";
/** What a round takes to become the next while the years play, and how long one stands, ms. */
const TURN_MS = 700, STAND_MS = 260;
/** The colours of the table (`watertable.wgsl`, `ramp`): of the water's elevation, and of its depth. */
export const RAMPS = { elev: ["#103470", "#1664A8", "#269EC8", "#6ED0D6", "#DEF6EC"], depth: ["#F6E296", "#84CC96", "#2C96AA", "#225A9E", "#262666"] };
/** The ends of the colours: the same for every round, so that two can be told apart by them. */
export const ENDS: Record<"elev" | "depth", [number, number]> = { elev: [1318, 1350], depth: [0, 60] };

type RoundOf = { round: number; from: number; to: number; read: number; used: number; dry: number; error: [number, number, number] };
type Lattice = { x0: number; y0: number; cell: number; nx: number; ny: number };
type Overview = { rounds: RoundOf[]; of: number; least: number; shallow: number; wells: number; lattice: Lattice; rule: string; note: string; ground: string };
type Table = RoundOf & { level: number[]; out: [number, string][]; loo: number[]; error_without: [number, number, number] | null; held: { name: string; z: number; by: string; note: string }[]; lo: number; hi: number; acres: number; at_ground_ac: number; rows: [string, string, string][]; marks: [number, number, number][]; z: string; fade: string };
type Sheet = { t: Omit<Table, "used" | "z" | "fade"> & { used: number[] }; z: Float32Array; fade: Float32Array };

/** The site's cards, as this module is given the use of them. */
export type Cards = {
  card: HTMLElement; fresh(): number; live(turn: number): boolean; head(what: string, sub: string): HTMLElement;
  save(name: string, text: string | Uint8Array, type?: string): void; say(text: string, ms?: number): void;
  /** Go to a well and open its card. */
  visit(name: string): void; render(): void; named(): void; off(id: string): void;
};
export type Gwater = {
  sync(table: boolean, wells: boolean): void; waiting(): boolean; controls(): HTMLElement; wellsLine(): HTMLElement;
  /** Whether a feature is a well or a water with a card of its own here: what it is called in the tables. */
  of(layer: string, name: string): string | null;
  /** The card's part: it leads, before `table`; or, on the card of something that is more than a place water was sampled (`fold`), it is folded away at the foot. False where there is nothing to say. */
  fill(site: string, table: HTMLElement, turn: number, fold?: boolean): Promise<boolean>;
  gone(): void; about(): Promise<void>; piper(at?: string): Promise<void>; closePiper(): void; play(on?: boolean): void;
  /** Go to a round by its place in the list of those with a table. */
  go(i: number): Promise<void>; cut(name: string): Promise<boolean>; colour(by: "elev" | "depth"): void;
  state(): { rounds: number; of: number; at: number; mix: number; from: number; to: number; used: number; read: number; playing: boolean; colour: string; arrows: boolean; bar: boolean; ready: boolean; why: string; drawn: number; piper: number };
};

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};
const floats = (b64: string): Float32Array => { const b = fromBase64(b64); return new Float32Array(b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength)); };
const button = (text: string, title: string, on: () => void): HTMLButtonElement => { const b = el("button", "", text); b.type = "button"; b.title = title; b.onclick = on; return b; };
const PLAY = `<svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><path d="M4 2.5v11l9-5.5z" fill="currentColor"/></svg>`;
const PAUSE = `<svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><path d="M4 3h3v10H4zM9 3h3v10H9z" fill="currentColor"/></svg>`;

export function attachGwater(engine: Engine, stream: Stream, compute: Compute, kick: () => void, cards: Cards): Gwater {
  // ---- what is kept of how it was looked at
  const set: { colour: "elev" | "depth"; arrows: boolean; analyte: string; day: number | null; bar: boolean } = { colour: "elev", arrows: true, analyte: "Mercury", day: null, bar: false };
  try { Object.assign(set, JSON.parse(localStorage.getItem(KEEP) ?? "{}")); } catch { /* as it comes */ }
  if (set.colour !== "depth") set.colour = "elev";
  const keep = () => { try { localStorage.setItem(KEEP, JSON.stringify(set)); } catch { /* not kept: the next visit starts as it comes */ } };

  // ---- what is read
  let gw: W.Groundwater | null = null;
  const byName = new Map<string, W.Well>();
  let over: Overview | null = null;
  let ground: Float32Array | null = null;
  let stood: (number | null)[] = [];
  let why = "";
  let readingWells: Promise<W.Groundwater | null> | null = null;
  const wells = (): Promise<W.Groundwater | null> => (readingWells ??= stream.json<W.Groundwater>("g/gwater").then(v => {
    gw = v;
    for (const w of v?.wells ?? []) byName.set(w.id, w);
    if (v) engine.put_wells(JSON.stringify(v.wells.map((w, f) => ({ f, n: w.id, x: w.x, y: w.y, ground: w.ground, toc: w.toc ?? null, top: w.top ?? null, bot: w.bot ?? null, depth: w.depth ?? null }))));
    return v;
  }, (e: unknown) => { readingWells = null; throw e; }));
  let readingChem: Promise<W.Chemistry | null> | null = null;
  const chem = (): Promise<W.Chemistry | null> => (readingChem ??= stream.json<W.Chemistry>("g/gwchem").catch((e: unknown) => { readingChem = null; throw e; }));
  let starting: Promise<boolean> | null = null;
  /** The rounds there are, and the levels in the wells on each. */
  const levels: Float64Array[] = [];
  const start = (): Promise<boolean> => (starting ??= (async () => {
    why = "";
    try {
      const g = await wells();
      if (!g) { why = "this pack has no water levels"; return false; }
      over = await compute.run<Overview>({ kind: "gwater" });
      ground = floats(over.ground);
      stood = W.standing(g.wells, over.rounds.map(r => [r.from, r.to]));
      for (const r of over.rounds) levels.push(Float64Array.from(g.wells, w => W.levelAbout(w, r.from, r.to)?.z ?? NaN));
      if (!over.rounds.length) { why = `no round has the ${over.least} shallow wells a table takes`; return false; }
      // the date it was left at, or the last there is
      const d = set.day ?? Infinity;
      at = over.rounds.reduce((b, r, i) => (Math.abs(mid(r) - Math.min(d, 1e6)) <= Math.abs(mid(over!.rounds[b]!) - Math.min(d, 1e6)) ? i : b), 0);
      return true;
    } catch (e) { why = whyOf(e); starting = null; return false; }
  })());

  // ---- the rounds' surfaces, each worked out once
  const sheets = new Map<number, Promise<Sheet>>();
  const here = new Map<number, Sheet>();
  const sheet = (i: number): Promise<Sheet> => {
    let p = sheets.get(i);
    if (!p) {
      p = compute.run<Table>({ kind: "gwater", round: over!.rounds[i]!.round }).then(t => {
        const s: Sheet = { t: t as unknown as Sheet["t"], z: floats(t.z), fade: Float32Array.from(fromBase64(t.fade), v => v / 255) };
        here.set(i, s);
        return s;
      });
      p.catch(() => sheets.delete(i));
      sheets.set(i, p);
    }
    return p;
  };

  // ---- the date: a round, or on the way from one to the next
  /** The round, and how far from it to the one after, 0 to 1. */
  let at = 0, mix = 0;
  let playing = false;
  let [tableOn, wellsOn] = [false, false];
  let laid = "";
  const mid = (r: RoundOf) => (r.from + r.to) / 2;
  const dayNow = () => { const a = over!.rounds[at]!, b = over!.rounds[Math.min(at + 1, over!.rounds.length - 1)]!; return mid(a) + (mid(b) - mid(a)) * mix; };
  const nearest = () => (mix > 0.5 ? at + 1 : at);
  /** Put what is worked out of the date on the view; what is not yet here is asked for, and comes when it does. */
  const put = () => {
    if (!over || !gw) return;
    const b = mix > 0 ? at + 1 : at;
    if (wellsOn || tableOn) {
      const [p, q] = [levels[at]!, levels[b]!];
      engine.set_well_levels(mix > 0 ? p.map((v, i) => { const w = q[i]!; return Number.isNaN(v) ? (mix > 0.5 ? w : NaN) : Number.isNaN(w) ? (mix < 0.5 ? v : NaN) : v + (w - v) * mix; }) : p);
    }
    if (tableOn) {
      const [s, t] = [here.get(at), here.get(b)];
      if (s && t) {
        const L = over.lattice, k = `${at}|${b}`;
        if (k !== laid) { engine.put_water_table(new Float64Array([L.x0, L.y0, L.cell, L.nx, L.ny]), s.z, s.fade, t.z, t.fade, ground!); laid = k; }
        engine.set_water_date(mix);
      }
    }
    kick();
    paint();
  };
  const style = () => { const [lo, hi] = ENDS[set.colour]; engine.set_water_style(set.colour === "depth", lo, hi, set.arrows); kick(); };
  /** The names that are of a round: the contours' levels, and each well's. While the date moves they are away. */
  const names = (on: boolean) => {
    const s = here.get(at);
    engine.set_water_names("contours", JSON.stringify(on && tableOn && s ? s.t.marks.map(m => [m[0], m[1], m[2], W.ft(m[2], 0)]) : []));
    engine.set_water_names("wells", JSON.stringify(on && wellsOn && gw && levels[at] ? gw.wells.map((w, i) => { const z = levels[at]![i]!; return [w.x, w.y, Math.max(w.ground, w.toc ?? 0), Number.isNaN(z) ? w.id : `${w.id}  ${W.ft(z)}`]; }) : []));
    cards.named();
  };

  let turn = 0;
  /** Come to rest on a round: its surface worked out if it is not, and what is of it said. */
  const rest = async (i: number): Promise<void> => {
    const mine = ++turn;
    [at, mix] = [i, 0];
    set.day = Math.round(mid(over!.rounds[i]!));
    keep();
    put();
    names(true);
    if (tableOn && !here.has(i)) {
      bar.classList.add("busy");
      try { await sheet(i); why = ""; } catch (e) { why = whyOf(e); }
      if (mine !== turn) return;
      put();
      names(true);
    }
    bar.classList.remove("busy");
    paint();
    if (i !== shownRound) { shownRound = i; cards.render(); date?.(); if (aboutOpen()) void about(); }
  };
  let shownRound = -1;
  /** Slide from where the date is to a round. */
  const glide = async (to: number, ms = TURN_MS): Promise<void> => {
    const mine = ++turn;
    const n = over!.rounds.length - 1, from = at + mix, goal = Math.max(0, Math.min(n, to));
    if (tableOn) {
      bar.classList.add("busy");
      // (a jump of years turns the one round into the other: those it passes are not worked out for it)
      const far = Math.abs(goal - from) > 1;
      const wanted = far ? [goal] : [Math.floor(from), Math.min(n, Math.ceil(from)), goal];
      try { await Promise.all(wanted.map(sheet)); } catch (e) { why = whyOf(e); }
      if (mine !== turn) return;
      bar.classList.remove("busy");
      if (far) { await rest(goal); return; }
    }
    if (reduced() || from === goal) { await rest(goal); return; }
    names(false);
    let was = performance.now(), u = 0;
    await new Promise<void>(done => {
      const step = () => {
        if (mine !== turn) { done(); return; }
        // (a frame that took long moves it no further than a fifth of the way: the one surface is seen to become the other)
        const now = performance.now();
        u = Math.min(1, u + Math.min((now - was) / ms, 0.2));
        was = now;
        const p = from + (goal - from) * u * u * (3 - 2 * u);
        if (u >= 1) { done(); return; }
        [at, mix] = [Math.floor(p), p - Math.floor(p)];
        put();
        requestAnimationFrame(step);
      };
      step();
    });
    if (mine === turn) await rest(goal);
  };
  const reduced = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
  const play = (on = !playing): void => {
    if (!over || on === playing) return;
    playing = on;
    paintPlay();
    if (!on) { void glide(nearest(), 200); return; }
    void (async () => {
      if (at >= over!.rounds.length - 1) await rest(0);
      while (playing && at < over!.rounds.length - 1) {
        // the round after next is worked out while this one turns into the next
        if (tableOn) for (const k of [at + 1, at + 2, at + 3]) if (k < over!.rounds.length) sheet(k).catch(() => {});
        await glide(at + 1);
        await new Promise(r => setTimeout(r, reduced() ? 900 : STAND_MS));
      }
      if (playing) { playing = false; paintPlay(); }
    })();
  };

  // ---- the bar: the date, over how the water has stood
  /** The bar up or away, and what else is at the foot of the view told. */
  const raise = (up: boolean) => { bar.hidden = !up; document.body.classList.toggle("gwbar", up); };
  const bar = el("section", "glass");
  bar.id = "gwbar";
  bar.hidden = true;
  bar.setAttribute("aria-label", "Water through time");
  bar.innerHTML = `<header><button type="button" class="play" aria-label="Play the rounds"></button><p><b></b><span></span></p><div class="seg" role="group" aria-label="What the colour is"><button type="button" data-c="elev" title="Coloured by the water's elevation">Elevation</button><button type="button" data-c="depth" title="Coloured by how far down the water is">Depth</button></div><button type="button" class="flow" title="Arrows down the water table's slope">Flow</button><button type="button" class="round" title="The round: its wells, its error, and the wells left out">Round</button><button type="button" class="close" aria-label="Close">×</button></header>
<div class="track"><svg aria-hidden="true"></svg><input type="range" step="any" aria-label="The round of readings"></div>
<div class="leg"><span></span><i><em hidden></em></i><span></span><small></small></div>`;
  document.body.append(bar);
  const $ = <E extends Element>(q: string) => bar.querySelector<E>(q)!;
  const [playBtn, title, sub, track, slide, flowBtn] = [$<HTMLButtonElement>(".play"), $<HTMLElement>("p b"), $<HTMLElement>("p span"), $<SVGSVGElement>(".track svg"), $<HTMLInputElement>(".track input"), $<HTMLButtonElement>(".flow")];
  const TH = 46, INSET = 8;
  const tx = (d: number, w: number) => { const r = over!.rounds, [a, b] = [mid(r[0]!), mid(r[r.length - 1]!)]; return INSET + ((d - a) / (b - a)) * (w - INSET * 2); };
  /** The track: every round a mark, how high the water stood on it against what is usual, and the years. */
  const drawTrack = () => {
    if (!over) return;
    const w = Math.max(200, track.clientWidth || 560);
    track.setAttribute("viewBox", `0 0 ${w} ${TH}`);
    const most = Math.max(1, ...stood.map(v => Math.abs(v ?? 0))), y = (v: number) => 17 - (v / most) * 13;
    let s = `<line class="z" x1="${INSET}" x2="${w - INSET}" y1="17" y2="17"/>`;
    const pts = over.rounds.flatMap((r, i) => (stood[i] === null || stood[i] === undefined ? [] : [[tx(mid(r), w), y(stood[i]!)] as const]));
    if (pts.length > 1) {
      const line = pts.map((p, i) => `${i ? "L" : "M"}${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join("");
      s += `<path class="a" d="${line}L${pts[pts.length - 1]![0].toFixed(1)} 17L${pts[0]![0].toFixed(1)} 17Z"/><path class="l" d="${line}"/>`;
    }
    over.rounds.forEach((r, i) => { const x = tx(mid(r), w).toFixed(1); s += `<line class="t" data-i="${i}" x1="${x}" x2="${x}" y1="30.5" y2="34.5"/>`; });
    for (const yr of W.yearTicks(over.rounds[0]!.from, over.rounds[over.rounds.length - 1]!.to, w < 420 ? 4 : 9)) { const x = tx(W.dayOf(yr), w); if (x > 12 && x < w - 12) s += `<text x="${x.toFixed(1)}" y="${TH - 1.5}" text-anchor="middle">${yr}</text>`; }
    track.innerHTML = s + `<g class="c"><line y1="1" y2="34.5"/><circle r="4.5" cy="17"/></g>`;
    paint();
  };
  const paintPlay = () => { playBtn.innerHTML = playing ? PAUSE : PLAY; playBtn.setAttribute("aria-label", playing ? "Stop" : "Play the rounds"); playBtn.setAttribute("aria-pressed", String(playing)); };
  const paint = () => {
    if (!over || bar.hidden) return;
    const r = over.rounds[nearest()]!, w = Math.max(200, track.clientWidth || 560), x = tx(dayNow(), w);
    const c = track.querySelector<SVGGElement>(".c");
    if (c) {
      c.setAttribute("transform", `translate(${x.toFixed(1)} 0)`);
      const most = Math.max(1, ...stood.map(v => Math.abs(v ?? 0))), [p, q] = [stood[at] ?? 0, stood[mix > 0 ? at + 1 : at] ?? 0];
      c.querySelector("circle")!.setAttribute("cy", (17 - ((p + (q - p) * mix) / most) * 13).toFixed(1));
    }
    if (document.activeElement !== slide || !held) slide.value = String(dayNow());
    title.textContent = W.spanText(r.from, r.to);
    const v = stood[nearest()];
    const high = v === null || v === undefined ? "" : ` · ${Math.abs(v) < 0.05 ? "the water as usual" : `${W.ft(Math.abs(v))} ft ${v > 0 ? "over" : "under"} usual`}`;
    const s = here.get(nearest());
    sub.textContent = why && tableOn ? why : tableOn ? `${r.used} of ${r.read} wells read${high}` : `${r.read} wells read${high}`;
    sub.title = tableOn ? `The table is through ${r.used} shallow wells of the ${r.read} read with water on this round (${r.dry} dry) · a well left out is read within ${W.ft((s?.t.error ?? r.error)[0])} ft by half of them · usual: the median over the wells of how far each stands from its own median` : "";
    slide.setAttribute("aria-valuetext", `${W.spanText(r.from, r.to)}, ${tableOn ? `${r.used} of ` : ""}${r.read} wells, round ${nearest() + 1} of ${over.rounds.length}`);
  };
  const paintStyle = () => {
    for (const b of bar.querySelectorAll<HTMLButtonElement>(".seg button")) b.setAttribute("aria-pressed", String(b.dataset["c"] === set.colour));
    flowBtn.setAttribute("aria-pressed", String(set.arrows));
    const [lo, hi] = ENDS[set.colour];
    const [a, b] = bar.querySelectorAll<HTMLElement>(".leg span");
    a!.textContent = set.colour === "elev" ? `≤ ${W.ft(lo, 0)}` : "0";
    b!.textContent = set.colour === "elev" ? `≥ ${W.ft(hi, 0)}` : `≥ ${hi}`;
    $<HTMLElement>(".leg i").style.background = `linear-gradient(to right, ${RAMPS[set.colour].join(", ")})`;
    $<HTMLElement>(".leg small").textContent = set.colour === "elev" ? "ft, the water's elevation" : "ft down to water";
    bar.classList.toggle("only", !tableOn);
  };
  const colour = (by: "elev" | "depth") => { set.colour = by; keep(); style(); paintStyle(); };
  for (const b of bar.querySelectorAll<HTMLButtonElement>(".seg button")) b.onclick = () => colour(b.dataset["c"] as "elev" | "depth");
  flowBtn.onclick = () => { set.arrows = !set.arrows; keep(); style(); paintStyle(); };
  $<HTMLButtonElement>(".round").onclick = () => void about();
  $<HTMLButtonElement>(".close").onclick = () => { play(false); set.bar = false; keep(); if (tableOn) cards.off(TABLE); else { raise(false); cards.render(); } };
  playBtn.onclick = () => play();
  // the slider: dragged, the rounds either side turn into one another as far as they are worked out; let go, it comes to the nearest
  let held = false;
  const to = (day: number) => {
    const r = over!.rounds;
    let i = 0;
    while (i < r.length - 2 && mid(r[i + 1]!) <= day) i++;
    const f = Math.max(0, Math.min(1, (day - mid(r[i]!)) / (mid(r[i + 1]!) - mid(r[i]!))));
    return i + f;
  };
  slide.addEventListener("pointerdown", () => { held = true; if (playing) { playing = false; paintPlay(); } });
  const let_go = () => { if (!held) return; held = false; void glide(Math.round(to(Number(slide.value))), 180); };
  slide.addEventListener("pointerup", let_go);
  slide.addEventListener("pointercancel", let_go);
  slide.addEventListener("input", () => {
    if (!over) return;
    turn++;
    if (playing) { playing = false; paintPlay(); }
    const p = to(Number(slide.value));
    if (!held) { void glide(Math.round(p), 180); return; }
    const was = at;
    [at, mix] = [Math.floor(p), p - Math.floor(p)];
    if (was !== at) names(false);
    // what the hand is over is worked out; what it has passed is not
    if (tableOn) for (const k of [at, Math.min(at + 1, over.rounds.length - 1)]) if (!here.has(k) && compute.busy < 2) sheet(k).then(() => { if (held) put(); }, () => {});
    put();
  });
  slide.addEventListener("keydown", e => {
    if (!over) return;
    const go = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1, PageUp: 5, PageDown: -5, Home: -1e9, End: 1e9 }[e.key];
    if (go === undefined) return;
    e.preventDefault();
    e.stopPropagation();
    if (playing) { playing = false; paintPlay(); }
    void glide(nearest() + go, 260);
  });
  new ResizeObserver(() => { if (!bar.hidden) drawTrack(); }).observe(bar);
  // what the pointer is over on the table, marked on its colours
  document.addEventListener(READ, e => {
    const r = (e as CustomEvent<Read[]>).detail.find(v => v.layer === TABLE), m = $<HTMLElement>(".leg em");
    m.hidden = !r;
    if (!r) return;
    const deep = r.name?.match(/([\d.]+) ft down/)?.[1];
    const [lo, hi] = ENDS[set.colour], v = set.colour === "elev" ? r.value : Number(deep ?? 0);
    m.style.left = `${(Math.max(0, Math.min(1, (v - lo) / (hi - lo))) * 100).toFixed(1)}%`;
  });

  // ---- the layers going on and off
  const sync = (table: boolean, wellsLayer: boolean) => {
    if (table === tableOn && wellsLayer === wellsOn) return;
    const first = table && !tableOn;
    [tableOn, wellsOn] = [table, wellsLayer];
    if (!tableOn && !wellsOn) { playing = false; paintPlay(); raise(false); if (over) names(false); return; }
    void start().then(ok => {
      if (!tableOn && !wellsOn) return;
      raise((tableOn || set.bar) && ok);
      cards.render();
      if (!ok) { if (tableOn) cards.say(`No water table: ${why}.`); return; }
      slide.min = String(mid(over!.rounds[0]!));
      slide.max = String(mid(over!.rounds[over!.rounds.length - 1]!));
      paintPlay();
      paintStyle();
      drawTrack();
      if (first) style();
      return rest(at).then(() => cards.render());
    });
  };

  // ---- the round, on a card
  const aboutOpen = () => !cards.card.hidden && cards.card.dataset["round"] !== undefined;
  const about = async (): Promise<void> => {
    if (!over || !gw) return;
    const r = over.rounds[nearest()]!, i = nearest();
    const t = cards.fresh();
    const c = cards.card;
    c.dataset["round"] = String(r.round);
    c.append(cards.head("Water table", W.spanText(r.from, r.to)));
    const dl = el("dl");
    c.append(dl);
    dl.append(el("dt", "", "Reading"), el("dd", "", "…"));
    let s: Sheet;
    try { s = await sheet(i); } catch (e) { if (cards.live(t)) dl.replaceChildren(tryAgain("No surface", whyOf(e), about)); return; }
    if (!cards.live(t)) return;
    dl.replaceChildren();
    dl.className = "lv";
    for (const [k, v, more] of s.t.rows) { const dd = el("dd", "", v); if (more) dd.append(el("small", "", more)); dl.append(el("dt", "", k), dd); }
    // the wells it is through, each with what the others would have said of it; and those left out, with why
    const list = (title: string, heads: string[], rows: string[][]) => {
      const d = el("details", "gwlist");
      const t = el("table"), hr = t.createTHead().insertRow(), tb = t.createTBody();
      for (const h of heads) hr.append(el("th", "", h));
      for (const q of rows) { const tr = tb.insertRow(); q.forEach((v, k) => { const td = tr.insertCell(); if (k === 0) { const b = button(v, `${v}: its card`, () => cards.visit(v)); td.append(b); } else td.textContent = v; }); }
      d.append(el("summary", "", title), t);
      return d;
    };
    const W0 = gw.wells;
    const box = el("div", "gwlists");
    box.append(list(`${s.t.used.length} wells used`, ["Well", "Water, ft", "Off the others"], s.t.used.map((w, k) => [W0[w]!.id, W.ft(s.t.level[k]!, 1), `${s.t.loo[k]! < 0 ? "−" : "+"}${W.ft(Math.abs(s.t.loo[k]!))}`])));
    if (s.t.out.length) box.append(list(`${s.t.out.length} left out`, ["Well", "Why"], s.t.out.map(([w, y]) => [W0[w]!.id, y])));
    c.append(box);
    for (const n of new Set(s.t.held.map(h => h.note).filter(Boolean))) c.append(el("p", "note", `${s.t.held.filter(h => h.note === n).map(h => h.name).join(", ")}: ${n}`));
    c.append(el("p", "note", `${over.rule} · ${over.note}`));
    const acts = el("div", "acts");
    acts.append(button("Wells CSV", "The round, a row a well: its level, whether the surface is through it, and its error left out", () => cards.save(`water_table_${W.isoDay(r.from)}.csv`, roundCsv(s))));
    acts.append(button("Grid", "The water's elevation as an ESRI ASCII grid with its projection and what it is, zipped", () => {
      const L = over!.lattice, cells = new Float32Array(L.nx * L.ny);
      for (let j = 0; j < L.ny; j++) for (let k = 0; k < L.nx; k++) { const q = j * L.nx + k; cells[(L.ny - 1 - j) * L.nx + k] = s.fade[q]! > 0 ? s.z[q]! : NaN; }
      const z = gridZip(`water_table_${W.isoDay(r.from)}`, { rect: [L.x0 - L.cell / 2, L.y0 - L.cell / 2, L.x0 + (L.nx - 0.5) * L.cell, L.y0 + (L.ny - 0.5) * L.cell], size: [L.nx, L.ny] }, cells, [`The water table at the Sulphur Bank Mercury Mine, ${W.spanText(r.from, r.to)}: elevation, feet NAVD88.`, `Through ${s.t.used.length} shallow wells of ${s.t.read} read with water.`, ...s.t.rows.map(([k, v, more]) => `${k}: ${[v, more].filter(Boolean).join(", ")}`), over!.rule, over!.note]);
      if (z) cards.save(`water_table_${W.isoDay(r.from)}.zip`, z, "application/zip"); else cards.say("The grid could not be written.");
    }));
    c.append(acts);
  };
  const roundCsv = (s: Sheet): string => {
    const rows = [...s.t.used.map((w, k) => [w, s.t.level[k], "used", s.t.loo[k], ""] as const), ...s.t.out.map(([w, y]) => [w, W.levelAbout(gw!.wells[w]!, s.t.from, s.t.to, 0)?.z ?? "", "left out", "", y] as const)];
    return ["well,easting_ft,northing_ft,water_elev_ft,table,error_left_out_ft,why", ...rows.map(([w, z, u, e, y]) => [gw!.wells[w]!.id, gw!.wells[w]!.x, gw!.wells[w]!.y, z, u, e, /[",]/.test(y) ? `"${y.replace(/"/g, '""')}"` : y].join(","))].join("\n") + "\n";
  };

  // ---- under the layers' rows in the panel
  const controls = (): HTMLElement => {
    const d = el("div", "gwctl");
    if (!over) { d.append(why ? tryAgain("No water table", why, async () => { starting = null; if (await start()) await rest(at); cards.render(); }) : el("p", "", "Reading the wells…")); return d; }
    const r = over.rounds[at]!;
    d.append(el("p", "", `${W.spanText(r.from, r.to)} · ${r.used} shallow wells · round ${at + 1} of ${over.rounds.length}`), row());
    return d;
  };
  /** The tables of every well, and the figure of every water. */
  const row = (): HTMLElement => {
    const p = el("p", "btns");
    p.append(button("Piper", "What the ions of every water make it: a Piper diagram, and a Stiff for each", () => void piper()),
      button("Levels CSV", "Every level read in every well", () => void wells().then(g => { if (g) cards.save("sbmm_water_levels.csv", W.levelsCsv(g.wells, g.sources)); }, e => cards.say(`No levels: ${whyOf(e)}.`))),
      button("Chemistry CSV", "Every water result of every well and of the open waters", () => void chem().then(c => { if (c) cards.save("sbmm_water_chemistry.csv", W.chemCsv(c)); }, e => cards.say(`No results: ${whyOf(e)}.`))));
    return p;
  };
  const wellsLine = (): HTMLElement => {
    const d = el("div", "gwctl");
    if (!over) { d.append(why ? tryAgain("No water levels", why, async () => { starting = null; if (await start()) await rest(at); cards.render(); }) : el("p", "", "Reading the wells…")); return d; }
    const r = over.rounds[at]!;
    const line = el("p", "", `Water as of ${W.spanText(r.from, r.to)} `);
    if (!tableOn && bar.hidden) line.append(button("Through time", "The rounds of readings, across the foot of the view", () => { set.bar = true; keep(); raise(true); paintStyle(); drawTrack(); cards.render(); }));
    d.append(line);
    if (!tableOn) d.append(row());
    return d;
  };

  // ---- a well's card
  const of = (layer: string, name: string): string | null => (layer.startsWith(WELLS) ? name : layer.startsWith(SAMPLED) ? name.split(" · ").pop()! : /^(design\/gis_water|base\/place_names)/.test(layer) ? NAMED.exec(name)?.[0] ?? null : null);
  /** The date on the open card's hydrograph follows the bar's. */
  let date: (() => void) | null = null;
  let walled = false;
  const gone = () => { date = null; delete cards.card.dataset["round"]; delete cards.card.dataset["well"]; cards.card.classList.remove("hasgw"); if (walled) { walled = false; if (engine.clear_strip()) kick(); } };
  new MutationObserver(() => { if (cards.card.hidden && (walled || date)) gone(); }).observe(cards.card, { attributes: true, attributeFilter: ["hidden"] });

  /** A pointer or the arrow keys along a chart: the nearest of its things, a cursor on it, and what it is said under it. */
  const follow = (box: HTMLElement, things: { x: number; y: number; text: string }[], wide: number, high: number, usual: string, mark?: (i: number) => void) => {
    const svg = box.querySelector("svg"), out = el("p", "said", usual);
    if (!svg || !things.length) { box.append(out); return; }
    box.append(out);
    out.setAttribute("aria-live", "polite");
    let on = -1;
    const cur = svg.querySelector<SVGGElement>(".c");
    const show = (i: number) => {
      on = i;
      const t = things[i];
      out.textContent = t ? t.text : usual;
      cur?.setAttribute("visibility", t ? "visible" : "hidden");
      if (t && cur) { cur.querySelector("line")?.setAttribute("x1", String(t.x)); cur.querySelector("line")?.setAttribute("x2", String(t.x)); cur.querySelector("circle")!.setAttribute("cx", String(t.x)); cur.querySelector("circle")!.setAttribute("cy", String(t.y)); }
      mark?.(i);
    };
    svg.addEventListener("pointermove", e => {
      const r = svg.getBoundingClientRect(), [x, y] = [((e.clientX - r.left) / r.width) * wide, ((e.clientY - r.top) / r.height) * high];
      let [best, gap] = [-1, Infinity];
      things.forEach((t, i) => { const g = Math.hypot(t.x - x, (t.y - y) * 0.35); if (g < gap) { best = i; gap = g; } });
      if (best !== on) show(best);
    });
    svg.addEventListener("pointerleave", () => show(-1));
    svg.addEventListener("blur", () => show(-1));
    svg.addEventListener("keydown", e => {
      const d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
      if (!d) return;
      e.preventDefault();
      e.stopPropagation();
      show(on < 0 ? (d > 0 ? 0 : things.length - 1) : Math.max(0, Math.min(things.length - 1, on + d)));
    });
  };

  const fill = async (site: string, table: HTMLElement, mine: number, fold = false): Promise<boolean> => {
    const got = await Promise.all([tried(wells()), tried(chem())] as const);
    if (!cards.live(mine)) return false;
    const [g, c] = [got[0].v, got[1].v];
    const w = byName.get(site);
    const box = el("div", "gw");
    const lost = got.find(q => q.why)?.why;
    if (lost) box.append(tryAgain(`${got[0].why ? "Its water levels" : "Its water's chemistry"} did not load`, lost, async () => { box.remove(); await fill(site, table, mine, fold); }));
    const has = c?.samples.some(s => s.site === site);
    if (!w && !has && !lost) return false;
    const card = cards.card;
    card.classList.toggle("hasgw", !fold);
    card.dataset["well"] = site;
    // where the water was sampled over much of the years its level was read, the two charts are kept to the same days
    let span: [number, number] | null = null;
    /** The recent rounds on their own, or all the years. */
    let near_ = false;
    const RECENT = W.dayOf(2021);
    /** A day the chemistry's pointer is on, marked on the levels over it. */
    let also: (day: number | null) => void = () => {};
    let zoom: ((on: boolean) => [number, number]) | null = null;
    if (w && g) {
      const days = c?.samples.filter(s => s.site === site).map(s => s.day) ?? [];
      if (w.levels.length > 1 && days.length > 1) {
        const [a, b] = [Math.min(...days, w.levels[0]![0]), Math.max(...days, w.levels[w.levels.length - 1]![0])];
        if (Math.max(...days) - Math.min(...days) > 0.4 * (b - a)) span = [a - (b - a) * 0.015, b + (b - a) * 0.015];
      }
      const whole = span, own = w;
      const fig = el("figure", "hydro");
      const drawH = () => {
        // (kept to the recent years, only their readings are drawn, at a scale of their own)
        const w = near_ ? { ...own, levels: own.levels.filter(l => l[0] >= RECENT) } : own;
        const near = w.levels.length ? W.besides(g, span?.[0] ?? w.levels[0]![0], span?.[1] ?? w.levels[w.levels.length - 1]![0]) : [];
        fig.innerHTML = W.hydrograph(w, near, over && (tableOn || wellsOn) ? mid(over.rounds[at]!) : null, span);
        const h = W.hydroGeom(w, W.aboutOf(near), span);
        const n = w.levels.filter(l => l[2] !== null).length;
        if (!h) { fig.replaceChildren(el("p", "said", "No water level on record.")); return; }
        follow(fig, w.levels.map(l => ({ x: h.x(l[0]), y: l[2] !== null ? h.y(l[2]) : h.foot - 4, text: W.readingText(w, l, g.sources) })), W.HYDRO.w, W.HYDRO.h, n ? `${n} levels · ft NAVD88 · down the pipe, ft below ground` : "never read with water in it");
        // (over a chart whose axis is drawn in there is room for what is said of it, beside the head of the pipe)
        fig.classList.toggle("inset", h.top - W.HYDRO.t >= 40);
        const line = fig.querySelector<SVGLineElement>(".also");
        also = day => { line?.setAttribute("visibility", day === null ? "hidden" : "visible"); if (day !== null) for (const k of ["x1", "x2"]) line?.setAttribute(k, h.x(day).toFixed(1)); };
      };
      drawH();
      date = drawH;
      const dl = el("dl", "lv");
      for (const [k, v, tip] of W.levelRows(w)) {
        // the number leads; what it is of, and when, is under it
        const m = /^([\d.,]+(?: – [\d.,]+)?(?: ft)?)(?: · | )?(.*)$/.exec(v), div = el("div"), dd = el("dd");
        dd.append(el("b", "", m?.[1] ?? v));
        if (m?.[2]) dd.append(el("small", "", ` ${m[2]}`));
        if (tip) { dd.title = tip; dd.append(el("small", "", ` ${tip}`)); }
        div.append(el("dt", "", k), dd);
        dl.append(div);
      }
      box.append(fig, dl);
      for (const n of w.notes ?? []) box.append(el("p", "note", n));
      // four rounds or more in the last few years, and others before them: they can be looked at on their own
      if (whole && new Set(days.filter(d => d >= RECENT)).size >= 4 && w.levels.some(l => l[0] >= RECENT)) zoom = on => { near_ = on; span = on ? [RECENT, whole[1]] : whole; drawH(); return span; };
    } else if (g) {
      const water = g.waters.find(q => q.name === site), known = g.known?.name === site ? g.known.levels : [];
      if (water) {
        const fig = el("figure", "hydro");
        const drawL = () => {
          const q = W.levelChart(site, water.levels, known, over && (tableOn || wellsOn) ? mid(over.rounds[at]!) : null);
          if (!q) return;
          fig.innerHTML = q.svg;
          const [zs, by] = [water.levels.map(l => l[1]), new Map(known.map(k => [k.day, k.by]))];
          const all = [...water.levels, ...known.map(k => [k.day, k.z] as [number, number])].sort((a, b) => a[0] - b[0]);
          follow(fig, all.map(l => ({ x: q.x(l[0]), y: q.y(l[1]), text: `${W.dayText(l[0])} · ${W.ft(l[1], 2)} ft · ${by.get(l[0]) ?? water.by}` })), W.TREND.w, W.TREND.h, `${water.levels.length.toLocaleString("en-US")} levels, ${W.ft(Math.min(...zs))} to ${W.ft(Math.max(...zs))} ft${known.length ? ` · ringed: ${known.map(k => k.by).join(", ")}` : ""}`);
        };
        drawL();
        date = drawL;
        box.append(fig, el("p", "note", `${water.note[0]!.toUpperCase()}${water.note.slice(1)}${water.dry ? ` · ${water.dry} readings of nothing are taken as dry` : ""}`));
      }
    }
    if (c && has) box.append(chemistry(c, site, !!w, span, d => also(d), zoom));
    if (c && has) { const i = ionsPart(c, site); if (i) box.append(i); }
    const acts = el("div", "acts");
    if (w && (w.depth || w.bot)) acts.append(button("Cut", "The ground cut open at the well: its casing, its screen and the water, on the view", () => void cut(site)));
    if (w?.levels.length) acts.append(button("Levels CSV", `Every level read in ${site}`, () => cards.save(`${site}_levels.csv`, W.levelsCsv([w], g!.sources))));
    if (c && has) acts.append(button("Chemistry CSV", `Every result of ${site}'s water`, () => cards.save(`${site.replace(/\s+/g, "_")}_chemistry.csv`, W.chemCsv(c, new Set([site])))));
    if (acts.childElementCount) box.append(acts);
    if (w?.levels.length && g) box.append(readings(w, g.sources));
    if (fold) {
      const d = el("details", "gwfold");
      d.append(el("summary", "", "Its level, and what is in it"), box);
      d.addEventListener("toggle", () => card.classList.toggle("hasgw", d.open));
      const foot = card.querySelector("footer");
      if (foot) foot.before(d); else card.append(d);
      return true;
    }
    table.before(box);
    if (w) box.append(table);
    return true;
  };
  /** Every reading, folded away: the latest first. */
  const readings = (w: W.Well, sources: string[]): HTMLElement => {
    const d = el("details", "gwlist"), t = el("table");
    t.innerHTML = `<thead><tr><th>Date</th><th>To water</th><th>Elevation</th><th>By</th></tr></thead>`;
    const b = t.createTBody();
    for (const l of [...w.levels].reverse()) { const r = b.insertRow(); for (const v of [W.dayText(l[0]), l[1] === null ? "—" : W.ft(l[1], 2), l[3] ? "dry" : l[2] === null ? "—" : W.ft(l[2], 2), (sources[l[4]] ?? "").replace("EA database ", "EA ").replace("PDI ", "")]) r.insertCell().textContent = v; }
    d.append(el("summary", "", `${w.levels.length} readings`), t);
    return d;
  };
  const chemistry = (c: W.Chemistry, site: string, well: boolean, span: [number, number] | null, also: (day: number | null) => void, zoom: ((on: boolean) => [number, number]) | null): HTMLElement => {
    const box = el("section", "chem");
    const had = W.analytesOf(c, site);
    const sel = el("select");
    sel.setAttribute("aria-label", "What was measured");
    for (const group of [...new Set(had.map(h => c.analytes[h.i]!.group))]) {
      const og = el("optgroup");
      og.label = group;
      for (const h of had) { const a = c.analytes[h.i]!; if (a.group === group) og.append(new Option(`${a.name.trim()}${a.unit && a.unit !== "pH units" ? `, ${a.unit}` : ""}`, String(h.i))); }
      sel.append(og);
    }
    const like = had.find(h => c.analytes[h.i]!.name === set.analyte) ?? had.find(h => c.analytes[h.i]!.sym === "Hg") ?? had[0]!;
    sel.value = String(like.i);
    const head = el("h5");
    head.append(el("span", "", "In its water"), sel);
    // which season the line joins: set for each thing measured to the one there is most of, until it is chosen here
    const when = el("select", "when");
    when.setAttribute("aria-label", "The season the line joins");
    for (const q of W.SEASONS) when.append(new Option(q.name, q.key));
    let season: W.Season | null = null;
    when.onchange = () => { season = when.value as W.Season; draw(); };
    const tail = el("p", "note");
    const opts = el("p", "opts");
    if (zoom) {
      const z = button("Since 2021", "The rounds since 2021 on their own, on both charts", () => { const on = z.getAttribute("aria-pressed") !== "true"; z.setAttribute("aria-pressed", String(on)); span = zoom(on); draw(); });
      z.setAttribute("aria-pressed", "false");
      opts.append(z);
    }
    opts.append(when);
    const fig = el("figure", "trend");
    const key = el("p", "tkey");
    const draw = () => {
      const a = Number(sel.value);
      const { dots } = W.dotsOf(c, site, a, span);
      const lv = (["site", "mcl"] as const).flatMap(k => c.levels[k].at[String(a)] ?? []);
      const g = W.trendGeom(dots, lv, span);
      const seasonal = well && W.seasonOf(dots) !== "all", of_ = seasonal ? season ?? W.seasonOf(dots) : "all";
      when.hidden = !seasonal;
      when.value = of_;
      tail.textContent = seasonal && c.analytes[a]!.sym === "Hg" ? "Dissolved mercury is higher in spring at 8 of the 9 dam wells sampled enough to say: a season is compared with itself." : "";
      tail.hidden = !tail.textContent;
      fig.innerHTML = W.trend(c, site, a, of_, span);
      fig.dataset["analyte"] = c.analytes[a]!.name;
      const lit = (i: number) => { also(dots[i]?.day ?? null); for (const m of fig.querySelectorAll(".m")) m.classList.toggle("at", (m as SVGElement).dataset["k"] === String(i)); };
      follow(fig, g ? dots.map(d => ({ x: g.x(d.day), y: g.y(d.v), text: W.dotText(c, a, d) })) : [], W.TREND.w, W.TREND.h, W.trendSaid(c, site, a, of_, span) || "rejected at validation, not shown", lit);
      const kinds: string[] = [];
      if (dots.some(d => !d.diss)) kinds.push(`<i class="tt"></i>total`);
      if (dots.some(d => d.diss)) kinds.push(`<i class="ds"></i>dissolved`);
      const aside = [...new Set(dots.map(d => d.how).filter(h => W.ASIDE.has(h)))];
      if (aside.length) kinds.push(`<i class="sq"></i>${aside.join(", ")}`);
      if (dots.some(d => d.nd)) kinds.push(`<i class="nd"></i>under its limit`);
      if (dots.some(d => d.dup || d.split)) kinds.push(`<i class="dup"></i>duplicate`);
      if (seasonal) kinds.push(`<b class="sp"></b>spring`, `<b class="au"></b>autumn`);
      key.innerHTML = kinds.map(k => `<span>${k}</span>`).join("");
    };
    sel.onchange = () => { set.analyte = c.analytes[Number(sel.value)]!.name; keep(); draw(); };
    draw();
    box.append(head, opts, fig, key, tail);
    // a sample that is in the report's data and not in its printed tables says so
    if (site === "Herman Impoundment" && c.samples.some(s => s.site === site && s.day > W.dayOf(2026, 1, 1))) box.append(el("p", "note", "The sample of 4 Mar 2026 is in the PDI's data and not in its printed tables."));
    return box;
  };
  const ionsPart = (c: W.Chemistry, site: string): HTMLElement | null => {
    const all = c.ions.filter(i => i.site === site).sort((a, b) => a.day - b.day), good = all.filter(P.balances);
    if (!all.length) return null;
    const box = el("section", "ions");
    const head = el("h5", "", "Its major ions");
    box.append(head);
    if (!good.length) { box.append(el("p", "note", `${all.length === 1 ? "Its one round does" : `None of its ${all.length} rounds do`} not balance within ${P.BALANCE_PCT} %: not drawn.`)); return box; }
    let on = good.length - 1;
    const fam = P.familyOf(site, byName);
    const figs = el("div", "pair"), said = el("p", "said");
    const paintIons = () => {
      const i = good[on]!;
      figs.innerHTML = `<figure>${P.piper(good.map((q, k) => ({ ions: q, ink: fam.ink, key: String(k), on: k === on })), 176, { small: true }).svg}</figure><figure>${P.stiff(i, 176, 140, fam.ink, P.stiffTop(...good))}<figcaption>meq/L</figcaption></figure>`;
      const o = P.otherShare(i);
      said.textContent = `${W.dayText(i.day)} · ${P.kind(i)}${i.ph === undefined ? "" : ` · pH ${i.ph.toFixed(1)}`}${i.tds === undefined ? "" : ` · ${W.conc(i.tds)} mg/L dissolved`} · balance ${i.balance > 0 ? "+" : i.balance < 0 ? "−" : ""}${Math.abs(i.balance).toFixed(1)} %${o > P.OTHER ? ` · ${Math.round(o * 100)} % of the cations are Fe, Al, Mn, NH₄ and acid, which a Piper has no corner for` : ""}`;
    };
    if (good.length > 1) {
      const s = el("select");
      s.setAttribute("aria-label", "The round");
      good.forEach((i, k) => s.append(new Option(W.dayText(i.day), String(k))));
      s.value = String(on);
      s.onchange = () => { on = Number(s.value); paintIons(); };
      head.append(s);
    }
    head.append(button("All waters", "Every water of the site on one Piper diagram", () => void piper(site)));
    paintIons();
    box.append(figs, said);
    if (good.length < all.length) box.append(el("p", "note", `${all.length - good.length} of ${all.length} rounds do not balance within ${P.BALANCE_PCT} % and are not drawn.`));
    return box;
  };

  // ---- the ground cut open at a well
  const cut = async (name: string): Promise<boolean> => {
    const w = byName.get(name);
    if (!w) return false;
    if (walled) { walled = false; if (engine.clear_strip()) kick(); return false; }
    const foot = w.ground - Math.max(w.depth ?? 0, w.bot ?? 0), i = gw!.wells.indexOf(w);
    const z = over ? levels[at]![i]! : W.levelAbout(w, 1e6, 1e6, 1e7)?.z ?? NaN;
    const day = over ? W.levelAbout(w, over.rounds[at]!.from, over.rounds[at]!.to)?.day : undefined;
    const long = Math.max(90, Math.min(300, (w.ground - foot) * 1.8)), az = (engine.camera()[3]! * Math.PI) / 180;
    // the wall is square to where the view looks from, the well standing just in front of it
    const [ux, uy] = [Math.cos(az), -Math.sin(az)], back = 1.6;
    const [cx, cy] = [w.x + Math.sin(az) * back, w.y + Math.cos(az) * back];
    const line = [cx - (ux * long) / 2, cy - (uy * long) / 2, cx + (ux * long) / 2, cy + (uy * long) / 2];
    const top = Math.max(w.ground, w.toc ?? 0) + long * 0.25, bot = Math.min(foot, Number.isNaN(z) ? foot : z) - Math.max(6, (w.ground - foot) * 0.14);
    const at5 = Array.from({ length: Math.ceil(long / 4) + 1 }, (_, k) => { const s = Math.min(long, k * 4); const v = engine.water_at(line[0]! + ux * s, line[1]! + uy * s); return [s, v.length ? v[0]! : NaN] as [number, number]; });
    const pic = wallArt({ long, top, bot, ground: w.ground, foot, screen: w.top !== undefined && w.bot !== undefined ? [w.ground - w.top, w.ground - w.bot] : null, water: Number.isNaN(z) ? null : z, day: day === undefined ? "" : W.dayText(day), table: at5.some(p => !Number.isNaN(p[1])) ? at5 : null, unit: w.unit ?? "" });
    const bmp = await createImageBitmap(pic);
    if (!engine.set_strip(bmp, new Float64Array(line), 0, 1, top, 0, bot, 1, Math.max(80, (w.ground - bot) * 2.4))) { cards.say("The ground could not be cut there."); return false; }
    walled = true;
    // looked at a little down from in front, so that the middle of the wall and not its head is in the middle of the view
    const front = Math.min((w.ground - bot) * 0.95, long * 0.5);
    engine.fly(w.x - Math.sin(az) * front, w.y - Math.cos(az) * front, (az * 180) / Math.PI, 26, Math.max(110, long * 1.1), NaN);
    kick();
    return true;
  };

  // ---- every water on one figure
  const drawer = el("section", "glass drawer");
  drawer.id = "piper";
  drawer.hidden = true;
  drawer.setAttribute("aria-label", "Water types");
  drawer.innerHTML = `<header><b>Water types</b><span class="what"></span><select aria-label="Which rounds"><option value="last">each water's last round</option><option value="all">every round</option></select><button type="button" class="csv" title="Every round with its major ions, and whether it balances">CSV</button><button type="button" class="close" aria-label="Close">×</button></header><div class="body"><figure class="big"></figure><div class="side"><div class="fams" role="group" aria-label="Which waters"></div><p class="said" aria-live="polite"></p><div class="stiffs"></div></div></div>`;
  document.body.append(drawer);
  const D = <E extends Element>(q: string) => drawer.querySelector<E>(q)!;
  const away = new Set<string>();
  let chosen: P.Mark | null = null, marks: P.Mark[] = [];
  let ionsAll: W.Ions[] = [], chemAll: W.Chemistry | null = null;
  const which = D<HTMLSelectElement>("select");
  const paintPiper = () => {
    if (drawer.hidden || !chemAll) return;
    const good = ionsAll.filter(P.balances);
    const last = new Map<string, W.Ions>();
    for (const i of good) last.set(i.site, i);
    const show = which.value === "all" ? good : [...last.values()];
    marks = show.map(i => { const f = P.familyOf(i.site, byName); return { ions: i, ink: f.ink, key: f.key }; }).filter(m => !away.has(m.key));
    if (chosen) { const c = chosen.ions; chosen = marks.find(m => m.ions === c) ?? marks.find(m => m.ions.site === c.site) ?? null; }
    for (const m of marks) if (chosen && m.ions.site === chosen.ions.site) m.on = true;
    D(".what").textContent = `${good.length} of ${ionsAll.length} rounds with every major ion balance within ${P.BALANCE_PCT} % · ${last.size} waters`;
    const fig = D<HTMLElement>(".big");
    // as large as the drawer has room for, both ways: the figure is a little under nine tenths as high as it is wide
    const wide = Math.floor(Math.max(280, Math.min(fig.clientWidth || 520, ((D<HTMLElement>(".body").clientHeight || 480) - 66) / 0.867 + 60)));
    fig.innerHTML = P.piper(marks, wide).svg;
    fig.querySelector("svg")!.style.width = `${wide}px`;
    const fams = D<HTMLElement>(".fams");
    fams.replaceChildren(...P.FAMILIES.flatMap(f => {
      const n = show.filter(i => P.familyOf(i.site, byName).key === f.key).length;
      if (!n) return [];
      const b = button("", away.has(f.key) ? `Show the ${f.name} waters` : `Put the ${f.name} waters away`, () => { if (away.has(f.key)) away.delete(f.key); else away.add(f.key); paintPiper(); });
      b.setAttribute("aria-pressed", String(!away.has(f.key)));
      const sw = el("i");
      sw.style.background = f.ink;
      b.append(sw, `${f.name} ${n}`);
      return [b];
    }));
    // a Stiff for each water shown, at its last round of those shown, each on a scale of its own
    const per = new Map<string, P.Mark>();
    for (const m of marks) per.set(m.ions.site, m);
    const st = D<HTMLElement>(".stiffs");
    st.replaceChildren(...[...per.values()].sort((a, b) => P.FAMILIES.findIndex(f => f.key === a.key) - P.FAMILIES.findIndex(f => f.key === b.key) || a.ions.site.localeCompare(b.ions.site, "en", { numeric: true })).map(m => {
      const b = button("", P.markText(m.ions), () => { chosen = m; paintPiper(); });
      b.dataset["site"] = m.ions.site;
      b.setAttribute("aria-pressed", String(chosen?.ions.site === m.ions.site));
      b.innerHTML = P.stiff(m.ions, 150, 78, m.ink);
      b.prepend(el("span", "", m.ions.site));
      return b;
    }));
    paintChosen();
  };
  const paintChosen = () => {
    const p = D<HTMLElement>(".said");
    p.replaceChildren();
    if (!chosen) { p.textContent = marks.some(m => P.otherShare(m.ions) > P.OTHER) ? "Hollow: over a quarter of the cations are iron, aluminium, manganese, ammonium and acid, which the figure has no corner for." : ""; return; }
    p.append(P.markText(chosen.ions));
    const s = chosen.ions.site;
    if (byName.has(s)) p.append(" ", button("Its card", `${s} on the view, and its card`, () => cards.visit(s)));
  };
  const big = D<HTMLElement>(".big");
  const near = (e: PointerEvent): P.Mark | null => { const g = (e.target as Element).closest<SVGGElement>(".mk"); return g ? marks[Number(g.dataset["k"])] ?? null : null; };
  big.addEventListener("pointermove", e => {
    const m = near(e);
    for (const g of big.querySelectorAll<SVGGElement>(".mk")) g.classList.toggle("hot", !!m && marks[Number(g.dataset["k"])] === m);
    if (m) D<HTMLElement>(".said").textContent = P.markText(m.ions); else paintChosen();
  });
  big.addEventListener("pointerleave", () => paintChosen());
  big.addEventListener("click", e => { chosen = near(e as PointerEvent); paintPiper(); });
  which.onchange = () => paintPiper();
  D<HTMLButtonElement>(".csv").onclick = () => { if (chemAll) cards.save("sbmm_major_ions.csv", P.ionsCsv(ionsAll, chemAll.sources)); };
  const closePiper = () => { if (drawer.hidden) return; drawer.hidden = true; document.body.classList.remove("sectioned"); };
  D<HTMLButtonElement>(".close").onclick = closePiper;
  document.addEventListener(DRAWER, e => { if ((e as CustomEvent).detail !== "piper") closePiper(); });
  addEventListener("keydown", e => { if (e.key === "Escape" && !drawer.hidden && drawer.contains(document.activeElement)) { closePiper(); e.stopPropagation(); } }, true);
  new ResizeObserver(() => { if (!drawer.hidden) paintPiper(); }).observe(drawer);
  const piper = async (site?: string): Promise<void> => {
    document.dispatchEvent(new CustomEvent(DRAWER, { detail: "piper" }));
    drawer.hidden = false;
    document.body.classList.add("sectioned");
    const got = await tried(Promise.all([chem(), wells()]));
    if (drawer.hidden) return;
    if (!got.v?.[0]) { big.replaceChildren(got.why ? tryAgain("The results did not load", got.why, () => piper(site)) : el("p", "", "This pack has no water results.")); return; }
    chemAll = got.v[0];
    ionsAll = [...chemAll.ions].sort((a, b) => a.day - b.day);
    chosen = null;
    if (site) { const i = [...ionsAll].reverse().find(q => q.site === site && P.balances(q)); if (i) chosen = { ions: i, ink: "", key: "" }; }
    paintPiper();
    const [list, b] = [D<HTMLElement>(".stiffs"), drawer.querySelector<HTMLElement>(`.stiffs [aria-pressed="true"]`)];
    if (b) list.scrollTop = b.offsetTop - list.offsetTop - 8;
  };

  const state = () => {
    const r = over?.rounds[at];
    return { rounds: over?.rounds.length ?? 0, of: over?.of ?? 0, at, mix, from: r?.from ?? 0, to: r?.to ?? 0, used: r?.used ?? 0, read: r?.read ?? 0, playing, colour: set.colour, arrows: set.arrows, bar: !bar.hidden, ready: !!over && (!tableOn || (here.has(at) && laid === `${at}|${at}`)), why, drawn: (JSON.parse(engine.groundwater()) as { drawn: number }).drawn, piper: drawer.hidden ? 0 : marks.length };
  };
  return { sync, waiting: () => tableOn && !why && !(over && here.has(at)), controls, wellsLine, of, fill, gone, about, piper, closePiper, play, go: i => glide(i), cut, colour, state };
}

/** The wall behind a well that is cut open: the ground, the water in it, and what the well is, at its side. */
export function wallArt(o: { long: number; top: number; bot: number; ground: number; foot: number; screen: [number, number] | null; water: number | null; day: string; table: [number, number][] | null; unit: string }): HTMLCanvasElement {
  const s = Math.min(10, 2400 / Math.max(o.long, o.top - o.bot)), c = document.createElement("canvas");
  [c.width, c.height] = [Math.round(o.long * s), Math.round((o.top - o.bot) * s)];
  const g = c.getContext("2d")!, Y = (z: number) => (o.top - z) * s, X = (f: number) => f * s, mid = o.long / 2;
  const earth = g.createLinearGradient(0, Y(o.ground), 0, c.height);
  earth.addColorStop(0, "#B19D81");
  earth.addColorStop(0.18, "#A08D73");
  earth.addColorStop(1, "#867560");
  g.fillStyle = earth;
  g.fillRect(0, 0, c.width, c.height);
  // grain, so that it reads as ground and not as a card (the same every time)
  let q = 20260;
  const rnd = () => (q = (q * 16807) % 2147483647) / 2147483647;
  for (let k = 0; k < o.long * (o.top - o.bot) * 0.5; k++) { g.fillStyle = rnd() < 0.5 ? "rgba(255,240,215,0.09)" : "rgba(38,26,14,0.11)"; const r = (0.06 + rnd() * rnd() * 0.42) * s; g.beginPath(); g.ellipse(rnd() * c.width, rnd() * c.height, r, r * 0.6, rnd() * 3, 0, 7); g.fill(); }
  // below the water: wet
  const line = o.table?.filter(p => !Number.isNaN(p[1])) ?? null;
  const wet = (path: () => void, alpha: number) => { g.save(); path(); g.fillStyle = `rgba(22,92,150,${alpha})`; g.fill(); g.restore(); };
  if (line && line.length > 1) {
    wet(() => { g.beginPath(); line.forEach((p, i) => { if (i) g.lineTo(X(p[0]), Y(p[1])); else g.moveTo(X(p[0]), Y(p[1])); }); g.lineTo(X(line[line.length - 1]![0]), c.height); g.lineTo(X(line[0]![0]), c.height); g.closePath(); }, 0.42);
    g.beginPath();
    line.forEach((p, i) => { if (i) g.lineTo(X(p[0]), Y(p[1])); else g.moveTo(X(p[0]), Y(p[1])); });
    g.strokeStyle = "#8FE0FF";
    g.lineWidth = 0.28 * s;
    g.stroke();
  }
  // elevations, up both sides
  const span = o.ground - o.bot, step = [2, 5, 10, 20, 50].find(v => span / v <= 9) ?? 50, F = Math.max(1.5, Math.min(4.2, o.long / 37));
  const set = (px: number, w = 500) => { g.font = `${w} ${(px * s).toFixed(1)}px ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif`; };
  g.textBaseline = "middle";
  for (let z = Math.ceil(o.bot / step) * step; z < o.ground + step; z += step) {
    g.strokeStyle = "rgba(24,17,10,0.22)";
    g.lineWidth = 0.1 * s;
    g.beginPath();
    g.moveTo(0, Y(z));
    g.lineTo(c.width, Y(z));
    g.stroke();
    set(F * 0.8);
    g.fillStyle = "rgba(28,19,10,0.78)";
    g.textAlign = "left";
    g.fillText(z.toLocaleString("en-US"), F * 0.4 * s, Y(z) - F * 0.55 * s);
    g.textAlign = "right";
    g.fillText(z.toLocaleString("en-US"), c.width - F * 0.4 * s, Y(z) - F * 0.55 * s);
  }
  // what is beside the well: its screen on the right, the water in it on the left
  const off = Math.max(3, o.long * 0.03);
  const say = (f: number, z: number, text: string, more: string, right: boolean, ink: string) => {
    g.textAlign = right ? "left" : "right";
    g.lineJoin = "round";
    const at = X(f + (right ? F * 0.5 : -F * 0.5));
    for (const [t, dy, px, w] of [[text, more ? -0.5 : 0, F, 700], [more, 0.72, F * 0.78, 500]] as [string, number, number, number][]) {
      if (!t) continue;
      set(px, w);
      g.strokeStyle = "rgba(26,18,10,0.82)";
      g.lineWidth = px * 0.3 * s;
      g.strokeText(t, at, Y(z) + dy * F * s);
      g.fillStyle = ink;
      g.fillText(t, at, Y(z) + dy * F * s);
    }
  };
  const n = (v: number) => v.toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  if (o.screen) {
    const [a, b] = o.screen, x = mid + off;
    g.strokeStyle = "#FFE3A3";
    g.lineWidth = 0.3 * s;
    g.beginPath();
    g.moveTo(X(x - off * 0.4), Y(a));
    g.lineTo(X(x), Y(a));
    g.lineTo(X(x), Y(b));
    g.lineTo(X(x - off * 0.4), Y(b));
    g.stroke();
    say(x, (a + b) / 2, `screen ${n(a)} – ${n(b)} ft`, `${n(o.ground - a)} – ${n(o.ground - b)} ft down${o.unit ? ` · ${o.unit}` : ""}`, true, "#FFE9BC");
  }
  if (o.water !== null) {
    const x = mid - off;
    if (!line) { g.strokeStyle = "#8FE0FF"; g.lineWidth = 0.28 * s; g.setLineDash([1.2 * s, 0.8 * s]); g.beginPath(); g.moveTo(X(mid - o.long * 0.16), Y(o.water)); g.lineTo(X(mid + o.long * 0.16), Y(o.water)); g.stroke(); g.setLineDash([]); }
    // the sign a level is drawn with
    const t = F * 0.75, tx = x - (line ? 0 : o.long * 0.13);
    g.fillStyle = "#BFEFFF";
    g.beginPath();
    g.moveTo(X(tx - t * 0.6), Y(o.water + t));
    g.lineTo(X(tx + t * 0.6), Y(o.water + t));
    g.lineTo(X(tx), Y(o.water));
    g.fill();
    say(tx - t, o.water + F * 1.9, `water ${n(o.water)} ft`, `${n(o.ground - o.water)} ft down${o.day ? ` · ${o.day}` : ""}`, false, "#D5F4FF");
  }
  return c;
}
