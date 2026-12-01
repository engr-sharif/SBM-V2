// Where you are on the site: the device is asked, and its answer is a dot on
// the ground inside the circle it could be anywhere in. Nothing is ever made
// up: no device, a refusal, or no answer is said in words, and the dot is
// there only while there is a fix.
//
// The position comes as a longitude and latitude and goes to the site's feet
// through the site's own affine, which is good to about a foot on the site.

import type { Engine } from "./pkg/sbmm_web.js";

const MILE = 5280;
/** Beyond this from the surveyed ground the view stays where it is: there is nothing of the site to show there. */
const FAR_FT = 3 * MILE;
/** The first fix brings the view this close, unless it is closer already (feet, eye to ground). */
const NEAR_FT = 900;
const n0 = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });
const n1 = new Intl.NumberFormat("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });

export type Locate = { on(): boolean; toggle(): void; last(): number[] };

export function attachLocate(engine: Engine, kick: () => void, say: (text: string, ms?: number) => void): Locate {
  const nav = document.getElementById("nav")!;
  const b = document.createElement("button");
  b.id = "locate";
  b.title = "Where I am: this device's position, on the ground";
  b.setAttribute("aria-label", "Where I am");
  b.setAttribute("aria-pressed", "false");
  b.innerHTML = `<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"><circle cx="12" cy="12" r="6.2" fill="none" stroke="currentColor" stroke-width="1.7"/><circle cx="12" cy="12" r="2" fill="currentColor"/><path d="M12 2.5v3.2M12 18.3v3.2M2.5 12h3.2M18.3 12h3.2" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>`;
  nav.append(b);
  const geo = navigator.geolocation as Geolocation | undefined;

  let watch: number | null = null;
  let fixes = 0;
  let last: number[] = [];
  const stop = () => {
    if (watch !== null) geo?.clearWatch(watch);
    watch = null;
    fixes = 0;
    last = [];
    engine.set_position(NaN, NaN, NaN);
    b.setAttribute("aria-pressed", "false");
    b.removeAttribute("aria-busy");
    kick();
  };
  const fix = (p: GeolocationPosition) => {
    if (watch === null) return;
    const r = Array.from(engine.set_position(p.coords.longitude, p.coords.latitude, p.coords.accuracy));
    if (!r.length) { stop(); say("This site's data does not say where on the earth it is.", 4000); return; }
    last = r;
    b.removeAttribute("aria-busy");
    const [x, y, off, away] = r as [number, number, number, number];
    if (fixes++ === 0) {
      const within = off >= 1 ? ` · within ${n0.format(off)} ft` : "";
      if (away > FAR_FT) say(`You are ${n1.format(away / MILE)} miles from the surveyed ground${within}.`, 5000);
      else {
        // the view comes to the dot, as it looks now; no further out than it already is
        engine.fly(x, y, NaN, NaN, Math.min(engine.camera()[5]!, NEAR_FT), NaN);
        say(away > 0 ? `You are ${n0.format(away)} ft outside the surveyed ground${within}.` : `Position${within}.`, 3200);
      }
    }
    kick();
  };
  const fail = (e: GeolocationPositionError) => {
    if (watch === null) return;
    if (e.code === e.PERMISSION_DENIED) { stop(); say("Position refused: this page is not allowed to know where the device is.", 5000); }
    else if (!fixes) say(e.code === e.TIMEOUT ? "No position yet: the device has not answered." : "No position: the device cannot tell where it is.", 4000);
  };
  const toggle = () => {
    if (watch !== null) { stop(); return; }
    if (!geo) { say("This device does not give its position to a page.", 4000); return; }
    b.setAttribute("aria-pressed", "true");
    b.setAttribute("aria-busy", "true");
    watch = geo.watchPosition(fix, fail, { enableHighAccuracy: true, maximumAge: 5000, timeout: 20000 });
  };
  b.onclick = toggle;
  return { on: () => watch !== null, toggle, last: () => last };
}
