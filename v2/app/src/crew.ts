// Mo and John, on the bench over the Herman Impoundment: two brick-toy
// engineers with a drawing (the engine's `crew.rs`). They are an easter egg.
// Nothing in the page points to them and nothing waits on them: they are found
// by somebody who looks closely, walks up to them, or types a name in the find
// box. A click has them turn and wave.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Command } from "./palette.ts";

const NAMES = ["Mo", "John"];

export type Crew = {
  /** Which of them is under a place on the view: the name, or null. */
  at(x: number, y: number): string | null;
  /** A click there: true if it was on one of them. */
  click(x: number, y: number): boolean;
  /** Go and see them. */
  visit(): void;
  command(): Command;
};

export function attachCrew(engine: Engine, kick: () => void): Crew {
  const at = (x: number, y: number) => NAMES[engine.crew_under(x, y)] ?? null;
  const visit = () => { engine.fly(6373360, 2127748, 100, 12, 44, 1.6); kick(); };
  return {
    at, visit,
    click(x, y) { if (at(x, y) === null) return false; engine.crew_wave(); kick(); return true; },
    command: () => ({ id: "crew", name: "Mo and John, out on the site", words: "engineers crew team hard hat easter egg", of: "Hello", run: visit }),
  };
}
