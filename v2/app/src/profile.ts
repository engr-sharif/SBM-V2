// The ground along a line: a small chart on the line's card.
//
// The engine walks the line and says how high the ground is at each place;
// this draws it, and while the pointer is over the chart a mark on the view
// shows where on the ground that place is.

import type { Engine } from "./pkg/sbmm_web.js";

const NS = "http://www.w3.org/2000/svg";
const [W, H, L, R, T, B] = [276, 118, 8, 8, 16, 18];
const ft = (v: number, dp = 1) => `${v.toLocaleString("en-US", { minimumFractionDigits: dp, maximumFractionDigits: dp })} ft`;

/** The chart for the user's line `id`, or null when there is no ground along it to draw. */
export function profileChart(engine: Engine, id: number, kick: () => void): HTMLElement | null {
  const flat = engine.work_profile(id, 260);
  const n = flat.length / 4;
  if (n < 2) return null;
  const d = (i: number) => flat[i * 4]!, z = (i: number) => flat[i * 4 + 1]!;
  let [lo, hi] = [Infinity, -Infinity];
  for (let i = 0; i < n; i++) if (!Number.isNaN(z(i))) { lo = Math.min(lo, z(i)); hi = Math.max(hi, z(i)); }
  if (!Number.isFinite(lo)) return null;
  // level ground still gets a band to be drawn in
  const pad = Math.max((hi - lo) * 0.08, 0.5);
  const [z0, z1, len] = [lo - pad, hi + pad, d(n - 1)];
  const X = (v: number) => L + (v / len) * (W - L - R), Y = (v: number) => T + (1 - (v - z0) / (z1 - z0)) * (H - T - B);

  // the line, broken where there is no ground; and the same closed to the foot of the chart
  let [line, area, open] = ["", "", -1];
  for (let i = 0; i <= n; i++) {
    const has = i < n && !Number.isNaN(z(i));
    if (has) {
      line += `${open < 0 ? "M" : "L"}${X(d(i)).toFixed(1)} ${Y(z(i)).toFixed(1)}`;
      if (open < 0) { open = i; area += `M${X(d(i)).toFixed(1)} ${H - B}`; }
      area += `L${X(d(i)).toFixed(1)} ${Y(z(i)).toFixed(1)}`;
    } else if (open >= 0) { area += `L${X(d(i - 1)).toFixed(1)} ${H - B}Z`; open = -1; }
  }

  const box = document.createElement("div");
  box.className = "profile";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", `The ground along the line: ${ft(lo)} to ${ft(hi)} over ${ft(len, 0)}`);
  svg.innerHTML =
    `<path class="a" d="${area}"/><path class="l" d="${line}"/>` +
    `<line class="x" x1="${L}" x2="${W - R}" y1="${H - B}" y2="${H - B}"/>` +
    `<text x="${L}" y="11">${ft(hi)}</text><text x="${L}" y="${H - 5}">${ft(lo)}</text><text x="${W - R}" y="${H - 5}" text-anchor="end">${ft(len, 0)}</text>` +
    `<g class="c" visibility="hidden"><line y1="${T}" y2="${H - B}"/><circle r="3.2"/></g>`;
  const cursor = svg.querySelector<SVGGElement>(".c")!;
  const said = document.createElement("p");
  said.textContent = " ";
  box.append(svg, said);

  svg.addEventListener("pointermove", e => {
    const r = svg.getBoundingClientRect();
    const at = (((e.clientX - r.left) / r.width) * W - L) / (W - L - R) * len;
    // the place nearest the pointer that has ground
    let [best, gap] = [-1, Infinity];
    for (let i = 0; i < n; i++) if (!Number.isNaN(z(i)) && Math.abs(d(i) - at) < gap) { best = i; gap = Math.abs(d(i) - at); }
    if (best < 0) return;
    cursor.setAttribute("visibility", "visible");
    cursor.querySelector("line")!.setAttribute("x1", String(X(d(best))));
    cursor.querySelector("line")!.setAttribute("x2", String(X(d(best))));
    cursor.querySelector("circle")!.setAttribute("cx", String(X(d(best))));
    cursor.querySelector("circle")!.setAttribute("cy", String(Y(z(best))));
    said.textContent = `${ft(d(best), 0)} along · ground ${ft(z(best))}`;
    engine.mark(flat[best * 4 + 2]!, flat[best * 4 + 3]!);
    kick();
  });
  svg.addEventListener("pointerleave", () => { cursor.setAttribute("visibility", "hidden"); said.textContent = " "; engine.mark(NaN, NaN); kick(); });
  return box;
}
