// The mouse, fingers and keys in the 3D view.

import { TOUCH_SLOP, onLongTouch } from "../long-touch.js";
import { dragging, startTurning, stopTurn, stopTurning, turnBy } from "./camera.js";
import { canvas, element } from "./dom.js";
import { layerHeights, moveLayer } from "./layers.js";
import { openSceneMenu, openSceneMenuAt } from "./menu.js";
import { toggleMoving } from "./moving.js";
import {
  hideSelection, isAdding, nodes, select, selectAll, selectAt, selectFrame, selected, showEverything,
} from "./selection.js";
import { hoverAt, needsPoints, ruler, setTool, toggleTool, tool, toolChanged, useToolAt } from "./tools.js";
import { change, fromMiddle } from "./view.js";

const pointers = new Map();
// Where the pointer went down and with which button, until it moves too far for a click
let click;
// The frame that is dragged, with its corners `from` and `to`
let frame;

function showFrame() {
  const area = element("frame");
  area.hidden = !frame;
  if (!frame) return;
  const box = canvas.getBoundingClientRect();
  const { from, to } = frame;
  area.style.left = `${Math.min(from.x, to.x) - box.left}px`;
  area.style.top = `${Math.min(from.y, to.y) - box.top}px`;
  area.style.width = `${Math.abs(from.x - to.x)}px`;
  area.style.height = `${Math.abs(from.y - to.y)}px`;
}

function stopFrame() {
  frame = undefined;
  showFrame();
}
toolChanged.on(stopFrame);

/// Returns the middle of all fingers and how far they are apart.
function grip() {
  const points = [...pointers.values()];
  const x = points.reduce((sum, p) => sum + p.x, 0) / points.length;
  const y = points.reduce((sum, p) => sum + p.y, 0) / points.length;
  const spread = points.length > 1
    ? Math.hypot(points[0].x - points[1].x, points[0].y - points[1].y)
    : 0;
  return { x, y, spread };
}

/// Whether a drag with the left button, a finger or a pen selects with a frame. Otherwise, it turns the view. Alt is for
/// devices without a middle button.
function canFrame(event) {
  if (event.shiftKey || event.altKey || needsPoints() || nodes.length === 0) return false;
  return tool === "frame" || event.pointerType === "mouse";
}

// The browser would scroll with the middle button
element("view-area").addEventListener("mousedown", (event) => {
  if (event.button !== 1) return;
  event.preventDefault();
  canvas.focus({ preventScroll: true });
});
// The handles are only for the left button
element("gizmo").addEventListener("pointerdown", (event) => {
  if (event.button !== 0) canvas.dispatchEvent(new PointerEvent("pointerdown", event));
});

canvas.addEventListener("pointerdown", (event) => {
  stopTurn();
  canvas.setPointerCapture(event.pointerId);
  const isClick = pointers.size === 0 && (event.button === 0 || event.button === 2);
  const { clientX: x, clientY: y, button } = event;
  click = isClick ? { x, y, button, isFrame: button === 0 && canFrame(event) } : undefined;
  pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
});
for (const type of ["pointerup", "pointercancel"]) {
  canvas.addEventListener(type, (event) => {
    pointers.delete(event.pointerId);
    canvas.classList.remove("dragged");
    stopTurning();
    if (type === "pointerup" && frame) selectFrame(frame.from, frame.to, isAdding(event));
    stopFrame();
    if (type === "pointerup" && click?.button === 2) {
      openSceneMenuAt(click.x, click.y);
    } else if (type === "pointerup" && click && needsPoints()) {
      useToolAt(click.x, click.y);
    } else if (type === "pointerup" && click && nodes.length > 0) {
      selectAt(click.x, click.y, isAdding(event));
    }
    click = undefined;
  });
}
canvas.addEventListener("pointermove", (event) => {
  if (needsPoints() && pointers.size === 0) hoverAt(event.clientX, event.clientY);
  if (!pointers.has(event.pointerId)) return;
  const slop = event.pointerType === "mouse" ? 4 : TOUCH_SLOP;
  if (click && Math.hypot(event.clientX - click.x, event.clientY - click.y) < slop) return;
  const start = click;
  click = undefined;
  const before = grip();
  pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
  if (start?.isFrame) frame = { from: start };
  // A second finger moves the view
  if (frame && pointers.size > 1) stopFrame();
  if (frame) {
    frame.to = { x: event.clientX, y: event.clientY };
    showFrame();
    return;
  }
  canvas.classList.add("dragged");
  const after = grip();
  const [dx, dy] = [after.x - before.x, after.y - before.y];

  const moves = pointers.size > 1 || event.shiftKey || (event.buttons & 2) !== 0;
  if (!moves) {
    if (!dragging) startTurning(start?.x ?? before.x, start?.y ?? before.y);
    turnBy(dragging, -dx * 0.4, dy * 0.4);
    return;
  }
  stopTurning();
  const height = canvas.clientHeight;
  change((viewer) => viewer.pan(dx / height, -dy / height));
  if (before.spread > 0 && after.spread > 0) {
    const factor = after.spread / before.spread;
    change((viewer) => viewer.zoom(factor, ...fromMiddle(after.x, after.y)));
  }
});
canvas.addEventListener("contextmenu", (event) => {
  event.preventDefault();
  // The mouse opens the menu when its button is released. This is for the keyboard
  if (event.button !== 2 && event.pointerType !== "mouse") {
    const box = canvas.getBoundingClientRect();
    openSceneMenu(box.left + box.width / 2, box.top + box.height / 2);
  }
});
onLongTouch(canvas, (x, y) => {
  // Nothing else happens until the finger is released
  click = undefined;
  pointers.clear();
  openSceneMenuAt(x, y, true);
});
canvas.addEventListener("wheel", (event) => {
  event.preventDefault();
  const lines = event.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? 1 : 30;
  const factor = Math.exp(-event.deltaY * lines * 0.0015);
  const point = fromMiddle(event.clientX, event.clientY);
  change((viewer) => viewer.zoom(factor, ...point));
}, { passive: false });
/// Returns the button of the view menu for a number key, also if a keyboard has the numbers on the second level.
function viewButton({ key, code, shiftKey }) {
  const number = /^\d$/.test(key) ? key : !shiftKey && /^Digit(\d)$/.exec(code)?.[1];
  return number && document.querySelector(`#view-menu [aria-keyshortcuts="${number}"]`);
}

const isSelectAll = (event) =>
  (event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "a";

/// Keys that also work from the toolbar, the tree and the layer slider, where the focus is after a click.
document.addEventListener("keydown", (event) => {
  const isLayerKey = ["PageUp", "PageDown"].includes(event.key) && layerHeights.length > 0;
  const isPlain = !event.ctrlKey && !event.metaKey && !event.altKey;
  const isViewKey = ["f", "h", "H", "r", "t", "v"].includes(event.key) || viewButton(event);
  if (!(isPlain && (isLayerKey || isViewKey)) && !isSelectAll(event)) return;
  if (document.querySelector("dialog[open]")) return;
  if (event.target !== document.body && !event.target.closest("header button, #tree, #layer-bar")) return;
  event.preventDefault();
  const { key, code, ctrlKey, metaKey, shiftKey } = event;
  canvas.dispatchEvent(new KeyboardEvent("keydown", { key, code, ctrlKey, metaKey, shiftKey }));
});

canvas.addEventListener("keydown", (event) => {
  const step = 10;
  const actions = {
    ArrowLeft: (viewer) => viewer.orbit(step, 0),
    ArrowRight: (viewer) => viewer.orbit(-step, 0),
    ArrowUp: (viewer) => viewer.orbit(0, -step),
    ArrowDown: (viewer) => viewer.orbit(0, step),
    "+": (viewer) => viewer.zoom(1.25, 0, 0),
    "-": (viewer) => viewer.zoom(0.8, 0, 0),
    f: (viewer) => viewer.fitSelection(),
  };
  const layerStep = { PageUp: 1, PageDown: -1 }[event.key];
  if (layerStep && layerHeights.length > 0) {
    event.preventDefault();
    moveLayer(layerStep);
    return;
  }
  if (event.key === "Escape" && frame) {
    stopFrame();
    return;
  }
  if (event.key === "Escape" && tool) {
    // First the points, then the ruler itself
    setTool(ruler.hasPoints() ? tool : undefined);
    return;
  }
  if (event.key === "Escape") select(undefined, false);
  const toolKey = { r: "measure", v: "indicate" }[event.key];
  if (toolKey && !event.ctrlKey && !event.metaKey && layerHeights.length === 0) {
    toggleTool(toolKey);
    return;
  }
  if (event.key === "t" && !event.ctrlKey && !event.metaKey && layerHeights.length === 0) {
    toggleMoving();
    return;
  }
  if (isSelectAll(event)) {
    event.preventDefault();
    if (nodes.length > 0) selectAll();
    return;
  }
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  if (event.key.toLowerCase() === "h" && nodes.length > 0) {
    if (event.shiftKey) showEverything();
    else if (selected.size > 0) hideSelection();
    return;
  }
  const action = actions[event.key];
  if (action) {
    event.preventDefault();
    stopTurn();
    change(action);
    return;
  }
  viewButton(event)?.click();
});
