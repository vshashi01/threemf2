// A bar in the corner of the 3D view that shows how long something on the screen is. It does not turn with the
// scene, and its length changes with the zoom.

// The bar is between 40 % and 100 % of this, in pixels of the page
const MAX_WIDTH = 160;

/// Returns the largest of 1, 2, 5, 10, 20, 50 and so on that is not above a length, and in how many parts to
/// divide it. This works for fractions too.
function roundLength(length) {
  const exponent = Math.floor(Math.log10(length));
  const steps = [[5, exponent, 5], [2, exponent, 4], [1, exponent, 5]];
  for (const [digit, power, parts] of steps) {
    // Unlike a multiplication, this has no rounding errors to show
    const value = Number(`${digit}e${power}`);
    if (value <= length) return { value, parts };
  }
  // The logarithm was rounded up
  return { value: Number(`5e${exponent - 1}`), parts: 5 };
}

/// Fills an element with the bar. Call `update` after the camera or the size of the view changed.
export function createScaleBar(element) {
  const label = document.createElement("span");
  const bar = document.createElement("div");
  element.replaceChildren(label, bar);
  let lastParts;

  return {
    /// Takes the height of the view in units of the file and in pixels of the page. With perspective, the scale
    /// is only right at one depth.
    update: (visibleHeight, height, unit, isPerspective) => {
      const isKnown = visibleHeight > 0 && height > 0;
      element.style.visibility = isKnown ? "" : "hidden";
      if (!isKnown) return;
      const pixelsPerUnit = height / visibleHeight;
      const { value, parts } = roundLength(MAX_WIDTH / pixelsPerUnit);
      label.textContent = `${isPerspective ? "≈ " : ""}${value} ${unit}`;
      bar.style.width = `${value * pixelsPerUnit}px`;
      if (parts === lastParts) return;
      lastParts = parts;
      bar.replaceChildren(...Array.from({ length: parts }, () => document.createElement("i")));
    },
  };
}
