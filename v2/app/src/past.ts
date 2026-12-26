// The site through time: the photograph on the ground, year by year, from a
// strip at the foot of the view.
//
// It changes what the ground wears and nothing else: the ground itself, the
// layers, the tools and every number are what they were. What is shown is
// always said — its day, what it is and whose — on the strip, on either side of
// the line when two are compared, and in any picture taken of the view. The
// strip away, the ground wears the survey's own photograph again.
//
// Nothing of an earlier photograph is fetched until the strip is opened and a
// year is looked at.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Ground } from "./ground.ts";
import type { Stream } from "./stream.ts";
import { typingIn } from "./typing.ts";
import { type Photo, NOW, between, dayOf, eased, said, signed } from "./pasttime.ts";

type Side = { a: string; b: string; share: number; line: number | null };
type Shown = { shown: Side; waiting: boolean; tiles: number };
export type Past = {
  /** Has the pack any? */
  any(): boolean;
  open(year?: string): Promise<boolean>;
  close(): void;
  toggle(): void;
  isOpen(): boolean;
  /** Go to a photograph by its year (`"1958"`, `"Now"`), at once or passing through the ones between. */
  go(label: string, slowly?: boolean): boolean;
  /** Two of them, one on each side of a line down the view; or no longer. */
  compare(on: boolean, left?: string, right?: string): void;
  /** Where the line is, 0 to 1 across the view. */
  line(at: number): void;
  frame(): void;
  said(): string[];
  /** What a link says of it: `"1958"`, `"1958|Now"`, or nothing; and a link opened. */
  link(): string;
  follow(years: string[]): Promise<void>;
  state(): Shown & { stops: string[]; at: number[]; compare: boolean };
};

const SLIDE_MS = 420;
let signs: () => string[] = () => [];
let lineAt: () => number | null = () => null;

/** Write on a picture of the view which photograph the ground in it wears; nothing when it is the survey's own. */
export function signPast(g: CanvasRenderingContext2D, w: number, h: number, k: number): void {
  const says = signs(), line = lineAt();
  if (!says.length) return;
  g.save();
  g.font = `600 ${Math.round(13 * k)}px system-ui, sans-serif`;
  const put = (text: string, x: number, y: number, max: number) => {
    g.textAlign = "left";
    g.fillStyle = "rgba(0,0,0,0.6)";
    g.fillText(text, x + k, y + k, max);
    g.fillStyle = "rgba(255,255,255,0.92)";
    g.fillText(text, x, y, max);
  };
  if (line !== null && says.length === 2) {
    const x = Math.round(line * w);
    g.fillStyle = "rgba(255,255,255,0.9)";
    g.fillRect(x - Math.round(k), 0, Math.round(2 * k), h);
    if (x > 60 * k) put(says[0]!, 10 * k, 22 * k, x - 20 * k);
    if (w - x > 60 * k) put(says[1]!, x + 10 * k, 22 * k, w - x - 20 * k);
  } else put(says[0]!, 10 * k, h - 10 * k, w - 230 * k);
  g.restore();
}
/** The same, for a caption. */
export const pastSaid = (): string => signs().map(s => s.replace(/^Photograph/, "photograph on the ground")).join("; ");

export function attachPast(canvas: HTMLCanvasElement, engine: Engine, stream: Stream, ground: Ground, kick: () => void, say: (text: string, ms?: number) => void): Past {
  const any = () => engine.chunk_name("past") !== undefined;
  const make = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = "") => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };

  // ---- the button that opens it, beside the view's own
  const btn = make("button");
  btn.id = "pastBtn";
  btn.title = "The site through time: earlier photographs (Y)";
  btn.setAttribute("aria-label", "The site through time");
  btn.setAttribute("aria-pressed", "false");
  btn.innerHTML = `<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"><path d="M4.500 12a7.500 7.500 0 1 0 2.300-5.400M4.500 4.500v3.200h3.200M12 8v4.300l2.800 1.700" fill="none" stroke="currentColor" stroke-width="1.700" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
  btn.hidden = !any();
  document.getElementById("nav")!.append(btn);

  // ---- the strip
  const el = make("section", "glass");
  el.id = "past";
  el.hidden = true;
  el.setAttribute("aria-label", "The site through time");
  const head = make("header");
  const date = make("b"), what = make("span", "what"), wait = make("em", "wait");
  const cmp = make("button", "cmp", "Compare");
  cmp.type = "button";
  cmp.title = "Two photographs, one on each side of a line down the view";
  cmp.setAttribute("aria-pressed", "false");
  const trees = make("button", "trees", "Today's trees");
  trees.type = "button";
  trees.title = "Stand the trees and buildings of 2024 on the earlier photograph";
  trees.setAttribute("aria-pressed", "false");
  const cross = make("button", "close", "×");
  cross.type = "button";
  cross.title = "Back to the survey's own photograph (Esc)";
  cross.setAttribute("aria-label", "Close");
  head.append(date, what, wait, trees, cmp, cross);
  const track = make("div", "track");
  const rail = make("i");
  track.append(rail);
  const thumb = (name: string) => {
    const t = make("button", "thumb");
    t.type = "button";
    t.setAttribute("role", "slider");
    t.setAttribute("aria-label", name);
    track.append(t);
    return t;
  };
  const thumbs = [thumb("Year"), thumb("Year on the right")] as const;
  thumbs[1].hidden = true;
  el.append(head, track);
  document.body.append(el);

  // ---- the line, and what is on either side of it
  const wipe = make("div");
  wipe.id = "wipe";
  wipe.hidden = true;
  const grip = make("button");
  grip.type = "button";
  grip.setAttribute("role", "slider");
  grip.setAttribute("aria-label", "The line between the two photographs");
  grip.innerHTML = `<svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><path d="M9 7 4 12l5 5M15 7l5 5-5 5" fill="none" stroke="currentColor" stroke-width="1.900" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
  const tags = [make("span", "tag l"), make("span", "tag r")] as const;
  wipe.append(tags[0], tags[1], grip);
  // (straight after the view, so that every panel stands in front of it)
  canvas.after(wipe);

  let stops: Photo[] = [NOW];
  /** Where each thumb is along the stops; the second only when two are compared. */
  const at: [number, number] = [0, 0];
  let comparing = false, line = 0.5, open = false, stands = false, loading: Promise<boolean> | null = null;
  const last = () => stops.length - 1;
  const of = (id: string) => stops.find(s => s.id === id);

  const ask = () => {
    if (!open) { engine.set_past("", "", 0, -1, stands); kick(); return; }
    const p = between(stops, at[0]);
    if (comparing) engine.set_past(stops[Math.round(at[0])]!.id, stops[Math.round(at[1])]!.id, 0, line, stands);
    else engine.set_past(p.a, p.b, p.share, -1, stands);
    // (a year asked for is a photograph asked for: a ground that wears its slope takes the picture on again)
    if (ground.said().wear !== "photo" && (comparing || Math.abs(at[0] - last()) > 0.05)) ground.set("photo", ground.said().contours);
    kick();
    paint();
  };

  const seen = (): Shown => JSON.parse(engine.past()) as Shown;
  let wrote = "";
  function paint(): void {
    if (!open) return;
    const s = seen(), n = Math.max(last(), 1);
    const plan = (engine.camera()[4] ?? 90) > 86.5;
    const key = JSON.stringify([plan, s.shown, s.waiting, at, comparing, line, stands, stops.length, ground.said().wear, comparing && [canvas.clientWidth, document.getElementById("layers")?.hidden]]);
    if (key === wrote) return;
    wrote = key;
    for (const [k, t] of thumbs.entries()) {
      t.style.left = `${(at[k]! / n) * 100}%`;
      const p = stops[Math.round(at[k]!)]!;
      t.setAttribute("aria-valuemin", "0");
      t.setAttribute("aria-valuemax", String(last()));
      t.setAttribute("aria-valuenow", String(Math.round(at[k]!)));
      t.setAttribute("aria-valuetext", said(p));
    }
    const on = new Set(comparing ? [Math.round(at[0]), Math.round(at[1])] : [Math.round(at[0])]);
    for (const [i, b] of [...track.querySelectorAll<HTMLElement>(".stop")].entries()) b.classList.toggle("on", on.has(i));
    // what is ON THE VIEW is what is said; what is still on its way is said to be
    const [a, b] = [of(s.shown.a) ?? NOW, of(s.shown.b) ?? NOW];
    if (comparing) {
      date.textContent = `${a.label} | ${b.label}`;
      what.textContent = `${dayOf(a.date)}, ${a.by} | ${dayOf(b.date)}, ${b.by}`;
      what.title = [a, b].map(about).join("\n\n");
      tags[0].textContent = said(a);
      tags[1].textContent = said(b);
    } else {
      const p = s.shown.share > 0.5 ? b : a;
      date.textContent = s.shown.share > 0 && s.shown.a !== s.shown.b ? `${a.label} → ${b.label}` : p.id ? p.label : "Now";
      what.textContent = `${said(p)}${p.id ? ` · within ${p.within_ft} ft` : ""}`;
      what.title = about(p);
    }
    const wear = ground.said().wear;
    wait.textContent = wear !== "photo" ? "The ground wears a reading of the lidar" : s.waiting ? "loading…" : "";
    const old = s.shown.a !== "" || s.shown.b !== "";
    // (in plan no tree is drawn, today's or any)
    trees.hidden = !old || plan;
    trees.setAttribute("aria-pressed", String(stands));
    cmp.setAttribute("aria-pressed", String(comparing));
    wipe.hidden = !comparing;
    wipe.style.left = `${line * 100}%`;
    // (a tag has the room its side of the line leaves it, clear of the layers panel and of the view's own buttons)
    if (comparing) {
      const w = canvas.clientWidth, panel = document.getElementById("layers"), nav = document.getElementById("nav");
      const room = [line * w - 24 - (panel?.offsetParent ? Math.max(0, panel.getBoundingClientRect().right) : 0), (1 - line) * w - 24 - (nav && nav.offsetTop < 140 ? w - nav.getBoundingClientRect().left : 0)];
      for (const [k, t] of tags.entries()) { t.style.maxWidth = `${Math.max(0, room[k]!)}px`; t.classList.toggle("none", room[k]! < 90); }
    }
    grip.setAttribute("aria-valuemin", "0");
    grip.setAttribute("aria-valuemax", "100");
    grip.setAttribute("aria-valuenow", String(Math.round(line * 100)));
  }
  const about = (p: Photo) => p.id ? `${p.source}\n${p.native}, shown at ${p.pixel_ft} ft a pixel\n${p.via}\n${p.licence}\nPlace: ${p.placed}` : `${p.source}, 30 January 2024`;

  // ---- moving along it
  let slide = 0;
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const slideTo = (k: 0 | 1, to: number, slowly = true) => {
    cancelAnimationFrame(slide);
    const from = at[k], t0 = performance.now(), goal = Math.min(Math.max(to, 0), last());
    if (!slowly || still.matches || comparing) { at[k] = goal; ask(); return; }
    // (from far off it goes no slower: the ones between go by)
    const ms = SLIDE_MS * Math.min(3, Math.max(1, Math.abs(goal - from)));
    const step = (now: number) => {
      const t = (now - t0) / ms;
      at[k] = t >= 1 ? goal : eased(from, goal, t);
      ask();
      if (t < 1) slide = requestAnimationFrame(step);
    };
    slide = requestAnimationFrame(step);
  };
  const place = (x: number) => { const r = rail.getBoundingClientRect(); return Math.min(Math.max((x - r.left) / Math.max(r.width, 1), 0), 1) * last(); };
  track.addEventListener("pointerdown", e => {
    if (e.button) return;
    e.preventDefault();
    cancelAnimationFrame(slide);
    const p = place(e.clientX);
    // the thumb under the hand, or the nearer of the two (on one another: the one on the side pressed)
    const own = thumbs.indexOf(e.target as HTMLButtonElement);
    const k = (!comparing ? 0 : own >= 0 && at[0] !== at[1] ? own : Math.abs(p - at[0]) < Math.abs(p - at[1]) || (at[0] === at[1] && p < at[0]) ? 0 : 1) as 0 | 1;
    thumbs[k].focus({ preventScroll: true });
    track.setPointerCapture(e.pointerId);
    let moved = false;
    const x0 = e.clientX;
    const move = (m: PointerEvent) => {
      if (!moved && Math.abs(m.clientX - x0) < 4) return;
      moved = true;
      at[k] = comparing ? Math.round(place(m.clientX)) : place(m.clientX);
      ask();
    };
    const up = (u: PointerEvent) => {
      track.removeEventListener("pointermove", move);
      track.removeEventListener("pointerup", up);
      track.removeEventListener("pointercancel", up);
      // it comes to rest on a photograph, not between two
      slideTo(k, Math.round(moved ? at[k] : place(u.clientX)));
    };
    track.addEventListener("pointermove", move);
    track.addEventListener("pointerup", up);
    track.addEventListener("pointercancel", up);
  });
  for (const [k, t] of thumbs.entries()) t.addEventListener("keydown", e => {
    const by = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, PageUp: 3, PageDown: -3, Home: -99, End: 99 }[e.key];
    if (by === undefined) return;
    // (the view's own arrows pan the ground: on a thumb they are the thumb's)
    e.preventDefault();
    e.stopPropagation();
    slideTo(k as 0 | 1, Math.round(at[k as 0 | 1]) + by);
  });

  // ---- the line
  const setLine = (v: number) => { line = Math.min(Math.max(v, 0.02), 0.98); ask(); };
  grip.addEventListener("pointerdown", e => {
    if (e.button) return;
    e.preventDefault();
    grip.focus({ preventScroll: true });
    grip.setPointerCapture(e.pointerId);
    const r = canvas.getBoundingClientRect(), off = e.clientX - (r.left + line * r.width);
    const move = (m: PointerEvent) => setLine((m.clientX - off - r.left) / Math.max(r.width, 1));
    const up = () => { grip.removeEventListener("pointermove", move); grip.removeEventListener("pointerup", up); grip.removeEventListener("pointercancel", up); };
    grip.addEventListener("pointermove", move);
    grip.addEventListener("pointerup", up);
    grip.addEventListener("pointercancel", up);
  });
  grip.addEventListener("keydown", e => {
    const by = { ArrowLeft: -0.02, ArrowRight: 0.02 }[e.key];
    if (by === undefined) return;
    e.preventDefault();
    e.stopPropagation();
    setLine(line + by);
  });

  const compare = (on: boolean, left?: string, right?: string) => {
    if (on === comparing && !left && !right) return;
    cancelAnimationFrame(slide);
    const find = (l: string | undefined) => { const i = l === undefined ? -1 : stops.findIndex(s => s.label === l); return i < 0 ? undefined : i; };
    if (on) {
      const here = Math.round(at[0]);
      // the one being looked at against the survey's own; from the survey's own, the oldest there is against it
      at[0] = find(left) ?? (here === last() ? 0 : here);
      at[1] = find(right) ?? last();
    } else at[0] = Math.round(at[0]);
    comparing = on;
    thumbs[1].hidden = !on;
    thumbs[0].setAttribute("aria-label", on ? "Year on the left" : "Year");
    el.classList.toggle("two", on);
    ask();
  };
  cmp.onclick = () => compare(!comparing);
  trees.onclick = () => { stands = !stands; ask(); };

  // ---- opened, and away
  const load = async (): Promise<boolean> => {
    const list = await stream.json<Photo[]>("past").catch(() => null);
    if (!list?.length) return false;
    stops = [...list, NOW];
    at[0] = at[1] = last();
    for (const b of track.querySelectorAll(".stop")) b.remove();
    for (const [i, s] of stops.entries()) {
      const b = make("span", "stop");
      b.style.left = `${(i / last()) * 100}%`;
      b.innerHTML = `<u></u><b>${s.id ? `<span>${s.label.slice(0, 2)}</span>${s.label.slice(2)}` : s.label}</b>`;
      track.insertBefore(b, thumbs[0]);
    }
    return true;
  };
  const openIt = async (year?: string): Promise<boolean> => {
    if (!any()) { say("This copy has no earlier photographs."); return false; }
    if (stops.length < 2) {
      loading ??= load().finally(() => { loading = null; });
      if (!(await loading)) { say("The list of photographs did not load.", 3600); return false; }
    }
    open = true;
    wrote = "";
    el.hidden = false;
    btn.setAttribute("aria-pressed", "true");
    document.body.classList.add("timed");
    if (year) go(year, false); else ask();
    thumbs[0].focus({ preventScroll: true });
    return true;
  };
  const close = () => {
    if (!open) return;
    cancelAnimationFrame(slide);
    if (comparing) compare(false);
    open = false;
    stands = false;
    at[0] = at[1] = last();
    ask();
    el.hidden = true;
    wipe.hidden = true;
    btn.setAttribute("aria-pressed", "false");
    document.body.classList.remove("timed");
    if (el.contains(document.activeElement) || document.activeElement === grip) canvas.focus({ preventScroll: true });
  };
  const go = (label: string, slowly = true): boolean => {
    const i = stops.findIndex(s => s.label === label);
    if (i < 0) return false;
    slideTo(0, i, slowly);
    return true;
  };
  const toggle = () => { if (open) close(); else void openIt(); };
  btn.onclick = toggle;
  cross.onclick = close;
  el.addEventListener("keydown", e => { if (e.key === "Escape") { e.stopPropagation(); close(); } });
  grip.addEventListener("keydown", e => { if (e.key === "Escape") { e.stopPropagation(); close(); } });
  addEventListener("keydown", e => {
    if (e.ctrlKey || e.metaKey || e.altKey || e.key.toLowerCase() !== "y" || typingIn(e)) return;
    toggle();
  });

  signs = () => (open && ground.said().wear === "photo" ? signed(seen().shown, id => stops.find(s => s.id === id)) : []);
  lineAt = () => (open ? seen().shown.line : null);

  return {
    any, open: openIt, close, toggle, isOpen: () => open, go, compare, line: setLine, frame: paint, said: () => signs(),
    link: () => (!open ? "" : comparing ? `${stops[Math.round(at[0])]!.label}|${stops[Math.round(at[1])]!.label}` : Math.round(at[0]) === last() ? "" : stops[Math.round(at[0])]!.label),
    follow: async ([a, b]) => { if (any() && a && (await openIt(a)) && b) compare(true, a, b); },
    state: () => ({ ...seen(), stops: stops.map(s => s.label), at: [...at], compare: comparing }),
  };
}
