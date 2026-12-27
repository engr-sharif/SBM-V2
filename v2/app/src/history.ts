// History, in the panel: every photograph of the site as a line of a list —
// its picture, its year, its day and whose it is — and the choice between one
// at a time and two side by side. The strip at the foot of the view is the
// same thing under the hand (past.ts has the one and the only state).

import type { Past } from "./past.ts";
import { dayOf } from "./pasttime.ts";
import type { Shell } from "./shell.ts";
import { shot } from "./shots.ts";

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export function attachHistory(past: Past, shell: Shell): void {
  const box = el("section");
  box.id = "years";
  const how = el("div", "seg");
  how.setAttribute("role", "radiogroup");
  how.setAttribute("aria-label", "One photograph, or two side by side");
  const modes = ([["One at a time", false], ["Two side by side", true]] as const).map(([label, two]) => {
    const b = el("button", "", label);
    b.type = "button";
    b.setAttribute("role", "radio");
    b.dataset["two"] = String(two);
    b.onclick = () => { void past.open().then(ok => { if (ok) past.compare(two); }); };
    how.append(b);
    return b;
  });
  const list = el("ol", "years"), wait = el("p", "hint", "Fetching the list…");
  box.append(how, wait, list);
  shell.lead("history", box);

  type Row = { li: HTMLElement; go: HTMLButtonElement; l: HTMLButtonElement; r: HTMLButtonElement };
  const rows = new Map<string, Row>();
  const build = () => {
    const all = past.photos();
    if (all.length < 2 || rows.size) return;
    wait.remove();
    for (const p of all) {
      const li = el("li"), go = el("button", "go");
      go.type = "button";
      const pic = el("img"), src = shot(p.id || "now");
      pic.alt = "";
      pic.loading = "lazy";
      if (src) { pic.src = src; go.append(pic); }
      const words = el("span");
      words.append(el("b", "", p.label), el("small", "", p.id ? `${dayOf(p.date)} · ${p.by}` : `${dayOf(p.date)} · the survey's own`));
      go.append(words);
      go.title = `${p.what}${p.id ? ` · lies within ${p.within_ft} ft of the ground` : ""}`;
      const at = past.state();
      void at;
      go.onclick = () => {
        const s = past.state();
        if (s.compare) past.compare(true, p.label, s.stops[Math.round(s.at[1]!)]);
        else void past.open().then(ok => { if (ok) past.go(p.label); });
      };
      const side = (text: string, title: string, run: () => void) => { const b = el("button", "side", text); b.type = "button"; b.title = title; b.setAttribute("aria-label", title); b.onclick = run; return b; };
      const l = side("Left", `${p.label} on the left`, () => { const s = past.state(); past.compare(true, p.label, s.stops[Math.round(s.at[1]!)]); });
      const r = side("Right", `${p.label} on the right`, () => { const s = past.state(); past.compare(true, s.stops[Math.round(s.at[0]!)], p.label); });
      li.append(go, l, r);
      list.append(li);
      rows.set(p.label, { li, go, l, r });
    }
    paint();
  };
  const paint = () => {
    const s = past.state(), open = past.isOpen();
    for (const b of modes) b.setAttribute("aria-checked", String((b.dataset["two"] === "true") === (open && s.compare)));
    box.classList.toggle("two", open && s.compare);
    const a = s.stops[Math.round(s.at[0]!)], b = s.stops[Math.round(s.at[1]!)];
    for (const [label, r] of rows) {
      r.go.setAttribute("aria-pressed", String(open ? !s.compare && label === a : label === "Now"));
      r.l.setAttribute("aria-pressed", String(open && s.compare && label === a));
      r.r.setAttribute("aria-pressed", String(open && s.compare && label === b));
    }
  };
  past.changed(() => { build(); paint(); });
  // the header is the strip's own: opened with it, and put away with it when the ground wears today's photograph again
  shell.on((now, was) => {
    // (the oldest beside today's at once: that is what the header is pressed for)
    if (now === "history" && !shell.shut) { if (!past.isOpen()) void past.open().then(ok => { if (ok && shell.topic === "history" && !past.link()) past.compare(true, past.photos()[0]!.label, "Now"); }); }
    else if (was === "history" && past.isOpen() && !past.link()) past.close();
  });
  if (shell.topic === "history" && !shell.shut) void past.open();
}
