// The 2025 boring logs, one hole at a time: what the payload holds of a hole,
// the rows its card says, what each stratum is, and its tables as CSV. The
// drawing of it is logdraw.ts's.
//
// A port of the current app's own reading of a log, and its output is the
// reference: the same rows, the same words and the same numbers.
// It is PURE — a hole of the payload in, strings and plain data out, nothing
// read from a page or a global — so it runs in node as it is.
//
// Nothing here reconciles the two contact statements. The logger's remark
// leads, the strata's reading is said beside it where the two differ, and
// each flag is named.

// ---- the payload ---------------------------------------------------------

export type Cls = "waste" | "native" | "bedrock" | "unknown";

/** One drilling method over a depth range (hand auger, sonic). */
export type Method = {
  top: number | null;
  base: number | null;
  method: string | null;
  logger: string;
  driller: string | null;
  contractor: string | null;
  equipment: string | null;
  start: string | null;
  end: string | null;
};

/** One logged unit. A primary row is a stratum; the others are changes inside it. */
export type Stratum = {
  top: number;
  base: number;
  type: string | null;
  cls: Cls;
  uscs: string | null;
  legend: string | null;
  name: string | null;
  desc: string;
  moisture: string | null;
  plasticity: string | null;
  primary: boolean;
  /** the class was carried down from the unit above */
  cls_inherited?: boolean;
};

export type Note = { depth: number; text: string };

/** One SPT drive. `blows_6in` for a full drive, `blows` and `pen_in` for a refusal. */
export type Spt = {
  top: number;
  base: number;
  ref: string;
  n_text: string | null;
  n: number | null;
  refusal: boolean;
  rec_pct: number | null;
  rec_in: number | null;
  blows_6in?: number[];
  blows?: number;
  pen_in?: number;
};

/** A pocket-penetrometer reading. */
export type Pen = { depth: number; tsf: number };

/** A lab or field value the logger wrote down, at a depth. */
export type Test = {
  key: string;
  value: number;
  unit: string | null;
  depth: number;
  interval?: [number, number];
  method?: string;
};

export type Water = {
  depth: number | null;
  encountered: boolean;
  perched: boolean;
  when: string | null;
  event: string | null;
  note: string | null;
};

export type Casing = { top: number | null; base: number | null; diam_in: number | null; note: string | null };

/** The class profile: the log reduced to waste / native / bedrock bands. */
export type Band = { top: number; base: number; cls: Cls };

/** The two contact statements and what they disagree about. */
export type Contacts = {
  waste_base_strata: number;
  native_top_strata: number | null;
  bedrock_top: number | null;
  waste_thickness_strata: number;
  waste_layered_below_native: boolean;
  native_remark: number;
  native_remarks_all: number[];
  native_contact: number;
  source: string;
  flags: string[];
};

export type Hole = {
  id: string;
  /** the surveyed coordinate, EPSG:6418 US survey feet */
  x: number;
  y: number;
  /** where the logging export plots it (a constant offset from x, y) */
  og_xy: [number, number];
  /** surveyed ground elevation, ft NAVD88 */
  elev: number;
  /** total depth drilled, ft below ground */
  depth: number;
  lat: number;
  lon: number;
  date_start: string;
  date_end: string;
  checked_by: string;
  type: string;
  methods: Method[];
  strata: Stratum[];
  notes: Note[];
  spt: Spt[];
  pen: Pen[];
  tests: Test[];
  water: Water | null;
  casing: Casing[];
  logger: string;
  method_words: string;
  profile: Band[];
  contacts: Contacts;
  strata_base: number;
};

// ---- the palette -----------------------------------------------------------

/** The class colours: the stylesheet's --bl-waste, --bl-native, --bl-rock,
 *  --bl-unknown and --bl-contact. One palette for the strip, the 3D stick and
 *  the legend. */
export const PALETTE: Readonly<Record<string, string>> = {
  waste: "#E0733F", native: "#7FC77A", bedrock: "#9B8BD6",
  unknown: "#6C7F8A", contact: "#FFD34D",
};

export function classColor(cls: string): string {
  return PALETTE[cls] ?? "#6C7F8A";
}

const CLASS_WORD: Record<string, string> = {
  waste: "mine waste", native: "native soil", bedrock: "bedrock", unknown: "not classed",
};

// ---- formatting, as the current app formats --------------------------------

/** A number to d decimals with thousands separators; a dash for no number. */
export function fmt(v: number | null | undefined, d = 1): string {
  return v == null || isNaN(v) ? "—"
    : v.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d });
}

/** The two statements differ by more than a hundredth of a foot. */
export const differs = (a: number | null | undefined, b: number | null | undefined): boolean =>
  a != null && b != null && Math.abs(a - b) > 0.01;

// ---- the card --------------------------------------------------------------

/** The rows a log's card opens on, in the card's order and words. */
export function summary(h: Hole): [string, string][] {
  const c = h.contacts, w = h.water;
  const m0 = h.methods[0];
  const rows: [string, string][] = [];
  rows.push(["Native contact", c.native_contact == null ? "not stated"
    : `${fmt(c.native_contact, 1)} ft · ${c.source === "remark" ? "logger's remark" : "from the strata"}`]);
  if (c.waste_base_strata != null)
    rows.push(["Waste base — strata", `${fmt(c.waste_base_strata, 1)} ft`
      + (c.waste_thickness_strata != null ? ` · ${fmt(c.waste_thickness_strata, 1)} ft of waste` : "")]);
  rows.push(["Bedrock", c.bedrock_top == null ? "not reached" : `${fmt(c.bedrock_top, 1)} ft`]);
  rows.push(["Groundwater", w && w.encountered && w.depth != null
    ? `${fmt(w.depth, 1)} ft bgs${w.perched ? " · perched" : ""}${w.event ? " · " + w.event.toLowerCase() : ""}`
    : (w ? "not encountered" : "not recorded")]);
  rows.push(["Total depth", `${fmt(h.depth, 1)} ft`
    + (h.elev != null ? ` · base ${fmt(h.elev - h.depth, 1)} ft` : "")]);
  if (h.elev != null) rows.push(["Ground elevation", `${fmt(h.elev, 1)} ft`]);
  rows.push(["Drilled", `${h.date_start || "—"}${h.date_end && h.date_end !== h.date_start ? " to " + h.date_end : ""}`
    + ` · ${h.method_words || "—"}`]);
  rows.push(["Logged by", `${h.logger || "—"}${h.checked_by ? " · checked " + h.checked_by : ""}`]);
  if (m0 && (m0.driller || m0.contractor))
    rows.push(["Driller", [m0.driller, m0.contractor, m0.equipment].filter(Boolean).join(" · ")]);
  if (c.flags.length) rows.push(["Flags", c.flags.join(" · ")]);
  return rows;
}

/** The three lines a boring's popup leads with, before its attribute table. */
export function lead(h: Hole): string[] {
  const c = h.contacts;
  const bits: string[] = [];
  if (c.native_contact != null)
    bits.push(`native contact ${fmt(c.native_contact, 1)} ft (${c.source === "remark" ? "logger's remark" : "from strata"})`);
  if (c.waste_thickness_strata != null)
    bits.push(`${fmt(c.waste_thickness_strata, 1)} ft of waste logged`);
  const w = h.water;
  bits.push(w && w.encountered && w.depth != null
    ? `groundwater ${fmt(w.depth, 1)} ft bgs${w.perched ? " (perched)" : ""}`
    : "groundwater not encountered");
  return bits;
}

// ---- CSV -----------------------------------------------------------------------

// One long table with a `table` column (strata / spt / pen / tests) rather than
// four files: a hole's log is one thing.
const q = (v: string | number | null | undefined): string =>
  v == null || v === "" ? "" : `"${String(v).replace(/"/g, '""')}"`;

/** The hole's four tables as one CSV. */
export function logCsv(h: Hole): string {
  let out = "table,hole,top_ft,base_ft,depth_ft,key,value,unit,text\n";
  for (const s of h.strata)
    out += `strata,${q(h.id)},${s.top},${s.base},,${q(s.uscs)},,,${q((s.primary ? "" : "[sub-unit] ") + (s.desc || s.name || ""))}\n`;
  for (const s of h.spt)
    out += `spt,${q(h.id)},${s.top},${s.base},,${q(s.ref)},${s.n == null ? "" : s.n},${q("blows/ft")},`
      + `${q((s.n_text || "") + (s.refusal ? " refusal" : "") + (s.rec_pct != null ? ", rec " + s.rec_pct + "%" : "")
            + (s.blows_6in ? ", " + s.blows_6in.join("-") : ""))}\n`;
  for (const p of h.pen)
    out += `pen,${q(h.id)},,,${p.depth},PP,${p.tsf},tsf,\n`;
  for (const t of h.tests)
    out += `tests,${q(h.id)},${t.interval ? t.interval[0] : ""},${t.interval ? t.interval[1] : ""},`
      + `${t.depth == null ? "" : t.depth},${q(t.key)},${t.value},${q(t.unit)},${q(t.method)}\n`;
  return out;
}

// ---- what a stratum is ---------------------------------------------------------

/** The class word a key or a legend prints. */
export const classWord = (c: string): string => CLASS_WORD[c] ?? c;

/** The pattern family of one stratum, from its USCS symbol and its type. */
export function famOf(s: Pick<Stratum, "uscs" | "desc" | "name" | "legend" | "cls" | "type">): string {
  const u = String(s.uscs || "").toUpperCase().replace(/\s+/g, "");
  const words = String(s.desc || "") + " " + String(s.name || "") + " " + String(s.legend || "");
  if (s.cls === "bedrock" || s.type === "Rock" || /^(BEDROCK|ROCK)$/.test(u))
    return /MUDSTONE|SHALE|CLAYSTONE/i.test(words) ? "rockmd" : "rock";
  if (!u || u === "BEDROCK") return "none";
  const toks = u.split(/[-/]/).filter(Boolean);
  const a = toks[0] || "", p = a[0], q2 = a[1];
  if (p === "G" || p === "S") {
    const coarse = p === "G" ? "gravel" : "sand";
    let f: string | null = (q2 === "M" || q2 === "C") ? q2 : null;
    if (!f) for (const t of toks.slice(1)) { if (t[1] === "M" || t[1] === "C") { f = t[1]; break; } }
    return f ? coarse + "+" + f : coarse;
  }
  // a fines-only symbol: the second letter is the plasticity, MH and CH denser
  if (p === "M" || p === "C") return q2 === "H" ? p + "H" : p;
  if (p === "O" || p === "P") return "org";
  return "none";
}
/** A USCS symbol, or an em dash: the payload carries the word "Bedrock" where
 *  a hole logged rock, and a word is wider than the column at every tier. */
export function uscsSymbol(u: string | null | undefined): string {
  const t = String(u == null ? "" : u).trim().toUpperCase();
  return /^[A-Z]{1,2}([-/][A-Z]{1,2})?$/.test(t) ? t : "—";
}
