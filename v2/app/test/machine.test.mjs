// What a run of frame times amounts to (src/machine.ts), in node: node test/machine.test.mjs
import { paceOf } from "../src/machine.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };
check(paceOf(Array(10).fill(16)) === null, "a few frames are no measure");
const even = paceOf(Array(600).fill(16.7));
check(even.fps === 60 && even.hitches === 0 && even.p95 === 16.7, "sixty a second, evenly", JSON.stringify(even));
const some = paceOf([...Array(595).fill(16.7), 80, 90, 120, 34, 20]);
check(some.fps === 60 && some.hitches === 4 && some.worst === 120, "a frame of more than twice the usual that is long enough to be seen is a hitch", JSON.stringify(some));
const fast = paceOf([...Array(500).fill(6.9), ...Array(20).fill(20)]);
check(fast.fps === 145 && fast.hitches === 0, "on a fast screen a frame of 20 ms is not one", JSON.stringify(fast));
const slow = paceOf(Array(100).fill(50));
check(slow.fps === 20 && slow.hitches === 0, "slow throughout is slow, and no hitch", JSON.stringify(slow));
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
