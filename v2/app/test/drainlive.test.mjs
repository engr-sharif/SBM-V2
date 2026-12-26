// The drainage map for the drains as they are taken to be, in node: node test/drainlive.test.mjs
import { keyOf, wordsOf, lineOf } from "../src/drainlive.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };
const all = { storm: true, broken: [] }, off = { storm: false, broken: ["a"] }, two = { storm: true, broken: ["b", "a", "a"] }, one = { storm: true, broken: ["a"] };

check(keyOf(all) === "" && keyOf(off) === "off" && keyOf(two) === "a,b" && keyOf({ storm: true, broken: ["a", "b"] }) === keyOf(two), "two states are the same state whatever order their broken conduits were marked in; with the drains out it does not matter which are broken", `${keyOf(two)}`);
check(wordsOf(all) === "every storm drain working" && wordsOf(off) === "the storm drains left out" && wordsOf(two) === "2 conduits taken as broken" && wordsOf(one) === "1 conduit taken as broken", "a state in words");
const same = lineOf(all, all, false), stale = lineOf(all, two, false), mine = lineOf(two, two, false), back = lineOf(two, all, false), busy = lineOf(all, off, true);
check(same.text === "" && same.ask === null, "the pack's own map of every drain working says nothing of itself");
check(stale.text === "This map is of every storm drain working." && stale.ask === "Work it out for 2 conduits taken as broken", "a map that is not of the drains as they now are says what it is of, and offers the other", JSON.stringify(stale));
check(mine.text === "Worked out here for 2 conduits taken as broken." && mine.ask === null, "one worked out here says for what");
check(back.text === "This map is of 2 conduits taken as broken." && back.ask === "Put the pack's own back", "with every drain working again the pack's own is offered back", JSON.stringify(back));
check(busy.text === "Working the map out for the storm drains left out…" && busy.ask === null, "while it is worked out it says so, and offers nothing");

console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
