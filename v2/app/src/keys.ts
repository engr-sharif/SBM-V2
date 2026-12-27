// The keys and the gestures, in one place to look them up: a small panel under
// the brand, opened by its "?" or by the "?" key. A reference, not a tour:
// nothing here opens by itself.

import { typingIn } from "./typing.ts";

const ROWS: [string, [string, string][]][] = [
  ["The view", [
    ["drag", "move the ground"],
    ["right-drag · Shift-drag", "turn and tilt"],
    ["wheel · double-click", "zoom about the pointer"],
    ["arrows", "a third of the view"],
    ["N", "north up"],
    ["3", "plan or 3D"],
    ["H", "the whole site"],
    ["1", "top: plan, north up"],
    ["2 · 4 · 5 · Shift+3", "looking north · east · west · south"],
    ["6", "isometric, from the south-west"],
    ["right-click", "the ground there: its card"],
    ["one finger · two", "move · zoom and turn"],
  ]],
  ["On foot", [
    ["V", "stand where the pointer is, and back"],
    ["W · A · S · D · arrows", "walk"],
    ["drag", "look round"],
    ["Shift", "run"],
    ["wheel", "the pace"],
    ["Space · E · Q", "rise · come down"],
    ["double-click", "go there"],
    ["Esc", "back to where the view was"],
  ]],
  ["A tour", [
    ["Space", "play or hold"],
    ["← · →", "the view before · the next"],
    ["Esc", "leave it"],
  ]],
  ["Find", [
    ["Ctrl+K", "find or do anything: a command, a layer, a boring, a coordinate"],
    ["/", "a layer or a place by name"],
    ["E, N · lat, long", "typed there: go to a coordinate"],
    ["L", "the panel, in or out"],
    ["Alt+↑ · Alt+↓", "there: a row over or under its neighbour"],
    ["G · C", "what the ground wears · contours"],
    ["Y", "earlier photographs of the site"],
  ]],
  ["Measure", [
    ["D · A · P", "distance · area · point"],
    ["R", "raindrop (S: storm drains in or out)"],
    ["F", "fence: a section through the borings"],
    ["B", "trace a pile's edge, a contour or a toe"],
    ["M · T", "dimension · text"],
    ["Enter · double-click", "finish"],
    ["Backspace", "take back the last point"],
    ["Shift", "hold the next point to a bearing: every 15°"],
    ["0–9 · @ · - · .", "type the next point: E,N · @dx,dy · @d<a · a distance"],
    ["Alt", "no snapping while held"],
    ["Esc", "put the tool down"],
    ["Ctrl+Z · Ctrl+Y", "undo · redo"],
  ]],
  ["Numbers", [["`", "frame times and what is streaming"]]],
];

/** What a hand does on the glass: shown in the keys' place while the pointer is a finger (the stylesheet's
 *  touch class decides which of the two is in sight; both are always there). */
const HAND: [string, [string, string][]][] = [
  ["The view", [
    ["one finger", "move the ground"],
    ["two fingers", "zoom and turn"],
    ["tap", "what is there: its card"],
    ["hold", "the ground at that point, or what the finger is on"],
  ]],
  ["On foot", [
    ["left thumb", "the stick: walk, and past its rim run"],
    ["another finger", "look round"],
    ["double tap", "go there"],
  ]],
  ["With a tool", [
    ["tap", "a point"],
    ["hold · slide · lift", "a point under the magnifier, placed where the finger lifts"],
    ["two fingers", "move the view (a point being placed is dropped)"],
    ["Done · Undo point · Cancel", "the bar at the foot, while a sketch is open"],
    ["pencil", "places where its tip is; a hand resting beside it is ignored"],
  ]],
];

export function attachKeys(): { toggle(): void; panel: HTMLElement } {
  const brand = document.getElementById("sys")!;
  const b = document.createElement("button");
  b.id = "keysBtn";
  b.textContent = "?";
  b.title = "Keys and gestures (?)";
  b.setAttribute("aria-label", "Keys and gestures");
  b.setAttribute("aria-expanded", "false");
  brand.append(b);
  const el = document.createElement("aside");
  el.id = "keys";
  el.className = "glass";
  el.hidden = true;
  el.setAttribute("aria-label", "Keys and gestures");
  // (a finger has no "press elsewhere" it can be sure of: the panel has its own cross, shown with the gestures)
  const head = document.createElement("header");
  const name = document.createElement("span");
  name.textContent = "Gestures";
  const cross = document.createElement("button");
  cross.className = "close";
  cross.textContent = "×";
  cross.setAttribute("aria-label", "Close");
  head.append(name, cross);
  el.append(head);
  for (const [title, rows, cls] of [...ROWS.map(r => [...r, "kb"] as const), ...HAND.map(r => [...r, "hand"] as const)]) {
    const h = document.createElement("h3");
    h.textContent = title;
    h.className = cls;
    const dl = document.createElement("dl");
    dl.className = cls;
    for (const [k, v] of rows) {
      const dt = document.createElement("dt");
      // each key its own cap; the dots between them are just dots
      for (const [i, part] of k.split(" · ").entries()) {
        if (i) dt.append(" · ");
        const kbd = document.createElement("kbd");
        kbd.textContent = part;
        dt.append(kbd);
      }
      const dd = document.createElement("dd");
      dd.textContent = v;
      dl.append(dt, dd);
    }
    el.append(h, dl);
  }
  // where the current app is served beside this one, it is a press away
  if (!__PORTABLE__ && /\/app\/(index\.html)?$/.test(location.pathname)) {
    const p = document.createElement("p");
    p.className = "other";
    const a = document.createElement("a");
    a.href = "../?v1";
    a.textContent = "The current app (V1)";
    p.append(a);
    el.append(p);
  }
  document.body.append(el);
  const toggle = () => {
    el.hidden = !el.hidden;
    b.setAttribute("aria-expanded", String(!el.hidden));
  };
  b.onclick = toggle;
  cross.onclick = toggle;
  addEventListener("keydown", e => {
    if (e.ctrlKey || e.metaKey || e.altKey || typingIn(e)) return;
    if (e.key === "?") { toggle(); e.preventDefault(); }
    else if (e.key === "Escape" && !el.hidden) toggle();
  });
  // a press anywhere else puts it away
  addEventListener("pointerdown", e => { if (!el.hidden && !el.contains(e.target as Node) && e.target !== b) toggle(); }, true);
  return { toggle, panel: el };
}
