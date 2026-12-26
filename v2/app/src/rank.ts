// What a few typed letters mean, of everything that can be found or done.
//
// Pure (test/rank.test.mjs). A command answers to its name, to the short names
// AutoCAD gives it, and to the words of its line; a place to its name. An exact
// short name is always first — "o" is Offset whatever else has an o in it —
// then what begins with what was typed, then what has each word begin a word,
// then what holds the letters in order.

export type Item = { name: string; /** Short names: exact, or as they are typed. */ short?: string[]; /** Words it also answers to. */ words?: string; /** Raises it among equals. */ lift?: number };

const fold = (s: string): string => s.toLowerCase().normalize("NFKD").replace(/[\u0300-\u036f]/g, "");
const parts = (s: string): string[] => fold(s).split(/[^a-z0-9.]+/).filter(Boolean);
/** "sb9" and "SB-9" are the same hole, and "mw 5" is "MW-05": letters and numbers apart, a number without its noughts. */
const bare = (s: string): string => (fold(s).match(/[a-z]+|\d+/g) ?? []).map(p => p.replace(/^0+(?=\d)/, "")).join("-");
const tight = (s: string): string => fold(s).replace(/[^a-z0-9]/g, "");

/** How well an item answers what was typed: 0 for not at all. */
export function score(typed: string, it: Item): number {
  const q = fold(typed).trim();
  if (!q) return 1 + (it.lift ?? 0);
  const name = fold(it.name), short = (it.short ?? []).map(fold), lift = it.lift ?? 0;
  if (short.includes(q)) return 1000 + lift;
  if (name === q) return 950 + lift;
  if (/\d/.test(q) && /[a-z]/.test(q) && bare(q) === bare(name)) {
    // (SB-9 and SB-09 are two holes on this site: the one with the noughts as they were typed comes first)
    return (tight(q) === tight(name) ? 945 : 940) + lift;
  }
  // (the shorter of two names that begin alike is the likelier)
  const near = Math.max(0, 40 - (name.length - q.length));
  if (name.startsWith(q)) return 800 + near + lift;
  if (short.some(s => q.length >= 2 && s.startsWith(q))) return 700 + lift;
  const asked = parts(q), own = parts(it.name), more = parts(it.words ?? "");
  if (asked.length && asked.every(a => own.some(w => w.startsWith(a)))) return 600 + near + lift;
  if (asked.length && asked.every(a => own.some(w => w.startsWith(a)) || more.some(w => w.startsWith(a)))) return 450 + near + lift;
  if (q.length >= 3 && name.includes(q)) return 350 + near + lift;
  if (q.length >= 3 && !q.includes(" ")) {
    let at = 0;
    for (const c of q) { at = name.indexOf(c, at) + 1; if (!at) return 0; }
    // letters in order only count where they begin at a word and are most of it: "decunits" is not everything with those letters
    if (own.some(w => w[0] === q[0]) && q.length * 3 >= name.length) return 100 + near + lift;
  }
  return 0;
}

/** The best of them, best first; equals stay in the order they came. */
export function best<T extends Item>(typed: string, items: readonly T[], most: number): T[] {
  return items.map((it, i) => ({ it, i, s: score(typed, it) })).filter(r => r.s > 0).sort((a, b) => b.s - a.s || a.i - b.i).slice(0, most).map(r => r.it);
}
