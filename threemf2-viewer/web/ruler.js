// The distance between two points on the model, drawn over the 3D view.

export const svg = (name, className) => {
  const element = document.createElementNS("http://www.w3.org/2000/svg", name);
  element.setAttribute("class", className);
  return element;
};

/// Returns a length with at most 4 digits after the point.
const format = (value) => String(Number(value.toFixed(4)));

/// Fills an element with the ruler.
///
/// Points are `{ position, isCorner }` as from `Viewer.pickPoint`. Call `update` with the viewer after the points
/// or the camera changed.
export function createRuler(element) {
  const drawing = svg("svg", "ruler-drawing");
  // The wide line below makes the other one visible on every color
  const lines = [svg("line", "ruler-casing"), svg("line", "ruler-line")];
  const marks = [svg("circle", "ruler-mark"), svg("circle", "ruler-mark")];
  drawing.append(...lines, ...marks);
  const label = document.createElement("output");
  const distance = document.createElement("strong");
  const parts = document.createElement("small");
  label.append(distance, parts);
  const hint = document.createElement("p");
  element.replaceChildren(drawing, label, hint);

  let points = [];
  // What is below the pointer
  let hovered;

  return {
    /// Draws a finished ruler into an image of the view, given by its 2D context.
    paint: (context, viewer) => {
      if (element.hidden || points.length < 2) return;
      const { width, height } = context.canvas;
      const scale = width / element.clientWidth;
      const projected = viewer.project(points.flatMap((point) => [...point.position]));
      const places = [0, 1].map((i) => [projected[2 * i] * width, projected[2 * i + 1] * height]);
      if (!places.flat().every(Number.isFinite)) return;
      for (const [color, size] of [["#fff", 5], ["#111", 2]]) {
        context.beginPath();
        context.moveTo(...places[0]);
        context.lineTo(...places[1]);
        context.strokeStyle = color;
        context.lineWidth = size * scale;
        context.stroke();
      }
      places.forEach((place, i) => {
        const { isCorner } = points[i];
        context.beginPath();
        context.arc(...place, (isCorner ? 5 : 4) * scale, 0, 2 * Math.PI);
        context.fillStyle = isCorner ? "#ff00aa" : "#fff";
        context.strokeStyle = isCorner ? "#fff" : "#111";
        context.fill();
        context.stroke();
      });
      const text = distance.textContent;
      context.font = `600 ${16 * scale}px system-ui, sans-serif`;
      context.textAlign = "center";
      context.textBaseline = "middle";
      const [x, y] = [(places[0][0] + places[1][0]) / 2, (places[0][1] + places[1][1]) / 2 - 26 * scale];
      const boxWidth = context.measureText(text).width + 20 * scale;
      context.beginPath();
      context.roundRect(x - boxWidth / 2, y - 14 * scale, boxWidth, 28 * scale, 6 * scale);
      context.fillStyle = "#fff";
      context.fill();
      context.fillStyle = "#111";
      context.fillText(text, x, y);
    },
    hasPoints: () => points.length > 0,
    clear: () => {
      points = [];
      hovered = undefined;
    },
    /// Adds a point. After two of them, the next one starts again.
    add: (point) => {
      points = points.length === 2 ? [point] : [...points, point];
      hovered = undefined;
    },
    hover: (point) => {
      hovered = point;
    },
    update: (viewer) => {
      if (element.hidden) return;
      hint.textContent = ["Click the first point", "Click the second point", ""][points.length];
      // The point below the pointer is a preview, except next to a finished ruler
      const shown = points.length < 2 && hovered ? [...points, hovered] : points;
      const { width, height } = element.getBoundingClientRect();
      const projected = viewer.project(shown.flatMap((point) => [...point.position]));
      const places = shown.map((_, i) => [projected[2 * i] * width, projected[2 * i + 1] * height]);
      // Behind the camera, there is no place in the image
      const isVisible = places.map((place) => place.every(Number.isFinite));

      marks.forEach((mark, i) => {
        mark.style.display = isVisible[i] ? "" : "none";
        if (!isVisible[i]) return;
        mark.setAttribute("cx", places[i][0]);
        mark.setAttribute("cy", places[i][1]);
        // Corners are filled, as they are exact
        mark.setAttribute("r", shown[i].isCorner ? 5 : 4);
        mark.classList.toggle("corner", shown[i].isCorner);
      });
      const hasLine = isVisible[0] && isVisible[1];
      label.hidden = !hasLine;
      for (const line of lines) {
        line.style.display = hasLine ? "" : "none";
        if (!hasLine) continue;
        ["x1", "y1", "x2", "y2"].forEach((name, i) => line.setAttribute(name, places.flat()[i]));
      }
      if (!hasLine) return;
      const [a, b] = shown.map((point) => point.position);
      const steps = [0, 1, 2].map((axis) => Math.abs(b[axis] - a[axis]));
      const unit = viewer.unit();
      distance.textContent = `${format(Math.hypot(...steps))} ${unit}`;
      parts.textContent = ["X", "Y", "Z"].map((name, axis) => `${name} ${format(steps[axis])}`).join("  ");
      label.style.left = `${(places[0][0] + places[1][0]) / 2}px`;
      label.style.top = `${(places[0][1] + places[1][1]) / 2}px`;
    },
  };
}
