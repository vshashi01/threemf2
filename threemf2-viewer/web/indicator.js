// The direction on the model that is below the pointer, drawn over the 3D view as an arrow.

import { svg } from "./ruler.js";

/// How long the arrow is, as a part of the height of the view.
const LENGTH = 0.15;

/// How long the head of the arrow is, in pixels.
const HEAD = 14;

/// Fills an element with the arrow.
///
/// Directions are `{ position, direction, edge }` as from `Viewer.pickNormal` and `Viewer.pickEdge`. Call `update`
/// with the viewer after the direction or the camera changed.
export function createIndicator(element) {
  const drawing = svg("svg", "ruler-drawing");
  const edge = [svg("line", "ruler-casing"), svg("line", "indicator-line")];
  const arrow = [svg("line", "ruler-casing"), svg("line", "indicator-line")];
  const head = svg("path", "indicator-head");
  const mark = svg("circle", "ruler-mark corner");
  mark.setAttribute("r", 4);
  drawing.append(...edge, ...arrow, head, mark);
  element.replaceChildren(drawing);

  let shown;

  const drawLines = (lines, a, b) => {
    const isVisible = [...a, ...b].every(Number.isFinite);
    for (const line of lines) {
      line.style.display = isVisible ? "" : "none";
      if (!isVisible) continue;
      ["x1", "y1", "x2", "y2"].forEach((name, i) => line.setAttribute(name, [...a, ...b][i]));
    }
  };

  return {
    clear: () => {
      shown = undefined;
    },
    hover: (direction) => {
      shown = direction;
    },
    update: (viewer) => {
      if (element.hidden) return;
      drawing.style.display = shown ? "" : "none";
      if (!shown) return;
      const { width, height } = element.getBoundingClientRect();
      const ends = shown.edge && [...shown.edge];
      // From the middle of an edge
      const start = [0, 1, 2].map((i) => (ends ? (ends[i] + ends[i + 3]) / 2 : shown.position[i]));
      const length = LENGTH * viewer.visibleHeight();
      const tip = start.map((value, i) => value + shown.direction[i] * length);
      const projected = viewer.project([...start, ...tip, ...(ends ?? start), ...(ends ? [] : start)]);
      const [from, to, a, b] = [0, 1, 2, 3].map((i) => [projected[2 * i] * width, projected[2 * i + 1] * height]);

      drawLines(edge, a, b);
      drawLines(arrow, from, to);
      mark.style.display = from.every(Number.isFinite) ? "" : "none";
      mark.setAttribute("cx", from[0]);
      mark.setAttribute("cy", from[1]);
      const [dx, dy] = [to[0] - from[0], to[1] - from[1]];
      const size = Math.hypot(dx, dy);
      // An arrow that points to the camera is only a point
      const hasHead = size > HEAD;
      head.style.display = hasHead ? "" : "none";
      if (!hasHead) return;
      const [x, y] = [(dx / size) * HEAD, (dy / size) * HEAD];
      const back = [to[0] - x, to[1] - y];
      const sides = [`${back[0] - y / 2} ${back[1] + x / 2}`, `${back[0] + y / 2} ${back[1] - x / 2}`];
      head.setAttribute("d", `M${to[0] + x / 3} ${to[1] + y / 3}L${sides.join("L")}Z`);
    },
  };
}
