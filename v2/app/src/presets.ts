// Sets of layers: what is on for a piece of work, one layer alone, and the way
// back.
//
// A set is a RULE over the list of layers (which are on; every other one is
// off), or one's own kept under a name. Whatever switches many layers at once —
// a set, a layer shown alone, the usual ones brought back — first writes down
// what it is about to change, so "Back" puts exactly that as it was. A record
// is only good while the switches still stand as it left them: moved by hand
// since, the way back is no longer to anywhere that was asked for, and it is
// dropped. (That is read off the layers, not off the switches: whatever moved
// them, the answer is the same.)
//
// What the user has made is not the project's: no set, and no layer shown
// alone in another group, touches My work.

/** As much of a layer as this needs: `usual` is what the pack declares, on (1 or 0) and how strongly. */
export type Row = { id: string; group: string; label: string; on: boolean; opacity: number; usual: [number, number] };
export type Move = { id: string; on: boolean; opacity: number; was: { on: boolean; opacity: number } };
export type Step = { name: string; moves: Move[]; /** Every layer there was, and whether it stood on afterwards. */ after: Record<string, 0 | 1> };
export type Own = { name: string; on: Record<string, number> };

const MINE = "mywork";
const mine = (l: Pick<Row, "group">) => l.group === MINE;
/** A layer's name without the count some carry. */
export const plain = (label: string): string => label.replace(/\s*\([\d,]+\)$/, "");

/** The sets that come with the app: each says which layers are on. */
export const SETS: readonly { name: string; says: string; has: (id: string) => boolean }[] = [
  { name: "Site as it stands", says: "The photograph with what stands on it: trees, buildings, fences, poles, and the names of places", has: id => /^base\/(place_names|trees|buildings|fences|poles)$|^design\/gis_(fence|util)$/.test(id) },
  { name: "Mine waste", says: "The decision units, the waste piles, the samples and the 2025 borings and test pits", has: id => /^base\/place_names$|^framework\/(dus|piles)$|^invest\/(samples|soil_borings_2025|test_pits_2025)/.test(id) },
  { name: "Residential design", says: "EA's excavation limits, repository, staging, haul routes, daylight and grading lines, over the lots", has: id => /^base\/(place_names|buildings)$|^design\/gis_(exc|repo|staging|haul|daylight|grade|lots)$/.test(id) },
  { name: "Water", says: "The storm drains, the streams, the ponds and what was surveyed at the impoundment", has: id => /^base\/place_names$|^framework\/(storm_\w+|accum_streams)$|^design\/gis_water$|^invest\/survey_survey_(pipe|wall)$/.test(id) },
  { name: "Investigations", says: "Every boring, well, test pit, sample and XRF reading, over the decision units", has: id => /^base\/place_names$|^framework\/dus$|^invest\/(samples|soil_borings|borings_historical|test_pits|monitoring_wells|xrf_)/.test(id) },
  { name: "Geophysics", says: "The resistivity slice and its soundings, with the 2025 borings", has: id => /^base\/place_names$|^invest\/(tem_slice|tem_soundings|soil_borings_2025)/.test(id) },
  { name: "Just the photograph", says: "Nothing over the ground", has: () => false },
];

/** What has to change for each layer to stand as `want` says (`null`: leave it alone). */
export function moves(rows: readonly Row[], want: (l: Row) => { on: boolean; opacity?: number } | null): Move[] {
  return rows.flatMap(l => {
    const w = want(l);
    if (!w) return [];
    const opacity = w.opacity ?? l.opacity;
    return w.on === l.on && Math.abs(opacity - l.opacity) < 0.005 ? [] : [{ id: l.id, on: w.on, opacity, was: { on: l.on, opacity: l.opacity } }];
  });
}
/** The layers of a set on and every other of the project's off. */
export const bySet = (rows: readonly Row[], has: (id: string) => boolean): Move[] => moves(rows, l => (mine(l) ? null : { on: has(l.id) }));
/** One's own set: the same, each layer as strongly as it was kept. */
export const byOwn = (rows: readonly Row[], s: Own): Move[] => moves(rows, l => (mine(l) ? null : s.on[l.id] === undefined ? { on: false } : { on: true, opacity: s.on[l.id]! }));
/** One layer alone in its group — or, with `all`, alone of all the project's layers. */
export const alone = (rows: readonly Row[], id: string, all: boolean): Move[] => {
  const it = rows.find(l => l.id === id);
  return it ? moves(rows, l => (l.id === id ? { on: true } : l.group === it.group || (all && !mine(l)) ? { on: false } : null)) : [];
};
/** The project's layers as the pack declares them. */
export const usual = (rows: readonly Row[]): Move[] => moves(rows, l => (mine(l) ? null : { on: !!l.usual[0], opacity: l.usual[1] }));

/** What standing these moves would leave, written down as a step to come back from. */
export function step(name: string, rows: readonly Row[], m: Move[]): Step {
  const to = new Map(m.map(x => [x.id, x.on]));
  return { name, moves: m, after: Object.fromEntries(rows.map(l => [l.id, (to.get(l.id) ?? l.on) ? 1 : 0])) };
}
/** Whether the switches still stand as a step left them (a layer that has come since says nothing; one that has gone, neither). */
export const stands = (s: Step, rows: readonly Row[]): boolean => rows.every(l => s.after[l.id] === undefined || !!s.after[l.id] === l.on);
/** The moves that take a step back. A layer whose strength it did not change keeps the one it has now. */
export const back = (s: Step, rows: readonly Row[]): Move[] => {
  const m = new Map(s.moves.map(x => [x.id, x]));
  return moves(rows, l => { const x = m.get(l.id); return x ? { on: x.was.on, opacity: Math.abs(x.was.opacity - x.opacity) < 0.005 ? l.opacity : x.was.opacity } : null; });
};

/** The set that is what is on now: its name, or null. (An own set of the same layers before one that comes with the app.) */
export function nowIs(rows: readonly Row[], own: readonly Own[]): string | null {
  const theirs = rows.filter(l => !mine(l));
  const same = (has: (id: string) => boolean) => theirs.every(l => l.on === has(l.id));
  return own.find(s => same(id => s.on[id] !== undefined))?.name ?? SETS.find(s => same(s.has))?.name ?? null;
}

const n = (k: number, one: string, many = one + "s") => `${k} ${k === 1 ? one : many}`;
/** How what is shown differs from the usual, in words; "" when it does not. */
export function unusual(rows: readonly Row[]): string {
  const theirs = rows.filter(l => !mine(l));
  const more = theirs.filter(l => l.on && !l.usual[0]).length, less = theirs.filter(l => !l.on && l.usual[0]).length;
  const faint = theirs.filter(l => l.on && Math.abs(l.opacity - l.usual[1]) > 0.005).length;
  const said = [more ? `${n(more, "layer")} on beyond the usual` : "", less ? (more ? `${less} of the usual off` : `${less} of the usual layers off`) : "", faint ? (more || less ? `${faint} at another strength` : `${n(faint, "layer")} at another strength`) : ""].filter(Boolean);
  return said.join(", ");
}

const OWN = "sbv2.sets.v1", BACK = "sbv2.layerback.v1", MOST = 12;
/** One's own sets as they were kept (a broken record is none). */
export function readOwn(text: string | null): Own[] {
  try {
    const j = JSON.parse(text ?? "[]") as Own[];
    return Array.isArray(j) ? j.filter(s => s && typeof s.name === "string" && s.name && s.on && typeof s.on === "object").map(s => ({ name: s.name, on: Object.fromEntries(Object.entries(s.on).filter(([, v]) => Number(v) > 0).map(([k, v]) => [k, Math.min(1, Number(v))])) })) : [];
  } catch { return []; }
}
/** The steps as they were kept. */
export function readSteps(text: string | null): Step[] {
  try {
    const j = JSON.parse(text ?? "[]") as Step[];
    return Array.isArray(j) ? j.filter(s => s && typeof s.name === "string" && Array.isArray(s.moves) && s.moves.every(m => typeof m.id === "string" && m.was) && s.after && typeof s.after === "object") : [];
  } catch { return []; }
}

// ------------------------------------------------------------------ the panel's part of it

export type Deps = {
  /** Every layer as it now stands. */
  rows(): Row[];
  set(id: string, on: boolean, opacity: number): void;
  /** The layers have been moved: draw, remember, say. */
  done(): void;
  say(text: string, ms?: number): void;
};
export type Presets = {
  /** The sets there are: the app's, then one's own. */
  sets(): { name: string; says: string; own: boolean }[];
  /** Say how things stand (with every drawing of the panel). */
  render(rows: Row[]): void;
  apply(name: string): boolean;
  alone(id: string, all: boolean): void;
  back(): boolean;
  usual(): void;
  save(name: string): string;
};

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export function attachPresets(panel: HTMLElement, d: Deps): Presets {
  let own: Own[] = [], steps: Step[] = [], open = false, naming = false, known = false;
  try { own = readOwn(localStorage.getItem(OWN)); steps = readSteps(localStorage.getItem(BACK)); } catch { /* a browser that keeps nothing still switches layers */ }
  const keep = () => { try { localStorage.setItem(OWN, JSON.stringify(own)); if (steps.length) localStorage.setItem(BACK, JSON.stringify(steps)); else localStorage.removeItem(BACK); } catch { /* not kept */ } };

  const make = (name: string, m: Move[]) => {
    if (!m.length) return false;
    steps = [...steps.slice(-MOST + 1), step(name, d.rows(), m)];
    for (const x of m) d.set(x.id, x.on, x.opacity);
    keep();
    d.done();
    return true;
  };
  const top = (rows: Row[]): Step | null => {
    // a step the switches have moved on from takes every one before it along: they led to a state that is gone
    if (steps.length && !stands(steps.at(-1)!, rows)) { steps = []; keep(); }
    return steps.at(-1) ?? null;
  };

  // the button beside the panel's name, and what it opens
  const head = panel.querySelector("header")!;
  const btn = el("button", "sets", "Presets");
  btn.title = "The layers for a piece of work, all at once: the ones that come with the app, and your own";
  btn.setAttribute("aria-expanded", "false");
  btn.setAttribute("aria-controls", "layerSets");
  head.insertBefore(btn, head.querySelector(".close"));
  const line = el("p", "stand");
  const text = el("span"), backB = el("button", "back", "Back"), usualB = el("button", "usual", "Back to the usual");
  backB.title = "Every layer as it was before";
  usualB.title = "The layers this opens with on a first visit";
  line.append(text, backB, usualB);
  line.hidden = true;
  const box = el("div", "setbox");
  box.id = "layerSets";
  box.setAttribute("role", "group");
  box.setAttribute("aria-label", "Presets");
  box.hidden = true;
  head.after(line, box);

  const self: Presets = {
    sets: () => [...SETS.map(s => ({ name: s.name, says: s.says, own: false })), ...own.map(s => ({ name: s.name, says: "", own: true }))],
    render(rows) {
      if (!rows.length) return;
      // a step back to what is, after all, the usual is not worth offering on another day
      if (!known) { known = true; if (steps.length && !unusual(rows)) { steps = []; keep(); } }
      const t = top(rows), odd = unusual(rows);
      line.hidden = !t && !odd;
      text.textContent = t ? t.name : odd;
      if (t) text.title = odd; else text.removeAttribute("title");
      const inBack = document.activeElement === backB, inUsual = document.activeElement === usualB;
      backB.hidden = !t;
      usualB.hidden = !odd;
      // the button just pressed has gone: the keyboard goes to the one beside it, or to the one that opens the sets
      if ((inBack && (!t || line.hidden)) || (inUsual && (!odd || line.hidden))) (!line.hidden && t ? backB : !line.hidden && odd ? usualB : btn).focus({ preventScroll: true });
      if (!box.hidden) chips(rows);
    },
    apply(name) {
      const o = own.find(s => s.name === name), s = SETS.find(x => x.name === name);
      if (!o && !s) { d.say(`There is no preset called ${name}.`); return false; }
      const rows = d.rows();
      const gone = o ? Object.keys(o.on).filter(id => !rows.some(l => l.id === id)).length : 0;
      if (!make(name, o ? byOwn(rows, o) : bySet(rows, s!.has))) d.say(`${name} is what is shown.`);
      else if (gone) d.say(`${name}: ${n(gone, "layer")} of it ${gone === 1 ? "is" : "are"} no longer here.`, 5000);
      return true;
    },
    alone(id, all) {
      const rows = d.rows(), l = rows.find(x => x.id === id);
      if (l && !make(`Only ${plain(l.label)}`, alone(rows, id, all))) d.say(`${plain(l.label)} is the only one on${all ? "" : " in its group"}.`);
    },
    back() {
      const rows = d.rows(), t = top(rows);
      if (!t) return false;
      steps = steps.slice(0, -1);
      for (const x of back(t, rows)) d.set(x.id, x.on, x.opacity);
      keep();
      d.done();
      return true;
    },
    usual() { make("The usual layers", usual(d.rows())); },
    save(name) {
      const as = name.trim().slice(0, 60);
      if (!as) return "A preset is kept under a name.";
      if (SETS.some(s => s.name.toLowerCase() === as.toLowerCase())) return `${as} comes with the app: another name.`;
      const again = own.some(s => s.name === as);
      own = [...own.filter(s => s.name !== as), { name: as, on: Object.fromEntries(d.rows().filter(l => !mine(l) && l.on).map(l => [l.id, Math.round(l.opacity * 100) / 100])) }].sort((a, b) => a.name.localeCompare(b.name, "en", { numeric: true }));
      keep();
      d.say(again ? `${as} is now what is shown.` : `Kept as ${as}.`);
      return "";
    },
  };

  let drawn = "";
  const chips = (rows: Row[]) => {
    const is = nowIs(rows, own);
    const says = JSON.stringify([is, own.map(s => s.name), naming]);
    if (says === drawn) return;
    const on = document.activeElement instanceof HTMLElement && box.contains(document.activeElement) ? document.activeElement.dataset.k : undefined;
    drawn = says;
    const chip = (name: string, title: string) => {
      const b = el("button", "chip", name);
      b.dataset.k = name;
      b.title = title;
      b.setAttribute("aria-pressed", String(is === name));
      b.onclick = () => { self.apply(name); };
      return b;
    };
    const mineNow = own.map(s => {
      const w = el("span", "own");
      const x = el("button", "x", "×");
      x.title = `Forget ${s.name}`;
      x.setAttribute("aria-label", x.title);
      x.onclick = () => { own = own.filter(o => o !== s); keep(); d.say(`${s.name} forgotten.`); chips(d.rows()); box.querySelector<HTMLElement>(".save")?.focus({ preventScroll: true }); };
      w.append(chip(s.name, `${n(Object.keys(s.on).length, "layer")}, kept in this browser`), x);
      return w;
    });
    const save = el(naming ? "form" : "button", naming ? "naming" : "chip save", naming ? "" : "Save current as…");
    save.dataset.k = "+";
    if (save instanceof HTMLFormElement) {
      const name = el("input");
      name.placeholder = "Name";
      name.maxLength = 60;
      name.spellcheck = false;
      name.setAttribute("aria-label", "A name for the layers that are on");
      const ok = el("button", "chip", "Save");
      const why = el("em");
      why.setAttribute("role", "status");
      const shut = () => { naming = false; chips(d.rows()); box.querySelector<HTMLElement>(".save")?.focus({ preventScroll: true }); };
      save.onsubmit = e => { e.preventDefault(); const no = self.save(name.value); if (no) { why.textContent = no; name.focus(); } else shut(); };
      name.onkeydown = e => { if (e.key === "Escape") { e.stopPropagation(); shut(); } };
      save.append(name, ok, why);
      queueMicrotask(() => name.focus({ preventScroll: true }));
    } else save.onclick = () => { naming = true; chips(d.rows()); };
    box.replaceChildren(...SETS.map(s => chip(s.name, s.says)), ...mineNow, save);
    if (on && !naming) box.querySelector<HTMLElement>(`[data-k="${CSS.escape(on)}"]`)?.focus({ preventScroll: true });
  };
  const show = (to: boolean) => {
    open = to;
    naming = false;
    drawn = "";
    box.hidden = !open;
    btn.setAttribute("aria-expanded", String(open));
    if (open) chips(d.rows());
  };
  btn.onclick = () => show(!open);
  box.onkeydown = e => { if (e.key === "Escape") { e.stopPropagation(); show(false); btn.focus({ preventScroll: true }); } };
  backB.onclick = () => { self.back(); };
  usualB.onclick = () => { self.usual(); };
  return self;
}
