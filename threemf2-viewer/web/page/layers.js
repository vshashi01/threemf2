// Slices and toolpaths, layer by layer.

import { element } from "./dom.js";
import { shown } from "./file.js";
import { unit, unitChanged } from "./unit.js";
import { change, viewer } from "./view.js";

export let layerHeights = [];

/// Shows the controls for the layers, if there are any, or those for objects.
function showLayers(keepsView) {
  const before = layerHeights.length;
  layerHeights = viewer.layerHeights();
  const hasLayers = layerHeights.length > 0;
  document.body.classList.toggle("shows-layers", hasLayers);
  element("layers").hidden = !hasLayers;
  element("layer-bar").hidden = !hasLayers;
  if (!hasLayers) return;
  if (!keepsView || before !== layerHeights.length) {
    element("layer").max = layerHeights.length - 1;
    element("layer").value = layerHeights.length - 1;
    element("only-layer").checked = false;
  }
  element("layer-notes").textContent = viewer.layerNotes().join(". ");
  showLegend(viewer);
  updateLayers();
}

function showLayerHeight() {
  const last = Number(element("layer").value);
  const height = `${unit.format(layerHeights[last])} ${unit.symbol}`;
  element("layer-text").textContent = `Layer ${last + 1} of ${layerHeights.length}, top at ${height}`;
}

function updateLayers() {
  const last = Number(element("layer").value);
  const first = element("only-layer").checked ? last : 0;
  showLayerHeight();
  change((viewer) => viewer.setLayers(first, last));
}

export function moveLayer(step) {
  // The slider keeps it in its range
  element("layer").value = Number(element("layer").value) + step;
  updateLayers();
}

function showLegend(viewer) {
  const entries = viewer.legend().map(({ name, color }) => {
    const entry = document.createElement("li");
    const sample = document.createElement("span");
    sample.style.background = color;
    entry.append(sample, name);
    return entry;
  });
  element("legend").replaceChildren(...entries);
  element("line-colors-label").hidden = entries.length === 0;
}

element("layer").addEventListener("input", updateLayers);
element("only-layer").addEventListener("change", updateLayers);
element("layer-down").addEventListener("click", () => moveLayer(-1));
element("layer-up").addEventListener("click", () => moveLayer(1));
element("line-colors").addEventListener("change", ({ target }) =>
  change((viewer) => {
    viewer.setLineColors(target.value);
    showLegend(viewer);
  }),
);

shown.on(({ keepsView }) => showLayers(keepsView));
unitChanged.on(() => {
  if (layerHeights.length > 0) showLayerHeight();
});
