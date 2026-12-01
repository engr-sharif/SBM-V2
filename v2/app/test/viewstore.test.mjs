// What is believed of a kept view, in node: node test/viewstore.test.mjs
import { poseOf, readPose, urlPose, record, same, readViews, writeViews, withView, nextName, nameOf, turned, STANDARD, MOST, NAME_MAX, PAD_FT } from "../src/viewstore.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

// a site the size of this one: its surveyed box, and the range the whole of it is seen from
const SITE = { box: [6366700, 2123600, 6376400, 2132500], far: 12000 };
const GOOD = { x: 6371500, y: 2129300, az: 215.5, el: 32, range: 1800 };

// ---- one view
check(JSON.stringify(poseOf(GOOD, SITE)) === JSON.stringify(GOOD), "a view of the site is taken as it was kept");
const kept = record({ x: 6371500.123456, y: 2129300.987654, az: 725.00049, el: 90, range: 1800.004 });
check(kept.x === 6371500.12 && kept.y === 2129300.99 && kept.az === 5 && kept.plan === true && kept.range === 1800 && record(GOOD).plan === false, "it is kept to the hundredth of a foot, its bearing inside one turn, and plan or 3D said outright", JSON.stringify(kept));
check(poseOf({ ...GOOD, el: 40, plan: true }, SITE).el === 90 && poseOf({ ...GOOD, plan: false }, SITE).el === 32, "a record that says plan is straight down");
check(poseOf({ ...GOOD, az: -90 }, SITE).az === 270 && poseOf({ ...GOOD, az: 720 }, SITE).az === 0, "a bearing is brought inside one turn");
const bad = [null, undefined, 7, "x", [], {}, { ...GOOD, x: "6371500" }, { ...GOOD, y: NaN }, { ...GOOD, range: Infinity }, { ...GOOD, az: null }, { x: 6371500, y: 2129300 }, { ...GOOD, plan: "yes" },
  { ...GOOD, x: SITE.box[0] - PAD_FT - 1 }, { ...GOOD, x: SITE.box[2] + PAD_FT + 1 }, { ...GOOD, y: SITE.box[1] - PAD_FT - 1 }, { ...GOOD, y: SITE.box[3] + PAD_FT + 1 }, { ...GOOD, x: 0, y: 0 }, { ...GOOD, x: 637150, y: 212930 },
  { ...GOOD, range: 5 }, { ...GOOD, range: 0 }, { ...GOOD, range: -1800 }, { ...GOOD, range: SITE.far * 4 + 1 }, { ...GOOD, el: 0 }, { ...GOOD, el: -30 }, { ...GOOD, el: 91 }];
const let_in = bad.filter(v => poseOf(v, SITE) !== null);
check(let_in.length === 0, "anything else is no view: a number missing or not finite, a place off the site, a range nearer than the rig goes or so far the site is a dot, a tilt that is none", let_in.map(v => JSON.stringify(v)).join(" | "));
check(poseOf({ ...GOOD, x: SITE.box[0] - PAD_FT + 1 }, SITE) !== null && poseOf({ ...GOOD, range: SITE.far * 4 }, SITE) !== null && poseOf({ ...GOOD, el: 2.9 }, SITE) !== null && poseOf({ ...GOOD, range: 20 }, SITE) !== null, "a little outside the surveyed box, the lowest tilt and the nearest range the rig allows are still views");
check(readPose(JSON.stringify(record(GOOD)), SITE)?.range === 1800 && readPose(null, SITE) === null && readPose("", SITE) === null && readPose("{not json", SITE) === null && readPose("null", SITE) === null && readPose("[1,2,3]", SITE) === null, "the store's text is read back; nothing, or text that is not a record, is no view");

// ---- a view named in the address
check(urlPose("home", SITE) === "home" && urlPose(" HOME ", SITE) === "home", "the address may ask for the whole site");
check(JSON.stringify(urlPose("6371500,2129300,215.5,32,1800", SITE)) === JSON.stringify(GOOD), "or name a view: x, y, bearing, tilt, range");
check([null, "", "6371500,2129300", "6371500,2129300,0,45,1800,7", "a,b,c,d,e", "6371500,2129300,,45,1800", "0,0,0,45,1800", "6371500,2129300,0,45,9e9"].every(t => urlPose(t, SITE) === null), "an address that names no view of this site names none");

// ---- two poses that are one view
check(same(GOOD, { ...GOOD, x: GOOD.x + 0.4, az: GOOD.az + 0.01 }) && !same(GOOD, { ...GOOD, x: GOOD.x + 5 }) && !same(GOOD, { ...GOOD, az: GOOD.az + 1 }) && !same(GOOD, { ...GOOD, el: 33 }) && !same(GOOD, { ...GOOD, range: 1900 }), "a view is the same view within what cannot be seen, and another beyond it");
check(same({ ...GOOD, az: 359.99 }, { ...GOOD, az: 0.01 }) && same({ ...GOOD, range: 12000 }, { ...GOOD, range: 12000, x: GOOD.x + 10 }), "north is north from either side; from far off, a few feet are nothing");

// ---- the views with a name
let list = [];
for (let i = 0; i < MOST; i++) list = withView(list, `  View   ${i + 1} `, { ...GOOD, az: i }).list;
check(list.length === MOST && list[0].name === "View 1" && list[11].az === 11, "a dozen views are kept, each under its name with the spaces a name does not need taken out");
const full = withView(list, "One more", GOOD);
check(full.list === list && /12 views are kept: remove one first/.test(full.why), "a thirteenth is refused in words, and none is dropped to make room", full.why);
const again = withView(list, "View 3", { ...GOOD, az: 99 });
check(again.why === "" && again.list.length === MOST && again.list[2].az === 99 && again.list[2].name === "View 3", "a name already kept is that view again, where it stood");
check(withView([], "   ", GOOD).why !== "" && nameOf("x".repeat(60)).length === NAME_MAX && nextName([]) === "View 1" && nextName(list) === "View 13" && nextName([{ ...GOOD, name: "View 2" }]) === "View 3", "a view needs a name; a long one is cut; the next unused \"View n\" is offered");
const text = writeViews(list.slice(0, 3));
const back = readViews(text, SITE);
check(back.length === 3 && back[1].name === "View 2" && back[1].az === 1 && back[1].x === GOOD.x && typeof JSON.parse(text)[0].plan === "boolean", "the list goes to the store and comes back as it was");
const mixed = JSON.stringify([{ name: "ok", ...GOOD }, { name: "off site", ...GOOD, x: 0 }, { ...GOOD }, { name: "", ...GOOD }, { name: 7, ...GOOD }, "x", null, { name: "ok", ...GOOD, az: 5 }, { name: "ok 2", ...GOOD }]);
check(readViews(mixed, SITE).map(v => v.name).join() === "ok,ok 2" && readViews("{}", SITE).length === 0 && readViews(null, SITE).length === 0 && readViews("nonsense", SITE).length === 0, "a broken entry is left out and the rest are kept: off the site, unnamed, a name twice; a store that is not a list is none");
check(readViews(JSON.stringify(Array.from({ length: 30 }, (_, i) => ({ name: `v${i}`, ...GOOD }))), SITE).length === MOST, "however many the store holds, a dozen are read");

// ---- the standard views, and the turn
const by = Object.fromEntries(STANDARD.map(v => [v.id, v]));
check(STANDARD.length === 6 && by.top.el === 90 && by.top.az === 0 && by.n.az === 0 && by.e.az === 90 && by.s.az === 180 && by.w.az === 270 && [by.n, by.e, by.s, by.w].every(v => v.el === by.n.el && v.el > 10 && v.el < 45) && by.iso.az === 45 && Math.abs(by.iso.el - Math.atan(Math.SQRT1_2) * 180 / Math.PI) < 0.001, "top is straight down with north up; the four winds are one tilt; the isometric looks north-east down a cube's diagonal");
const steps = Array.from({ length: 1001 }, (_, i) => turned(i / 1000));
check(turned(0) === 0 && Math.abs(turned(1) - 1) < 1e-12 && Math.abs(turned(0.5) - 0.5) < 1e-12 && steps.every((v, i) => i === 0 || v >= steps[i - 1]) && turned(-1) === 0 && turned(2) === turned(1), "the turn goes once round and never back; before it begins and after it ends it stands still");
const speed = steps.slice(1).map((v, i) => (v - steps[i]) * 1000);
check(speed[0] < 0.05 && speed[999] < 0.05 && Math.max(...speed) < 1.1 && Math.abs(speed[500] - 1 / 0.92) < 1e-6, "it starts and stops softly and is steady between, never faster than a tenth over once round in the time", `${speed[0].toFixed(3)} … ${speed[500].toFixed(3)} … ${speed[999].toFixed(3)}`);

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
