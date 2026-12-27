// The TEM geophysics: a slice through the ground's resistivity, and a
// sounding's own model.
//
// The pack carries the soundings as they were measured (`g/tem`). A map of
// them at one depth is interpolated, and that is a job for the worker: it
// grids the soundings once (kriging, as the contractor's own viewer does),
// keeps the grid, and reads a slice off it for every depth asked — so the
// slider here is answered between two frames. The slice comes back as numbers
// on a grid and is handed to the engine like any layer of values: drawn on
// the ground in its scale's colours, read at the pointer, marked on its scale.
//
// The layer itself (`invest/tem_slice`) is declared by the pack and has
// nothing in it: switching it on is what asks for the slice.

import { passing } from "./died.ts";
import { tried, tryAgain, whyOf } from "./load.ts";
import type { Compute } from "./compute.ts";
import { gridZip, type Lies } from "./gridout.ts";
import { modelVtk, METHOD_NAME } from "./temvtk.ts";
import type { Engine } from "./pkg/sbmm_web.js";
import type { Cal } from "./temcal.ts";

/** The layer a slice is drawn on, and the one a derived map is. */
export const SLICE = "invest/tem_slice";
export const MAP = "invest/tem_map";
/** Two interpretations of the model: the base of waste, and the conductive zones between the impoundment and the lake. */
export const WASTE = "invest/tem_waste";
export const SEEP = "invest/tem_seep";
const WASTE_STORE = "sbv2.temwaste.v1";
const SEEP_STORE = "sbv2.temseep.v1";
const STORE = "sbv2.tem.v1";
const MAP_STORE = "sbv2.temmap.v1";

/** What the worker answers. */
export type Slice = {
  values: unknown;
  /** The slice as resistivity, 32-bit floats, the north row first (base64). */
  cells: string;
  said: string;
  have: number;
  median: number | null;
  rows: [string, string][];
  note: string;
  model: { method: string; nodes: number };
  depths: { top_ft: number[]; bot_ft: number[]; deepest_ft: number };
  elev: [number, number];
  range: [number, number];
  soundings: number;
};
/** The measured models as the pack has them (`g/tem`). */
export type Models = { n: number; nl: number; id: string[]; x: number[]; y: number[]; z: number[]; top_ft: number[]; bot_ft: number[]; r: number[]; unit: string };
/** Where the slice is cut and how the model is gridded: what the controls set. */
export type Setting = { datum: "depth" | "elev"; depth: number; elev: number | null; blend: boolean; method: "krig" | "idw" | "nn" | "mc"; /** The ground cut open to the slice, and the rectangle of it that is (world feet: x0, y0, x1, y1). */ cut: boolean; rect: [number, number, number, number] | null; /** The cut stays under the middle of the view as the view moves. */ follow: boolean };
/** The model as a block, as the worker answers it: slices by depth, a step of the slice's scale a cell. */
export type Block = { values: { rect: [number, number, number, number] }; layers: number; deep_ft: number; steps: string };
/** A map derived from the same grid: an interval of the model as one value a node, or the top of its conductor. */
export type MapSetting = { what: "interval" | "top"; datum: "depth" | "elev"; top: number; bot: number; ztop: number; zbot: number; ishow: "rhoG" | "rhoL" | "rhoT" | "cond" | "aniso"; thr: number; dir: "below" | "above"; from: number; tshow: "depth" | "elev" | "thick" };
/** What the worker answers for one. */
export type Derived = { values: unknown; cells: string; what: string; title: string; said: string; have: number; rows: [string, string][]; note: string };
/** The base of waste: mapped from what, shown as what. */
export type WasteSetting = { map: "auto" | "borings" | "tem"; show: "thick" | "se" };
/** The conductive zones: the band (feet under the impoundment's water, top to bottom) and the resistivity under which ground is conductive (0: the band's most conductive tenth). */
export type SeepSetting = { band: string; thr: number };
/** What the worker answers for either. */
export type Read = { values: unknown; cells: string; have: number; rows: [string, string][]; said: string; finding: string; note: string; /** The conductive zones' least-resistive way from the impoundment to the lake. */ route?: { pts: [number, number][]; bottleneck: number; at: [number, number]; length_ft: number } | null; /** The base of waste's proposed borings: where the map is least sure. */ targets?: { x: number; y: number; depth_ft: number; se_ft: number }[] };

/** What an interpretation found, to be seen where it is: the way and its worst point; the borings proposed. */
export function notesOf(r: Read): { lines: { pts: [number, number][]; name: string }[]; marks: { x: number; y: number; name: string }[] } {
  const lines = r.route ? [{ pts: r.route.pts, name: `least-resistive way · ${Math.round(r.route.length_ft).toLocaleString("en-US")} ft` }] : [];
  const marks = (r.route ? [{ x: r.route.at[0], y: r.route.at[1], name: `its worst point · ${ohm(r.route.bottleneck)} Ω·m` }] : []).concat((r.targets ?? []).map((t, i) => ({ x: t.x, y: t.y, name: `proposed ${i + 1} · ±${t.se_ft.toFixed(1)} ft` })));
  return { lines, marks };
}
type Part<S> = { controls(): HTMLElement; setting(): S; set(change: Partial<S>): Promise<void>; shown(): Read | null; why(): string };
/** js/teminterp.js `BANDS`. */
export const BANDS: [string, number, number][] = [["0-50", 0, 50], ["0-100", 0, 100], ["50-150", 50, 150], ["100-200", 100, 200]];

/** The job the base of waste asks, on the grid the slice's setting names. */
export function wasteJobOf(w: WasteSetting, s: Setting): Record<string, unknown> {
  return { kind: "temwaste", method: s.method, map: w.map, show: w.show };
}
/** And the conductive zones'. */
export function seepJobOf(z: SeepSetting, s: Setting): Record<string, unknown> {
  const b = BANDS.find(b => b[0] === z.band) ?? BANDS[1]!;
  return { kind: "temseep", method: s.method, top: b[1], bot: b[2], thr: z.thr > 0 ? z.thr : 0 };
}
export function wasteSettingFrom(text: string | null): WasteSetting {
  let was: Partial<WasteSetting> = {};
  try { was = (JSON.parse(text ?? "{}") ?? {}) as Partial<WasteSetting>; } catch { /* the default */ }
  return { map: was.map === "borings" || was.map === "tem" ? was.map : "auto", show: was.show === "se" ? "se" : "thick" };
}
export function seepSettingFrom(text: string | null): SeepSetting {
  let was: Partial<SeepSetting> = {};
  try { was = (JSON.parse(text ?? "{}") ?? {}) as Partial<SeepSetting>; } catch { /* the default */ }
  return { band: BANDS.some(b => b[0] === was.band) ? was.band! : "0-100", thr: typeof was.thr === "number" && Number.isFinite(was.thr) && was.thr > 0 ? was.thr : 0 };
}

export type Tem = {
  /** A layer was switched on or off, or the panel was drawn again: which of the TEM's layers are on. */
  sync(on: boolean, mapOn: boolean, wasteOn?: boolean, seepOn?: boolean): void;
  /** The map a layer shows, as a grid for a GIS (an ASCII grid, its projection and what it is, one zip); none while it shows nothing. */
  grid(layer: string): { name: string; bytes: Uint8Array } | null;
  /** Does a TEM layer that is on say anything at this point of the ground? */
  reads(x: number, y: number): boolean;
  /** What the model says down a point, at the slice's setting (or at `at`: a pin's own depth): the answer, or in words why there is none. (Rejects where something did not come: that can be asked again.) */
  probe(x: number, y: number, at?: { depth: number } | { elev: number }): Promise<Probe | string>;
  /** The model against the 2025 borings, gridded as the slice is: the answer, or in words why there is none. */
  calibrate(): Promise<Cal | string>;
  /** Called with the calibration when it is asked for from the slice's controls. */
  onCal: (c: Cal | string | HTMLElement) => void;
  /** The two interpretations. */
  waste: Part<WasteSetting>;
  seep: Part<SeepSetting>;
  /** The slice's controls: one element, kept, so a slider being dragged stays itself. */
  controls(): HTMLElement;
  setting(): Setting;
  /** Cut somewhere else, or grid another way. Answers once the view shows it. */
  set(change: Partial<Setting>): Promise<void>;
  /** Cut the ground open to the slice, under the middle of the view, once there is one. */
  open(): Promise<void>;
  /** The slice on the view, as the worker answered it. */
  shown(): Slice | null;
  /** Why there is no slice, when one was asked for and refused. */
  why(): string;
  /** The slice's depth below ground under ground at an elevation: for a mark on a sounding's profile. */
  depthUnder(ground: number): number | null;
  /** The derived map: its controls, its setting, and the map on the view. */
  map: { controls(): HTMLElement; setting(): MapSetting; set(change: Partial<MapSetting>): Promise<void>; shown(): Derived | null; why(): string };
};

const METHODS: [Setting["method"], string][] = [["krig", "Kriging"], ["idw", "Inverse distance"], ["nn", "Nearest sounding"], ["mc", "Minimum curvature"]];
const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

const rectOk = (r: unknown): r is [number, number, number, number] => Array.isArray(r) && r.length === 4 && r.every(v => typeof v === "number" && Number.isFinite(v)) && r[2] > r[0] && r[3] > r[1];

/**
 * Where the ground is cut open when it is first asked for: a square about the
 * middle of the view, as wide as `side` feet, kept inside the rectangle the
 * model covers (and no wider than it); the model's own middle when the view
 * is looking somewhere else.
 */
export function cutAt(model: [number, number, number, number], x: number, y: number, side: number): [number, number, number, number] {
  const [x0, y0, x1, y1] = model;
  const inside = x > x0 && x < x1 && y > y0 && y < y1;
  const [cx, cy] = inside ? [x, y] : [(x0 + x1) / 2, (y0 + y1) / 2];
  const [w, h] = [Math.min(side, x1 - x0), Math.min(side, y1 - y0)];
  const [ax, ay] = [Math.min(Math.max(cx - w / 2, x0), x1 - w), Math.min(Math.max(cy - h / 2, y0), y1 - h)];
  return [ax, ay, ax + w, ay + h].map(v => Math.round(v)) as [number, number, number, number];
}

/** The job a setting asks of the worker. */
export function jobOf(s: Setting): Record<string, unknown> {
  return { kind: "tem", method: s.method, blend: s.blend, at: s.datum === "elev" && s.elev !== null ? { elev: s.elev } : { depth: s.depth } };
}

/** A setting as it was kept, or the current app's own (`DEF`: 30 ft below ground, blended, kriged). */
export function settingFrom(text: string | null): Setting {
  const d: Setting = { datum: "depth", depth: 30, elev: null, blend: true, method: "krig", cut: false, rect: null, follow: true };
  let was: Partial<Setting> = {};
  try { was = (JSON.parse(text ?? "{}") ?? {}) as Partial<Setting>; } catch { return d; }
  return {
    datum: was.datum === "elev" && typeof was.elev === "number" && Number.isFinite(was.elev) ? "elev" : "depth",
    depth: typeof was.depth === "number" && was.depth >= 0 && was.depth <= 2000 ? was.depth : d.depth,
    elev: typeof was.elev === "number" && Number.isFinite(was.elev) ? was.elev : null,
    blend: typeof was.blend === "boolean" ? was.blend : d.blend,
    method: METHODS.some(m => m[0] === was.method) ? was.method! : d.method,
    cut: was.cut === true && rectOk(was.rect),
    rect: rectOk(was.rect) ? [was.rect[0], was.rect[1], was.rect[2], was.rect[3]] : null,
    follow: was.follow !== false,
  };
}

/** The job a derived map asks: the map's own settings, on the grid the slice's setting names. */
export function mapJobOf(m: MapSetting, s: Setting): Record<string, unknown> {
  const grid = { kind: "temmap", method: s.method, blend: s.blend };
  if (m.what === "top") return { ...grid, what: "top", thr: m.thr, dir: m.dir, from: m.from, show: m.tshow };
  return { ...grid, what: "interval", datum: m.datum, a: m.datum === "elev" ? m.ztop : m.top, b: m.datum === "elev" ? m.zbot : m.bot, show: m.ishow };
}

/** A map's setting as it was kept, or the current app's own (`DEF`: the top 30 ft as its geometric mean; the top of what is below 10 Ω·m). */
export function mapSettingFrom(text: string | null): MapSetting {
  const d: MapSetting = { what: "interval", datum: "depth", top: 0, bot: 30, ztop: 1330, zbot: 1300, ishow: "rhoG", thr: 10, dir: "below", from: 0, tshow: "depth" };
  let was: Partial<MapSetting> = {};
  try { was = (JSON.parse(text ?? "{}") ?? {}) as Partial<MapSetting>; } catch { return d; }
  const num = (v: unknown, ok: (n: number) => boolean, or: number) => (typeof v === "number" && Number.isFinite(v) && ok(v) ? v : or);
  const one = <T extends string>(v: unknown, of: readonly T[], or: T): T => (of.includes(v as T) ? (v as T) : or);
  const out: MapSetting = {
    what: one(was.what, ["interval", "top"] as const, d.what),
    datum: one(was.datum, ["depth", "elev"] as const, d.datum),
    top: num(was.top, n => n >= 0, d.top), bot: num(was.bot, n => n > 0, d.bot),
    ztop: num(was.ztop, () => true, d.ztop), zbot: num(was.zbot, () => true, d.zbot),
    ishow: one(was.ishow, ["rhoG", "rhoL", "rhoT", "cond", "aniso"] as const, d.ishow),
    thr: num(was.thr, n => n > 0, d.thr), dir: one(was.dir, ["below", "above"] as const, d.dir), from: num(was.from, n => n >= 0, d.from),
    tshow: one(was.tshow, ["depth", "elev", "thick"] as const, d.tshow),
  };
  // an interval runs down: one kept upside down is the default's
  if (!(out.bot > out.top)) { out.top = d.top; out.bot = d.bot; }
  if (!(out.ztop > out.zbot)) { out.ztop = d.ztop; out.zbot = d.zbot; }
  return out;
}

/** A resistivity as it is said: three figures. */
const ohm = (v: number): string => (v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2));
const esc = (s: string): string => s.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

/**
 * A sounding's own model as a chart: resistivity (along, on a logarithm) by
 * depth (down), a step a layer — what was measured there, nothing
 * interpolated. `mark` is a depth to rule across it (the slice's).
 */
export function soundingChart(m: Models, k: number, w: number, h: number, mark: number | null): string {
  const r = m.r.slice(k * m.nl, (k + 1) * m.nl);
  if (r.length !== m.nl || !m.nl) return "";
  return stepChart([{ r, ink: "#7FD8C9", wide: 1.6, title: `${m.id[k] ?? ""}: ${ohm(Math.min(...r))} to ${ohm(Math.max(...r))} Ω·m` }], m.top_ft, m.bot_ft, w, h, mark, `The model measured at ${m.id[k] ?? ""}: resistivity by depth`);
}

/** What the model says down one point, as the worker answers it. */
export type Probe = { x: number; y: number; ground_ft: number; depth_ft: number; value: number | null; layer: number; profile: { top_ft: number[]; bot_ft: number[]; model: number[]; sounding: number[] }; near: { id: string; feature: number; dist_ft: number; value: number | null }; boring: { id: string; dist_ft: number; contact_ft: number } | null; rows: [string, string][]; note: string };

/**
 * The model down a point, as a chart: what was interpolated there (bright)
 * over what the nearest sounding measured (dim), the slice's depth ruled
 * across both.
 */
export function probeChart(p: Probe, w: number, h: number): string {
  const f = p.profile;
  return stepChart([{ r: f.sounding, ink: "#8FA1AD", wide: 1.1, title: `${p.near.id}, ${Math.round(p.near.dist_ft)} ft away: what was measured` }, { r: f.model, ink: "#7FD8C9", wide: 1.7, title: "the model here: interpolated" }], f.top_ft, f.bot_ft, w, h, p.depth_ft, "The model down this point, over what the nearest sounding measured");
}

/** Resistivity (along, on a logarithm) by depth (down), a step a layer, for one line or several. */
function stepChart(lines: { r: number[]; ink: string; wide: number; title: string }[], top: number[], bot: number[], w: number, h: number, mark: number | null, label: string): string {
  const nl = top.length;
  const all = lines.flatMap(l => l.r).filter(v => v > 0 && Number.isFinite(v));
  if (!nl || !all.length || lines.some(l => l.r.length !== nl)) return "";
  const [L, R, T, B] = [34, 10, 16, 8];
  const deep = bot[nl - 1]!;
  // whole powers of ten round what is read
  const lo = Math.floor(Math.log10(Math.min(...all)) - 1e-9), hi = Math.max(lo + 1, Math.ceil(Math.log10(Math.max(...all)) + 1e-9));
  const x = (v: number) => L + ((w - L - R) * (Math.log10(v) - lo)) / (hi - lo);
  const y = (d: number) => T + ((h - T - B) * d) / deep;
  let s = `<svg viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" role="img" aria-label="${esc(label)}">`;
  for (let d = lo; d <= hi; d++) {
    const v = 10 ** d;
    s += `<line x1="${x(v).toFixed(1)}" x2="${x(v).toFixed(1)}" y1="${T}" y2="${h - B}" stroke="rgba(255,255,255,0.12)"/><text x="${x(v).toFixed(1)}" y="${T - 5}" text-anchor="middle">${v >= 1 ? v.toFixed(0) : v}</text>`;
  }
  const every = deep > 250 ? 100 : deep > 100 ? 50 : 20;
  for (let d = 0; d <= deep + 1e-9; d += every) s += `<line x1="${L - 3}" x2="${L}" y1="${y(d).toFixed(1)}" y2="${y(d).toFixed(1)}" stroke="rgba(255,255,255,0.35)"/><text x="${L - 6}" y="${(y(d) + 3.5).toFixed(1)}" text-anchor="end">${d}</text>`;
  s += `<text x="${w - R}" y="${T - 5}" text-anchor="end" class="u">Ω·m</text><text x="${L - 6}" y="${h - 1}" text-anchor="end" class="u">ft</text>`;
  // each line: down each layer at its resistivity, across at each boundary
  for (const l of lines) {
    let d = "";
    for (let k = 0; k < nl; k++) d += `${k ? "L" : "M"}${x(l.r[k]!).toFixed(1)} ${y(top[k]!).toFixed(1)}L${x(l.r[k]!).toFixed(1)} ${y(bot[k]!).toFixed(1)}`;
    s += `<path d="${d}" fill="none" stroke="${l.ink}" stroke-width="${l.wide}" stroke-linejoin="round"><title>${esc(l.title)}</title></path>`;
  }
  if (mark !== null && mark >= 0 && mark <= deep) s += `<line class="at" x1="${L}" x2="${w - R}" y1="${y(mark).toFixed(1)}" y2="${y(mark).toFixed(1)}" stroke="#F2F5F7" stroke-dasharray="4 3"/>`;
  return s + "</svg>";
}

/**
 * A sounding's model at a depth: its layer's value (the layer whose bottom
 * is below the depth), or — blended, as a slice is — part of each of the two
 * layers whose middles the depth lies between, in the logarithm.
 */
export function soundingAt(m: Models, k: number, depth: number, blend = false): number | null {
  const nl = m.nl;
  if (depth < 0 || depth > m.bot_ft[nl - 1]!) return null;
  const at = (l: number) => m.r[k * nl + l] ?? NaN;
  const mid = (l: number) => (m.top_ft[l]! + m.bot_ft[l]!) / 2;
  let v: number;
  if (!blend) {
    let l = 0;
    while (l < nl - 1 && depth >= m.bot_ft[l]!) l++;
    v = at(l);
  } else if (depth <= mid(0)) v = at(0);
  else if (depth >= mid(nl - 1)) v = at(nl - 1);
  else {
    let l = 0;
    while (l < nl - 2 && depth >= mid(l + 1)) l++;
    const f = (depth - mid(l)) / (mid(l + 1) - mid(l));
    v = 10 ** (Math.log10(at(l)) * (1 - f) + Math.log10(at(l + 1)) * f);
  }
  return Number.isFinite(v) ? v : null;
}

/**
 * A layer that is worked out: a setting, the job it asks, and the answer on
 * the view. One job at a time; a setting changed while one runs is asked
 * next, and only the latest. The answer's grid goes to the engine.
 */
function worked<S extends object, A extends { values: unknown; cells: string }>(o: { engine: Engine; compute: Compute; kick: () => void; redraw: () => void; layer: string; store: string; first: S; key: (s: S) => string; job: (s: S) => Record<string, unknown>; paint: () => void; /** The answer on the view has changed: this one, or none (refused, or the layer off). */ shows?: (a: A | null) => void }) {
  const w = {
    set: o.first,
    shown: null as A | null,
    /** The setting the view shows (or was refused for), whether a job is running, whether the layer is on, and why the last was refused. */
    has: "",
    busy: false,
    on: false,
    why: "",
    /** The last was not refused for what it asked, but for something that did not come: it can be asked again as it is. */
    passed: false,
    waiting: [] as (() => void)[],
    /** The answer on the view, if it is the setting's. */
    current: (): A | null => (w.has === o.key(w.set) && !w.why ? w.shown : null),
    async work(): Promise<void> {
      if (w.busy || !w.on) return;
      const want = o.key(w.set);
      if (want === w.has) { for (const f of w.waiting.splice(0)) f(); return; }
      w.busy = true;
      o.paint();
      let r: A | null = null;
      let why = "";
      w.passed = false;
      try { r = await o.compute.run<A>(o.job(w.set)); } catch (e) { why = whyOf(e); w.passed = passing(e); }
      w.busy = false;
      w.has = want;
      w.why = r ? "" : why || "no answer";
      if (r) {
        const first = !w.shown;
        const bytes = Uint8Array.from(atob(r.cells), c => c.charCodeAt(0));
        o.engine.put_grid_exact(o.layer, JSON.stringify(r.values), new Float32Array(bytes.buffer));
        w.shown = r;
        o.kick();
        // the layer has a scale from now on, or another one: the panel draws it
        if (first || JSON.stringify(r.values) !== w.scale) o.redraw();
        w.scale = JSON.stringify(r.values);
      } else o.redraw();   // (nor is the layer's row waiting for it any longer)
      o.shows?.(w.on ? r : null);
      o.paint();
      if (o.key(w.set) !== w.has) void w.work();
      else for (const f of w.waiting.splice(0)) f();
    },
    scale: "",
    /** Ask for the same again. */
    again(): Promise<void> {
      w.has = w.why = "";
      return new Promise<void>(done => { if (!w.on) { done(); return; } w.waiting.push(done); void w.work(); });
    },
    /** Why there is nothing to show, where it would have been said what there is. */
    refused(what: string): HTMLElement | string { return w.passed ? tryAgain(what, w.why, () => w.again()) : `${what}: ${w.why}.`; },
    change(c: Partial<S>): Promise<void> {
      w.set = { ...w.set, ...c };
      try { localStorage.setItem(o.store, JSON.stringify(w.set)); } catch { /* a full or private store: the layer still works */ }
      o.paint();
      return new Promise<void>(done => {
        if (!w.on) { done(); return; }
        w.waiting.push(done);
        void w.work();
      });
    },
    sync(on: boolean): void {
      const was = w.on;
      w.on = on;
      if (was !== on) o.shows?.(on ? w.current() : null);
      // a layer switched on again after its answer did not come is asked for again
      if (on && !was && w.passed) w.has = w.why = "";
      if (on) void w.work();
    },
  };
  return w;
}

const kept = (key: string): string | null => { try { return localStorage.getItem(key); } catch { return null; } };

/** An answer's grid as a zip for a GIS. */
function gridOf(name: string, a: { values: unknown; cells: string }, about: string[]): { name: string; bytes: Uint8Array } | null {
  const bytes = Uint8Array.from(atob(a.cells), c => c.charCodeAt(0));
  const v = a.values as Lies & { unit?: string };
  const z = gridZip(name, v, new Float32Array(bytes.buffer), [...about, `Values: ${v.unit || "a ratio"}.`, "TEM2Go soundings (May 2026), LCI resistivity models, as interpolated. Interpreted, planning-level."]);
  return z ? { name: `${name}.zip`, bytes: z } : null;
}
/** A button that hands over a file made when it is pressed. */
function saver(label: string, title: string, make: () => { name: string; bytes: Uint8Array } | null): HTMLButtonElement {
  const b = el("button", "here", label);
  b.title = title;
  b.onclick = () => {
    const f = make();
    if (!f) return;
    const a = el("a");
    a.href = URL.createObjectURL(new Blob([f.bytes as BlobPart], { type: "application/zip" }));
    a.download = f.name;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  };
  return b;
}
const slug = (s: string): string => s.toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_|_$/g, "");

export function attachTem(canvas: HTMLCanvasElement, engine: Engine, compute: Compute, kick: () => void, redraw: () => void): Tem {
  // ---- the slice
  const box = el("div", "worked");
  box.dataset.layer = SLICE;
  const seg = el("div", "seg");
  const byDepth = el("button", "", "Depth");
  const byElev = el("button", "", "Elevation");
  byDepth.title = "A slice so many feet below the ground, everywhere";
  byElev.title = "A level slice, at one elevation";
  seg.append(byDepth, byElev);
  const range = el("input");
  range.type = "range";
  range.step = "1";
  const said = el("output");
  const blend = el("input");
  blend.type = "checkbox";
  const blendRow = el("label", "opt");
  blendRow.append(blend, "Blend between layers");
  blendRow.title = "Between two layers' middles, read part of each; off, a depth reads its own layer alone";
  const method = el("select");
  method.setAttribute("aria-label", "How the soundings are gridded");
  for (const [v, name] of METHODS) { const o = el("option", "", name); o.value = v; method.append(o); }
  const opts = el("div", "opts");
  opts.append(blendRow, method);
  const note = el("p", "note");
  // the ground cut open to the slice: a rectangle of it lowered, wearing the model
  const cut = el("input");
  cut.type = "checkbox";
  const cutRow = el("label", "opt");
  cutRow.append(cut, "Cut the ground open");
  cutRow.title = "Lower a rectangle of the ground to the slice: its floor is the slice at its own depth, its sides the model down through the ground. Seen once the view is tilted.";
  const here = el("button", "here", "Here");
  here.title = "Move the cut to the middle of the view";
  const follow = el("input");
  follow.type = "checkbox";
  const followRow = el("label", "opt");
  followRow.append(follow, "under the view");
  followRow.title = "The cut stays under the middle of the view: move the view, and the ground opens where it looks";
  const cuts = el("div", "opts");
  cuts.append(cutRow, followRow, here);
  const sliceGrid = () => { const a = S.current(); return a ? gridOf(S.set.datum === "elev" && S.set.elev !== null ? `tem_slice_elev_${Math.round(S.set.elev)}ft` : `tem_slice_${String(S.set.depth).replace(".", "p")}ft`, a, [`Resistivity: ${a.said}.`, a.rows[2]?.[1] ?? ""]) : null; };
  const out = saver("Grid", "This slice as a grid for a GIS: an ESRI ASCII grid, its projection and what it is, in one zip", sliceGrid);
  out.classList.add("out");
  // the whole model, layer under layer, as a file a 3D viewer opens
  const vtk = el("button", "here out", "VTK");
  vtk.title = "The whole gridded model as a VTK file (a structured grid, a point a node and layer, State Plane feet): what a 3D viewer such as ParaView opens";
  let vtkNo: HTMLElement | null = null;
  vtk.onclick = async () => {
    vtk.disabled = true;
    vtkNo?.remove();
    try {
      type Packed = { nx: number; ny: number; x0: number; y0: number; dx: number; nl: number; top_ft: number[]; bot_ft: number[]; method: string; surf: string; mask: string; log: string };
      const g = await compute.run<Packed>({ kind: "temgrid", method: S.set.method });
      const bytes = (b64: string) => Uint8Array.from(atob(b64), c => c.charCodeAt(0));
      const f32 = (b64: string) => new Float32Array(bytes(b64).buffer);
      const text = modelVtk({ nx: g.nx, ny: g.ny, x0: g.x0, y0: g.y0, dx: g.dx, nl: g.nl, top_ft: g.top_ft, bot_ft: g.bot_ft, surf: f32(g.surf), mask: bytes(g.mask), log: f32(g.log) }, METHOD_NAME[g.method] ?? g.method);
      const a = el("a");
      a.href = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
      a.download = `tem_model_${g.method}.vtk`;
      a.dataset["bytes"] = String(text.length);
      vtk.dataset["last"] = `${g.nx}x${g.ny}x${g.nl}:${text.length}`;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 2000);
    } catch (e) {
      vtkNo = tryAgain("No VTK file", whyOf(e), () => { vtk.click(); });
      box.append(vtkNo);
    }
    vtk.disabled = false;
  };
  // the model against what was drilled: the 2025 borings inside the survey
  const cal = el("button", "here out", "Against the borings");
  cal.title = "The model read down each 2025 boring inside the survey, through the classes its logged contacts set: the resistivity of waste, native and bedrock, and the one that best tells waste from native";
  cal.onclick = async () => {
    cal.disabled = true;
    const c = await tried(api.calibrate());
    cal.disabled = false;
    api.onCal(c.v ?? tryAgain("No calibration", c.why, () => { cal.click(); }));
  };
  box.append(seg, range, said, opts, cuts, out, vtk, cal, note);

  /** The controls say what is set; the slider's ends come from the model once one has been answered. */
  const paint = () => {
    const { set, shown, busy } = S;
    const elev = set.datum === "elev";
    byDepth.setAttribute("aria-pressed", String(!elev));
    byElev.setAttribute("aria-pressed", String(elev));
    byElev.disabled = !shown;
    range.disabled = !shown;
    if (shown) {
      const [lo, hi] = elev ? shown.elev : [0, Math.ceil(shown.depths.deepest_ft)];
      range.min = String(lo);
      range.max = String(hi);
      range.value = String(elev ? set.elev ?? hi : set.depth);
      range.setAttribute("aria-label", elev ? "Elevation of the slice, ft" : "Depth of the slice below ground, ft");
    }
    blend.checked = set.blend;
    method.value = set.method;
    cut.checked = set.cut;
    cut.disabled = !shown;
    follow.checked = set.follow;
    followRow.hidden = !set.cut;
    here.hidden = !set.cut || set.follow;
    out.hidden = !S.current();
    box.classList.toggle("busy", busy);
    const now = S.current();
    if (now) {
      said.textContent = now.said;
      note.textContent = `${now.rows[1]?.[1] ?? ""} · ${now.rows[2]?.[1] ?? ""} · ${now.note}`;
    } else if (S.why && !busy) said.replaceChildren(S.refused("No slice"));
    else if (!shown) {
      said.textContent = busy ? "Gridding the soundings…" : "";
      note.textContent = "";
    }
  };
  const S = worked<Setting, Slice>({ engine, compute, kick, redraw, layer: SLICE, store: STORE, first: settingFrom(kept(STORE)), key: s => JSON.stringify(jobOf(s)), job: jobOf, paint: () => paint() });

  /** The block of the model the engine holds, by how it was gridded; and the one on its way. */
  let block = "";
  let fetching = "";
  const needBlock = async () => {
    const key = `${S.set.method}|${S.set.blend}`;
    if (block === key || fetching) return;
    fetching = key;
    try {
      const b = await compute.run<Block>({ kind: "temvolume", method: S.set.method, blend: S.set.blend });
      engine.put_volume(JSON.stringify(b.values), b.layers, b.deep_ft, Uint8Array.from(atob(b.steps), c => c.charCodeAt(0)));
      block = key;
      kick();
    } catch { /* the cut still shows soil: the slice's own refusal says why there is no model */ }
    fetching = "";
    if (S.on && S.set.cut && `${S.set.method}|${S.set.blend}` !== block) void needBlock();
  };
  /** The cut as the setting has it: a number or two in the engine's frame, changed at once — nothing is worked out to move it or deepen it. */
  const applyCut = () => {
    const s = S.set;
    const level = s.datum === "elev" && s.elev !== null;
    if (S.on && s.cut && s.rect && (level || s.depth >= 0.5)) {
      engine.set_cut(s.rect[0], s.rect[1], s.rect[2], s.rect[3], level, level ? s.elev! : s.depth);
      void needBlock();
    } else engine.clear_cut();
    kick();
    if (s.cut && s.follow && S.on && !following) following = requestAnimationFrame(track);
  };
  /** Put the cut about the middle of the view: a square two fifths of the view high, 120 to 900 ft. */
  const place = (): [number, number, number, number] | null => {
    const model = S.shown?.values as { rect?: [number, number, number, number] } | undefined;
    if (!model?.rect) return null;
    const [x = 0, y = 0, , , , , ftPx = 1] = engine.camera();
    return cutAt(model.rect, x, y, Math.min(900, Math.max(120, ftPx * canvas.clientHeight * 0.4)));
  };
  // THE CUT UNDER THE VIEW. While it follows, each frame asks where the view looks and, if that has moved,
  // tells the engine the rectangle there: the ground opens under the middle of the view as it is moved, its
  // sides a section through the model wherever they now stand. Nothing is asked of the worker for it.
  let following = 0;
  let seen = "";
  const track = () => {
    following = 0;
    const s = S.set;
    if (!S.on || !s.cut || !s.follow) return;
    following = requestAnimationFrame(track);
    const model = (S.shown?.values as { rect?: [number, number, number, number] } | undefined)?.rect;
    const [x = 0, y = 0, , , , , ftPx = 1] = engine.camera();
    const at = `${Math.round(x)},${Math.round(y)},${ftPx.toPrecision(3)}`;
    // a view looking somewhere the model is not leaves the cut where it was
    if (!model || at === seen || !(x > model[0] && x < model[2] && y > model[1] && y < model[3])) return;
    seen = at;
    const rect = place();
    if (rect && rect.join() !== s.rect?.join()) { S.set = { ...s, rect }; applyCut(); }
  };
  /** The grid a derived map reads is the slice's: a change of it is a change of the map. */
  const change = (c: Partial<Setting>): Promise<void> => {
    const done = S.change(c);
    applyCut();
    if ("method" in c || "blend" in c) { paintMap(); void M.work(); void W.R.work(); void Z.R.work(); }
    return done;
  };
  /** The ground cut open under the view as soon as there is a slice to cut it to. */
  const openCut = async (): Promise<void> => {
    for (let k = 0; k < 240 && !place(); k++) await new Promise(r => setTimeout(r, 125));
    const rect = place();
    if (rect && S.on) await change({ cut: true, rect, follow: true });
  };
  cut.onchange = () => {
    if (!cut.checked) { void change({ cut: false }); return; }
    const rect = S.set.rect ?? place();
    if (!rect) { cut.checked = false; return; }
    void change({ cut: true, rect });
    // a cut is seen from the side: a view straight down is tilted
    const [, , , , tilt = 90] = engine.camera();
    if (tilt > 80) { engine.fly(NaN, NaN, NaN, 48, NaN, 0.8); kick(); }
  };
  here.onclick = () => { const rect = place(); if (rect) void change({ rect }); };
  follow.onchange = () => { seen = ""; void change({ follow: follow.checked }); };
  byDepth.onclick = () => void change({ datum: "depth" });
  byElev.onclick = () => {
    const shown = S.shown;
    if (!shown) return;
    // a level slice opens under the top of the ground, about as far down as the depth slice was
    const [lo, hi] = shown.elev;
    void change({ datum: "elev", elev: S.set.elev ?? Math.round(Math.min(hi, Math.max(lo, hi - shown.depths.deepest_ft / 4 - S.set.depth))) });
  };
  range.oninput = () => void change(S.set.datum === "elev" ? { elev: Number(range.value) } : { depth: Number(range.value) });
  blend.onchange = () => void change({ blend: blend.checked });
  method.onchange = () => void change({ method: method.value as Setting["method"] });

  // ---- the derived map
  const mbox = el("div", "worked");
  mbox.dataset.layer = MAP;
  const mseg = el("div", "seg");
  const asInterval = el("button", "", "An interval");
  const asTop = el("button", "", "Top of the conductor");
  asInterval.title = "The layers between two depths, or two elevations, as one value at each node";
  asTop.title = "How far down the model first crosses a resistivity";
  mseg.append(asInterval, asTop);
  const num = (label: string, step: string) => { const i = el("input"); i.type = "number"; i.step = step; i.setAttribute("aria-label", label); return i; };
  const pick = <T extends string>(label: string, of: [T, string][]) => { const s = el("select"); s.setAttribute("aria-label", label); for (const [v, name] of of) { const o = el("option", "", name); o.value = v; s.append(o); } return s; };
  // an interval: from, to, measured how, shown as what
  const iFrom = num("From, ft", "1"), iTo = num("To, ft", "1");
  const iDatum = pick<MapSetting["datum"]>("Measured", [["depth", "ft below ground"], ["elev", "ft elevation"]]);
  const iShow = pick<MapSetting["ishow"]>("Shown as", [["rhoG", "Geometric mean"], ["rhoL", "Along the layers"], ["rhoT", "Across the layers"], ["cond", "Conductance"], ["aniso", "Anisotropy"]]);
  const iRow = el("div", "ask");
  iRow.append(iFrom, "to", iTo, iDatum);
  // a top: which side of what resistivity, shown as what
  const tDir = pick<MapSetting["dir"]>("Which side", [["below", "below"], ["above", "above"]]);
  const tThr = num("Resistivity, Ω·m", "any");
  const tShow = pick<MapSetting["tshow"]>("Shown as", [["depth", "Depth"], ["elev", "Elevation"], ["thick", "Thickness"]]);
  const tRow = el("div", "ask");
  tRow.append("first", tDir, tThr, "Ω·m");
  const showRow = el("div", "ask");
  showRow.append("shown as", iShow, tShow);
  const msaid = el("output");
  const mnote = el("p", "note");
  const mapGrid = () => { const a = M.current(); return a ? gridOf(`tem_${slug(a.title)}`, a, [`${a.title}.`, a.said]) : null; };
  const mout = saver("Grid", "This map as a grid for a GIS: an ESRI ASCII grid, its projection and what it is, in one zip", mapGrid);
  mout.classList.add("out");
  mbox.append(mseg, iRow, tRow, showRow, msaid, mout, mnote);
  const paintMap = () => {
    const { set, busy } = M;
    const top = set.what === "top";
    asInterval.setAttribute("aria-pressed", String(!top));
    asTop.setAttribute("aria-pressed", String(top));
    iRow.hidden = top;
    tRow.hidden = !top;
    iShow.hidden = top;
    tShow.hidden = !top;
    const elev = set.datum === "elev";
    // a field being typed in is left alone
    const put = (i: HTMLInputElement, v: number) => { if (document.activeElement !== i) i.value = String(v); };
    put(iFrom, elev ? set.ztop : set.top);
    put(iTo, elev ? set.zbot : set.bot);
    put(tThr, set.thr);
    iDatum.value = set.datum;
    iShow.value = set.ishow;
    tDir.value = set.dir;
    tShow.value = set.tshow;
    mbox.classList.toggle("busy", busy);
    const now = M.current();
    mout.hidden = !now;
    if (now) { msaid.textContent = now.said; mnote.textContent = now.note; }
    else if (M.why && !busy) { msaid.replaceChildren(M.refused("No map")); mnote.textContent = ""; }
    else if (!M.shown) { msaid.textContent = busy ? "Working it out…" : ""; mnote.textContent = ""; }
  };
  const M = worked<MapSetting, Derived>({ engine, compute, kick, redraw, layer: MAP, store: MAP_STORE, first: mapSettingFrom(kept(MAP_STORE)), key: m => JSON.stringify(mapJobOf(m, S.set)), job: m => mapJobOf(m, S.set), paint: () => paintMap() });
  asInterval.onclick = () => void M.change({ what: "interval" });
  asTop.onclick = () => void M.change({ what: "top" });
  // an end typed in is taken when it is a number that leaves the interval running down
  const ends = () => {
    const [a, b] = [Number(iFrom.value), Number(iTo.value)];
    if (iFrom.value === "" || iTo.value === "" || !Number.isFinite(a) || !Number.isFinite(b)) return;
    if (M.set.datum === "elev") { if (a > b) void M.change({ ztop: a, zbot: b }); }
    else if (a >= 0 && b > a) void M.change({ top: a, bot: b });
  };
  iFrom.onchange = ends;
  iTo.onchange = ends;
  iDatum.onchange = () => void M.change({ datum: iDatum.value as MapSetting["datum"] });
  iShow.onchange = () => void M.change({ ishow: iShow.value as MapSetting["ishow"] });
  tDir.onchange = () => void M.change({ dir: tDir.value as MapSetting["dir"] });
  tThr.onchange = () => { const v = Number(tThr.value); if (v > 0 && Number.isFinite(v)) void M.change({ thr: v }); };
  tShow.onchange = () => void M.change({ tshow: tShow.value as MapSetting["tshow"] });
  // ---- the two interpretations: a few choices each, the sentence that says what was found, and the numbers under it
  const pickOf = <T extends string>(label: string, of: [T, string][]) => { const s = el("select"); s.setAttribute("aria-label", label); for (const [v, name] of of) { const o = el("option", "", name); o.value = v; s.append(o); } return s; };
  const read = <Z extends object>(layer: string, store: string, first: Z, job: (z: Z) => Record<string, unknown>, asks: (HTMLElement | string)[], put: (z: Z) => void) => {
    const b = el("div", "worked");
    b.dataset.layer = layer;
    const ask = el("div", "ask");
    ask.append(...asks);
    const out = el("output");
    const rows = el("dl", "rows");
    const foot = el("p", "note");
    const grid = () => { const a = R.current(); return a ? gridOf(`${layer.replace("invest/", "")}_${slug(JSON.stringify(job(R.set)).replace(/"kind":"[a-z]+",|"method":"[a-z]+",?/g, ""))}`, a, [a.said, ...a.rows.map(([k, v]) => `${k}: ${v}`)]) : null; };
    const save = saver("Grid", "This map as a grid for a GIS: an ESRI ASCII grid, its projection and what it is, in one zip", grid);
    save.classList.add("out");
    b.append(ask, out, rows, save, foot);
    const paintIt = () => {
      put(R.set);
      b.classList.toggle("busy", R.busy);
      const now = R.current();
      save.hidden = !now;
      if (now) {
        out.textContent = now.said;
        out.dataset.finding = now.finding;
        rows.replaceChildren(...now.rows.flatMap(([k, v]) => [el("dt", "", k), el("dd", "", v)]));
        foot.textContent = now.note;
      } else if (R.why && !R.busy) { out.replaceChildren(R.refused("No map")); rows.replaceChildren(); foot.textContent = ""; }
      else if (!R.shown) { out.textContent = R.busy ? "Working it out…" : ""; }
    };
    // what it found is seen where it is: a way across the ground, places on it — and goes with the layer
    const shows = (a: Read | null) => {
      const n = a ? notesOf(a) : null;
      engine.set_notes(layer, n && (n.lines.length || n.marks.length) ? JSON.stringify(n) : "");
      kick();
    };
    const R = worked<Z, Read>({ engine, compute, kick, redraw, layer, store, first, key: z => JSON.stringify(job(z)), job, paint: () => paintIt(), shows });
    paintIt();
    return { R, box: b, paint: paintIt, grid };
  };
  const wMap = pickOf<WasteSetting["map"]>("Mapped from", [["auto", "Whichever holds better"], ["borings", "Borings only"], ["tem", "Borings + TEM"]]);
  const wShow = pickOf<WasteSetting["show"]>("Shown as", [["thick", "Thickness"], ["se", "Standard error"]]);
  const W = read<WasteSetting>(WASTE, WASTE_STORE, wasteSettingFrom(kept(WASTE_STORE)), w => wasteJobOf(w, S.set), [wMap, wShow], w => { wMap.value = w.map; wShow.value = w.show; });
  wMap.onchange = () => void W.R.change({ map: wMap.value as WasteSetting["map"] });
  wShow.onchange = () => void W.R.change({ show: wShow.value as WasteSetting["show"] });
  const zBand = pickOf("Band, feet under the impoundment's water", BANDS.map(([id, a, b]) => [id, `${a}–${b} ft under the water`] as [string, string]));
  const zThr = el("input");
  zThr.type = "number";
  zThr.step = "any";
  zThr.min = "0";
  zThr.placeholder = "auto";
  zThr.setAttribute("aria-label", "Conductive below, Ω·m (empty: the band's most conductive tenth)");
  zThr.title = "Ground is conductive below this resistivity; empty, the band's most conductive tenth";
  const Z = read<SeepSetting>(SEEP, SEEP_STORE, seepSettingFrom(kept(SEEP_STORE)), z => seepJobOf(z, S.set), [zBand, "below", zThr, "Ω·m"], z => { zBand.value = z.band; if (document.activeElement !== zThr) zThr.value = z.thr > 0 ? String(z.thr) : ""; });
  zBand.onchange = () => void Z.R.change({ band: zBand.value });
  zThr.onchange = () => { const v = Number(zThr.value); void Z.R.change({ thr: zThr.value !== "" && v > 0 && Number.isFinite(v) ? v : 0 }); };
  const part = <Z2 extends object>(x: { R: ReturnType<typeof worked<Z2, Read>>; box: HTMLElement }): Part<Z2> => ({ controls: () => x.box, setting: () => ({ ...x.R.set }), set: c => x.R.change(c), shown: () => x.R.current(), why: () => x.R.why });
  paint();
  paintMap();

  const api: Tem = {
    grid: layer => (layer === SLICE ? sliceGrid() : layer === MAP ? mapGrid() : layer === WASTE ? W.grid() : layer === SEEP ? Z.grid() : null),
    reads(x, y) {
      const said = engine.values_at(x, y);
      return !!said && (JSON.parse(said) as { layer: string }[]).some(v => v.layer.startsWith("invest/tem_"));
    },
    async probe(x, y, at) {
      const s = S.set;
      try { return await compute.run<Probe>({ kind: "temprobe", x, y, method: s.method, blend: s.blend, at: at ?? (s.datum === "elev" && s.elev !== null ? { elev: s.elev } : { depth: s.depth }) }); }
      catch (e) { if (passing(e)) throw e; return whyOf(e); }
    },
    async calibrate() {
      const s = S.set;
      try { return await compute.run<Cal>({ kind: "temcal", method: s.method, blend: s.blend }); }
      catch (e) { if (passing(e)) throw e; return whyOf(e); }
    },
    onCal: () => {},
    waste: part(W),
    seep: part(Z),
    sync(on, mapOn, wasteOn = false, seepOn = false) {
      const was = S.on;
      S.sync(on);
      M.sync(mapOn);
      W.R.sync(wasteOn);
      Z.R.sync(seepOn);
      if (was !== on || (on && S.set.cut)) applyCut();
    },
    controls: () => box,
    setting: () => ({ ...S.set }),
    set: change,
    open: openCut,
    shown: () => S.current(),
    why: () => S.why,
    depthUnder(ground) {
      if (!S.on || !S.shown) return null;
      return S.set.datum === "elev" && S.set.elev !== null ? ground - S.set.elev : S.set.depth;
    },
    map: { controls: () => mbox, setting: () => ({ ...M.set }), set: c => M.change(c), shown: () => M.current(), why: () => M.why },
  };
  return api;
}
