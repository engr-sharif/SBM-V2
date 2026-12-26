// The arithmetic of a hand on the glass, in node: node test/gesture.test.mjs
//
// What a press amounts to is decided from its events' own clock and places
// (src/gesture.ts), so it can be checked here with no page: a tap, a hold and
// a drag; that a late handler changes none of them; whose touch is the palm's;
// where the magnifier stands and what it shows; and what the bar under the
// thumb offers for what is in hand. Prints PASS/FAIL lines; any FAIL exits 1.

import { HOLD_MS, LOUPE_OFF, LOUPE_PX, LOUPE_ZOOM, PALM_MS, PRESS_MS, TAP_MS, Palm, barFor, blunt, heldUp, loupeAt, loupeSource, pointerOf, slop, strays, verdict } from "../src/gesture.ts";

let failed = 0;
const check = (name, ok, detail = "") => { if (!ok) failed++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${detail ? "  " + detail : ""}`); };
const at = (x, y, t) => ({ x, y, t });

// ---- a press: tap, hold, drag
const d = at(100, 200, 1000);
check("a finger lifted soon, where it went down, is a tap; still down, nothing yet", verdict(d, at(102, 201, 1120), true, false, HOLD_MS) === "tap" && verdict(d, at(102, 201, 1120), false, false, HOLD_MS) === "wait");
check("one that stays still for the hold time is a hold, lifted or not — and the instant a tap stops being one", verdict(d, at(100, 200, 1000 + HOLD_MS), false, false, HOLD_MS) === "hold" && verdict(d, at(100, 200, 1000 + HOLD_MS), true, false, HOLD_MS) === "hold" && verdict(d, at(100, 200, 999 + HOLD_MS), true, false, HOLD_MS) === "tap" && HOLD_MS === TAP_MS);
check("one that strayed is a drag, however long it was down", verdict(d, at(140, 200, 1050), false, true, HOLD_MS) === "drag" && verdict(d, at(100, 200, 5000), true, true, HOLD_MS) === "drag");
check("with no tool in hand the hold is the longer one", PRESS_MS > HOLD_MS && verdict(d, at(100, 200, 1400), true, false, PRESS_MS) === "tap" && verdict(d, at(100, 200, 1000 + PRESS_MS), false, false, PRESS_MS) === "hold");
// the page was busy for 600 ms and heard of the lift late: the lift's own time is what counts
const heard = 1700, lifted = at(101, 200, 1090);
check("a slow frame does not turn a tap into a hold: the verdict is the events' own, not the handler's", heard - d.t > HOLD_MS && verdict(d, lifted, true, strays(d, lifted, "touch"), HOLD_MS) === "tap");
check("a timer that rings late is known to be late", !heldUp(1350, 1380) && heldUp(1350, 1391) && heldUp(1350, 1950));

// ---- per event, not per device
check("what is pointing is the event's own word for it", pointerOf("touch") === "touch" && pointerOf("pen") === "pen" && pointerOf("mouse") === "mouse" && pointerOf("") === "mouse");
check("a fingertip may roll 10 px and is twice as blunt; a pen and a mouse 4 px and fine", slop("touch") === 10 && slop("pen") === 4 && slop("mouse") === 4 && blunt("touch") === 2 && blunt("pen") === 1 && blunt("mouse") === 1);
check("straying is measured from where the press began, by the pointer's own slop", !strays(d, at(106, 208, 0), "touch") && strays(d, at(107, 208, 0), "touch") && !strays(d, at(104, 200, 0), "mouse") && strays(d, at(104, 201, 0), "pen"), `${Math.hypot(6, 8)} px and ${Math.hypot(7, 8).toFixed(1)} px`);

// ---- the palm beside the pencil
const palm = new Palm();
const before = palm.rests(500);
palm.penDown();
const during = palm.rests(600);
palm.penUp(1000);
check("a touch is the palm's while the pencil is down and for a moment after it lifts, and nobody's before or later", !before && during && palm.rests(1000 + PALM_MS - 1) && !palm.rests(1000 + PALM_MS));
palm.penDown(); palm.penDown(); palm.penUp(2000);
check("two tips down: one lifting leaves the other down", palm.rests(9000));

// ---- the magnifier
const [W, H] = [390, 844];
const mid = loupeAt(200, 500, W, H);
check("the magnifier stands straight above the fingertip, clear of the finger", mid[0] === 200 && mid[1] === 500 - LOUPE_OFF && LOUPE_OFF - LOUPE_PX / 2 >= 30);
const top = loupeAt(300, 40, W, H), topL = loupeAt(60, 40, W, H);
check("with no room above it goes beside, on the side with more room, never under the finger", top[0] < 300 - LOUPE_PX / 2 && top[1] <= 70 && topL[0] > 60 + LOUPE_PX / 2 - 30 && topL[1] <= 70, `${top} and ${topL}`);
const whole = [[0, 0], [W, 0], [0, H], [W, H], [2, 400], [W - 2, 400], [195, 2]].map(([x, y]) => loupeAt(x, y, W, H));
check("it is always whole inside the view", whole.every(([x, y]) => x - LOUPE_PX / 2 >= 0 && x + LOUPE_PX / 2 <= W && y - LOUPE_PX / 2 >= 0 && y + LOUPE_PX / 2 <= H), JSON.stringify(whole));
const src = loupeSource(200, 500, 3);
check("it shows the square of the picture round the fingertip that fills it at its enlargement", src[2] === (LOUPE_PX / LOUPE_ZOOM) * 3 && src[0] + src[2] / 2 === 600 && src[1] + src[2] / 2 === 1500 && LOUPE_PX === 120 && LOUPE_ZOOM === 2.5, src.join(", "));

// ---- the bar under the thumb
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
check("no bar with nothing in hand, or a tool with no point yet", barFor(null, false) === null && barFor({ kind: "distance", points: 0 }, false) === null && barFor({ kind: "text", points: 0 }, false) === null);
check("a sketch: take back and put down from its first point, finish once it is enough to keep", same(barFor({ kind: "distance", points: 1 }, false), { done: "wait", undo: true, cancel: true }) && same(barFor({ kind: "distance", points: 2 }, false), { done: true, undo: true, cancel: true }) && same(barFor({ kind: "area", points: 2 }, false), { done: "wait", undo: true, cancel: true }) && same(barFor({ kind: "area", points: 3 }, false), { done: true, undo: true, cancel: true }) && same(barFor({ kind: "fence", points: 2 }, false), { done: true, undo: true, cancel: true }));
check("a dimension finishes itself: only take back and put down", same(barFor({ kind: "dimension", points: 1 }, false), { done: false, undo: true, cancel: true }));
check("something being done to a feature is put down from the bar at once (its card began it)", same(barFor({ kind: "move", points: 0 }, false), { done: false, undo: false, cancel: true }) && same(barFor({ kind: "rotate", points: 1 }, false), { done: false, undo: true, cancel: true }));
check("a shape being changed has Done and nothing else", same(barFor({ kind: "edit", points: 4 }, true), { done: true, undo: false, cancel: false }));

console.log(failed ? `${failed} FAILED` : "all passed");
process.exit(failed ? 1 : 0);
