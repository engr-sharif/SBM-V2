// What a few typed letters mean (src/rank.ts): node test/rank.test.mjs
import { best, score } from "../src/rank.ts";
let fails = 0;
const check = (ok, what, note = "") => { console.log(ok ? "PASS" : "FAIL", what, ok ? "" : note); if (!ok) fails++; };
const CMDS = [
  { name: "Distance", short: ["DI", "DIST"] }, { name: "Offset", short: ["O"], words: "copy parallel" }, { name: "Move", short: ["M"] },
  { name: "Mirror", short: ["MI"] }, { name: "Dimension", short: ["DIM", "DAL"] }, { name: "Overtopping — Herman Impoundment", short: ["OVERTOP"], words: "water spill freeboard" },
  { name: "Design storm", short: ["RAIN"], words: "runoff rainfall hydrology" }, { name: "Look north", words: "view" }, { name: "Looking south", words: "view" },
  { name: "Decision units", words: "layer framework" }, { name: "Zoom to the whole site", short: ["ZE", "Z"], words: "extents home" },
];
const PLACES = [{ name: "SB-9" }, { name: "SB-10" }, { name: "MW-05" }, { name: "MW-50" }, { name: "Lot 25" }, { name: "Offset well" }];
const all = [...CMDS, ...PLACES], first = q => best(q, all, 9)[0]?.name;
check(first("o") === "Offset" && first("m") === "Move" && first("mi") === "Mirror" && first("di") === "Distance" && first("DIM") === "Dimension" && first("ze") === "Zoom to the whole site", "an AutoCAD short name is its command, whatever else begins with it", ["o", "m", "mi", "di", "DIM", "ze"].map(first).join());
check(first("sb9") === "SB-9" && first("sb 9") === "SB-9" && first("SB-10") === "SB-10" && first("mw5") === "MW-05" && first("mw-50") === "MW-50", "a hole is found however its name is typed", ["sb9", "sb 9", "SB-10", "mw5", "mw-50"].map(first).join());
const two = [{ name: "SB-09" }, { name: "SB-9" }];
check(best("sb9", two, 2)[0].name === "SB-9" && best("sb 09", two, 2)[0].name === "SB-09" && best("sb9", two, 2).length === 2, "two holes a nought apart: the one as typed first, and both offered");
check(first("over") === "Overtopping — Herman Impoundment" && first("herman") === "Overtopping — Herman Impoundment" && first("freeboard") === "Overtopping — Herman Impoundment", "a command answers to the words of its line");
check(first("storm") === "Design storm" && first("runoff") === "Design storm" && first("rainfall") === "Design storm", "and to what an engineer calls the same thing");
check(first("dec un") === "Decision units" && first("units") === "Decision units" && first("25") === "Lot 25", "each word may begin any word");
check(best("zzz", all, 9).length === 0 && best("xq", all, 9).length === 0, "what means nothing finds nothing");
check(score("", CMDS[0]) > 0 && best("", all, 4).length === 4, "with nothing typed everything is offered in its own order");
check(first("ofset") === "Offset", "a letter left out is forgiven", String(first("ofset")));
check(best("off", [{ name: "Offset well" }, { name: "Offset", short: ["O"], lift: 5 }], 2)[0].name === "Offset", "a command is lifted over a place that begins alike");
console.log(fails ? `${fails} FAILED` : "all passed");
process.exit(fails ? 1 : 0);
