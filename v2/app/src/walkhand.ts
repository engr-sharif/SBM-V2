// The stick under a thumb, as arithmetic: nothing here touches the page, so it
// runs in node too (test/walkhand.test.mjs).

export type Stick = { x: number; y: number; run: boolean };

/** Nearer its middle than this share of its radius a thumb is resting, not pushing. */
const REST = 0.14;
/** The push is whole at this share of the radius; past the rim one runs. */
const FULL = 0.72;
const RUN = 1.15;

/** Where a thumb `dx`, `dy` pixels from the middle of a stick of radius `r` pushes it: right and forward, each −1 to 1. */
export function stickOf(dx: number, dy: number, r: number): Stick {
  const d = Math.hypot(dx, dy) / Math.max(1, r);
  if (!(d > REST)) return { x: 0, y: 0, run: false };
  // from nothing at the edge of rest to the whole of it, gently at first
  const k = Math.min(1, (d - REST) / (FULL - REST)), push = k * (0.5 + 0.5 * k);
  const n = Math.hypot(dx, dy);
  return { x: (dx / n) * push, y: (-dy / n) * push, run: d > RUN };
}
