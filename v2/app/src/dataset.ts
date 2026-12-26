// A table brought in as ONE layer of one's own.
//
// A CSV opened with "Open…" becomes points of the user's own, a row a point.
// This is the other way the current app has (its "Add dataset"): the table
// becomes one layer — named, drawn in one symbol and colour, a column to name
// the points by and one to colour them by (numbers on a ramp, words as kinds),
// its own row in the layer tree, its own table, a card a row with every column.
// The columns are guessed as the current app guesses them, and the guess is
// shown in a dialog with the first rows before anything is made, so a wrong
// guess is seen and changed; every refusal is said there in words.
//
// The layer is kept by the work store (one edit to bring in, to restyle, to take
// away; in the session; out as a file), and drawn by the engine as a layer of
// its own. What the page adds is the dialog, the controls on the layer's row,
// and its attributes handed to the stream so its card and its table read them
// as they read the pack's.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import type { Tools } from "./tools.ts";

export type Style = { color: string; shape: string; size: number; labels: boolean; label_col?: string | null; by?: string | null };
export type OwnLayer = { layer: string; props: string; name: string; kind: "table" | "contours"; count: number; source: string; style: Style; columns: [string, boolean][]; elev: string | null };
export type Choice = { x: number | null; y: number | null; id: number | null; elev: number | null; crs: string };
export type Preview = { header: string[]; rows: string[][]; count?: number; guess?: Choice; ask?: Choice; points?: number; skipped?: number; crs?: "sp" | "ll"; in_site?: number; duplicates?: string[]; first?: [string, number, number]; why?: string };

/** The symbols a point may be drawn as, with what each is called. */
export const SHAPES: [string, string][] = [["circle", "dot"], ["square", "square"], ["triangle", "triangle"], ["diamond", "diamond"], ["cross", "cross"], ["ring", "ring"], ["well", "well"], ["boring", "boring"]];

const n = (v: number) => v.toLocaleString("en-US");
const s = (k: number, one: string, many = one + "s") => `${n(k)} ${k === 1 ? one : many}`;

/** What the dialog says of a table as its choices stand: a line, and whether it is a refusal. */
export function previewLine(p: Preview): { text: string; bad: boolean } {
  if (p.why) return { text: p.why, bad: true };
  const parts = [`${s(p.points ?? 0, "point")} read as ${p.crs === "ll" ? "latitude and longitude" : "State Plane feet"}`];
  if (p.skipped) parts.push(`${s(p.skipped, "row")} without coordinates left out`);
  if (p.in_site !== undefined && p.points !== undefined && p.in_site < p.points) parts.push(`${n(p.in_site)} of ${n(p.points)} on the site`);
  if (p.duplicates?.length) parts.push(`${s(p.duplicates.length, "id")} repeated (${p.duplicates[0]}${p.duplicates.length > 1 ? ", …" : ""})`);
  return { text: parts.join(" · "), bad: false };
}

/** The layers of one's own, as the engine lists them. */
export const ownOf = (engine: Engine): OwnLayer[] => JSON.parse(engine.own_layers()) as OwnLayer[];
export const isOwn = (id: string) => id.startsWith("mywork/own");

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};
const select = (label: string, options: [string, string][], value: string, change: (v: string) => void): HTMLLabelElement => {
  const l = el("label");
  l.append(el("span", "", label));
  const sel = el("select");
  for (const [v, t] of options) { const o = el("option", "", t); o.value = v; sel.append(o); }
  sel.value = value;
  sel.onchange = () => change(sel.value);
  l.append(sel);
  return l;
};

export type Datasets = {
  /** The attributes of every layer of one's own handed to the stream, where they have changed. */
  sync(): void;
  /** The buttons that bring a table in, and work contours out, for the panel. */
  row(): HTMLElement;
  /** A layer of one's own's controls (colour, symbol, colour by, names, take away); null for any other layer. */
  controls(id: string): HTMLElement | null;
  /** Open the dialog on a table's text (what the file picker does). */
  open(text: string, file: string): void;
  /** The dialog's choices, and bringing the table in as they stand: for the harness. */
  dialog(): HTMLElement | null;
};

export function attachDatasets(engine: Engine, stream: Stream, tools: Tools, kick: () => void, contours: () => void): Datasets {
  const given = new Set<string>();
  const enc = new TextEncoder();
  const sync = () => {
    for (const o of ownOf(engine)) {
      if (given.has(o.props)) continue;
      stream.replace(o.props, enc.encode(engine.own_props(o.layer)));
      given.add(o.props);
    }
  };

  let box: HTMLElement | null = null;
  const shut = () => { box?.remove(); box = null; };
  const open = (text: string, file: string) => {
    shut();
    let p = JSON.parse(engine.table_preview(text, "")) as Preview;
    const stem = file.replace(/^.*[\\/]/, "").replace(/\.[^.]+$/, "") || "Table";
    const c: Choice & { name: string; by: string | null } = { name: stem, by: null, ...(p.ask ?? { x: null, y: null, id: null, elev: null, crs: "auto" }) };
    box = el("aside", "glass", "");
    box.id = "dsdialog";
    box.setAttribute("role", "dialog");
    box.setAttribute("aria-label", "A table as a layer");
    const head = el("header");
    head.append(el("b", "", "A table as a layer"), el("span", "what", file.replace(/^.*[\\/]/, "")));
    const x = el("button", "close", "×");
    x.setAttribute("aria-label", "Close");
    x.onclick = shut;
    head.append(x);
    const form = el("div", "form");
    const name = el("input");
    name.value = c.name;
    name.spellcheck = false;
    name.setAttribute("aria-label", "Name");
    name.oninput = () => { c.name = name.value; };
    const nameRow = el("label");
    nameRow.append(el("span", "", "Name"), name);
    const cols = (none: boolean): [string, string][] => [...(none ? [["", "— none —"] as [string, string]] : []), ...p.header.map((h, i): [string, string] => [String(i), h])];
    const line = el("p", "said");
    const peek = el("div", "peek");
    const go = el("button", "go", "Add as a layer");
    const fresh = () => {
      p = JSON.parse(engine.table_preview(text, JSON.stringify(c))) as Preview;
      const said = previewLine(p);
      line.textContent = said.text;
      line.classList.toggle("bad", said.bad);
      go.disabled = said.bad;
      // the first rows, with what each column was taken to be
      const t = el("table");
      const tr = t.createTHead().insertRow();
      p.header.forEach((h, i) => {
        const th = el("th", "", h);
        const role = i === c.x ? "E" : i === c.y ? "N" : i === c.id ? "id" : i === c.elev ? "z" : "";
        if (role) { th.append(el("em", "", role)); th.className = "role"; }
        tr.append(th);
      });
      const body = t.createTBody();
      for (const r of p.rows) { const row = body.insertRow(); p.header.forEach((_, i) => { row.insertCell().textContent = r[i] ?? ""; }); }
      peek.replaceChildren(t);
    };
    const num = (v: string) => (v === "" ? null : Number(v));
    form.append(
      nameRow,
      select("Easting / longitude", cols(false), String(c.x ?? 0), v => { c.x = num(v); fresh(); }),
      select("Northing / latitude", cols(false), String(c.y ?? 0), v => { c.y = num(v); fresh(); }),
      select("Id", cols(true), c.id === null ? "" : String(c.id), v => { c.id = num(v); fresh(); }),
      select("Elevation", cols(true), c.elev === null ? "" : String(c.elev), v => { c.elev = num(v); fresh(); }),
      select("Coordinates", [["auto", "as the numbers say"], ["sp", "State Plane feet (EPSG:6418)"], ["ll", "latitude and longitude (WGS84)"]], c.crs, v => { c.crs = v; fresh(); }),
      select("Colour by", [["", "— one colour —"], ...p.header.map((h): [string, string] => [h, h])], "", v => { c.by = v || null; }),
    );
    const foot = el("footer");
    const cancel = el("button", "", "Cancel");
    cancel.onclick = shut;
    go.onclick = () => {
      const r = JSON.parse(engine.work_add_table(text, file, JSON.stringify(c))) as { layer?: string; rows?: number; skipped?: number; why?: string };
      if (r.why || !r.layer) { line.textContent = r.why ?? "Nothing was made."; line.classList.add("bad"); tools.say(r.why ?? "Nothing was made.", 5000); return; }
      shut();
      tools.touched();
      tools.say(`${c.name.trim() || stem}: ${s(r.rows ?? 0, "row")} as a layer` + (r.skipped ? ` · ${s(r.skipped, "row")} without coordinates left out` : ""), r.skipped ? 5000 : 2600);
      const layer = r.layer;
      const arrive = (tries: number) => { if (engine.fly_to_layer(layer, -1)) kick(); else if (tries > 0) setTimeout(() => arrive(tries - 1), 100); };
      arrive(20);
    };
    foot.append(line, cancel, go);
    box.append(head, form, peek, foot);
    box.addEventListener("keydown", e => {
      if (e.key === "Escape") { shut(); e.stopPropagation(); }
      else if (e.key === "Enter" && (e.target as HTMLElement).tagName !== "BUTTON" && !go.disabled) { go.click(); e.preventDefault(); }
      e.stopPropagation();
    });
    document.body.append(box);
    fresh();
    name.focus();
    name.select();
  };

  const pick = el("input");
  pick.type = "file";
  pick.accept = ".csv,.txt,text/csv";
  pick.hidden = true;
  pick.onchange = () => { const f = pick.files?.[0]; if (f) void f.text().then(t => open(t, f.name)); pick.value = ""; };
  document.body.append(pick);

  const row = (): HTMLElement => {
    const r = el("div", "out file own");
    r.append(el("span", "", "Layers"));
    const table = el("button", "", "Table as a layer…");
    table.title = "A CSV of points as ONE layer of your own: its columns guessed and shown first, a symbol and a colour, coloured by a column, its own table";
    table.onclick = () => pick.click();
    const cont = el("button", "", "Contours…");
    cont.title = "Contours at any interval over the view or one of your areas, kept as a layer of your own";
    cont.onclick = contours;
    r.append(table, cont);
    return r;
  };

  const controls = (id: string): HTMLElement | null => {
    const o = ownOf(engine).find(x => x.layer === id);
    if (!o) return null;
    const box = el("div", "ownctl");
    box.dataset["layer"] = id;
    const restyle = (st: Partial<Style>, name = "") => { if (engine.work_restyle(id, JSON.stringify({ ...o.style, ...st }), name)) tools.touched(); };
    const colour = el("input");
    colour.type = "color";
    colour.value = o.style.color.slice(0, 7);
    colour.title = o.style.by ? "The colour of its symbol where it is not coloured by a column" : "Its colour";
    colour.setAttribute("aria-label", `Colour of ${o.name}`);
    colour.onchange = () => restyle({ color: colour.value });
    box.append(colour);
    if (o.kind === "table") {
      box.append(select("", SHAPES.map(([v, t]) => [v, t]), o.style.shape, v => restyle({ shape: v })));
      box.append(select("by", [["", "one colour"], ...o.columns.map(([c, isNum]): [string, string] => [c, isNum ? `${c} (ramp)` : c])], o.style.by ?? "", v => restyle({ by: v || null })));
      box.append(select("names", [["-", "none"], ["", "its id"], ...o.columns.map(([c]): [string, string] => [c, c])], o.style.labels ? o.style.label_col ?? "" : "-", v => restyle(v === "-" ? { labels: false } : { labels: true, label_col: v || null })));
    } else {
      const named = el("label", "chk");
      const cb = el("input");
      cb.type = "checkbox";
      cb.checked = o.style.labels;
      cb.onchange = () => restyle({ labels: cb.checked });
      named.append(cb, el("span", "", "levels named"));
      box.append(named);
    }
    const x = el("button", "", "Remove");
    x.title = `Take ${o.name} away (one undo brings it back)`;
    x.onclick = () => { if (engine.work_remove_layer(id)) { tools.touched(); tools.say(`${o.name} taken away.`); } };
    box.append(x);
    return box;
  };

  return { sync, row, controls, open, dialog: () => box };
}
