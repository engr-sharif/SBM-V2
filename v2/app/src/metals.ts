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

// ---- soil by depth: every sample of every hole, as its source wrote it --------
//
// The holes' tables (`m/holes`, `m/ea`) are the investigation's own and EA's: a
// sample is its interval, its name, its date and one string of results, a word a
// metal in the order of `symbols` — "9900" a result, "1.2U" not detected at a
// limit of 1.2, "3.1J+" a qualified one, "-" nothing reported — and its field
// duplicate's, where one was taken. A number is shown with the digits it was
// written with. A non-detect is "<" its limit and is over no level, however high
// the limit was; how many limits were is said where they are counted.

/** Top and base in feet, the sample's name, its date, its results, and its field duplicate's. */
export type SoilSample = [number, number, string, string, string, string?];
export type SoilTable = { units: string; symbols: string[]; levels: Record<string, Record<string, number>>; source: string; records: Record<string, SoilSample[]> };

export const METAL_NAMES: Record<string, string> = { Hg: "mercury", As: "arsenic", Sb: "antimony", Tl: "thallium", Pb: "lead", Cu: "copper", Zn: "zinc", Cr: "chromium", Ni: "nickel", Co: "cobalt", Cd: "cadmium", Se: "selenium", Ag: "silver", Ba: "barium", Be: "beryllium", V: "vanadium", Mn: "manganese", Fe: "iron", Al: "aluminum", Ca: "calcium", Mg: "magnesium", K: "potassium", Na: "sodium", Li: "lithium", Mo: "molybdenum", B: "boron" };

/** What a word says: the value (or the limit it was not detected at), its qualifier, and its digits as written. */
export type Word = { v: number; q: string; under: boolean; digits: string };
export function readWord(w: string | undefined): Word | null {
  const m = /^(\d*\.?\d+)(U|UJ|J|J\+|J-)?$/.exec(w ?? "");
  return m ? { v: Number(m[1]), q: m[2] ?? "", under: (m[2] ?? "").startsWith("U"), digits: m[1]! } : null;
}

/** Digits as they were written, with the thousands set apart. */
export const grouped = (digits: string): string => { const [a, b] = digits.split("."); return a!.replace(/\B(?=(\d{3})+$)/g, ",") + (b === undefined ? "" : `.${b}`); };
/** A word as it is read: "2,200", "<0.1". */
export const wordSaid = (w: Word): string => `${w.under ? "<" : ""}${grouped(w.digits)}`;
const depthSaid = (ft: number): string => String(+ft.toFixed(2));
export const spanSaid = (top: number, base: number): string => `${depthSaid(top)}–${depthSaid(base)} ft`;

/** The level a result is over; a non-detect is over none. */
export const wordLevel = (levels: SoilTable["levels"], sym: string, w: Word | null): "" | "rod" | "pmb" => (!w || w.under ? "" : level(levels as Levels, sym, w.v));

/** A hole's samples as a card shows them: an interval a row, a field duplicate under its sample, the screened metals first and the rest behind a disclosure. `at`: the depth being pointed at, whose samples are marked. */
export function soilHtml(id: string, rows: SoilSample[], t: SoilTable, at?: number): string {
  if (!rows.length) return "";
  const words = rows.map(r => r[4].split(" "));
  const has = t.symbols.filter((_, i) => words.some(w => readWord(w[i])));
  const lead = has.filter(k => LEAD.includes(k) || k === "Pb"), rest = has.filter(k => !lead.includes(k));
  const cells = (row: string, ks: string[]) => {
    const w = row.split(" ");
    return ks.map(k => {
      const r = readWord(w[t.symbols.indexOf(k)]), over = wordLevel(t.levels, k, r);
      return `<td class="v mono${over ? ` lm${over}` : ""}${r?.under ? " nd" : ""}">${r ? wordSaid(r) + (r.q ? `<sup>${esc(r.q)}</sup>` : "") : "—"}</td>`;
    }).join("");
  };
  const table = (ks: string[]) =>
    `<div class="dspopwrap"><table class="dspop lmtab"><tr><th>ft</th>${ks.map(k => `<th title="${esc(METAL_NAMES[k] ?? k)}">${k}</th>`).join("")}</tr>` +
    rows.map(r => {
      const here = at !== undefined && r[0] <= at && at < r[1];
      return `<tr${here ? ` class="at"` : ""} title="${esc(r[2])} · ${esc(r[3])}"><td class="k mono">${depthSaid(r[0])}–${depthSaid(r[1])}</td>${cells(r[4], ks)}</tr>` + (r[5] ? `<tr class="dup" title="The field duplicate of ${esc(r[2])}"><td class="k">dup.</td>${cells(r[5], ks)}</tr>` : "");
    }).join("") + `</table></div>`;
  const dups = rows.filter(r => r[5]).length;
  const levels = Object.entries(t.levels).map(([n, l]) => `<span class="lm${n.toLowerCase().replace(/\W+/g, "")}">${esc(n)}</span> ${LEAD.filter(k => l[k] !== undefined).map(k => `${k} ${l[k]}`).join(" · ")}`);
  return (
    `<div class="lmsec" data-lab="${esc(id)}"><div class="lmhead">Lab metals by depth<span class="mut"> · ${rows.length} sample${rows.length === 1 ? "" : "s"}${dups ? ` · ${dups} with a field duplicate` : ""}</span></div>` +
    table(lead) +
    (rest.length ? `<details class="lmmore"><summary>${rest.length} more metals</summary>${table(rest)}</details>` : "") +
    `<div class="lmkey">${esc(t.units)} · ${levels.join("<br>")}<br>&lt; not detected at that limit</div>` +
    `<div class="lmline mut">${esc(t.source)}</div></div>`
  );
}

/** A metal asked for in a few typed words, and what is left of them: "SB-24 mercury". Null when no word is a metal, or nothing else was typed.
 *  (A symbol counts only as the last word: "as" and "co" begin other words.) */
export function metalAsked(words: string[]): { metal: string; rest: string[] } | null {
  if (words.length < 2) return null;
  for (let i = 0; i < words.length; i++) {
    const w = words[i]!.toLowerCase();
    const hit = Object.entries(METAL_NAMES).find(([sym, name]) => (w.length >= 4 && name.startsWith(w)) || w === name || (i === words.length - 1 && w === sym.toLowerCase()));
    if (hit) return { metal: hit[0], rest: words.filter((_, k) => k !== i) };
  }
  return null;
}

/** The highest result of a metal down a hole, with where it was; null where it was never found. */
export function highest(rows: SoilSample[], metal: number): { word: Word; sample: SoilSample } | null {
  let best: { word: Word; sample: SoilSample } | null = null;
  for (const s of rows) {
    const w = readWord(s[4].split(" ")[metal]);
    if (w && !w.under && (!best || w.v > best.word.v)) best = { word: w, sample: s };
  }
  return best;
}

/** A laboratory's number is shown in a table, and leaves it, with the digits it was written with ("6.0", "0.036"): a row that has such has them beside it, by column. */
export const WRITTEN = "_written";

/** Every sample as rows of a table: the hole, the interval, the sample, then each metal and its qualifier — `first` before the rest. A duplicate is a row of its own and says so. */
export function soilRows(t: SoilTable, holes: { name: string; of: string }[], first: string): { row: Record<string, unknown>; hole: number }[] {
  const order = [first, ...t.symbols.filter(k => k !== first)].filter(k => t.symbols.includes(k));
  return holes.flatMap((h, hole) => (t.records[h.name] ?? []).flatMap(s => ([[s[4], ""], [s[5], "field duplicate"]] as const).filter(x => x[0]).map(([words, kind]) => {
    const w = words!.split(" "), written: Record<string, string> = {}, row: Record<string, unknown> = { hole: h.name, from_ft: s[0], to_ft: s[1], sample: s[2], kind: kind || "sample", date: s[3], of: h.of };
    for (const k of order) {
      const r = readWord(w[t.symbols.indexOf(k)]);
      row[`${k} (${t.units})`] = !r ? null : r.under ? `<${r.digits}` : r.v;
      if (r) written[`${k} (${t.units})`] = wordSaid(r);
      row[`${k} q`] = r?.q ?? null;
    }
    row[WRITTEN] = written;
    return { row, hole };
  })));
}
