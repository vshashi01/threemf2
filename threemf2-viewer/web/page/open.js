// Opening files from the disk, links and demos, and starting without one.

import { FileLoader } from "../loader.js";
import { emptyFile } from "../pkg/threemf2_viewer.js";
import { element, recall, remember } from "./dom.js";
import { closeFile, load, showWithoutFile, shownName, source } from "./file.js";
import { graphView } from "./graph.js";
import { mayClose } from "./history.js";
import { CLOSE, showMessage } from "./message.js";
import { addResources, needsUnit, resources, useImage, useObject } from "./resource-panel.js";
import { preferences } from "./settings.js";
import { isLost, viewer } from "./view.js";
import { wasmModule } from "./wasm.js";

/// Whether the next file is read with the fast reader.
const isFast = () => element("fast-read").checked;
element("fast-read").checked = recall("fast-read") === "on";
element("fast-read").addEventListener("change", ({ target }) => remember("fast-read", target.checked ? "on" : ""));

const createLoader = (file) => new FileLoader(file, wasmModule, isFast());

// The latest download, which is the only one that is still opened when it is there
let latestLink;

/// Closes the file, unless the user wants to save it first.
async function clear() {
  if (isLost || !shownName || !mayClose()) return;
  latestLink = undefined;
  await closeFile();
  // Reloading the page would open the file of the link again
  if (!shownName) history.replaceState(null, "", location.pathname);
}
element("clear").addEventListener("click", clear);

/// Starts with an empty build.
element("new-project").addEventListener("click", () => {
  if (!viewer || !mayClose()) return;
  latestLink = undefined;
  const project = createLoader(new Blob([emptyFile(preferences.unit || "millimeter")]));
  project.isProject = true;
  load("New project.threemf2proj", project, ["build"]);
});

function openFile(file) {
  if (needsUnit(file)) {
    const text = source ? "Drop it on the resources instead" : "Create a new project first, and add it to the resources";
    showMessage(`${file.name} is not a 3MF file. ${text}`, true, CLOSE);
    return;
  }
  if (!viewer || !mayClose()) return;
  latestLink = undefined;
  load(file.name, createLoader(file), ["build"]);
}

/// Opens a file of the server that the page is from.
export async function openLink(link, title) {
  const url = new URL(link, location.href);
  if (url.origin !== location.origin) throw new Error("only files of this server can be linked");
  if (!viewer || !mayClose()) return;
  const current = (latestLink = {});
  showMessage(`Downloading ${title}…`);
  try {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`the server answered with ${response.status}`);
    const content = await response.blob();
    if (latestLink !== current) return;
    latestLink = undefined;
    load(title, createLoader(new File([content], url.pathname.split("/").pop())), ["build"]);
  } catch (error) {
    if (latestLink === current) showMessage(`${title} cannot be downloaded: ${error.message ?? error}`, true);
  }
}

/// Lists the demo files. They are test files of the repository, which are served in `demos/`.
export async function listDemos() {
  const response = await fetch(new URL("../demos.json", import.meta.url));
  if (!response.ok) return;
  for (const { name, about, path } of await response.json()) {
    const button = document.createElement("button");
    button.type = "button";
    for (const text of [name, about]) {
      const line = document.createElement("span");
      line.textContent = text;
      button.append(line);
    }
    button.addEventListener("click", () => openLink(new URL(`../demos/${path}`, import.meta.url), name));
    element("demos-menu").append(button);
  }
  element("demos").hidden = false;
}

element("file").addEventListener("change", ({ target }) => {
  if (target.files[0]) openFile(target.files[0]);
  // The same file can be opened again
  target.value = "";
});

// A ball of a gyroid whose walls get thicker to the top. The GPU evaluates it for every pixel.
// The value never changes by more than 1 per unit, which lets it find even the thinnest edges
const GYROID = `
fn surface_value(p: vec3f) -> f32 {
    let q = p * (6.283185307 / 12.5);
    let wall = 0.15 + 0.6 * p.z / 50.0;
    return max(abs(dot(sin(q), cos(q.yzx))) - wall, length(p - 25.0) - 25.0);
}`;
element("example").addEventListener("click", () =>
  showWithoutFile("Gyroid", () => viewer.loadSurface(GYROID, [0, 0, 0], [50, 50, 50], 1)),
);

document.addEventListener("dragover", (event) => event.preventDefault());
document.addEventListener("drop", (event) => {
  event.preventDefault();
  element("tree-panel").classList.remove("receives-files");
  const object = resources.dragged();
  if (object) {
    if (object.isImage && event.target.closest("#graph-area")) useImage(object, graphView.nodeAt(event));
    else if (object.isImage) return;
    else if (event.target.closest("#graph-area")) useObject(object, false);
    else if (event.target.closest("#view-area")) useObject(object, true);
    return;
  }
  const { files } = event.dataTransfer;
  const areResources = event.target.closest("#tree-panel") || [...files].some(needsUnit);
  if (files.length > 0 && source && areResources) addResources([...files]);
  else if (files[0]) openFile(files[0]);
});
document.addEventListener("dragover", ({ target, dataTransfer }) => {
  const isOver = Boolean(source) && dataTransfer.types.includes("Files") && target.closest?.("#tree-panel");
  element("tree-panel").classList.toggle("receives-files", Boolean(isOver));
});
document.addEventListener("dragleave", ({ relatedTarget }) => {
  if (!relatedTarget) element("tree-panel").classList.remove("receives-files");
});
