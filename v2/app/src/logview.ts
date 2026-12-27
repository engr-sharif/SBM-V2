// The depth cursor of a drawn log: a line across the drawing at the depth being
// pointed at, that depth and its elevation on the two rulers, and everything
// the log says there. One for the card and the sheet; the view is told the
// depth, and marks it on the hole where it stands in the ground.

import { fmt, type Hole } from "./borelog.ts";
import { readAt, type Assay, type Drawn, type Read } from "./logdraw.ts";

export type Cursor = { /** The drawing was made again: the cursor is put back where it was. */ redraw(): void; /** Go to a depth, or put the cursor away. */ go(ft: number | null, moved?: boolean): void; at(): number | null };
const NS = "http://www.w3.org/2000/svg";

/** `host` holds the drawing (its first svg) and takes the pointer and the keys. */
export function attachCursor(host: HTMLElement, o: { drawn(): Drawn | null; hole(): Hole | null; /** Told each time it moves; null when it is put away. */ tell(ft: number | null): void; /** A move by a key: the depth is brought into sight. */ show?(y: number): void }): Cursor {
  const el = document.createElementNS(NS, "svg");
  el.setAttribute("class", "logcur");
  el.setAttribute("aria-hidden", "true");
  el.innerHTML = `<g><path class="ln"/><rect class="tl" height="17" rx="3"/><text class="a" text-anchor="end"/><rect class="tr" height="17" rx="3"/><text class="b"/></g>`;
  const g = el.querySelector("g")!, [ln, tl, tr] = [".ln", ".tl", ".tr"].map(q => el.querySelector(q)!) as [Element, Element, Element], [a, b] = [el.querySelector(".a")!, el.querySelector(".b")!];
  let at: number | null = null;
  const place = () => {
    const d = o.drawn(), h = o.hole();
    if (el.parentNode !== host) host.append(el);
    g.setAttribute("visibility", at === null || !d || !h ? "hidden" : "visible");
    if (at === null || !d || !h) return;
    el.setAttribute("width", String(d.w));
    el.setAttribute("height", String(d.h));
    g.setAttribute("transform", `translate(0 ${d.yOf(at).toFixed(1)})`);
    const [left, right] = [d.at.left, d.at.right], z = h.elev == null || !d.at.elev ? "" : fmt(h.elev - at, d.at.card ? 0 : 1), s = fmt(at, 1);
    ln.setAttribute("d", `M${left} 0H${right}`);
    const w1 = s.length * 6.6 + 10, w2 = z ? z.length * 6.6 + 10 : 0;
    for (const [e, x, w] of [[tl, left - w1 + 2, w1], [tr, right - 2, w2]] as const) { e.setAttribute("x", String(x)); e.setAttribute("y", "-8.5"); e.setAttribute("width", String(w)); }
    a.setAttribute("x", String(left - 3)); a.setAttribute("y", "4"); a.textContent = s;
    b.setAttribute("x", String(right + 3)); b.setAttribute("y", "4"); b.textContent = z;
  };
  const go = (ft: number | null, moved = false) => {
    const d = o.drawn();
    const to = ft === null || !d ? null : Math.round(Math.max(d.top, Math.min(d.bot, ft)) * 10) / 10;
    if (to === at) return;
    at = to;
    place();
    o.tell(at);
    if (moved && at !== null && d) o.show?.(d.yOf(at));
  };
  const from = (e: PointerEvent) => { const d = o.drawn(), s = host.querySelector("svg"); if (!d || !s) return; const r = s.getBoundingClientRect(); go(d.ftOf(((e.clientY - r.top) / r.height) * d.h)); };
  host.tabIndex = 0;
  host.addEventListener("pointermove", e => { if (e.pointerType !== "touch") from(e); });
  // (a finger on the drawing reads it; the page scrolls under one that moves up and down)
  host.addEventListener("pointerdown", from);
  host.addEventListener("pointerleave", e => { if (e.pointerType !== "touch") go(null); });
  host.addEventListener("blur", () => go(null));
  host.addEventListener("keydown", e => {
    const d = o.drawn();
    if (!d || e.ctrlKey || e.metaKey || e.altKey) return;
    const step = e.shiftKey ? 5 : 0.5, was = at ?? d.top - (e.key === "ArrowDown" ? step : 0);
    const to = e.key === "ArrowDown" ? was + step : e.key === "ArrowUp" ? was - step : e.key === "Home" ? d.top : e.key === "End" ? d.bot : NaN;
    if (Number.isNaN(to)) return;
    e.preventDefault();
    e.stopPropagation();
    go(to, true);
  });
  return { redraw: () => { const d = o.drawn(); if (at !== null && d) at = Math.max(d.top, Math.min(d.bot, at)); place(); }, go, at: () => at };
}

const span = (cls: string, text: string): HTMLElement => { const e = document.createElement("span"); e.className = cls; e.textContent = text; return e; };
/** What is at a depth, in words: the depth and its elevation, what the ground is there, and what was measured. */
export function sayAt(to: HTMLElement, h: Hole, ft: number, assays: Assay[]): Read[] {
  const all = readAt(h, ft, assays), words = all.filter(r => r.more && !r.v), facts = all.filter(r => r.v);
  const head = document.createElement("p");
  head.className = "rh";
  head.append(span("d", `${fmt(ft, 1)} ft`), ...(h.elev == null ? [] : [span("z", `${fmt(h.elev - ft, 1)} ft elev`)]));
  const row = document.createElement("p");
  row.className = "rf";
  const soil = facts.find(r => /^(mine waste|native soil|bedrock|not classed)$/.test(r.k));
  for (const r of facts) { const f = document.createElement("span"); f.className = `f${r.tone ? ` ${r.tone}` : ""}`; if (r === soil) f.dataset["cls"] = r.k; f.append(span("k", r.k), " ", span("v", r.v)); if (r.more && r !== soil) f.title = r.more; row.append(f); }
  const said = document.createElement("p");
  said.className = "rw";
  const change = words.find(r => r.k.startsWith("from ")), lab = words.find(r => r.k === "Lab"), note = words.find(r => r.k === "Note");
  if (soil?.more) said.append(soil.more);
  if (change) said.append(span("ch", `${soil?.more ? " · " : ""}${change.k}: ${change.more}`));
  if (lab) said.append(span("lb", ` · ${lab.more}`));
  if (note) said.append(span("nt", ` · ${note.more}`));
  to.replaceChildren(head, row, said);
  return all;
}
