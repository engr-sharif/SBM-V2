// What is in the ground, looked at: what the holes' columns show — what was
// logged down each, or a metal the laboratory found — on one scale about the
// metal's cleanup level; the ground seen through while it is looked at, or cut
// open under the middle of the view; and the bottom of the waste.
//
// The engine draws it and has the numbers of the scale and the count
// (`Engine.underground`); this is the block of the layers panel that asks for
// it, the legend on the view, the table of every sample, and what a report says.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import type { Table } from "./table.ts";
import { grouped, highest, LEAD, METAL_NAMES, ORDER, soilRows, spanSaid, wordSaid, readWord, type SoilTable } from "./metals.ts";
import { cutAt } from "./tem.ts";

export type Scale = { metal: string; units: string; level: number | null; lo: number; hi: number; under: string[]; over: string[] };
export type Count = { holes: number; holes_over: number; samples: number; over: number; under_limit: number; limit_over: number };
type Said = { metal: string | null; scale: Scale | null; count: Count | null; waiting: boolean; see: boolean; sunk: boolean; through: number; surface: number };
/** What the engine says of a metal where the pointer is down a hole (`pick_features`). */
export type MetalAt = { metal: string; word: string; duplicate: string | null; over: boolean; colour: string; under: boolean; top: number | null; base: number | null; sample: string | null };
type Row = { id: string; label: string; on: boolean; opacity: number; columns: number | null; metals: string | null; provenance: string | null };
export type Setting = { metal: string; see: boolean; sunk: boolean; cut: boolean; depth: number };

/** The bottom of the waste, and its error: the two layers of the interpolated body. */
export const BODY = "invest/waste_bottom";
const STORE = "sbv2.under.v1";
/** What a source of holes is called beside the others. */
const SOURCES: [RegExp, string, string][] = [
  [/^invest\/soil_borings_2025/, "2025 borings", "The 44 borings of the 2025 investigation"],
  [/^invest\/test_pits_2025/, "2025 pits", "The 51 test pits of the 2025 investigation"],
  [/^invest\/ne_borrow_area/, "NE borrow", "The NE Borrow Area's 16 points, to 7 ft"],
  [/^invest\/soil_ea_mine_area/, "EA 2022–23", "EA's holes on the mine: to 115 ft"],
  [/^invest\/northwest_pile/, "NW pile 2009", "EPA's 15 places on the northwest pile and one on the north pile: to 18 ft; dry or wet weight not stated"],
];

export function settingFrom(text: string | null): Setting {
  let was: Partial<Setting> = {};
  try { was = (JSON.parse(text ?? "{}") ?? {}) as Partial<Setting>; } catch { /* as it comes */ }
  return {
    metal: typeof was.metal === "string" && was.metal in METAL_NAMES ? was.metal : "",
    see: was.see !== false, sunk: was.sunk !== false, cut: was.cut === true,
    depth: typeof was.depth === "number" && was.depth >= 5 && was.depth <= 150 ? was.depth : 50,
  };
}

/** How far along the scale's bar a value is, 0 to 1: even in its logarithm. */
export const along = (s: Pick<Scale, "lo" | "hi">, v: number): number => Math.min(1, Math.max(0, Math.log(Math.max(v, 1e-9) / s.lo) / Math.log(s.hi / s.lo)));
const n = (v: number): string => grouped(String(+v.toPrecision(3)));

/** The values named along the bar: powers of ten, none on another's place nor on the level's own. */
export function ticksOf(s: Scale): number[] {
  const out: number[] = [];
  for (let d = Math.ceil(Math.log10(s.lo) - 1e-9); d <= Math.log10(s.hi) + 1e-9; d++) out.push(10 ** d);
  return s.level === null ? out : out.filter(v => Math.abs(along(s, v) - along(s, s.level!)) > 0.075);
}

/** What there is of a metal in the holes shown, in one line. */
export function countSaid(c: Count, s: Scale): string {
  const many = (k: number, one: string) => `${k.toLocaleString("en-US")} ${one}${k === 1 ? "" : "s"}`;
  const limits = c.under_limit ? ` · ${c.under_limit.toLocaleString("en-US")} not detected${c.limit_over ? `, ${c.limit_over} of them at a limit over the level` : ""}` : "";
  return s.level === null ? `${many(c.samples, "sample")} in ${many(c.holes, "hole")}${limits}` : `${c.over.toLocaleString("en-US")} of ${many(c.samples, "sample")} over the level, in ${c.holes_over} of ${many(c.holes, "hole")}${limits}`;
}

/** What a column says of the metal where it is pointed at. */
export function metalSaid(m: MetalAt, units = "mg/kg"): string {
  const w = readWord(m.word), name = METAL_NAMES[m.metal] ?? m.metal;
  if (!w || m.top === null || m.base === null) return `${name} not sampled here`;
  return `${name} ${wordSaid(w)} ${units}${w.under ? ", not detected" : m.over ? ", over the ROD level" : ""} · ${spanSaid(m.top, m.base)}`;
}

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

/** The scale as a legend: two runs of colour with the level between them, and what a hollow and a thin stretch are. */
export function scaleEl(s: Scale, levels: SoilTable["levels"] | null): HTMLElement {
  const box = el("div", "metal");
  box.dataset["metal"] = s.metal;
  const at = s.level === null ? 1 : along(s, s.level);
  const run = (c: string[], a: number, b: number) => c.map((x, i) => `${x} ${((a + ((b - a) * i) / (c.length - 1)) * 100).toFixed(1)}%`);
  const bar = el("div", "bar");
  bar.style.background = `linear-gradient(to right, ${[...run(s.under, 0, at), ...(s.over.length ? run(s.over, at, 1) : [])].join(", ")})`;
  const mark = el("i", "mark");
  mark.hidden = true;
  bar.append(mark);
  box.append(bar);
  const put = (host: HTMLElement, v: number, text: string, cls = "") => { const t = el("span", cls, text); t.style.left = `${(along(s, v) * 100).toFixed(1)}%`; host.append(t); return t; };
  if (s.level !== null) {
    const flag = el("div", "flags");
    put(flag, s.level, `ROD ${n(s.level)}`, "rod");
    // the other named levels, where they are not the same number
    for (const [name, l] of Object.entries(levels ?? {})) {
      const v = l[s.metal];
      if (name === "ROD" || v === undefined || v === s.level || v < s.lo || v > s.hi) continue;
      const i = el("i", "tick");
      i.style.left = `${(along(s, v) * 100).toFixed(1)}%`;
      i.title = `${name} ${n(v)} ${s.units}`;
      bar.append(i);
      if (Math.abs(along(s, v) - at) > 0.3) put(flag, v, `${name.replace(" mine soil", "")} ${n(v)}`, "other");
    }
    const line = el("i", "level");
    line.style.left = `${(at * 100).toFixed(1)}%`;
    bar.append(line);
    box.prepend(flag);
  }
  const ticks = el("div", "ticks");
  for (const v of ticksOf(s)) put(ticks, v, n(v));
  box.append(ticks);
  const key = el("div", "how");
  const how = (cls: string, text: string) => { const k = el("span", "", text); k.prepend(el("i", cls)); key.append(k); };
  if (s.level !== null) how("over", "over the level");
  how("nd", "not detected");
  how("bare", "not sampled");
  how("ring white", "native contact");
  how("ring water", "groundwater");
  box.append(key);
  return box;
}

export type Underground = {
  /** The block of the panel this is, told of the layers each time they are listed. */
  sync(rows: Row[]): void;
  /** The controls under the bottom of the waste's own row. */
  body(): HTMLElement;
  set(c: Partial<Setting>): void;
  setting(): Setting;
  /** What the view's legend begins with while a metal is shown: a key that changes when it does, and the element. */
  legend(): { key: string; el: HTMLElement } | null;
  /** The pointer is on a column that reads this (or on none): marked on every scale. */
  at(m: MetalAt | null): void;
  /** Every sample of the holes that are on, as a table. */
  results(): Promise<void>;
  /** What a report says of what is shown. */
  says(): { name: string; kind: string; rows: [string, string][] }[];
};
export type Deps = {
  engine: Engine; stream: Stream; canvas: HTMLCanvasElement; table: Table;
  kick(): void; say(words: string, ms?: number): void;
  rows(): Row[]; setLayer(id: string, on: boolean, opacity: number): void; remember(): void; render(): void;
  /** Whether the TEM has the ground cut open: one cut at a time, and that one is its own. */
  temCut(): boolean;
};

export function attachUnderground(d: Deps): Underground {
  const { engine, stream, canvas, kick } = d;
  let S = settingFrom((() => { try { return localStorage.getItem(STORE); } catch { return null; } })());
  const keep = () => { try { localStorage.setItem(STORE, JSON.stringify(S)); } catch { /* not kept */ } };
  const said = (): Said => JSON.parse(engine.underground()) as Said;
  engine.set_metal(S.metal);
  engine.set_under(S.see, S.sunk);

  // ---- the block of the panel
  const box = el("section");
  box.id = "under";
  const head = el("div", "head");
  head.append(el("b", "", "Underground"));
  const pick = el("div", "pick");
  pick.setAttribute("role", "radiogroup");
  pick.setAttribute("aria-label", "What the holes' columns show");
  const choices = new Map<string, HTMLButtonElement>();
  for (const [k, text, tip] of [["", "Logged", "Mine waste, native soil and bedrock, as each hole was logged"], ...LEAD.map(k => [k, k, `${METAL_NAMES[k]![0]!.toUpperCase()}${METAL_NAMES[k]!.slice(1)} by depth, on a scale about its ROD level`])] as [string, string, string][]) {
    const b = el("button", "", text);
    b.type = "button";
    b.title = tip;
    b.dataset["metal"] = k;
    b.setAttribute("role", "radio");
    b.onclick = () => set({ metal: k });
    choices.set(k, b);
    pick.append(b);
  }
  // the other metals, which have no cleanup level
  const more = el("select");
  more.title = "Another metal: no cleanup level is set for these";
  more.setAttribute("aria-label", "Another metal");
  more.append(new Option("more", ""));
  for (const k of [...ORDER, "Li", "Mo", "B"].filter(k => !LEAD.includes(k))) more.append(new Option(`${k} · ${METAL_NAMES[k]}`, k));
  more.onchange = () => { if (more.value) set({ metal: more.value }); };
  pick.append(more);
  const open = el("div", "open");
  box.append(head, pick, open);

  const check = (text: string, tip: string, on: () => boolean, change: (on: boolean) => void) => {
    const l = el("label", "ct"), i = el("input");
    i.type = "checkbox";
    i.onchange = () => change(i.checked);
    l.append(i, el("span", "", text));
    l.title = tip;
    return { el: l, paint: () => { i.checked = on(); } };
  };
  const seeTip = "The ground is dimmed and what is in it is seen through it, once the view is tilted";
  const see = check("See through the ground", seeTip, () => S.see, on => set({ see: on }));
  const cut = check("Cut the ground open", "A square of the ground lowered under the middle of the view, for what stands in it", () => S.cut, on => { set({ cut: on }); if (on) tilt(); });
  const depth = el("input", "depth");
  depth.type = "range";
  [depth.min, depth.max, depth.step] = ["10", "150", "5"];
  depth.setAttribute("aria-label", "How deep the ground is cut");
  const deep = el("em");
  depth.oninput = () => set({ depth: Number(depth.value) });
  cut.el.append(deep);
  const sources = el("div", "sources"), scale = el("div"), count = el("p", "count"), acts = el("div", "acts");
  const results = el("button", "", "Results");
  results.title = "Every sample of the holes that are on, as a table: every metal with its qualifier, sorted, narrowed, and out as CSV";
  results.onclick = () => void table();
  acts.append(results);
  open.append(sources, scale, count, see.el, cut.el, depth, acts);

  /** The dataset layers that have laboratory metals. */
  const holes = (rows: Row[]) => rows.filter(r => r.metals && r.columns !== null);
  const chips = new Map<string, HTMLButtonElement>();
  let rows: Row[] = [], drawn = "", levels: SoilTable["levels"] | null = null;
  const tables = new Map<string, SoilTable>();
  const tableOf = async (key: string): Promise<SoilTable | null> => {
    const had = tables.get(key);
    if (had) return had;
    const t = await stream.json<SoilTable>(key);
    if (t) { tables.set(key, t); levels ??= t.levels; }
    return t;
  };

  function sync(now: Row[]): void {
    rows = now;
    // (what the ground wears is put in the panel after the layers are)
    if (!box.isConnected) document.getElementById("ground")?.after(box);
    for (const [k, b] of choices) b.setAttribute("aria-checked", String(k === S.metal));
    const other = !!S.metal && !LEAD.includes(S.metal);
    more.value = other ? S.metal : "";
    more.classList.toggle("on", other);
    const with_ = holes(rows), any = rows.some(r => r.on && r.columns !== null), body = rows.some(r => r.id === BODY && r.on);
    box.hidden = !with_.length;
    const fold = document.querySelector<HTMLButtonElement>('#ground .folds [data-fold="below"]');
    if (fold) { fold.hidden = box.hidden; fold.textContent = S.metal ? `Underground · ${S.metal}` : "Underground"; }
    open.hidden = !S.metal && !any && !body;
    for (const r of with_) {
      let b = chips.get(r.id);
      if (!b) {
        const s = SOURCES.find(s => s[0].test(r.id));
        chips.set(r.id, (b = el("button", "", s?.[1] ?? r.label)));
        b.type = "button";
        b.title = s?.[2] ?? r.label;
        b.onclick = () => { const l = d.rows().find(x => x.id === r.id); if (!l) return; d.setLayer(r.id, !l.on, l.opacity || 1); d.remember(); d.render(); };
        sources.append(b);
      }
      b.setAttribute("aria-pressed", String(r.on));
    }
    const u = said(), on = with_.some(r => r.on);
    const key = JSON.stringify([S.metal, u.scale, u.count, u.waiting, on, any, levels !== null]);
    if (key !== drawn) {
      drawn = key;
      scale.replaceChildren();
      count.textContent = "";
      if (S.metal && u.scale) { scale.append(scaleEl(u.scale, levels)); count.textContent = u.scale.level === null ? `${METAL_NAMES[S.metal]} has no ROD level · ` : ""; count.append(on ? (u.count ? countSaid(u.count, u.scale) : "") : "no holes with results are on"); }
      else if (S.metal) count.textContent = on ? "Fetching the results…" : "no holes with results are on";
      else if (any) scale.append(loggedKey());
      // (the page's own copy of the tables: the other named levels, and what a report says of the highest)
      if (S.metal) for (const key of new Set(with_.filter(r => r.on).map(r => r.metals!))) if (!tables.has(key)) void tableOf(key).then(t => { if (t) { drawn = ""; d.render(); } }).catch(() => { /* the scale stands without them */ });
    }
    results.hidden = !on;
    see.el.hidden = !S.metal && !body;
    see.paint();
    cut.paint();
    const theirs = d.temCut();
    cut.el.classList.toggle("off", theirs);
    cut.el.title = theirs ? "The TEM has the ground cut open: one cut at a time" : "A square of the ground lowered under the middle of the view, for what stands in it";
    depth.hidden = !S.cut || theirs;
    depth.value = String(S.depth);
    deep.textContent = S.cut && !theirs ? `${S.depth} ft` : "";
    applyCut();
  }
  /** What the columns' colours are when they show what was logged. */
  const loggedKey = (): HTMLElement => {
    const k = el("div", "how logged");
    for (const [cls, text] of [["waste", "mine waste"], ["native", "native soil"], ["bedrock", "bedrock"], ["unlogged", "not logged"], ["ring", "native contact"], ["ring water", "groundwater"]] as const) { const s = el("span", "", text); s.prepend(el("i", cls)); k.append(s); }
    return k;
  };

  // ---- the ground cut open under the middle of the view: this block's own cut, while the TEM has none
  let mine = false, following = 0, seen = "";
  const applyCut = () => {
    const want = S.cut && !d.temCut() && (!!S.metal || rows.some(r => r.on && (r.columns !== null || r.id === BODY)));
    if (!want) {
      // (the TEM's own cut is the TEM's to take away)
      if (mine && !d.temCut()) { engine.clear_cut(); kick(); }
      mine = false;
      seen = "";
      return;
    }
    mine = true;
    // the TEM lets go of its cut by closing the ground: this one is asked for again
    if (!(JSON.parse(engine.cut()) as { cut: unknown }).cut) seen = "";
    follow();
  };
  const follow = () => {
    if (following) cancelAnimationFrame(following);
    following = 0;
    if (!mine) return;
    following = requestAnimationFrame(follow);
    const [x = 0, y = 0, , , , , ftPx = 1] = engine.camera();
    const at = `${Math.round(x)},${Math.round(y)},${ftPx.toPrecision(3)},${S.depth}`;
    if (at === seen) return;
    seen = at;
    const side = Math.min(700, Math.max(100, ftPx * canvas.clientHeight * 0.42));
    const r = cutAt([x - 1e4, y - 1e4, x + 1e4, y + 1e4], x, y, side);
    if (engine.set_cut(r[0], r[1], r[2], r[3], false, S.depth)) kick();
  };
  const tilt = () => { const [, , , , t = 90] = engine.camera(); if (t > 80) { engine.fly(NaN, NaN, NaN, 42, NaN, 0.8); kick(); } };

  function set(c: Partial<Setting>): void {
    const was = S;
    S = { ...S, ...c };
    keep();
    if (S.metal !== was.metal) {
      engine.set_metal(S.metal);
      // a metal asked for with no hole on that has one: the holes that do
      const with_ = holes(d.rows());
      if (S.metal && !with_.some(r => r.on)) {
        for (const r of with_) d.setLayer(r.id, true, r.opacity || 1);
        d.remember();
        d.say(`${with_.length} sets of holes on: ${METAL_NAMES[S.metal]} by depth.`, 3200);
      }
    }
    if (S.see !== was.see || S.sunk !== was.sunk) engine.set_under(S.see, S.sunk);
    kick();
    d.render();
  }

  const sunk = check("As a surface under the ground", "Once the view is tilted the map goes down to the bottom of the waste itself, a line every 10 ft of elevation; off, it stays laid on the ground", () => S.sunk, on => set({ sunk: on }));
  const see2 = check("See through the ground", seeTip, () => S.see, on => set({ see: on }));
  const bodyBox = el("div", "worked under");
  bodyBox.append(sunk.el, see2.el);

  // ---- every sample, as a table
  async function table(): Promise<void> {
    const on = holes(d.rows()).filter(r => r.on);
    const names = await stream.json<Record<string, string[]>>("names").catch(() => null);
    const rowsOut: Record<string, unknown>[] = [], to: { layer: string; label: string; feature: number; name: string }[] = [];
    for (const r of on) {
      const t = await tableOf(r.metals!).catch(() => null);
      if (!t) { d.say(`The results of ${r.label.replace(/\s*\(\d+\)$/, "")} did not load.`, 4200); continue; }
      const list = (names?.[r.id] ?? Object.keys(t.records)).map(name => ({ name, of: r.label.replace(/\s*\(\d+\)$/, "") }));
      for (const x of soilRows(t, list, S.metal || "Hg")) { rowsOut.push(x.row); to.push({ layer: r.id, label: r.label, feature: x.hole, name: list[x.hole]!.name }); }
    }
    if (rowsOut.length) d.table.rows("soil", `Soil metals${on.length === 1 ? ` — ${on[0]!.label}` : ""}`, rowsOut, to);
  }

  return {
    sync, set, results: table,
    setting: () => S,
    body: () => { sunk.paint(); see2.paint(); return bodyBox; },
    legend() {
      const u = S.metal ? said() : null;
      if (!u?.scale || !u.count?.samples) return null;
      const lay = el("div", "lay");
      lay.dataset["layer"] = "underground";
      const name = METAL_NAMES[S.metal]!;
      lay.append(el("b", "", `${name[0]!.toUpperCase()}${name.slice(1)} down the holes, ${u.scale.units}`), scaleEl(u.scale, levels));
      return { key: JSON.stringify([u.scale, levels !== null]), el: lay };
    },
    at(m) {
      const w = m ? readWord(m.word) : null;
      for (const s of document.querySelectorAll<HTMLElement>(".metal[data-metal]")) {
        const mark = s.querySelector<HTMLElement>(".mark")!, u = w ? said().scale : null;
        mark.hidden = !u;
        if (u) mark.style.left = `${(along(u, w!.v) * 100).toFixed(1)}%`;
      }
    },
    says() {
      const out: { name: string; kind: string; rows: [string, string][] }[] = [];
      const u = said();
      if (S.metal && u.scale && u.count?.samples) {
        let top: { hole: string; text: string; v: number } | null = null;
        const from: string[] = [];
        for (const r of holes(d.rows()).filter(r => r.on)) {
          const t = tables.get(r.metals!);
          if (!t) continue;
          if (!from.includes(t.source)) from.push(t.source);
          const names = JSON.parse(engine.feature_names(r.id)) as string[];
          for (const hole of names) {
            const h = highest(t.records[hole] ?? [], t.symbols.indexOf(S.metal));
            if (h && (!top || h.word.v > top.v)) top = { hole, v: h.word.v, text: `${wordSaid(h.word)}${h.word.q} ${t.units} · ${hole} · ${spanSaid(h.sample[0], h.sample[1])}` };
          }
        }
        const name = METAL_NAMES[S.metal]!;
        out.push({ name: `${name[0]!.toUpperCase()}${name.slice(1)} in soil, by depth`, kind: "soil", rows: [
          ["Found", countSaid(u.count, u.scale)],
          ["Level", u.scale.level === null ? "no ROD level" : `ROD ${n(u.scale.level)} ${u.scale.units}`],
          ...(top ? [["Highest", top.text] as [string, string]] : []),
          ["Source", from.join(" · ")],
        ] });
      }
      const body = d.rows().find(r => r.id === BODY && r.on);
      if (body?.provenance) {
        const heads = ["Holds to", "From", "Waste", "Mapped", "Against the pits"];
        out.push({ name: "Bottom of the waste", kind: "soil", rows: body.provenance.split(/\. (?=[A-Z\d])/).map((r, i): [string, string] => [heads[i] ?? "Also", r.replace(/^From (?=\d)|\.$/g, "")]) });
      }
      return out;
    },
  };
}
