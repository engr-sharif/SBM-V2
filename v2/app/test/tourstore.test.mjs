// What is kept of a tour, what is believed of it, and how it goes with a session file, in node: node test/tourstore.test.mjs
import { tourOf, readTours, writeTours, toursOf, stopOf, moved, added, saidAt, clock, builtIn, dwellOf, DWELL, MOST_TOURS, MOST_STOPS, SAYS_MAX } from "../src/tourstore.ts";
import { poseOf, readViews, record, same, urlPose, writeViews, STAND_FT } from "../src/viewstore.ts";
import { linkTo } from "../src/link.ts";
import { carry, takeCarried, withCarried } from "../src/carry.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };

const SITE = { box: [6366700, 2123600, 6376400, 2132500], far: 12000 };
const HOME = { x: 6371550, y: 2128050, az: 0, el: 90, range: 9000 };
const V = { x: 6371500, y: 2129300, az: 215.5, el: 32, range: 1800 };
const FOOT = { x: 6371915, y: 2127700, az: 84, el: -12.5, range: STAND_FT, stand: true };

// ---- a view of a place stood on
check(JSON.stringify(poseOf(FOOT, SITE)) === JSON.stringify(FOOT) && poseOf({ ...FOOT, range: 9 }, SITE)?.range === STAND_FT, "a place stood on is a view, looking up as well as down; its distance is the engine's own");
check(poseOf({ ...FOOT, stand: undefined }, SITE) === null && poseOf({ ...FOOT, el: 80 }, SITE) === null && poseOf({ ...FOOT, el: -89 }, SITE) === null && poseOf({ ...FOOT, x: 0 }, SITE) === null, "but not looking further than one can, nor off the site, nor when it does not say it is stood on");
const back = readViews(writeViews([{ name: "Shore", ...FOOT }, { name: "Over", ...V }]), SITE);
check(back.length === 2 && back[0].stand === true && back[0].el === -12.5 && back[1].stand === undefined && !("stand" in record(V)), "it is kept as one beside the others, and the others say nothing of it");
check(!same(FOOT, { ...FOOT, stand: undefined }) && same(FOOT, { ...FOOT }), "and is not the view from above of the same place");
const url = linkTo("https://x.test/app/", { view: FOOT, on: [], wear: "photo", contours: false, open: null });
const asked = urlPose(new URL(url).searchParams.get("view"), SITE);
check(/view=6371915,2127700,84,-12\.5,stand/.test(url) && asked?.stand === true && asked.el === -12.5 && urlPose("6371500,2129300,215.5,32,1800", SITE)?.range === 1800 && urlPose("1,2,3,stand", SITE) === null, "a link to it says so, and is read back", url.slice(url.indexOf("?")));

// ---- a tour
const T = { name: "A walk", stops: [{ ...stopOf({ name: "One", ...V }), says: "The first" }, { ...stopOf({ name: "Two", ...FOOT }), dwell: 0 }] };
const again = readTours(writeTours([T]), SITE);
check(again.length === 1 && again[0].name === "A walk" && again[0].stops.length === 2 && again[0].stops[0].says === "The first" && again[0].stops[0].dwell === DWELL && again[0].stops[1].dwell === 0 && again[0].stops[1].stand === true && writeTours(again) === writeTours([T]), "a tour is read back as it was kept");
const bad = [null, 7, "x", {}, { name: "n" }, { name: "", stops: [V] }, { name: "n", stops: [] }, { name: "n", stops: [{ x: 1 }] }, { name: "n", stops: "V" }];
check(bad.every(v => tourOf(v, SITE) === null) && readTours("{no", SITE).length === 0 && readTours(null, SITE).length === 0 && toursOf({}, SITE).length === 0, "anything else is no tour");
const messy = tourOf({ name: "  Messy   name ", stops: [V, { x: 5 }, { ...V, dwell: -4, says: `a\n b ${"x".repeat(400)}`, name: 9 }, { ...V, dwell: 1e9 }, { ...V, dwell: "5" }] }, SITE);
check(messy.name === "Messy name" && messy.stops.length === 4 && messy.stops[1].dwell === 0 && messy.stops[1].says.length === SAYS_MAX && messy.stops[1].says.startsWith("a b") && messy.stops[1].name === "" && messy.stops[2].dwell === 60 && messy.stops[3].dwell === DWELL && dwellOf(2.34) === 2.3, "of a tour with something wrong in it the views that are views are kept, and what is out of reason is brought in");
check(tourOf({ name: "n", stops: Array(99).fill(V) }, SITE).stops.length === MOST_STOPS && toursOf(Array.from({ length: 40 }, (_, i) => ({ name: `t${i % 30}`, stops: [V] })), SITE).length === MOST_TOURS, "no more than there is room for, one of each name");
check(moved([1, 2, 3], 0, 1).join() === "2,1,3" && moved([1, 2, 3], 2, -2).join() === "3,1,2" && moved([1, 2, 3], 2, 5).join() === "1,2,3" && moved([1, 2, 3], 7, -1).join() === "1,2,3", "a stop moves earlier and later and not off the end");

// ---- the ones that come with the app
const built = builtIn(HOME);
const through = built.map(t => tourOf(JSON.parse(writeTours([t]))[0], SITE));
check(built.length === 3 && through.every((t, i) => t && t.stops.length === built[i].stops.length) && new Set(built.map(t => t.name)).size === 3 && built[0].stops.length >= 6, "the built-in tours are tours of this site, every stop", built.map(t => `${t.name}: ${t.stops.length}`).join(", "));
const words = built.flatMap(t => t.stops.map(s => s.says)).join("\n");
check(!/click|drag|use the|you can|hover/i.test(words) && built[2].stops.filter(s => s.stand).length >= 4, "they say what is there and nothing of how to look at it; one of them is on foot");

// ---- what is said, and when
const times = [0, 4, 9, 14, 20, 24];
const at = t => saidAt(times, t);
check(at(0).i === 0 && at(0).k === 1 && at(2).k === 1 && at(6.5).i === -1 && at(6.5).k === 0 && at(11).i === 1 && at(11).k === 1 && at(24).i === 2 && at(24).k === 1, "each view's words are up while it is dwelt on, the first from the start and the last to the end");
let most = 0; for (let t = 0; t < 24; t += 1 / 60) most = Math.max(most, Math.abs(at(t + 1 / 60).k - at(t).k));
check(most < 0.06 && at(8.5).i === 1 && at(8.5).k > 0 && at(8.5).k < 1, "and come and go by degrees", most.toFixed(3));
check(saidAt([0, 0, 5, 5], 5).i === 1 && saidAt([], 3).i === -1, "a view passed through is said as it is passed");
check(clock(0) === "0:00" && clock(59.6) === "1:00" && clock(92) === "1:32", "a time reads as a clock's");

// ---- with a session file
const here = [{ name: "a", v: 1 }], text = v => JSON.stringify(v);
const r = added(here, [{ name: "a", v: 1 }, { name: "a", v: 2 }, { name: "b", v: 3 }], 3, text);
check(r.took === 2 && r.list.map(v => v.name).join() === "a,a 2,b" && r.left === 0 && added(here, [{ name: "c", v: 1 }], 1, text).left === 1, "what a file has is added beside what is here: the same is the same, another of the name gets a name of its own");
let kept = [T], took = null;
carry("tours", { out: () => (kept.length ? JSON.parse(writeTours(kept)) : undefined), take: v => { took = v; return "1 tour"; } });
const plain = '{"app":"sbmm","features":[{"id":1}]}';
const file = withCarried(plain), read = JSON.parse(file);
check(read.app === "sbmm" && read.features.length === 1 && read.tours[0].name === "A walk", "a session file has them beside its features", `${file.length} bytes`);
check(takeCarried(file) === "1 tour" && took[0].stops.length === 2 && takeCarried(plain) === "" && takeCarried("not json \"tours\"") === "" && takeCarried("[1]") === "", "and gives them back; one without them is as it always was");
kept = [];
check(withCarried(plain) === plain && JSON.parse(withCarried("{}")) && JSON.stringify(JSON.parse(withCarried("{}"))) === "{}", "with none kept the file is the engine's own, to the byte");
kept = [T];
check(JSON.parse(withCarried("{}")).tours.length === 1, "and an empty one can have them too");

console.log(fails ? `\n${fails} FAILED` : "\nALL PASSED");
process.exit(fails ? 1 : 0);
