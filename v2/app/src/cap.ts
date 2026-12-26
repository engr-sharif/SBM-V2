// The Northwest Pit cap: a concept design, read from ONE file.
//
// The engine reads the file and makes its layers (`capdesign.rs`); this is what
// the page adds: the card with the design's own numbers and words, the switch
// between the designs the pack carries, a newer file opened in their place (and
// kept on this device until it is put back), the depth of the fill worked out
// by the worker on the survey's own nodes, and what the cap is at a place.
//
// It is a concept: the word is on the card, on every feature's card and in
// every file that leaves.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import type { Compute } from "./compute.ts";
import type { Tools } from "./tools.ts";
import type { ReportItem } from "./report.ts";
import type { Lifts } from "./scenes.ts";
import { gridZip, type Lies } from "./gridout.ts";
import { fromBase64 } from "./pack.ts";

/** What every layer of a design begins with; its surface, and the depth of the fill under it. */
export const CAP_LAYER = "framework/cap_";
export const CAP_SURFACE = "framework/cap_3d_surface";
export const CAP_DEPTH = "framework/cap_3d_depth";
/** A file opened anywhere in the page that is a cap design: whoever keeps the design takes it from there. */
export const CAP_FILE = "sbv2:cap-file";

const STORE = "sbv2.cap.v1";
/** Characters; a file larger than this is used and not kept. */
const MOST_KEPT = 1_400_000;

export type Entry = { key: string; label: string; value: number | string; unit: string; dp: number | null };
export type Info = {
  rev: string; date: string; title: string; status: string; author: string; crs: string; basis: string; about: string;
  numbers: Entry[]; params: Entry[]; notes: { id: string | null; name: string; edge_ft: string | null; note: string }[];
  /** The layers its file has shown together. */
  shown: string[];
  surface: { nodes: number; cell: number; w: number; h: number; lo: number; hi: number; x0: number; y0: number };
};
type State = { designs: { rev: string; date: string; title: string; chunk: string }[]; used: number | null; key: string; arrived: boolean };
/** What the worker answers of the fill (`capfill.rs`). */
export type Fill = { lifts: Lifts; values: Lies & Record<string, unknown>; cells: string; fill_yd3: number; cut_yd3: number; edge_cells: number; nodes_yd3: number; area_ac: number; ground_above: number; deepest_ft: number; cell: number };
type Kept = { rev?: string; file?: { name: string; text: string } };

const fixed = (v: number, dp: number) => v.toLocaleString("en-US", { minimumFractionDigits: dp, maximumFractionDigits: dp });

/** A number of the design as it is said: to the decimals its file asks for, with its unit; words as they are. */
export function said(e: Entry): string {
  if (typeof e.value !== "number") return e.value;
  return `${fixed(e.value, e.dp ?? (Number.isInteger(e.value) ? 0 : 2))}${e.unit ? ` ${e.unit}` : ""}`;
}

/** A volume worked out here, and how far it is from the file's own. */
export function against(yd3: number, file: number | null): string {
  const v = `${fixed(yd3, 0)} CY`;
  if (file === null || !(file > 0)) return v;
  const d = Math.round(yd3) - Math.round(file), pct = (Math.abs(d) / file) * 100;
  return d === 0 ? `${v} · the file's` : `${v} · ${fixed(Math.abs(d), 0)} ${d < 0 ? "under" : "over"} the file's (${pct >= 0.1 ? pct.toFixed(1) : pct >= 0.01 ? pct.toFixed(2) : pct.toFixed(3)} %)`;
}

/** What was kept on the device, as it was kept (a broken record is none). */
export function kept(text: string | null): Kept {
  try {
    const j = JSON.parse(text ?? "{}") as Kept;
    if (!j || typeof j !== "object" || Array.isArray(j)) return {};
    const f = j.file;
    return { ...(typeof j.rev === "string" ? { rev: j.rev } : {}), ...(f && typeof f.name === "string" && typeof f.text === "string" ? { file: { name: f.name, text: f.text } } : {}) };
  } catch { return {}; }
}

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export type Cap = {
  /** Is there a design to show at all? */
  any(): boolean;
  /** Before the layers are listed: what has arrived is taken in, and what is on and has not been worked out is asked for. */
  sync(on: (id: string) => boolean, has: (id: string) => boolean): void;
  /** Why the depth of the fill is not there, once it has been asked for; null while it is on its way. */
  why(): string | null;
  /** Put one of the pack's designs in use. */
  use(rev: string): Promise<boolean>;
  /** Put a file in use: the refusal is said, and changes nothing. */
  open(text: string, name: string): { rev?: string; why?: string };
  /** What was in use at the last visit, put in use again (as the page starts). */
  restore(): void;
  /** The design in use, once it is here; null where it cannot be had. */
  info(): Promise<Info | null>;
  /** The fill between the cap and the ground, worked out once a design; or why not. */
  fill(): Promise<Fill | string>;
  /** The design's card, into a card that has been cleared for it. `alive` says whether it still is that card. */
  card(box: HTMLElement, alive: () => boolean): void;
  /** What the cap is at a place (`Engine.cap_under`), as rows for a card. */
  here(at: number[]): [string, string][];
  /** A line for a feature's card: whose it is, and that it is a concept. */
  line(): string;
  /** The surface, or the depth of the fill, as a grid for a GIS. */
  grid(id: string): { name: string; bytes: Uint8Array } | null;
  /** What the report says of the design, while any of it is on. */
  says(): ReportItem | null;
  /** Where the design in use came from, in a line. */
  source(): string;
};

type Host = {
  /** Layers were switched: keep what is on, and list them again. */
  switched(): void;
  /** List the layers again. */
  render(): void;
  /** The design's card opened, or drawn again if it is what is open. */
  show(only?: boolean): void;
  /** What is open of the last design (a feature's card, a layer's table) is about nothing now. */
  gone(): void;
};

export function attachCap(engine: Engine, stream: Stream, compute: Compute, tools: Tools, kick: () => void, host: Host): Cap {
  const state = () => JSON.parse(engine.cap()) as State;
  /** The file in use, where it is one that was opened; and whether it is kept on this device. */
  let file: { name: string; kept: boolean } | null = null;
  const read = (): Kept => { try { return kept(localStorage.getItem(STORE)); } catch { return {}; } };
  const keep = (k: Kept): boolean => { try { localStorage.setItem(STORE, JSON.stringify(k)); return true; } catch { return false; } };

  const enc = new TextEncoder();
  /** The design whose attributes the stream has been given, and its card's words. */
  let given = "";
  let info: Info | null = null;
  const take = () => {
    const s = state();
    if (!s.arrived) { if (given !== s.key) { info = null; } return; }
    if (given === s.key) return;
    given = s.key;
    info = JSON.parse(engine.cap_info()) as Info;
    for (const [key, rows] of engine.cap_props() as [string, string][]) stream.replace(key, enc.encode(rows));
  };
  let asking: Promise<Info | null> | null = null;
  const have = (): Promise<Info | null> => {
    take();
    if (info) return Promise.resolve(info);
    const { key } = state();
    if (!key) return Promise.resolve(null);
    return (asking ??= (async () => {
      const bytes = await stream.fetchChunk(key).catch(() => null);
      asking = null;
      if (bytes) { engine.put_chunk(key, bytes); take(); kick(); }
      return info;
    })());
  };

  // ---- the depth of the fill: a job for the worker, once a design
  const worked = new Map<string, Promise<Fill | string>>();
  let done: { key: string; fill: Fill; cells: Float32Array } | null = null;
  let lacking: string | null = null;
  const fill = async (): Promise<Fill | string> => {
    if (!(await have())) return "the design could not be fetched";
    const { key } = state();
    let w = worked.get(key);
    if (!w) {
      const flat = Array.from(engine.cap_limit());
      const ring = Array.from({ length: flat.length / 2 }, (_, i) => [flat[i * 2]!, flat[i * 2 + 1]!]);
      let top = "";
      for (const b of engine.cap_top()) top += String.fromCharCode(b);
      const over = Number(info?.params.find(p => p.key === "tcap_ft")?.value) || 0;
      w = compute.run<Fill>({ kind: "capfill", top: btoa(top), ring: ring.length ? ring : null, over }).catch((e: unknown) => (e instanceof Error ? e.message : String(e)));
      worked.set(key, w);
      // (one that failed can be asked again)
      void w.then(r => { if (typeof r === "string") worked.delete(key); });
    }
    return w;
  };
  let laying = false;
  const lay = async () => {
    if (laying) return;
    laying = true;
    const { key } = state();
    const r = await fill();
    laying = false;
    if (state().key !== key) { host.render(); return; }
    if (typeof r === "string") { lacking = r; tools.say(`No fill depth: ${r}.`, 5000); host.render(); return; }
    lacking = null;
    const cells = new Float32Array(fromBase64(r.cells).buffer);
    done = { key, fill: r, cells };
    engine.put_grid_exact(CAP_DEPTH, JSON.stringify(r.values), cells);
    kick();
    host.render();
  };

  const rows = () => (JSON.parse(engine.layers()) as { layers: { id: string; on: boolean; opacity: number }[] }).layers.filter(l => l.id.startsWith(CAP_LAYER));
  const set = (ids: (id: string) => boolean | null) => {
    for (const l of rows()) { const on = ids(l.id); if (on !== null && on !== l.on) engine.set_layer(l.id, on, l.opacity); }
    kick();
    host.switched();
  };

  const use = async (rev: string): Promise<boolean> => {
    const before = rows();
    if (!engine.cap_use(rev)) return false;
    file = null;
    lacking = null;
    keep({ rev });
    host.gone();
    host.switched();
    kick();
    const i = await have();
    // a design in view goes over to the other whole: a layer the last one did not have is shown if its file has it shown
    if (i && i.rev === rev && before.some(l => l.on)) set(id => (i.shown.includes(id) && !before.some(l => l.id === id) ? true : null));
    host.show(true);
    return !!i;
  };
  const put = (text: string): { rev?: string; why?: string } => {
    const r = JSON.parse(engine.cap_open(text)) as { rev?: string; why?: string };
    if (r.why) return r;
    lacking = null;
    take();
    return r;
  };
  const open: Cap["open"] = (text, name) => {
    const r = put(text);
    if (r.why) {
      tools.say(`${name}: refused as a cap design — ${r.why}. The design in use is as it was.`, 9000);
      return r;
    }
    const was = read();
    file = { name, kept: text.length <= MOST_KEPT && keep({ ...was, file: { name, text } }) };
    if (!file.kept) keep(was.rev ? { rev: was.rev } : {});
    host.gone();
    const i = info!;
    set(id => (i.shown.includes(id) ? true : null));
    tools.say(`Cap design ${r.rev} from ${name}, a concept` + (file.kept ? "." : ": not kept on this device, for this visit only."), 4000);
    host.show();
    return r;
  };
  const restore = () => {
    const k = read();
    if (k.file) {
      const r = put(k.file.text);
      if (!r.why) { file = { name: k.file.name, kept: true }; return; }
      keep(k.rev ? { rev: k.rev } : {});
      tools.say(`The cap design kept on this device (${k.file.name}) could not be used: ${r.why}.`, 9000);
    }
    file = null;
    if (k.rev) engine.cap_use(k.rev);
  };
  document.addEventListener(CAP_FILE, e => { const { text, name } = (e as CustomEvent<{ text: string; name: string }>).detail; open(text, name); });

  const source = () => (file ? `Opened from ${file.name} · ${file.kept ? "kept on this device" : "this visit only"}` : "Built in");

  const pick = el("input");
  pick.type = "file";
  pick.accept = ".json,application/json";
  pick.hidden = true;
  pick.id = "capfile";
  pick.onchange = () => { const f = pick.files?.[0]; if (f) void f.text().then(t => open(t, f.name)); pick.value = ""; };
  document.body.append(pick);

  const card: Cap["card"] = (box, alive) => {
    const s = state();
    const line = el("p", "said", "");
    const acts = el("div", "acts");
    const table = el("dl", "capnums");
    box.append(line, acts, table);
    // which design: a button each for those that came with the app
    if (s.designs.length > 1 || (file && s.designs.length)) {
      const pickOne = el("div", "capwhich");
      pickOne.setAttribute("role", "group");
      pickOne.setAttribute("aria-label", "Design");
      for (const [k, d] of s.designs.entries()) {
        const b = el("button", "", d.rev);
        b.dataset["rev"] = d.rev;
        b.title = `${d.title}, ${d.rev}${d.date ? ` · ${d.date}` : ""}`;
        b.setAttribute("aria-pressed", String(s.used === k));
        b.onclick = () => void use(d.rev);
        pickOne.append(b);
      }
      box.insertBefore(pickOne, acts);
    }
    line.textContent = "Fetching the design…";
    void have().then(i => {
      if (!alive()) return;
      if (!i) { line.textContent = "The design could not be fetched."; return; }
      box.dataset["cap"] = i.rev;
      const head = box.querySelector("header");
      if (head) { head.querySelector("b")!.textContent = i.title; head.querySelector("span")!.textContent = ""; }
      line.textContent = [`Concept ${i.rev}`, i.date, i.status].filter(Boolean).join(" · ");
      const button = (label: string, title: string, go: () => void, act: string) => { const b = el("button", "", label); b.title = title; b.dataset["act"] = act; b.onclick = go; acts.append(b); return b; };
      const on = rows().some(l => l.on);
      button(on ? "Hide" : "Show", on ? "Every layer of the cap off" : "The layers its file shows together, and the surface", () => { set(id => (on ? false : i.shown.includes(id) ? true : null)); host.show(true); }, "show");
      button("Zoom to", "The cap, whole", () => { if (engine.fly_to_layer(CAP_SURFACE, -1)) kick(); }, "zoom");
      button("Watch it built", "The pit filled in level lifts, then the cap's own layers: the volume as it goes", () => document.dispatchEvent(new CustomEvent("sbv2:watch", { detail: { what: "cap" } })), "watch");
      button("Open a design…", "A newer design file (.json) in place of this one: read in the browser, checked whole before anything changes", () => pick.click(), "open");
      if (file && s.designs.length) button("Built-in design", "Forget the file that was opened, and go back to the design that came with the app", () => { const k = read(); void use(s.designs.some(d => d.rev === k.rev) ? k.rev! : s.designs[0]!.rev); }, "builtin");

      const space = i.numbers.find(e => e.key === "airspace_cy");
      const list = (to: HTMLElement, all: Entry[]) => {
        for (const e of all) {
          to.append(el("dt", "", e.label), el("dd", "", said(e)));
          if (e !== space) continue;
          // the file's volume, and the same worked out here on the survey's own nodes
          const [a, b] = [el("dd", "", "…"), el("dd", "", "…")];
          const cut = el("dt", "sub", "the same, edge cells left out");
          cut.title = "The isopach kernel, cap less ground: it leaves out every cell at a raster's own edge";
          to.append(el("dt", "sub", "worked out here"), a, cut, b);
          void fill().then(r => {
            if (!alive()) return;
            if (typeof r === "string") { a.textContent = `not worked out: ${r}`; cut.remove(); b.remove(); return; }
            const its = typeof e.value === "number" ? e.value : null;
            a.textContent = against(r.nodes_yd3, its);
            b.textContent = against(r.fill_yd3, its);
            box.dataset["fill"] = String(r.nodes_yd3);
          });
        }
      };
      list(table, i.numbers);
      const fold = (name: string, open: boolean) => { const d = el("details", "capfold"); d.open = open; d.append(el("summary", "", name)); box.append(d); return d; };
      if (i.params.length) { const d = el("dl"); list(d, i.params); fold("Parameters", false).append(d); }
      if (i.notes.length) {
        const d = fold(`Perimeter notes · ${i.notes.length}`, false);
        for (const n of i.notes) {
          const p = el("p");
          p.append(el("b", "", `${n.id ? `${n.id}. ` : ""}${n.name}`), n.edge_ft ? ` cap edge ${n.edge_ft} ft. ` : " ", n.note);
          d.append(p);
        }
      }
      box.append(el("p", "note", [source(), i.basis, i.crs, i.author].filter(Boolean).map(t => t.replace(/\.$/, "")).join(" · ")));
    });
  };

  const ft1 = (v: number) => `${fixed(v, 1)} ft`;
  return {
    any: () => state().key !== "",
    sync: (on, has) => { take(); if (on(CAP_DEPTH) && !has(CAP_DEPTH) && lacking === null) void lay(); if (!on(CAP_DEPTH)) lacking = null; },
    why: () => lacking,
    use, open, restore, info: have, fill, card, source,
    here: at => (at.length ? [["Top of cap here", ft1(at[2]!)], ["Ground under it", ft1(at[3]!)], ["Fill between", ft1(at[4]!)]] : []),
    line: () => (info ? `Concept, ${info.rev}. ${info.status}` : "Concept"),
    grid: id => {
      take();
      if (!info || (id !== CAP_SURFACE && id !== CAP_DEPTH)) return null;
      const s = info.surface, half = s.cell / 2;
      const lies: Lies = { rect: [s.x0 - half, s.y0 - half, s.x0 + (s.w - 0.5) * s.cell, s.y0 + (s.h - 0.5) * s.cell], size: [s.w, s.h] };
      const depth = id === CAP_DEPTH;
      if (depth && done?.key !== state().key) return null;
      const name = `cap_concept_${info.rev.replace(/[^\w-]+/g, "_")}_${depth ? "fill_depth" : "top"}`;
      const bytes = gridZip(name, lies, depth ? done!.cells : engine.cap_heights(), [depth ? "Depth of fill between the top of the cap and the lidar ground (January 2024), feet." : "Top of the cap, elevation in feet, NAVD88.", info.about]);
      return bytes ? { name: `${name}.zip`, bytes } : null;
    },
    says: () => (info && rows().some(l => l.on) ? { name: info.title, kind: "cap", rows: [["Design", `Concept, ${info.rev}${info.date ? `, ${info.date}` : ""} · ${source()}`], ["Status", info.status], ...info.numbers.map((e): [string, string] => [e.label, said(e)])] } : null),
  };
}
