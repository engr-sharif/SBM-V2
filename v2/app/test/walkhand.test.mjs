// The stick under a thumb, in node: node test/walkhand.test.mjs
import { stickOf } from "../src/walkhand.ts";

let fails = 0;
const check = (ok, name, got = "") => { if (!ok) fails++; console.log(`${ok ? "PASS" : "FAIL"} ${name}${got !== "" ? `  ${got}` : ""}`); };
const R = 58, near = (a, b) => Math.abs(a - b) < 1e-9;

const rest = [stickOf(0, 0, R), stickOf(6, -4, R)];
check(rest.every(s => s.x === 0 && s.y === 0 && !s.run), "a thumb resting on the middle asks for nothing");
const up = stickOf(0, -R * 0.8, R), right = stickOf(R * 0.8, 0, R), down = stickOf(0, R * 0.8, R);
check(near(up.y, 1) && near(up.x, 0) && near(right.x, 1) && near(right.y, 0) && near(down.y, -1), "up the glass is forward, and most of the way out is all of it");
const slant = stickOf(R, -R, R);
check(near(Math.hypot(slant.x, slant.y), 1) && slant.x > 0 && slant.y > 0, "a slant is no faster than straight on");
const half = stickOf(0, -R * 0.4, R);
check(half.y > 0.1 && half.y < 0.55, "half way out is a stroll", half.y.toFixed(2));
check(!stickOf(0, -R, R).run && stickOf(0, -R * 1.3, R).run && !stickOf(0, 0, 0).run, "past the rim one runs");
const steps = Array.from({ length: 60 }, (_, i) => stickOf(0, -i, R).y);
check(steps.every((v, i) => !i || (v >= steps[i - 1] && v - steps[i - 1] < 0.09)), "and there is no jump on the way out");

console.log(fails ? `\n${fails} FAILED` : "\nALL PASSED");
process.exit(fails ? 1 : 0);
