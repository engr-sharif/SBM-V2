// Find or do anything, from one box: Ctrl+K.
//
// A command by its name, by the short name AutoCAD gives it or by what an
// engineer would call it; a layer, switched there; a boring, a well, a lot or
// anything named, gone to; a coordinate; and what the open card can do to the
// thing it is of. What was done last is offered first. Nothing here has a rule
// of its own: every row does what its button or its key does.

import type { Engine } from "./pkg/sbmm_web.js";
import { parseCoord, resolve, said, type Box } from "./goto.ts";
import { best, type Item } from "./rank.ts";
import { typingIn } from "./typing.ts";

export type Command = Item & {
  id: string;
  /** What it is, at the end of its row: "Measure", "Layer", "Lot"… */
  of: string;
  /** Its key, if it has one. */
  key?: string;
  /** On or off, for what is switched. */
  on?: boolean;
  /** What it does; `rest` is what was typed after its short name ("fence 9 10 11"). */
  run(rest: string): void;
  /** It takes words after its short name. */
  takes?: string;
};
export type Palette = { open(text?: string): void; close(): void; shown(): boolean; rows(): string[] };

const STORE = "sbv2.palette.v1";
const MOST = 11, KEPT = 6;

export function attachPalette(engine: Engine, o: { commands(): Command[]; places(): Promise<Command[]>; /** Rows a rule finds that no name would: a hole and a metal, a class of a layer. */ more?(typed: string): Command[]; site: Box | null; fly(x: number, y: number): void; say(text: string): void; start: string[] }): Palette {
  const back = document.createElement("div");
  back.id = "palette";
  back.hidden = true;
  back.innerHTML = `<div class="glass" role="dialog" aria-label="Find or do"><input type="text" role="combobox" aria-expanded="true" aria-controls="paletteList" aria-autocomplete="list" aria-label="Find or do" placeholder="Groundwater, SB-12, 1958, a lot, a tool, a coordinate" autocomplete="off" autocapitalize="off" spellcheck="false"><ul id="paletteList" role="listbox"></ul><p class="none" hidden>Nothing by that name.</p></div>`;
  document.body.append(back);
  const [q, list, none] = [back.querySelector("input")!, back.querySelector("ul")!, back.querySelector<HTMLElement>(".none")!];
  let all: Command[] = [], places: Command[] = [], rows: Command[] = [], at = 0, turn = 0;
  /** What had the keyboard before, to be given it back. */
  let was: HTMLElement | null = null;
  const recent = (): string[] => {
    try { const v = JSON.parse(localStorage.getItem(STORE) ?? "[]") as unknown; return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string").slice(0, KEPT) : []; } catch { return []; }
  };

  /** The rows for what is typed. */
  const find = (text: string): Command[] => {
    const typed = text.trim();
    if (!typed) {
      const by = new Map(all.map(c => [c.id, c])), done = recent();
      // what the open card can do, then what was done last, then where to start
      const mine = all.filter(c => c.id.startsWith("card:"));
      return [...new Set([...mine, ...[...done, ...o.start].flatMap(id => by.get(id) ?? [])])].slice(0, MOST);
    }
    const out: Command[] = [];
    const place = parseCoord(typed), to = place && resolve(place, (lon, lat) => Array.from(engine.to_plane(lon, lat)), o.site);
    if (to) out.push({ id: "go", name: `Go to ${said(to.x, to.y)}`, of: to.inside ? "Coordinate" : "outside the surveyed ground", run: () => (to.inside ? o.fly(to.x, to.y) : o.say(`${said(to.x, to.y)} is outside the surveyed ground.`)) });
    // "fence 9 10 11": a command that takes words, with its words
    const cut = /^(\S+)\s+(.+)$/.exec(typed);
    if (cut) for (const c of all) if (c.takes && (c.short ?? []).concat(c.name).some(s => s.toLowerCase() === cut[1]!.toLowerCase())) out.push({ ...c, name: `${c.name} ${cut[2]}`, run: () => c.run(cut[2]!) });
    // what begins with what was typed is what was meant; then the rows only a rule finds; then the rest that matches
    const by = best(typed, [...all, ...places], MOST), begins = by.filter(c => c.name.toLowerCase().startsWith(typed.toLowerCase()));
    return [...out, ...begins, ...(o.more?.(typed) ?? []), ...by.filter(c => !begins.includes(c))].slice(0, MOST);
  };
  const paint = () => {
    rows = find(q.value);
    at = Math.min(at, Math.max(0, rows.length - 1));
    list.replaceChildren(...rows.map((c, i) => {
      const li = document.createElement("li");
      li.id = `palette-${i}`;
      li.setAttribute("role", "option");
      li.setAttribute("aria-selected", String(i === at));
      const name = document.createElement("span");
      name.textContent = c.name;
      const of = document.createElement("em");
      of.textContent = c.on === undefined ? c.of : `${c.of} · ${c.on ? "on" : "off"}`;
      if (c.on) li.classList.add("on");
      li.append(name, of);
      // the short name an AutoCAD hand would have typed, or the key: so that it need not be looked for the next time
      const cap = c.key ?? c.short?.[0];
      if (cap) { const k = document.createElement("kbd"); k.textContent = cap; li.append(k); }
      li.onpointermove = () => { if (at !== i) { at = i; mark(); } };
      li.onclick = () => run(i);
      return li;
    }));
    none.hidden = rows.length > 0;
    mark();
  };
  const mark = () => {
    [...list.children].forEach((li, i) => li.setAttribute("aria-selected", String(i === at)));
    q.setAttribute("aria-activedescendant", rows.length ? `palette-${at}` : "");
  };
  const close = () => {
    if (back.hidden) return;
    back.hidden = true;
    turn++;
    if (was?.isConnected && was !== document.body) was.focus({ preventScroll: true }); else q.blur();
    was = null;
  };
  const run = (i: number) => {
    const c = rows[i];
    if (!c) return;
    close();
    if (!/^(go$|card:|place:|pick:)/.test(c.id)) try { localStorage.setItem(STORE, JSON.stringify([c.id, ...recent().filter(id => id !== c.id)].slice(0, KEPT))); } catch { /* not kept */ }
    c.run("");
  };
  const open = (text = "") => {
    if (back.hidden) was = document.activeElement as HTMLElement | null;
    all = o.commands();
    back.hidden = false;
    q.value = text;
    at = 0;
    paint();
    q.focus();
    const mine = ++turn;
    // the names of everything come from their chunk the first time; the box is of use before they do
    void o.places().then(p => { if (mine === turn) { places = p; if (q.value.trim()) paint(); } });
  };
  q.oninput = () => { at = 0; paint(); };
  back.addEventListener("keydown", e => {
    if (e.key === "ArrowDown") at = (at + 1) % Math.max(1, rows.length);
    else if (e.key === "ArrowUp") at = (at + rows.length - 1) % Math.max(1, rows.length);
    else if (e.key === "Enter") { run(at); e.preventDefault(); e.stopPropagation(); return; }
    else if (e.key === "Escape" || e.key === "Tab") { close(); e.preventDefault(); e.stopPropagation(); return; }
    else { if (!(e.ctrlKey || e.metaKey)) e.stopPropagation(); return; }
    mark();
    e.preventDefault();
    e.stopPropagation();
  });
  back.addEventListener("pointerdown", e => { if (e.target === back) { close(); e.preventDefault(); } });
  // (in the capture phase, on the document: behind the gate no key is heard, and a tool's own keys do not take it)
  document.addEventListener("keydown", e => {
    if (e.key === "/" && back.hidden && !e.ctrlKey && !e.metaKey && !e.altKey && !typingIn(e)) { e.preventDefault(); e.stopPropagation(); open(); return; }
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      e.stopPropagation();
      if (back.hidden) open(); else close();
    }
  }, true);
  return { open, close, shown: () => !back.hidden, rows: () => rows.map(r => r.name) };
}

/** The box's own field, in the bar: a way in for a hand that knows no keys. */
export function findBtn(p: Palette): void {
  const b = document.createElement("button");
  b.id = "findBtn";
  b.type = "button";
  b.title = "Find or do anything (Ctrl+K, or /)";
  b.setAttribute("aria-label", "Find or do anything");
  b.innerHTML = `<svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true"><circle cx="10.5" cy="10.5" r="6" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="m15 15 5 5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg><span>Find anything</span><kbd>Ctrl K</kbd>`;
  b.onclick = () => p.open();
  document.getElementById("sys")!.prepend(b);
}
