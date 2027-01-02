// Where the camera looks from: the view cube, and turning around a point.

import { createPivot } from "../pivot.js";
import { createViewCube } from "../view-cube.js";
import { canvas, element } from "./dom.js";
import { closed } from "./file.js";
import { busy, change, changes, drawn, hasScene, releaseView, takeView, viewer, willDraw } from "./view.js";

// How long the camera takes to turn to what was clicked on the cube
const TURN_TIME = 300;

// The turn that is going on, until it is done or something else moves the camera
let turn;

/// Turns the camera to the given angles over a short time.
function turnTo(yaw, pitch) {
  const current = {};
  turn = current;
  const time = matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : TURN_TIME;
  const start = performance.now();
  let from;
  let before = 0;
  const step = (viewer) => {
    if (turn !== current) return;
    from ??= viewer.angles();
    if (!from) return;
    const done = time > 0 ? Math.min(1, (performance.now() - start) / time) : 1;
    // Slower at the start and the end
    const part = done * done * (3 - 2 * done);
    viewer.setAngles(from[0] + (yaw - from[0]) * part, from[1] + (pitch - from[1]) * part,
      part < 1 ? (part - before) / (1 - before) : 1);
    before = part;
    if (done < 1) change(step);
    else turn = undefined;
  };
  change(step);
}

/// Stops the turn that is going on, as something else moves the camera.
export function stopTurn() {
  turn = undefined;
}
closed.on(stopTurn);

const updateCube = createViewCube(element("view-cube"), {
  turnTo,
  orbit: (dx, dy) => {
    turn = undefined;
    change((viewer) => viewer.orbit(-dx, dy));
  },
});
willDraw.on((viewer) => updateCube(viewer.angles()));

/// Turns the camera so that a vector points to it. With a point, that stays in view.
export function lookAlong(vector, point) {
  change((viewer) => {
    if (point) viewer.turnAround(...point);
    const angles = viewer.anglesToward(...vector);
    if (angles) turnTo(...angles);
  });
}

const pivot = createPivot(element("pivot"));
// The drag that turns the view, with what it is about to turn by until it is known around which point
export let dragging;

/// Starts to turn the view around what is at a point of the window. Without anything there, the view turns around its
/// middle.
export async function startTurning(x, y) {
  const current = { yaw: 0, pitch: 0 };
  dragging = current;
  const box = canvas.getBoundingClientRect();
  // The point has to be found in the image that is turned
  while (busy || changes.length > 0) await new Promise(requestAnimationFrame);
  if (hasScene()) {
    await takeView();
    try {
      current.point = await viewer.pickPosition((x - box.left) / box.width, (y - box.top) / box.height);
    } catch {
      // It still turns around the middle, and drawing reports what is wrong
    } finally {
      releaseView();
    }
  }
  current.isReady = true;
  // It can be over already
  if (dragging === current) pivot.show(current.point);
  turnBy(current, 0, 0);
}

export function turnBy(drag, yaw, pitch) {
  drag.yaw += yaw;
  drag.pitch += pitch;
  if (!drag.isReady || (drag.yaw === 0 && drag.pitch === 0)) return;
  const angles = [drag.yaw, drag.pitch];
  drag.yaw = 0;
  drag.pitch = 0;
  change((viewer) => {
    if (drag.point) viewer.orbitAround(...drag.point, ...angles);
    else viewer.orbit(...angles);
  });
}

export function stopTurning() {
  if (!dragging) return;
  dragging = undefined;
  pivot.show(undefined);
}
drawn.on((viewer) => pivot.update(viewer));
