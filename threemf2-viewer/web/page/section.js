// The section, which cuts everything at a plane.

import { showDisplacementNotes } from "./display.js";
import { element } from "./dom.js";
import { shown, summarized } from "./file.js";
import { cutPicked, setTool, tool } from "./tools.js";
import { change, viewer } from "./view.js";

// Points to the side that is cut off, unless the other side is chosen
let sectionNormal;
// More exact than the slider, so that the plane can go right through a point
let sectionPosition = 0.5;
const sectionPlane = element("section-menu").elements.plane;
const sectionInputs = ["x", "y", "z"].map((axis) => element(`section-${axis}`));
// A plane through a face on the outside cuts nothing off
const OUTERMOST = 0.995;

/// Shows the controls for the section only while there is one.
function showSection() {
  const isOn = sectionPlane.value !== "";
  element("section-settings").hidden = !isOn;
  element("section-direction").hidden = sectionPlane.value !== "any";
  element("section-button").classList.toggle("active", isOn);
}

function updateSection() {
  for (const id of ["section-position", "section-flip"]) element(id).disabled = !sectionNormal;
  if (!sectionNormal) {
    change((viewer) => viewer.clearSection());
    return;
  }
  // The plane stays where it is when the sides are swapped
  const isFlipped = element("section-flip").checked;
  const position = sectionPosition;
  const normal = sectionNormal.map((value) => (isFlipped ? -value : value));
  change((viewer) => viewer.setSection(...normal, isFlipped ? 1 - position : position));
}

function setSectionPosition(position) {
  sectionPosition = position;
  element("section-position").value = position;
}

/// Shows the direction in the fields, or leaves them empty without one.
function showSectionNormal() {
  // Adding 0 leaves no -0
  sectionInputs.forEach((input, i) => (input.value = sectionNormal ? Number(sectionNormal[i].toFixed(4)) + 0 : ""));
  sectionInputs[0].setCustomValidity("");
}

/// Cuts across a direction, through a point of the model.
function cutAt(direction, point) {
  change((viewer) => {
    sectionNormal = direction;
    showSectionNormal();
    element("section-flip").checked = false;
    const position = viewer.sectionPositionAt(...direction, point) ?? 0.5;
    setSectionPosition(position > OUTERMOST ? 0.5 : position);
    updateSection();
  });
}

function resetSection() {
  if (tool === "cut") setTool(undefined);
  setSectionPosition(0.5);
  // "Off". Browsers ignore an empty value for the whole list
  sectionPlane[0].checked = true;
  showSection();
  sectionNormal = undefined;
  // After those that were chosen while the file was loading
  updateSection();
}

element("section-menu").addEventListener("change", ({ target }) => {
  showSection();
  if (target.value === "any") {
    // The current section stays until there is another direction
    showSectionNormal();
    updateSection();
    element("section-menu").hidePopover();
    setTool("cut");
    return;
  }
  if (tool === "cut") setTool(undefined);
  setSectionPosition(0.5);
  element("section-flip").checked = false;
  if (target.value === "view") {
    change((viewer) => {
      sectionNormal = [...viewer.towardCamera()];
      updateSection();
    });
    return;
  }
  sectionNormal = target.value ? target.value.split(",").map(Number) : undefined;
  updateSection();
});
for (const input of sectionInputs) {
  input.addEventListener("input", () => {
    const vector = sectionInputs.map((input) => Number(input.value));
    const isZero = vector.every((value) => value === 0);
    sectionInputs[0].setCustomValidity(isZero ? "The direction needs a length" : "");
    if (!sectionInputs.every((input) => input.validity.valid)) return;
    sectionNormal = vector;
    updateSection();
  });
}
element("section-settings").addEventListener("submit", (event) => event.preventDefault());
element("section-position").addEventListener("input", ({ target }) => {
  sectionPosition = Number(target.value);
  updateSection();
});
element("section-flip").addEventListener("change", updateSection);
element("section-filled").addEventListener("change", ({ target }) => {
  change((viewer) => viewer.setSectionFilled(target.checked));
  showDisplacementNotes();
});

cutPicked.on(cutAt);
summarized.on((_, isNew) => {
  if (isNew) resetSection();
});
shown.on(({ keepsView }) => {
  if (keepsView && sectionNormal) setSectionPosition(viewer.sectionPosition() ?? sectionPosition);
});
