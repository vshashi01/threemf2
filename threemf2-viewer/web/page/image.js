// Saving the view as an image.

import { canvas, download, element } from "./dom.js";
import { baseName, shownName } from "./file.js";
import { CLOSE, RELOAD, messageText, showMessage } from "./message.js";
import { ruler } from "./tools.js";
import {
  SMOOTHING, applyChanges, change, expectSlowImage, finished, hasScene, isLost, releaseView, takeView, viewer,
} from "./view.js";

// Larger images are not possible on every graphics card
const MAX_IMAGE = 8192;

/// Returns the size of an image that is larger than the view by a factor, as far as possible.
function imageSize(factor) {
  const pixels = window.devicePixelRatio * factor;
  const [width, height] = [canvas.clientWidth * pixels, canvas.clientHeight * pixels];
  const fit = Math.min(1, MAX_IMAGE / Math.max(width, height));
  return [width, height].map((size) => Math.max(1, Math.round(size * fit)));
}

/// Draws the view in the given size and returns it as a PNG file, with the ruler over it.
async function drawImage([width, height]) {
  applyChanges();
  const image = document.createElement("canvas");
  [image.width, image.height] = [width, height];
  const context = image.getContext("2d");
  [canvas.width, canvas.height] = [width, height];
  viewer.setSmoothing(SMOOTHING);
  let hasMore = true;
  for (let pass = 0; hasMore; pass++) {
    hasMore = viewer.renderPass(pass);
    // The canvas only keeps its image until the browser shows it
    if (!hasMore) context.drawImage(canvas, 0, 0);
    await finished();
  }
  if (!(await viewer.checkMemory())) {
    throw new Error("the graphics memory is not enough for this size. Choose a smaller one");
  }
  ruler.paint(context, viewer);
  const file = await new Promise((resolve) => image.toBlob(resolve, "image/png"));
  if (!file) throw new Error("the browser cannot create an image of this size. Choose a smaller one");
  return file;
}

async function saveImage(factor) {
  await takeView();
  if (isLost || !hasScene()) {
    releaseView();
    return;
  }
  const notice = "Saving the image…";
  showMessage(notice);
  try {
    download(await drawImage(imageSize(factor)), `${baseName(shownName)}.png`);
    if (messageText() === notice) showMessage("");
  } catch (error) {
    showMessage(`Saving the image failed: ${error.message ?? error}`, true, isLost ? RELOAD : CLOSE);
  }
  releaseView();
  // Freeing the large image takes time, which says nothing about the next ones
  expectSlowImage();
  // Back to the size of the view
  change(() => {});
}

element("save-menu").addEventListener("beforetoggle", () => {
  for (const button of element("save-menu").querySelectorAll("button")) {
    button.textContent = imageSize(Number(button.value)).join(" × ");
  }
});
element("save-menu").addEventListener("click", ({ target }) => {
  if (target.matches("button")) saveImage(Number(target.value));
});
