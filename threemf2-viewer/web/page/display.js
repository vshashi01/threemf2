// How things are drawn: what is visible, displacements, the scale and the theme.

import { createScaleRuler } from "../scale-ruler.js";
import { canvas, element, recall, remember } from "./dom.js";
import { shown } from "./file.js";
import { unit } from "./unit.js";
import { change, drawn, viewer } from "./view.js";

element("only-selected").addEventListener("change", ({ target }) =>
  change((viewer) => viewer.setOnlySelected(target.checked)),
);

for (const [id, set] of [
  ["perspective", "setPerspective"],
  ["axes", "setAxes"],
  ["grid", "setGrid"],
  ["colors", "setModelColors"],
  ["supports", "setMarkSupports"],
  ["open-edges", "setOpenEdges"],
  ["surface", "setSurface"],
  ["wireframe", "setWireframe"],
]) {
  element(id).addEventListener("change", ({ target }) =>
    change((viewer) => viewer[set](target.checked)),
  );
}

const displacementViews = [...document.querySelectorAll("[name=displacement]")];
const displacementView = () => displacementViews.find((input) => input.checked).value;

/// Shows what is only for files with displaced surfaces.
export function showDisplacementNotes() {
  const isDisplaced = viewer.hasDisplacement();
  element("displacement-options").hidden = !isDisplaced;
  element("section-displaced").hidden =
    !isDisplaced || !element("section-filled").checked || displacementView() !== "shape";
}

const storedView = recall("displacement");
for (const input of displacementViews) if (input.value === storedView) input.checked = true;
change((viewer) => viewer.setDisplacement(displacementView()));
element("displacement-options").addEventListener("change", ({ target }) => {
  change((viewer) => viewer.setDisplacement(target.value));
  showDisplacementNotes();
  remember("displacement", target.value);
});

const scaleRuler = createScaleRuler(element("scale-ruler"));
element("scale").addEventListener("change", ({ target }) => {
  element("scale-ruler").hidden = !target.checked;
});
drawn.on((viewer) => {
  const isPerspective = element("perspective").checked;
  scaleRuler.update(viewer.visibleHeight() / unit.size, canvas.clientHeight, unit.symbol, isPerspective);
});

const systemTheme = matchMedia("(prefers-color-scheme: dark)");

/// Gives the 3D view the colors of the page.
function applyTheme() {
  const theme = element("theme").value;
  document.documentElement.dataset.theme = theme;
  const isDark = theme === "dark" || (theme === "auto" && systemTheme.matches);
  const background = getComputedStyle(document.body).backgroundColor.match(/\d+/g).map(Number);
  // On surfaces, black lines are easy to see in both
  const lines = isDark && !element("surface").checked ? [210, 210, 215] : [0, 0, 0];
  change((viewer) => {
    viewer.setBackground(...background.slice(0, 3));
    viewer.setWireframeColor(...lines);
  });
}

element("theme").value = document.documentElement.dataset.theme ?? "auto";
// Something else may have been stored
if (element("theme").selectedIndex < 0) element("theme").value = "auto";
element("theme").addEventListener("change", ({ target }) => {
  applyTheme();
  remember("theme", target.value);
});
systemTheme.addEventListener("change", applyTheme);
element("surface").addEventListener("change", applyTheme);
applyTheme();

shown.on(() => {
  element("supports-label").hidden = !viewer.hasSupports();
  element("open-edges-label").hidden = !viewer.hasOpenEdges();
  showDisplacementNotes();
});
