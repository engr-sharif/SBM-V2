// A layer's attributes as a table: a row a feature, sorted by any column,
// narrowed by a word, and out as CSV. A row goes to its feature.
//
// The attributes are the pack's own (one chunk a layer, fetched when the table
// is first asked for); nothing here is worked out. The table shares the foot
// of the view with a fence's section: one drawer at a time.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import { tried, tryAgain } from "./load.ts";
import { WRITTEN } from "./metals.ts";

/** Rows drawn at once: a table of fifteen thousand rows is narrowed, not scrolled. */
const MOST = 400;
type Row = Record<string, unknown>;
export type Table = {
  open(layer: string, label: string, props: string): Promise<void>;
  /** A table of rows in hand, one a feature of `layer` in its order: what the user has made, with what each measures and carries. */
  rows(layer: string, label: string, data: Record<string, unknown>[], to?: Goes[]): void;
  close(): void;
  shown(): string | null;
};
/** Where a row goes, for a table whose rows are not one layer's features in order (every sample of every hole). */
export type Goes = { layer: string; label: string; feature: number; name: string };
/** Drawers at the foot of the view take turns: each says when it opens. */
export const DRAWER = "sbv2:drawer";

const text = (v: unknown): string => (v === null || v === undefined ? "" : typeof v === "number" ? (Number.isInteger(v) ? String(v) : String(Math.round(v * 1e6) / 1e6)) : typeof v === "object" ? JSON.stringify(v) : String(v));
const written = (r: Record<string, unknown>, k: string): string | undefined => (r[WRITTEN] as Record<string, string> | undefined)?.[k];
/** A number to sort by: a result not detected at a limit ("<1.2") is just under it. */
const sorts = (v: unknown): number | null => (typeof v === "number" ? v : typeof v === "string" && /^<\d*\.?\d+$/.test(v) ? Number(v.slice(1)) - 1e-9 : null);
const shownAs = (k: string, v: unknown): string => (typeof v !== "number" ? text(v) : /^(lat|lon)/i.test(k) ? v.toFixed(6) : Number.isInteger(v) ? v.toLocaleString("en-US") : v.toLocaleString("en-US", { maximumFractionDigits: 2 }));
const cell = (s: string): string => (/[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s);

export function attachTable(engine: Engine, stream: Stream, kick: () => void, go: (layer: string, label: string, feature: number, name: string, props: string) => void): Table {
  const el = document.createElement("aside");
  el.id = "table";
  el.className = "glass drawer";
  el.hidden = true;
  el.innerHTML = `<header><b></b><span class="what"></span><input type="search" placeholder="Narrow by a word" aria-label="Narrow the rows"><button class="csv" title="The rows shown, in this order, as a table">CSV</button><button class="close" aria-label="Close">×</button></header><div class="rows"></div>`;
  document.body.append(el);
  const [name, what, find, rows] = [el.querySelector<HTMLElement>("b")!, el.querySelector<HTMLElement>(".what")!, el.querySelector<HTMLInputElement>("input")!, el.querySelector<HTMLElement>(".rows")!];

  /** Each opening of the table: one whose rows come after another was opened fills nothing. */
  let turn = 0;
  let cur: { layer: string; label: string; props: string; data: Row[]; cols: string[]; names: string[]; to?: Goes[] | undefined } | null = null;
  let sort: { col: string; down: boolean } | null = null;
  /** The rows as narrowed and sorted: their numbers in the layer. */
  const order = (): number[] => {
    if (!cur) return [];
    const words = find.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const data = cur.data;
    let ix = data.map((_, i) => i);
    if (words.length) ix = ix.filter(i => { const hay = cur!.cols.map(c => text(data[i]![c])).join("\u0001").toLowerCase(); return words.every(w => hay.includes(w)); });
    if (sort) {
      const { col, down } = sort;
      const key = (i: number) => data[i]![col];
      // numbers by size, words by the alphabet (with the numbers inside them: SB-9 before SB-10); nothing last, either way
      const cmp = new Intl.Collator("en-US", { numeric: true, sensitivity: "base" }).compare;
      ix.sort((a, b) => {
        const [x, y] = [key(a), key(b)];
        const [ex, ey] = [x === null || x === undefined || x === "", y === null || y === undefined || y === ""];
        if (ex || ey) return ex === ey ? a - b : ex ? 1 : -1;
        const [p, q] = [sorts(x), sorts(y)], d = p !== null && q !== null ? p - q : cmp(text(x), text(y));
        return (down ? -d : d) || a - b;
      });
    }
    return ix;
  };
  const paint = () => {
    if (!cur) return;
    const c = cur;
    const ix = order();
    const few = ix.slice(0, MOST);
    what.textContent = `${ix.length === c.data.length ? c.data.length.toLocaleString("en-US") : `${ix.length.toLocaleString("en-US")} of ${c.data.length.toLocaleString("en-US")}`} ${c.data.length === 1 ? "row" : "rows"}` + (ix.length > MOST ? ` · the first ${MOST} shown` : "");
    const t = document.createElement("table");
    const head = t.createTHead().insertRow();
    for (const col of c.cols) {
      const th = document.createElement("th");
      th.textContent = col.replace(/_/g, " ");
      th.tabIndex = 0;
      if (c.data.some(r => typeof r[col] === "number")) th.className = "n";
      if (sort?.col === col) th.setAttribute("aria-sort", sort.down ? "descending" : "ascending");
      const flip = () => { sort = sort?.col === col ? (sort.down ? null : { col, down: true }) : { col, down: false }; paint(); };
      th.onclick = flip;
      th.onkeydown = e => { if (e.key === "Enter" || e.key === " ") { flip(); e.preventDefault(); } };
      head.append(th);
    }
    const body = t.createTBody();
    for (const i of few) {
      const tr = body.insertRow();
      tr.dataset["i"] = String(i);
      for (const col of c.cols) {
        const td = tr.insertCell();
        const v = c.data[i]![col];
        td.textContent = written(c.data[i]!, col) ?? shownAs(col, v);
        if (sorts(v) !== null) td.className = "n";
      }
    }
    body.onclick = e => {
      const tr = (e.target as HTMLElement).closest("tr");
      const i = Number(tr?.dataset["i"]);
      if (!tr || !Number.isInteger(i)) return;
      for (const r of body.querySelectorAll("tr.at")) r.classList.remove("at");
      tr.classList.add("at");
      const to = c.to?.[i];
      if (to) go(to.layer, to.label, to.feature, to.name, "");
      else go(c.layer, c.label, i, c.names[i] ?? text(c.data[i]!["id"] ?? c.data[i]!["name"]), c.props);
    };
    rows.replaceChildren(t);
  };

  const close = () => {
    if (el.hidden) return;
    el.hidden = true;
    turn++;
    cur = null;
    rows.replaceChildren();
    document.body.classList.remove("sectioned");
  };
  const open = async (layer: string, label: string, props: string): Promise<void> => {
    const mine = ++turn;
    document.dispatchEvent(new CustomEvent(DRAWER, { detail: "table" }));
    el.hidden = false;
    document.body.classList.add("sectioned");
    name.textContent = label;
    what.textContent = "";
    find.value = "";
    sort = null;
    rows.textContent = "Fetching the table…";
    // (what was shown before is no longer what this is of: its rows do not leave as this one's CSV)
    cur = null;
    const got = await tried(stream.json<Row[]>(props));
    if (mine !== turn) return;
    if (!got.v) { rows.replaceChildren(got.why ? tryAgain("The table did not load", got.why, () => open(layer, label, props)) : "This pack has no table of it."); return; }
    fill(layer, label, props, got.v);
  };
  const fill = (layer: string, label: string, props: string, data: Row[], to?: Goes[]) => {
    // the columns: every attribute any row has, in the order they first appear (the builder's own are left out)
    const cols: string[] = [];
    const seen = new Set<string>();
    for (const r of data) for (const k in r) if (!seen.has(k) && !k.startsWith("_")) { seen.add(k); cols.push(k); }
    cur = { layer, label, props, data, cols, names: to ? [] : JSON.parse(engine.feature_names(layer)) as string[], to };
    paint();
  };
  let typed = 0;
  find.oninput = () => { clearTimeout(typed); typed = window.setTimeout(paint, 120); };
  el.querySelector<HTMLElement>(".close")!.onclick = close;
  el.querySelector<HTMLElement>(".csv")!.onclick = () => {
    if (!cur) return;
    const c = cur;
    const out = [c.cols.map(cell).join(",")].concat(order().map(i => c.cols.map(col => cell(written(c.data[i]!, col)?.replace(/,/g, "") ?? text(c.data[i]![col]))).join(","))).join("\n") + "\n";
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([out], { type: "text/csv" }));
    a.download = `${c.label.replace(/[^\w.-]+/g, "_").replace(/^_+|_+$/g, "") || "table"}.csv`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  };
  document.addEventListener(DRAWER, e => { if ((e as CustomEvent).detail !== "table") close(); });
  // a layer worked out again (the drainage map, for the drains in another state) has rows of its own: what was read
  // of the old one is forgotten, and the table open on it is read again
  document.addEventListener("sbv2:layers-replaced", () => { if (!el.hidden && cur?.props) void open(cur.layer, cur.label, cur.props); });
  addEventListener("keydown", e => { if (e.key === "Escape" && !el.hidden && el.contains(document.activeElement)) { close(); e.stopPropagation(); } }, true);
  void kick;
  const given = (layer: string, label: string, data: Row[], to?: Goes[]) => {
    // the table already open on these rows keeps its sort and what it is narrowed by: the rows under it changed
    const same = !el.hidden && cur?.layer === layer && cur.props === "";
    turn++;
    if (!same) {
      document.dispatchEvent(new CustomEvent(DRAWER, { detail: "table" }));
      el.hidden = false;
      document.body.classList.add("sectioned");
      name.textContent = label;
      find.value = "";
      sort = null;
    }
    fill(layer, label, "", data, to);
  };
  return { open, rows: given, close, shown: () => cur?.layer ?? null };
}
