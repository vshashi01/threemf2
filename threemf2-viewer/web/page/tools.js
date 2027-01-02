// The ruler, and picking directions from the model.

import { createIndicator } from "../indicator.js";
import { createRuler } from "../ruler.js";
import { lookAlong } from "./camera.js";
import { canvas, element } from "./dom.js";
import { createEvent } from "./events.js";
import { closed, shown } from "./file.js";
import { layerHeights } from "./layers.js";
import { showMessage } from "./message.js";
import { unit } from "./unit.js";
import { busy, change, drawn, releaseView, takeView, viewer } from "./view.js";

/// After another tool was chosen, or none.
export const toolChanged = createEvent();
/// When a direction for the section was picked, with the direction and the point.
export const cutPicked = createEvent();

export const ruler = createRuler(element("ruler"));
const indicator = createIndicator(element("indicator"));
// The tool that clicks are for: `measure`, `indicate`, `cut` for the direction of the section, `frame` to select with
// drags of a finger, or nothing to select objects
export let tool;
// Where the pointer is, until the point there was found
let hover;
let isFinding = false;

const TOOL_BUTTONS = { measure: "measure", indicate: "indicate", cut: "section-pick", frame: "frame-select" };

/// Whether clicks are for a tool that needs points of the model.
export const needsPoints = () => tool !== undefined && tool !== "frame";

const overlay = () => (tool === "measure" ? ruler : indicator);

export function setTool(name) {
  tool = name;
  hover = undefined;
  ruler.clear();
  indicator.clear();
  element("ruler").hidden = tool !== "measure";
  element("indicator").hidden = tool !== "indicate" && tool !== "cut";
  element("indicate-settings").hidden = tool !== "indicate";
  toolChanged.emit();
  for (const [name, id] of Object.entries(TOOL_BUTTONS)) {
    element(id).setAttribute("aria-pressed", String(tool === name));
  }
  element("section-hint").textContent = tool === "cut" ? "Click the model, or enter a direction" : "";
  canvas.classList.toggle("measures", tool !== undefined);
  change((viewer) => {
    // To start from the current view
    if (tool === "indicate") showVector(viewer.towardCamera());
  });
}

export const toggleTool = (name) => setTool(tool === name ? undefined : name);

/// Returns what the tool needs at a point of the window: a point of the model, or a direction there.
async function findPoint(x, y) {
  const box = canvas.getBoundingClientRect();
  await takeView();
  try {
    const place = [(x - box.left) / box.width, (y - box.top) / box.height];
    if (tool === "measure") return await viewer.pickPoint(...place);
    const settings = element(tool === "cut" ? "section-settings" : "indicate-settings");
    const isEdge = settings.elements.kind.value === "edge";
    return await (isEdge ? viewer.pickEdge(...place) : viewer.pickNormal(...place));
  } catch (error) {
    showMessage(`Picking failed: ${error.message ?? error}`, true);
  } finally {
    releaseView();
  }
}

export async function useToolAt(x, y) {
  hover = undefined;
  const used = tool;
  const point = await findPoint(x, y);
  if (!point || tool !== used) return;
  if (tool === "cut") {
    setTool(undefined);
    cutPicked.emit([...point.direction], [...point.position]);
    return;
  }
  if (tool === "indicate") {
    indicator.clear();
    showVector(point.direction);
    lookAlong(point.direction, point.position);
    return;
  }
  ruler.add(point);
  ruler.update(viewer, unit);
}

/// Shows the point below the pointer. Only the last one counts if it moves faster than they are found.
export async function hoverAt(x, y) {
  hover = { x, y };
  if (isFinding) return;
  isFinding = true;
  while (hover) {
    const current = hover;
    const used = tool;
    const point = await findPoint(current.x, current.y);
    // It has moved on, or a click came first
    if (hover === current) hover = undefined;
    else if (!hover) break;
    if (tool && tool === used && !busy) {
      overlay().hover(point);
      overlay().update(viewer);
    }
  }
  isFinding = false;
}

for (const [name, id] of Object.entries(TOOL_BUTTONS)) {
  element(id).addEventListener("click", () => toggleTool(name));
}

const vectorInputs = ["x", "y", "z"].map((axis) => element(`indicate-${axis}`));

function showVector(vector) {
  // Adding 0 leaves no -0
  vectorInputs.forEach((input, i) => (input.value = Number(vector[i].toFixed(4)) + 0));
  checkVector();
}

/// Returns the vector that was entered. One without a length is marked as wrong.
function checkVector() {
  const vector = vectorInputs.map((input) => Number(input.value));
  const isZero = vector.every((value) => value === 0);
  vectorInputs[0].setCustomValidity(isZero ? "The vector needs a length" : "");
  return vector;
}

vectorInputs.forEach((input) => input.addEventListener("input", checkVector));
element("indicate-settings").addEventListener("submit", (event) => {
  event.preventDefault();
  lookAlong(checkVector());
});
element("indicate-reverse").addEventListener("click", () => {
  if (!element("indicate-settings").reportValidity()) return;
  const vector = checkVector().map((value) => -value);
  showVector(vector);
  lookAlong(vector);
});

canvas.addEventListener("pointerleave", () => {
  hover = undefined;
  if (!needsPoints()) return;
  overlay().hover(undefined);
  if (!busy) overlay().update(viewer);
});

drawn.on((viewer) => {
  ruler.update(viewer, unit);
  indicator.update(viewer);
});
shown.on(() => {
  // The points were on something else
  ruler.clear();
  indicator.clear();
  if (layerHeights.length > 0) setTool(undefined);
});
closed.on(() => setTool(undefined));
