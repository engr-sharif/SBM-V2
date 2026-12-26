// Contours at any interval, kept as a layer of one's own.
//
// The ground can wear contours already, for looking at: they follow the zoom.
// These are the ones that go into a drawing — the current app's kernel over
// ONE window of the survey's finest grid there, swept as the current app sweeps
// it, in the worker — at an interval (and a base the levels are counted from)
// over the view or over an area of one's own. Thousands of lines belong in a
// layer, not in the list of what was drawn, so they are kept as ONE layer of
// one's own: one edit, in the session, every fifth level named, out as a
// drawing with each line at its elevation. The worker refuses a job too large
// to run, in words, before it fetches a tile.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Compute } from "./compute.ts";
import type { Tools } from "./tools.ts";

/** What the worker's `contours` job answers. */
export type Got = { lines: { z: number; pts: [number, number][] }[]; interval: number; base: number; said: string; points: number; grid: string };

/** The box of ground the view shows: the ground under a lattice of points across the canvas, or null where too little of it is ground. */
export function viewBox(hits: (number[] | null)[]): [number, number, number, number] | null {
  const on = hits.filter((h): h is number[] => !!h && h.length >= 2 && Number.isFinite(h[0]) && Number.isFinite(h[1]));
  if (on.length < 4) return null;
  const xs = on.map(h => h[0]!), ys = on.map(h => h[1]!);
  const b: [number, number, number, number] = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
  return b[2] - b[0] > 1 && b[3] - b[1] > 1 ? b : null;
}

/** An interval as typed: feet, a quarter foot to five hundred; null for anything else. */
export function intervalOf(text: string): number | null {
  const v = Number(text.trim().replace(/\s*(ft|feet|')$/i, ""));
  return Number.isFinite(v) && v >= 0.25 && v <= 500 ? v : null;
}

export type Contours = {
  /** Open the form. */
  open(): void;
  /** Work contours out and keep them: what the worker said, or the refusal in words. */
  run(ask: { interval: number; base?: number; every?: number; over: "view" | number; name?: string }): Promise<{ layer?: string | undefined; lines?: number | undefined; said?: string | undefined; why?: string | undefined }>;
};

export function attachContours(canvas: HTMLCanvasElement, engine: Engine, compute: Compute, tools: Tools, kick: () => void): Contours {
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text) e.textContent = text;
    return e;
  };
  // the user's own areas, each with its ring (a feature's place in the work's layer is its place in the list)
  const areas = () => tools.made().flatMap((m, i) => {
    if (m.kind !== "area") return [];
    const flat = Array.from(engine.ring("mywork/features", i));
    const ring: [number, number][] = [];
    for (let k = 0; k + 1 < flat.length; k += 2) ring.push([flat[k]!, flat[k + 1]!]);
    return ring.length >= 3 ? [{ id: m.id, name: m.name, ring }] : [];
  });

  const run: Contours["run"] = async ask => {
    let where: Record<string, unknown>;
    let over: string;
    if (ask.over === "view") {
      const [w, h] = [canvas.clientWidth, canvas.clientHeight];
      const hits: (number[] | null)[] = [];
      for (const fx of [0.08, 0.3, 0.5, 0.7, 0.92]) for (const fy of [0.12, 0.35, 0.6, 0.85]) { const p = Array.from(engine.pick(w * fx, h * fy)); hits.push(p.length ? p : null); }
      const b = viewBox(hits);
      if (!b) return { why: "The view does not show enough ground to work contours over." };
      where = { box: b };
      over = "the view";
    } else {
      const a = areas().find(m => m.id === ask.over);
      if (!a) return { why: "That area is not there any more." };
      where = { ring: a.ring };
      over = a.name;
    }
    const interval = ask.interval;
    let got: Got;
    try {
      got = await compute.run<Got>({ kind: "contours", interval, base: ask.base ?? 0, over, ...where });
    } catch (e) {
      return { why: e instanceof Error ? e.message : String(e) };
    }
    const r = JSON.parse(engine.work_add_contours(JSON.stringify(got), ask.every ?? 5, ask.name ?? "")) as { layer?: string; lines?: number; why?: string };
    if (r.why) return { why: r.why };
    tools.touched();
    kick();
    return { layer: r.layer, lines: r.lines, said: got.said };
  };

  let box: HTMLElement | null = null;
  const shut = () => { box?.remove(); box = null; };
  const open = () => {
    shut();
    box = el("aside", "glass owndlg");
    box.id = "ctdialog";
    box.setAttribute("role", "dialog");
    box.setAttribute("aria-label", "Contours");
    const head = el("header");
    head.append(el("b", "", "Contours"), el("span", "what", "kept as a layer of your own"));
    const x = el("button", "close", "×");
    x.setAttribute("aria-label", "Close");
    x.onclick = shut;
    head.append(x);
    const form = el("div", "form");
    const field = (label: string, value: string, hint: string) => {
      const l = el("label");
      const i = el("input");
      i.value = value;
      i.inputMode = "decimal";
      i.title = hint;
      i.setAttribute("aria-label", label);
      l.append(el("span", "", label), i);
      form.append(l);
      return i;
    };
    const every = field("Interval (ft)", "10", "0.25 to 500 ft");
    const base = field("Counted from (ft)", "0", "The levels are this plus whole intervals");
    const index = field("Name every", "5", "Every Nth level is an index contour, heavier and named");
    const l = el("label");
    l.append(el("span", "", "Over"));
    const over = el("select");
    over.setAttribute("aria-label", "Over");
    const o0 = el("option", "", "the view");
    o0.value = "view";
    over.append(o0);
    for (const a of areas()) { const o = el("option", "", a.name); o.value = String(a.id); over.append(o); }
    l.append(over);
    form.append(l);
    const line = el("p", "said");
    const go = el("button", "go", "Work out");
    go.onclick = async () => {
      const iv = intervalOf(every.value);
      if (iv === null) { line.textContent = "An interval is 0.25 to 500 ft."; line.classList.add("bad"); return; }
      const b = Number(base.value || "0"), k = Math.round(Number(index.value || "5"));
      if (!Number.isFinite(b)) { line.textContent = "The base is a number of feet."; line.classList.add("bad"); return; }
      line.classList.remove("bad");
      line.textContent = "Working them out…";
      go.disabled = true;
      const r = await run({ interval: iv, base: b, every: Number.isFinite(k) && k >= 1 ? k : 5, over: over.value === "view" ? "view" : Number(over.value) });
      go.disabled = false;
      if (r.why) { line.textContent = r.why; line.classList.add("bad"); tools.say(r.why, 6000); return; }
      tools.say(r.said ?? `${r.lines} contours`, 4000);
      shut();
    };
    const foot = el("footer");
    const cancel = el("button", "", "Cancel");
    cancel.onclick = shut;
    foot.append(line, cancel, go);
    box.append(head, form, foot);
    box.addEventListener("keydown", e => {
      if (e.key === "Escape") shut();
      else if (e.key === "Enter" && (e.target as HTMLElement).tagName !== "BUTTON") { void go.click(); e.preventDefault(); }
      e.stopPropagation();
    });
    document.body.append(box);
    every.focus();
    every.select();
  };
  return { open, run };
}
