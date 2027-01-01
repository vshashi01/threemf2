// The handles that move and turn the selected objects, drawn over the 3D view.

import { svg } from "./ruler.js";

const AXES = ["x", "y", "z"];
// Later ones are on top
const HANDLES = ["turn", "across", "move"].flatMap((kind) => AXES.map((axis) => `${kind}-${axis}`));
const TITLES = {
  move: (axis) => `Move along ${axis}`,
  across: (axis) => `Move along ${{ X: "Y and Z", Y: "Z and X", Z: "X and Y" }[axis]}`,
  turn: (axis) => `Turn around ${axis}`,
};
const STEPS = "Hold Ctrl for round steps, or press Esc to cancel";

/// How long the heads of the arrows are, in pixels.
const HEAD = 14;

const sign = (text) => (text.startsWith("-") ? `−${text.slice(1)}` : `+${text}`);

/// Returns what was done as a text, for the result of `Viewer.dragGizmo`.
export function describeDrag({ amount, axes, degrees }, unit) {
  if (degrees !== undefined) return `${AXES[axes[0]].toUpperCase()} ${sign(String(degrees))}°`;
  const lengths = axes.map((axis) => `${AXES[axis].toUpperCase()} ${sign(unit.format(amount[axis]))}`);
  return `${lengths.join("  ")} ${unit.symbol}`;
}

/// Fills an element with the handles.
///
/// `drag` is called with `{ handle, points, isRound, turnsEach }` while one moves, as `Viewer.dragGizmo` takes them. Then follows
/// either `drop` or `cancel`. Call `update` after the selection, the camera or what was dragged changed.
/// `refuse` is called instead if someone tries to tilt something that has to stay upright.
export function createGizmo(element, { drag, drop, cancel, refuse }) {
  const drawing = svg("svg", "ruler-drawing");
  const box = svg("path", "gizmo-box");
  drawing.append(box);
  const label = document.createElement("output");
  const text = document.createElement("strong");
  const notes = document.createElement("small");
  label.append(text, notes);
  const hint = document.createElement("p");
  // How several objects turn
  const turning = document.createElement("label");
  turning.className = "gizmo-turning";
  turning.title = "Together, they turn like a single object. On its own, each one stays where it is.";
  const ways = document.createElement("select");
  ways.append(new Option("Together", "together"), new Option("Each on its own", "each"));
  turning.append("Turn", ways);
  element.replaceChildren(drawing, label, hint, turning);

  // `{ handle, from }` while one is dragged
  let grabbed;
  let isWaiting = false;
  // Nothing can turn around X or Y because of slices
  let isUpright = false;

  const place = (event) => {
    const { left, top, width, height } = element.getBoundingClientRect();
    return [(event.clientX - left) / width, (event.clientY - top) / height];
  };
  const release = (finish) => {
    grabbed?.shape.classList.remove("grabbed");
    grabbed = undefined;
    finish();
  };

  const shapes = HANDLES.map((handle) => {
    const [kind, axis] = handle.split("-");
    const shape = svg("g", `gizmo-handle gizmo-${kind} axis-${axis}`.replace("axis-", "gizmo-"));
    const title = svg("title", "");
    const tilts = kind === "turn" && axis !== "z";
    // The widest line is invisible, and only easier to hit
    const lines = ["gizmo-hit", "gizmo-casing", "gizmo-line"].map((name) => svg("path", name));
    const head = svg("path", "gizmo-head");
    shape.append(title, ...lines, ...(kind === "move" ? [head] : []));
    shape.addEventListener("pointerdown", (event) => {
      // Nothing loses the focus
      event.preventDefault();
      if (event.button !== 0 || grabbed || isWaiting) return;
      if (isUpright && tilts) {
        refuse();
        return;
      }
      shape.setPointerCapture(event.pointerId);
      shape.classList.add("grabbed");
      grabbed = { shape, handle, from: place(event) };
    });
    shape.addEventListener("pointermove", (event) => {
      if (grabbed?.shape !== shape) return;
      const points = [...grabbed.from, ...place(event)];
      drag({ handle, points, isRound: event.ctrlKey || event.metaKey, turnsEach: ways.value === "each" });
    });
    shape.addEventListener("pointerup", () => grabbed?.shape === shape && release(drop));
    shape.addEventListener("pointercancel", () => grabbed?.shape === shape && release(cancel));
    drawing.append(shape);
    const describe = () => {
      const isRefused = isUpright && tilts;
      shape.classList.toggle("refused", isRefused);
      const text = `${TITLES[kind](axis.toUpperCase())}\n${isRefused ? "Not possible with slices" : STEPS}`;
      if (title.textContent !== text) title.textContent = text;
    };
    return { handle, shape, lines, head, describe };
  });
  drawing.addEventListener("contextmenu", (event) => event.preventDefault());
  // Before all others, as nothing else can change until it is done
  window.addEventListener("keydown", (event) => {
    if (!grabbed) return;
    event.stopPropagation();
    event.preventDefault();
    if (event.key === "Escape") release(cancel);
  }, { capture: true });

  const path = (points, isClosed) => `M${points.map((point) => point.join(" ")).join("L")}${isClosed ? "Z" : ""}`;

  return {
    isGrabbed: () => grabbed !== undefined,
    /// Shows `shown` from `Viewer.gizmo`, or only a hint without it. `result` is what was dragged so far, with
    /// `remarks` about it. While `waits`, the handles cannot be used.
    update: (shown, { hintText, result, remarks, waits, unit }) => {
      if (element.hidden) return;
      isWaiting = waits;
      isUpright = Boolean(shown?.uprightFor);
      for (const { describe } of shapes) describe();
      drawing.classList.toggle("waits", waits);
      hint.textContent = shown ? "" : hintText;
      drawing.style.display = shown ? "" : "none";
      label.hidden = !shown || !result;
      turning.hidden = !shown || shown.count < 2 || !shown.handles.some(({ name }) => name.startsWith("turn"));
      if (!shown) return;

      const { width, height } = element.getBoundingClientRect();
      const pixels = (points) => {
        const count = points.length / 2;
        return Array.from({ length: count }, (_, i) => [points[2 * i] * width, points[2 * i + 1] * height]);
      };
      for (const { handle, shape, lines, head } of shapes) {
        const found = shown.handles.find(({ name }) => name === handle);
        // One that is used stays, or the browser would let go of it
        shape.style.display = found ? "" : "none";
        if (!found) continue;
        const points = pixels(found.points);
        const line = path(points, found.isClosed);
        for (const part of lines) part.setAttribute("d", line);
        if (!handle.startsWith("move")) continue;
        const [from, to] = points;
        const [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        const size = Math.hypot(dx, dy);
        const [x, y] = [(dx / size) * HEAD, (dy / size) * HEAD];
        const sides = [[to[0] - y / 2, to[1] + x / 2], [to[0] + x, to[1] + y], [to[0] + y / 2, to[1] - x / 2]];
        head.setAttribute("d", path(sides, true));
      }
      const corners = shown.box ? pixels(shown.box) : [];
      const edges = corners.flatMap((corner, i) => (i % 2 ? [] : [[corner, corners[i + 1]]]));
      const visible = edges.filter((edge) => edge.flat().every(Number.isFinite));
      box.setAttribute("d", visible.map((edge) => path(edge, false)).join(""));

      if (!result) return;
      text.textContent = describeDrag(result, unit);
      notes.textContent = remarks.join("\n");
      const [x, y] = pixels(shown.origin)[0];
      label.style.left = `${Math.min(width - 90, Math.max(90, x))}px`;
      label.style.top = `${Math.min(height - 50, Math.max(10, y + 24))}px`;
    },
  };
}
