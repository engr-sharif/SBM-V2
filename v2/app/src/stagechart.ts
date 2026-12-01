// The stage–storage chart of an overtopping analysis, and its table as CSV.
//
// The worker answers a stage table — the water's area and the storage below it
// at each level, from the flat return up past the rim — and where each way out
// is. This draws the two curves a dam engineer reads first against the level
// (storage solid on the right axis, area dashed on the left), the levels the
// survey measured and the two ways out as rules, and a cursor the card's
// slider moves. Nothing here works anything out that the table does not say.

/** A row of the stage table as the worker answers it. */
export type StageRow = { level: number; area_ft2: number; storage_ft3: number; extra: boolean; via: string | null };
/** A level marked on the chart: a way out (`conduit`, `rim`) or a level the survey measured (`survey`). */
export type StageMark = { level: number; name: string; kind: "conduit" | "rim" | "survey" };

const ACRE = 43560;
/** The chart's box: its size and the margins the axes' numbers sit in. */
export const BOX = { w: 300, h: 132, l: 46, r: 40, t: 16, b: 18 };

/** Where the chart puts things: a level across, an area and a storage up. */
export type StageGeom = {
  x(level: number): number;
  ya(area_ac: number): number;
  ys(storage_acft: number): number;
  lo: number; hi: number; aMin: number; aMax: number; sMax: number;
  storage: string; area: string;
};

/** The chart's scales and its two curves; null for a table too short to draw. */
export function stageGeom(stage: StageRow[]): StageGeom | null {
  if (stage.length < 2) return null;
  const { w, h, l, r, t, b } = BOX;
  const [pw, ph] = [w - l - r, h - t - b];
  const lo = stage[0]!.level, hi = stage[stage.length - 1]!.level;
  let aMin = Infinity, aMax = 0, sMax = 0;
  for (const s of stage) {
    aMin = Math.min(aMin, s.area_ft2 / ACRE);
    aMax = Math.max(aMax, s.area_ft2 / ACRE);
    sMax = Math.max(sMax, s.storage_ft3 / ACRE);
  }
  if (!(aMax > 0)) aMax = 1;
  if (!(sMax > 0)) sMax = 1;
  if (!Number.isFinite(aMin) || aMax - aMin < 1e-9) aMin = 0;
  const x = (v: number) => l + (pw * (v - lo)) / (hi - lo || 1);
  const ya = (v: number) => t + ph * (1 - (v - aMin) / (aMax - aMin || 1));
  const ys = (v: number) => t + ph * (1 - v / sMax);
  const path = (y: (s: StageRow) => number) => stage.map((s, i) => `${i ? "L" : "M"}${x(s.level).toFixed(1)} ${y(s).toFixed(1)}`).join("");
  return { x, ya, ys, lo, hi, aMin, aMax, sMax, storage: path(s => ys(s.storage_ft3 / ACRE)), area: path(s => ya(s.area_ft2 / ACRE)) };
}

const n = (v: number, dp: number) => v.toLocaleString("en-US", { minimumFractionDigits: dp, maximumFractionDigits: dp });
const esc = (s: string) => s.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

/** The marks inside the table's range, each where the chart puts it, lowest first. */
export function marksOn(g: StageGeom, marks: StageMark[]): (StageMark & { x: number })[] {
  return marks.filter(m => Number.isFinite(m.level) && m.level >= g.lo - 1e-6 && m.level <= g.hi + 1e-6).sort((a, b) => a.level - b.level).map(m => ({ ...m, x: g.x(m.level) }));
}

/** Which marks are named at their head, and on which of two lines: the rim first, then the way out, then
 *  what the survey measured, each on the first line where no name already placed is within `gap` px of it.
 *  A surveyed level at a way out is that way out (the pipes are at their inverts), so it is left to its rule
 *  and its tooltip, as is any mark both lines are too full for. */
export function labelled<T extends { kind: StageMark["kind"]; x: number; level: number }>(on: T[], gap = 34): (T & { line: number })[] {
  const rank = { rim: 0, conduit: 1, survey: 2 } as const;
  const placed: (T & { line: number })[] = [];
  for (const m of [...on].sort((a, b) => rank[a.kind] - rank[b.kind])) {
    if (m.kind === "survey" && on.some(o => o.kind === "conduit" && Math.abs(o.level - m.level) < 0.05)) continue;
    const line = [0, 1].find(k => placed.every(p => p.line !== k || Math.abs(p.x - m.x) >= gap));
    if (line !== undefined) placed.push({ ...m, line });
  }
  return placed.sort((a, b) => a.x - b.x);
}

/** The chart, as SVG markup; "" for a table too short to draw. The cursor is the `.c` group, hidden until placed. */
export function stageChart(stage: StageRow[], marks: StageMark[], name = "the water"): string {
  const g = stageGeom(stage);
  if (!g) return "";
  const { w, h, l, r, t, b } = BOX;
  const bottom = h - b;
  // the ways out and the surveyed levels as rules up the chart, named at their head; a name too near the one before is left to the rule
  let rules = "";
  const on = marksOn(g, marks);
  for (const m of on) {
    const x = m.x.toFixed(1);
    rules += `<line class="r ${m.kind}" x1="${x}" x2="${x}" y1="${t}" y2="${bottom}"><title>${esc(m.name)} · ${n(m.level, 2)} ft</title></line>`;
  }
  for (const m of labelled(on)) {
    const end = m.x > w - r - 40;
    rules += `<text class="rn ${m.kind}" x="${(m.x + (end ? -2 : 2)).toFixed(1)}" y="${m.line ? t + 9 : t - 4}"${end ? ` text-anchor="end"` : ""}>${esc(m.name)}</text>`;
  }
  // the rows the survey or a way out put in the table, on the storage curve
  const dots = stage.filter(s => s.extra).map(s => `<circle class="d" cx="${g.x(s.level).toFixed(1)}" cy="${g.ys(s.storage_ft3 / ACRE).toFixed(1)}" r="2.2"/>`).join("");
  const label = `Stage–storage of ${name}: ${n(g.lo, 2)} to ${n(g.hi, 2)} ft, up to ${n(g.sMax, 1)} ac-ft and ${n(g.aMax, 1)} ac, ${stage.length} rows`;
  return `<svg viewBox="0 0 ${w} ${h}" role="img" aria-label="${esc(label)}">` +
    `<line class="x" x1="${l}" x2="${w - r}" y1="${t}" y2="${t}"/><line class="x" x1="${l}" x2="${w - r}" y1="${bottom}" y2="${bottom}"/>` +
    rules +
    `<path class="ar" d="${g.area}"/><path class="st" d="${g.storage}"/>${dots}` +
    `<text x="${l - 3}" y="${t + 8}" text-anchor="end">${n(g.aMax, 1)}</text><text x="${l - 3}" y="${bottom}" text-anchor="end">${n(g.aMin, 1)} ac</text>` +
    `<text x="${w - r + 3}" y="${t + 8}">${n(g.sMax, 0)}</text><text x="${w - r + 3}" y="${bottom}">ac-ft</text>` +
    `<text x="${l}" y="${h - 4}">${n(g.lo, 1)}</text><text x="${w - r}" y="${h - 4}" text-anchor="end">${n(g.hi, 1)} ft</text>` +
    `<g class="c" visibility="hidden"><line y1="${t}" y2="${bottom}"/><circle r="3"/></g></svg>`;
}

/** Where the cursor stands for the slider's row: across at its level, on the storage curve. */
export function cursorAt(stage: StageRow[], row: StageRow): { x: number; y: number } | null {
  const g = stageGeom(stage);
  return g ? { x: g.x(row.level), y: g.ys(row.storage_ft3 / ACRE) } : null;
}

/** The stage table as CSV: a row a level, with what is at that level named. */
export function stageCsv(stage: StageRow[], marks: StageMark[], name: string, note: string): string {
  const q = (s: string) => (/[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s);
  const at = (v: number) => marks.filter(m => Math.abs(m.level - v) < 0.005).map(m => m.name);
  const rows = stage.map(s => [n(s.level, 2).replace(/,/g, ""), (s.area_ft2 / ACRE).toFixed(3), (s.storage_ft3 / ACRE).toFixed(3), Math.round(s.area_ft2), Math.round(s.storage_ft3), s.extra ? "yes" : "", q(s.via ?? ""), q(at(s.level).join("; "))].join(","));
  // and every level marked, whether or not a row of the table is at it (the rim spill lies between two)
  const levels = [...marks].sort((a, b) => a.level - b.level).map(m => `${q(m.name)},${n(m.level, 2).replace(/,/g, "")}`);
  return [[q(name), "stage-storage", q(note)].join(","), "", "level_ft,area_ac,storage_acft,area_ft2,storage_ft3,exact_row,leaving_through,marks", ...rows, "", "level,level_ft", ...levels].join("\n") + "\n";
}
