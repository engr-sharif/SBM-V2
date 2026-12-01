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
    ["one finger · two", "move · zoom and turn"],
  ]],
  ["Find", [
    ["/", "a layer or a place by name"],
    ["E, N · lat, long", "typed there: go to a coordinate"],
    ["L", "the layers"],
    ["G · C", "what the ground wears · contours"],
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

export function attachKeys(): { toggle(): void; panel: HTMLElement } {
  const brand = document.getElementById("brand")!;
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
  for (const [title, rows] of ROWS) {
    const h = document.createElement("h3");
    h.textContent = title;
    const dl = document.createElement("dl");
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
  document.body.append(el);
  const toggle = () => {
    el.hidden = !el.hidden;
    b.setAttribute("aria-expanded", String(!el.hidden));
  };
  b.onclick = toggle;
  addEventListener("keydown", e => {
    if (e.ctrlKey || e.metaKey || e.altKey || typingIn(e)) return;
    if (e.key === "?") { toggle(); e.preventDefault(); }
    else if (e.key === "Escape" && !el.hidden) toggle();
  });
  // a press anywhere else puts it away
  addEventListener("pointerdown", e => { if (!el.hidden && !el.contains(e.target as Node) && e.target !== b) toggle(); }, true);
  return { toggle, panel: el };
}
