// The Piper and the Stiff, in node: node test/piper.test.mjs
//
// Waters whose place is known without a drawing (pure ones at the corners, an
// even one in the middle), and every round the pack carries. Prints PASS/FAIL
// lines; any FAIL exits 1.

import { readFileSync } from "node:fs";
import { BALANCE_PCT, balances, FAMILIES, familyOf, ionsCsv, kind, otherShare, piper, places, shares, stiff, stiffTop } from "../src/piper.ts";
import { parseXml } from "./svgcheck.mjs";

let bad = 0;
const check = (what, ok, note = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what}${note ? `  ${note}` : ""}`); if (!ok) bad++; };
const read = f => JSON.parse(readFileSync(new URL(`../../../data/v2/${f}`, import.meta.url), "utf8"));
const gw = read("gwater.json"), chem = read("gwchem.json");
const water = o => ({ site: "T", day: 0, how: "grab", src: 0, ca: 0, mg: 0, na: 0, k: 0, other: 0, hco3: 0, so4: 0, cl: 0, balance: 0, ...o });
const near = (a, b, e = 1e-6) => Math.abs(a[0] - b[0]) < e && Math.abs(a[1] - b[1]) < e;
const S3 = Math.sqrt(3), G = 24;

// ---- where a water falls
{
  const p = places(water({ ca: 5, hco3: 5 }));
  check("calcium bicarbonate: the left corner of each triangle, and of the diamond", near(p.cat, [0, 0]) && near(p.ani, [100 + G, 0]) && near(p.dia, [62, 62 * S3]), JSON.stringify(p));
  check("sodium chloride: the right corners, and the diamond's right", near(places(water({ na: 5, cl: 5 })).cat, [100, 0]) && near(places(water({ na: 5, cl: 5 })).dia, [162, 62 * S3]));
  check("calcium sulfate chloride: the diamond's top; sodium bicarbonate: its foot", near(places(water({ ca: 5, cl: 5 })).dia, [112, 112 * S3]) && near(places(water({ na: 5, hco3: 5 })).dia, [112, 12 * S3]));
  check("magnesium and sulfate at the triangles' tops", near(places(water({ mg: 1, so4: 1 })).cat, [50, 50 * S3]) && near(places(water({ mg: 1, so4: 1 })).ani, [150 + G, 50 * S3]));
  const m = shares(water({ ca: 1, mg: 1, na: 1, k: 1, hco3: 2, so4: 1, cl: 1 }));
  check("shares are of a hundred, sodium and potassium together", m.ca === 25 && m.nak === 50 && m.hco3 === 50 && m.so4 === 25);
  check("the figure is of shares: ten times the water is the same place", near(places(water({ ca: 2, mg: 1, na: 3, hco3: 1, so4: 4, cl: 1 })).dia, places(water({ ca: 20, mg: 10, na: 30, hco3: 10, so4: 40, cl: 10 })).dia));
  check("a water is named by the ion over half of each side, or as mixed", kind(water({ na: 6, ca: 4, cl: 6, so4: 4 })) === "sodium chloride" && kind(water({ na: 4, ca: 3, mg: 3, cl: 4, so4: 3, hco3: 3 })) === "mixed-cation mixed-anion");
}
// every round there is
{
  const inside = i => {
    const p = places(i), [x, y] = p.dia, cx = 100 + G / 2, my = (G * S3) / 2 + 50 * S3;
    return Math.abs(x - cx) / 50 + Math.abs(y - my) / (50 * S3) <= 1 + 1e-9 && p.cat[1] >= -1e-9 && p.cat[1] <= p.cat[0] * S3 + 1e-6 && p.cat[1] <= (100 - p.cat[0]) * S3 + 1e-6;
  };
  check("every round falls inside the figure", chem.ions.every(inside), `${chem.ions.length} rounds`);
  const good = chem.ions.filter(balances);
  check("those drawn balance within a tenth, and there are 412 of 671", good.every(i => Math.abs(i.balance) <= BALANCE_PCT) && good.length === 412 && chem.ions.length === 671, `${good.length} of ${chem.ions.length}`);
  // the balance is of the ions as they are given
  const off = chem.ions.filter(i => { const c = i.ca + i.mg + i.na + i.k + i.other, a = i.hco3 + i.so4 + i.cl; return Math.abs((100 * (c - a)) / (c + a) - i.balance) > 0.11; });
  check("each round's balance is its own ions'", off.length === 0, off.slice(0, 3).map(i => `${i.site} ${i.balance}`).join());
  const by = new Map(gw.wells.map(w => [w.id, w]));
  const { svg } = piper(good.map((ions, k) => ({ ions, ink: familyOf(ions.site, by).ink, key: String(k), on: k === 3 })), 560);
  parseXml(svg);
  check("the drawing is well-formed, three marks a water, the chosen one last", (svg.match(/class="mk/g) ?? []).length === good.length && (svg.match(/<circle/g) ?? []).length === good.length * 3 && svg.lastIndexOf("mk on") === svg.lastIndexOf('class="mk') + 7 && !/NaN/.test(svg));
  check("a water whose cations are over a quarter iron, aluminium and acid is hollow", (svg.match(/ ho"/g) ?? []).length === good.filter(i => otherShare(i) > 0.25).length, `${good.filter(i => otherShare(i) > 0.25).length} of them`);
  check("the acid drainage pond is one, and Clear Lake is not", good.some(i => i.site === "Acid drainage pond" && otherShare(i) > 0.25) && good.filter(i => i.site === "Clear Lake").every(i => otherShare(i) < 0.1));
  check("every water has a colour of its family, the open waters their own", good.every(i => FAMILIES.includes(familyOf(i.site, by))) && ["Clear Lake", "HIPR-5", "TP"].every(k => familyOf(k, by).key === "surface") && familyOf("MW-13", by).key !== "surface");
  for (const i of chem.ions) parseXml(stiff(i, 150, 78, "#fff"));
  check("a Stiff's half-width is a round number no ion passes", chem.ions.every(i => stiffTop(i) >= Math.max(i.na + i.k, i.ca, i.mg, i.cl, i.hco3, i.so4) - 1e-9 && stiffTop(i) <= 3 * Math.max(i.na + i.k, i.ca, i.mg, i.cl, i.hco3, i.so4, i.other)));
  const csv = ionsCsv(chem.ions, chem.sources).trim().split("\n");
  check("the ions leave as a row a round, those not drawn among them and marked", csv.length === 672 && csv.filter(l => /,no,/.test(l)).length === 671 - 412);
}
{
  const s = stiff(water({ na: 10, ca: 5, mg: 2.5, cl: 10, hco3: 5, so4: 0 }), 176, 80, "#fff");
  const p = /class="sh"[^>]*d="M([^Z]*)Z/.exec(s)[1].split("L").map(q => q.split(" ").map(Number));
  check("a Stiff: cations to the left, anions to the right, each as far as it is much", p.length === 6 && p[0][0] === 38 && p[1][0] === 63 && p[3][0] === 88 && p[5][0] === 138, JSON.stringify(p));
}
console.log(bad ? `${bad} FAILED` : "all passed");
process.exit(bad ? 1 : 0);
