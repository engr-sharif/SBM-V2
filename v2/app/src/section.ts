// A fence's section: the drawer across the foot of the view that shows it.
//
// A fence is a line the user has drawn, kept with how its section is cut (a
// swath either side, an exaggeration). Everything else is worked out here when
// it is looked at: which borings are within the swath (from the layer that has
// logs), their logs (a chunk a hole, fetched when wanted), the ground along
// the line (the view's own), and the drawing (fence.ts, which is held to the
// current app's). Nothing of it is kept: a session opens without working
// anything out, and a fence follows its line.
//
// The drawer is a sheet across the view, so the engine frames the fence in the
// part of the view above it (`free_band`).
//
// Where the pack has the TEM model, the drawer's TEM button puts the
// resistivity model behind the columns (temsection.ts, held to the current
// app's own painter): the whole gridded model is asked of the worker once per
// way of gridding and kept, and read down the fence's own ground on the
// slice's scale. Whether a fence has it is remembered for the visit only — the
// work store keeps no such flag on a fence.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import type { Tools } from "./tools.ts";
import type { Hole } from "./borelog.ts";
import type { Compute } from "./compute.ts";
import { jobOf, SLICE, type Setting, type Slice, type Tem } from "./tem.ts";
import { backdropOf, decodeGrid, type GridAnswer, type Model } from "./temsection.ts";
import { DRAWER } from "./table.ts";
import { DEFAULTS, VE_CHOICES, derive, drawFence, fenceCsv, fenceDxf, fenceRows, projectHoles, type Backdrop, type Fence, type FenceRow, type LostHole, type XY } from "./fence.ts";
import { listOf, tried, tryAgain, whyOf } from "./load.ts";

const WORK = "mywork/features";
const SWATHS = [25, 50, 100, 150, 250, 400];
/** The narrowest a section is drawn: under this its station labels run together and its key runs off the
 *  edge, so on a narrow screen the drawing keeps this width and the drawer scrolls across it. */
const NARROWEST = 620;
type Kept = { pts: XY[]; swath_ft: number; ve: number; through: string[] };
type Made = { id: number; kind: string; name: string; fence?: Kept };
type Row = { id: string; logs: string | null; loaded: boolean; on: boolean; opacity: number };

export type Section = {
  /** Show a fence's section (its id), working it out if need be. */
  open(id: number): Promise<void>;
  close(): void;
  /** The fence whose section is shown, or null. */
  shown(): number | null;
  /** A fence's card: what its section found. */
  rows(id: number): Promise<FenceRow[]>;
  /** Something the user has made changed: the section shown follows it, or goes with its fence. */
  refresh(): void;
  /** For the harness: what the section shown found. */
  said(): { id: number; /** The holes on it whose logs did not come. */ lost: string[]; holes: { id: string; sta: number; off: number }[]; total: number; bands: number; units: number; pinch: number; left: number; w: number; h: number; /** Whether the TEM model is behind the drawing now, and the share of its stations the model reaches. */ tem: boolean; covered: number } | null;
  /** Whether the section stands in the ground along its line. */
  standing(): boolean;
};

const save = (text: string, name: string, type: string) => {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], { type }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 2000);
};
const fileName = (s: string) => s.replace(/[^\w.-]+/g, "_").replace(/^_+|_+$/g, "") || "fence";

/** A fence drawn with the TEM model behind it, when there is a backdrop: the drawing reads the wish off the fence's props. */
const withTem = (f: Fence, bd: Backdrop | null): Fence => (bd ? { ...f, props: { ...f.props, tem: true } } : f);
const drawOpts = (bd: Backdrop | null) => (bd ? { backdrop: bd } : {});

export function attachSection(engine: Engine, stream: Stream, tools: Tools, kick: () => void, compute: Compute, tem: () => Tem | undefined): Section {
  const el = document.createElement("aside");
  el.id = "section";
  el.className = "glass";
  el.hidden = true;
  el.setAttribute("aria-label", "Section along a fence");
  el.innerHTML =
    `<header><b></b><span class="what"></span>` +
    `<label>Swath <select class="sw" title="A boring within this many feet of the line, either side, is on the fence"></select></label>` +
    `<label>Heights <select class="ve" title="How many times larger heights are drawn than distances"></select></label>` +
    `<button class="stand" aria-pressed="false" title="Stand the section in the ground along its line, the ground beside it cut open to show it">3D</button>` +
    `<button class="tem" aria-pressed="false" hidden title="The TEM resistivity model behind the columns, read down the line's own ground on the slice's colours">TEM</button>` +
    `<button class="csv" title="The holes, their horizons and the class bands, as a table">CSV</button>` +
    `<button class="dxf" title="The section as a drawing: X is the station, Y the elevation, feet">DXF</button>` +
    `<button class="close" aria-label="Close">×</button></header><div class="draw"></div>`;
  document.body.append(el);
  const [name, what] = [el.querySelector<HTMLElement>("b")!, el.querySelector<HTMLElement>(".what")!];
  const [sw, ve] = [el.querySelector<HTMLSelectElement>(".sw")!, el.querySelector<HTMLSelectElement>(".ve")!];
  const draw = el.querySelector<HTMLElement>(".draw")!;
  for (const v of VE_CHOICES) ve.append(new Option(`${v}×`, String(v)));

  const made = (id: number): Made | undefined => (JSON.parse(engine.work()) as Made[]).find(m => m.id === id && m.kind === "fence");
  const ground = (x: number, y: number): number | null => { const z = engine.ground_at(x, y); return Number.isFinite(z) ? z : null; };

  // ---- the borings on a fence, with their logs
  const rowsWithLogs = () => (JSON.parse(engine.layers()) as { layers: Row[] }).layers.filter(l => l.logs);
  /** The holes on it, with their logs; the ones whose logs did not come, and where they stand; and why. */
  type On = { holes: Hole[]; lost: LostHole[]; why: string };
  const holesOn = async (k: Kept): Promise<On> => {
    const out: On = { holes: [], lost: [], why: "" };
    for (const l of rowsWithLogs()) {
      // the borings are wanted to cut a section through them: their layer comes on, and is waited for
      if (!l.loaded) {
        engine.set_layer(l.id, true, l.opacity || 1);
        kick();
        for (let k = 0; k < 400 && !rowsWithLogs().find(r => r.id === l.id)?.loaded; k++) await new Promise(r => setTimeout(r, 50));
        // (without the borings there is no saying which are on the line: that is no section, not a section of none)
        if (!rowsWithLogs().find(r => r.id === l.id)?.loaded) throw new Error("the borings did not load");
      }
      const names = JSON.parse(engine.feature_names(l.id)) as string[];
      const xy = engine.feature_points(l.id);
      // where each is, is enough to say which are on the fence; only those logs are fetched
      const light = names.map((id, i) => ({ id, x: xy[i * 2]!, y: xy[i * 2 + 1]! })).filter(h => Number.isFinite(h.x)) as unknown as Hole[];
      const on = projectHoles(light, k.pts, k.swath_ft, k.through.length ? k.through : undefined);
      const got = await Promise.all(on.map(p => tried(stream.json<Hole>(l.logs! + p.id))));
      got.forEach((g, i) => {
        if (g.v) out.holes.push(g.v);
        else if (g.why) { const p = on[i]!; out.lost.push({ id: p.id, x: p.x, y: p.y }); out.why = g.why; }
      });
    }
    return out;
  };

  // ---- a fence worked out: kept until its line or its cut changes
  const worked = new Map<number, { sig: string; fence: Fence | null; why: string }>();
  const work = async (m: Made): Promise<Fence | null> => {
    const k = m.fence!;
    const sig = JSON.stringify(k);
    const had = worked.get(m.id);
    if (had?.sig === sig) return had.fence;
    const on = await holesOn(k);
    const fence = derive({ pts: k.pts, swath_ft: k.swath_ft, ve: k.ve, ...(k.through.length ? { through: k.through } : {}) }, on.holes, ground, on.lost);
    worked.set(m.id, { sig, fence, why: on.why });
    return fence;
  };

  // ---- the TEM model behind the drawing
  const temBtn = el.querySelector<HTMLButtonElement>(".tem")!;
  /** The fences that have it, by id, for this visit. */
  const temOn = new Set<number>();
  /** The pack has the model when it declares the slice's layer. */
  const hasTem = (): boolean => (JSON.parse(engine.layers()) as { layers: { id: string }[] }).layers.some(l => l.id === SLICE);
  /** Why the last model asked for did not come. */
  let temWhy = "";
  /** The gridded model, by way of gridding: asked once each, and kept. */
  const models = new Map<string, Promise<Model | null>>();
  const modelOf = (method: Setting["method"]): Promise<Model | null> => {
    let p = models.get(method);
    if (!p) {
      p = compute.run<GridAnswer>({ kind: "temgrid", method }).then(decodeGrid, (e: unknown) => {
        models.delete(method);
        temWhy = whyOf(e);
        return null;
      });
      models.set(method, p);
    }
    return p;
  };
  /** The slice's range comes from the soundings alone, whichever way they are gridded: the slice's own when it is on the view, else asked once. */
  let range: Promise<[number, number] | null> | null = null;
  const rangeOf = (s: Setting): Promise<[number, number] | null> => {
    const now = tem()?.shown();
    if (now) return Promise.resolve(now.range);
    range ??= compute.run<Slice>(jobOf({ ...s, datum: "depth" })).then(a => a.range, (e: unknown) => { range = null; temWhy = whyOf(e); return null; });
    return range;
  };
  /** How much of the last picture the model reached. */
  let covered = 0;
  /** The slice's grid the drawing was last read off: a change of the slice's way of gridding or its blend draws it again. */
  let usedSet = "";
  /** The backdrop a fence is drawn with: none unless it has asked for one and the model is here. */
  const backdropFor = async (id: number): Promise<Backdrop | null> => {
    const s = tem()?.setting();
    temWhy = "";
    if (!temOn.has(id) || !s || !hasTem()) return null;
    const [m, r] = await Promise.all([modelOf(s.method), rangeOf(s)]);
    if (!m || !r) return null;
    usedSet = `${s.method}|${s.blend}`;
    return backdropOf(m, { blend: s.blend, range: r }, c => { covered = c; });
  };
  let heard: HTMLElement | null = null;
  const listen = () => {
    const t = tem();
    if (!t || heard) return;
    heard = t.controls();
    heard.addEventListener("change", () => setTimeout(() => {
      const s = tem()?.setting();
      if (s && shown !== null && temOn.has(shown) && `${s.method}|${s.blend}` !== usedSet) void paint();
    }));
  };

  // ---- the section standing in the ground along its line: the same drawing on a wall from the ground down to the
  // section's datum, the ground beside it cut open on the side it is looked at from (the engine's; `set_strip`)
  const standBtn = el.querySelector<HTMLButtonElement>(".stand")!;
  let standing = false;
  /** The drawing as a picture: an SVG is decoded as an image and drawn at `scale` times its size. */
  const picture = async (svg: string, w: number, h: number, scale: number): Promise<ImageBitmap> => {
    const img = new Image();
    img.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg);
    await img.decode();
    const c = document.createElement("canvas");
    c.width = Math.round(w * scale);
    c.height = Math.round(h * scale);
    c.getContext("2d")!.drawImage(img, 0, 0, c.width, c.height);
    return createImageBitmap(c);
  };
  /** Each asking for a wall: only the latest one, for the fence still shown, stands it. */
  let asked = 0;
  const stand = async (f: Fence, pts: XY[], face: boolean, bd: Backdrop | null): Promise<boolean> => {
    const [mine, whose] = [++asked, shown];
    // drawn for the wall, not the drawer: wide enough for its length, and as a cut face — on a paper the colour of the
    // ground it is cut through (a wall is not see-through, and a dark plate there reads as a hole)
    const d = drawFence(withTem(f, bd), { w: Math.round(Math.min(2000, Math.max(900, f.total * 2.5))), face: true, ...drawOpts(bd) });
    // (a picture that will not decode stands nothing; nor does one that comes after the fence has changed)
    let bmp: ImageBitmap;
    try { bmp = await picture(d.svg, d.w, d.h, Math.min(2, 4096 / Math.max(d.w, d.h))); } catch { return false; }
    if (mine !== asked || whose !== shown) { bmp.close(); return standing; }
    if (!standing) { bmp.close(); return false; }
    const [a, b] = [pts[0]!, pts[pts.length - 1]!];
    if (face) {
      // the drawer steps aside (the drawing is on the view now), and the view looks at the wall's face:
      // square to the line, from the side nearer to where it already looks, the whole run in sight
      el.classList.add("standing");
      document.body.classList.add("stood");
      const bearing = (Math.atan2(b[0] - a[0], b[1] - a[1]) * 180) / Math.PI, az = engine.camera()[3]!;
      const off = (v: number) => Math.abs(((v - az + 540) % 360) - 180);
      engine.fly((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, off(bearing + 90) <= off(bearing - 90) ? bearing + 90 : bearing - 90, 28, Math.max(260, f.total * 0.8), 0);
    }
    // (the trench reaches far enough from the wall that its foot is in sight from where the view looks down at it)
    const ok = engine.set_strip(bmp, new Float64Array(pts.flat()), d.xOf(0) / d.w, d.xOf(f.total) / d.w, f.zTop, d.yOf(f.zTop) / d.h, f.zBot, d.yOf(f.zBot) / d.h, Math.max(80, Math.min(600, (f.zTop - f.zBot) * 2.2)));
    // a hole is drawn once: those on the wall, at their stations, are not columns in the ground while it stands
    if (ok) engine.set_strip_holes(new Float64Array(f.holes.filter(h => !f.lost?.includes(h.id)).flatMap(h => [h.x, h.y])));
    kick();
    return ok;
  };
  const lie = () => {
    const was = standing;
    standing = false;
    standBtn.setAttribute("aria-pressed", "false");
    el.classList.remove("standing");
    document.body.classList.remove("stood");
    if (engine.clear_strip()) kick();
    // the drawing comes back at the width the drawer has
    if (was && shown !== null) void paint();
  };

  /** The width a drawing has in the drawer: its box less its padding (the scroll bar's gutter is always kept). */
  const room = () => { const c = getComputedStyle(draw); return Math.floor(draw.clientWidth - parseFloat(c.paddingLeft) - parseFloat(c.paddingRight)); };
  let shown: number | null = null;
  let turn = 0;
  let last: ReturnType<Section["said"]> = null;
  /** What of the section did not load, said between its head and its drawing, with the way to ask again. */
  let missing: HTMLElement | null = null;
  const lack = (e: HTMLElement | null) => { missing?.remove(); missing = e; if (e) draw.before(e); };
  const paint = async (again = false): Promise<void> => {
    const id = shown;
    const m = id === null ? undefined : made(id);
    if (id === null || !m) { close(); return; }
    const mine = ++turn;
    if (again) worked.delete(id);
    name.textContent = m.name;
    const k = m.fence!;
    // the swath it has, even one that is not a choice (a fence opened from a file)
    sw.replaceChildren(...[...new Set([...SWATHS, k.swath_ft])].sort((a, b) => a - b).map(v => new Option(`${v} ft`, String(v))));
    sw.value = String(k.swath_ft);
    sw.disabled = k.through.length > 0;
    if (![...ve.options].some(o => Number(o.value) === k.ve)) ve.append(new Option(`${k.ve}×`, String(k.ve)));
    ve.value = String(k.ve);
    const has = hasTem();
    temBtn.hidden = !has;
    temBtn.setAttribute("aria-pressed", String(has && temOn.has(id)));
    if (has) listen();
    let f: Fence | null;
    try { f = await work(m); } catch (e) {
      if (mine !== turn || shown !== id) return;
      what.textContent = "";
      last = null;
      lack(null);
      draw.replaceChildren(tryAgain("No section", whyOf(e), () => paint(true)));
      return;
    }
    if (mine !== turn || shown !== id) return;
    lack(null);
    if (!f) { what.textContent = ""; draw.textContent = "No section: the line has no length."; last = null; return; }
    const bd = await backdropFor(id);
    if (mine !== turn || shown !== id) return;
    const w = Math.max(NARROWEST, room());
    const d = drawFence(withTem(f, bd), { w, ...drawOpts(bd) });
    // the drawing in three, one under the other: the plot scrolls under its station axis, which is held at the foot of
    // the drawer, and the keys come up from under the axis at the end. (Fitted to the drawer instead, a section at 2x
    // or 5x would be shrunk until its words could not be read, or be drawn at a scale other than the one it states.)
    draw.innerHTML = d.parts.plot + d.parts.axis + d.parts.key;
    const n = f.holes.length, lost = f.lost ?? [];
    if (lost.length) lack(tryAgain(`${listOf(lost)}: ${lost.length === 1 ? "its log" : "their logs"} did not load, and nothing is joined across`, worked.get(id)?.why ?? "", () => paint(true)));
    else if (temWhy) lack(tryAgain("The TEM model did not load", temWhy, () => paint()));
    what.textContent = `${n} ${n === 1 ? "boring" : "borings"}${lost.length ? `, ${lost.length} with no log` : ""} · ${Math.round(f.total).toLocaleString("en-US")} ft` + (k.through.length ? " · through the holes named" : "") + (n ? "" : ` · none within ${k.swath_ft} ft of the line`);
    last = { id, lost, holes: f.holes.map(h => ({ id: h.id, sta: h.sta, off: h.off })), total: f.total, bands: d.bands, units: d.units, pinch: d.pinch, left: d.left.length, w: d.w, h: d.h, tem: !!bd && covered > 0, covered: bd ? covered : 0 };
    // standing, it follows its line and its cut like the drawing does (another cut of the ground may have taken its place)
    if (standing && !(await stand(f, k.pts, false, bd)) && standing) lie();
  };
  standBtn.onclick = async () => {
    if (standing) { lie(); return; }
    const m = shown === null ? undefined : made(shown);
    const f = m && (await work(m).catch(() => null));
    if (!m || !f) return;
    standing = true;
    standBtn.setAttribute("aria-pressed", "true");
    if (!(await stand(f, m.fence!.pts, true, await backdropFor(m.id)))) lie();
  };
  temBtn.onclick = () => {
    if (shown === null) return;
    if (temOn.has(shown)) temOn.delete(shown); else temOn.add(shown);
    temBtn.setAttribute("aria-pressed", String(temOn.has(shown)));
    void paint();
  };
  // the ground along the line is the view's own: once the view has flown to the fence and its ground has
  // arrived at that scale, the section is worked out once more on it
  let settle = 0;
  const whenSettled = () => {
    clearInterval(settle);
    let calm = 0, tries = 0;
    settle = window.setInterval(() => {
      calm = !stream.inFlight && !stream.waiting && engine.calm() ? calm + 1 : 0;
      if (calm >= 3 || ++tries > 80) { clearInterval(settle); if (shown !== null) void paint(true); }
    }, 250);
  };

  const close = () => {
    if (el.hidden) return;
    clearInterval(settle);
    shown = null;
    last = null;
    turn++;
    lie();
    el.hidden = true;
    lack(null);
    draw.replaceChildren();
    document.body.classList.remove("sectioned");
  };
  const open = async (id: number): Promise<void> => {
    const list = JSON.parse(engine.work()) as Made[];
    const i = list.findIndex(m => m.id === id && m.kind === "fence");
    if (i < 0) return;
    const fresh = shown !== id;
    // (opened again, a section that lacks a log asks for it again)
    if (fresh && worked.get(id)?.why) worked.delete(id);
    document.dispatchEvent(new CustomEvent(DRAWER, { detail: "section" }));
    shown = id;
    el.hidden = false;
    document.body.classList.add("sectioned");
    if (fresh) {
      draw.textContent = "Working out the section…";
      // the fence in sight above the drawer (the drawer is a sheet across the view: the engine frames clear of it)
      await new Promise(r => requestAnimationFrame(r));
      if (engine.fly_to_layer(WORK, i)) kick();
      whenSettled();
    }
    await paint();
  };

  const cut = () => {
    if (shown === null) return;
    tools.setFence(shown, Number(sw.value) || DEFAULTS.swath_ft, Number(ve.value) || DEFAULTS.ve);
  };
  sw.onchange = cut;
  ve.onchange = cut;
  el.querySelector<HTMLElement>(".close")!.onclick = close;
  el.querySelector<HTMLElement>(".csv")!.onclick = () => { const m = shown === null ? undefined : made(shown); const f = m && worked.get(m.id)?.fence; if (m && f) save(fenceCsv(f), `${fileName(m.name)}.csv`, "text/csv"); };
  el.querySelector<HTMLElement>(".dxf")!.onclick = () => { const m = shown === null ? undefined : made(shown); const f = m && worked.get(m.id)?.fence; if (m && f) save(fenceDxf(f), `${fileName(m.name)}_section.dxf`, "application/dxf"); };
  // the drawing is made for the width it is shown at
  let sized = 0;
  new ResizeObserver(() => { clearTimeout(sized); sized = window.setTimeout(() => { if (shown !== null && last && Math.abs(last.w - Math.max(NARROWEST, room())) > 8) void paint(); }, 150); }).observe(draw);
  addEventListener("keydown", e => { if (e.key === "Escape" && !el.hidden && el.contains(document.activeElement)) close(); });
  document.addEventListener(DRAWER, e => { if ((e as CustomEvent).detail !== "section") close(); });

  return {
    open,
    close,
    shown: () => shown,
    rows: async id => { const m = made(id); return m ? fenceRows(await work(m)) : []; },
    refresh: () => { if (shown !== null) void paint(); },
    said: () => last,
    standing: () => standing && engine.strip() > 0,
  };
}
