// A link to what is on the view: where it looks from, the layers on it, what the
// ground wears, the year of its photograph, and the thing whose card is open.
//
//   ?view=x,y,az,el,range & on=<layers> & ground=slope,1 & past=1958|Now & open=<layer>|<name>
//
// Pure but for the clipboard (test/link.test.mjs). It says nothing of what the
// sender has made: that is theirs, and goes as a session file. What a link asks
// for that this build does not have is passed over.

/** `past`: the photograph on the ground where it is an earlier one, by its year; two of them, compared, left and right. */
export type Seen = { past?: string; view: { x: number; y: number; az: number; el: number; range: number; stand?: true }; on: string[]; wear: string; contours: boolean; open: { layer: string; name: string } | null };
export type Asked = { past: string[] | null; on: Set<string> | null; ground: { wear: string; contours: boolean } | null; open: { layer: string; name: string } | null };

/** Layers are named by their ids: letters, figures, `_`, `-` and one or two `/`. */
const ID = /^[a-z0-9_-]+(?:\/[a-z0-9_-]+){1,2}$/i;
const PAST = /^(?:\d{4}|Now)(?:\|(?:\d{4}|Now))?$/;
const r = (v: number, dp: number) => String(+v.toFixed(dp));

/** The address of what is seen, on the page at `base` (its own query and fragment left behind). */
export function linkTo(base: string, s: Seen): string {
  const q: [string, string][] = [["view", [r(s.view.x, 1), r(s.view.y, 1), r(s.view.az, 1), r(s.view.el, 1), s.view.stand ? "stand" : r(s.view.range, 0)].join(",")], ["on", s.on.filter(id => ID.test(id)).join(",")]];
  if (s.wear !== "photo" || s.contours) q.push(["ground", `${s.wear}${s.contours ? ",1" : ""}`]);
  if (s.past && PAST.test(s.past)) q.push(["past", s.past]);
  if (s.open) q.push(["open", `${s.open.layer}|${s.open.name}`]);
  // commas and slashes stay as they are: a link is read by people too
  return base.split(/[?#]/)[0] + "?" + q.map(([k, v]) => `${k}=${encodeURIComponent(v).replace(/%2C/g, ",").replace(/%2F/g, "/")}`).join("&");
}

/** What a page's own address asks for, beside the view (which `urlPose` reads). */
export function asked(query: string): Asked {
  const q = new URLSearchParams(query);
  const on = q.get("on"), g = /^(photo|relief|slope|aspect|elevation)(,1)?$/.exec(q.get("ground") ?? ""), o = q.get("open") ?? "", bar = o.indexOf("|");
  const layer = o.slice(0, Math.max(0, bar)), name = o.slice(bar + 1).trim().slice(0, 120);
  const past = q.get("past") ?? "";
  return {
    past: PAST.test(past) ? past.split("|") : null,
    on: on === null ? null : new Set(on.split(",").filter(id => ID.test(id))),
    // a link that says which layers are on and nothing of the ground means the photograph
    ground: g ? { wear: g[1]!, contours: !!g[2] } : on === null ? null : { wear: "photo", contours: false },
    open: bar > 0 && ID.test(layer) && name ? { layer, name } : null,
  };
}

/** Put a text on the clipboard; false where the browser will not. */
export async function copyText(text: string): Promise<boolean> {
  try { await navigator.clipboard.writeText(text); return true; } catch { /* no permission, or not a secure page */ }
  const t = document.createElement("textarea");
  t.value = text;
  t.style.cssText = "position:fixed;opacity:0";
  document.body.append(t);
  t.select();
  try { return document.execCommand("copy"); } catch { return false; } finally { t.remove(); }
}
