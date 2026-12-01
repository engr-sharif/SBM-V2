// The SVG helpers the module tests share: a small XML reader that throws on
// anything that is not well-formed, a flattener, and the element-by-element
// attribute comparison.

// ---- a small XML reader: throws on anything that is not well-formed --------
const ENT = /&(?:amp|lt|gt|quot|apos|#\d+|#x[0-9a-fA-F]+);/y;
export function unent(s) {
  return s.replace(/&(amp|lt|gt|quot|apos|#\d+|#x[0-9a-fA-F]+);/g, (_, e) =>
    ({ amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" })[e]
    ?? String.fromCodePoint(e[1] === "x" ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10)));
}
function checkText(s, at) {
  for (let i = s.indexOf("&"); i >= 0; i = s.indexOf("&", i + 1)) {
    ENT.lastIndex = i;
    if (!ENT.test(s)) throw new Error(`bad entity at ${at + i}`);
  }
  if (s.includes("<")) throw new Error(`stray < at ${at}`);
}
/** -> the root element: { tag, attrs, kids: [element | string] } */
export function parseXml(src) {
  let i = 0;
  const stack = [{ tag: "#doc", attrs: {}, kids: [] }];
  const NAME = /[A-Za-z_:][\w:.-]*/y;
  while (i < src.length) {
    const lt = src.indexOf("<", i);
    const chunk = lt < 0 ? src.slice(i) : src.slice(i, lt);
    if (chunk) { checkText(chunk, i); if (stack.length === 1 && chunk.trim()) throw new Error("text outside the root"); stack.at(-1).kids.push(unent(chunk)); }
    if (lt < 0) break;
    i = lt;
    if (src.startsWith("</", i)) {
      NAME.lastIndex = i + 2;
      const m = NAME.exec(src);
      if (!m || src[NAME.lastIndex] !== ">") throw new Error(`bad close tag at ${i}`);
      const top = stack.pop();
      if (!top || top.tag !== m[0]) throw new Error(`</${m[0]}> closes <${top && top.tag}> at ${i}`);
      i = NAME.lastIndex + 1;
      continue;
    }
    NAME.lastIndex = i + 1;
    const m = NAME.exec(src);
    if (!m) throw new Error(`bad tag at ${i}`);
    const el = { tag: m[0], attrs: {}, kids: [] };
    let j = NAME.lastIndex;
    for (;;) {
      const ws = /\s*/y; ws.lastIndex = j; ws.exec(src); const had = ws.lastIndex > j; j = ws.lastIndex;
      if (src.startsWith("/>", j)) { j += 2; stack.at(-1).kids.push(el); break; }
      if (src[j] === ">") { j += 1; stack.at(-1).kids.push(el); stack.push(el); break; }
      if (!had) throw new Error(`attribute without a space at ${j}`);
      NAME.lastIndex = j;
      const a = NAME.exec(src);
      if (!a || src[NAME.lastIndex] !== "=" || src[NAME.lastIndex + 1] !== '"') throw new Error(`bad attribute at ${j}`);
      const end = src.indexOf('"', NAME.lastIndex + 2);
      if (end < 0) throw new Error(`unterminated attribute at ${j}`);
      const v = src.slice(NAME.lastIndex + 2, end);
      checkText(v, NAME.lastIndex + 2);
      if (a[0] in el.attrs) throw new Error(`duplicate attribute ${a[0]} at ${j}`);
      el.attrs[a[0]] = unent(v);
      j = end + 1;
    }
    i = j;
  }
  if (stack.length !== 1) throw new Error(`<${stack.at(-1).tag}> never closed`);
  const roots = stack[0].kids.filter(k => typeof k !== "string");
  if (roots.length !== 1) throw new Error(`${roots.length} root elements`);
  return roots[0];
}
/** every element in document order, with its own text and its parent's tag */
export function flat(root) {
  const out = [];
  const walk = (el, parent) => {
    out.push({ tag: el.tag, attrs: el.attrs, text: el.kids.filter(k => typeof k === "string").join(""), parent, el });
    for (const k of el.kids) if (typeof k !== "string") walk(k, el.tag);
  };
  walk(root, null);
  return out;
}
export const allText = el => el.kids.map(k => typeof k === "string" ? k : allText(k)).join("");


// numeric attributes to 0.01, every other attribute exactly; "" when the same
export const isNum = v => v !== "" && /^-?\d*\.?\d+$/.test(v);
export function sameAttrs(a, b) {
  const ka = Object.keys(a).sort(), kb = Object.keys(b).sort();
  if (ka.join() !== kb.join()) return `attributes ${ka.join(",")} / ${kb.join(",")}`;
  for (const k of ka) {
    if (isNum(a[k]) && isNum(b[k])) { if (Math.abs(+a[k] - +b[k]) > 0.01) return `${k} ${a[k]} / ${b[k]}`; }
    else if (a[k] !== b[k]) return `${k} "${a[k]}" / "${b[k]}"`;
  }
  return "";
}
