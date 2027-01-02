// The 3D view: when it is drawn, and how sharp. Everything that changes it goes through `change`.

import { Viewer } from "../pkg/threemf2_viewer.js";
import { canvas } from "./dom.js";
import { createEvent } from "./events.js";
import { CLOSE, RELOAD, messageText, showMessage } from "./message.js";

// How many samples smooth a pixel in both directions, once nothing moves anymore
export const SMOOTHING = 3;
// While something moves, the image gets coarser until it can be drawn in this time
const FRAME_TIME = 25;
const SETTLE_TIME = 150;
// How often to check whether the GPU is done, as Firefox does it too rarely
const CHECK_TIME = 4;
// The browser prepares shaders when something is drawn with them for the first time. If an image takes
// longer than this, the page says so
const NOTICE_TIME = 700;
const NOTICE = "Preparing the view…";
// If the graphics memory is full, the image gets fewer pixels, down to this scale
const MIN_LIMIT = 0.2;

export let viewer;
// The viewer cannot be used while it loads or draws. Changes are kept until it is ready
export let busy = true;
export let changes = [];
let scale = 1;
// The largest scale that the graphics memory was enough for
let limit = 1;
let lastChange = 0;
let isSmooth = true;
// The next pass of the smooth image. Each makes it smoother, and movements can start in between
let pass = 0;
// How many of them to draw at once. It grows while they take less than `FRAME_TIME`
let passCount = 1;
// The first image of a scene takes longer, as the browser prepares the shaders for it
let isFirst = true;
// Nothing can be drawn anymore once the browser took the GPU away
export let isLost = false;

/// Before something is drawn, with the changes made already, and after it. Both get the viewer.
export const willDraw = createEvent();
export const drawn = createEvent();

/// Changes something in the view, and draws it again.
export function change(apply) {
  changes.push(apply);
  lastChange = performance.now();
  isSmooth = false;
  pass = 0;
  passCount = 1;
}

export function resize(scale) {
  const pixels = window.devicePixelRatio * scale;
  const width = Math.max(1, Math.round(canvas.clientWidth * pixels));
  const height = Math.max(1, Math.round(canvas.clientHeight * pixels));
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
}

/// Fails if the browser took the GPU away, for example after a crash of its driver.
function checkGpu() {
  const reason = viewer.lostReason();
  if (reason === undefined) return;
  isLost = true;
  throw new Error(reason || "the browser stopped the GPU");
}

/// Draws with fewer pixels if there was not enough graphics memory, as the image can be empty then.
async function checkMemory() {
  if (await viewer.checkMemory()) return;
  if (limit <= MIN_LIMIT) {
    isSmooth = true;
    throw new Error("the graphics memory is full. Close other programs or tabs, or open a smaller file");
  }
  limit = Math.max(MIN_LIMIT, limit / 2);
  isSmooth = false;
  pass = 0;
  passCount = 1;
  showMessage("The graphics memory is full, so the image is less sharp.", false, CLOSE);
}

/// Waits until the GPU is done with everything drawn so far.
export async function finished() {
  let isDone = false;
  const done = viewer.finished().then(() => (isDone = true));
  while (!isDone) {
    await Promise.race([done, new Promise((resolve) => setTimeout(resolve, CHECK_TIME))]);
    checkGpu();
    if (!isDone) viewer.checkFinished();
  }
}

async function draw() {
  const settled = performance.now() - lastChange > SETTLE_TIME;
  if (!busy && (changes.length > 0 || (settled && !isSmooth))) {
    busy = true;
    const notice = setTimeout(() => {
      if (messageText() === "") showMessage(NOTICE);
    }, NOTICE_TIME);
    try {
      const start = performance.now();
      const smooth = settled && changes.length === 0;
      changes.splice(0).forEach((apply) => apply(viewer));
      willDraw.emit(viewer);
      resize(Math.min(limit, smooth ? 1 : scale));
      viewer.setSmoothing(smooth ? SMOOTHING : 1);
      if (smooth) {
        for (let i = 0; i < passCount && !isSmooth; i++) {
          isSmooth = !viewer.renderPass(pass);
          pass += 1;
        }
      } else {
        viewer.render();
      }
      drawn.emit(viewer);
      await finished();
      if (messageText() === NOTICE) showMessage("");
      await checkMemory();
      const time = performance.now() - start;
      if (isFirst) {
        isFirst = false;
      } else if (smooth) {
        passCount = time < FRAME_TIME ? 2 * passCount : 1;
      } else {
        // The time grows with the number of pixels
        const factor = Math.sqrt(FRAME_TIME / Math.max(time, 1));
        scale = Math.min(1, Math.max(0.2, scale * Math.min(1.1, factor)));
      }
    } catch (error) {
      showMessage(`Drawing failed: ${error.message ?? error}`, true, isLost ? RELOAD : CLOSE);
    }
    clearTimeout(notice);
    busy = false;
  }
  if (!isLost) requestAnimationFrame(draw);
}

/// Starts to draw in the canvas.
export async function startView() {
  resize(1);
  viewer = await Viewer.create(canvas);
  busy = false;
  requestAnimationFrame(draw);
}

export const hasScene = () => canvas.classList.contains("shown");

/// Waits until nobody uses the viewer, and keeps others from using it until `releaseView` is called.
export async function takeView() {
  while (busy) await new Promise(requestAnimationFrame);
  busy = true;
}

export function releaseView() {
  busy = false;
}

/// Runs a function that looks for something in the view, once the view is ready. Returns what it does, or nothing if it
/// fails.
export async function pick(find) {
  await takeView();
  try {
    return await find();
  } catch (error) {
    showMessage(`Selecting failed: ${error.message ?? error}`, true);
  } finally {
    releaseView();
  }
}

/// Returns a point of the window as fractions of the size of the canvas, from its top left corner.
export function toPlace(x, y) {
  const box = canvas.getBoundingClientRect();
  return [(x - box.left) / box.width, (y - box.top) / box.height];
}

/// Returns a point as fractions of the height of the canvas, from its middle.
export function fromMiddle(x, y) {
  const box = canvas.getBoundingClientRect();
  return [
    (x - box.left - box.width / 2) / box.height,
    (box.top + box.height / 2 - y) / box.height,
  ];
}

/// Draws as sharp as possible again, for something that may need less memory or time.
export function resetSharpness() {
  limit = 1;
  scale = 1;
}

/// Keeps the time of the next image from counting, as it takes longer than those after it.
export function expectSlowImage() {
  isFirst = true;
}

/// Makes the changes now, for images that are not for the page.
export function applyChanges() {
  changes.splice(0).forEach((apply) => apply(viewer));
}

/// Shows nothing, as before the first file.
export function resetView() {
  changes = [];
  viewer.reset();
  canvas.classList.add("outdated");
  canvas.classList.remove("shown");
}

new ResizeObserver(() => change(() => {})).observe(canvas);
