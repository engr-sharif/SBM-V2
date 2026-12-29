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
import * as L from "./lake.ts";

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

/** `lake`, `hi`: the levels of Clear Lake and the impoundment on it; `over`: how far the shallow wells by the shore stood over the lake, at the middle. */
type RoundOf = { round: number; from: number; to: number; read: number; used: number; dry: number; error: [number, number, number]; lake: number | null; hi: number | null; hi_by: string | null; shore: number; over: number | null };
type Lattice = { x0: number; y0: number; cell: number; nx: number; ny: number };
type Overview = { rounds: RoundOf[]; of: number; least: number; shallow: number; wells: number; /** How far off a well is read from the others — half the time, and nine times in ten — by how far off the nearest of them is, up to so many feet (null: any farther). */ trust: [number | null, number, number][]; lattice: Lattice; rule: string; note: string; ground: string };
type Table = RoundOf & { level: number[]; out: [number, string][]; loo: number[]; error_without: [number, number, number] | null; held: { name: string; z: number; by: string; note: string }[]; lo: number; hi: number; acres: number; at_ground_ac: number; rows: [string, string, string][]; flow: { ways: { to: string; rim: boolean; p: [number, number, number][] }[] }; z: string; fade: string };
type Sheet = { t: Omit<Table, "used" | "z" | "fade"> & { used: number[] }; z: Float32Array; fade: Float32Array };

/** The site's cards, as this module is given the use of them. */
export type Cards = {
  card: HTMLElement; fresh(): number; live(turn: number): boolean; head(what: string, sub: string): HTMLElement;
  save(name: string, text: string | Uint8Array, type?: string): void; say(text: string, ms?: number): void;
  /** Go to a well and open its card. */
  visit(name: string): void; render(): void; named(): void; off(id: string): void;
  /** Whether a tool has the pointer: nothing is read under it then. */ busy(): boolean;
};
export type Gwater = {
  sync(table: boolean, wells: boolean): void; waiting(): boolean; controls(): HTMLElement; wellsLine(): HTMLElement;
  /** Whether a feature is a well or a water with a card of its own here: what it is called in the tables. */
  of(layer: string, name: string): string | null;
  /** The card's part: it leads, before `table`; or, on the card of something that is more than a place water was sampled (`fold`), it is folded away at the foot. False where there is nothing to say. */
  fill(site: string, table: HTMLElement, turn: number, fold?: boolean): Promise<boolean>;
  gone(): void; about(): Promise<void>;
  /** Clear Lake's card, or the impoundment's: its level through time, against the other's and the wells'. */
  water(name: string): Promise<void>;
  piper(at?: string): Promise<void>; closePiper(): void; play(on?: boolean): void;
  /** Go to a round by its place in the list of those with a table. */
  go(i: number): Promise<void>; cut(name: string): Promise<boolean>; colour(by: "elev" | "depth"): void;
  state(): { rounds: number; of: number; at: number; mix: number; from: number; to: number; used: number; read: number; playing: boolean; colour: string; arrows: boolean; bar: boolean; ready: boolean; why: string; drawn: number; piper: number; added: number; ways: number };
};

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};
/** What the bar's words are, for who has not met them: behind its "?". */
const SAYS: [string, string][] = [
  ["Elevation", "How high the water stands, in feet above sea level (NAVD88). Water moves from high to low, so this is the one that shows which way it goes."],
  ["Depth", "How far down you would dig to reach it: the ground's elevation less the water's."],
  ["HI", "The Herman Impoundment, the flooded pit. Read by hand to 2015, by instruments since."],
  ["Shore wells", `The shallow wells within ${L.BESIDE_FT} ft of Clear Lake. When their water stands over the lake's, groundwater is going into the lake.`],
  ["Flow", "The ways water goes down the water table. Orange starts at HI."],
  ["Round", "The few days in which the wells were all read. Scroll over this bar, or drag along it, to go from one to the next."],
  ["Wells left out", "Deep wells read the pressure far below, not where the water table is. Details lists them, with why."],
];
const COMPASS = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
/** A level of HI this many days from a day is still said for it, with the day it was read. */
const NEAR_DAYS = 45;
const floats = (b64: string): Float32Array => { const b = fromBase64(b64); return new Float32Array(b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength)); };
/** Whether a place is inside a ring. */
const within = (ring: [number, number][], x: number, y: number): boolean => { let on = false; for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) { const [a, b] = [ring[i]!, ring[j]!]; if (a[1] > y !== b[1] > y && x < ((b[0] - a[0]) * (y - a[1])) / (b[1] - a[1]) + a[0]) on = !on; } return on; };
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
  /** Levels of the impoundment added on this computer: they stand among the pack's own, and go with every job. */
  let added = L.keptLevels(), own: L.Level[] = [];
  /** What each of the pack's own levels of it was read by. */
  const readBy = new Map<number, string>();
  const high = () => gw?.waters.find(w => w.name === L.HIGH);
  const withAdded = () => { const h = high(); if (h) h.levels = [...own, ...added].sort((a, b) => a[0] - b[0]); };
  const job = (round?: number) => ({ kind: "gwater", ...(round === undefined ? {} : { round }), ...(added.length ? { read: added } : {}) });
  const wells = (): Promise<W.Groundwater | null> => (readingWells ??= stream.json<W.Groundwater>("g/gwater").then(v => {
    gw = v;
    own = (high()?.levels as unknown as [number, number, number?][] | undefined ?? []).map(l => { readBy.set(l[0], high()!.bys?.[l[2] ?? 0] ?? high()!.by); return [l[0], l[1]]; });
    withAdded();
    for (const w of v?.wells ?? []) byName.set(w.id, w);
    if (v) engine.put_wells(JSON.stringify(v.wells.map((w, f) => ({ f, n: w.id, x: w.x, y: w.y, ground: w.ground, toc: w.toc ?? null, top: w.top ?? null, bot: w.bot ?? null, depth: w.depth ?? null }))));
    return v;
  }, (e: unknown) => { readingWells = null; throw e; }));
  let readingLake: Promise<L.LakeRecord | null> | null = null;
  const lake = (): Promise<L.LakeRecord | null> => (readingLake ??= stream.json<L.LakeRecord>("g/lake").catch((e: unknown) => { readingLake = null; throw e; }));
  let readingHigh: Promise<L.HighRecord | null> | null = null;
  const pit = (): Promise<L.HighRecord | null> => (readingHigh ??= stream.json<L.HighRecord>("g/hi").catch((e: unknown) => { readingHigh = null; throw e; }));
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
      over = await compute.run<Overview>(job());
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
    const had = sheets.get(i);
    if (had) return had;
    const p: Promise<Sheet> = compute.run<Table>(job(over!.rounds[i]!.round)).then(t => {
        const s: Sheet = { t: t as unknown as Sheet["t"], z: floats(t.z), fade: Float32Array.from(fromBase64(t.fade), v => v / 255) };
        // (one asked for before a reading was added is not the round's any more)
        if (sheets.get(i) === p) here.set(i, s);
        return s;
      });
      p.catch(() => { if (sheets.get(i) === p) sheets.delete(i); });
    sheets.set(i, p);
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
    ask();
  };
  const style = () => { const [lo, hi] = ENDS[set.colour]; engine.set_water_style(set.colour === "depth", lo, hi, set.arrows); kick(); };
  /** What is of a round and of no day between two: the contours' names, each well's, and the ways the water goes. While the date moves they are away. */
  const names = (on: boolean) => {
    const s = here.get(at);
    // (the contours are named by the engine, along the lines themselves, wherever the view is)
    engine.set_water_lines(on && tableOn && !!s);
    engine.set_water_names(JSON.stringify(on && wellsOn && gw && levels[at] ? gw.wells.map((w, i) => { const z = levels[at]![i]!; return [w.x, w.y, Math.max(w.ground, w.toc ?? 0), Number.isNaN(z) ? w.id : `${w.id}  ${W.ft(z)}`]; }) : []));
    engine.set_water_ways(JSON.stringify(on && tableOn && s ? s.t.flow.ways.map(w => [w.p, w.rim, w.to === L.LAKE]) : []));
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
  bar.innerHTML = `<header><button type="button" class="play" aria-label="Play the rounds"></button><p><b></b><span></span></p><div class="seg" role="group" aria-label="What the colour is"><button type="button" data-c="elev" title="How high the water stands, in feet above sea level">Elevation</button><button type="button" data-c="depth" title="How far down from the ground the water is">Depth</button></div><button type="button" class="flow" title="The ways the water goes down the water table">Flow</button><button type="button" class="round" title="This round: its wells, its error, and the wells left out">Details</button><button type="button" class="help" aria-label="What these are" title="What these are" aria-expanded="false">?</button><button type="button" class="close" aria-label="Close">×</button></header>
<div class="nums"><button type="button" class="hi" title="HI: the Herman Impoundment, the flooded pit. Its card"><small>HI</small><b></b><span></span></button><button type="button" class="lake" title="Clear Lake, by USGS at Lakeport. Its card"><small>Clear Lake</small><b></b><span></span></button><p class="apart" title="How much higher HI stands than Clear Lake"><small>HI over the lake</small><b></b><span></span></p><p class="shore" title="The shallow wells within ${L.BESIDE_FT} ft of the shore, at the middle: where they stand over the lake the groundwater goes into it"><small>Shore wells over the lake</small><b></b><span></span></p></div>
<div class="track"><svg aria-hidden="true"></svg><svg class="cur" aria-hidden="true"></svg><svg class="cur hov" aria-hidden="true" hidden></svg><input type="range" step="any" aria-label="The round of readings"><div class="tag" hidden></div></div>
<div class="leg"><span></span><i><em hidden></em></i><span></span><small></small><span class="key" title="The ways the water goes down the table"><b class="rim"></b>from HI<b></b>from elsewhere</span></div>
<dl class="says glass" hidden>${SAYS.map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`).join("")}</dl>`;
  document.body.append(bar);
  const $ = <E extends Element>(q: string) => bar.querySelector<E>(q)!;
  const [playBtn, title, sub, track, cur, slide, flowBtn] = [$<HTMLButtonElement>(".play"), $<HTMLElement>("p b"), $<HTMLElement>("p span"), $<SVGSVGElement>(".track svg"), $<SVGSVGElement>(".track .cur"), $<HTMLInputElement>(".track input"), $<HTMLButtonElement>(".flow")];
  const [hov, tag, says, help] = [$<SVGSVGElement>(".track .hov"), $<HTMLElement>(".track .tag"), $<HTMLElement>(".says"), $<HTMLButtonElement>(".help")];
  /** The track's own margins: at the left, room for its elevations. */
  const INSET = 8, GUT = 38;
  const tx = (d: number, w: number) => { const r = over!.rounds, [a, b] = [mid(r[0]!), mid(r[r.length - 1]!)]; return GUT + ((d - a) / (b - a)) * (w - GUT - INSET); };
  /** Where an elevation is on the track: the one axis of the two waters and the wells between them. */
  let ty: (z: number) => number = () => 0;
  /** The track: the impoundment's level and the lake's on one axis, each round's wells by the shore between them, the rounds, and the years. */
  const drawTrack = () => {
    if (!over || !gw) return;
    const w = Math.max(200, track.clientWidth || 560), h = Math.max(56, track.clientHeight || 78), foot = h - 23, r = over.rounds, [d0, d1] = [mid(r[0]!), mid(r[r.length - 1]!)];
    track.setAttribute("viewBox", `0 0 ${w} ${h}`);
    const of = (name: string) => (gw!.waters.find(q => q.name === name)?.levels ?? []).filter(l => l[0] >= d0 && l[0] <= d1);
    const [lk, hi] = [of(L.LAKE), of(L.HIGH)];
    const zs = [...lk, ...hi].map(l => l[1]).concat(r.flatMap(q => (q.hi === null ? [] : [q.hi])));
    const [lo, up] = zs.length ? [Math.min(...zs) - 0.6, Math.max(...zs) + 0.6] : [0, 1];
    ty = z => 3 + (1 - (z - lo) / (up - lo)) * (foot - 6);
    const x = (d: number) => tx(d, w);
    let s = "";
    for (const v of W.ticks(lo, up, 2)) s += `<line class="z" x1="${GUT}" x2="${w - INSET}" y1="${ty(v).toFixed(1)}" y2="${ty(v).toFixed(1)}"/><text class="zt" x="${GUT - 6}" y="${(ty(v) + 3.5).toFixed(1)}" text-anchor="end">${W.ft(v, 0)}</text>`;
    if (lk.length) s += `<path class="a" d="${L.path(lk, x, ty)}L${x(lk[lk.length - 1]![0]).toFixed(1)} ${foot - 1}L${x(lk[0]![0]).toFixed(1)} ${foot - 1}Z"/><path class="l lake" d="${L.path(lk, x, ty)}"/>`;
    s += `<path class="l hi" d="${L.path(hi, x, ty, 200)}"/>` + (hi.length > 400 ? hi.filter((p, i) => p[0] - (hi[i - 1]?.[0] ?? -1e9) > 5) : hi).map(p => `<circle class="p hi" cx="${x(p[0]).toFixed(1)}" cy="${ty(p[1]).toFixed(1)}" r="1.5"/>`).join("");
    r.forEach((q, i) => {
      const px = x(mid(q)).toFixed(1);
      s += `<line class="t" data-i="${i}" x1="${px}" x2="${px}" y1="${foot + 2}" y2="${foot + 6}"/>`;
      if (q.lake !== null && q.over !== null) s += `<circle class="p shore" cx="${px}" cy="${ty(q.lake + q.over).toFixed(1)}" r="1.6"/>`;
    });
    for (const yr of W.yearTicks(d0, d1, w < 420 ? 4 : 9)) { const px = x(W.dayOf(yr)); if (px > GUT && px < w - 12) s += `<text x="${px.toFixed(1)}" y="${h - 1.5}" text-anchor="middle">${yr}</text>`; }
    track.innerHTML = s;
    // (the cursor is a picture of its own over it: moved every frame, it has the lines under it drawn again on none)
    for (const c of [cur, hov]) c.setAttribute("viewBox", `0 0 12 ${h}`);
    cur.innerHTML = hov.innerHTML = `<g class="c"><line x1="6" x2="6" y1="1" y2="${foot + 6}"/><circle class="hi" cx="6" r="3.6"/><circle class="lake" cx="6" r="3.6"/></g>`;
    told = "";
    paint();
  };
  const paintPlay = () => { playBtn.innerHTML = playing ? PAUSE : PLAY; playBtn.setAttribute("aria-label", playing ? "Stop" : "Play the rounds"); playBtn.setAttribute("aria-pressed", String(playing)); };
  let told = "";
  const paint = () => {
    if (!over || bar.hidden) return;
    const r = over.rounds[nearest()]!, w = Math.max(200, track.clientWidth || 560), x = tx(dayNow(), w);
    const c = cur.querySelector<SVGGElement>(".c");
    if (c) {
      cur.style.transform = `translateX(${(x - 6).toFixed(1)}px)`;
      const [p, q] = [over.rounds[at]!, over.rounds[mix > 0 ? at + 1 : at]!];
      for (const k of ["hi", "lake"] as const) {
        const e = c.querySelector(`circle.${k}`)!, z = p[k] === null ? (mix > 0.5 ? q[k] : null) : q[k] === null ? (mix < 0.5 ? p[k] : null) : p[k]! + (q[k]! - p[k]!) * mix;
        e.setAttribute("visibility", z === null ? "hidden" : "visible");
        if (z !== null) e.setAttribute("cy", ty(z).toFixed(1));
      }
    }
    if (document.activeElement !== slide || !held) slide.value = String(dayNow());
    // what is said is of a round: it is said again when that is another, or its surface has come. (In the hand the date is
    // a day, and what is said is that day's)
    const day = held ? Math.round(dayNow()) : null, now = `${nearest()}|${day}|${tableOn}|${here.has(nearest())}|${why}|${added.length}|${r.hi}`;
    if (now === told) return;
    told = now;
    title.textContent = day === null ? W.spanText(r.from, r.to) : W.dayText(day);
    const v = stood[nearest()];
    const high_ = v === null || v === undefined ? "" : `${Math.abs(v) < 0.05 ? "the water of the site stood as usual" : `the water of the site stood ${W.ft(Math.abs(v))} ft ${v > 0 ? "over" : "under"} usual (the median over the wells of how far each stands from its own median)`}`;
    const s = here.get(nearest());
    sub.textContent = why && tableOn ? why : day !== null ? `the nearest round: ${W.spanText(r.from, r.to)}` : `${tableOn ? `${r.used} of ${r.read}` : r.read} wells read`;
    sub.title = [tableOn ? `The table is through ${r.used} shallow wells of the ${r.read} read with water on this round (${r.dry} dry) · a well left out is read within ${W.ft((s?.t.error ?? r.error)[0])} ft by half of them` : "", high_].filter(Boolean).join(" · ");
    nums(day, r);
    slide.setAttribute("aria-valuetext", `${W.spanText(r.from, r.to)}, ${tableOn ? `${r.used} of ` : ""}${r.read} wells, round ${nearest() + 1} of ${over.rounds.length}`);
  };
  /** HI and the lake on a day: what was read on it, or — of HI — the nearest reading, and the day of that. */
  const onDay = (day: number): { hi: L.Level | null; lake: L.Level | null } => ({ hi: L.nearLevel(high()?.levels ?? [], day, NEAR_DAYS), lake: L.nearLevel((gw?.waters.find(w => w.name === L.LAKE)?.levels ?? []) as L.Level[], day, 2) });
  /** When HI was read nearest a day it was not read near, as it is said. */
  const readNear = (day: number): string => { const l = L.nearLevel(high()?.levels ?? [], day, Infinity); return l ? `nearest read ${W.dayText(l[0])}` : ""; };
  /** The four numbers over the chart: the round's own, or a day's while the date is in the hand. */
  const nums = (day: number | null, r: RoundOf) => {
    const put = (cls: string, v: number | null, dp: number, more: string) => {
      const e = $<HTMLElement>(`.nums .${cls}`), b = e.querySelector("b")!;
      b.replaceChildren(v === null ? "—" : W.ft(Math.abs(v), dp), ...(v === null ? [] : [el("i", "", "ft")]));
      e.querySelector("span")!.textContent = more;
    };
    const d = onDay(day ?? Math.round(mid(r))), hi = day === null ? r.hi : d.hi?.[1] ?? null, lake = day === null ? r.lake : d.lake?.[1] ?? null;
    const read = d.hi?.[0], on = day === null ? read !== undefined && read >= r.from && read <= r.to : read === day;
    put("hi", hi, 2, hi === null ? readNear(day ?? mid(r)) : day === null && /between two readings/.test(r.hi_by ?? "") ? "between two readings" : read === undefined ? "" : on && day !== null ? "read that day" : `read ${W.dayText(read)}`);
    put("lake", lake, 2, "daily mean");
    put("apart", hi === null || lake === null ? null : hi - lake, 1, "");
    put("shore", r.over, 1, r.over === null ? "too few read" : `${r.over < 0 ? "under it · " : ""}${r.shore} wells`);
    $<HTMLElement>(".nums .shore small").textContent = r.over !== null && r.over < 0 ? "Shore wells under the lake" : "Shore wells over the lake";
  };
  const paintStyle = () => {
    for (const b of bar.querySelectorAll<HTMLButtonElement>(".seg button")) b.setAttribute("aria-pressed", String(b.dataset["c"] === set.colour));
    flowBtn.setAttribute("aria-pressed", String(set.arrows));
    const [lo, hi] = ENDS[set.colour];
    const [a, b] = bar.querySelectorAll<HTMLElement>(".leg span");
    a!.textContent = set.colour === "elev" ? `≤ ${W.ft(lo, 0)}` : "0";
    b!.textContent = set.colour === "elev" ? `≥ ${W.ft(hi, 0)}` : `≥ ${hi}`;
    $<HTMLElement>(".leg i").style.background = `linear-gradient(to right, ${RAMPS[set.colour].join(", ")})`;
    $<HTMLElement>(".leg small").textContent = set.colour === "elev" ? "ft above sea level" : "ft down to water";
    lined = "";
    sayLines();
    $<HTMLElement>(".leg .key").hidden = !set.arrows;
    bar.classList.toggle("only", !tableOn);
  };
  /** How far apart the contours are, which goes with how near they are looked at. */
  let lined = "";
  const sayLines = () => {
    if (bar.hidden || !tableOn) return;
    const { lines } = JSON.parse(engine.groundwater()) as { lines?: number }, text = lines ? ` · a line every ${lines === 0.5 ? "half a foot" : lines === 1 ? "foot" : `${lines} ft`}` : "";
    if (text === lined) return;
    lined = text;
    $<HTMLElement>(".leg small").textContent = (set.colour === "elev" ? "ft above sea level" : "ft down to water") + text;
  };
  setInterval(() => { if (!document.hidden) sayLines(); }, 400);
  const colour = (by: "elev" | "depth") => { set.colour = by; keep(); style(); paintStyle(); ask(); };
  for (const b of bar.querySelectorAll<HTMLButtonElement>(".seg button")) b.onclick = () => colour(b.dataset["c"] as "elev" | "depth");
  flowBtn.onclick = () => { set.arrows = !set.arrows; keep(); style(); paintStyle(); };
  $<HTMLButtonElement>(".round").onclick = () => void about();
  $<HTMLButtonElement>(".nums .hi").onclick = () => void water(L.HIGH);
  $<HTMLButtonElement>(".nums .lake").onclick = () => void water(L.LAKE);
  const explain = (on: boolean) => { says.hidden = !on; help.setAttribute("aria-expanded", String(on)); };
  help.onclick = () => explain(says.hidden);
  document.addEventListener("pointerdown", e => { if (!says.hidden && !(e.target as Element).closest?.("#gwbar .says, #gwbar .help")) explain(false); }, true);
  bar.addEventListener("keydown", e => { if (e.key === "Escape" && !says.hidden) { explain(false); help.focus(); e.stopPropagation(); } });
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
  slide.addEventListener("pointerdown", () => { held = true; point(null); if (playing) { playing = false; paintPlay(); } });
  const let_go = () => { if (!held) return; held = false; told = ""; void glide(Math.round(to(Number(slide.value))), 180); };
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
  // the pointer over the chart: the two waters on the day under it, whatever round is shown
  const point = (x: number | null) => {
    const off = x === null || !over || !gw || held;
    hov.toggleAttribute("hidden", off);
    tag.hidden = off;
    if (off) return;
    const r = over!.rounds, w = Math.max(200, track.clientWidth), [a, b] = [mid(r[0]!), mid(r[r.length - 1]!)];
    const day = Math.round(Math.max(a, Math.min(b, a + ((x! - GUT) / (w - GUT - INSET)) * (b - a)))), px = tx(day, w), d = onDay(day);
    hov.style.transform = `translateX(${(px - 6).toFixed(1)}px)`;
    for (const k of ["hi", "lake"] as const) { const e = hov.querySelector(`circle.${k}`)!, z = d[k]; e.setAttribute("visibility", z ? "visible" : "hidden"); if (z) e.setAttribute("cy", ty(z[1]).toFixed(1)); }
    const line = (cls: string, name: string, text: string, more = "") => { const p = el("p", cls); p.append(el("span", "", name), el("b", "", text)); if (more) p.append(el("small", "", more)); return p; };
    tag.replaceChildren(el("time", "", W.dayText(day)),
      line("hi", "HI", d.hi ? `${W.ft(d.hi[1], 2)} ft` : "not read", d.hi ? (d.hi[0] !== day ? `read ${W.dayText(d.hi[0])}` : "") : readNear(day)),
      line("lake", "Clear Lake", d.lake ? `${W.ft(d.lake[1], 2)} ft` : "not read"),
      ...(d.hi && d.lake ? [line("", "HI over it", `${W.ft(d.hi[1] - d.lake[1], 1)} ft`)] : []));
    const left = px + 12 + tag.offsetWidth > w;
    tag.style.transform = `translate(${Math.round(left ? px - 12 - tag.offsetWidth : px + 12)}px, ${Math.round((track.clientHeight - 18 - tag.offsetHeight) / 2)}px)`;
  };
  const chart = track.parentElement!;
  chart.addEventListener("pointermove", e => { if (e.pointerType !== "touch") point(e.clientX - track.getBoundingClientRect().left); });
  chart.addEventListener("pointerleave", () => point(null));
  // the wheel over the bar goes from round to round, down and right to the later
  let [turned, last, goal] = [0, 0, null as number | null];
  bar.addEventListener("wheel", e => {
    if (!over || e.ctrlKey) return;
    e.preventDefault();
    if (held) return;
    const now = performance.now(), d = (Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY) * (e.deltaMode === 1 ? 32 : e.deltaMode === 2 ? 100 : 1);
    if (now - last > 500) { turned = 0; goal = null; }
    turned += d;
    if (Math.abs(turned) < 40 || now - last < 70) return;
    if (playing) { playing = false; paintPlay(); }
    goal = Math.max(0, Math.min(over.rounds.length - 1, (goal ?? nearest()) + Math.sign(turned)));
    [turned, last] = [0, now];
    void glide(goal, 200);
  }, { passive: false });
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

  // ---- what is under the pointer, beside it: the water there, and how well it is known
  const view = document.getElementById("view") as HTMLCanvasElement, chip = el("div");
  chip.id = "gwread";
  chip.hidden = true;
  view.after(chip);
  let over_: { x: number; y: number } | null = null, pressed = false, asked = false;
  /** The used well of the round nearest a place, how far off it is, and how well a place that far from one is known. */
  const known = (x: number, y: number): { name: string; off: number; usual: number; most: number; far: boolean } | null => {
    const s = here.get(at);
    if (!s || !gw || mix > 0) return null;
    let [name, off] = ["", Infinity];
    for (const w of s.t.used) { const q = gw.wells[w]!, d = Math.hypot(q.x - x, q.y - y); if (d < off) [name, off] = [q.id, d]; }
    const t = over!.trust.find(t => t[0] === null || off < t[0]);
    return t ? { name, off, usual: t[1], most: t[2], far: t[0] === null } : null;
  };
  /** The water that lies open at a place: which, and how it stood on the round. */
  const open = (x: number, y: number): string | null => gw?.open?.find(o => (o.name === L.HIGH || o.name === L.LAKE) && within(o.ring, x, y))?.name ?? null;
  const readHere = () => {
    asked = false;
    const p = over_;
    if (!p || !tableOn || pressed || !over || cards.busy()) { chip.hidden = true; return; }
    const v = Array.from(engine.water_under(p.x, p.y)), deep = set.colour === "depth", r = over.rounds[nearest()]!;
    const lead = (n: string, what: string) => { const b = el("p", "lead"); b.append(el("b", "", n), el("span", "", what)); return b; };
    const put: HTMLElement[] = [];
    if (v.length) {
      const [x, y, z, fall, to, ground] = v as [number, number, number, number, number, number], down = ground - z, k = known(x, y);
      const said = down < 0 ? `${W.ft(-down)} ft above the ground` : `${W.ft(down)} ft down`;
      put.push(lead(deep ? said : `${W.ft(z)} ft`, deep ? "to water" : "water"));
      put.push(el("p", "", deep ? `Water at ${W.ft(z)} ft, ground at ${W.ft(ground)} ft` : `${said}, ground at ${W.ft(ground)} ft`));
      put.push(el("p", "", fall < 5e-4 ? "Level here" : `Flows ${COMPASS[Math.round(to / 45) % 8]}, falling ${W.ft(fall * 100, fall < 0.01 ? 2 : 1)} ft in 100 ft`));
      if (k) put.push(el("p", k.far ? "sure rough" : "sure", k.far ? `Rough here: no shallow well within 400 ft, and it can be ${W.ft(k.most, 0)} ft out` : `Usually within ${W.ft(k.most)} ft`), el("p", "well", `Nearest well ${k.name}, ${W.ft(k.off, 0)} ft away`));
    } else {
      const g = engine.pick(p.x, p.y), name = g.length ? open(g[0]!, g[1]!) : null;
      if (name) {
        const z = name === L.LAKE ? r.lake : r.hi;
        put.push(lead(z === null ? "Not read" : `${W.ft(z, 2)} ft`, name === L.LAKE ? "Clear Lake" : "HI"));
        if (name === L.HIGH && r.hi !== null && r.lake !== null) put.push(el("p", "", `${W.ft(r.hi - r.lake)} ft over Clear Lake`));
        put.push(el("p", "well", W.spanText(r.from, r.to)));
      }
    }
    if (!put.length) { chip.hidden = true; return; }
    chip.replaceChildren(...put);
    chip.hidden = false;
    // over the pointer and to its right: what is pointed at is named under it (layers.ts)
    const [w, h] = [chip.offsetWidth, chip.offsetHeight], x = p.x + 18 + w > view.clientWidth ? p.x - 18 - w : p.x + 18;
    chip.style.transform = `translate(${Math.round(Math.max(6, x))}px, ${Math.round(p.y - h - 12 < 60 ? p.y + 22 : p.y - h - 12)}px)`;
  };
  const ask = () => { if (!asked && (tableOn || !chip.hidden)) { asked = true; requestAnimationFrame(readHere); } };
  const spot = (e: PointerEvent) => { const b = view.getBoundingClientRect(); over_ = { x: e.clientX - b.left, y: e.clientY - b.top }; ask(); };
  view.addEventListener("pointermove", e => { if (e.pointerType === "touch") return; pressed = e.buttons > 0; spot(e); });
  view.addEventListener("pointerleave", e => { if (e.pointerType === "touch") return; over_ = null; ask(); });
  let press: [number, number] | null = null;
  view.addEventListener("pointerdown", e => { press = [e.clientX, e.clientY]; pressed = true; if (e.pointerType === "touch") over_ = null; ask(); });
  // (a finger has nothing to hover with: what it taps is read, until it is on the glass again)
  view.addEventListener("pointerup", e => { pressed = false; const p = press; press = null; if (e.pointerType !== "touch") { ask(); return; } if (p && Math.hypot(e.clientX - p[0], e.clientY - p[1]) < 10) spot(e); });
  view.addEventListener("pointercancel", () => { pressed = false; over_ = null; ask(); });
  // (the view under a pointer that rests can move, and the finer ground come: it is read as the coordinates are)
  document.addEventListener(READ, ask);

  // ---- the layers going on and off
  const sync = (table: boolean, wellsLayer: boolean) => {
    if (table === tableOn && wellsLayer === wellsOn) return;
    const first = table && !tableOn;
    [tableOn, wellsOn] = [table, wellsLayer];
    if (!tableOn && !wellsOn) { playing = false; paintPlay(); raise(false); explain(false); if (over) names(false); ask(); return; }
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
    p.append(button("Clear Lake", "The lake's level since 1913, and how the wells by its shore stand against it", () => void water(L.LAKE)),
      button("HI", "HI, the Herman Impoundment: its level through time, over the lake's; readings are added there", () => void water(L.HIGH)),
      button("Piper", "What the ions of every water make it: a Piper diagram, and a Stiff for each", () => void piper()),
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
  const gone = () => { date = null; delete cards.card.dataset["round"]; delete cards.card.dataset["water"]; delete cards.card.dataset["well"]; cards.card.classList.remove("hasgw"); if (walled) { walled = false; if (engine.clear_strip()) kick(); } };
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
          follow(fig, all.map(l => ({ x: q.x(l[0]), y: q.y(l[1]), text: `${W.dayText(l[0])} · ${W.ft(l[1], 2)} ft · ${readBy.get(l[0]) && site === L.HIGH ? readBy.get(l[0]) : by.get(l[0]) ?? water.by}` })), W.TREND.w, W.TREND.h, `${water.levels.length.toLocaleString("en-US")} levels, ${W.ft(Math.min(...zs))} to ${W.ft(Math.max(...zs))} ft${known.length ? ` · ringed: ${known.map(k => k.by).join(", ")}` : ""}`);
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
    if (g && (site === L.LAKE || site === L.HIGH)) acts.prepend(button("Its level", site === L.LAKE ? "Its level since 1913, and the wells beside it" : "Its level over Clear Lake's, and readings to add", () => void water(site)));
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
    head.append(when);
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

  // ---- the two waters, each on a card
  /** What was read is added to what is kept, and everything worked out of the impoundment's level is worked out again. */
  const relevel = async (v: L.Level[]): Promise<void> => {
    added = v;
    if (!L.keepLevels(v)) cards.say("This browser would not keep them: they are here until the page is closed.");
    withAdded();
    if (!over) return;
    sheets.clear();
    here.clear();
    laid = "";
    try { over = await compute.run<Overview>(job()); } catch (e) { why = whyOf(e); }
    if (!bar.hidden) drawTrack();
    if (tableOn || wellsOn) await rest(at);
    cards.render();
  };
  const water = async (name: string): Promise<void> => {
    const t = cards.fresh(), c = cards.card, isLake = name === L.LAKE;
    c.dataset["water"] = isLake ? "lake" : "high";
    c.classList.add("hasgw");
    c.append(cards.head(name, isLake ? "USGS 11450000 at Lakeport" : "HI · its level"));
    const box = el("div", "gw");
    c.append(box);
    box.append(el("p", "note", "Reading…"));
    const none = Promise.resolve({ v: null, why: "" });
    const [g, rec, log] = await Promise.all([tried(wells()), isLake ? tried(lake()) : none, isLake ? none : tried(pit())] as const);
    if (!cards.live(t)) return;
    box.replaceChildren();
    if (!g.v || (isLake && !rec.v)) { box.append(tryAgain("No levels", g.why || rec.why || "this pack has none", () => water(name))); return; }
    const all = isLake ? L.lakeLevels(rec.v!) : high()?.levels ?? [];
    const day = new Map(g.v.waters.find(w => w.name === L.LAKE)?.levels ?? []), shore = L.shoreWells(g.v);
    const lakeAt = (d: number) => day.get(d) ?? day.get(d - 1) ?? day.get(d + 1);
    const mine = new Set(added.map(a => a[0])), known = new Map(g.v.known?.name === name ? g.v.known.levels.map(k => [k.day, k.by]) : []);
    const by = (d: number) => readBy.get(d) ?? (mine.has(d) ? L.ADDED : known.get(d) ?? "");
    const round = () => (over && (tableOn || wellsOn) ? over.rounds[at]! : null);
    // the facts
    const dl = el("dl", "lv");
    const fact = (k: string, v: string, more: string) => { const d = el("div"), dd = el("dd"); dd.append(el("b", "", v), el("small", "", more)); d.append(el("dt", "", k), dd); dl.append(d); };
    const facts = () => {
      dl.replaceChildren();
      const last = all[all.length - 1], r = round();
      if (!last) { fact("Latest", "—", "no level on record"); return; }
      const [lo, hi] = all.reduce(([a, b], l) => [l[1] < a[1] ? l : a, l[1] > b[1] ? l : b], [last, last]);
      if (isLake) {
        const p = rec.v!.provisional_from;
        fact("Latest", `${W.ft(last[1], 2)} ft`, `${W.dayText(last[0])}${p && W.isoDay(last[0]) >= p ? " · provisional" : ""} · ${W.ft(last[1] - rec.v!.zero, 2)} ft on the gauge`);
      } else { const k = lakeAt(last[0]); fact("Latest", `${W.ft(last[1], 2)} ft`, `${W.dayText(last[0])} · ${by(last[0])}${k === undefined ? "" : ` · ${W.ft(last[1] - k)} ft over Clear Lake that day`}`); }
      fact(isLake ? "Since 1913" : `Since ${new Date(all[0]![0] * 86400000).getUTCFullYear()}`, `${W.ft(lo[1])} – ${W.ft(hi[1])}`, `lowest ${W.dayText(lo[0])}, highest ${W.dayText(hi[0])}`);
      const out = isLake ? undefined : g.v!.known?.out;
      if (out !== undefined) fact("Under the discharge pipes", `${W.ft(out - last[1])} ft`, `at its highest since ${new Date(all[0]![0] * 86400000).getUTCFullYear()}, ${W.ft(out - hi[1])} ft under them`);
      if (r) {
        const z = isLake ? r.lake : r.hi;
        fact("On the round", z === null ? "not read" : `${W.ft(z, 2)} ft`, `${W.spanText(r.from, r.to)}${!isLake && r.hi !== null && r.lake !== null ? ` · ${W.ft(r.hi - r.lake)} ft over Clear Lake` : ""}`);
        if (isLake) fact("HI over it", r.hi === null || r.lake === null ? "—" : `${W.ft(r.hi - r.lake)} ft`, r.hi === null ? "HI was not read" : "on the round");
      }
    };
    // through time
    const fig = el("figure", "hydro"), opts = el("p", "opts"), first = over?.rounds[0]?.from ?? W.dayOf(2000), end = all[all.length - 1]?.[0] ?? 0;
    const spans: [string, number, number][] = isLake ? [["A year", end - 366, end], ["With the wells", first, end], ["Since 1913", all[0]![0], end]] : [["A year", end - 366, end], ["Its logger", log.v?.logger[0]?.[0] ?? end - 1100, end], ["Since 2000", all[0]?.[0] ?? 0, end]];
    let on = isLake ? 1 : 2;
    const dots: L.Level[] = (over?.rounds ?? []).flatMap(r => (r.lake === null || r.over === null ? [] : [[Math.round(mid(r)), Math.round((r.lake + r.over) * 100) / 100] as L.Level]));
    const draw = () => {
      const [, a, b] = spans[on]!, r = round();
      const others = isLake ? all : [...day] as L.Level[], top = isLake ? high()?.levels ?? [] : all;
      const lines: L.Line[] = [{ key: "lake", name: L.LAKE, pts: others }, ...(on === 2 && isLake ? [] : [{ key: "hi" as const, name: "HI", pts: top }, { key: "shore" as const, name: "shore wells", pts: dots, dots: true }])];
      const q = L.levelLines(name, lines, a, b, r ? mid(r) : null, isLake ? null : g.v!.known?.out ?? null);
      if (!q) { fig.replaceChildren(el("p", "said", "No level on record.")); return; }
      fig.innerHTML = q.svg;
      const inside = lines.map(l => ({ ...l, pts: l.pts.filter(p => p[0] >= a && p[0] <= b) }));
      const say = (l: L.Line, p: L.Level) => { const k = l.key === "lake" ? undefined : lakeAt(p[0]); return `${W.dayText(p[0])} · ${l.name} ${W.ft(p[1], 2)} ft${k === undefined ? "" : `, ${W.ft(Math.abs(p[1] - k), Math.abs(p[1] - k) < 2 ? 2 : 1)} ft ${p[1] < k ? "under" : "over"} the lake`}`; };
      // (of a record a day long for a century, the pointer goes by the places the chart has)
      const thin = (l: L.Line) => (l.pts.length < 1500 ? l.pts : l.pts.filter((_, i) => i % Math.ceil(l.pts.length / 1500) === 0 || i === l.pts.length - 1));
      follow(fig, inside.flatMap(l => thin(l).map(p => ({ x: q.x(p[0]), y: q.y(p[1]), text: say(l, p) }))), L.CHART.w, L.CHART.h, `ft NAVD88${on === 0 && isLake ? " · daily mean" : ""}`);
    };
    for (const [i, s] of spans.entries()) { const b = button(s[0], "", () => { on = i; for (const [k, q] of [...opts.children].entries()) q.setAttribute("aria-pressed", String(k === i)); draw(); }); b.removeAttribute("title"); b.setAttribute("aria-pressed", String(i === on)); opts.append(b); }
    const key = el("p", "tkey");
    key.innerHTML = `<span><b class="lake"></b>Clear Lake</span><span><b class="hi"></b>HI</span><span><i class="shore"></i>wells by the shore, a round's middle</span>`;
    box.append(dl, opts, fig, key);
    // what the wells beside the lake say of it
    let tell = () => {};
    if (isLake) {
      const s = L.shoreSays(shore), pct = (n: number) => `${Math.round((100 * n) / Math.max(1, s.readings))} %`;
      if (s.readings) {
        box.append(el("h5", "", "The groundwater beside it"));
        const p = el("p", "find", s.over > s.under * 3 ? `It falls towards the lake: ${pct(s.over)} of ${s.readings} readings stood over it.` : `${pct(s.over)} of ${s.readings} readings stood over the lake, ${pct(s.under)} under it.`);
        box.append(p, el("p", "note", `${s.wells} shallow wells within ${L.BESIDE_FT} ft of the shore, each against the lake on the day it was read · ${W.ft(s.usual, 2)} ft over it at the middle · level with it, within ${L.WITHIN_FT} ft, ${pct(s.level)} · under it ${pct(s.under)}`));
        const tab = el("table", "beside");
        tab.innerHTML = `<thead><tr><th>Well</th><th>Off the shore</th><th>Round</th><th>Usual</th><th>Over</th></tr></thead>`;
        const body = tab.createTBody(), sign = (v: number) => (Math.abs(v) < 0.05 ? "0.0" : `${v < 0 ? "−" : "+"}${W.ft(Math.abs(v))}`);
        tell = () => {
          const r = round();
          tab.querySelectorAll("th")[2]!.textContent = r ? "On the round" : "Last read";
          body.replaceChildren(...shore.map(w => {
            const tr = el("tr"), got = r ? w.over.filter(o => o.day >= r.from && o.day <= r.to).pop() : w.over[w.over.length - 1], n = w.over.filter(o => o.by > L.WITHIN_FT).length;
            const td = tr.insertCell();
            td.append(button(w.well.id, `${w.well.id}: its card`, () => cards.visit(w.well.id)));
            if (w.deep) td.append(el("small", "", " deep"));
            for (const v of [`${W.ft(w.off, 0)} ft`, got ? sign(got.by) : "—", sign(w.usual), `${n} of ${w.over.length}`]) tr.insertCell().textContent = v;
            return tr;
          }));
        };
        box.append(tab, el("p", "note", "Feet over the lake. Deep: the screen begins well below the water, and its level is the pressure there."));
      }
      // how often it stands over a level, for what is built or worked on at the shore
      const often = el("details", "gwlist"), ot = el("table"), since = W.dayOf(2007, 10);
      ot.innerHTML = `<thead><tr><th>Over, ft</th><th>Days a year</th><th>Of Oct – Dec</th></tr></thead>`;
      const ob = ot.createTBody();
      for (const e of L.exceeds(all, since, Array.from({ length: 13 }, (_, k) => 1330 - k))) { const tr = ob.insertRow(); for (const v of [W.ft(e.z, 0), W.ft(e.year * 365.25, 0), `${W.ft(e.autumn * 100, 0)} %`]) tr.insertCell().textContent = v; }
      often.append(el("summary", "", "How often it stands over a level"), ot, el("p", "note", "Since October 2007. October to December: the months work can be done at the shore."));
      box.append(often);
      box.append(el("p", "note", `USGS daily mean, zero ${W.ft(rec.v!.zero, 2)} ft NAVD88 ±${rec.v!.zero_within} by ${rec.v!.zero_by}${rec.v!.provisional_from ? ` · provisional from ${W.dayText(Date.parse(rec.v!.provisional_from) / 86400000)}` : ""} · read ${W.dayText(Date.parse(rec.v!.read) / 86400000)}. EPA's copy, which the app had before, stands 0.30 ft higher and ends in 2015.`));
    } else {
      const h = high();
      if (h) box.append(el("p", "note", `${h.note[0]!.toUpperCase()}${h.note.slice(1)}. The levels by hand are on the staff's zero in NAVD88, 1,334.49 ft: EPA's copy of them, which the app had before, is on the old datum, 2.8 to 2.9 ft lower.`));
      if (log.v) box.append(logger(log.v));
      box.append(addPart(name));
    }
    const acts = el("div", "acts");
    acts.append(button("Levels CSV", "Every level on this card", () => cards.save(isLake ? "clear_lake_levels.csv" : "HI_levels.csv", isLake ? L.lakeCsv(rec.v!) : L.highCsv(all, by, log.v))));
    if (isLake && shore.length) acts.append(button("Wells beside it CSV", "Each reading of each well by the shore, against the lake that day", () => cards.save("wells_beside_clear_lake.csv", L.shoreCsv(shore))));
    if (isLake) { const a = el("a", "", "USGS page"); a.href = rec.v!.of; a.target = "_blank"; a.rel = "noopener noreferrer"; acts.append(a); }
    box.append(acts);
    date = () => { facts(); draw(); tell(); };
    date();
  };
  /** What the impoundment's logger reads beside the level, one at a time. */
  const logger = (r: L.HighRecord): HTMLElement => {
    const box = el("section", "logd"), head = el("h5", "", "Read beside it"), opts = el("p", "opts"), fig = el("figure", "hydro");
    let on = 0;
    const draw = () => {
      const k = L.LOGGED[on]!, pts = k.of(r), rain = k.key === "rain", [d0, d1] = [pts[0]?.[0] ?? 0, pts[pts.length - 1]?.[0] ?? 0];
      const q = L.loggedChart(k.name, pts, rain, d0, d1, k.dp);
      if (!q) { fig.replaceChildren(el("p", "said", "Not read.")); return; }
      fig.innerHTML = q.svg;
      const v = pts.map(p => p[1]), years = new Map<number, number>();
      if (rain) for (const p of pts) years.set(L.waterYear(p[0]), (years.get(L.waterYear(p[0])) ?? 0) + p[1]);
      follow(fig, (rain ? pts.filter(p => p[1] > 0) : pts).map(p => ({ x: q.x(p[0]), y: q.y(p[1]), text: `${W.dayText(p[0])} · ${W.ft(p[1], k.dp)} ${k.unit}` })), L.CHART.w, 150,
        rain ? `${[...years].map(([y, v]) => `${W.ft(v)} in, water year ${y}`).join(" · ")} · the weather station, ${W.dayText(d0)} to ${W.dayText(d1)}` : `${W.ft(Math.min(...v), k.dp)} to ${W.ft(Math.max(...v), k.dp)} ${k.unit}, daily mean of the logger, to ${W.dayText(d1)}`);
    };
    for (const [i, k] of L.LOGGED.entries()) { const b = button(k.name, `${k.name}, ${k.unit}`, () => { on = i; for (const [j, q] of [...opts.children].entries()) q.setAttribute("aria-pressed", String(j === i)); draw(); }); b.setAttribute("aria-pressed", String(i === on)); opts.append(b); }
    draw();
    box.append(head, opts, fig);
    return box;
  };
  /** Readings of the impoundment to add: a date and a level a line. */
  const addPart = (name: string): HTMLElement => {
    const d = el("details", "gwadd"), text = el("textarea"), zero = el("input"), said = el("p", "note"), acts = el("p", "btns"), z = el("label", "", "Elevation of the staff's zero, ft NAVD88 ");
    d.open = !added.length;
    text.rows = 4;
    text.placeholder = "2026-03-14, 1336.42\n4/2/2026  1336.10";
    text.setAttribute("aria-label", "Readings: a date and a level on each line");
    text.spellcheck = false;
    zero.type = "text";
    zero.inputMode = "decimal";
    zero.placeholder = "for staff readings only";
    z.append(zero);
    said.setAttribute("aria-live", "polite");
    said.textContent = added.length ? `${added.length} ${L.ADDED}, ${W.dayText(added[0]![0])} to ${W.dayText(added[added.length - 1]![0])}.` : "A date and an elevation a line, as they come from a sheet. Kept on this computer.";
    acts.append(button("Add", "Add these to the impoundment's levels", () => {
      const at_ = zero.value.trim().replace(/,/g, ""), zv = at_ ? Number(at_) : null;
      if (zv !== null && !(zv > 1200 && zv < 1400)) { said.textContent = `${zero.value} is not the elevation of the staff's zero.`; return; }
      const got = L.readLevels(text.value, zv, Math.floor(Date.now() / 86400000) + 1), has = new Map(own);
      const again = got.levels.filter(l => has.has(l[0])), fresh = got.levels.filter(l => !has.has(l[0]));
      const not = [...got.not, ...again.map(l => `${W.dayText(l[0])}: the app has ${W.ft(has.get(l[0])!, 2)} ft for that day`)];
      if (!fresh.length) { said.textContent = not.length ? `None added. ${not.slice(0, 3).join(" · ")}${not.length > 3 ? ` · ${not.length - 3} more` : ""}` : "Nothing to add."; return; }
      const by = new Map([...added, ...fresh]);
      void relevel([...by].sort((a, b) => a[0] - b[0])).then(() => { cards.say(`${fresh.length} ${fresh.length === 1 ? "reading" : "readings"} added${not.length ? `; ${not.length} not: ${not[0]}` : ""}.`, not.length ? 9000 : 4000); return water(name); });
    }));
    if (added.length) acts.append(button("Take them off", `The ${added.length} added on this computer`, () => { const was = added; void relevel([]).then(() => { cards.say(`${was.length} taken off.`); return water(name); }); }));
    d.append(el("summary", "", "Add readings"), text, z, acts, said);
    return d;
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
    return { rounds: over?.rounds.length ?? 0, of: over?.of ?? 0, at, mix, from: r?.from ?? 0, to: r?.to ?? 0, used: r?.used ?? 0, read: r?.read ?? 0, playing, colour: set.colour, arrows: set.arrows, bar: !bar.hidden, ready: !!over && (!tableOn || (here.has(at) && laid === `${at}|${at}`)), why, drawn: (JSON.parse(engine.groundwater()) as { drawn: number }).drawn, piper: drawer.hidden ? 0 : marks.length, added: added.length, ways: (JSON.parse(engine.groundwater()) as { ways: number }).ways };
  };
  return { sync, water, waiting: () => tableOn && !why && !(over && here.has(at)), controls, wellsLine, of, fill, gone, about, piper, closePiper, play, go: i => glide(i), cut, colour, state };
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
