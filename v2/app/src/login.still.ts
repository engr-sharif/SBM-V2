// The login's picture where the browser has no WebGL2 to give it: the same ground from the same place, as the lines of
// a survey, each hiding what is behind it. Drawn once, with an ordinary canvas.

import { relief, viewpoint } from "./login.scene.ts";

export function drawStill(canvas: HTMLCanvasElement, body: string, width: number, height: number, dpr: number): void {
  const g = canvas.getContext("2d", { willReadFrequently: true });   // (drawn by the processor: the graphics are the app's to start on)
  if (!g) return;
  canvas.width = Math.round(width * dpr);
  canvas.height = Math.round(height * dpr);
  const { site, world } = relief(body), { at, height: ground, wet } = viewpoint(site, world, width, height);
  g.scale(dpr, dpr);
  const { eye, yaw, half, project, horizon } = at;
  const sky = g.createLinearGradient(0, 0, 0, horizon);
  sky.addColorStop(0, "#05080a");
  sky.addColorStop(0.55, "#071015");
  sky.addColorStop(1, "#143039");
  g.fillStyle = sky;
  g.fillRect(0, 0, width, height);
  // from the farthest line to the nearest: each is filled below with the dark, so that a hill hides what it stands before
  for (let k = 0; k <= 210; k++) {
    const r = k < 60 ? 52000 * Math.pow(14000 / 52000, k / 60) : 1 / (1 / 14000 + (1 / 650 - 1 / 14000) * Math.pow((k - 60) / 150, 1.35));
    const line = new Path2D(), edge = new Path2D();
    let dry = false, low = height, x0 = 0, x1 = 0;
    for (let i = 0; i <= 420; i++) {
      const a = yaw + ((i / 420) * 2 - 1) * half * 1.15, x = eye[0] + r * Math.sin(a), y = eye[1] + r * Math.cos(a), [px, py] = project(x, y, ground(x, y));
      if (i) edge.lineTo(px, py); else { edge.moveTo(px, py); x0 = px; }
      // (nothing is drawn on water: it is the still, dark places)
      if (wet(x, y)) dry = false; else if (dry) line.lineTo(px, py); else { line.moveTo(px, py); dry = true; }
      x1 = px; low = Math.max(low, py);
    }
    const under = new Path2D(edge);
    under.lineTo(x1, low + 40);
    under.lineTo(x0, low + 40);
    const far = Math.min(1, Math.max(0, (r - 4000) / 34000));
    g.fillStyle = `rgb(${3 + 12 * far} ${5 + 30 * far} ${7 + 36 * far})`;
    g.fill(under);
    g.strokeStyle = `rgb(150 214 220 / ${0.46 - 0.3 * far})`;
    g.lineWidth = 0.8;
    g.stroke(line);
  }
}
