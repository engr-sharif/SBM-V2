// A hole's laboratory metals as the columns of its log take them: a stretch a
// sample, its value, and it as it was written. A non-detect is its limit and is
// marked so; a field duplicate is not a second sample.

import type { Assay } from "./logdraw.ts";
import { METAL_NAMES, readWord, wordSaid, type HoleMetals, type MetalsTable, type SoilTable } from "./metals.ts";

/** The metals a log has columns for, the first first: the mercury the mine was for, and arsenic. */
export const SHOWN = ["Hg", "As", "Sb", "Tl"];

/** What a table of samples has of a hole, a metal each; none where the hole is not in it. */
export function assaysOf(t: SoilTable | MetalsTable<HoleMetals> | null | undefined, id: string): Assay[] {
  const r = t?.records[id];
  if (!t || !r) return [];
  const lev = t.levels as Record<string, Record<string, number> | undefined>;
  return SHOWN.flatMap(sym => {
    const k = Array.isArray(r) ? (t as SoilTable).symbols.indexOf(sym) : 0;
    const samples = Array.isArray(r)
      ? (k < 0 ? [] : r.flatMap(s => { const w = readWord(s[4].split(" ")[k]); return w ? [{ top: s[0], base: s[1], v: w.v, under: w.under, said: wordSaid(w) }] : []; }))
      : r.intervals.flatMap(i => { const v = i.m[sym]; return v == null ? [] : [{ top: i.top, base: i.base, v, under: false, said: v.toLocaleString("en-US") }]; });
    if (!samples.length) return [];
    const [rod, pmb] = [lev["ROD"]?.[sym], lev["PMB"]?.[sym]];
    return [{ sym, name: METAL_NAMES[sym] ?? sym, unit: "mg/kg", ...(rod === undefined ? {} : { rod }), ...(pmb === undefined ? {} : { pmb }), samples: samples.sort((a, b) => a.top - b.top) }];
  });
}
