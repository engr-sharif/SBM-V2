// The offline copy: the hosted app kept on this device, to open with no signal.
//
// One button in the "?" panel. It asks the service worker (public/sw.js) to
// keep the page's own files and every chunk of the pack — about 135 MB — and
// says how far it has got. Until it is asked for, the worker answers no
// request. A copy of an older build says so, and updating it fetches only the
// chunks that changed (they are named by their content). The portable build
// has none of this: it is already a folder on the disk.

import type { Engine } from "./pkg/sbmm_web.js";

type Kept = { when: string; files: number; built: string };
type Said =
  | { type: "state"; kept: Kept | null }
  | { type: "checked"; missing: number }
  | { type: "progress"; done: number; total: number; bytes: number }
  | { type: "kept"; kept: Kept; fetched: number }
  | { type: "failed"; why: string }
  | { type: "dropped" };

export const mb = (n: number) => `${(n / 1e6).toFixed(n < 1e7 ? 1 : 0)} MB`;
/** What the panel says of a copy: none, kept, or kept but of an older build. */
export function words(kept: Kept | null, missing: number, size: number): string {
  if (!kept) return `None kept. A copy is the whole app, ${mb(size)}, on this device: it then opens with no signal.`;
  const day = kept.when.slice(0, 10);
  return missing > 0 ? `Kept on ${day}, of an older build: ${missing.toLocaleString("en-US")} of its files have changed.` : `Kept on ${day}: this opens with no signal.`;
}

export type Offline = { state(): Promise<{ kept: Kept | null; missing: number }>; keep(): Promise<string>; drop(): Promise<void>; said(): string };

/** Add the offline copy to the "?" panel. Nothing is added (and null comes back) where there can be none. */
export function attachOffline(engine: Engine, panel: HTMLElement): Offline | null {
  if (__PORTABLE__ || !("serviceWorker" in navigator) || !/^https?:$/.test(location.protocol)) return null;
  const h = document.createElement("h3");
  h.textContent = "Offline copy";
  const box = document.createElement("div");
  box.className = "offline";
  const line = document.createElement("p");
  const bar = document.createElement("progress");
  bar.hidden = true;
  const go = document.createElement("button"), drop = document.createElement("button");
  drop.textContent = "Remove";
  drop.hidden = true;
  box.append(line, bar, go, drop);
  panel.append(h, box);

  let size = 135e6;
  const reg = navigator.serviceWorker.register("./sw.js").then(() => navigator.serviceWorker.ready);
  /** Ask the worker one thing and wait for the answer of one of the kinds given. */
  const ask = async <T extends Said["type"]>(msg: object, until: T[], each?: (m: Said) => void): Promise<Extract<Said, { type: T }>> => {
    const r = await reg;
    return new Promise(resolve => {
      const on = (e: MessageEvent<Said>) => {
        each?.(e.data);
        if ((until as string[]).includes(e.data.type)) { navigator.serviceWorker.removeEventListener("message", on); resolve(e.data as Extract<Said, { type: T }>); }
      };
      navigator.serviceWorker.addEventListener("message", on);
      r.active!.postMessage(msg);
    });
  };
  const state = async () => {
    const { kept } = await ask({ type: "state" }, ["state"]);
    const missing = kept ? (await ask({ type: "check", files: engine.chunk_files() }, ["checked"])).missing : 0;
    return { kept, missing };
  };
  const show = async () => {
    const { kept, missing } = await state();
    line.textContent = words(kept, missing, size);
    go.textContent = !kept ? "Keep an offline copy" : missing > 0 ? "Update the copy" : "Check again";
    go.disabled = false;
    drop.hidden = !kept;
    bar.hidden = true;
  };
  const keep = async (): Promise<string> => {
    go.disabled = true;
    drop.hidden = true;
    // ask the browser not to clear it when the disk runs short; it may say no, and the copy is kept all the same
    try { await navigator.storage?.persist?.(); } catch { /* not offered here */ }
    bar.hidden = false;
    bar.removeAttribute("value");
    const end = await ask({ type: "keep", files: engine.chunk_files() }, ["kept", "failed"], m => {
      if (m.type !== "progress") return;
      bar.max = m.total; bar.value = m.done;
      line.textContent = `Keeping ${m.done.toLocaleString("en-US")} of ${m.total.toLocaleString("en-US")} files · ${mb(m.bytes)} fetched`;
    });
    await show();
    if (end.type === "failed") { line.textContent = `The copy is not whole: ${end.why}. What was fetched is kept; ask again to go on.`; return end.why; }
    return "";
  };
  go.onclick = () => void keep();
  drop.onclick = async () => { drop.disabled = true; await ask({ type: "drop" }, ["dropped"]); drop.disabled = false; await show(); };
  void fetch("./shell.json").then(r => r.json()).then((j: { bytes?: number }) => { if (j.bytes) size = j.bytes; }).catch(() => {}).then(show);
  return { state, keep, drop: async () => { await ask({ type: "drop" }, ["dropped"]); await show(); }, said: () => line.textContent ?? "" };
}
