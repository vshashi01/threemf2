// The point that the view turns around, drawn over the 3D view while it is dragged.

import { svg } from "./ruler.js";

/// Fills an element with the mark. Call `update` with the viewer after the point or the camera changed.
export function createPivot(element) {
  const drawing = svg("svg", "ruler-drawing");
  const rings = [svg("circle", "pivot-ring ruler-casing"), svg("circle", "pivot-ring")];
  rings.forEach((ring) => ring.setAttribute("r", 6));
  drawing.append(...rings);
  drawing.style.display = "none";
  element.replaceChildren(drawing);

  let shown;

  return {
    /// Sets the point in the coordinates of the file, or removes it.
    show: (point) => {
      shown = point;
      if (!point) drawing.style.display = "none";
    },
    update: (viewer) => {
      if (!shown) return;
      const [x, y] = viewer.project(shown);
      const isVisible = Number.isFinite(x);
      drawing.style.display = isVisible ? "" : "none";
      if (!isVisible) return;
      for (const ring of rings) {
        ring.setAttribute("cx", `${100 * x}%`);
        ring.setAttribute("cy", `${100 * y}%`);
      }
    },
  };
}
