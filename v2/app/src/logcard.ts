// A boring on its card: what the hole says, in one look.
//
// The four or five depths anybody opens a log for, set large and in the colour
// their lines have on the drawing; then the log itself, the same drawing the
// sheet has, all of the hole in sight; and one place under them that says who
// drilled and logged it, or, while the drawing is pointed at, everything found
// at that depth.

import "./tokens.css";
import "./log.css";
import { summary, type Hole } from "./borelog.ts";
import { cardScale, drawLog, type Assay, type Drawn } from "./logdraw.ts";
import { attachCursor, sayAt, type Cursor } from "./logview.ts";

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };

/** The rows a card leads with, and the line of the drawing each is. */
const LEAD: Record<string, string> = { "Native contact": "native", "Waste base — strata": "strata", "Bedrock": "rock", "Groundwater": "water", "Total depth": "foot", "Ground elevation": "ground" };

/** The depths a log is opened for: a number each, and the rest of what is said of it under it. */
export function factsOf(h: Hole): HTMLElement {
  const dl = el("dl", "facts");
  // (the strata's reading has a place of its own only where it is another than the logger's)
  const c = h.contacts, apart = c.waste_base_strata != null && c.native_contact != null && Math.abs(c.waste_base_strata - c.native_contact) > 0.01;
  for (const [k, v] of summary(h)) {
    const key = LEAD[k];
    if (!key || (key === "strata" && !apart)) continue;
    const m = /^([\d.,]+ ft)(.*)$/.exec(v), box = el("div", key), dd = el("dd");
    if (m) dd.append(el("b", "", m[1]!), ...(m[2] ? [el("i", "", /^ · |^ /.exec(m[2]!)?.[0] ?? ""), el("small", "", m[2]!.replace(/^ · |^ /, ""))] : [])); else dd.append(el("b", "none", v));
    box.append(el("dt", "", k === "Waste base — strata" ? "Waste ends, strata" : k), dd);
    dl.append(box);
  }
  return dl;
}

export type LogCard = { box: HTMLElement; cursor: Cursor; /** What the laboratory found has come: its column goes in. */ put(assays: Assay[]): void };
/** The card's part for a hole. `tell` is told the depth pointed at, and null when it is no longer. */
export function logCard(h: Hole, tell: (ft: number | null) => void): LogCard {
  const box = el("section", "blog"), log = el("div", "log"), read = el("div", "reader"), prov = el("dl", "prov");
  read.setAttribute("aria-live", "polite");
  log.setAttribute("role", "group");
  log.setAttribute("aria-label", `The log of ${h.id}; the arrow keys read it down the hole`);
  let assays: Assay[] = [], drawn: Drawn | null = null, wide = 0;
  for (const [k, v] of summary(h)) if (!LEAD[k]) prov.append(el("dt", k === "Flags" ? "flag" : "", k), el("dd", "", v));
  const draw = () => {
    const w = Math.max(300, Math.floor(log.clientWidth || 356));
    wide = w;
    drawn = drawLog(h, { w, ppf: cardScale(h.depth), card: true, assays });
    log.querySelector("svg.card")?.remove();
    log.insertAdjacentHTML("afterbegin", drawn.svg);
    cursor.redraw();
  };
  const cursor = attachCursor(log, { drawn: () => drawn, hole: () => h, tell: ft => {
    read.classList.toggle("on", ft !== null);
    if (ft === null) read.replaceChildren(prov); else sayAt(read, h, ft, assays);
    tell(ft);
  } });
  read.append(prov);
  box.append(factsOf(h), log, read);
  new ResizeObserver(() => { if (log.clientWidth && log.clientWidth !== wide) draw(); }).observe(log);
  draw();
  return { box, cursor, put: a => { assays = a; draw(); } };
}
