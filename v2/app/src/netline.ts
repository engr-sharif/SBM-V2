// The one line at the foot of the page about the network: what the view is
// waiting for, what did not load, or that a newer version of the app is out —
// with the button that does something about it. Nothing is said while all is well.

import { footLine, onNewer, outdated } from "./load.ts";
import type { Stream } from "./stream.ts";

export function attachNetLine(stream: Stream): { said(): string } {
  const line = document.createElement("span");
  line.id = "net";
  line.setAttribute("role", "status");
  line.hidden = true;
  document.getElementById("status")!.append(line);
  let was = "";
  const paint = () => {
    const l = footLine(stream.trouble(), outdated());
    if (l.text === was) return;
    was = l.text;
    line.hidden = !l.text;
    line.replaceChildren(l.text);
    if (!l.act) return;
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = l.act === "reload" ? "Reload" : "Try again";
    b.onclick = l.act === "reload" ? () => location.reload() : () => stream.again();
    line.append(" · ", b);
  };
  stream.onTrouble = paint;
  onNewer(paint);
  // a connection that comes back is used at once
  addEventListener("online", () => { stream.again(); paint(); });
  addEventListener("offline", paint);
  paint();
  return { said: () => was };
}
