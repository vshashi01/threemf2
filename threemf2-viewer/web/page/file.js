// The file that is open: reading it, changing it, and showing one of its modes. The worker behind `source` has the file,
// and this is the only module that knows which one it is and which of its changes are shown.

import { canvas, element } from "./dom.js";
import { createEvent } from "./events.js";
import { CLOSE, RELOAD, showMessage } from "./message.js";
import {
  busy, change, expectSlowImage, finished, hasScene, isLost, releaseView, resetSharpness, resetView, resize, takeView,
  viewer,
} from "./view.js";

// The error of the viewer if there is no shape in what should be shown
const EMPTY = "there is nothing to show";
const START = "Open a 3MF file or a demo file, drop one here, or start a new project.";

// The kinds of files that can be saved
export const PROJECT = { extension: ".threemf2proj", type: "application/x-threemf2-project", about: "3MF project", title: "Save project as" };
export const FILE = { extension: ".3mf", type: "model/3mf", about: "3MF file", title: "Save as 3MF" };

// The file that is shown. Its other modes are prepared from it
export let source;
// What is prepared in the background, with a function to cancel it
export let loading;
// Whether something that was prepared is about to be shown
export let isShowing = false;
// The name of the file that is shown, for saved images
export let shownName = "";
// What the lists were set to for what is shown
export let shownChoice = ["build", ""];
// The object of a resource that the mode "resource" is for
export let preview;
// What a file has besides the build
const NO_FILE = {
  unit: "millimeter",
  objects: [],
  hasSlices: false,
  hasToolpaths: false,
  problems: [],
  graph: { nodes: [], links: [] },
  resources: [],
};
// How often a file was changed, and how often it was when what is shown was read
export let changeCount = 0;
export let shownCount = 0;
// Those of the whole file, while others belong to what is shown of it
let fileProblems = [];
// The graph of the file that is shown
let shownGraph = NO_FILE.graph;
// What the next update does to the items: `removed` has their old positions, and `added` is the number of new ones
export let itemChange;
// Whether the view is about to be updated
export let isRefreshing = false;

/// After a file was read, or read again after a change, with its summary and whether it is another file.
export const summarized = createEvent();
/// After something else or a new version is shown, with `{ keepsView, problems }`.
export const shown = createEvent();
/// After a change was made or refused.
export const edited = createEvent();
/// After a change that is only about the resources, with their list.
export const resourcesChanged = createEvent();
/// After the file was closed.
export const closed = createEvent();

export const objectKey = ({ part, id }) => `${part ?? ""}#${id}`;

/// Returns the name of a file without its extension.
export const baseName = (name) => name.replace(/\.(3mf|threemf2proj)$/i, "");

/// Prepares something of a file in the background, and shows it. The last one stays usable until then. With `isUpdate`,
/// this is a changed version of what is shown, and the view stays as it is. Returns whether it worked.
export async function load(name, from, [method, ...values], isUpdate = false) {
  const isNew = from !== source;
  // Another file does not have to be read to its end, but this one is needed again
  if (loading?.source === source) loading?.end();
  else loading?.cancel();

  const start = performance.now();
  let step = isUpdate ? "Updating" : isNew ? "Reading" : "Preparing";
  const update = () => {
    const seconds = Math.floor((performance.now() - start) / 1000);
    const time = seconds > 1 ? ` ${seconds} s` : "";
    showMessage(`${step} ${name}…${time}`, false, { name: "Cancel", run: task.cancel });
  };
  const task = {
    source: from,
    end() {
      clearInterval(timer);
      if (loading === task) loading = undefined;
    },
    cancel() {
      task.end();
      from.stop();
      restoreChoice();
      if (isUpdate) change((viewer) => viewer.endDrag());
      if (isUpdate) showMessage("The last change is not shown.", false, { name: "Update", run: refresh });
      else showMessage(hasScene() ? "" : START);
    },
  };
  loading = task;
  const timer = setInterval(update, 1000);
  // Most updates are done before anyone could read it
  if (!isUpdate) update();
  if (isNew) element("mode").disabled = element("object").disabled = true;

  let count;
  let summary;
  let content;
  let failure;
  // Its position in the list can change with the file
  const shownObject = !isNew && method === "object" ? shownGraph.nodes.find((node) => node.object === values[0]) : undefined;
  try {
    await from.idle();
    if (loading !== task) return false;
    // Those that are made after this are not in it
    count = changeCount;
    if (isNew) {
      summary = await from.open();
      step = "Preparing";
      if (loading === task) update();
    } else if (count !== shownCount) {
      summary = await from.summary();
      if (shownObject) {
        const key = objectKey(shownObject);
        const object = summary.graph.nodes.find((node) => node.kind === "object" && objectKey(node) === key);
        [method, values] = object ? ["object", [object.object]] : ["build", []];
        summary.choice = object ? ["objects", object.object] : ["build", 0];
      } else if (method === "resource" && !summary.resources.some(({ id }) => id === values[0])) {
        [method, values] = ["build", []];
        summary.choice = ["build", 0];
      }
      // Something else is somewhere else
      if (summary.choice?.[0] === "build") isUpdate = false;
    }
    content = await from.call(method, ...values);
  } catch (error) {
    failure = error;
  }
  // Something else was chosen in the meantime
  if (loading !== task) return false;
  task.end();

  if (isNew && !summary) {
    from.stop();
    restoreChoice();
    showMessage(`${name}: ${failure.message}`, true, hasScene() ? CLOSE : undefined);
    return false;
  }
  if (isNew) {
    source?.stop();
    source = from;
    count = changeCount;
  }
  if (summary) shownCount = count;
  const showContent = () => {
    // A file can have objects to look at even if its build cannot be shown
    if (failure) throw failure;
    return viewer[isUpdate ? "update" : "show"](content.description, content.words);
  };
  await show(name, showContent, { summary, isNew, isUpdate, problems: content?.problems });
  return !failure;
}

/// Shows something that is not from a file, with a function that returns a promise.
export function showWithoutFile(name, showContent) {
  loading?.cancel();
  source?.stop();
  source = undefined;
  return show(name, showContent, { summary: NO_FILE, isNew: true });
}

/// Closes the file, so that the page looks as it did before the first one. The settings stay.
export async function closeFile() {
  loading?.cancel();
  // Something may be about to be shown
  while (busy || isShowing) await new Promise(requestAnimationFrame);
  // Another file was opened in the meantime
  if (loading) return;
  source?.stop();
  source = undefined;
  shownCount = changeCount;
  shownName = "";
  fileProblems = [];
  resetView();
  closed.emit();
  listObjects(NO_FILE, true);
  shownChoice = ["build", ""];
  restoreChoice();
  document.body.classList.remove("shows-object", "has-file");
  tellSummary(NO_FILE, true);
  shown.emit({ keepsView: false, problems: [] });
  element("edit-error").textContent = "";
  element("save").disabled = true;
  showMessage(START);
}

function tellSummary(summary, isNew) {
  shownGraph = summary.graph;
  summarized.emit(summary, isNew);
}

/// Whether a single object is shown, and not at its places in the build.
export const showsObject = () => ["objects", "resource"].includes(element("mode").value);

/// Sets the lists back to what is shown.
function restoreChoice() {
  const list = element("object");
  element("mode").value = shownChoice[0];
  if (shownChoice[0] === "resource") preview = shownChoice[1];
  else list.value = shownChoice[1];
  list.hidden = shownChoice[0] !== "objects";
  list.disabled = false;
  element("mode").disabled = list.options.length === 0;
}

/// Shows something with a function that returns a promise. `summary` tells what a new or changed file has.
async function show(name, showContent, { summary, isNew = false, isUpdate = false, problems = [] }) {
  isShowing = true;
  await takeView();
  if (isLost) {
    isShowing = false;
    releaseView();
    return;
  }
  // Without a view, there is nothing to keep
  const keepsView = isUpdate && hasScene();
  if (!isUpdate) {
    showMessage(`Showing ${name}…`);
    // Lets the browser show the message first
    await new Promise((resolve) => setTimeout(resolve, 30));
    resetSharpness();
  }
  try {
    if (!keepsView) resize(1);
    await showContent();
    if (!keepsView) {
      // The first image can take a while. The message stays until then
      if (isNew) viewer.clearSection();
      viewer.render();
      await finished();
      expectSlowImage();
    }
    showMessage("");
    canvas.classList.remove("outdated");
    canvas.classList.add("shown");
  } catch (error) {
    // The canvas still has what was shown before
    canvas.classList.add("outdated");
    canvas.classList.remove("shown");
    viewer.clear();
    if (error.message === EMPTY && element("mode").value === "build") {
      showMessage("The build is empty. Add objects from Resources, import them from a 3MF file, or link some to the build in the Nodes view.", false, {
        name: "Import",
        run: () => element("import-file").click(),
      });
    } else {
      showMessage(`${name}: ${error.message ?? error}`, true, isLost ? RELOAD : undefined);
    }
  }
  if (isNew) shownName = name;
  if (summary) {
    fileProblems = summary.problems;
    listObjects(summary, isNew);
    tellSummary(summary, isNew);
  }
  element("save").disabled = !hasScene();
  shownChoice = [element("mode").value, element("mode").value === "resource" ? preview : element("object").value];
  restoreChoice();
  document.body.classList.toggle("has-file", Boolean(source) || hasScene());
  document.body.classList.toggle("shows-object", showsObject());
  shown.emit({ keepsView, problems: [...fileProblems, ...problems] });
  if (!keepsView) {
    // The tree leaves less space than there was before
    resize(1);
    viewer.fit();
  }
  releaseView();
  isShowing = false;
  change(() => {});
}

/// Changes the file with a function, and then the view. Returns the result, or nothing if it was refused. Without
/// `isVisible`, only the resources change, and nothing has to be prepared again.
export async function edit(apply, isVisible = true) {
  const from = source;
  if (!from) return;
  element("edit-error").textContent = "";
  let result;
  try {
    result = await apply(from);
    const others = isVisible ? undefined : await from.call("resources");
    if (source !== from) return;
    if (others && changeCount === shownCount && !loading && !isShowing) {
      shownCount += 1;
      resourcesChanged.emit(others);
    }
    changeCount += 1;
  } catch (error) {
    if (source !== from) return;
    if (isVisible) {
      const text = `Not changed: ${error.message ?? error}`;
      element("edit-error").textContent = text;
      // Otherwise it is only in the Nodes view
      if (element("graph").hidden) showMessage(text, true, CLOSE);
    }
  }
  edited.emit();
  if (changeCount !== shownCount) refresh();
  return result;
}

/// Shows the file with its last changes. Those made in the meantime are shown together.
async function refresh() {
  if (isRefreshing) return;
  isRefreshing = true;
  try {
    do {
      // Something else that was chosen comes first, and may have the changes already
      while (loading || busy) await new Promise((resolve) => setTimeout(resolve, 20));
    } while (changeCount !== shownCount && (await load(shownName, source, requestFor(...shownChoice), true)));
  } finally {
    isRefreshing = false;
    // Also if there was no tree to use it for
    itemChange = undefined;
  }
}

/// Tells what the next update does to the items of the build, so that the tree can follow them.
export function expectItems(change) {
  itemChange = change;
}

/// Returns what was expected, which is only for one update.
export function takeItemChange() {
  const change = itemChange;
  itemChange = undefined;
  return change;
}

/// Whether the last change is shown, so that positions in what is shown are right.
export const isUpToDate = () => changeCount === shownCount;

/// For changes of which only a part was made before something went wrong.
export function countChange() {
  changeCount += 1;
}

/// Uses the name that the file was saved under.
export function renameFile(name) {
  shownName = name;
}

/// Offers the modes that the file has something for. A new one starts with the build.
function listObjects(summary, isNew) {
  const { objects } = summary;
  const chosen = element("object").value;
  element("object").replaceChildren(...objects.map((name, index) => new Option(name, index)));
  if (isNew) {
    element("object").hidden = true;
    element("mode").value = "build";
  } else {
    element("object").value = Math.min(chosen, objects.length - 1);
    if (summary.choice) [element("mode").value, element("object").value] = summary.choice;
  }
  element("mode").disabled = objects.length === 0;
  const isMissing = { slices: !summary.hasSlices, toolpaths: !summary.hasToolpaths };
  for (const option of element("mode").options) option.disabled = isMissing[option.value] ?? false;
}

/// Returns the method of the `Loader` for a mode, and its values.
function requestFor(mode, object) {
  if (mode === "objects") return ["object", Number(object)];
  if (mode === "resource") return ["resource", object.id, object.index];
  return [mode];
}

/// Shows what is chosen in the toolbar.
export function showChoice() {
  const list = element("object");
  const mode = element("mode").value;
  list.hidden = mode !== "objects";
  const names = { build: "the build", slices: "the slices", toolpaths: "the toolpaths" };
  if (mode === "resource") return load(preview.name, source, requestFor(mode, preview));
  return load(names[mode] ?? list.selectedOptions[0].text, source, requestFor(mode, list.value));
}

export function showBuild() {
  element("mode").value = "build";
  showChoice();
}

/// Shows an object of a resource on its own.
export function showResource(object) {
  preview = object;
  element("mode").value = "resource";
  showChoice();
}

element("mode").addEventListener("change", showChoice);
element("object").addEventListener("change", showChoice);
