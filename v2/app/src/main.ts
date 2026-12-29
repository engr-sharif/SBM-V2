// SBMM Site Explorer V2 — the page.
//
// The engine (Rust, in `pkg/`) owns the view: the camera, the ground, what to
// draw and what data it wants. This file starts it, feeds it, passes it the
// hand, and draws a frame only when something changed.

import { asked, copyText, linkTo } from "./link.ts";
import { attachPalette, findBtn } from "./palette.ts";
import { commandsOf, moreOf, overtop, placesOf, START } from "./commands.ts";
import init, { Engine } from "./pkg/sbmm_web.js";
import wasmUrl from "./pkg/sbmm_web_bg.wasm?url";
import { causeOf, fetchInto, insist, LoadError, NoGraphics, settingsOf, sumOf, thisIs } from "./load.ts";
import { attachNetLine } from "./netline.ts";
import { gate } from "./gate.ts";
import { login } from "./login.ts";
import { attachHud, type Hud } from "./hud.ts";
import { attachInput, holdPlace } from "./input.ts";
import { nameLayers } from "./labels.ts";
import { attachGround } from "./ground.ts";
import { attachSun } from "./sun.ts";
import { attachLocate } from "./locate.ts";
import { attachKeys } from "./keys.ts";
import { attachMachine } from "./machine.ts";
import { attachViews } from "./views.ts";
import { attachWalk } from "./walk.ts";
import "./walk.css";
import { attachLock } from "./lock.ts";
import type { Box } from "./goto.ts";
import { attachShell } from "./shell.ts";
import { attachStart } from "./start.ts";
import { attachHistory } from "./history.ts";
import { leadBy, placeRunner } from "./places.ts";
import type { Known } from "./layers.ts";
import { attachPast } from "./past.ts";
import { attachOffline } from "./offline.ts";
import { attachDrainLive } from "./drainlive.ts";
import { attachSection, type Section } from "./section.ts";
import { attachLogSheet } from "./logsheet.ts";
import { attachSheets, type Sheets } from "./sheets.ts";
import { attachPhotos } from "./photo.ts";
import { attachEarth, type Earth } from "./earth.ts";
import type { Listed } from "./against.ts";
import { attachStorm } from "./storm.ts";
import { attachWatch } from "./watch.ts";
import { attachLayers } from "./layers.ts";
import { fromBase64, httpTransport, scriptTransport, type Transport } from "./pack.ts";
import { Stream } from "./stream.ts";
import { attachTools } from "./tools.ts";
import { attachTouch } from "./touch.ts";
import { Compute } from "./compute.ts";
import { settleLists } from "./typing.ts";
import { layerText } from "./layerout.ts";

const q = new URLSearchParams(location.search);
const T: Record<string, number> = {};
const t00 = performance.now();
let tLast = t00;
const mark = (k: string) => { const n = performance.now(); T[k] = +(n - tLast).toFixed(1); tLast = n; };

/** Milliseconds a frame may spend uploading what has arrived. */
const FEED_BUDGET_MS = 3;

function fatal(what: string, detail: unknown): void {
  const el = document.getElementById("fatal")!;
  el.hidden = false;
  // (what the browser itself said of it is in its console, for whoever is asked to look; the page says which it was)
  const c = causeOf(detail);
  const [h, p, b] = [document.createElement("h1"), document.createElement("p"), document.createElement("button")];
  h.textContent = c.title === "The view could not start" ? what : c.title;
  p.textContent = c.text;
  b.type = "button";
  b.textContent = "Reload";
  b.onclick = () => location.reload();
  const box = document.createElement("div");
  box.append(h, p, b);
  if (c.defaults) {
    const d = document.createElement("button");
    d.type = "button";
    d.className = "defaults";
    d.textContent = "Start with the default settings";
    d.title = "Forgets which layers were on, how the ground was drawn, where the view was and the TEM's settings. What you have made, the views you saved by name and the password's own record are left as they are.";
    d.onclick = () => {
      const forget = () => { try { for (const k of settingsOf(Object.keys(localStorage))) localStorage.removeItem(k); } catch { /* nothing kept to forget */ } };
      // (again as the page goes: what is written as it closes is a setting too)
      addEventListener("pagehide", forget);
      forget();
      location.reload();
    };
    box.append(d);
  }
  el.replaceChildren(box);
  tell(c.title);
}
/** The gate's own line, which stands in front of all this until it is opened. */
let tell: (text: string) => void = () => {};

const LOST = "sbv2.lost.v1";

/** The browser took the graphics away (a tab that ran out of memory, a driver that restarted, a laptop that changed
 *  cards), or the engine stopped: the view is black and will stay so. The page starts again by itself, the once: what
 *  was made is kept as it is made, and the view opens where it was. If it happens again within a couple of minutes
 *  starting again is not the answer, and it is said instead. */
function lost(why = ""): void {
  const el = document.getElementById("fatal")!;
  if (!el.hidden) return;
  console.warn("graphics lost", why);
  let last = 0;
  try { last = Number(sessionStorage.getItem(LOST)) || 0; sessionStorage.setItem(LOST, String(Date.now())); } catch { last = Date.now(); }
  if (Date.now() - last > 120000) { location.reload(); return; }
  el.hidden = false;
  el.classList.add("lost");
  el.innerHTML = `<div><h1>The browser took the graphics away</h1><p>It does that when a tab runs short of memory, or a graphics driver restarts. What you have made is kept.</p><button type="button">Reload</button></div>`;
  el.querySelector("button")!.onclick = () => location.reload();
}

const SOFTWARE = /swiftshader|llvmpipe|softpipe|basic render|software/i;

/** WebGPU does not hand the engine its adapter's name; the page can ask. */
async function softwareGpu(): Promise<boolean> {
  type Info = { vendor?: string; architecture?: string; device?: string; description?: string; isFallbackAdapter?: boolean };
  type Gpu = { requestAdapter(): Promise<{ info?: Info; isFallbackAdapter?: boolean } | null> };
  try {
    const a = await (navigator as unknown as { gpu?: Gpu }).gpu?.requestAdapter();
    const i = a?.info;
    return !!(a?.isFallbackAdapter || i?.isFallbackAdapter) || SOFTWARE.test(`${i?.vendor} ${i?.architecture} ${i?.device} ${i?.description}`);
  } catch {
    return false;
  }
}

/** True when the canvas shows anything at all: a backend that starts and then draws nothing is no backend. */
function drew(canvas: HTMLCanvasElement): boolean {
  const c = document.createElement("canvas");
  c.width = c.height = 8;
  const g = c.getContext("2d", { willReadFrequently: true })!;
  g.drawImage(canvas, 0, 0, 8, 8);
  return g.getImageData(0, 0, 8, 8).data.some((v, i) => i % 4 !== 3 && v > 0);
}

async function bringUp(canvas: HTMLCanvasElement, transport: Transport, boot: Uint8Array, forceGl: boolean, dpr: number, kick: () => void) {
  const engine = await Engine.create(canvas, canvas.clientWidth, canvas.clientHeight, dpr, forceGl).catch((e: unknown) => { throw e instanceof WebAssembly.RuntimeError ? e : new NoGraphics(String(e)); });
  const entries = Engine.bundle_entries(boot) as (string | Uint8Array)[];
  const manifest = new TextDecoder().decode(entries[1] as Uint8Array);
  engine.set_manifest(manifest);
  const { layers, extent = null } = JSON.parse(manifest) as { layers: Record<string, { kind: string }>; extent?: number[] };
  const heights = new Set(Object.keys(layers).filter(k => layers[k]!.kind === "height"));
  const software = SOFTWARE.test(engine.backend()) || (/WebGpu/.test(engine.backend()) && (await softwareGpu()));
  engine.set_options(Number(q.get("px")) || (software ? 3 : 2), Number(q.get("z")) || 1, q.has("tint"), !q.has("noimg"));
  engine.set_debug(Number(q.get("debug")) || 0);
  engine.set_anisotropy(Number(q.get("aniso")) || (software ? 1 : 8));
  // a renderer that counts triangles is given the trees' finer shapes over less ground
  engine.set_tree_detail(Number(q.get("trees")) || (software ? 0.45 : 1));
  // a view at rest is drawn again and again, each time a part of a pixel over, and averaged: a GPU has nothing else to
  // do then. A renderer in software draws it once, and what stands on the ground casts no shadow when the sun is moved
  engine.set_stills(Number(q.get("still")) || (software ? 1 : 16));
  engine.set_shadows(q.has("shadows") || !software);
  engine.set_leaves(q.has("leaves") || !software);
  const stream = new Stream(engine, transport, heights, kick);
  // the catalog first: a layer's geometry means nothing until the layer is declared
  const taking: Promise<void>[] = [];
  for (let i = 2; i < entries.length; i += 2) if (entries[i] === "catalog") taking.push(stream.take("catalog", entries[i + 1] as Uint8Array));
  for (let i = 2; i < entries.length; i += 2) if (entries[i] !== "catalog") taking.push(stream.take(entries[i] as string, entries[i + 1] as Uint8Array));
  await Promise.all(taking);
  stream.feed(Infinity);
  engine.frame(performance.now());
  return { engine, stream, compute: new Compute(transport, manifest), software, extent };
}

async function start(): Promise<void> {
  // the gate goes up first; the app starts underneath it while the password is typed
  const g = gate(login);
  tell = g.status;
  let canvas = document.getElementById("view") as HTMLCanvasElement;
  const dpr = Math.min(Number(q.get("dpr")) || devicePixelRatio || 1, 2);
  const size = () => { canvas.width = Math.round(canvas.clientWidth * dpr); canvas.height = Math.round(canvas.clientHeight * dpr); };
  size();

  if (__PORTABLE__) await init({ module_or_path: fromBase64((globalThis as unknown as { __sbwasm: string }).__sbwasm) });
  else {
    // (compiled as it comes; asked for again if it does not)
    await insist(() => fetchInto(wasmUrl, async r => {
      try { await init({ module_or_path: r }); } catch (e) { throw e instanceof WebAssembly.CompileError ? new LoadError("spoiled") : e; }
    }), undefined, () => g.status("Loading the site · trying again"));
  }
  mark("wasm");

  const transport = __PORTABLE__ ? scriptTransport("./pack/") : httpTransport(q.get("pack") ?? "./pack/");
  const boot = await insist(() => transport.boot(), undefined, () => g.status("Loading the site · trying again"));
  // what this page is, so that a file found gone later can be known for a newer version having been put up
  if (!__PORTABLE__ && !q.has("pack")) thisIs({ script: new URL(document.querySelector<HTMLScriptElement>('script[type="module"][src]')?.src ?? location.href).pathname.split("/").pop() ?? "", boot: sumOf(boot) });
  mark("boot");
  g.status(`Loading the site · ${(boot.length / 1e6).toFixed(1)} MB`);

  // a frame is drawn when something asks for one, and never otherwise
  let scheduled = false;
  let tick: (t: number) => void = () => {};
  // `tick` is looked up when the frame comes, not when it is asked for: a kick before the loop exists must still reach it
  const kick = () => { paced = false; if (!scheduled) { scheduled = true; requestAnimationFrame(t => tick(t)); } };
  // moving water asks for its own frames, every other one the screen offers: the view is at rest between them
  // (`paced`: the frame on its way was asked for by nothing else)
  let paced = false;
  let beating = 0;
  // (the wind, which dies down soon after the hand is taken away, has every one on a machine that can: grass at half the
  // pace the view had a moment ago is seen to jerk)
  const beat = (each = false) => {
    if (beating) return;
    if (each) { if (!scheduled) { scheduled = true; paced = true; requestAnimationFrame(t => tick(t)); } return; }
    beating = window.setTimeout(() => {
      beating = 0;
      if (!scheduled) { scheduled = true; paced = true; requestAnimationFrame(t => tick(t)); }
    }, 14);
  };

  let up = await bringUp(canvas, transport, boot, q.has("gl"), dpr, kick);
  if (!q.has("gl") && !drew(canvas)) {
    // WebGPU answered and drew nothing: start again on WebGL2, on a fresh canvas
    const fresh = canvas.cloneNode() as HTMLCanvasElement;
    canvas.replaceWith(fresh);
    canvas = fresh;
    size();
    up = await bringUp(canvas, transport, boot, true, dpr, kick);
    T["fallback"] = 1;
  }
  const { engine, stream, compute, software, extent } = up;
  // a WebGL context the browser takes away does not come back by itself: the engine's own buffers went with it
  // (and it is not asked back: a context restored is an empty one, which the engine would go on drawing into with what it made in the old)
  canvas.addEventListener("webglcontextlost", () => lost("context"));
  engine.on_lost((why: string) => lost(why));
  mark("first frame");
  T["total"] = +(performance.now() - t00).toFixed(1);
  T["bootBytes"] = boot.length;

  const backend = engine.backend();
  holdPlace(canvas);
  // how many of its pixels a movement needed on this machine the last time, for a view of about this size
  const PACE = "sbv2.pace.v1", glass = () => canvas.width * canvas.height;
  let pace = 0;
  if (!software) try { const was = JSON.parse(localStorage.getItem(PACE) ?? "null") as { step?: number; of?: number } | null; if (was && was.step && was.of && Math.abs(Math.log(was.of / glass())) < 0.25) engine.set_pace(pace = was.step); } catch { /* found out again */ }
  const keepPace = () => { const now = (JSON.parse(engine.quality()) as { step: number }).step; if (now === pace || software) return; pace = now; try { localStorage.setItem(PACE, JSON.stringify({ step: now, of: glass() })); } catch { /* not kept */ } };
  attachInput(canvas, engine, kick);
  const shell = attachShell();
  let start: (id: string) => void = () => {};
  attachStart(shell, id => start(id));
  const hud: Hud = attachHud(canvas, engine, stream, kick, backend, T);
  // what the user makes: its names are drawn again and its list shown again whenever it changes
  let panel: ReturnType<typeof attachLayers> | undefined;
  let section: Section | null = null;
  let sheets: Sheets | null = null;
  let earth: Earth | null = null;
  attachNetLine(stream);
  settleLists();
  const tools = attachTools(canvas, engine, compute, kick, () => { nameLayers(engine, dpr, kick); panel?.render(); panel?.follow(); section?.refresh(); earth?.follow(); sheets?.refresh(); });
  // a finger and a pencil: in front of every other listener on the view
  const touch = attachTouch(canvas, engine, tools, kick);
  section = attachSection(engine, stream, tools, kick, compute, () => panel?.tem);
  const storm = attachStorm(stream, compute);
  const locate = attachLocate(engine, kick, tools.say);
  const keys = attachKeys();
  const machine = attachMachine(keys.panel, { backend, quality: () => engine.quality(), canvas, ready: T["total"], copy: copyText, say: tools.say });
  const offline = attachOffline(engine, keys.panel);
  const lock = attachLock(g, keys.panel);
  const logsheet = attachLogSheet(engine, stream, kick);
  sheets = attachSheets(engine, stream, kick, tools);
  const photos = attachPhotos(canvas, engine, { device: () => (locate.on() ? locate.last() : []), say: tools.say, made: id => { tools.touched(); tools.onMade(id); } });
  document.getElementById("photoBtn")!.onclick = () => photos.pick();
  earth = attachEarth(engine, compute, kick, { changed: () => tools.touched(), say: tools.say, keep: tools.keep, surfaces: () => stream.json<Listed[]>("g/surfaces") });
  const drains = attachDrainLive(engine, stream, compute, () => tools.water(), () => { nameLayers(engine, dpr, kick); panel?.render(); kick(); });
  panel = attachLayers(canvas, engine, stream, compute, kick, tools, () => nameLayers(engine, dpr, kick), section, logsheet, earth, sheets, drains, shell);
  const ground = attachGround(engine, kick, q.has("flow") || (!software && !matchMedia("(prefers-reduced-motion: reduce)").matches), { grass: q.has("grass") || !software, wind: q.has("wind") || !software }, shell);
  // a storm being watched rains as hard as it did (watch.ts)
  document.addEventListener("sbv2:rain", e => { engine.set_rain(Number((e as CustomEvent).detail) || 0); kick(); });
  const sun = attachSun(engine, kick, software ? "clear" : "few", ground.light);   // (clouds cost a renderer in software a part of its frame)
  const past = attachPast(canvas, engine, stream, ground, kick, tools.say);
  attachHistory(past, shell);
  // where the view was at the last visit (or the view the address names) is put back here, before the loop below has
  // drawn anything; a coordinate typed in the find box is held to the same surveyed box
  // a link to what is on the view: a page opened from the disk has no address to give anyone
  const lists = panel;
  const link = __PORTABLE__ || location.protocol === "file:" ? undefined : async () => {
    const g = ground.said();
    const on = (JSON.parse(engine.layers()) as { layers: { id: string; on: boolean }[] }).layers.filter(l => l.on && !l.id.startsWith("mywork/")).map(l => l.id);
    const url = linkTo(location.href, { view: views.pose(), on, wear: g.wear, contours: g.contours, past: past.link(), open: lists.opened() });
    tools.say((await copyText(url)) ? "A link to this view is copied." : "The browser would not copy the link.", 3000);
  };
  // while a film is made of the view it is the film's: the page's own frames wait, and at the end it is the window's size again
  let filming = false;
  const fit = () => { size(); engine.resize(canvas.clientWidth, canvas.clientHeight, dpr); kick(); };
  const hold = (on: boolean) => { filming = on; if (!on) { fit(); chromeWas = ""; obstacles(); } };
  /** Something is in front of the view that Esc puts away before it ends a walk or a tour. */
  const busy = () => tools.active() || views.turning() || ["card", "keys", "sheet", "logsheet"].some(id => { const e = document.getElementById(id); return !!e && !e.hidden && e.offsetParent !== null; })
    // (these take Esc only while they are what is being used: standing open they are not in its way)
    || ["section", "storm", "watch", "past"].some(id => { const e = document.getElementById(id); return !!e && !e.hidden && e.contains(document.activeElement); });
  const seen = attachWatch(engine, compute, tools, storm, () => panel?.cap, kick, () => { nameLayers(engine, dpr, kick); panel?.render(); });
  const walk = attachWalk(canvas, engine, kick, { say: tools.say, busy });
  const views = attachViews(canvas, engine, kick, { stream, hold, busy, lead: e => shell.lead("start", e), site: extent, url: q.get("view"), say: tools.say, link, stands: !software });
  const want = asked(location.search).open, years = asked(location.search).past;
  if (years) void past.follow(years);
  if (want) void lists.openAsked(want);

  // everything the page can find or do, from one box (Ctrl+K)
  const hooks = { engine, shell, tools, views, walk, ground, past, storm, kick, lock: () => lock.now(), keys: () => keys.toggle(), locate: () => locate.toggle(), photo: () => photos.pick(), panel: lists, link };
  let named: Known[] = [];
  const palette = attachPalette(engine, {
    commands: () => commandsOf(hooks), places: async () => { named = await lists.known(); return placesOf(named, hooks); }, more: moreOf(hooks, () => named), start: START, site: extent && extent.length === 4 ? (extent as Box) : null,
    fly: (x, y) => { engine.fly(x, y, NaN, NaN, Math.min(engine.camera()[5] ?? 700, 700), NaN); kick(); },
    say: tools.say,
  });
  findBtn(palette);
  lists.deeds.overtop = () => overtop(lists);
  start = placeRunner({
    engine, shell, past, presets: lists.presets, kick,
    walk: () => { if (!walk.on()) walk.start(); }, tour: () => void views.tours.play("The site in a minute"),
    metal: sym => lists.underground.set({ metal: sym, see: true }), cap: () => lists.showCap(),
    openTem: () => void lists.tem.open(),
  });
  leadBy(shell, () => (JSON.parse(engine.layers()) as { layers: { id: string; on: boolean }[] }).layers, (id, on) => lists.layer(id, on));
  // the bars that play something stand one over another along the foot of the view
  for (const id of ["watch", "gwbar", "past", "tour", "walk"]) { const e = document.getElementById(id); if (e) shell.foot.append(e); }
  shell.measure();
  lists.render();

  // the page's panels, as the engine needs to know them: no name is placed under one
  const chrome = [...document.querySelectorAll<HTMLElement>("#bar, #layersBtn, #layers, #legend, #card, #nav, #past, #status, #perf, #tools, #done, #mode, #section, #xsec, #sheet, #table, #storm, #watch, #logsheet, #gwbar, #piper, #walk, #stick, #riser, #tour")];
  let chromeWas = "";
  const obstacles = () => {
    const view = canvas.getBoundingClientRect();
    const r = chrome.filter(e => !e.hidden && e.offsetParent !== null).flatMap(e => { const b = e.getBoundingClientRect(); return [b.left - view.left, b.top - view.top, b.width, b.height].map(Math.round); });
    if (r.join() === chromeWas) return;
    chromeWas = r.join();
    engine.set_obstacles(new Float32Array(r));
    kick();
  };
  const watch = new ResizeObserver(obstacles);
  const hid = new MutationObserver(obstacles);
  for (const e of chrome) { watch.observe(e); hid.observe(e, { attributes: true, attributeFilter: ["hidden", "class", "style"] }); }
  obstacles();

  let frames = 0;
  let lastDrawn = 0;
  let sure = true;
  let stats: number[] = Array.from(engine.frame(performance.now()));
  let moved = false;
  // what the ground is made of, close to: seven pictures, made off this thread one after another the first time they are wanted
  let weaving = false, woven = true;
  const weave = () => {
    const which = weaving || !woven ? undefined : engine.fabric_wanted()[0];
    if (which === undefined) return;
    weaving = true;
    // (without them the ground is the photograph and no more: nothing is said)
    compute.fabric(which).then(b => { engine.put_fabric(which, b); }, () => { woven = false; }).finally(() => { weaving = false; kick(); });
  };
  tick = t => {
    scheduled = false;
    paced = false;
    if (filming) return;
    const began = performance.now();
    const fed = stream.feed(FEED_BUDGET_MS);
    if (fed) nameLayers(engine, dpr, kick);
    stats = Array.from(engine.frame(t));
    // the last of the finest ground under what was made has come in: a card open on one of them says it
    if (engine.work_sure() !== sure && (sure = !sure)) panel?.follow(true);
    if (stats[11]) {
      frames++;
      hud.frame(stats, lastDrawn ? t - lastDrawn : 0);
      ground.frame();
      views.frame();
      past.frame();
      walk.frame();
      touch.frame();
      if (lastDrawn && stats[10] && moved) machine.frame(t - lastDrawn);
      lastDrawn = t;
      stream.request();
    } else {
      lastDrawn = 0;
      hud.idle();
      if (stream.owes) stream.request();
    }
    weave();
    if (stats[10]) moved = true;
    else if (moved) { moved = false; keepPace(); }
    if (stats[10] || stats[20] || fed || stream.waiting) kick();
    else if (engine.flowing() || engine.breezing()) beat(!software && !pace && engine.breezing());
    // what of the frame was the page's own: a frame late for that is not helped by fewer pixels
    engine.set_busy(performance.now() - began);
  };

  new ResizeObserver(() => { if (!filming) fit(); }).observe(canvas);
  stream.request();
  kick();

  g.status("Ready");
  // a first visit comes down to the site as the gate opens
  // (held for the moment the login's last points fade over it: one picture turning into the other, then the way back)
  void g.unlocked.then(() => setTimeout(() => views.arrive(), 450));

  // for the harness and the console
  (globalThis as Record<string, unknown>)["SBV2"] = {
    gate: g,
    machine,
    engine, stream, compute, tools, palette, ground, sun, past, shell, locate, touch, section, logsheet, earth, photos, sheets, storm, watch: seen, offline, drains, views, walk, lock, timings: T, backend, canvas,
    kick,
    get panel() { return panel; },
    get tem() { return panel?.tem; },
    get datasets() { return panel?.datasets; },
    get contours() { return panel?.contours; },
    get cap() { return panel?.cap; },
    get presets() { return panel?.presets; },
    get trees() { return panel?.trees; },
    get underground() { return panel?.underground; },
    get gwater() { return panel?.gwater; },
    get crew() { return panel?.crew; },
    /** Any layer as a file's text: `{text, name, why}` (layerout.ts). */
    layerText: (id: string, what: "geojson" | "geojson-6418" | "dxf") => layerText(engine, stream, kick, id, what),
    /** The report sheet of what has been made, as the document its button prints. */
    report: () => panel?.report() ?? "",
    get frames() { return frames; },
    get stats() { return stats; },
    /** Resolves once the view is still: nothing moving, nothing wanted, nothing on its way. */
    async settled(maxMs = 60000): Promise<boolean> {
      const t0 = performance.now();
      let calm = 0;
      while (performance.now() - t0 < maxMs) {
        await new Promise(r => setTimeout(r, 60));
        const quiet = (!scheduled || paced) && !stats[10] && !stats[20] && !stats[8] && !stream.inFlight && !stream.waiting && !weaving;
        calm = quiet ? calm + 1 : 0;
        if (calm >= 3) return true;
      }
      return false;
    },
  };
}

// an engine fault is a trap inside WebAssembly: it reaches the page as an error event, not as a rejected promise
let started = false;
addEventListener("error", e => {
  if (!started) fatal("The view could not start", e.error ?? e.message);
  // a trap once it is running leaves the engine in no state to go on in: every call after it traps too
  else if (e.error instanceof WebAssembly.RuntimeError) lost(e.message);
});
start().then(() => { started = true; }, e => { console.error(e); fatal("The view could not start", e); });
