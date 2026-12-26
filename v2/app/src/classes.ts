// A layer's classes, one at a time: put away, brought back, drawn in another
// colour — and remembered.
//
// A layer of the CAD is a group of EA's own layers, a class each (`V-STRM-STRC`,
// `C-TOPO-MAJR` …); the legend under a layer is those classes, and each is a
// button. What is chosen is kept by the class's NAME, not its place in the
// list, so it holds across a pack built again.

export type Stroke = { color: string; width: number; casing?: number; dash?: [number, number] };
export type Symbol = { shape: string; size: number; color: string; outline?: string };
export type Class = { name: string; stroke?: Stroke; fill?: string; point?: Symbol; labelled?: boolean; naming?: { style: string } };
export type Kept = Record<string, { away: string[]; tints: Record<string, string> }>;

const KEY = "sbv2.classes.v1";

/** A class as it is drawn with another colour: the hue changes, a fill keeps how see-through it was. */
export function tinted(c: Class, hex: string | undefined): Class {
  if (!hex || !/^#[0-9a-f]{6}$/i.test(hex)) return c;
  const out: Class = { ...c };
  if (c.stroke) out.stroke = { ...c.stroke, color: hex };
  if (c.fill) {
    // "#rrggbbaa" keeps its aa; "rgba(r, g, b, a)" its a
    const a = /^#[0-9a-f]{8}$/i.test(c.fill) ? c.fill.slice(7) : "";
    const ra = /^rgba\(.*,\s*([\d.]+)\s*\)$/.exec(c.fill)?.[1];
    out.fill = ra !== undefined ? `rgba(${parseInt(hex.slice(1, 3), 16)}, ${parseInt(hex.slice(3, 5), 16)}, ${parseInt(hex.slice(5, 7), 16)}, ${ra})` : hex + a;
  }
  if (c.point) out.point = { ...c.point, color: hex };
  return out;
}

/** The colour a class is drawn in, as `#rrggbb` (what a colour input starts on). */
export function colourOf(c: Class): string {
  const v = c.stroke?.color ?? c.point?.color ?? c.fill ?? "#ffffff";
  if (/^#[0-9a-f]{6}/i.test(v)) return v.slice(0, 7).toLowerCase();
  const m = /^rgba?\((\d+),\s*(\d+),\s*(\d+)/.exec(v);
  return m ? "#" + [m[1], m[2], m[3]].map(n => Number(n).toString(16).padStart(2, "0")).join("") : "#ffffff";
}

/** Whether every word typed is in a layer's name, its heading, its group — or the name of one of its classes. */
export function matches(l: { label: string; sub: string | null; classes: Class[] }, group: string, words: string[]): boolean {
  const hay = `${l.label} ${l.sub ?? ""} ${group} ${l.classes.map(c => c.name).join(" ")}`.toLowerCase();
  return words.every(w => hay.includes(w));
}

/** What is remembered, as it was kept (a broken record is none). */
export function read(text: string | null): Kept {
  try {
    const j = JSON.parse(text ?? "{}") as Record<string, { away?: unknown; tints?: unknown } | null>;
    if (!j || typeof j !== "object" || Array.isArray(j)) return {};
    // (each layer's own record, and each thing in it, as it should be or not at all)
    const out: Kept = {};
    for (const [id, r] of Object.entries(j)) {
      if (!r || typeof r !== "object") continue;
      const away = Array.isArray(r.away) ? r.away.filter((n): n is string => typeof n === "string") : [];
      const tints = r.tints && typeof r.tints === "object" ? Object.fromEntries(Object.entries(r.tints).filter((t): t is [string, string] => typeof t[1] === "string" && /^#[0-9a-f]{6}$/i.test(t[1]))) : {};
      if (away.length || Object.keys(tints).length) out[id] = { away, tints };
    }
    return out;
  } catch { return {}; }
}

/** What to keep for a layer: the names put away and the colours given; nothing when it is all as drawn. */
export function record(classes: Class[], away: number[], tints: [number, string][]): { away: string[]; tints: Record<string, string> } | null {
  const a = away.map(i => classes[i]?.name).filter((n): n is string => !!n);
  const t = Object.fromEntries(tints.flatMap(([i, hex]) => (classes[i]?.name ? [[classes[i]!.name, hex]] : [])));
  return a.length || Object.keys(t).length ? { away: a, tints: t } : null;
}

type Row = { id: string; classes: Class[]; away: number[]; tints: [number, string][] };
type Eng = { set_class(id: string, cls: number, on: boolean, colour: string): boolean };

/** Keep what a layer's classes are now (or forget the layer, when all is as drawn). */
export function remember(l: Row): void {
  try {
    const all = read(localStorage.getItem(KEY)), r = record(l.classes, l.away, l.tints);
    if (r) all[l.id] = r; else delete all[l.id];
    localStorage.setItem(KEY, JSON.stringify(all));
  } catch { /* a browser that keeps nothing still draws */ }
}

/** Put the layers' classes as they were left: once, when the layers are first known. Returns how many classes it changed. */
export function restore(engine: Eng, layers: Row[]): number {
  let n = 0, all: Kept = {};
  try { all = read(localStorage.getItem(KEY)); } catch { return 0; }
  for (const l of layers) {
    const r = all[l.id];
    if (!r) continue;
    l.classes.forEach((c, i) => {
      const off = r.away?.includes(c.name) ?? false, hex = r.tints?.[c.name] ?? "";
      if ((off || hex) && engine.set_class(l.id, i, !off, hex)) n++;
    });
  }
  return n;
}
