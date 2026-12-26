// What an area's volume or a line's sections can be taken against by name, in node: node test/against.test.mjs
//
// The comparisons are the worker's (held natively); this holds what is offered,
// what each choice is called, and what the worker is told of it. Prints
// PASS/FAIL lines; any FAIL exits 1.

import { askOf, boxOf, byName, choices, padSaid, padsNow, rose } from "../src/against.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

check([0, 11, 12, 90, 135, 180, 270, 350, 359, 360, -45].map(rose).join() === "N,N,NNE,E,SE,S,W,N,N,N,NW", "a bearing is named as a wind is", [0, 11, 12, 90, 135, 180, 270, 350, 359, 360, -45].map(rose).join(" "));

const ring = [[0, 0], [200, 0], [200, 200], [0, 200]];
const pads = [
  { id: 7, name: "Bench", ring, plan: { z: 1382.71, ratio: 3, grade_pct: 0, grade_dir: 0 } },
  { id: 9, name: "Laydown", ring, plan: { z: 1390, ratio: 2, grade_pct: 2.5, grade_dir: 135 } },
];
check(padSaid(pads[0].plan) === "1,382.7 ft" && padSaid(pads[1].plan) === "1,390.0 ft, falling 2.5 % to SE", "a pad in a few words is its elevation, and its fall if it has one", pads.map(p => padSaid(p.plan)).join(" | "));

const listed = [
  { id: "res_excbottom", label: "Residential excavation bottom", chunk: "g/a", bbox: [100, 100, 300, 300], note: "the ground less the depth" },
  { id: "eg_ea", label: "EA existing ground (Civil 3D TIN)", chunk: "g/b", bbox: [150, 150, 900, 900], note: "EA's own TIN", short: "existing ground (Civil 3D TIN)", asked: true, check: true },
  { id: "borrow_eg", label: "Borrow area", chunk: "g/c", bbox: [0, -900, 200, -100], note: "", short: "borrow area existing ground", asked: true, check: true },
];
const c = choices(pads, listed, boxOf(ring));
check(c.map(g => g.group).join() === "A pad,EA" && c[0].list.map(x => x.text).join() === "a pad: Bench,a pad: Laydown" && c[0].list[1].value === "pad:9", "every pad kept is offered, by the name of the area it is on", c[0].list.map(x => x.text).join(" · "));
check(c[1].list.map(x => x.text).join() === "EA: residential excavation bottom,EA: existing ground (Civil 3D TIN)" && c[1].list.map(x => x.value).join() === "ea:res_excbottom,ea:eg_ea", "and the surfaces of EA's that reach the area, and no others", c[1].list.map(x => x.text).join(" · "));
check(/a check on the lidar, not a design$/.test(c[1].list[1].tip) && !/check/.test(c[1].list[0].tip), "a survey is offered as the check it is", c[1].list[1].tip);
check(choices([], listed, [5000, 5000, 5100, 5100]).length === 0, "where there is neither there is nothing to choose, and no empty heading");
const lost = choices(pads, null, boxOf(ring));
check(lost[1].list.length === 1 && lost[1].list[0].off === true && /did not load/.test(lost[1].list[0].text), "a list that did not come is said in its place, and cannot be chosen", lost[1].list[0].text);

check(["tin", "plane", "lowest", "fixed", ""].every(v => !byName(v)) && byName("pad:7") && byName("ea:eg_ea"), "a base read off the edge is not a choice by name");
check(JSON.stringify(askOf("ea:eg_ea", pads)) === '{"surface":"eg_ea"}', "a surface is asked for by its id");
check(JSON.stringify(askOf("pad:9", pads)) === JSON.stringify({ name: "Laydown", pad: { ring, z: 1390, ratio: 2, grade_pct: 2.5, grade_dir: 135 } }), "a pad is told whole, as it is now: its outline, elevation, slopes and fall");
check(askOf("pad:8", pads) === null, "a pad that is gone is known to be");

const cap = { rev: "r8", bbox: [-50, -50, 50, 50], top: () => new Uint8Array([83, 66, 90, 49]) };
check(choices([], [], boxOf(ring), cap)[0].list[0].value === "cap:r8" && /concept/.test(choices([], [], boxOf(ring), cap)[0].list[0].text) && choices([], [], [500, 500, 600, 600], cap).length === 0, "the cap's design is offered where it reaches, as the concept it is");
check(JSON.stringify(askOf("cap:r8", pads, cap)) === JSON.stringify({ heights: btoa("SBZ1"), name: "cap design r8", note: "the Northwest Pit cap, a concept" }) && askOf("cap:r7", pads, cap) === null && askOf("cap:r8", pads) === null && byName("cap:r8"), "it is handed to the worker as it stands; another revision, or none here, is known to be gone");

// ---- the pads, off the store: an area with a pad on it, and nothing else
const store = [{ id: 1, name: "Line 1" }, { id: 7, name: "Bench", pad: pads[0].plan }, { id: 8, name: "Area 1" }];
const engine = { work: () => JSON.stringify(store), ring: (layer, i) => (layer === "mywork/features" && i === 1 ? new Float64Array(ring.flat()) : new Float64Array()) };
const now = padsNow(engine);
check(now.length === 1 && now[0].id === 7 && JSON.stringify(now[0].ring) === JSON.stringify(ring) && now[0].plan.z === 1382.71, "the pads there are now are the areas that carry one, with their outlines", JSON.stringify(now[0]?.name));

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
