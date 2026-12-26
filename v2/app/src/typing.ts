// Whether a key is being typed into something, or is the view's.
//
// The view's keys are single letters and digits, so a key pressed while a
// field has the keyboard must be left to the field. But only a field that
// takes letters: a tick box or a button just pressed still "has the keyboard",
// and with one of those the view's keys must go on working — otherwise ticking
// a layer makes 3, H and every tool key go dead until the view is clicked.

const MOVES = new Set(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"]);

/** A key pressed there belongs to what has the keyboard: words or numbers being typed, a list being
 *  chosen from, a slider being moved by its arrows. */
export const typingIn = (e: KeyboardEvent): boolean => {
  const t = e.target;
  if (!(t instanceof HTMLElement)) return false;
  if (t.isContentEditable || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement) return true;
  if (!(t instanceof HTMLInputElement)) return false;
  if (t.type === "range") return MOVES.has(e.key);
  return !["checkbox", "radio", "button", "submit", "reset", "color", "file", "image"].includes(t.type);
};

/** A list chosen from with the pointer gives the keyboard back to the view: its letters would
 *  otherwise go on choosing from the list. Chosen by keyboard, it keeps it. */
export function settleLists(): void {
  let byKey = false;
  addEventListener("keydown", () => { byKey = true; }, true);
  addEventListener("pointerdown", () => { byKey = false; }, true);
  document.addEventListener("change", e => { if (!byKey && e.target instanceof HTMLSelectElement) e.target.blur(); });
}
