// The tools: distance, area and point, and what the user has made with them.
//
// The engine holds the work and the tool in hand and works out every number;
// this is the bar, the keys, the line that says what the tool has measured so
// far, and the session (what was made is kept between visits). A tool takes
// CLICKS only: a drag still moves the view, so the view can be moved in the
// middle of a sketch, in plan or in 3D.

import type { Engine } from "./pkg/sbmm_web.js";

export type Made = { id: number; kind: string; name: string; text: string; rows: [string, string][] };
export type Tools = {
  /** A tool is in hand: clicks on the view are its. */
  active(): boolean;
  click(x: number, y: number): void;
  move(x: number, y: number): void;
  finish(): void;
  made(): Made[];
  remove(id: number): void;
  rename(id: number, name: string): void;
};

const STORE = "sbv2.work.v1";
const HINT: Record<string, string> = {
  distance: "click to add a point · double-click or Enter to finish · Esc to stop",
  area: "click round the area · double-click or Enter to finish · Esc to stop",
  point: "click a place · Esc to stop",
};

/** `changed` is called whenever what the user has made is different. */
export function attachTools(canvas: HTMLCanvasElement, engine: Engine, kick: () => void, changed: () => void): Tools {
  const bar = document.getElementById("tools")!;
  const mode = document.getElementById("mode")!;
  const toastEl = document.getElementById("toast")!;
  const [undoBtn, redoBtn] = [document.getElementById("undo") as HTMLButtonElement, document.getElementById("redo") as HTMLButtonElement];
  let tool = "";

  let toastTimer = 0;
  const toast = (text: string) => {
    toastEl.textContent = text;
    toastEl.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => { toastEl.hidden = true; }, 2200);
  };

  /** The line at the foot of the view, from the engine's account of the tool in hand. */
  const say = () => {
    const s = JSON.parse(engine.tool_state()) as { kind: string; points: number; text: string; detail: string } | null;
    mode.hidden = !s;
    if (!s) return;
    const [b, v, d, hint] = mode.children as unknown as HTMLElement[];
    b!.textContent = s.kind;
    v!.textContent = s.text;
    d!.textContent = s.detail;
    hint!.textContent = HINT[s.kind] ?? "";
  };
  const buttons = () => {
    for (const b of bar.querySelectorAll<HTMLButtonElement>("[data-tool]")) b.setAttribute("aria-pressed", String(b.dataset["tool"] === tool));
    const [u, r] = engine.work_history();
    undoBtn.disabled = !u;
    redoBtn.disabled = !r;
    canvas.classList.toggle("tool", tool !== "");
  };
  const save = () => { try { localStorage.setItem(STORE, engine.work_json()); } catch { /* a full or private store: the work is still on the view */ } };
  const after = () => { save(); buttons(); say(); changed(); kick(); };

  const take = (kind: string) => {
    tool = engine.tool(kind === tool ? "" : kind) ? kind : "";
    buttons();
    say();
    kick();
  };
  const finish = () => {
    if (!tool) return;
    if (engine.tool_finish() < 0) toast(tool === "area" ? "An area needs three points." : "A distance needs two points.");
    else after();
  };
  const undo = () => {
    // with a sketch in hand, undo takes back its last point
    if (tool && engine.tool_back()) { say(); kick(); return; }
    const what = engine.work_undo();
    if (what) { toast(`Undid: ${what}`); after(); }
  };
  const redo = () => {
    const what = engine.work_redo();
    if (what) { toast(`Redid: ${what}`); after(); }
  };

  for (const b of bar.querySelectorAll<HTMLButtonElement>("[data-tool]")) b.onclick = () => take(b.dataset["tool"]!);
  undoBtn.onclick = undo;
  redoBtn.onclick = redo;
  addEventListener("keydown", e => {
    if ((e.target as HTMLElement).matches?.("input, textarea, [contenteditable]")) return;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (mod && k === "z") { (e.shiftKey ? redo : undo)(); e.preventDefault(); }
    else if (mod && k === "y") { redo(); e.preventDefault(); }
    else if (mod || e.altKey) return;
    else if (k === "d") take("distance");
    else if (k === "a") take("area");
    else if (k === "p") take("point");
    else if (!tool) return;
    else if (k === "escape") { take(tool); e.stopPropagation(); }
    else if (k === "enter") finish();
    else if (k === "backspace") { if (engine.tool_back()) { say(); kick(); } e.preventDefault(); }
  }, true);

  // what was made on an earlier visit
  try {
    const was = localStorage.getItem(STORE);
    if (was) engine.work_load(was);
  } catch { /* a session that cannot be read is not loaded */ }
  buttons();

  return {
    active: () => tool !== "",
    click(x, y) {
      const r = engine.tool_click(x, y);
      if (r < 0) toast("No ground there.");
      else if (r > 0) after();
      else { say(); kick(); }
    },
    move(x, y) { engine.tool_move(x, y); say(); kick(); },
    finish,
    made: () => JSON.parse(engine.work()) as Made[],
    remove(id) { if (engine.work_remove(id)) after(); },
    rename(id, name) { if (engine.work_rename(id, name)) after(); },
  };
}
