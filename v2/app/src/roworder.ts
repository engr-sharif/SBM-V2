// The order the rows under one heading are listed in — and, once somebody has
// ordered them, the order they are drawn in: the top row over the rest, as
// every drawing program has it.
//
// As shipped a heading's layers are listed the way the pack declares them and
// drawn the way they were judged to read best, which is not the same thing;
// so a heading nobody has touched is left exactly as it is. From the first row
// moved the list says what is on top, and "As shipped" gives both back.

import type { Engine } from "./pkg/sbmm_web.js";
import { seatOf } from "./topics.ts";

const KEY = "sbv2.order.v2";

/** Which heading a row is under: the group it has in the panel (topics.ts). */
export const heading = (l: { id: string; label: string }): string => seatOf(l).group;

/** The rows of a heading as they are listed: as they were left, and any that has come since beside the one it follows as shipped. */
export function ordered(shipped: readonly string[], kept: readonly string[] | undefined): string[] {
  if (!kept) return [...shipped];
  const out = kept.filter((id, i) => shipped.includes(id) && kept.indexOf(id) === i);
  shipped.forEach((id, i) => {
    if (out.includes(id)) return;
    const after = i ? out.indexOf(shipped[i - 1]!) : -1;
    out.splice(after + 1, 0, id);
  });
  return out;
}

/** A row moved so that it stands before `before` (`null`: last). */
export function moved(list: readonly string[], id: string, before: string | null): string[] {
  if (before === id || !list.includes(id)) return [...list];
  const out = list.filter(x => x !== id);
  const at = before === null ? out.length : out.indexOf(before);
  out.splice(at < 0 ? out.length : at, 0, id);
  return out;
}

/** The orders as they were kept (a broken record is none). */
export function readOrders(text: string | null): Record<string, string[]> {
  try {
    const j = JSON.parse(text ?? "{}") as Record<string, string[]>;
    return j && typeof j === "object" && !Array.isArray(j) ? Object.fromEntries(Object.entries(j).filter(([, v]) => Array.isArray(v) && v.length > 1 && v.every(x => typeof x === "string"))) : {};
  } catch { return {}; }
}

export type Order = {
  /** A heading's rows in the order they are listed, given in the order they are listed as shipped; and the engine told, where
   *  it has not been. `declared`: the order the pack declares them in, which is how it draws them. */
  list(head: string, shipped: readonly string[], declared?: readonly string[]): string[];
  /** Whether somebody has ordered a heading. */
  set(head: string): boolean;
  /** Stand a row before another (`null`: last). False if that is where it stands. */
  move(head: string, id: string, before: string | null): boolean;
  /** Up or down by one. */
  step(head: string, id: string, by: -1 | 1): boolean;
  asShipped(head: string): void;
};

export function attachOrder(engine: Engine, kick: () => void): Order {
  let kept: Record<string, string[]> = {};
  try { kept = readOrders(localStorage.getItem(KEY)); } catch { /* nothing kept: as shipped */ }
  const keep = () => { try { if (Object.keys(kept).length) localStorage.setItem(KEY, JSON.stringify(kept)); else localStorage.removeItem(KEY); } catch { /* not kept */ } };
  /** What each heading's rows are as shipped, and the order the engine was last given for it. */
  const shipped = new Map<string, readonly string[]>(), drawn = new Map<string, readonly string[]>(), told = new Map<string, string>();
  const tell = (head: string, topDown: readonly string[]) => {
    const says = topDown.join("\n");
    if (told.get(head) === says) return;
    told.set(head, says);
    if (engine.order_layers([...topDown])) kick();
  };
  const now = (head: string) => ordered(shipped.get(head) ?? [], kept[head]);
  const put = (head: string, to: string[]): boolean => {
    if (to.join("\n") === now(head).join("\n")) return false;
    kept[head] = to;
    keep();
    tell(head, to);
    return true;
  };
  return {
    list(head, ids, declared) {
      shipped.set(head, ids);
      if (declared) drawn.set(head, declared);
      if (!kept[head]) return [...ids];
      const l = now(head);
      tell(head, l);
      return l;
    },
    set: head => !!kept[head],
    move: (head, id, before) => put(head, moved(now(head), id, before)),
    step(head, id, by) {
      const l = now(head), i = l.indexOf(id), to = i + by;
      if (i < 0 || to < 0 || to >= l.length) return false;
      return put(head, moved(l, id, by < 0 ? l[to]! : l[to + 1] ?? null));
    },
    asShipped(head) {
      if (!kept[head]) return;
      delete kept[head];
      keep();
      // the pack draws its layers in the order it declares them, the last over the rest
      tell(head, [...(drawn.get(head) ?? shipped.get(head) ?? [])].reverse());
      told.delete(head);
    },
  };
}
