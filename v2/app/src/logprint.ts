// A boring's log as the printed sheet: the appendix the team hands out.
//
// One Letter page per 43 ft of hole at one inch to five feet, the header block
// repeated on every page with "page 2 of 3", the column headings drawn again at
// the top of every page, the class legend once on the last page of the
// document, and a foot on each page. Black on white, with the class tints and
// the USCS patterns kept.
//
// A port of the current app's printed sheet (js/borewin.js sheetHtml, which
// printSheet hands to the report engine's preview unchanged), and its output
// is the reference: the same pages, the same header text and the same drawing
// through the same column renderer. It is PURE — holes and options in, strings
// out, nothing read from a page or a global.
//
// The page height is arithmetic, not a taste: Letter is 11 in, at 0.35 in
// margins 10.3 in of it prints, the header block is about 1.15 in, so 9.1 in is
// left for the drawing, and at 96 px to the inch and five feet to the inch
// (19.2 px a foot) that is 43 ft plus the 30 px heading strip and a 10 px foot.
// The drawing is 720 px wide, which is exactly 7.5 in at 96 dpi, and it is
// given that width rather than the paper's, so the scale printed is the scale
// stated. Change any of these numbers and redo the division.
//
// What the current app takes from elsewhere in the app comes in through the
// options: the hole's waste area (a baked dataset), the lidar ground at the
// hole (the analysis DEM), the watermark's words, and the date. Nothing is
// invented when an option is left out: the header says the waste area is not
// assigned, prints no lidar difference and the foot carries no mark, exactly as
// the current app does in a build without those parts.

import { classColor, classWord, column, fmt, type Hole } from "./borelog.ts";

/** Feet of hole on one printed page at one inch to five feet. */
export const PAGE_FT = 43;
/** The browser's own pixels to the inch. */
const DPI = 96;
/** The drawing's width: 7.5 in at 96 dpi. */
export const PAGE_W = 720;

export type PrintOpts = {
  /** The depth axis leads (the current app's only sheet) or the elevation one.
   *  The current app always prints by depth; "elev" draws the same pages with
   *  the elevation axis leading and is not something it can be compared with. */
  datum?: "depth" | "elev";
  /** What the header and the foot print as the date, YYYY-MM-DD. Left out, it
   *  is today's date in UTC, as the current app prints it. */
  date?: string;
  /** A hole's waste area: the current app reads it off the baked dataset of
   *  the 2025 borings ("Waste area"). */
  area?: (id: string) => string | null | undefined;
  /** The lidar ground at the hole, ft NAVD88: the current app asks the
   *  analysis DEM and prints the difference from the surveyed ground. */
  lidar?: (id: string) => number | null | undefined;
  /** The watermark's words, printed in the foot of every page. */
  mark?: string;
};

/** One printed page of one hole: the depth range it draws, the drawing as a
 *  standalone svg, and the header block above it (with the flags line). */
export type Page = { from: number; to: number; svg: string; header: string };

// ---- formatting, as the current app formats ---------------------------------

const fmt0 = (v: number | null | undefined): string =>
  v == null || isNaN(v) ? "—" : Math.round(v).toLocaleString("en-US");
const ESC: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const esc = (s: unknown): string => String(s).replace(/[&<>"']/g, c => ESC[c] ?? c);
const today = (): string => new Date().toISOString().slice(0, 10);

// ---- the print stylesheet ---------------------------------------------------

/** The sheet's own stylesheet, character for character the current app's: a
 *  Letter page at 0.35 in margins, a page break after every page but the last,
 *  and the drawing held at 720 px — never width:100%, or the drawing prints at
 *  whatever the paper happens to be. */
export const PRINT_CSS = `
    @page { size: letter portrait; margin: 0.35in; }
    *{box-sizing:border-box}
    body{margin:0;background:#fff;color:#111;font:11px/1.45 "Helvetica Neue",Helvetica,Arial,sans-serif;
      -webkit-print-color-adjust:exact;print-color-adjust:exact}
    .pg{width:720px;margin:0 auto 18px;padding:0 0 8px;page-break-after:always;position:relative}
    .pg:last-child{page-break-after:auto}
    .hd{border:1.3px solid #111;margin-bottom:8px}
    .hd .r1{display:flex;border-bottom:1px solid #111}
    .hd .who{padding:4px 9px;flex:1}
    .hd .who h1{font-size:14px;margin:0;font-weight:700;letter-spacing:.02em;line-height:1.2}
    .hd .who .sub{font-size:9.5px;color:#444;line-height:1.3}
    .hd .pgno{padding:4px 9px;border-left:1px solid #111;min-width:1.15in;text-align:right;
      font-size:9.5px;line-height:1.3}
    .hd .grid{display:flex;flex-wrap:wrap;font-size:9.5px}
    .hd .grid div{padding:1px 8px;border-right:1px solid #ccc;border-top:1px solid #eee;min-width:118px}
    .hd .grid span{color:#666;display:block;font-size:8px;text-transform:uppercase;letter-spacing:.05em;
      line-height:1.3}
    .hd .grid b{font-family:ui-monospace,Consolas,monospace;font-size:10px;line-height:1.3}
    .flags{border:1px solid #b00;color:#b00;padding:1px 8px;font-size:9.5px;margin:0 0 5px}
    /* 720 px = 7.5 in at the browser's 96 dpi, so 19.2 px/ft prints at exactly
       1 in = 5 ft. Do NOT put width:100% on it — the drawing would print at
       whatever the paper happened to be, and a log sheet at "about" a scale is
       a picture rather than a log sheet. */
    svg{display:block;width:720px;height:auto}
    .lg{display:flex;flex-wrap:wrap;gap:10px;font-size:9.5px;margin-top:8px;border-top:1px solid #111;padding-top:6px}
    .lg i{display:inline-block;width:11px;height:11px;border:1px solid #111;vertical-align:-1px;margin-right:3px}
    .ft{position:absolute;bottom:-2px;right:0;font-size:8.5px;color:#666}
    .ft2{position:absolute;bottom:-2px;left:0;font-size:8.5px;color:#666}
  `;

// ---- the pages --------------------------------------------------------------

/** The depth ranges of a hole's pages: 43 ft each, the last one ending at the
 *  hole's depth. A hole recorded with no depth still gets one page, [0, 0]. */
export function pageRanges(h: Hole): [number, number][] {
  const out: [number, number][] = [];
  const n = Math.max(1, Math.ceil((h.depth || 1) / PAGE_FT));
  for (let i = 0; i < n; i++) out.push([i * PAGE_FT, Math.min(h.depth, (i + 1) * PAGE_FT)]);
  return out;
}

/** The header block of one page: the title block (the hole, its waste area,
 *  the page number, the scale, the date), the twelve facts in the order the
 *  log window's strip reads them, and a line naming the contact statements'
 *  disagreements when there are any. */
export function headerHtml(h: Hole, page: number, pages: number, opts: PrintOpts = {}): string {
  // the payload may carry a null where the type says a number; the current
  // app tests for that, and so does this
  const elev = h.elev as number | null, lat = h.lat as number | null, lon = h.lon as number | null;
  const z = opts.lidar ? opts.lidar(h.id) : null;
  const d = elev != null && z != null && isFinite(z) ? z - elev : null;
  const c = h.contacts, w = h.water;
  const nc = c.native_contact as number | null;
  const m0 = (h.methods || [])[0];
  const date = opts.date ?? today();
  const area = opts.area ? opts.area(h.id) : null;
  const f = (k: string, v: string): string => `<div><span>${esc(k)}</span><b>${v}</b></div>`;
  return `<div class="hd">
      <div class="r1">
        <div class="who"><h1>Boring ${esc(h.id)}</h1>
          <div class="sub">SBMM OU1 — Sulphur Bank Mercury Mine · ${esc(area || "waste area not assigned")}
            · 2025 geotechnical investigation</div></div>
        <div class="pgno">page ${page} of ${pages}<br>1&Prime; = 5&prime;<br>${date}</div>
      </div>
      <div class="grid">
        ${/* a line of eight spaces, where the current app keeps a comment */ ""}
        ${f("Ground elev", fmt(elev, 1) + " ft" + (d != null ? " (Δ lidar " + (d > 0 ? "+" : "") + fmt(d, 1) + ")" : ""))}
        ${f("Native contact", nc == null ? "not stated" : fmt(nc, 1) + " ft")}
        ${f("Bedrock", c.bedrock_top == null ? "not reached" : fmt(c.bedrock_top, 1) + " ft")}
        ${f("Groundwater", w && w.encountered && w.depth != null
            ? fmt(w.depth, 1) + " ft" + (w.perched ? " perched" : "") : "not encountered")}
        ${f("Total depth", fmt(h.depth, 1) + " ft")}
        ${f("Base elev", elev != null ? fmt(elev - h.depth, 1) + " ft" : "—")}
        ${f("E / N", fmt0(h.x) + ", " + fmt0(h.y))}
        ${f("Lat / long", lat != null && lon != null ? lat.toFixed(6) + ", " + lon.toFixed(6) : "—")}
        ${f("Drilled", (h.date_start || "—") + (h.date_end && h.date_end !== h.date_start ? "–" + h.date_end : ""))}
        ${f("Method", esc(h.method_words || "—"))}
        ${f("Logged / checked", esc((h.logger || "—") + (h.checked_by ? " · " + h.checked_by : "")))}
        ${f("Driller", esc([m0?.driller, m0?.contractor].filter(Boolean).join(" · ") || "—"))}
      </div></div>
      ${(c.flags || []).length ? `<div class="flags">${esc(c.flags.join(" · "))} — not reconciled</div>` : ""}`;
}

/** The class legend, printed once, on the last page of the document. */
export function legendHtml(): string {
  const cls = ["waste", "native", "bedrock", "unknown"];
  return `<div class="lg">`
    + cls.map(k => `<span><i style="background:${classColor(k)}"></i>${esc(classWord(k))}</span>`).join("")
    + `<span><i style="background:${classColor("contact")}"></i>native contact (logger's remark)</span>`
    + `<span><i style="background:#55C1FF"></i>groundwater</span>`
    + `<span>USCS pattern per ASTM D2488 · tint = logged class</span>`
    + `<span>N = SPT blows/ft · PP tsf · pH rule at 4</span>`
    + `</div>`;
}

/** One page's drawing: the sheet tier of the column renderer at 19.2 px a
 *  foot, 720 px wide, in print colours, with its headings in a 30 px top
 *  margin and a 10 px foot. */
function pageSvg(h: Hole, from: number, to: number, opts: PrintOpts): string {
  const elev = h.elev as number | null;
  const byElev = opts.datum === "elev" && elev != null;
  const r = column(h, {
    tier: "sheet", ppf: DPI / 5, w: PAGE_W, print: true, headings: true,
    ...(byElev ? { datum: "elev" as const, zTop: elev - from, zBot: elev - to } : { top: from, bot: to }),
    padTop: 30, padBot: 10,
  });
  return `<svg viewBox="0 0 ${r.w} ${r.h}" width="${r.w}" height="${r.h}"`
    + ` xmlns="http://www.w3.org/2000/svg"><style>text{font-family:ui-monospace,Consolas,monospace}</style>`
    + r.defs + r.g + `</svg>`;
}

/** The pages of one hole, as the current app lays them out. */
export function pagesOf(hole: Hole, opts: PrintOpts = {}): Page[] {
  const rs = pageRanges(hole);
  return rs.map(([from, to], i) => ({ from, to, svg: pageSvg(hole, from, to, opts), header: headerHtml(hole, i + 1, rs.length, opts) }));
}

/** A whole printable document for one or many holes, in the order given: a
 *  full HTML string with its own stylesheet, character for character what the
 *  current app hands to its print preview. */
export function printHtml(holes: Hole[], opts: PrintOpts = {}): string {
  const date = opts.date ?? today();
  const o: PrintOpts = { ...opts, date };
  const mark = opts.mark ?? "";
  const all = holes.map(h => pagesOf(h, o));
  const total = all.reduce((s, p) => s + p.length, 0);
  let k = 0;
  const pages: string[] = [];
  for (const pgs of all) for (const p of pgs) {
    k++;
    pages.push(`<div class="pg">${p.header}`
      + p.svg
      + (k === total ? legendHtml() : "")
      + `<div class="ft2">Jacobs · SBMM OU1 · Task 2.1.5 · ${date}</div>`
      + `<div class="ft">${esc(mark)}</div></div>`);
  }
  const first = holes[0];
  const title = holes.length === 1 && first ? `Boring log ${first.id}` : `Boring logs — ${holes.length} holes`;
  return `<!doctype html><html><head><meta charset="utf-8"><title>${esc(title)} — SBMM OU1</title>`
    + `<style>${PRINT_CSS}</style></head><body>${pages.join("")}</body></html>`;
}

/** "Print area": every hole in the same waste area as this one, in payload
 *  order; a hole with no waste area prints alone. */
export function areaHoles(holes: Hole[], id: string, area: (id: string) => string | null | undefined): Hole[] {
  const a = area(id);
  const self = holes.filter(h => h.id === id);
  if (!a) return self;
  return holes.filter(h => (area(h.id) || "not assigned") === a);
}
