// Start: where to begin. The four big investigations as pictures, then the
// other ways in; under them the views and the tours (views.ts) and the sets of
// layers (presets.ts). Each place is one press: its layers, its view and its
// header, and "Back" in the list of what is on puts the layers as they were.

import type { Shell } from "./shell.ts";
import { shot } from "./shots.ts";
import { PLACES_TO_START, type Go } from "./topics.ts";

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export function attachStart(shell: Shell, go: (id: string) => void): void {
  const box = el("section");
  box.id = "start";
  const card = (p: Go) => {
    const b = el("button", p.big ? "big" : "small");
    b.type = "button";
    b.dataset["go"] = p.id;
    const src = shot(p.id);
    if (src) { const i = el("img"); i.src = src; i.alt = ""; i.loading = "lazy"; b.append(i); }
    const words = el("span");
    words.append(el("b", "", p.name), el("small", "", p.says));
    b.append(words);
    b.onclick = () => go(p.id);
    return b;
  };
  const big = el("div", "bigs"), small = el("div", "smalls");
  big.append(...PLACES_TO_START.filter(p => p.big).map(card));
  small.append(...PLACES_TO_START.filter(p => !p.big).map(card));
  box.append(big, small);
  shell.lead("start", box);
}
