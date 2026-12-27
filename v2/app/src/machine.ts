// How the view runs on this computer: its graphics card, and how evenly the last
// movements were drawn. The end of the `?` panel, in words, and a press that
// copies the numbers behind them. They stay on this page: nothing is sent.

/** The last frames of movements kept: half a minute at sixty a second. */
const KEPT = 1800;

/** What a run of the times between frames amounts to: the middle one, the slow ones, and how many made a hitch that is seen. */
export function paceOf(gaps: readonly number[]): { frames: number; fps: number; p50: number; p95: number; worst: number; hitches: number } | null {
  if (gaps.length < 20) return null;
  const s = [...gaps].sort((a, b) => a - b), at = (q: number) => s[Math.min(s.length - 1, Math.floor(q * s.length))]!;
  const p50 = at(0.5);
  // (a hitch is a frame that took more than twice the usual and was long enough to be seen)
  return { frames: s.length, fps: Math.round(1000 / p50), p50, p95: at(0.95), worst: s[s.length - 1]!, hitches: s.filter(g => g > 2 * p50 && g > 30).length };
}

export type Machine = { /** A frame of a movement was drawn, this long after the one before it, ms. */ frame(gap: number): void; said(): { card: string; pace: string }; text(): string };

export function attachMachine(panel: HTMLElement, o: { backend: string; quality(): string; canvas: HTMLCanvasElement; ready: number; copy(text: string): Promise<boolean>; say(text: string): void }): Machine {
  const gaps: number[] = [];
  let next = 0;
  let card = o.backend;
  // WebGPU keeps the card's name from the engine; the page can ask what it is told
  if (/WebGpu/i.test(o.backend)) {
    type Gpu = { requestAdapter(x?: object): Promise<{ info?: Record<string, string> } | null> };
    void (navigator as unknown as { gpu?: Gpu }).gpu?.requestAdapter({ powerPreference: "high-performance" }).then(a => {
      const i = a?.info, name = [i?.["vendor"], i?.["architecture"], i?.["description"] || i?.["device"]].filter(Boolean).join(" ");
      if (name) card = `WebGPU · ${name}`;
      draw();
    }).catch(() => {});
  }
  const h = document.createElement("h3"), dl = document.createElement("dl"), p = document.createElement("p"), copy = document.createElement("button");
  h.textContent = "This computer";
  p.className = "machine";
  copy.textContent = "Copy the numbers";
  copy.title = "The graphics card and the pace of the last movements, as text";
  p.append(copy);
  panel.append(h, dl, p);

  const said = () => {
    const k = paceOf(gaps);
    return { card, pace: k ? `${k.fps} frames a second${k.hitches ? ` · ${k.hitches} hitch${k.hitches === 1 ? "" : "es"} in ${k.frames} frames` : " · even"}` : "Not measured: move the view for a moment" };
  };
  const text = () => {
    const k = paceOf(gaps), c = o.canvas;
    return [
      `Graphics: ${card}`,
      `View: ${c.width} x ${c.height} pixels (${c.clientWidth} x ${c.clientHeight}, scale ${devicePixelRatio})`,
      k ? `Moving: ${k.fps} frames a second; middle ${k.p50.toFixed(1)} ms, slow ${k.p95.toFixed(1)} ms, worst ${k.worst.toFixed(0)} ms; ${k.hitches} hitches in ${k.frames} frames` : "Moving: not measured",
      `Drawing: ${o.quality()}`,
      `First picture after ${(o.ready / 1000).toFixed(1)} s · ${navigator.hardwareConcurrency} cores`,
      `Browser: ${navigator.userAgent}`,
    ].join("\n");
  };
  const row = (k: string, v: string) => { const dt = document.createElement("dt"), dd = document.createElement("dd"); dt.textContent = k; dd.textContent = v; dl.append(dt, dd); };
  function draw(): void { const s = said(); dl.replaceChildren(); row("Graphics", s.card); row("Moving", s.pace); }
  new MutationObserver(() => { if (!panel.hidden) draw(); }).observe(panel, { attributes: true, attributeFilter: ["hidden"] });
  draw();
  copy.onclick = () => void o.copy(text()).then(ok => o.say(ok ? "The numbers are copied." : "The browser would not copy the numbers."));
  return { frame(gap) { gaps[next] = gap; next = (next + 1) % KEPT; }, said, text };
}
