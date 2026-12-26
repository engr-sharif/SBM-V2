// A boring's log as a sheet: the window that shows it at a scale.
//
// The card's strip is the quick look — 300 px wide, the whole hole in it. The
// sheet is the log as it is read: one inch to five feet (or ten, or twenty),
// the graphic log, every stratum's description in words, the drives, the
// readings and the lab values each in its own column, the headings held still
// above while the log scrolls under them.
//
// Compare stands two to six holes on ONE elevation datum — the highest ground
// at the top — with the horizons joined across: two logs read side by side at
// their own zeros say nothing about which contact is which. The drawing is a
// pure function (`compareSvg`), tested in node.
//
// Nothing here is kept: a log is a chunk of the pack fetched when its hole is
// asked for, and the drawings are made from it each time.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import { classColor, column, columnSvg, fmt, headingBand, lead, logCsv, type Hole } from "./borelog.ts";
import { printHtml } from "./logprint.ts";
import { listOf, tried, tryAgain } from "./load.ts";

/** Feet to an inch a sheet can be drawn at (96 px to the inch). */
export const SCALES = [5, 10, 20] as const;
/** The most holes compared at once, and the fewest. */
export const MOST = 6;
/** The narrowest a sheet is drawn: under this the description has no room, and the window scrolls across it. */
const NARROWEST = 560;

const esc = (s: string): string => s.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
const whole = (v: number): string => Math.round(v).toLocaleString("en-US");

/** A horizon of a log that can be followed from hole to hole: its depth in a hole, or null where it was not met. */
type Horizon = { key: string; label: string; ink: string; dash: string | null; at: (h: Hole) => number | null };
const HORIZONS: Horizon[] = [
  { key: "native", label: "native contact", ink: classColor("contact"), dash: null, at: h => h.contacts.native_contact ?? null },
  { key: "rock", label: "top of bedrock", ink: classColor("bedrock"), dash: "6 3", at: h => h.contacts.bedrock_top ?? null },
  { key: "water", label: "water level", ink: "#55C1FF", dash: "4 2", at: h => (h.water && h.water.encountered && h.water.depth != null ? h.water.depth : null) },
];

export type Compared = {
  svg: string; w: number; h: number;
  /** The elevation at the top of every column, and feet per pixel down them. */
  zTop: number; zBot: number; ppf: number;
  /** The scale it is drawn at, as it says in its own foot: feet to an inch (96 px to the inch). */
  ft_per_in: number;
  /** Where each column's collar is drawn, and each horizon line between two holes that both met it. */
  collars: { id: string; x: number; y: number }[];
  links: { key: string; from: string; to: string }[];
};

/** Holes side by side on one elevation datum, in the order given. `ppf` is the scale asked for; `room` is the
 *  height there is to draw in, when the whole set is to be seen at once (the scale is then the ceiling). */
export function compareSvg(holes: Hole[], opts: { ppf: number; room?: number }): Compared {
  // (the foot is three lines: how far apart two neighbours are, what the lines are, and the scale it is drawn at)
  const CW = 92, GAP = 78, PADL = 46, PADT = 40, FOOT = 54;
  // a column's own drawing begins this far in (its class band), and its middle is here
  const IN = 18, MID = (IN + CW - 2) / 2;
  const zTop = Math.max(...holes.map(h => h.elev)) + 2;
  const zBot = Math.min(...holes.map(h => h.elev - (h.depth || h.strata_base || 1))) - 2;
  const span = Math.max(1, zTop - zBot);
  const ppf = opts.room ? Math.min(opts.ppf, Math.max(0.6, (opts.room - PADT - FOOT) / span)) : opts.ppf;
  const H = Math.ceil(PADT + span * ppf + FOOT);
  // (never narrower than its own foot's words)
  const W = Math.max(PADL + holes.length * CW + (holes.length - 1) * GAP + 56, 420);
  const yOf = (z: number) => PADT + (zTop - z) * ppf;
  const parts: string[] = [], defs: string[] = [];
  // the one elevation axis, on the left, ruled across every column
  const step = ppf >= 6 ? 5 : ppf >= 2 ? 10 : 25;
  for (let z = Math.ceil(zBot / step) * step; z <= zTop; z += step) {
    const y = yOf(z).toFixed(1);
    parts.push(`<line x1="${PADL - 6}" y1="${y}" x2="${W - 8}" y2="${y}" stroke="rgba(44,59,69,.45)" stroke-width=".6"/>`);
    parts.push(`<text x="${PADL - 9}" y="${(yOf(z) + 3.5).toFixed(1)}" fill="#6C7F8A" font-size="10" text-anchor="end">${whole(z)}</text>`);
  }
  // the columns: the shared top of the window is what places each collar (a hole's own ground falls where the
  // datum says), so nothing per hole is added to it
  const cols = holes.map((h, i) => {
    const x = PADL + i * (CW + GAP);
    const r = column(h, { tier: "stick", w: CW, ppf, datum: "elev", zTop, zBot, padTop: PADT, axes: false });
    defs.push(r.defs);
    return { h, x, r };
  });
  // the horizons joined from hole to hole, under the columns; and how far apart the two holes are
  const links: Compared["links"] = [];
  for (let i = 0; i + 1 < cols.length; i++) {
    const [a, b] = [cols[i]!, cols[i + 1]!];
    for (const hz of HORIZONS) {
      const [da, db] = [hz.at(a.h), hz.at(b.h)];
      if (da == null || db == null) continue;
      links.push({ key: hz.key, from: a.h.id, to: b.h.id });
      parts.push(`<line class="lk-${hz.key}" x1="${a.x + CW}" y1="${yOf(a.h.elev - da).toFixed(1)}" x2="${b.x + IN}" y2="${yOf(b.h.elev - db).toFixed(1)}" stroke="${hz.ink}" stroke-width="1.3"${hz.dash ? ` stroke-dasharray="${hz.dash}"` : ""}><title>${hz.label}: ${fmt(a.h.elev - da, 1)} ft at ${esc(a.h.id)}, ${fmt(b.h.elev - db, 1)} ft at ${esc(b.h.id)}</title></line>`);
    }
    const apart = Math.hypot(b.h.x - a.h.x, b.h.y - a.h.y);
    parts.push(`<text class="apart" x="${(a.x + CW + (GAP + IN) / 2).toFixed(1)}" y="${H - 38}" fill="#8FA3AE" font-size="10" text-anchor="middle">${whole(apart)} ft</text>`);
  }
  const collars = cols.map(c => ({ id: c.h.id, x: c.x, y: yOf(c.h.elev) }));
  for (const c of cols) {
    parts.push(`<g transform="translate(${c.x},0)">${c.r.g}</g>`);
    // (a name and the line under it: eleven pixels a line, the two never closer)
    parts.push(`<text class="who" data-hole="${esc(c.h.id)}" x="${c.x + MID}" y="13" fill="#E6EDF1" font-size="11" font-weight="600" text-anchor="middle">${esc(c.h.id)}</text>`);
    parts.push(`<text x="${c.x + MID}" y="27" fill="#8FA3AE" font-size="10" text-anchor="middle">${fmt(c.h.elev, 1)} ft · ${fmt(c.h.depth, 0)} deep</text>`);
  }
  // what the lines are, along the foot
  let kx = PADL;
  for (const hz of HORIZONS.filter(z => links.some(l => l.key === z.key))) {
    parts.push(`<line x1="${kx}" y1="${H - 25.5}" x2="${kx + 18}" y2="${H - 25.5}" stroke="${hz.ink}" stroke-width="1.3"${hz.dash ? ` stroke-dasharray="${hz.dash}"` : ""}/>`);
    parts.push(`<text x="${kx + 22}" y="${H - 22}" fill="#8FA3AE" font-size="10">${hz.label}</text>`);
    kx += 34 + hz.label.length * 6.2;
  }
  // the scale it is drawn at, said in the drawing: whatever was asked for, this is what a ruler on it reads
  const ft_per_in = 96 / ppf;
  parts.push(`<text class="scale" x="${PADL}" y="${H - 7}" fill="#8FA3AE" font-size="10">1 in = ${scaleSaid(ft_per_in)} ft · elevations ft NAVD88 · one datum</text>`);
  const svg = `<svg class="blcmp" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="${holes.map(h => esc(h.id)).join(", ")} on one elevation datum">`
    + `<style>text{font-family:"SF Mono",ui-monospace,Consolas,Menlo,monospace}</style>${[...new Set(defs)].join("")}${parts.join("")}</svg>`;
  return { svg, w: W, h: H, zTop, zBot, ppf, ft_per_in, collars, links };
}
/** Feet to an inch as it is said: whole feet from ten up, a tenth of a foot under. */
export const scaleSaid = (ft: number): string => (ft >= 9.95 ? String(Math.round(ft)) : (Math.round(ft * 10) / 10).toString());

/** The holes nearest one, itself first: what Compare opens on. */
export function nearest(of: string, all: { id: string; x: number; y: number }[], n: number): string[] {
  const me = all.find(h => h.id === of);
  if (!me) return [];
  return [...all].sort((a, b) => Math.hypot(a.x - me.x, a.y - me.y) - Math.hypot(b.x - me.x, b.y - me.y)).slice(0, n).map(h => h.id);
}

export type LogSheet = {
  /** Open a hole's log; `prefix` is the pack key its layer's logs are under, `layer` the layer it is a feature of. */
  open(layer: string, prefix: string, id: string): Promise<void>;
  close(): void;
  /** What is shown, for a test: the hole, the view, the scale and the holes compared. */
  said(): { open: boolean; hole: string; view: "log" | "compare"; ft_per_in: number; datum: "depth" | "elev"; compared: string[] };
  /** The open hole's printed sheet, as the document the Print button prints ("" with none open). */
  printed(): string;
};

export function attachLogSheet(engine: Engine, stream: Stream, kick: () => void): LogSheet {
  const el = document.createElement("aside");
  el.id = "logsheet";
  el.className = "glass";
  el.hidden = true;
  el.setAttribute("aria-label", "Boring log");
  el.innerHTML =
    `<header><b></b><span class="what"></span>`
    + `<span class="tabs" role="tablist"><button data-v="log" role="tab">Log</button><button data-v="compare" role="tab" title="Two to six holes on one elevation datum">Compare</button></span>`
    + `<label>Scale <select class="sc" title="Feet of hole to an inch of sheet"></select></label>`
    + `<label class="dt">By <select class="dm" title="Depth below ground, or elevation"><option value="depth">depth</option><option value="elev">elevation</option></select></label>`
    + `<button class="csv" title="The strata, the drives, the readings, the lab values, the notes and the water record of this hole, as one table">CSV</button>`
    + `<button class="print" title="This hole's log as a printed sheet at one inch to five feet, on Letter pages (Print, or save as PDF)">Print</button>`
    + `<button class="close" aria-label="Close">×</button></header>`
    + `<p class="lead"></p><div class="pick"></div><div class="heads"></div><div class="body" tabindex="0"></div>`;
  document.body.append(el);
  const q = <T extends HTMLElement>(s: string) => el.querySelector<T>(s)!;
  const [name, what, leadP, pick, heads, body] = [q("b"), q(".what"), q(".lead"), q(".pick"), q(".heads"), q(".body")];
  const [sc, dm] = [q<HTMLSelectElement>(".sc"), q<HTMLSelectElement>(".dm")];
  /** The scales offered: a log's are the sheet's; a comparison is also fitted to the window, at whatever scale that is. */
  const offer = (fit: boolean, value: number) => {
    sc.replaceChildren(...(fit ? [new Option("to fit", "0")] : []), ...SCALES.map(v => new Option(`1 in = ${v} ft`, String(v))));
    sc.value = String(value);
  };
  offer(false, SCALES[0]);

  /** `cmpFt` is the scale a comparison is drawn at, feet to an inch; 0 is fitted to the window. */
  let st: { layer: string; prefix: string; hole: Hole; view: "log" | "compare"; ft: number; cmpFt: number; datum: "depth" | "elev"; cmp: string[]; turn: number } | null = null;
  /** Every hole of the layer and where it is: what Compare chooses from. */
  const places = (layer: string): { id: string; x: number; y: number }[] => {
    const names = JSON.parse(engine.feature_names(layer)) as string[], xy = engine.feature_points(layer);
    return names.map((id, i) => ({ id, x: xy[i * 2]!, y: xy[i * 2 + 1]! })).filter(p => Number.isFinite(p.x));
  };

  const paint = async (): Promise<void> => {
    const s = st;
    if (!s) return;
    const turn = ++s.turn;
    const ppf = 96 / s.ft;
    name.textContent = s.hole.id;
    for (const b of el.querySelectorAll<HTMLButtonElement>(".tabs button")) b.setAttribute("aria-selected", String(b.dataset["v"] === s.view));
    el.dataset["view"] = s.view;
    q<HTMLElement>(".dt").hidden = s.view !== "log";
    offer(s.view === "compare", s.view === "compare" ? s.cmpFt : s.ft);
    if (s.view === "log") {
      what.textContent = `boring log · 1 in = ${s.ft} ft`;
      leadP.textContent = [...lead(s.hole), ...(s.hole.contacts.flags.length ? [s.hole.contacts.flags.join(" · ")] : [])].join("  ·  ");
      pick.replaceChildren();
      const w = Math.max(NARROWEST, Math.floor(body.clientWidth - 18));
      heads.innerHTML = headingBand(w, { datum: s.datum }).svg;
      // the headings are drawn once, above: the log keeps their margin and does not draw them again
      body.innerHTML = columnSvg(s.hole, { tier: "sheet", w, ppf, datum: s.datum, headings: false, padTop: 30 });
      heads.scrollLeft = body.scrollLeft;
      return;
    }
    // compare: this hole and those chosen with it
    const all = places(s.layer);
    if (s.cmp.length < 2) s.cmp = nearest(s.hole.id, all, Math.min(4, all.length));
    const got = await Promise.all(s.cmp.map(id => tried(stream.json<Hole>(s.prefix + id))));
    if (turn !== s.turn || s !== st) return;
    const holes = got.map(g => g.v).filter((h): h is Hole => !!h);
    const lost = s.cmp.filter((_, i) => got[i]!.why), why = got.find(g => g.why)?.why ?? "";
    what.textContent = `${holes.length} holes on one elevation datum`;
    leadP.textContent = "";
    heads.replaceChildren();
    // the holes compared, each taken away with its ×; and one more by name
    pick.replaceChildren();
    for (const h of holes) {
      const chip = document.createElement("span");
      chip.className = "chip";
      chip.textContent = h.id;
      const x = document.createElement("button");
      x.textContent = "×";
      x.title = `Take ${h.id} out`;
      x.disabled = holes.length <= 2;
      x.onclick = () => { s.cmp = s.cmp.filter(id => id !== h.id); void paint(); };
      chip.append(x);
      pick.append(chip);
    }
    // a hole asked for whose log did not come is said, not left out of the row as if it had not been asked for
    if (lost.length) pick.append(tryAgain(`${listOf(lost)}: ${lost.length === 1 ? "its log" : "their logs"} did not load`, why, () => paint()));
    if (holes.length < MOST) {
      const add = document.createElement("select");
      add.title = `Stand another hole beside them (${MOST} at most)`;
      add.append(new Option("add a hole…", ""));
      const me = all.find(p => p.id === s.hole.id);
      const rest = all.filter(p => !s.cmp.includes(p.id)).sort((a, b) => (me ? Math.hypot(a.x - me.x, a.y - me.y) - Math.hypot(b.x - me.x, b.y - me.y) : a.id.localeCompare(b.id)));
      for (const p of rest) add.append(new Option(me ? `${p.id} · ${whole(Math.hypot(p.x - me.x, p.y - me.y))} ft` : p.id, p.id));
      add.onchange = () => { if (add.value) { s.cmp.push(add.value); void paint(); } };
      pick.append(add);
    }
    if (holes.length < 2) { body.textContent = "Compare stands two to six logs on one elevation datum."; return; }
    // fitted to the window (no larger than the sheet's largest scale), or at the scale chosen and scrolled; either
    // way the scale said — here, in the list and in the drawing's own foot — is the scale it is drawn at
    const c = s.cmpFt ? compareSvg(holes, { ppf: 96 / s.cmpFt }) : compareSvg(holes, { ppf: 96 / SCALES[0], room: Math.max(260, body.clientHeight - 12) });
    body.innerHTML = c.svg;
    what.textContent = `${holes.length} holes on one elevation datum · 1 in = ${scaleSaid(c.ft_per_in)} ft`;
    if (!s.cmpFt) sc.options[0]!.textContent = `to fit · 1 in = ${scaleSaid(c.ft_per_in)} ft`;
    // a hole's name opens its own log
    for (const t of body.querySelectorAll<SVGTextElement>("text.who")) {
      t.style.cursor = "pointer";
      t.addEventListener("click", () => { const h = holes.find(x => x.id === t.dataset["hole"]); if (h) { s.hole = h; s.view = "log"; void paint(); } });
    }
  };

  /** Each asking for a log: one that comes after another was asked for, or after the sheet was put away, opens nothing. */
  let opening = 0;
  const api: LogSheet = {
    async open(layer, prefix, id) {
      const mine = ++opening;
      const got = await tried(stream.json<Hole>(prefix + id)), h = got.v;
      if (mine !== opening) return;
      if (!h) {
        // the sheet opens all the same, to say what it could not and to ask again
        st = null;
        el.hidden = false;
        document.body.classList.add("logsheeted");
        name.textContent = id;
        what.textContent = "boring log";
        leadP.textContent = "";
        pick.replaceChildren();
        heads.replaceChildren();
        body.replaceChildren(got.why ? tryAgain("The log did not load", got.why, () => api.open(layer, prefix, id)) : "This hole has no log.");
        return;
      }
      st = { layer, prefix, hole: h, view: "log", ft: st?.ft ?? SCALES[0], cmpFt: st?.cmpFt ?? 0, datum: st?.datum ?? "depth", cmp: [], turn: 0 };
      dm.value = st.datum;
      el.hidden = false;
      document.body.classList.add("logsheeted");
      body.scrollTop = 0;
      await paint();
      kick();
    },
    close() {
      opening++;
      if (el.hidden) return;
      el.hidden = true;
      document.body.classList.remove("logsheeted");
      st = null;
      kick();
    },
    printed: () => sheetDoc(),
    said: () => ({ open: !el.hidden, hole: st?.hole.id ?? "", view: st?.view ?? "log", ft_per_in: st?.ft ?? SCALES[0], datum: st?.datum ?? "depth", compared: st?.view === "compare" ? [...st.cmp] : [] }),
  };

  q<HTMLButtonElement>(".close").onclick = () => api.close();
  for (const b of el.querySelectorAll<HTMLButtonElement>(".tabs button")) b.onclick = () => { if (st) { st.view = b.dataset["v"] === "compare" ? "compare" : "log"; body.scrollTop = 0; void paint(); } };
  sc.onchange = () => { if (!st) return; if (st.view === "compare") st.cmpFt = Number(sc.value) || 0; else st.ft = Number(sc.value) || SCALES[0]; void paint(); };
  dm.onchange = () => { if (st) { st.datum = dm.value === "elev" ? "elev" : "depth"; void paint(); } };
  q<HTMLButtonElement>(".csv").onclick = () => {
    if (!st) return;
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([logCsv(st.hole)], { type: "text/csv" }));
    a.download = `${st.hole.id}_log.csv`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  };
  /** The open hole's log as a document to print: the current app's sheet, page for page. */
  const sheetDoc = (): string => {
    if (!st) return "";
    const lidar = (id: string) => { const z = id === st!.hole.id ? engine.ground_at(st!.hole.x, st!.hole.y) : NaN; return Number.isFinite(z) ? z : undefined; };
    return printHtml([st.hole], { lidar });
  };
  q<HTMLButtonElement>(".print").onclick = () => {
    const doc = sheetDoc();
    if (!doc) return;
    // printed from a frame of its own: no window to be blocked, and the page behind is not what prints
    const frame = document.createElement("iframe");
    frame.setAttribute("aria-hidden", "true");
    frame.style.cssText = "position:fixed;right:0;bottom:0;width:0;height:0;border:0;visibility:hidden";
    frame.onload = () => {
      const w = frame.contentWindow;
      if (!w) return;
      w.onafterprint = () => frame.remove();
      w.focus();
      w.print();
      // a browser that tells nothing of the print being done: the frame goes with the next sheet, or the page
      setTimeout(() => frame.remove(), 120_000);
    };
    frame.srcdoc = doc;
    document.body.append(frame);
  };
  // the headings follow the log sideways; the sheet is drawn again when the window's width changes
  body.addEventListener("scroll", () => { heads.scrollLeft = body.scrollLeft; });
  let wide = 0;
  new ResizeObserver(() => { const w = body.clientWidth; if (!el.hidden && Math.abs(w - wide) > 8) { wide = w; void paint(); } }).observe(body);
  // Escape closes the front-most thing, and this is in front while it is open
  document.addEventListener("keydown", e => { if (e.key === "Escape" && !el.hidden && !(e.target instanceof HTMLInputElement)) { api.close(); e.stopPropagation(); } }, true);
  return api;
}
