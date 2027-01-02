// The handles that move and turn the selection.

import { createGizmo, describeDrag } from "../gizmo.js";
import { describeEdit } from "../node-fields.js";
import { canvas, element } from "./dom.js";
import { changeCount, edit, shownCount } from "./file.js";
import { CLOSE, showMessage } from "./message.js";
import { nodes, selected } from "./selection.js";
import { setTool, tool } from "./tools.js";
import { unit } from "./unit.js";
import { change, drawn, viewer } from "./view.js";

const SHOW_NODES = {
  name: "Show the nodes",
  run: () => {
    showMessage("");
    if (element("graph").hidden) element("graph-toggle").click();
  },
};

// Whether they are shown, unless a tool needs the clicks
export let isMoving = false;
// The last movement that the viewer does not know yet, and what came out of the one before
let dragged;
let dragResult;

const gizmo = createGizmo(element("gizmo"), {
  drag: (request) => {
    const isQueued = dragged !== undefined;
    dragged = request;
    if (!isQueued) change(applyDrag);
  },
  drop: () => change((viewer) => {
    applyDrag(viewer);
    keepDrag(viewer);
  }),
  cancel: () => change(endDrag),
  refuse: () => {
    const name = viewer.gizmo(canvas.clientWidth, canvas.clientHeight)?.uprightFor;
    if (!name) return;
    const text = `${name} has slices, so it can only be turned around Z. To tilt it, remove the link from its slices first.`;
    showMessage(text, false, SHOW_NODES);
  },
});

/// Returns why nothing can change what `viewer.gizmo` returns, or nothing if it can.
function whyLocked({ isBuilt, lockedBy }) {
  if (isBuilt) return "The build has toolpaths, which only fit it as it is. To change it, remove their link to the build in the Nodes view";
  if (lockedBy) return `${lockedBy} has slices that show it as a whole. To change its parts, remove the link from the slices in the Nodes view`;
}

function applyDrag(viewer) {
  if (!dragged) return;
  const { handle, points, isRound, turnsEach } = dragged;
  dragged = undefined;
  const { clientWidth, clientHeight } = canvas;
  const result = viewer.dragGizmo(handle, points, clientWidth, clientHeight, unit.size, isRound, turnsEach);
  dragResult = result ?? dragResult;
}

function endDrag(viewer) {
  dragged = undefined;
  dragResult = undefined;
  viewer.endDrag();
}

/// Changes the file to where the selection was dragged. The preview stays until the view is updated.
async function keepDrag(viewer) {
  if (!dragResult?.isChanged) {
    endDrag(viewer);
    return;
  }
  const { part, id, keys, values, degrees, angles } = dragResult;
  const moved = viewer.gizmo(canvas.clientWidth, canvas.clientHeight)?.count ?? 1;
  const note = { place: nodes[Math.min(...selected)].name };
  if (moved > 1) {
    note.text = `${degrees === undefined ? "Move" : "Turn"}: ${describeDrag(dragResult, unit)}`;
    note.place += ` and ${moved - 1} more`;
  } else {
    const isTurn = degrees !== undefined;
    const field = isTurn ? { kind: "rotation", label: "Rotation" } : { kind: "position", label: "Position" };
    note.text = describeEdit(field, angles ?? values[0], unit);
  }
  const count = changeCount;
  await edit((source) => source.edit({ method: "setAll", values: [part, id, keys, values], note }));
  if (changeCount !== count) return;
  change(endDrag);
  showMessage(element("edit-error").textContent || "The change was not made.", true, CLOSE);
}

function updateGizmo() {
  const isVisible = isMoving && !tool;
  element("gizmo").hidden = !isVisible;
  if (!isVisible) return;
  const waits = changeCount !== shownCount;
  if (!waits && !gizmo.isGrabbed() && !dragged) dragResult = undefined;
  const found = viewer.gizmo(canvas.clientWidth, canvas.clientHeight);
  const locked = found && whyLocked(found);
  const shown = locked ? undefined : found;
  let hintText = "";
  if (locked) hintText = locked;
  else if (selected.size > 1) hintText = "To move things together, select items of the build, or parts of the same assembly";
  else if (selected.size === 1) hintText = "This has no position of its own. Select a part of it, or show the build";
  else if (nodes.length > 0) hintText = "Select something to move it";
  const remarks = [];
  if (shown?.copies > 1) remarks.push(`Also changes ${shown.copies - 1} other ${shown.copies === 2 ? "copy" : "copies"}`);
  const hasToolpaths = ![...element("mode").options].find(({ value }) => value === "toolpaths").disabled;
  if (hasToolpaths && shown) remarks.push("Toolpaths stay where they are");
  gizmo.update(shown, { hintText, result: dragResult, remarks, waits, unit });
}

export function toggleMoving() {
  isMoving = !isMoving || tool !== undefined;
  element("move").setAttribute("aria-pressed", String(isMoving));
  if (isMoving && tool) setTool(undefined);
  change(() => {});
}
element("move").addEventListener("click", toggleMoving);
// The view below still zooms
element("gizmo").addEventListener("wheel", (event) => {
  event.preventDefault();
  if (!gizmo.isGrabbed()) canvas.dispatchEvent(new WheelEvent("wheel", event));
}, { passive: false });
drawn.on(updateGizmo);
