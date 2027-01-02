// The page of the viewer. Each module in `page/` has one topic, and this starts them.

import "./page/camera.js";
import "./page/details.js";
import "./page/display.js";
import { element } from "./page/dom.js";
import "./page/graph-edits.js";
import "./page/help.js";
import "./page/image.js";
import "./page/import.js";
import "./page/input.js";
import "./page/items.js";
import "./page/menu.js";
import { RELOAD, showMessage } from "./page/message.js";
import "./page/moving.js";
import { listDemos, openLink } from "./page/open.js";
import "./page/problems.js";
import "./page/resource-panel.js";
import "./page/saving.js";
import "./page/section.js";
import "./page/settings.js";
import "./page/toolbar.js";
import "./page/tree.js";
import { startView, viewer } from "./page/view.js";
import { loadWasm } from "./page/wasm.js";
import { version } from "./pkg/threemf2_viewer.js";

/// Tells why nothing can be drawn in this browser, or nothing if it can.
async function findGpuProblem() {
  if (!window.isSecureContext) {
    return "Browsers only allow WebGPU on pages opened over HTTPS or from localhost. Open this page that way to use the viewer.";
  }
  if (!navigator.gpu) {
    return "This browser does not support WebGPU, which the viewer needs. Use a current version of Chrome, Edge, Firefox or Safari.";
  }
  if (!(await navigator.gpu.requestAdapter().catch(() => null))) {
    return "This browser supports WebGPU, but found no graphics card it can use. Check that hardware acceleration is on in its settings, and that the graphics driver is up to date.";
  }
  return undefined;
}

/// Turns off everything that needs the viewer. Only the message can still be used.
function disablePage() {
  for (const part of document.querySelectorAll("header > :not(#about-button, #controls-button), #tree-panel, #settings, #graph, #canvas")) part.inert = true;
}

// First, as the rest does not have to be downloaded without it
const gpuProblem = await findGpuProblem();
try {
  if (gpuProblem) throw new Error(gpuProblem);
  await loadWasm();
  element("about-version").textContent = `Version ${version()}`;
  element("about-version").hidden = false;
  await startView();

  // The viewer also works without them
  listDemos().catch((error) => console.warn("The demo files cannot be listed.", error));

  // For links to a file on the same server: ?file=path/to/model.3mf
  const link = new URLSearchParams(location.search).get("file");
  if (link) await openLink(link, link.split("/").pop());
} catch (error) {
  if (!viewer) disablePage();
  showMessage(`The viewer cannot start. ${error.message ?? error}`, true, viewer || gpuProblem ? undefined : RELOAD);
}
