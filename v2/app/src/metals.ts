// The laboratory's metals, as the current app shows them (js/labmetals.js):
// for a boring or a test pit, an interval a row with the four screened metals
// first and the rest behind a disclosure; for a sample location, the validated
// result with its qualifiers, the deep and organic-matter results where they
// were taken, a depth profile, and what it exceeds.
//
// No page in it: records in, HTML strings out — the SAME strings the current
// app makes, which test/metals.test.mjs holds it to for every record.
//
// Two rules that are easy to get wrong. A non-detect shows its detection limit
// ("<1.5", with its qualifier), never a blank and never zero. And a sample's
// "exceeds" lists are the laboratory table's own, not worked out again here:
// the table counts a non-detect whose detection limit is above the level.

export type Levels = { ROD?: Record<string, number>; PMB?: Record<string, number> };
type Values = Record<string, number | null | undefined>;
type Marks = Record<string, string | undefined>;
export type Interval = { top: number; base: number; clp?: string; m: Values };
export type HoleMetals = { kind: string; src?: string; intervals: Interval[] };
export type SampleMetals = {
  src: string;
  depth?: string;
  date?: string;
  validated?: boolean;
  m: Values;
  q?: Marks;
  dl?: Values;
  deep?: { m: Values; q?: Marks };
  profile?: { depth: string | number; m: Values; q?: Marks }[];
  om?: { Hg: number | null; q?: string; effect?: string };
  rod?: string[];
  pmb?: string[];
  note?: string;
};
/** A table as the pack carries it: the screening levels travel with the records they screen. */
export type MetalsTable<R> = { units: string; levels: Levels; records: Record<string, R> };

/** The order metals are shown in; the first four are the ones the site screens. */
export const ORDER = ["Hg", "As", "Sb", "Tl", "Pb", "Cu", "Zn", "Cr", "Ni", "Co", "Cd", "Se", "Ag", "Ba", "Be", "V", "Mn", "Fe", "Al", "Ca", "Mg", "K", "Na"];
export const LEAD = ["Hg", "As", "Sb", "Tl"];

const esc = (s: unknown): string => String(s == null ? "" : s).replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

/** A concentration as it is written: whole above a thousand, a decimal above ten, two figures below. */
export function fmtV(v: number | null | undefined): string {
  if (v == null) return "—";
  const a = Math.abs(v);
  return a >= 1000 ? Math.round(v).toLocaleString("en-US") : a >= 10 ? (+v.toFixed(1)).toString() : (+v.toPrecision(2)).toString();
}

/** "rod" above the ROD cleanup level, "pmb" above the PMB level, "" below. Only the four screened metals have a level. */
export function level(levels: Levels, sym: string, v: number | null | undefined): "" | "rod" | "pmb" {
  if (v == null) return "";
  const rod = levels.ROD?.[sym];
  if (rod != null && v > rod) return "rod";
  const pmb = levels.PMB?.[sym];
  if (pmb != null && v > pmb) return "pmb";
  return "";
}

function cell(levels: Levels, sym: string, v: number | null | undefined, q?: string, dl?: number | null): string {
  const c = level(levels, sym, v);
  const txt = v == null && dl != null ? "<" + fmtV(dl) : fmtV(v);
  return `<td class="v mono${c ? " lm" + c : ""}">${txt}${q ? `<sup>${esc(q)}</sup>` : ""}</td>`;
}

function cols(rows: Values[]): string[] {
  const seen = new Set<string>();
  for (const r of rows) for (const k in r) if (r[k] != null) seen.add(k);
  return ORDER.filter(k => seen.has(k));
}

function legend(levels: Levels): string {
  const bits: string[] = [];
  if (levels.ROD) bits.push(`<span class="lmrod">ROD</span> ${LEAD.map(k => k + " " + levels.ROD![k]).join(" · ")}`);
  if (levels.PMB) bits.push(`<span class="lmpmb">PMB</span> ${LEAD.map(k => k + " " + levels.PMB![k]).join(" · ")}`);
  return `<div class="lmkey">mg/kg · ${bits.join(" · ")}</div>`;
}

/** The highest of one metal down a hole, or null where it was not measured. */
export function maxOf(h: HoleMetals, sym: string): number | null {
  let m: number | null = null;
  for (const iv of h.intervals) {
    const v = iv.m[sym];
    if (v != null && (m == null || v > m)) m = v;
  }
  return m;
}

/** One table for a hole: an interval a row, the screened metals (and lead) first, every other metal behind a disclosure. "" for a hole with no interval. */
export function holeHtml(id: string, h: HoleMetals, levels: Levels): string {
  if (!h.intervals.length) return "";
  const rows = h.intervals;
  const all = cols(rows.map(r => r.m));
  const lead = all.filter(k => LEAD.includes(k) || k === "Pb");
  const rest = all.filter(k => !lead.includes(k));
  const table = (ks: string[]) =>
    `<div class="dspopwrap"><table class="dspop lmtab"><tr><th>ft</th>` +
    ks.map(k => `<th>${k}</th>`).join("") +
    `</tr>` +
    rows.map(r => `<tr><td class="k mono">${fmtV(r.top)}–${fmtV(r.base)}</td>` + ks.map(k => cell(levels, k, r.m[k])).join("") + `</tr>`).join("") +
    `</table></div>`;
  return (
    `<div class="lmsec" data-lab="${esc(id)}"><div class="lmhead">Lab metals by depth` +
    `<span class="mut"> · ${rows.length} interval${rows.length === 1 ? "" : "s"}</span></div>` +
    table(lead) +
    (rest.length ? `<details class="lmmore"><summary>${rest.length} more metals</summary>${table(rest)}</details>` : "") +
    legend(levels) +
    `</div>`
  );
}

/** A sample location: the validated four with their qualifiers, the deep and organic-matter results, a depth profile, what it exceeds, and the rest. */
export function sampleHtml(id: string, s: SampleMetals, levels: Levels): string {
  const lead = LEAD.filter(k => s.m[k] != null || s.dl?.[k] != null || s.deep?.m[k] != null);
  let rows =
    `<tr><td class="k">${esc(s.depth && /deep/i.test(s.depth) ? "shallow" : s.depth || "result")}</td>` +
    lead.map(k => cell(levels, k, s.m[k], s.q?.[k], s.dl?.[k])).join("") +
    `</tr>`;
  if (s.deep) rows += `<tr><td class="k">deep</td>` + lead.map(k => cell(levels, k, s.deep!.m[k], s.deep!.q?.[k])).join("") + `</tr>`;
  for (const p of s.profile ?? []) rows += `<tr><td class="k mono">${esc(p.depth)} ft</td>` + lead.map(k => cell(levels, k, p.m[k], p.q?.[k])).join("") + `</tr>`;
  let h =
    `<div class="lmsec" data-lab="${esc(id)}"><div class="lmhead">${esc(s.src)}` +
    (s.date ? `<span class="mut"> · ${esc(s.date)}</span>` : "") +
    (s.validated ? `<span class="mut"> · validated</span>` : "") +
    `</div>` +
    `<div class="dspopwrap"><table class="dspop lmtab"><tr><th></th>${lead.map(k => `<th>${k}</th>`).join("")}</tr>${rows}</table></div>`;
  const ex: string[] = [];
  if (s.rod?.length) ex.push(`<span class="lmrod">ROD</span> ${esc(s.rod.join(", "))}`);
  if (s.pmb?.length) ex.push(`<span class="lmpmb">PMB</span> ${esc(s.pmb.join(", "))}`);
  if (ex.length) h += `<div class="lmex" data-rod="${esc((s.rod ?? []).join(","))}">exceeds · ${ex.join(" · ")}</div>`;
  if (s.om) h += `<div class="lmline">Hg with organics ${fmtV(s.om.Hg)}${s.om.q ? `<sup>${esc(s.om.q)}</sup>` : ""} mg/kg` + (s.om.effect ? ` · ${esc(s.om.effect)}` : "") + `</div>`;
  const rest = ORDER.filter(k => !LEAD.includes(k) && s.m[k] != null);
  if (rest.length)
    h +=
      `<details class="lmmore"><summary>${rest.length} more metals</summary><div class="dspopwrap"><table class="dspop lmtab">` +
      rest.map(k => `<tr><td class="k">${k}</td>${cell(levels, k, s.m[k], s.q?.[k], s.dl?.[k])}</tr>`).join("") +
      `</table></div></details>`;
  if (s.note) h += `<div class="lmline mut">${esc(s.note)}</div>`;
  return h + legend(levels) + `</div>`;
}
