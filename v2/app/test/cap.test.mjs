// What the cap design's card says and what is kept of it, in node:
// node test/cap.test.mjs
//
// The reader of the file, its refusals, the surface and the volume are native
// tests (sbmm-compute/tests/capdesign.rs) and the browser block "the Northwest
// Pit cap" covers the page. This is the wording: a number as its file asks for
// it, a volume beside the file's own, and a record on the device that is
// broken. Prints PASS/FAIL lines; any FAIL exits 1.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { said, against, kept } from "../src/cap.ts";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
let bad = 0;
const same = (what, got, want) => {
  const ok = JSON.stringify(got) === JSON.stringify(want);
  if (!ok) bad++;
  console.log(`${ok ? "PASS" : "FAIL"} ${what}${ok ? "" : ` · got ${JSON.stringify(got)}, wanted ${JSON.stringify(want)}`}`);
};
const e = (value, unit = "", dp = null) => ({ key: "k", label: "L", value, unit, dp });

same("a number to the decimals its file asks for", said(e(1426.8, "ft", 1)), "1,426.8 ft");
same("a whole number has none", said(e(315389, "CY")), "315,389 CY");
same("a number that says nothing of decimals is given two", said(e(7.0984, "ac")), "7.10 ac");
same("words are said as they are", said(e("4.27 ac to the Herman Impoundment", "ac")), "4.27 ac to the Herman Impoundment");
same("nothing is a number too", said(e(0, "ac", 2)), "0.00 ac");

same("a volume under the file's", against(314871.2, 315389), "314,871 CY · 518 under the file's (0.2 %)");
same("a small difference is not rounded away", against(315382.1, 315389), "315,382 CY · 7 under the file's (0.002 %)");
same("a volume over the file's", against(105, 100), "105 CY · 5 over the file's (5.0 %)");
same("the same to the cubic yard", against(315389.3, 315389), "315,389 CY · the file's");
same("a file with no volume of its own", against(12.4, null), "12 CY");

same("nothing kept", kept(null), {});
same("a broken record is none", kept("{not json"), {});
same("a record of another shape is none", kept("[1,2]"), {});
same("a design by its revision", kept('{"rev":"r7"}'), { rev: "r7" });
same("a file and the design it stood in for", kept('{"rev":"r8","file":{"name":"a.json","text":"{}","x":1}}'), { rev: "r8", file: { name: "a.json", text: "{}" } });
same("half a file is none", kept('{"file":{"name":"a.json"}}'), {});

// every number of both designs is said, and none of them as "undefined" or "NaN"
for (const f of ["cap_design.json", "cap_design_r7.json"]) {
  const d = JSON.parse(fs.readFileSync(path.join(ROOT, "data", f), "utf8"));
  const all = d.numbers.map(m => ({ key: m.key, label: m.label, value: m.value, unit: m.unit ?? "", dp: m.dp ?? null }));
  const odd = all.filter(m => typeof said(m) !== "string" || /undefined|NaN/.test(said(m)));
  same(`${f}: ${all.length} numbers said in words that can be read`, [all.length > 0, odd.map(m => m.key)], [true, []]);
}

process.exit(bad ? 1 : 0);
