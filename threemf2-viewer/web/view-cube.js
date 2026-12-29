// A cube that shows from where the camera looks. A click on a side, edge or corner looks from there.

const SIDES = [
  // The name, the direction it is seen from, and what is to the right and at the bottom of its text
  ["Front", [0, -1, 0], [1, 0, 0], [0, 0, -1]],
  ["Back", [0, 1, 0], [-1, 0, 0], [0, 0, -1]],
  ["Left", [-1, 0, 0], [0, -1, 0], [0, 0, -1]],
  ["Right", [1, 0, 0], [0, 1, 0], [0, 0, -1]],
  ["Top", [0, 0, 1], [1, 0, 0], [0, -1, 0]],
  ["Bottom", [0, 0, -1], [1, 0, 0], [0, 1, 0]],
];

const radians = (degrees) => (degrees * Math.PI) / 180;
const degrees = (radians) => (radians * 180) / Math.PI;

/// Returns a CSS transform for the directions that the axes are turned to.
const matrix = (x, y, z) => `matrix3d(${[...x, 0, ...y, 0, ...z, 0, 0, 0, 0, 1]})`;

/// Returns the yaw and pitch to look from a direction. `yaw` is the one of the camera so far.
function anglesFrom([x, y, z], yaw) {
  // Seen from the top or bottom, the sides of the model stay parallel to the image
  if (x === 0 && y === 0) return [Math.round(yaw / 90) * 90, z * 90];
  const target = degrees(Math.atan2(-y, -x));
  // The short way around
  const turn = ((((target - yaw) % 360) + 540) % 360) - 180;
  return [yaw + turn, degrees(Math.atan2(z, Math.hypot(x, y)))];
}

/// Fills an element with the cube. `turnTo` gets the yaw and pitch of what was clicked, and `orbit` the
/// pixels that the cube was dragged by.
///
/// Returns a function to call with the yaw and pitch of the camera, or nothing to hide the cube.
export function createViewCube(element, { turnTo, orbit }) {
  const cube = document.createElement("div");
  cube.className = "cube";
  const cells = new Map();
  let yaw = 0;

  for (const [name, normal, right, down] of SIDES) {
    const side = document.createElement("div");
    side.className = "side";
    side.style.transform = `${matrix(right, down, normal)} translateZ(calc(var(--cube) / 2))`;
    for (const v of [-1, 0, 1]) {
      for (const u of [-1, 0, 1]) {
        const cell = document.createElement("div");
        const direction = normal.map((value, axis) => value + u * right[axis] + v * down[axis]);
        cell.dataset.direction = direction;
        // Edges and corners have a cell on every side they belong to
        const same = cells.get(cell.dataset.direction) ?? [];
        cells.set(cell.dataset.direction, [...same, cell]);
        side.append(cell);
      }
    }
    const label = document.createElement("span");
    label.textContent = name;
    side.append(label);
    cube.append(side);
  }
  element.replaceChildren(cube);

  const highlight = (direction) => {
    for (const [key, same] of cells) {
      same.forEach((cell) => cell.classList.toggle("active", key === direction));
    }
  };
  // Where the pointer went down, and on which cell until it moves too far for a click
  let press;
  element.addEventListener("pointerover", (event) => {
    if (!press) highlight(event.target.dataset.direction);
  });
  element.addEventListener("pointerleave", () => {
    if (!press) highlight();
  });
  element.addEventListener("pointerdown", (event) => {
    if (press || event.button !== 0) return;
    const { direction } = event.target.dataset;
    press = { id: event.pointerId, x: event.clientX, y: event.clientY, direction };
    element.setPointerCapture(event.pointerId);
  });
  element.addEventListener("pointermove", (event) => {
    if (event.pointerId !== press?.id) return;
    const [dx, dy] = [event.clientX - press.x, event.clientY - press.y];
    if (press.direction && Math.hypot(dx, dy) < 4) return;
    highlight();
    press = { id: press.id, x: event.clientX, y: event.clientY };
    orbit(dx, dy);
  });
  for (const type of ["pointerup", "pointercancel"]) {
    element.addEventListener(type, (event) => {
      if (event.pointerId !== press?.id) return;
      const { direction } = press;
      press = undefined;
      highlight();
      if (type === "pointerup" && direction) {
        turnTo(...anglesFrom(direction.split(",").map(Number), yaw));
      }
    });
  }

  return (angles) => {
    element.hidden = !angles;
    if (!angles) return;
    yaw = angles[0];
    const [sinYaw, cosYaw] = [Math.sin(radians(yaw)), Math.cos(radians(yaw))];
    const [sinPitch, cosPitch] = [Math.sin(radians(angles[1])), Math.cos(radians(angles[1]))];
    // The directions to the right, to the bottom and to the camera, as in `axes` in camera.rs
    const right = [sinYaw, -cosYaw, 0];
    const down = [-cosYaw * sinPitch, -sinYaw * sinPitch, -cosPitch];
    const back = [-cosYaw * cosPitch, -sinYaw * cosPitch, sinPitch];
    // `toFixed` avoids exponents
    const column = (axis) => [right, down, back].map((row) => row[axis].toFixed(5));
    cube.style.transform = matrix(column(0), column(1), column(2));
  };
}
