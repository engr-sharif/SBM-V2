// A panel that changes in place.
//
// The layers panel is told what it should show many times a minute: a switch
// pressed, a chunk landed, a grid worked out. Built again from nothing each
// time, it took the keyboard away from whoever was using it and replaced a
// slider under the pointer that was moving it. So it is not built again: what
// should be there is said in full, and only what differs is touched.
//
// `settle` puts a list of nodes in place without moving the one in use;
// `Kept` holds on to a block until what it says has changed.

/** The child of `parent` that the keyboard is in, or that holds a control the pointer has hold of. */
function inUse(parent: Element): Element | null {
  // (the pointer's first: a drag cannot be given back, and the keyboard is most often on the same thing)
  let e: Element | null = held && held !== parent && parent.contains(held) ? held : document.activeElement;
  if (!e || !parent.contains(e) || e === parent) return null;
  while (e && e.parentElement !== parent) e = e.parentElement;
  return e;
}

/** What the pointer went down on and has not let go of: a slider being dragged need not have the keyboard. */
let held: Element | null = null;
if (typeof document !== "undefined") {
  addEventListener("pointerdown", e => { held = e.target instanceof Element ? e.target : null; }, true);
  for (const k of ["pointerup", "pointercancel"]) addEventListener(k, () => { held = null; }, true);
}
/** Whether a control is in the hand: a value that arrives from elsewhere waits until it is let go. */
export const inHand = (e: Element): boolean => held === e;

/** Make `want` the children of `parent`, in that order. What is there already stays the same element; and the one
 *  being used — a node taken out of the page and put back loses the keyboard, and a drag — is never moved: the others
 *  are moved about it. */
export function settle(parent: Element, want: readonly Element[]): void {
  const keep = new Set<Element>(want);
  for (const c of [...parent.children]) if (!keep.has(c)) c.remove();
  const still = inUse(parent);
  const at = still ? want.indexOf(still) : -1;
  // back from it, each one just before the last…
  for (let i = at - 1, by = still; i >= 0; i--) {
    if (by!.previousElementSibling !== want[i]) parent.insertBefore(want[i]!, by);
    by = want[i]!;
  }
  // …and on from it
  for (let i = at + 1, by = still; i < want.length; i++) {
    const next = by ? by.nextElementSibling : parent.firstElementChild;
    if (next !== want[i]) parent.insertBefore(want[i]!, next);
    by = want[i]!;
  }
}

/** Where a control is in a block, as a way to find its like in the block that takes its place. */
function wayTo(root: Element, e: Element): number[] {
  const way: number[] = [];
  for (let n = e; n !== root && n.parentElement; n = n.parentElement) way.unshift([...n.parentElement.children].indexOf(n));
  return way;
}

/** Blocks by name, each held until what it says changes. A block built afresh is offered every time (it is cheap);
 *  the one on the page is kept while `says` is the same, and when it is not, the new one takes its place with the
 *  keyboard where it was. */
export class Kept {
  #by = new Map<string, { says: string; node: HTMLElement }>();
  #used = new Set<string>();

  keep<T extends HTMLElement>(name: string, says: string, node: T): T {
    this.#used.add(name);
    const was = this.#by.get(name);
    if (was && was.says === says) return was.node as T;
    this.#by.set(name, { says, node });
    const on = document.activeElement;
    if (was && on instanceof HTMLElement && was.node.contains(on)) {
      const way = wayTo(was.node, on);
      was.node.replaceWith(node);
      let to: Element | undefined = node;
      for (const i of way) to = to?.children[i];
      if (to instanceof HTMLElement && to.tagName === on.tagName) to.focus({ preventScroll: true });
    }
    return node;
  }

  /** What was not offered since the last time is forgotten. */
  sweep(): void {
    for (const k of [...this.#by.keys()]) if (!this.#used.has(k)) this.#by.delete(k);
    this.#used.clear();
  }
}
