// A ruler along the bottom of the 3D view that shows how long things on the screen are. It does not turn or move
// with the scene. It starts with 0 at the left, and its steps change with the zoom.

// The least space between two numbers, in pixels of the page
const MIN_STEP = 90;

const svg = (name, attributes = {}) => {
  const element = document.createElementNS("http://www.w3.org/2000/svg", name);
  for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, value);
  return element;
};

/// Returns the smallest of 1, 2, 5, 10, 20, 50 and so on that is not below a length, and in how many parts to
/// divide it. This works for fractions too.
function roundStep(length) {
  const exponent = Math.floor(Math.log10(length));
  for (const [digit, parts] of [[1, 10], [2, 4], [5, 5]]) {
    const step = Number(`${digit}e${exponent}`);
    if (step >= length) return { step, parts };
  }
  return { step: Number(`1e${exponent + 1}`), parts: 10 };
}

/// Fills an element with the ruler. Call `update` after the camera or the size of the view changed.
export function createScaleRuler(element) {
  const drawing = svg("svg");
  element.replaceChildren(drawing);

  return {
    /// Takes the height of the view in a unit with the symbol `unit`, and in pixels of the page. With perspective, the scale
    /// is only right at one depth.
    update: (visibleHeight, height, unit, isPerspective) => {
      const isKnown = visibleHeight > 0 && height > 0;
      element.style.visibility = isKnown ? "" : "hidden";
      const width = element.clientWidth;
      if (!isKnown || width === 0) return;
      const pixelsPerUnit = height / visibleHeight;
      const { step, parts } = roundStep(MIN_STEP / pixelsPerUnit);
      const space = (step * pixelsPerUnit) / parts;

      let marks = "";
      const labels = [];
      for (let i = 0; i * space <= width; i++) {
        const isNumber = i % parts === 0;
        const isHalf = parts === 10 && i % 5 === 0;
        const x = i * space;
        marks += `M${x.toFixed(2)} 0v${isNumber ? 10 : isHalf ? 7 : 4}`;
        if (!isNumber) continue;
        // Without the rounding errors of the multiplication
        const value = Number(((i / parts) * step).toPrecision(12));
        const text = i === 0 ? "0" : `${isPerspective ? "≈ " : ""}${value} ${unit}`;
        const label = svg("text", { x: i === 0 ? 4 : x, y: 22, "text-anchor": i === 0 ? "start" : "middle" });
        label.textContent = text;
        // About as wide as the text, which must not be cut off
        if (x + text.length * 4 <= width) labels.push(label);
      }
      drawing.replaceChildren(svg("path", { d: marks }), ...labels);
    },
  };
}
