// Tours: views in order, played as one movement of the camera (sbmm-core,
// tour.rs), with what is said over each; made here, kept here, and saved as a
// video (video.ts). They live in the Views panel, beside the views they are
// made of; the player is a line at the foot of the view while one is in hand.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import { type Stop, type Tour, DWELL, DWELLS, MOST_STOPS, MOST_TOURS, SAYS_MAX, added, builtIn, clock, dwellOf, moved, plainTours, readTours, saidAt, stopOf, toursOf, writeTours } from "./tourstore.ts";
import { type Named, type Pose, type Site, NAME_MAX, nameOf } from "./viewstore.ts";
import { type Studio, SIZES, films, shoot } from "./video.ts";
import { typingIn } from "./typing.ts";
import { carry } from "./carry.ts";

const TOURS = "sbv2.tours.v1";
/** The view turning once, as a film: how long, and the angle a plan view is seen from for it. */
const ROUND_S = 24;
const ROUND_DOWN = 37.8;
/** The pointer still for this long while a tour plays, and the page's own panels go from in front of it, ms. */
const QUIET_MS = 2200;

export type Tours = {
  frame(): void;
  /** The list in the Views panel, as it is now. */
  paint(): void;
  list(): { name: string; own: boolean; seconds: number }[];
  play(name: string): boolean;
  /** A tour made of these views, in this order; none: of every saved view. Answers "" or why not. */
  make(name: string, stops: Stop[]): string;
  stop(): void;
  active(): boolean;
  recording(): boolean;
  /** Save the tour in hand (or, with none, the view turning once) as a video. Resolves to the file, or null when called off or refused (which is said). */
  record(o?: { size?: string; seconds?: number; realtime?: boolean; keep?: boolean }): Promise<{ blob: Blob; kind: string; how: string; name: string } | null>;
  cancel(): void;
  state(): { name: string; t: number; seconds: number; running: boolean; away: boolean; stop: number; said: string } | null;
};

const store = {
  get(): string | null { try { return localStorage.getItem(TOURS); } catch { return null; } },
  set(v: string): boolean { try { localStorage.setItem(TOURS, v); return true; } catch { return false; } },
  del(): void { try { localStorage.removeItem(TOURS); } catch { /* nothing to forget */ } },
};
const ICON = {
  play: `<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true"><path d="M4 2.500v11l9-5.500z" fill="currentColor"/></svg>`,
  hold: `<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true"><path d="M4 2.500h3v11H4zM9 2.500h3v11H9z" fill="currentColor"/></svg>`,
  back: `<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true"><path d="M12.500 3v10L5.500 8zM3.500 3h1.700v10H3.500z" fill="currentColor"/></svg>`,
  next: `<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true"><path d="M3.500 3v10l7-5zM10.800 3h1.700v10h-1.700z" fill="currentColor"/></svg>`,
};

export function attachTours(canvas: HTMLCanvasElement, engine: Engine, stream: Stream, kick: () => void, o: {
  site: Site; home: Pose; say(text: string, ms?: number): void;
  views(): Named[]; pose(): Pose; nextName(): string;
  /** Whose the picture is, written in its corner as a saved picture's is. */
  sign(g: CanvasRenderingContext2D, w: number, h: number, k: number): void;
  hold: Studio["hold"];
  /** The tours are part of the Views panel: where in it, and to put it away. */
  into: HTMLElement; shut(): void;
  busy(): boolean;
}): Tours {
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };
  const button = (cls: string, text: string, title: string, act: () => void) => { const b = el("button", cls, text); b.type = "button"; b.title = title; b.onclick = act; return b; };

  // ---- what is kept
  const own = (): Tour[] => readTours(store.get(), o.site);
  const built = builtIn(o.home);
  const every = (): Tour[] => [...built, ...own().filter(t => !built.some(b => b.name === t.name))];
  const put = (l: Tour[]) => { if (l.length) { if (!store.set(writeTours(l))) o.say("The browser has no room to keep the tour.", 3600); } else store.del(); };
  const change = (name: string, f: (t: Tour) => Tour | null) => { put(own().flatMap(t => { if (t.name !== name) return [t]; const n = f(t); return n ? [n] : []; })); paint(); };
  carry("tours", {
    out: () => { const l = own(); return l.length ? plainTours(l) : undefined; },
    take: v => {
      const r = added(own(), toursOf(v, o.site), MOST_TOURS, t => writeTours([t]));
      if (r.took) { put(r.list); paint(); }
      return r.took ? `${r.took} tour${r.took > 1 ? "s" : ""}` : "";
    },
  });
  const free = (want: string): string => { const base = nameOf(want) || "Tour"; let name = base; for (let n = 2; every().some(t => t.name === name); n++) name = `${base.slice(0, NAME_MAX - 4)} ${n}`; return name; };
  const make: Tours["make"] = (name, stops) => {
    const l = own();
    const why = l.length >= MOST_TOURS ? `${MOST_TOURS} tours are kept: remove one first.` : "";
    if (why) { o.say(why, 3600); return why; }
    put([...l, { name: free(name), stops: stops.slice(0, MOST_STOPS) }]);
    paint();
    return "";
  };

  // ---- the player
  let tour: Tour | null = null;
  let times: number[] = [];
  let lost = false;
  const flat = (t: Tour) => new Float64Array(t.stops.flatMap(s => [s.x, s.y, s.az, s.el, s.range, s.stand ? 1 : 0, s.dwell]));
  const lengths = new Map<string, number>();
  /** How long a tour is, worked out by the engine the once. */
  const secondsOf = (t: Tour): number => {
    const k = calm.matches + JSON.stringify(t.stops.map(s => [s.x, s.y, s.az, s.el, s.range, s.dwell]));
    if (!lengths.has(k)) lengths.set(k, engine.tour_length(flat(t), calm.matches));
    return lengths.get(k)!;
  };

  const bar = el("div", "glass");
  bar.id = "tour";
  bar.hidden = true;
  bar.setAttribute("role", "group");
  bar.setAttribute("aria-label", "Tour");
  const words = el("div");
  words.id = "tourSays";
  words.setAttribute("aria-live", "polite");
  const [title, says] = [el("b"), el("span")];
  words.append(title, says);
  const backBtn = button("ic", "", "The view before (←)", () => step(-1));
  const playBtn = button("ic play", "", "Play or hold (Space)", () => toggle());
  const nextBtn = button("ic", "", "The next view (→)", () => step(1));
  backBtn.innerHTML = ICON.back;
  nextBtn.innerHTML = ICON.next;
  for (const [b, name] of [[backBtn, "The view before"], [playBtn, "Play"], [nextBtn, "The next view"]] as const) b.setAttribute("aria-label", name);
  const scrub = el("input");
  scrub.type = "range";
  scrub.min = "0";
  scrub.step = "0.05";
  scrub.setAttribute("aria-label", "Where in the tour");
  const ticks = el("i", "ticks");
  const track = el("span", "track");
  track.append(ticks, scrub);
  const time = el("span", "time");
  const sizeIn = el("select");
  sizeIn.title = "The video's size";
  sizeIn.setAttribute("aria-label", "The video's size");
  for (const k of Object.keys(SIZES)) { const q = el("option", "", k); q.value = k; sizeIn.append(q); }
  const recBtn = button("rec", "Save video", "The tour as a video file, from its beginning", () => void record({ size: sizeIn.value }));
  const outBtn = button("close", "×", "Leave the tour (Esc)", () => stop());
  outBtn.setAttribute("aria-label", "Leave the tour");
  bar.append(backBtn, playBtn, nextBtn, track, time, sizeIn, recBtn, outBtn);
  // ---- while a film is being made: how it is going, and nothing under it can be touched
  const pane = el("div");
  pane.id = "filming";
  pane.hidden = true;
  const line = el("div", "glass");
  line.setAttribute("role", "status");
  const [howFar, gauge] = [el("span"), el("i")];
  const offBtn = button("", "Cancel", "Stop, and save nothing", () => cancel());
  line.append(el("em", "", "Saving video"), howFar, offBtn, gauge);
  pane.append(line);
  document.body.append(words, bar, pane);

  const play = (name: string): boolean => {
    const t = every().find(q => q.name === name);
    if (!t) return false;
    if (t.stops.length < 2) { o.say("A tour needs two views or more.", 3200); return false; }
    begin(t);
    engine.tour_run(true, calm.matches);
    o.shut();
    // (a card open on something is not what is being shown)
    document.getElementById("card")!.hidden = true;
    kick();
    return true;
  };
  function begin(t: Tour): void {
    tour = t;
    engine.tour_begin(flat(t), calm.matches);
    const s = engine.tour();
    times = Array.from(s.slice(5));
    scrub.max = String(s[1] ?? 0);
    ticks.replaceChildren(...t.stops.map((_, i) => { const m = el("b"); m.style.left = `${((times[i * 2]! + times[i * 2 + 1]!) / 2 / Math.max(1e-6, s[1] ?? 1)) * 100}%`; return m; }));
    bar.hidden = false;
    document.body.classList.add("ontour");
    lost = false;
    stir();
    show();
  }
  function stop(): void {
    if (!tour) return;
    tour = null;
    engine.tour_end();
    bar.hidden = true;
    speak(-1, 0);
    document.body.classList.remove("ontour", "touring", "quiet");
    kick();
  }
  function toggle(): void {
    const s = engine.tour();
    if (!tour || !s.length) return;
    engine.tour_run(!s[2], calm.matches);
    stir();
    show();
    kick();
  }
  /** To the middle of the view before, or the next; running on from there if it was running. */
  function step(by: number): void {
    const s = engine.tour();
    if (!tour || !s.length) return;
    const mid = (i: number) => (times[i * 2]! + times[i * 2 + 1]!) / 2, n = tour.stops.length;
    // (a view that has been on for a while is gone back to before the one before it is)
    let i = s[4]!;
    if (by > 0) i = s[0]! < mid(i) - 0.3 && s[0]! < times[i * 2]! ? i : i + 1;
    else i = s[0]! > mid(i) + 1.5 ? i : i - 1;
    engine.tour_go(mid(Math.max(0, Math.min(n - 1, i))), !!s[2], calm.matches);
    stir();
    show();
    kick();
  }
  scrub.oninput = () => { if (!tour) return; if (engine.tour()[2]) engine.tour_run(false, true); engine.tour_seek(Number(scrub.value), false); kick(); show(); };

  let spoken = "";
  const speak = (i: number, k: number) => {
    const s = i < 0 ? undefined : tour?.stops[i], text = s ? `${s.name}\n${s.says}` : "";
    if (text !== spoken) { spoken = text; if (text) { title.textContent = s!.name; says.textContent = s!.says; } }
    words.style.opacity = String(text.trim() ? k : 0);
  };
  const show = () => {
    const s = engine.tour();
    if (!tour || !s.length) return;
    const [t = 0, all = 0, on = 0, away = 0] = s;
    if (document.activeElement !== scrub || on) scrub.value = String(t);
    const said = `${clock(t)} / ${clock(all)}`;
    if (time.textContent !== said) time.textContent = said;
    if (playBtn.dataset["on"] !== String(on)) { playBtn.dataset["on"] = String(on); playBtn.innerHTML = on ? ICON.hold : ICON.play; playBtn.setAttribute("aria-label", on ? "Hold" : "Play"); }
    // (while the hand has the view the words are not about what is on it)
    const w = away ? { i: -1, k: 0 } : saidAt(times, t);
    speak(w.i, w.k);
    document.body.classList.toggle("touring", !!on);
    if (!on) document.body.classList.remove("quiet");
    if (away && !lost) stir();
    lost = !!away;
  };

  // ---- the page's own panels go from in front of a tour that is playing, until the pointer moves
  let quiet = 0;
  function stir(): void {
    clearTimeout(quiet);
    document.body.classList.remove("quiet");
    if (tour) quiet = window.setTimeout(() => { if (engine.tour()[2] && !bar.matches(":focus-within, :hover")) document.body.classList.add("quiet"); }, QUIET_MS);
  }
  for (const t of ["pointermove", "pointerdown", "keydown", "wheel"]) addEventListener(t, () => { if (tour) stir(); }, { capture: true, passive: true });

  document.addEventListener("keydown", e => {
    if (!pane.hidden) { if (e.key === "Escape") cancel(); e.preventDefault(); e.stopPropagation(); return; }
    if (!tour || e.ctrlKey || e.metaKey || e.altKey || typingIn(e) || engine.walk().length) return;
    if (e.key === "Escape") { if (o.busy()) return; stop(); }
    else if (e.code === "Space") { if (e.target instanceof HTMLButtonElement) return; toggle(); }
    else if (e.key === "ArrowLeft") step(-1);
    else if (e.key === "ArrowRight") step(1);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }, true);

  // ---- the film
  let called = false;
  const cancel = () => { called = true; };
  /** What a tour says over a picture of it, as it is said over the view: the name, and the line under it. */
  const over = (g: CanvasRenderingContext2D, w: number, h: number, t: number) => {
    const q = tour ? saidAt(times, t) : { i: -1, k: 0 }, s = q.i < 0 ? undefined : tour!.stops[q.i];
    if (!s || q.k <= 0 || !(s.name || s.says)) return;
    const u = h / 1080;
    g.save();
    g.globalAlpha = q.k;
    g.textAlign = "center";
    g.shadowColor = "rgba(0, 0, 0, 0.75)";
    g.shadowBlur = 14 * u;
    g.fillStyle = "#fff";
    const wide = w * 0.9;
    if (s.name) { g.font = `600 ${40 * u}px system-ui, sans-serif`; g.fillText(s.name, w / 2, h - (s.says ? 122 : 92) * u, wide); }
    if (s.says) { g.font = `400 ${27 * u}px system-ui, sans-serif`; g.fillStyle = "rgba(255, 255, 255, 0.92)"; g.fillText(s.says, w / 2, h - 78 * u, wide); }
    g.restore();
  };
  const record: Tours["record"] = async r => {
    if (!pane.hidden) return null;
    if (!films()) { o.say("This browser cannot save a video. A current Chrome, Edge, Firefox or Safari can.", 5000); return null; }
    // (or any size said outright, "640x360": an encoder wants both of them even)
    const asked = /^(\d{2,4})x(\d{2,4})$/.exec(r?.size ?? "");
    const size: [number, number] = asked ? [Number(asked[1]) & ~1, Number(asked[2]) & ~1] : SIZES[r?.size ?? "1080p"] ?? SIZES["1080p"]!;
    const was = tour, round = !was;
    if (engine.tour()[2]) engine.tour_run(false, true);
    const seen = engine.camera();
    const seconds = round ? engine.tour_round(r?.seconds ?? ROUND_S, ROUND_DOWN) : engine.tour()[1] ?? 0;
    const [cx = 0, cy = 0, , caz = 0, cel = 0, crange = 1] = seen;
    const upto = Math.min(seconds, r?.seconds ?? seconds), back = engine.tour()[0] ?? 0;
    if (!(upto > 0)) return null;
    called = false;
    pane.hidden = false;
    document.body.classList.add("filming");
    o.shut();
    howFar.textContent = `0 of ${Math.ceil(upto)} s`;
    gauge.style.width = "0";
    let out: Awaited<ReturnType<Tours["record"]>> = null;
    try {
      const got = await shoot({ canvas, engine, stream, hold: o.hold }, {
        size, seconds: upto,
        at: t => engine.tour_seek(t, true),
        sign: (g, w, h, t) => { if (!round) over(g, w, h, t); o.sign(g, w, h, h / 720); },
        told: (done, left) => {
          const wait = !Number.isFinite(left) ? "" : left > 90 ? ` · about ${Math.round(left / 60)} min left` : ` · about ${Math.max(1, Math.round(left))} s left`;
          howFar.textContent = `${Math.floor(done)} of ${Math.ceil(upto)} s${wait}`;
          gauge.style.width = `${(done / upto) * 100}%`;
        },
      }, () => called, r?.realtime);
      if (got) {
        const plain = (was?.name ?? "view").toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_|_$/g, "") || "tour";
        out = { ...got, name: `sbmm_${was ? "tour_" : ""}${plain}_${new Date().toISOString().slice(0, 10)}.${got.kind}` };
        if (r?.keep !== false) {
          const a = document.createElement("a");
          a.href = URL.createObjectURL(got.blob);
          a.download = out.name;
          a.click();
          setTimeout(() => URL.revokeObjectURL(a.href), 20000);
        }
        o.say(`Saved ${out.name} · ${Math.round(upto)} s · ${(got.blob.size / 1e6).toFixed(1)} MB`, 5000);
      } else o.say("The video was called off: nothing is saved.", 3000);
    } catch (e) {
      console.warn("the video", e);
      o.say(e instanceof Error ? e.message : "The video could not be made.", 6000);
    }
    pane.hidden = true;
    document.body.classList.remove("filming");
    // the tour is where it was before; a view that was only turned is put down as it was
    engine.tour_seek(round ? 0 : back, false);
    if (round) {
      engine.tour_end();
      if (!engine.walk().length) engine.fly(cx, cy, caz, cel, crange, 0);
    }
    show();
    kick();
    return out;
  };

  // ---- in the Views panel: the tours, and one of them open to be changed
  let open = "";
  function paint(): void {
    const box = o.into, mine = own(), rows: HTMLElement[] = [];
    for (const t of every()) {
      const yours = mine.some(m => m.name === t.name), row = el("div", "row");
      const go = button("go", "", t.stops.map(s => s.name).filter(Boolean).join(" · ") || `${t.stops.length} views`, () => void play(t.name));
      const s = t.stops.length > 1 ? secondsOf(t) : NaN;
      go.append(el("span", "", t.name), el("em", "", Number.isFinite(s) && s > 0 ? clock(s) : ""));
      row.append(go);
      if (yours) {
        const ed = button("x", "✎", "Its views, their time and what is said", () => { open = open === t.name ? "" : t.name; paint(); });
        ed.setAttribute("aria-label", `Change ${t.name}`);
        ed.setAttribute("aria-expanded", String(open === t.name));
        const x = button("x", "×", "Remove this tour", () => { if (open === t.name) open = ""; if (tour?.name === t.name) stop(); change(t.name, () => null); });
        x.setAttribute("aria-label", `Remove ${t.name}`);
        row.append(ed, x);
      } else {
        const cp = button("x", "⧉", "A copy of it to change", () => { const name = free(t.name); if (!make(name, t.stops)) { open = name; paint(); } });
        cp.setAttribute("aria-label", `Copy ${t.name}`);
        row.append(cp);
      }
      rows.push(row);
      if (yours && open === t.name) rows.push(editor(t));
    }
    const views = o.views();
    const add = button("new", views.length > 1 ? "New tour of the saved views" : "New tour from this view", "In the order they are listed; then each can be moved, timed and captioned", () => {
      const name = free("Tour");
      const v = o.views();
      if (!make(name, v.length > 1 ? v.map(stopOf) : [stopOf({ name: v[0]?.name ?? o.nextName(), ...o.pose() })])) { open = name; paint(); }
    });
    // (a tour being changed has more in a line than a list of names does)
    box.closest("aside")?.classList.toggle("wide", rows.some(r => r.className === "edit"));
    box.replaceChildren(...rows, add);
  }
  function editor(t: Tour): HTMLElement {
    const box = el("div", "edit");
    const name = el("input");
    name.type = "text";
    name.value = t.name;
    name.maxLength = NAME_MAX;
    name.setAttribute("aria-label", "The tour's name");
    name.onchange = () => { const n = nameOf(name.value); if (!n || n === t.name) { name.value = t.name; return; } const to = free(n); open = to; change(t.name, q => ({ ...q, name: to })); };
    box.append(name);
    const set = (i: number, part: Partial<Stop>) => change(t.name, q => ({ ...q, stops: q.stops.map((s, k) => (k === i ? { ...s, ...part } : s)) }));
    t.stops.forEach((s, i) => {
      const row = el("div", "stop"), top = el("div");
      const what = el("input");
      what.type = "text";
      what.value = s.name;
      what.maxLength = NAME_MAX;
      what.placeholder = `View ${i + 1}`;
      what.setAttribute("aria-label", `What view ${i + 1} is called`);
      what.onchange = () => set(i, { name: nameOf(what.value) });
      const secs = el("input", "secs");
      secs.type = "number";
      [secs.min, secs.max, secs.step] = [String(DWELLS[0]), String(DWELLS[1]), "1"];
      secs.value = String(s.dwell);
      secs.title = "Seconds on it (0: passed through)";
      secs.setAttribute("aria-label", `Seconds on view ${i + 1}`);
      secs.onchange = () => set(i, { dwell: dwellOf(secs.value.trim() === "" ? DWELL : Number(secs.value)) });
      const up = button("x", "↑", "Earlier", () => change(t.name, q => ({ ...q, stops: moved(q.stops, i, -1) })));
      const dn = button("x", "↓", "Later", () => change(t.name, q => ({ ...q, stops: moved(q.stops, i, 1) })));
      const x = button("x", "×", "Take it out", () => change(t.name, q => ({ ...q, stops: q.stops.filter((_, k) => k !== i) })));
      up.disabled = i === 0;
      dn.disabled = i === t.stops.length - 1;
      x.disabled = t.stops.length === 1;
      for (const [b, w] of [[up, "Earlier"], [dn, "Later"], [x, "Take out"]] as const) b.setAttribute("aria-label", `${w}: view ${i + 1}`);
      top.append(what, secs, el("em", "", "s"), up, dn, x);
      const cap = el("input");
      cap.type = "text";
      cap.value = s.says;
      cap.maxLength = SAYS_MAX;
      cap.placeholder = "Caption";
      cap.setAttribute("aria-label", `What is said at view ${i + 1}`);
      cap.onchange = () => set(i, { says: cap.value.replace(/\s+/g, " ").trim() });
      row.append(top, cap);
      box.append(row);
    });
    const foot = el("div", "foot");
    const push = (v: Named) => change(t.name, q => (q.stops.length >= MOST_STOPS ? (o.say(`${MOST_STOPS} views is as many as a tour has.`, 3200), q) : { ...q, stops: [...q.stops, stopOf(v)] }));
    foot.append(button("", "Add this view", "The view as it is now, at the end", () => push({ name: "", ...o.pose() })));
    const views = o.views();
    if (views.length) {
      const pick = el("select");
      pick.setAttribute("aria-label", "Add a saved view");
      pick.append(el("option", "", "Add a saved view"));
      for (const v of views) { const q = el("option", "", v.name); q.value = v.name; pick.append(q); }
      pick.onchange = () => { const v = views.find(q => q.name === pick.value); if (v) push(v); };
      foot.append(pick);
    }
    box.append(foot);
    return box;
  }

  return {
    frame: show, paint, play, make, stop, record, cancel,
    active: () => tour !== null,
    recording: () => !pane.hidden,
    list: () => { const mine = own(); return every().map(t => ({ name: t.name, own: mine.some(m => m.name === t.name), seconds: secondsOf(t) })); },
    state: () => { const s = engine.tour(); return tour && s.length ? { name: tour.name, t: s[0]!, seconds: s[1]!, running: !!s[2], away: !!s[3], stop: s[4]!, said: Number(words.style.opacity) > 0.05 ? spoken.replace("\n", " · ").trim() : "" } : null; },
  };
}
