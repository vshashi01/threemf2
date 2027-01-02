// The overview of the controls, the hint about them, and About.

import { canvas, element, recall, remember } from "./dom.js";

for (const id of ["controls", "about"]) {
  const dialog = element(id);
  element(`${id}-button`).addEventListener("click", () => dialog.showModal());
  dialog.addEventListener("click", (event) => {
    // The backdrop belongs to the dialog, but is outside of its box
    const box = dialog.getBoundingClientRect();
    const isInside =
      event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom;
    if (event.target === dialog && !isInside) dialog.close();
  });
}
document.addEventListener("keydown", (event) => {
  if (event.key !== "?" || event.ctrlKey || event.metaKey || document.querySelector("dialog[open]")) return;
  if (event.target.matches?.("input:not([type=checkbox], [type=radio], [type=range]), select, textarea")) return;
  event.preventDefault();
  element("controls-button").click();
});

/// Stops showing the hint about the controls, also the next time.
function closeControlsHint() {
  element("controls-hint").hidden = true;
  remember("controls-hint", "seen");
}
element("controls-button").addEventListener("click", closeControlsHint);
element("controls-hint-more").addEventListener("click", () => element("controls-button").click());
element("controls-hint-close").addEventListener("click", () => {
  closeControlsHint();
  canvas.focus({ preventScroll: true });
});
element("controls-hint").hidden = recall("controls-hint") === "seen";
