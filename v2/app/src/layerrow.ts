// A layer's row in the panel, and the strip its "⋯" opens: made once, and from
// then on told what has changed.
//
// The row is a switch with its name; the strip is how strongly the layer is
// drawn, going to it, its table — and what it is among its neighbours: alone,
// over them or under them. A row can be dragged over its neighbours with a
// mouse or a pen; from the keyboard Alt+↑ and Alt+↓ do the same, and under a
// finger (which scrolls the panel) the strip's two arrows.

import type { Class } from "./classes.ts";
import { inHand, settle } from "./settle.ts";
import { heading, type Order } from "./roworder.ts";
import { seatOf } from "./topics.ts";

/** As much of a layer as a row says. */
export type RowLayer = { id: string; group: string; sub: string | null; label: string; on: boolean; opacity: number; loaded: boolean; provenance: string | null; props: string | null; picture: boolean | null; classes: Class[] };

export type RowDeps = {
  order: Order;
  swatch(c: Class): string;
  /** Switch a layer, or set how strongly it is drawn: the engine told, and a frame asked for. */
  set(id: string, on: boolean, opacity: number): void;
  /** What is on, and how strongly, kept for the next visit. */
  remember(): void;
  render(): void;
  zoom(id: string): void;
  table(l: RowLayer): void;
  sheet(id: string): void;
  alone(id: string, all: boolean): void;
  /** Said to whoever cannot see the row move. */
  said(text: string): void;
};
/** What a row is told with each drawing of the panel. */
export type RowNow = {
  /** Something of it is on its way. */
  waiting: boolean;
  /** What stands at the end of the row (a count), or nothing. */
  count: string;
  /** Its strip is open. */
  open: boolean;
  /** Its heading's rows as shipped, when they can be ordered (not while the list is narrowed by a search). */
  among: readonly string[] | null;
};

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};
const put = (e: Element, k: string, v: string) => { if (e.getAttribute(k) !== v) e.setAttribute(k, v); };
const word = (e: Element, t: string) => { if (e.textContent !== t) e.textContent = t; };
/** How far a press moves before it is a drag. */
const DRAG_PX = 6;

export class LayerRow {
  readonly el = el("label", "row");
  readonly strip = el("div", "strip");
  /** The strip's second line: alone, over, under. */
  readonly reach = el("div", "reach");
  #l: RowLayer;
  #now: RowNow = { waiting: false, count: "", open: false, among: null };
  #box = el("input");
  #sw = el("span", "sw");
  #name = el("span", "name");
  #says = el("small");
  #wait = el("i", "wait");
  #count = el("em");
  #sheet = el("button", "sheet", "⤢");
  #more = el("button", "more", "⋯");
  #range = el("input");
  #pct = el("span");
  #zoom = el("button", "", "Zoom to");
  #tab = el("button", "", "Table");
  #only = el("button", "only", "Only this");
  #up = el("button", "up", "↑");
  #down = el("button", "down", "↓");
  #drawn = "";
  #swatch: (c: Class) => string;

  constructor(l: RowLayer, d: RowDeps, toggleOpen: (id: string) => void) {
    this.#l = l;
    this.#swatch = d.swatch;
    this.el.dataset.layer = l.id;
    this.#box.type = "checkbox";
    this.#box.setAttribute("role", "switch");
    this.#box.onchange = () => { d.set(l.id, this.#box.checked, this.#l.opacity); d.remember(); d.render(); };
    this.#wait.setAttribute("role", "img");
    this.#wait.setAttribute("aria-label", "on its way");
    // a drawing sheet can be laid out flat, to read closely and to measure on
    this.#sheet.title = "Lay this sheet out flat: read it closely, and measure on it";
    this.#sheet.onclick = e => { e.preventDefault(); e.stopPropagation(); d.sheet(l.id); };
    this.#more.title = "Opacity, zoom to, only this, over and under";
    this.#more.onclick = e => { e.preventDefault(); toggleOpen(l.id); };

    this.strip.id = `strip-${l.id.replace(/\W/g, "-")}`;
    this.#more.setAttribute("aria-controls", this.strip.id);
    this.#range.type = "range";
    this.#range.min = "5";
    this.#range.max = "100";
    // a drag changes the view at once and draws nothing of the panel again
    this.#range.oninput = () => { word(this.#pct, `${this.#range.value}%`); d.set(l.id, true, Number(this.#range.value) / 100); };
    this.#range.onchange = () => { d.remember(); d.render(); };
    this.#zoom.onclick = () => d.zoom(l.id);
    this.#tab.title = "Its attributes as a table: sort by a column, narrow by a word, a row goes to its feature";
    this.#tab.onclick = () => d.table(this.#l);
    this.strip.append(this.#range, this.#pct, this.#zoom);

    this.#only.title = l.group === "mywork" ? "The rest of My work off, until Back" : "The rest of its group off, until Back · Shift: every other layer of the project";
    this.#only.onclick = e => d.alone(l.id, e.shiftKey);
    this.#up.title = "Over the one above (Alt+↑ on its row)";
    this.#down.title = "Under the one below (Alt+↓ on its row)";
    const step = (by: -1 | 1) => {
      if (!this.#now.among || !d.order.step(heading(this.#l), l.id, by)) return;
      d.render();
      const list = d.order.list(heading(this.#l), this.#now.among);
      const i = list.indexOf(l.id);
      d.said(`${seatOf(this.#l).name}: ${i + 1} of ${list.length} from the top`);
      this.el.scrollIntoView({ block: "nearest" });
    };
    this.#up.onclick = () => step(-1);
    this.#down.onclick = () => step(1);
    this.reach.append(this.#only, this.#up, this.#down);
    this.el.addEventListener("keydown", e => {
      if (!e.altKey || e.ctrlKey || e.metaKey || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
      e.preventDefault();
      e.stopPropagation();
      step(e.key === "ArrowUp" ? -1 : 1);
    });
    this.#drag(d);
  }

  /** The row dragged among its heading's: a line says where it would stand, and nothing moves until it is let go. */
  #drag(d: RowDeps): void {
    let was = false;
    // the click that ends a drag is not a press of the switch
    this.el.addEventListener("click", e => { if (was) { e.preventDefault(); e.stopPropagation(); } }, true);
    this.el.addEventListener("pointerdown", e => {
      const on = e.target as Element;
      if (e.button !== 0 || e.pointerType === "touch" || !this.#now.among || on.closest("button")) return;
      const y0 = e.clientY, head = heading(this.#l);
      let going = false, before: string | null | undefined;
      let rows: HTMLElement[] = [];
      const clear = () => { for (const r of rows) r.classList.remove("over", "under"); };
      const move = (m: PointerEvent) => {
        if (!going) {
          if (Math.abs(m.clientY - y0) < DRAG_PX) return;
          going = true;
          const list = d.order.list(head, this.#now.among ?? []);
          rows = list.flatMap(id => this.el.parentElement?.querySelector<HTMLElement>(`:scope > .row[data-layer="${CSS.escape(id)}"]`) ?? []);
          this.el.setPointerCapture(e.pointerId);
          this.el.classList.add("drag");
        }
        // the panel scrolls under a row held at its edge
        const pane = this.el.closest(".body");
        if (pane) { const p = pane.getBoundingClientRect(); if (m.clientY < p.top + 18) pane.scrollTop -= 9; else if (m.clientY > p.bottom - 18) pane.scrollTop += 9; }
        clear();
        const next = rows.find(r => { const b = r.getBoundingClientRect(); return m.clientY < b.top + b.height / 2; });
        before = next ? next.dataset.layer! : null;
        if (next) next.classList.add("over"); else rows.at(-1)?.classList.add("under");
      };
      const end = (take: boolean) => {
        removeEventListener("pointermove", move, true);
        removeEventListener("pointerup", up, true);
        removeEventListener("pointercancel", off, true);
        removeEventListener("keydown", key, true);
        if (!going) return;
        clear();
        this.el.classList.remove("drag");
        was = true;
        setTimeout(() => { was = false; }, 60);
        if (take && before !== undefined && d.order.move(head, this.#l.id, before)) d.render();
      };
      const up = () => end(true), off = () => end(false);
      const key = (k: KeyboardEvent) => { if (k.key === "Escape" && going) { k.stopPropagation(); end(false); } };
      addEventListener("pointermove", move, true);
      addEventListener("pointerup", up, true);
      addEventListener("pointercancel", off, true);
      addEventListener("keydown", key, true);
    });
  }

  /** `listed`: its heading's rows in the order they stand in. */
  update(l: RowLayer, now: RowNow, listed: readonly string[]): void {
    this.#l = l;
    this.#now = now;
    this.el.classList.toggle("on", l.on);
    if (this.#box.checked !== l.on) this.#box.checked = l.on;
    const seat = seatOf(l), name = seat.name;
    const drawn = this.#swatch(l.classes[0]!);
    if (drawn !== this.#drawn) { this.#drawn = drawn; this.#sw.innerHTML = drawn; }
    // (a layer of one's own can be given another name: every control says the one it has now)
    if (this.#name.textContent !== name + seat.says) {
      this.#name.textContent = name;
      this.#says.textContent = seat.says;
      if (seat.says) this.#name.append(this.#says);
      for (const [e, say] of [[this.#sheet, `Lay ${name} out flat`], [this.#more, `More of ${name}`], [this.#range, `Opacity of ${name}`], [this.#only, `Only ${name}`], [this.#up, `Draw ${name} over the one above`], [this.#down, `Draw ${name} under the one below`]] as const) e.setAttribute("aria-label", say);
    }
    put(this.#box, "aria-label", now.count ? `${name}, ${now.count}` : name);
    put(this.el, "title", l.provenance ? `${l.label} · ${l.provenance}` : l.label);
    word(this.#count, now.count);
    put(this.#more, "aria-expanded", String(now.open));
    settle(this.el, [this.#sw, this.#name, ...(now.waiting ? [this.#wait] : now.count ? [this.#count] : []), ...(l.picture !== null ? [this.#sheet] : []), ...(l.on ? [this.#more] : []), this.#box]);
    if (!now.open) return;
    // the slider is left alone while it is in the hand: it is what is setting the number
    if (!inHand(this.#range)) {
      const pct = String(Math.round(l.opacity * 100));
      if (this.#range.value !== pct) this.#range.value = pct;
      word(this.#pct, `${pct}%`);
    }
    this.#zoom.disabled = !l.loaded;
    settle(this.strip, [this.#range, this.#pct, this.#zoom, ...(l.props ? [this.#tab] : [])]);
    const i = listed.indexOf(l.id), can = !!now.among && listed.length > 1;
    this.#up.hidden = this.#down.hidden = !can;
    // (not `disabled`: a button that goes dead under the keyboard drops it)
    put(this.#up, "aria-disabled", String(i <= 0));
    put(this.#down, "aria-disabled", String(i < 0 || i >= listed.length - 1));
  }
}
