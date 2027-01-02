// The build platform around the objects.

import { element } from "./dom.js";
import { unit, unitChanged } from "./unit.js";
import { change } from "./view.js";

export const platformInput = (name) => element(`platform-${name}`);
// In millimeters, whatever unit they are shown in
export const platformSizes = { width: 250, depth: 250, height: 250, radius: 20 };

/// Shows the sizes in the chosen unit.
function showPlatformSizes() {
  for (const symbol of document.querySelectorAll("#platform-settings .unit")) symbol.textContent = unit.symbol;
  for (const [name, size] of Object.entries(platformSizes)) {
    const input = platformInput(name);
    input.min = name === "radius" ? 0 : 0.001 / unit.millimeters;
    input.max = 100000 / unit.millimeters;
    input.value = Number((size / unit.millimeters).toPrecision(7));
  }
}

/// Shows the platform with the sizes that were entered. Wrong ones are marked, and change nothing.
function updatePlatform() {
  const shape = element("platform").value;
  element("platform-settings").hidden = !shape;
  element("platform-width-name").textContent = shape === "cylinder" ? "Diameter" : "Width";
  // What is hidden must not be checked
  for (const [name, isUsed] of [["depth", shape !== "cylinder"], ["radius", shape === "rounded"]]) {
    element(`platform-${name}-label`).hidden = !isUsed;
    platformInput(name).disabled = !isUsed;
  }
  if (!shape) {
    change((viewer) => viewer.clearPlatform());
  } else if (element("platform-settings").checkValidity()) {
    const { width, depth, height, radius } = platformSizes;
    const isCentered = platformInput("origin").value === "center";
    change((viewer) => viewer.setPlatform(shape, width, depth, height, radius, isCentered));
  }
}

let isCylinder = false;

/// Shows the platform with these values. Sizes that are missing stay.
export function setPlatform({ shape = "", origin, ...sizes }) {
  for (const name of Object.keys(platformSizes)) {
    const size = Number(sizes[name] ?? NaN);
    if (Number.isFinite(size)) platformSizes[name] = size;
  }
  if (origin) platformInput("origin").value = origin;
  element("platform").value = shape;
  // Lists have no choice for something else that was stored
  for (const list of [element("platform"), platformInput("origin")]) {
    if (list.selectedIndex < 0) list.selectedIndex = 0;
  }
  isCylinder = element("platform").value === "cylinder";
  showPlatformSizes();
  updatePlatform();
}

element("platform").addEventListener("change", ({ target }) => {
  if (target.value && isCylinder !== (target.value === "cylinder")) {
    // Where the origin usually is
    isCylinder = !isCylinder;
    platformInput("origin").value = isCylinder ? "center" : "corner";
  }
  updatePlatform();
  // It can be much larger than the model
  if (target.value) change((viewer) => viewer.fitPlatform());
});
for (const name of Object.keys(platformSizes)) {
  platformInput(name).addEventListener("input", ({ target }) => {
    if (target.validity.valid) platformSizes[name] = Number((Number(target.value) * unit.millimeters).toPrecision(12));
    updatePlatform();
  });
}
platformInput("origin").addEventListener("input", () => {
  updatePlatform();
});
element("platform-fit").addEventListener("click", () => change((viewer) => viewer.fitPlatform()));
element("platform-settings").addEventListener("submit", (event) => event.preventDefault());
unitChanged.on(showPlatformSizes);
