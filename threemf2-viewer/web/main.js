import init, { Viewer, emptyFile, version } from "./pkg/threemf2_viewer.js";
import { createGizmo, describeDrag } from "./gizmo.js";
import { createGraphView } from "./graph-view.js";
import { createIndicator } from "./indicator.js";
import { createPivot } from "./pivot.js";
import { FileLoader, STOPPED } from "./loader.js";
import { onLongTouch, TOUCH_SLOP } from "./long-touch.js";
import { createNodeFields, describeEdit, PAGE_SIZE } from "./node-fields.js";
import { createResources, usesOf } from "./resources.js";
import { createRuler } from "./ruler.js";
import { createScaleRuler } from "./scale-ruler.js";
import { createUnit } from "./units.js";
import { createViewCube } from "./view-cube.js";

const element = (id) => document.getElementById(id);
const canvas = element("canvas");

// How many samples smooth a pixel in both directions, once nothing moves anymore
const SMOOTHING = 3;
// While something moves, the image gets coarser until it can be drawn in this time
const FRAME_TIME = 25;
const SETTLE_TIME = 150;
// How often to check whether the GPU is done, as Firefox does it too rarely
const CHECK_TIME = 4;
// How long the camera takes to turn to what was clicked on the cube
const TURN_TIME = 300;
// The browser prepares shaders when something is drawn with them for the first time. If an image takes
// longer than this, the page says so
const NOTICE_TIME = 700;
const NOTICE = "Preparing the view…";
// If the graphics memory is full, the image gets fewer pixels, down to this scale
const MIN_LIMIT = 0.2;
// The error of the viewer if there is no shape in what should be shown
const EMPTY = "there is nothing to show";
const START = "Open a 3MF file or a demo file, drop one here, or start a new project.";

let viewer;
// The viewer cannot be used while it loads or draws. Changes are kept until it is ready
let busy = true;
let changes = [];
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
let isLost = false;

/// Shows a text over the view, with a button if there is an `action` of `{ name, run }`.
function showMessage(text, isError = false, action = undefined) {
  const button = element("message-action");
  // Only what changes is touched, as the button may be about to be clicked
  if (messageText() !== text) element("message-text").textContent = text;
  element("message").classList.toggle("error", isError);
  button.hidden = !action;
  if (action && button.textContent !== action.name) button.textContent = action.name;
  button.onclick = action?.run;
}

const messageText = () => element("message-text").textContent;

const RELOAD = { name: "Reload the page", run: () => location.reload() };
const CLOSE = { name: "Close", run: () => showMessage("") };
const SHOW_NODES = {
  name: "Show the nodes",
  run: () => {
    showMessage("");
    if (element("graph").hidden) element("graph-toggle").click();
  },
};

/// Changes something in the view, and draws it again.
function change(apply) {
  changes.push(apply);
  lastChange = performance.now();
  isSmooth = false;
  pass = 0;
  passCount = 1;
}

function resize(scale) {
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
async function finished() {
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
      updateCube(viewer.angles());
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
      ruler.update(viewer, unit);
      indicator.update(viewer);
      pivot.update(viewer);
      updateGizmo();
      const isPerspective = element("perspective").checked;
      scaleRuler.update(viewer.visibleHeight() / unit.size, canvas.clientHeight, unit.symbol, isPerspective);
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

// ---- Files

let wasmModule;
// The file that is shown. Its other modes are prepared from it
let source;
// What is prepared in the background, with a function to cancel it
let loading;
// Whether something that was prepared is about to be shown
let isShowing = false;
// The name of the file that is shown, for saved images
let shownName = "";
// What the lists were set to for what is shown
let shownChoice = ["build", ""];
// The object of a resource that the mode "resource" is for
let preview;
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
let changeCount = 0;
let shownCount = 0;
// Those of the whole file, while others belong to what is shown of it
let fileProblems = [];

/// Prepares something of a file in the background, and shows it. The last one stays usable until then. With `isUpdate`,
/// this is a changed version of what is shown, and the view stays as it is. Returns whether it worked.
async function load(name, from, [method, ...values], isUpdate = false) {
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
  const shownObject = !isNew && method === "object" ? graphView.nodes().find((node) => node.object === values[0]) : undefined;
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

/// Closes the file, so that the page looks as it did before the first one. The settings stay.
async function clear() {
  if (isLost || !shownName) return;
  if (!mayClose()) return;
  latestLink = undefined;
  loading?.cancel();
  // Something may be about to be shown
  while (busy || isShowing) await new Promise(requestAnimationFrame);
  // Another file was opened in the meantime
  if (loading) return;
  source?.stop();
  source = undefined;
  adoptSettings();
  shownCount = changeCount;
  shownName = "";
  fileProblems = [];
  changes = [];
  turn = undefined;
  viewer.reset();
  canvas.classList.add("outdated");
  canvas.classList.remove("shown");

  setTool(undefined);
  setAddsAlways(false);
  resetSection();
  element("only-selected").checked = false;
  setFileUnit(NO_FILE.unit);
  listObjects(NO_FILE, true);
  shownChoice = ["build", ""];
  restoreChoice();
  document.body.classList.remove("shows-object", "has-file");
  showPreview();
  resources.show([], { isNew: true });
  showTree(false);
  showLayers(false);
  showProblems([]);
  showGraph(NO_FILE.graph, true);
  element("edit-error").textContent = "";
  element("save").disabled = true;
  updateHistory();
  document.title = "3MF viewer";
  // Reloading the page would open the file of the link again
  history.replaceState(null, "", location.pathname);
  showMessage(START);
}
element("clear").addEventListener("click", clear);

/// Starts with an empty build.
element("new-project").addEventListener("click", () => {
  if (!viewer || !mayClose()) return;
  latestLink = undefined;
  const project = new FileLoader(new Blob([emptyFile(preferences.unit || "millimeter")]), wasmModule, isFast());
  project.isProject = true;
  load("New project.threemf2proj", project, ["build"]);
});

/// Whether a single object is shown, and not at its places in the build.
const showsObject = () => ["objects", "resource"].includes(element("mode").value);

const hasScene = () => canvas.classList.contains("shown");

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
  while (busy) await new Promise(requestAnimationFrame);
  if (isLost) {
    isShowing = false;
    return;
  }
  busy = true;
  // Without a view, there is nothing to keep
  const keepsView = isUpdate && hasScene();
  if (!isUpdate) {
    showMessage(`Showing ${name}…`);
    // Lets the browser show the message first
    await new Promise((resolve) => setTimeout(resolve, 30));
    limit = 1;
  }
  try {
    if (!keepsView) resize(1);
    await showContent();
    if (keepsView) {
      if (sectionNormal) setSectionPosition(viewer.sectionPosition() ?? sectionPosition);
    } else {
      // The first image can take a while. The message stays until then
      if (isNew) viewer.clearSection();
      viewer.render();
      await finished();
      if (isNew) resetSection();
      scale = 1;
      isFirst = true;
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
  if (isNew) {
    shownName = name;
    document.title = `${name} – 3MF viewer`;
  }
  if (summary) {
    fileProblems = summary.problems;
    if (isNew) adoptSettings(summary.settings);
    setFileUnit(summary.unit);
    listObjects(summary, isNew);
    showResources(summary.resources, isNew);
    showGraph(summary.graph, isNew);
    updateHistory();
  }
  element("save").disabled = !hasScene();
  shownChoice = [element("mode").value, element("mode").value === "resource" ? preview : element("object").value];
  restoreChoice();
  document.body.classList.toggle("has-file", Boolean(source) || hasScene());
  document.body.classList.toggle("shows-object", showsObject());
  showPreview();
  showTree(keepsView);
  showLayers(keepsView);
  showProblems([...fileProblems, ...problems]);
  // The points were on something else
  ruler.clear();
  indicator.clear();
  if (layerHeights.length > 0) setTool(undefined);
  if (!keepsView) {
    // The tree leaves less space than there was before
    resize(1);
    viewer.fit();
  }
  busy = false;
  isShowing = false;
  change(() => {});
}

/// Lists what is ignored or shown differently than the file intends.
function showProblems(problems) {
  const list = element("problems");
  const texts = JSON.stringify(problems);
  if (list.dataset.texts === texts) return;
  list.dataset.texts = texts;
  list.hidden = problems.length === 0;
  list.open = false;
  const count = problems.length === 1 ? "1 problem" : `${problems.length} problems`;
  list.querySelector("summary").textContent = `${count} in this file`;
  const items = problems.map((text) => {
    const item = document.createElement("li");
    item.textContent = text;
    return item;
  });
  list.querySelector("ul").replaceChildren(...items);
}

// ---- The graph of the file

const graphView = createGraphView(element("graph-area"), {
  describePlace,
  choose: chooseInGraph,
  open: openFromGraph,
  chooseLink: chooseLinkInGraph,
  connect: connectNodes,
  reconnect: reconnectNodes,
});
// The nodes of the graph for objects, by where they are in the file
let graphObjects = new Map();
// What was searched for, and which of the results is shown
let search = { text: "", indices: [], next: 0 };
// The part and id of a new node that is chosen once it is there
let createdNode;

const objectKey = ({ part, id }) => `${part ?? ""}#${id}`;

/// Returns the node of the graph for an object in the 3D view. Those of a preview are not in the file.
const graphIndexOf = (node) => (shownChoice[0] === "resource" ? undefined : graphObjects.get(objectKey(node)));

function showGraph(graph, isNew) {
  const objects = graph.nodes.flatMap((node, index) => (node.kind === "object" ? [[objectKey(node), index]] : []));
  // The first one counts if an id is there twice
  graphObjects = new Map(objects.reverse());
  if (isNew) {
    graphView.show(graph);
    element("graph-search").value = "";
  } else {
    graphView.update(graph);
    const index = createdNode && graphView.indexOf(createdNode.part, createdNode.id);
    if (index !== undefined) graphView.mark([index], index);
    createdNode = undefined;
  }
  findInGraph();
  showGraphInfo();
}

// ---- Changes to the file

const nodeFields = createNodeFields(element("graph-fields"), {
  edit: (field, value) => {
    if (field.kind === "count") {
      setLinkCount(Number(value));
      return;
    }
    const { part, id, key, group } = field;
    const node = shownFields.index === undefined ? undefined : graphView.node(shownFields.index);
    const place = [node?.name, group].filter(Boolean).join(", ");
    const note = { text: describeEdit(field, value, unit), place };
    edit((source) => source.edit({ method: "set", values: [part, id, key, value], note }));
  },
  remove: ({ part, id, key, group }) => {
    const note = { text: "Remove a place", place: group };
    edit((source) => source.edit({ method: "removePlace", values: [part, id, key], note }));
  },
  replaceImage: () => element("image-file").click(),
  turn: showFields,
});
element("image-file").addEventListener("change", ({ target }) => {
  if (target.files[0]) replaceImage(target.files[0]);
  // The same file can be chosen again
  target.value = "";
});

const isImageNode = (node) => ["displacement image", "texture"].includes(node?.description);

/// Lets the chosen displacement or texture use the image in a file.
async function replaceImage(file) {
  const index = graphView.chosen();
  const node = index === undefined ? undefined : graphView.node(index);
  if (!isImageNode(node)) return;
  const values = partAndId(index);
  const note = { text: `Image: ${file.name}`, place: node.name };
  await edit(async (source) => {
    // The history needs it again after a restart, when the file may have changed
    const copy = new Blob([await file.arrayBuffer()]);
    return source.edit({ method: "replaceImage", values: [...values, file.name, copy], note });
  });
}

// The node and page of the fields, and whether the view is about to be updated
let shownFields = { index: undefined, first: 0 };
let isRefreshing = false;

/// Shows the fields to change the chosen node, for a page that starts with the group `first`.
async function showFields(first = 0) {
  const index = element("graph").hidden ? undefined : graphView.chosen();
  const request = { index, first };
  shownFields = request;
  const link = element("graph").hidden || !source ? undefined : graphView.chosenLink();
  if (link !== undefined && ["item", "component"].includes(graphView.link(link).role)) {
    const { source: used, user, count } = graphView.link(link);
    const group = `${graphView.node(used).name} in ${graphView.node(user).name}`;
    nodeFields.show({ fields: [{ group, label: "Count", kind: "count", key: "count", value: count }], groupCount: 1 }, unit);
    return;
  }
  const node = index === undefined ? undefined : graphView.node(index);
  const isResource = node && ["build", "object", "colors", "image"].includes(node.kind);
  if (!isResource || !source) {
    nodeFields.show();
    return;
  }
  try {
    const page = await source.call("fields", node.part, node.id, first, PAGE_SIZE);
    if (isImageNode(node) && shownFields === request) {
      const link = graphView.inputs(index).find(({ role }) => role === "image");
      const path = link ? graphView.node(link.source).name : "";
      const image = { group: "", label: "Image", kind: "image", value: path.split("/").at(-1), part: node.part, id: node.id, key: "image" };
      page.fields.unshift(image);
    }
    // Something else was chosen in the meantime
    if (shownFields === request) nodeFields.show(page, unit, first);
  } catch {
    // The worker was stopped, and starts again for the next request
    if (shownFields === request) nodeFields.show();
  }
}

/// Changes the file with a function, and then the view. Returns the result, or nothing if it was refused. Without
/// `isVisible`, only the resources change, and nothing has to be prepared again.
async function edit(apply, isVisible = true) {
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
      showResources(others);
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
  updateHistory();
  // Also shows the value from before if the new one was refused
  showFields(shownFields.first);
  if (changeCount !== shownCount) refresh();
  return result;
}

const partAndId = (index) => {
  const { part, id } = graphView.node(index);
  return [part, id];
};

/// Lets a node use another one, such as an assembly an object.
function connectNodes(index, user) {
  const [node, target] = [graphView.node(index), graphView.node(user)];
  const note = { text: `Link: ${node.name}`, place: `to ${target.name}` };
  const values = [...partAndId(index), ...partAndId(user), crypto.randomUUID()];
  edit((source) => source.edit({ method: "connect", values, note }));
}

/// Lets all places of a link use another node.
function reconnectNodes(link, index) {
  const { source: old, user, role } = graphView.link(link);
  const [before, target, node] = [old, user, index].map(graphView.node);
  const note = { text: `Link: ${node.name} instead of ${before.name}`, place: `to ${target.name}` };
  const values = [...partAndId(old), ...partAndId(user), role, ...partAndId(index)];
  edit((source) => source.edit({ method: "reconnect", values, note }));
}

/// Sets how many copies the chosen link stands for.
function setLinkCount(count) {
  const { source: index, user, role, count: before } = graphView.link(graphView.chosenLink());
  if (count === before) return;
  const note = { text: `Count: ${count} instead of ${before}`, place: `${graphView.node(index).name} in ${graphView.node(user).name}` };
  const values = [...partAndId(index), ...partAndId(user), role, count, crypto.randomUUID()];
  edit((source) => source.edit({ method: "setCount", values, note }));
}

/// Deletes the chosen link, or the chosen node with all links to it.
function deleteChosen() {
  const link = graphView.chosenLink();
  if (link !== undefined) {
    if (!graphView.isChangeable(link)) return;
    const { source: index, user, role } = graphView.link(link);
    const note = { text: `Remove the link: ${graphView.node(index).name}`, place: `to ${graphView.node(user).name}` };
    const values = [...partAndId(index), ...partAndId(user), role];
    edit((source) => source.edit({ method: "disconnect", values, note }));
    return;
  }
  const index = graphView.chosen();
  if (!canDelete(index)) return;
  const { name, description } = graphView.node(index);
  const users = [...new Set(graphView.users(index).map(({ user }) => graphView.node(user).name))];
  if (users.length > 0) {
    const names = users.slice(0, 5).join(", ") + (users.length > 5 ? ` and ${users.length - 5} more` : "");
    if (!confirm(`"${name}" is used by: ${names}.\n\nDelete it, and remove it from there?`)) return;
  }
  const note = { text: `Delete ${name}`, place: description };
  edit((source) => source.edit({ method: "deleteNode", values: partAndId(index), note }));
}

/// Whether a node can be deleted. For something that is missing, this removes the links to it.
function canDelete(index) {
  const node = index === undefined ? undefined : graphView.node(index);
  return Boolean(node && node.id !== undefined && (["object", "colors", "slices", "missing"].includes(node.kind) || node.description === "texture"));
}

/// Adds a node, and chooses it. All except colors start with the chosen object.
async function createNode(kind) {
  const chosen = graphView.chosen();
  const node = chosen === undefined ? undefined : graphView.node(chosen);
  const names = { material: "New material", colors: "New color", assembly: "New assembly", boolean: "New boolean shape" };
  const note = { text: names[kind], place: ["material", "colors"].includes(kind) ? "" : `with ${node.name}` };
  const values = [kind, node?.part, node?.id, crypto.randomUUID()];
  const from = source;
  await edit(async (source) => {
    const id = await source.edit({ method: "create", values, note });
    if (source === from) createdNode = { part: node?.part, id };
  });
}

element("graph-new-menu").addEventListener("beforetoggle", ({ newState }) => {
  if (newState !== "open") return;
  const chosen = graphView.chosen();
  const node = chosen === undefined ? undefined : graphView.node(chosen);
  const isObject = node?.kind === "object";
  const isMesh = isObject && /mesh|beam lattice/.test(node.description);
  const [, , assembly, boolean] = element("graph-new-menu").querySelectorAll("button");
  assembly.disabled = !isObject;
  assembly.lastChild.textContent = isObject ? `Starts with ${node.name}` : "Choose an object first";
  boolean.disabled = !isMesh;
  boolean.lastChild.textContent = isMesh ? `Starts with ${node.name} as base and operand` : "Choose a mesh first";
});
element("graph-new-menu").addEventListener("click", ({ target }) => {
  if (target.matches("button")) createNode(target.value);
});
element("graph-delete").addEventListener("click", deleteChosen);
element("graph").addEventListener("keydown", (event) => {
  if (event.key !== "Delete" || event.target.matches("input, select")) return;
  event.preventDefault();
  deleteChosen();
});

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

// How many changes the menus list
const MAX_STEPS = 100;

/// Whether there is something to save. Projects also have settings.
const isUnsaved = () =>
  Boolean(source?.isUnsaved || (source?.savedSettings !== undefined && source.savedSettings !== settingsText()));

/// Returns the name of a file without its extension.
const baseName = (name) => name.replace(/\.(3mf|threemf2proj)$/i, "");

function updateHistory() {
  element("save-file").disabled = !isUnsaved() || isSaving;
  const [command, about] = source?.isProject
    ? ["Save project", "Saves everything that you work on, with the imported files"]
    : ["Save as", "Saves the file with your changes as 3MF"];
  element("save-file").title = `${command} (Ctrl+S)\n${about}`;
  element("save-file").ariaLabel = command;
  element("save-list").disabled = !source || isSaving;
  if (shownName) document.title = `${isUnsaved() ? "• " : ""}${shownName} – 3MF viewer`;
  element("clear").disabled = !shownName;
  element("import").disabled = !source;
  showSteps("undo", source?.undoNotes ?? [], "Undo", "Ctrl+Z");
  showSteps("redo", source?.redoNotes ?? [], "Redo", "Ctrl+Y");
}

/// Lists the changes that can be undone or made again in the menu of the button. Each one includes those above it.
function showSteps(id, notes, name, keys) {
  const menu = element(`${id}-menu`);
  element(id).disabled = element(`${id}-list`).disabled = notes.length === 0;
  element(id).title = `${name} (${keys})\n${notes.length > 0 ? notes[0].text : `Nothing to ${id}`}`;
  if (notes.length === 0 && menu.matches(":popover-open")) menu.hidePopover();
  const rows = notes.slice(0, MAX_STEPS).map(({ text, place }, index) => {
    const row = document.createElement("button");
    row.value = index + 1;
    row.title = `${name} ${index === 0 ? "this change" : `these ${index + 1} changes`}\n${text}\n${place}`;
    const [change, node] = [text, place].map((content) => {
      const line = document.createElement("span");
      line.textContent = content;
      return line;
    });
    row.append(change, node);
    return row;
  });
  if (notes.length > MAX_STEPS) {
    const rest = document.createElement("b");
    rest.textContent = `and ${(notes.length - MAX_STEPS).toLocaleString("en")} more`;
    rows.push(rest);
  }
  menu.replaceChildren(...rows);
}

// Whether a file is being written
let isSaving = false;

/// Shows a dialog, and returns whether it was closed with "Save".
function ask(dialog) {
  dialog.returnValue = "";
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => resolve(dialog.returnValue === "save"), { once: true });
  });
}

/// Asks whether to save a file without some of its content.
function acceptLosses(losses) {
  element("losses-list").replaceChildren(
    ...losses.map((text) => Object.assign(document.createElement("li"), { textContent: text })),
  );
  return ask(element("losses"));
}

element("save-as-cancel").addEventListener("click", () => element("save-as").close());

// The kinds of files that can be saved
const PROJECT = { extension: ".threemf2proj", type: "application/x-threemf2-project", about: "3MF project", title: "Save project as" };
const FILE = { extension: ".3mf", type: "model/3mf", about: "3MF file", title: "Save as 3MF" };

// What the user has accepted after being asked to keep the resources
const KEEP_RESOURCES = "resources";

/// Writes a file where the user has chosen before.
async function write(target, bytes) {
  const writer = await target.createWritable();
  await writer.write(bytes);
  await writer.close();
}

/// Lets the user choose where to save a file, and stores it there. Returns `{ name, target }`, or nothing if the user
/// cancels. Not every browser has a `target`, which is for `write`.
async function store(bytes, name, { extension, type, about, title }) {
  const hasWindow = "showSaveFilePicker" in window;
  // Browsers only open the window right after a click, but writing a large file takes longer
  if (!hasWindow || !navigator.userActivation.isActive) {
    const input = element("save-as-name");
    element("save-as-title").textContent = title;
    element("save-as-place").hidden = hasWindow;
    input.value = name;
    const answer = ask(element("save-as"));
    input.focus();
    input.setSelectionRange(0, baseName(name).length);
    if (!(await answer)) return undefined;
    name = `${baseName(input.value.trim()).replace(/[\\/:*?"<>|]/g, "_") || "model"}${extension}`;
  }
  if (!hasWindow) {
    download(new Blob([bytes], { type }), name);
    return { name };
  }
  let target;
  try {
    target = await showSaveFilePicker({
      suggestedName: name,
      types: [{ description: about, accept: { [type]: [extension] } }],
    });
  } catch (error) {
    if (error.name === "AbortError") return undefined;
    throw error;
  }
  await write(target, bytes);
  return { name: target.name, target };
}

/// Saves everything as a project or 3MF file where the user wants, but a project that was saved before in the same place.
/// A 3MF file made from a project is only a copy, and the project stays open.
async function saveFile(kind = source?.isProject ? PROJECT : FILE, isAsked = false) {
  const from = source;
  // The last change may not have arrived yet
  await from?.edited();
  if (isSaving || !from || source !== from || !(isAsked || isUnsaved())) return;
  if (kind === FILE && !from.isProject && !resources.isEmpty() && !from.accepted.has(KEEP_RESOURCES)) {
    const dialog = element("keep-resources");
    if (dialog.open) return;
    if (await ask(dialog)) return saveFile(PROJECT, true);
    if (dialog.returnValue !== "file" || source !== from) return;
    // Once is enough
    from.accepted.add(KEEP_RESOURCES);
  }
  isSaving = true;
  updateHistory();
  const isCopy = kind === FILE && from.isProject;
  const base = baseName(shownName);
  let name = `${base}${kind.extension}`;
  if (isCopy) name = from.exportName ?? name;
  // Not the name of the opened file, so that it is not replaced by accident
  else if (kind === FILE) name = from.savedName ?? `${base}-edited.3mf`;
  const settings = kind === PROJECT ? settingsText() : undefined;
  const start = performance.now();
  let isWriting = true;
  let notice;
  const update = () => {
    // Other messages are more important
    if (!isWriting || loading || (messageText() && messageText() !== notice)) return;
    const seconds = Math.floor((performance.now() - start) / 1000);
    notice = `Writing ${name}…${seconds > 1 ? ` ${seconds} s` : ""}`;
    showMessage(notice, false, { name: "Cancel", run: () => from.stop() });
  };
  const timer = setInterval(update, 500);
  try {
    const file = await from.save(async (losses) => {
      // Projects are saved often. The same again is not worth a question, however often it happens in the file
      const keyOf = (text) => text.replace(/^\d+ /, "");
      const news = kind === PROJECT ? losses.filter((text) => !from.accepted.has(keyOf(text))) : losses;
      if (news.length === 0) return true;
      isWriting = false;
      const isAccepted = await acceptLosses(news);
      isWriting = true;
      if (isAccepted && kind === PROJECT) for (const text of news) from.accepted.add(keyOf(text));
      return isAccepted;
    }, settings);
    isWriting = false;
    if (messageText() === notice) showMessage("");
    let stored;
    if (file && kind === PROJECT && from.target && !isAsked) {
      await write(from.target, file.bytes);
      stored = { name: from.target.name, target: from.target };
    } else if (file) {
      stored = await store(file.bytes, name, kind);
    }
    if (stored && isCopy) {
      from.exportName = stored.name;
    } else if (stored) {
      from.markSaved(file.last, stored.name);
      if (kind === PROJECT) {
        from.isProject = true;
        from.savedSettings = settings;
        from.target = stored.target;
      }
      if (source === from) shownName = stored.name;
    }
  } catch (error) {
    // Nothing to say if the user has stopped it, or has opened another file
    const isStopped = error.message === STOPPED;
    if (source === from && !isStopped) showMessage(`The file was not saved: ${error.message}`, true, CLOSE);
    else if (messageText() === notice) showMessage("");
  }
  clearInterval(timer);
  isSaving = false;
  updateHistory();
}
element("save-file").addEventListener("click", () => saveFile());
element("save-project-as").addEventListener("click", () => saveFile(PROJECT, true));
element("export-file").addEventListener("click", () => saveFile(FILE, true));
addEventListener("keydown", (event) => {
  if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== "s") return;
  // Not the page itself
  event.preventDefault();
  if (document.querySelector("dialog[open]")) return;
  // What is typed only counts once the field is left
  if (event.target.matches?.("#graph-fields input")) event.target.blur();
  saveFile();
});

/// Undoes or makes several changes again at once, so that the view only updates once.
const step = (method, count) =>
  edit(async (source) => {
    try {
      await source[method](count);
    } catch (error) {
      // Some of the steps may be done
      changeCount += 1;
      throw error;
    }
  });
const undo = () => step("undo", 1);
const redo = () => step("redo", 1);
element("undo").addEventListener("click", undo);
element("redo").addEventListener("click", redo);
for (const method of ["undo", "redo"]) {
  element(`${method}-menu`).addEventListener("click", ({ target }) => {
    if (target.matches("button")) step(method, Number(target.value));
  });
}
addEventListener("keydown", (event) => {
  // Fields have their own
  if (!(event.ctrlKey || event.metaKey) || event.altKey || event.target.matches?.("input, select")) return;
  const key = event.key.toLowerCase();
  const action = key === "z" ? (event.shiftKey ? redo : undo) : key === "y" ? redo : undefined;
  if (!action) return;
  event.preventDefault();
  action();
});
addEventListener("beforeunload", (event) => {
  if (isUnsaved()) event.preventDefault();
});

// ---- Choosing nodes

/// Highlights the nodes of the selected objects, and shows more about one. Without it, this is the only one selected.
function markGraph(chosen) {
  const objects = [...selected].map((index) => graphIndexOf(nodes[index]));
  const indices = new Set(objects.filter((index) => index !== undefined));
  graphView.mark(indices, chosen ?? (indices.size === 1 ? [...indices][0] : undefined));
  showGraphInfo();
}

/// Returns the object of a node, or the objects that use it.
function objectsUsing(index) {
  const found = new Set();
  const open = [index];
  const seen = new Set(open);
  while (open.length > 0) {
    const current = open.pop();
    if (graphView.node(current).kind === "object") {
      found.add(current);
      continue;
    }
    for (const { user } of graphView.users(current)) {
      if (!seen.has(user)) open.push(user);
      seen.add(user);
    }
  }
  return found;
}

/// Returns the rows of the tree for objects of the graph.
const nodesUsing = (objects) => nodes.filter((node) => objects.has(graphIndexOf(node))).map((node) => node.index);

/// Selects the objects of a node wherever they are in the 3D view, or nothing.
function chooseInGraph(index) {
  element("edit-error").textContent = "";
  const objects = index === undefined ? new Set() : objectsUsing(index);
  selected = new Set(nodesUsing(objects));
  markGraph(index);
  updateSelection();
  if (selected.size > 0) showRow([...selected][0]);
}

/// Shows the data of an object as it is stored.
function openFromGraph(index) {
  const { object } = graphView.node(index);
  if (object === undefined || element("mode").disabled) return;
  element("mode").value = "objects";
  element("object").value = object;
  showChoice();
}

/// Chooses a link, and selects the objects of what it is used for.
function chooseLinkInGraph(link) {
  chooseInGraph(undefined);
  graphView.markLink(link);
  showGraphInfo();
  // For the keyboard
  element("graph-delete").focus({ preventScroll: true });
}

/// Lists what is known about the chosen node or link.
function showGraphInfo() {
  const index = graphView.chosen();
  const link = graphView.chosenLink();
  showFields(index === shownFields.index ? shownFields.first : 0);
  element("graph-new").disabled = !source;
  element("graph-import").disabled = !source;
  element("graph-delete").disabled = !source || !(link === undefined ? canDelete(index) : graphView.isChangeable(link));
  const info = element("graph-info");
  info.replaceChildren();
  if (link !== undefined) {
    showGraphEntries(info, describeLink(link));
    return;
  }
  if (index === undefined) return;
  const node = graphView.node(index);
  const others = (links, side) => {
    const texts = links.slice(0, 5).map((link) => {
      const times = link.count > 1 ? ` × ${link.count.toLocaleString("en")}` : "";
      const place = link.count === 1 && link.places.length > 0 ? `, ${describePlace(link.places[0])}` : "";
      return `${graphView.node(link[side]).name} (${link.role}${times}${place})`;
    });
    if (links.length > 5) texts.push(`and ${links.length - 5} more`);
    return texts.join(", ");
  };
  const usedBy = others(graphView.users(index), "user");
  const entries = [
    [node.name, node.description],
    ...node.details.map(([name, value]) => [
      name,
      name !== "Part number" && /^\d+$/.test(value) ? Number(value).toLocaleString("en") : value,
    ]),
    ["ID", node.id],
    ["Model file", node.part],
    ["Uses", others(graphView.inputs(index), "source")],
    ["Used by", usedBy || (index > 0 ? "nothing" : "")],
  ];
  showGraphEntries(info, entries);
}

/// Describes where something is placed.
function describePlace({ position, isTurnedOrScaled }) {
  const isAtOrigin = position.every((value) => value === 0);
  const lengths = [...position].map(unit.format).join(", ");
  return `at ${isAtOrigin ? "the origin" : `${lengths} ${unit.symbol}`}${isTurnedOrScaled ? ", turned or scaled" : ""}`;
}

function describeLink(index) {
  const { source: used, user, role, count, places } = graphView.link(index);
  const rest = count > places.length && places.length > 0 ? `, and ${(count - places.length).toLocaleString("en")} more` : "";
  return [
    ["Link", `${graphView.node(used).name} → ${graphView.node(user).name}`],
    ["Used as", role],
    ["Times", count > 1 ? count.toLocaleString("en") : ""],
    ["Places", places.map(describePlace).join("; ") + rest],
    ["To change it", graphView.isChangeable(index) ? "drag the link to another node" : "not possible yet"],
  ];
}

function showGraphEntries(info, entries) {
  for (const [name, value] of entries) {
    if (value === undefined || value === "") continue;
    const entry = document.createElement("div");
    const term = document.createElement("dt");
    const text = document.createElement("dd");
    term.textContent = name;
    text.textContent = value;
    entry.append(term, text);
    info.append(entry);
  }
}

function findInGraph() {
  const text = element("graph-search").value;
  search = { text, indices: graphView.find(text), next: 0 };
  element("graph-count").textContent = text.trim() ? `${search.indices.length} found` : "";
}

element("graph-search").addEventListener("input", findInGraph);
element("graph-search").addEventListener("keydown", (event) => {
  if (event.key !== "Enter" || search.indices.length === 0) return;
  chooseInGraph(search.indices[search.next]);
  search.next = (search.next + 1) % search.indices.length;
  element("graph-count").textContent = `${search.next || search.indices.length} of ${search.indices.length}`;
});
element("graph-in").addEventListener("click", () => graphView.zoomBy(1.25));
element("graph-out").addEventListener("click", () => graphView.zoomBy(0.8));
element("graph-fit").addEventListener("click", () => graphView.fit());
element("graph-fold").addEventListener("click", () => graphView.fold(true));
element("graph-unfold").addEventListener("click", () => graphView.fold(false));

/// Sets how much of the height the nodes take, in percent.
function resizeGraph(height) {
  element("graph").style.height = `${Math.min(85, Math.max(15, height))}%`;
}
element("graph-resize").addEventListener("pointerdown", ({ target, pointerId }) => target.setPointerCapture(pointerId));
element("graph-resize").addEventListener("pointermove", (event) => {
  if (!event.target.hasPointerCapture(event.pointerId)) return;
  const box = element("content").getBoundingClientRect();
  resizeGraph(((box.bottom - event.clientY) / box.height) * 100);
});
element("graph-resize").addEventListener("keydown", (event) => {
  const step = { ArrowUp: 5, ArrowDown: -5 }[event.key];
  if (!step) return;
  event.preventDefault();
  resizeGraph((element("graph").clientHeight / element("content").clientHeight) * 100 + step);
});

function openGraph(isShown) {
  element("graph").hidden = !isShown;
  element("graph-toggle").setAttribute("aria-expanded", String(isShown));
  showFields();
}
element("graph-toggle").addEventListener("click", () => {
  const isShown = element("graph").hidden;
  openGraph(isShown);
  try {
    localStorage.setItem("graph", isShown ? "shown" : "");
  } catch {
    // The browser does not let the page store anything
  }
});
try {
  openGraph(localStorage.getItem("graph") === "shown");
} catch {
  openGraph(false);
}

function showGraphHelp(isShown) {
  element("graph-help").hidden = !isShown;
  element("graph-help-toggle").setAttribute("aria-expanded", String(isShown));
}
element("graph-help-toggle").addEventListener("click", () => {
  const isShown = element("graph-help").hidden;
  showGraphHelp(isShown);
  try {
    localStorage.setItem("graph-help", isShown ? "shown" : "");
  } catch {
    // The browser does not let the page store anything
  }
});
try {
  showGraphHelp(localStorage.getItem("graph-help") === "shown");
} catch {
  showGraphHelp(false);
}

// ---- Slices and toolpaths

let layerHeights = [];

/// Shows the controls for the layers, if there are any, or those for objects.
function showLayers(keepsView) {
  const before = layerHeights.length;
  layerHeights = viewer.layerHeights();
  const hasLayers = layerHeights.length > 0;
  document.body.classList.toggle("shows-layers", hasLayers);
  element("layers").hidden = !hasLayers;
  element("layer-bar").hidden = !hasLayers;
  if (!hasLayers) return;
  if (!keepsView || before !== layerHeights.length) {
    element("layer").max = layerHeights.length - 1;
    element("layer").value = layerHeights.length - 1;
    element("only-layer").checked = false;
  }
  element("layer-notes").textContent = viewer.layerNotes().join(". ");
  showLegend(viewer);
  updateLayers();
}

function showLayerHeight() {
  const last = Number(element("layer").value);
  const height = `${unit.format(layerHeights[last])} ${unit.symbol}`;
  element("layer-text").textContent = `Layer ${last + 1} of ${layerHeights.length}, top at ${height}`;
}

function updateLayers() {
  const last = Number(element("layer").value);
  const first = element("only-layer").checked ? last : 0;
  showLayerHeight();
  change((viewer) => viewer.setLayers(first, last));
}

function moveLayer(step) {
  // The slider keeps it in its range
  element("layer").value = Number(element("layer").value) + step;
  updateLayers();
}

function showLegend(viewer) {
  const entries = viewer.legend().map(({ name, color }) => {
    const entry = document.createElement("li");
    const sample = document.createElement("span");
    sample.style.background = color;
    entry.append(sample, name);
    return entry;
  });
  element("legend").replaceChildren(...entries);
  element("line-colors-label").hidden = entries.length === 0;
}

element("layer").addEventListener("input", updateLayers);
element("only-layer").addEventListener("change", updateLayers);
element("layer-down").addEventListener("click", () => moveLayer(-1));
element("layer-up").addEventListener("click", () => moveLayer(1));
element("line-colors").addEventListener("change", ({ target }) =>
  change((viewer) => {
    viewer.setLineColors(target.value);
    showLegend(viewer);
  }),
);

// ---- The tree of objects

// The nodes in the order of the viewer, each with the elements of its row once it was opened
let nodes = [];
let selected = new Set();
let hidden = new Set();
let seeThrough = new Set();

function showTree(keepsView) {
  const before = nodes;
  element("supports-label").hidden = !viewer.hasSupports();
  element("open-edges-label").hidden = !viewer.hasOpenEdges();
  showDisplacementNotes();
  nodes = viewer.tree();
  // Where the nodes inside of each one end
  const open = [];
  const close = (depth, end) => {
    while (open.length > 0 && open.at(-1).depth >= depth) open.pop().end = end;
  };
  nodes.forEach((node, index) => {
    close(node.depth, index);
    node.parent = open.at(-1);
    node.index = index;
    open.push(node);
  });
  close(0, nodes.length);

  // Where the nodes from before are now. Others can be there more or less often after a change
  const follow = keepsView ? followNodes(before, nodes) : () => undefined;
  const followAll = (all) => new Set([...all].map(follow).filter((index) => index !== undefined));
  hidden = followAll(hidden);
  seeThrough = followAll(seeThrough);
  selected = followAll(selected);
  if (keepsView && itemChange?.added) {
    const items = nodes.filter((node) => !node.parent);
    selected = new Set(items.slice(-itemChange.added).map((node) => node.index));
  }
  itemChange = undefined;
  const top = element("tree").scrollTop;
  markGraph(graphView.chosen());
  element("details").hidden = true;
  const list = nodes.length > 0 ? [listNodes(0, nodes.length)] : [];
  element("tree").replaceChildren(...list);
  // A single item is only a wrapper
  if (nodes.length > 0 && nodes[0].end === nodes.length) toggleNode(nodes[0], true);
  if (!keepsView) return;
  // Rows are there once everything around them is open, which comes first
  before.forEach((node, i) => {
    const row = node.list && nodes[follow(i)];
    if (row?.row) toggleNode(row, !node.list.hidden);
  });
  element("tree").scrollTop = top;
  viewer.hide([...hidden]);
  viewer.setSeeThrough([...seeThrough]);
  updateSelection();
}

/// Creates the rows for the nodes next to each other in a range. Those inside of them follow when they are
/// opened, as there can be very many.
function listNodes(start, end) {
  const list = document.createElement("ul");
  for (let index = start; index < end; index = nodes[index].end) {
    list.append(createRow(nodes[index]));
  }
  return list;
}

function createRow(node) {
  const entry = document.createElement("li");
  const row = document.createElement("div");
  row.className = "row";
  node.entry = entry;
  node.row = row;

  const open = document.createElement("button");
  open.className = "open";
  if (node.end > node.index + 1) {
    open.textContent = "▸";
    open.setAttribute("aria-label", "Show what is inside");
    open.title = "Show what is inside";
    open.setAttribute("aria-expanded", "false");
    open.addEventListener("click", () => toggleNode(node));
  } else {
    open.style.visibility = "hidden";
  }

  const name = document.createElement("button");
  name.className = "name";
  name.title = node.description;
  const role = { base: "base, ", operand: "operand, " }[node.role] ?? "";
  const kind = document.createElement("small");
  kind.textContent = ` ${role}${node.kind}`;
  name.append(node.name, kind);
  if (node.openEdges > 0) {
    const mark = document.createElement("small");
    mark.className = "open-edges";
    mark.textContent = ` ${node.openEdges} open edge${node.openEdges === 1 ? "" : "s"}`;
    name.append(mark);
    name.title += ", not manifold";
  }
  name.addEventListener("click", (event) => select(node.index, isAdding(event)));
  name.addEventListener("dblclick", () => change((viewer) => viewer.fitSelection()));
  row.addEventListener("contextmenu", async (event) => {
    event.preventDefault();
    if (!isInside(selected, node)) select(node.index, false);
    // Releasing the button would close it
    if (event.buttons !== 0) await new Promise((resolve) => addEventListener("pointerup", resolve, { once: true }));
    setTimeout(() => openSceneMenu(event.clientX, event.clientY, node.index));
  });
  row.append(open, name);

  // The parts of a finished boolean shape are not drawn on their own
  const isPart = node.role === "base" || node.role === "operand";
  if (!isPart || showsObject()) {
    const visible = document.createElement("input");
    visible.type = "checkbox";
    visible.checked = !hidden.has(node.index);
    visible.setAttribute("aria-label", `Show ${node.name}`);
    visible.title = "Shows or hides it in the 3D view";
    visible.addEventListener("change", () => {
      if (visible.checked) hidden.delete(node.index);
      else hidden.add(node.index);
      updateRows();
      const list = [...hidden];
      change((viewer) => viewer.hide(list));
    });
    row.append(visible);
  }
  entry.append(row);
  updateRow(node);
  return entry;
}

function toggleNode(node, open = !node.list || node.list.hidden) {
  if (!node.list) {
    node.list = listNodes(node.index + 1, node.end);
    node.entry.append(node.list);
  }
  node.list.hidden = !open;
  const button = node.row.querySelector(".open");
  button.textContent = open ? "▾" : "▸";
  button.setAttribute("aria-expanded", String(open));
  button.title = open ? "Hide what is inside" : "Show what is inside";
}

/// Returns whether a set has a node or something around it.
function isInside(set, node) {
  for (let other = node; other; other = other.parent) {
    if (set.has(other.index)) return true;
  }
  return false;
}

function updateRow(node) {
  const isOff = isInside(hidden, node);
  const isSelected = selected.has(node.index);
  node.row.classList.toggle("off", isOff);
  node.row.classList.toggle("see-through", isInside(seeThrough, node));
  node.row.classList.toggle("selected", isSelected);
  node.row.querySelector(".name").setAttribute("aria-pressed", String(isSelected));
}

function updateRows() {
  nodes.filter((node) => node.row).forEach(updateRow);
}

// What the next update does to the items: `removed` has their old positions, and `added` is the number of new ones
let itemChange;

/// Returns a function that finds nodes from before a change. Items of the same object are told apart by their order.
function followNodes(before, after) {
  const nameItems = (all, isGone = () => false) => {
    const counts = new Map();
    const items = all.filter((node) => !node.parent).filter((_, i) => !isGone(i));
    return items.map((node) => {
      const key = objectKey(node);
      counts.set(key, (counts.get(key) ?? 0) + 1);
      return [`${key}×${counts.get(key)}`, node.index];
    });
  };
  const starts = new Map(nameItems(after));
  const old = nameItems(before, (i) => itemChange?.removed?.includes(i));
  const moves = new Map(old.map(([name, index]) => [index, starts.get(name)]));
  return (index) => {
    let item = before[index];
    while (item?.parent) item = item.parent;
    const start = item && moves.get(item.index);
    if (start === undefined) return undefined;
    const now = after[start + index - item.index];
    // What is in the item may have changed
    return now && objectKey(now) === objectKey(before[index]) && now.depth === before[index].depth ? now.index : undefined;
  };
}

const canChangeItems = () => Boolean(source) && element("mode").value === "build" && nodes.length > 0;

/// Changes the selected items of the build with a method of the `Loader`.
async function changeItems(method) {
  // The positions are only right for what is shown
  if (!canChangeItems() || selected.size === 0 || itemChange || changeCount !== shownCount) return;
  const chosen = [...selected].map((index) => nodes[index]);
  if (chosen.some((node) => node.parent)) {
    showMessage("Only whole items can be deleted or duplicated here. Use the Nodes view for what is inside of them.", false, {
      name: "Select the whole item",
      run: () => {
        showMessage("");
        selected = new Set(
          chosen.map((node) => {
            while (node.parent) node = node.parent;
            return node.index;
          }),
        );
        markGraph();
        updateSelection();
      },
    });
    return;
  }
  const items = nodes.filter((node) => !node.parent);
  const positions = chosen.map((node) => items.indexOf(node)).sort((a, b) => a - b);
  const isCopy = method === "copyItems";
  const what = chosen.length === 1 ? chosen[0].name : `${chosen.length} items`;
  const note = { text: `${isCopy ? "Duplicate" : "Delete"} ${what}`, place: "Build" };
  const values = isCopy ? [positions, crypto.randomUUID()] : [positions];
  itemChange = isCopy ? { added: positions.length } : { removed: positions };
  const count = changeCount;
  await edit((source) => source.edit({ method, values, note }));
  // It was refused
  if (changeCount === count) itemChange = undefined;
}

/// Replaces the selected items with a boolean shape. `base` is what the others are cut from.
async function combineItems(operation, base) {
  if (!canChangeItems() || itemChange || changeCount !== shownCount) return;
  const items = nodes.filter((node) => !node.parent);
  const positions = [...selected].map((index) => items.indexOf(nodes[index])).sort((a, b) => a - b);
  const first = items.indexOf(base);
  const operands = positions.filter((position) => position !== first);
  const names = { union: "Join", difference: "Cut from", intersection: "Overlap of" };
  const what = operation === "difference" ? base.name : `${positions.length} items`;
  const note = { text: `${names[operation]} ${what}`, place: "Build" };
  itemChange = { removed: positions, added: 1 };
  const count = changeCount;
  const values = [first, operands, operation, crypto.randomUUID()];
  await edit((source) => source.edit({ method: "combineItems", values, note }));
  // It was refused
  if (changeCount === count) itemChange = undefined;
}

// Whether the user is importing something
let isImporting = false;

/// Lets the user choose objects of another file, and adds them to this one.
async function importFile(file) {
  const from = source;
  if (!from || isImporting) return;
  isImporting = true;
  const notice = `Reading ${file.name}…`;
  showMessage(notice, false, { name: "Cancel", run: () => from.stop() });
  try {
    // The history needs it again after a restart, when the file may have changed
    const copy = new Blob([await file.arrayBuffer()]);
    const objects = await from.call("listImport", copy);
    if (messageText() === notice) showMessage("");
    if (source !== from) return;
    if (objects.length === 0) throw new Error("it has no objects");
    const chosen = await chooseObjects(file.name, objects);
    if (!chosen || source !== from) return;
    const { indices, addsItems } = chosen;
    const text = `Import ${indices.length === 1 ? objects[indices[0]].name : `${indices.length} objects`}`;
    const values = [copy, file.name, indices, addsItems, crypto.randomUUID()];
    const count = await edit(async (source) => {
      try {
        return await source.edit({ method: "importObjects", values, note: { text, place: `from ${file.name}` } });
      } catch (error) {
        showMessage(`Nothing was imported: ${error.message}`, true, CLOSE);
        throw error;
      }
    });
    if (count > 0 && element("mode").value === "build") itemChange = { added: count };
  } catch (error) {
    const isStopped = error.message === STOPPED;
    if (source === from && !isStopped) showMessage(`${file.name} was not imported: ${error.message}`, true, CLOSE);
    else if (messageText() === notice) showMessage("");
  } finally {
    isImporting = false;
  }
}

/// Asks which objects to import. Returns `{ indices, addsItems }`, or nothing if the user cancels.
async function chooseObjects(name, objects) {
  const hasBuild = objects.some((object) => object.isInBuild);
  const boxes = objects.map(({ isInBuild }) =>
    Object.assign(document.createElement("input"), { type: "checkbox", checked: isInBuild || !hasBuild }),
  );
  const rows = boxes.map((box, index) => {
    const label = document.createElement("label");
    label.append(box, ` ${objects[index].name}`);
    const row = document.createElement("li");
    row.append(label);
    return row;
  });
  const all = element("import-all");
  const update = () => {
    const count = boxes.filter((box) => box.checked).length;
    all.checked = count === boxes.length;
    all.indeterminate = count > 0 && count < boxes.length;
    element("import-accept").disabled = count === 0;
  };
  all.onchange = () => {
    for (const box of boxes) box.checked = all.checked;
    update();
  };
  const list = element("import-list");
  list.onchange = update;
  list.replaceChildren(...rows);
  element("import-name").textContent = `From ${name}, with everything that they use`;
  update();
  if (!(await ask(element("import-objects")))) return undefined;
  const indices = boxes.flatMap((box, index) => (box.checked ? [index] : []));
  return { indices, addsItems: element("import-items").checked };
}

for (const id of ["import", "graph-import"]) {
  element(id).addEventListener("click", () => element("import-file").click());
}
element("import-file").addEventListener("change", ({ target }) => {
  if (target.files[0]) importFile(target.files[0]);
  // The same file can be chosen again
  target.value = "";
});

function changeItemsByKey(event) {
  const isCopy = (event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "d";
  if ((!isCopy && event.key !== "Delete") || selected.size === 0 || !canChangeItems()) return;
  // Not a bookmark
  event.preventDefault();
  changeItems(isCopy ? "copyItems" : "removeItems");
}
canvas.addEventListener("keydown", changeItemsByKey);
element("tree").addEventListener("keydown", changeItemsByKey);
for (const [id, method] of [["copy-items", "copyItems"], ["remove-items", "removeItems"]]) {
  element(id).addEventListener("click", () => {
    changeItems(method);
    // The keys work from here, and the button may be gone soon
    canvas.focus({ preventScroll: true });
  });
}

/// Selects a node, or nothing for `undefined`. With `adds`, the others stay selected, and a node that is
/// selected already is not anymore.
/// Whether a click or frame adds to the selection. The switch is for devices without a keyboard.
const isAdding = (event) => event.ctrlKey || event.metaKey || addsAlways;
let addsAlways = false;

function setAddsAlways(adds) {
  addsAlways = adds;
  element("select-several").setAttribute("aria-pressed", adds);
}
element("select-several").addEventListener("click", () => setAddsAlways(!addsAlways));

function select(index, adds) {
  const wasSelected = selected.has(index);
  if (!adds) selected.clear();
  if (index !== undefined) {
    if (adds && wasSelected) selected.delete(index);
    else selected.add(index);
  }
  markGraph();
  updateSelection();
}

function updateSelection() {
  updateRows();
  change((viewer) => {
    // It may have changed again until then
    viewer.select([...selected]);
    showDetails(viewer);
  });
}

/// Shows what is known about the selection in the corner of the view.
function showDetails(viewer) {
  const details = viewer.selectionDetails();
  element("details").hidden = !details;
  if (!details) return;
  element("item-actions").hidden = !canChangeItems();
  const [first] = selected;
  const isSingle = selected.size === 1;
  const node = nodes[first];
  const count = (value) => (value > 0 ? value.toLocaleString("en") : undefined);
  const roles = { item: "build item", component: "component", base: "base", operand: "operand" };
  // An object on its own is not in the build
  const role = showsObject() && !node.parent ? undefined : roles[node.role];
  const entries = [
    ["Kind", isSingle ? node.kind : undefined],
    ["Used as", isSingle ? role : undefined],
    ["Operation", details.operation],
    ["Size", details.size && `${details.size.map(unit.format).join(" × ")} ${unit.symbol}`],
    ["Triangles", count(details.triangles)],
    ["Vertices", count(details.vertices)],
    ["Beams", count(details.beams)],
    ["Balls", count(details.balls)],
    ["Open edges", count(details.openEdges)],
    ["Material", details.material],
    ["Part number", details.partNumber],
    ["Object ID", details.id],
    ["Model file", details.part],
    ["UUID", details.uuid],
    ...(details.metadata ?? []),
  ];
  element("details").querySelector("summary span").textContent = isSingle ? node.name : `${selected.size} selected`;
  const list = element("details").querySelector("dl");
  list.replaceChildren();
  for (const [name, value] of entries) {
    if (value === undefined || value === "") continue;
    const term = document.createElement("dt");
    const text = document.createElement("dd");
    term.textContent = name;
    text.textContent = value;
    list.append(term, text);
  }
}

// It would cover most of a small view
if (matchMedia("(max-width: 700px)").matches) element("details").open = false;

/// Makes the selection see-through, or solid if it is see-through already. Without a selection, this
/// applies to everything.
function toggleSeeThrough() {
  const items = nodes.filter((node) => !node.parent).map((node) => node.index);
  const targets = selected.size > 0 ? [...selected] : items;
  if (targets.every((index) => isInside(seeThrough, nodes[index]))) {
    for (const index of targets) {
      for (let other = nodes[index]; other; other = other.parent) seeThrough.delete(other.index);
      for (let inside = index; inside < nodes[index].end; inside++) seeThrough.delete(inside);
    }
  } else {
    targets.forEach((index) => seeThrough.add(index));
  }
  updateRows();
  const list = [...seeThrough];
  change((viewer) => viewer.setSeeThrough(list));
}

/// Runs a function that looks for something in the view, once the view is ready. Returns what it does, or nothing if it
/// fails.
async function pick(find) {
  while (busy) await new Promise(requestAnimationFrame);
  busy = true;
  try {
    return await find();
  } catch (error) {
    showMessage(`Selecting failed: ${error.message ?? error}`, true);
  } finally {
    busy = false;
  }
}

/// Returns a point of the window as fractions of the size of the canvas, from its top left corner.
function toPlace(x, y) {
  const box = canvas.getBoundingClientRect();
  return [(x - box.left) / box.width, (y - box.top) / box.height];
}

/// What clicks and frames select: `item`, `object` or `part`.
const selectionUnit = () => element("selection-menu").elements.unit.value;

/// Returns what a click can select at a part, from the outside to the inside. The first one is what is chosen in the
/// menu.
function levelsAt(part) {
  const isPart = ({ role }) => role === "base" || role === "operand";
  let object = nodes[part];
  while (object.parent && isPart(object)) object = object.parent;
  let item = object;
  while (item.parent) item = item.parent;
  const levels = [item.index, object.index, part].slice(["item", "object", "part"].indexOf(selectionUnit()));
  return [...new Set(levels)];
}

/// Returns what a click on a part selects. `goesDeeper` is for a second click, which selects what is inside of the
/// first one.
function chooseLevel(part, goesDeeper) {
  const levels = levelsAt(part);
  const [only] = selected;
  const level = selected.size === 1 ? levels.indexOf(only) : -1;
  if (goesDeeper && level >= 0) return levels[Math.min(level + 1, levels.length - 1)];
  // Next to something inside that is selected already, clicks stay inside
  const hasSelected = (index) => [...selected].some((other) => other > index && other < nodes[index].end);
  const inner = levels.findLastIndex(hasSelected);
  return levels[Math.min(inner + 1, levels.length - 1)];
}

/// Selects what is at a point of the window.
async function selectAt(x, y, adds) {
  const all = nodes;
  const part = await pick(() => viewer.pick(...toPlace(x, y), "part"));
  if (nodes !== all || (part === undefined && adds)) return;
  const index = part === undefined ? undefined : chooseLevel(part, !adds);
  select(index, adds);
  if (index !== undefined) showRow(index);
}

/// Selects everything in a frame between two points of the window.
async function selectFrame(from, to, adds) {
  const [a, b] = [from, to].map(({ x, y }) => toPlace(x, y).map((value) => Math.min(1, Math.max(0, value))));
  const frame = [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[0], b[0]), Math.max(a[1], b[1])];
  const all = nodes;
  const isOnlyInside = element("frame-inside").checked;
  const found = await pick(() => viewer.pickFrame(...frame, selectionUnit(), isOnlyInside));
  if (!found || nodes !== all) return;
  if (!adds) selected.clear();
  found.forEach((index) => selected.add(index));
  markGraph();
  updateSelection();
  if (found.length > 0) showRow(found[0]);
}

/// Selects everything that is not hidden, in the same way as a frame.
function selectAll() {
  const parts = nodes.filter((node) => node.end === node.index + 1 && !isInside(hidden, node));
  selected = new Set(parts.map(({ index }) => levelsAt(index)[0]));
  markGraph();
  updateSelection();
}

/// Returns the nodes that can be hidden for the selection. The parts of a finished boolean shape are not drawn on their
/// own.
function selectedToHide() {
  const isPart = ({ role }) => role === "base" || role === "operand";
  return [...selected].map((index) => {
    let node = nodes[index];
    while (!showsObject() && node.parent && isPart(node)) node = node.parent;
    return node;
  });
}

function updateHidden() {
  for (const { index, row } of nodes) {
    const visible = row?.querySelector("input");
    if (visible) visible.checked = !hidden.has(index);
  }
  updateRows();
  const list = [...hidden];
  change((viewer) => viewer.hide(list));
}

function hideSelection() {
  selectedToHide().forEach(({ index }) => hidden.add(index));
  select(undefined, false);
  updateHidden();
}

/// Hides everything besides the selection.
function isolateSelection() {
  const shown = selectedToHide();
  const around = new Set();
  for (const node of shown) {
    for (let other = node; other; other = other.parent) around.add(other.index);
  }
  const ends = new Set(shown.map(({ index }) => index));
  hidden.clear();
  for (let index = 0; index < nodes.length; ) {
    const isAround = around.has(index);
    if (!isAround) hidden.add(index);
    // What is inside goes with it
    index = isAround && !ends.has(index) ? index + 1 : nodes[index].end;
  }
  updateHidden();
}

function showEverything() {
  hidden.clear();
  element("only-selected").checked = false;
  change((viewer) => viewer.setOnlySelected(false));
  updateHidden();
}

// ---- The menu of the right button

// The item that the others are cut from
let menuBase;

// Whether a finger or button is down. It may be released before the menu is there
let isTouched = false;
addEventListener("pointerdown", () => { isTouched = true; }, { capture: true });
for (const type of ["pointerup", "pointercancel"]) {
  addEventListener(type, () => {
    isTouched = false;
    dispatchEvent(new Event("touchrelease"));
  }, { capture: true });
}

/// Shows what can be done with the selection, or with everything if nothing is selected, at a point of the window. The
/// menu is for the node with the `index` if there is one. With `isHeld`, a finger is still there.
function openSceneMenu(x, y, index, isHeld = false) {
  if (!hasScene()) return;
  const menu = element("scene-menu");
  if (menu.matches(":popover-open")) menu.hidePopover();
  // The browser would close it when the finger is released
  menu.popover = isHeld ? "manual" : "auto";
  menu.classList.toggle("held", isHeld);
  if (isHeld) {
    // Releasing the finger must not choose what is under it
    const release = () => setTimeout(() => menu.classList.remove("held"), 100);
    if (isTouched) addEventListener("touchrelease", release, { once: true });
    else release();
  }
  const chosen = [...selected].map((index) => nodes[index]);
  const has = chosen.length > 0;
  const isSolid = !(has ? chosen : nodes.filter((node) => !node.parent)).every((node) => isInside(seeThrough, node));
  const areItems = has && chosen.every((node) => !node.parent);
  const show = (value, isShown, name) => {
    const button = menu.querySelector(`[value=${value}]`);
    button.hidden = !isShown;
    if (name) button.firstElementChild.textContent = name;
  };
  menu.querySelector("b").textContent = chosen.length > 1 ? `${chosen.length} selected` : chosen[0]?.name ?? "Everything";
  const isSingle = chosen.length === 1;
  show("fit", true, has ? `Zoom to ${isSingle ? "it" : "them"}` : "Fit into the view");
  show("item", has && !areItems, `Select the whole item${isSingle ? "" : "s"}`);
  const isWhole = selectedToHide().every(({ index }) => selected.has(index));
  show("hide", has, isWhole ? "Hide" : "Hide the whole shape");
  show("isolate", has, !isWhole ? "Show only the whole shape" : isSingle ? "Show only this" : "Show only these");
  show("show", hidden.size > 0 || element("only-selected").checked);
  show("see-through", nodes.length > 0, isSolid ? "See-through" : "Solid");
  show("move", has && !(isMoving && !tool));
  show("copy", areItems && canChangeItems());
  show("remove", areItems && canChangeItems());
  menuBase = chosen.findLast((node) => index >= node.index && index < node.end) ?? chosen.at(-1);
  const canCombine = areItems && !isSingle && canChangeItems();
  show("union", canCombine);
  show("difference", canCombine, `Cut the other${chosen.length > 2 ? "s" : ""} from ${menuBase?.name}`);
  show("intersection", canCombine);
  menu.querySelector("hr").hidden = !(areItems && canChangeItems());
  menu.showPopover();
  const { width, height } = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(4, Math.min(x, innerWidth - width - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, innerHeight - height - 4))}px`;
  menu.querySelector("button:not([hidden])").focus();
}

/// Opens the menu for what is at a point of the window. It becomes the selection if it is not in it yet.
async function openSceneMenuAt(x, y, isHeld = false) {
  const all = nodes;
  const part = nodes.length > 0 ? await pick(() => viewer.pick(...toPlace(x, y), "part")) : undefined;
  if (nodes !== all) return;
  if (part === undefined) {
    if (selected.size > 0 && !addsAlways) select(undefined, false);
  } else if (!isInside(selected, nodes[part])) {
    const index = chooseLevel(part, false);
    select(index, addsAlways);
    showRow(index);
  }
  openSceneMenu(x, y, part, isHeld);
}

// What the browser does for other menus
addEventListener("pointerdown", ({ target }) => {
  const menu = element("scene-menu");
  if (menu.popover === "manual" && menu.matches(":popover-open") && !menu.contains(target)) menu.hidePopover();
}, { capture: true });
addEventListener("keydown", (event) => {
  const menu = element("scene-menu");
  if (event.key !== "Escape" || menu.popover !== "manual" || !menu.matches(":popover-open")) return;
  event.stopPropagation();
  menu.hidePopover();
}, { capture: true });

onLongTouch(element("tree"), (x, y, target) => {
  const row = target.closest(".row");
  const node = row && nodes.find((node) => node.row === row);
  if (!node) return;
  if (!isInside(selected, node)) select(node.index, addsAlways);
  openSceneMenu(x, y, node.index, true);
});
element("selection-actions").addEventListener("click", (event) => {
  // It would also open or close the details
  event.preventDefault();
  const { left, top } = event.currentTarget.getBoundingClientRect();
  openSceneMenu(left, top);
});

element("scene-menu").addEventListener("submit", (event) => event.preventDefault());
element("scene-menu").addEventListener("contextmenu", (event) => event.preventDefault());
element("scene-menu").addEventListener("click", ({ target }) => {
  const button = target.closest("button");
  if (!button) return;
  element("scene-menu").hidePopover();
  canvas.focus({ preventScroll: true });
  const actions = {
    fit: () => change((viewer) => viewer.fitSelection()),
    item: () => {
      const items = [...selected].map((index) => nodes.findLast((node) => !node.parent && node.index <= index).index);
      selected = new Set(items);
      markGraph();
      updateSelection();
    },
    hide: hideSelection,
    isolate: isolateSelection,
    show: showEverything,
    "see-through": toggleSeeThrough,
    move: toggleMoving,
    union: () => combineItems("union", menuBase),
    difference: () => combineItems("difference", menuBase),
    intersection: () => combineItems("intersection", menuBase),
    copy: () => changeItems("copyItems"),
    remove: () => changeItems("removeItems"),
  };
  turn = undefined;
  actions[button.value]();
});

/// Moves the row of a node into view.
function showRow(index) {
  // Opens everything around the node, from the outside
  const around = [];
  for (let other = nodes[index].parent; other; other = other.parent) around.unshift(other);
  around.forEach((other) => toggleNode(other, true));
  nodes[index].row.scrollIntoView({ block: "nearest" });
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
function showChoice() {
  const list = element("object");
  const mode = element("mode").value;
  list.hidden = mode !== "objects";
  const names = { build: "the build", slices: "the slices", toolpaths: "the toolpaths" };
  if (mode === "resource") return load(preview.name, source, requestFor(mode, preview));
  return load(names[mode] ?? list.selectedOptions[0].text, source, requestFor(mode, list.value));
}

/// Whether the next file is read with the fast reader.
const isFast = () => element("fast-read").checked;
try {
  element("fast-read").checked = localStorage.getItem("fast-read") === "on";
} catch {
  // Nothing was stored
}
element("fast-read").addEventListener("change", ({ target }) => {
  try {
    localStorage.setItem("fast-read", target.checked ? "on" : "");
  } catch {
    // It is only used until the page is closed then
  }
});

// The latest download, which is the only one that is still opened when it is there
let latestLink;

const mayClose = () =>
  !isUnsaved() || confirm("The changes to the current file are not saved. Close it anyway?");

function openFile(file) {
  if (needsUnit(file)) {
    const text = source ? "Drop it on the resources instead" : "Create a new project first, and add it to the resources";
    showMessage(`${file.name} is not a 3MF file. ${text}`, true, CLOSE);
    return;
  }
  if (!viewer || !mayClose()) return;
  latestLink = undefined;
  load(file.name, new FileLoader(file, wasmModule, isFast()), ["build"]);
}

/// Opens a file of the server that the page is from.
async function openLink(link, title) {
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
    load(title, new FileLoader(new File([content], url.pathname.split("/").pop()), wasmModule, isFast()), ["build"]);
  } catch (error) {
    if (latestLink === current) showMessage(`${title} cannot be downloaded: ${error.message ?? error}`, true);
  }
}

/// Lists the demo files. They are test files of the repository, which are served in `demos/`.
async function listDemos() {
  const response = await fetch(new URL("demos.json", import.meta.url));
  if (!response.ok) return;
  for (const { name, about, path } of await response.json()) {
    const button = document.createElement("button");
    button.type = "button";
    for (const text of [name, about]) {
      const line = document.createElement("span");
      line.textContent = text;
      button.append(line);
    }
    button.addEventListener("click", () => openLink(new URL(`demos/${path}`, import.meta.url), name));
    element("demos-menu").append(button);
  }
  element("demos").hidden = false;
}

// ---- Resources

const resources = createResources(element("resources"), {
  read: (id) => source.call("resourceObjects", id),
  readImage: (id) => source.call("resourceFile", id),
  use: (object) => (object.isImage ? useImage(object) : useObject(object, true)),
  preview: previewObject,
  openMenu: openResourceMenu,
  showUse,
  describeUse,
});
// Whether those that are added next are opened in the list
let opensResources = false;

function showResources(list, isNew = false) {
  resources.show(list, { isNew, opensNew: opensResources });
  opensResources = false;
}

const isNamed = (pattern) => ({ name }) => pattern.test(name);
const isImageFile = isNamed(/\.(png|jpe?g)$/i);
const isMaterialFile = isNamed(/\.mtl$/i);
const isObjFile = isNamed(/\.obj$/i);
/// Whether a file does not tell the unit of its sizes.
const needsUnit = isNamed(/\.(stl|obj)$/i);

/// Returns the bytes of a file. The history needs them again after a restart, when the file may have changed.
const copyOf = async (file) => new Blob([await file.arrayBuffer()]);

/// Returns files as the loader takes them, each name followed by the bytes.
const withNames = async (files) => (await Promise.all(files.map(async (file) => [file.name, await copyOf(file)]))).flat();

/// Asks for the unit of files. Returns its name, or nothing if the user does not want to go on.
async function askUnit(names, before) {
  const list = element("file-unit-value");
  element("file-unit-names").textContent = names.slice(0, 5).join(", ") + (names.length > 5 ? ` and ${names.length - 5} more` : "");
  let last;
  try {
    last = localStorage.getItem("file-unit");
  } catch {
    // The browser does not let the page store anything
  }
  list.value = before ?? last ?? "";
  if (!list.value) list.value = "millimeter";
  if (!(await ask(element("file-unit")))) return undefined;
  try {
    if (!before) localStorage.setItem("file-unit", list.value);
  } catch {
    // The browser does not let the page store anything
  }
  return list.value;
}

/// Adds files to take something from, one after the other. Materials and their images go with the OBJ file that uses them.
async function addResources(files) {
  const from = source;
  if (!from) return;
  const withoutUnit = files.filter(needsUnit);
  const unit = withoutUnit.length > 0 ? await askUnit(withoutUnit.map(({ name }) => name)) : undefined;
  if ((withoutUnit.length > 0 && !unit) || source !== from) return;

  const problems = [];
  const notes = [];
  const companions = files.filter((file) => isMaterialFile(file) || isImageFile(file));
  const used = new Set();
  if (companions.length > 0) {
    for (const file of files.filter(isObjFile)) {
      try {
        const names = await from.call("companionsOf", await copyOf(file), await withNames(companions));
        names.forEach((name) => used.add(name));
      } catch {
        // Adding it fails as well, and tells why
      }
      if (source !== from) return;
    }
  }
  const added = files.filter((file) => !used.has(file.name) && !isMaterialFile(file));
  for (const { name } of files.filter((file) => isMaterialFile(file) && !used.has(file.name))) {
    problems.push(`${name} was not added: choose it together with the OBJ file that uses it`);
  }
  for (const file of added) {
    await edit(async () => {
      try {
        const others = isObjFile(file) ? await withNames(companions) : [];
        const values = [await copyOf(file), file.name, needsUnit(file) ? unit : undefined, others];
        const missing = await from.edit({ method: "addResource", values, note: { text: `Add ${file.name}`, place: "Resources" } });
        notes.push(...missing.map((text) => `${file.name}: ${text}`));
        opensResources = added.length === 1;
      } catch (error) {
        problems.push(`${file.name} was not added: ${error.message}`);
        throw error;
      }
    }, false);
    if (source !== from) return;
  }
  foldResources(false);
  const texts = [...problems, ...notes];
  if (texts.length > 0) showMessage(texts.join("\n"), problems.length > 0, CLOSE);
}

// The resource that the chosen files replace
let replacedResource;
element("replace-files").addEventListener("change", ({ target }) => {
  replaceResource(replacedResource, [...target.files]);
  // The same file can be chosen again
  target.value = "";
});

/// Lets everything that was taken from a resource use a newer version of its file, or only another unit without files.
async function replaceResource({ id, name, format, unit: before }, files) {
  const from = source;
  if (!from) return;
  const isMain = format === "image" ? isImageFile : (file) => !isImageFile(file) && !isMaterialFile(file);
  const file = files?.find(isMain) ?? files?.[0];
  if (files && !file) return;
  let unit = before;
  if (!files || (needsUnit(file) && !before)) {
    unit = await askUnit([file?.name ?? name], before);
    if (!unit || source !== from || (!files && unit === before)) return;
  }
  const newName = file?.name ?? name;
  let result;
  try {
    const others = files ? await withNames(files.filter((other) => other !== file)) : [];
    const values = [id, file && (await copyOf(file)), newName, unit, others, crypto.randomUUID()];
    showMessage(`Comparing ${newName}…`);
    result = await from.call("checkReplacement", ...values);
    if (source !== from) return;
    showMessage("");
    if (result.warnings.length > 0) {
      element("replace-title").textContent = files ? `Replace ${name}?` : `Change the unit of ${name}?`;
      const items = result.warnings.map((text) => Object.assign(document.createElement("li"), { textContent: text }));
      element("replace-list").replaceChildren(...items);
      if (!(await ask(element("replace-resource"))) || source !== from) return;
    }
    const isShown = element("mode").value === "resource" && preview.id === id;
    const isVisible = result.updated.length > 0 || isShown;
    const note = files ? { text: `Replace ${name}`, place: `with ${newName}` } : { text: `Unit of ${name}`, place: createUnit(unit).symbol };
    await edit(async (source) => {
      try {
        await source.edit({ method: "replaceResource", values, note });
      } catch (error) {
        result.error = error;
        throw error;
      }
    }, isVisible);
    if (result.error) throw result.error;
    if (source !== from) return;
    if (isShown) showBuild();
  } catch (error) {
    if (source === from && error.message !== STOPPED) showMessage(`${name} was not replaced: ${error.message}`, true, CLOSE);
    return;
  }
  const count = (number, word) => `${number} ${word}${number === 1 ? "" : "s"}`;
  const texts = [];
  if (result.updated.length > 0) texts.push(`${count(result.updated.length, format === "image" ? "image" : "object")} updated`);
  if (result.unchanged > 0) texts.push(`${count(result.unchanged, "object")} already the same`);
  const text = texts.length > 0 ? texts.join(", ") : "nothing of it is used";
  // Updating the view clears the message
  while (source === from && (isRefreshing || loading || busy || isShowing)) await new Promise((resolve) => setTimeout(resolve, 50));
  if (source === from && !messageText()) showMessage(files ? `${name} was replaced: ${text}` : `The unit was changed: ${text}`, false, CLOSE);
}

/// Returns the positions of nodes `{ part, id }` in the graph.
const findNodes = (nodes) => nodes.map(({ part, id }) => graphView.indexOf(part, id)).filter((index) => index !== undefined);

/// Describes what uses nodes, except for these themselves.
function describeUse(nodes) {
  const indices = findNodes(nodes);
  const users = new Set(indices.flatMap((index) => graphView.users(index).map(({ user }) => user)));
  const names = [...users].filter((index) => !indices.includes(index)).map((index) => graphView.node(index).name);
  if (names.length === 0) return "It is in the file, but nothing uses it";
  return `Used by: ${names.slice(0, 5).join(", ")}${names.length > 5 ? ` and ${names.length - 5} more` : ""}`;
}

/// Selects everything in the 3D view that uses nodes, and shows them in the Nodes view if there is nothing.
async function showUse(nodes, name) {
  const from = source;
  if (element("mode").value !== "build") {
    element("mode").value = "build";
    await showChoice();
    if (source !== from || shownChoice[0] !== "build") return;
  }
  const indices = findNodes(nodes);
  if (indices.length === 0) return;
  const users = new Set(indices.flatMap((index) => [...objectsUsing(index)]));
  selected = new Set(nodesUsing(users));
  markGraph(indices.length === 1 ? indices[0] : undefined);
  updateSelection();
  if (selected.size > 0) {
    showRow([...selected][0]);
    return;
  }
  if (element("graph").hidden) element("graph-toggle").click();
  markGraph(indices[0]);
  showMessage(`${name} is in the file, but not visible in the build. The Nodes view shows it`, false, CLOSE);
}
element("resource-add").addEventListener("click", () => element("resource-files").click());
element("resource-files").addEventListener("change", ({ target }) => {
  addResources([...target.files]);
  // The same file can be chosen again
  target.value = "";
});

/// Takes an object from a resource. Without `addsItem`, it is only a node that can be linked.
async function useObject({ id, index, name, file, copy }, addsItem) {
  if (!addsItem && copy !== undefined) {
    chooseInGraph(graphView.indexOf(undefined, copy));
    return;
  }
  const from = source;
  const note = { text: `Add ${name}`, place: `from ${file}` };
  const values = [id, index, addsItem, crypto.randomUUID()];
  const object = await edit(async (source) => {
    try {
      return await source.edit({ method: "useResource", values, note });
    } catch (error) {
      if (error.message !== STOPPED) showMessage(`${name} was not added: ${error.message}`, true, CLOSE);
      throw error;
    }
  });
  if (object === undefined || source !== from) return;
  if (!addsItem) createdNode = { part: undefined, id: object };
  else if (element("mode").value === "build") itemChange = { added: 1 };
  else if (element("mode").value === "resource") showBuild();
}

/// Lets a node use an image of the resources, or adds a texture with it.
async function useImage({ id, name }, index) {
  const node = index === undefined ? undefined : graphView.node(index);
  const from = source;
  const isReplaced = isImageNode(node);
  const note = isReplaced ? { text: `Image: ${name}`, place: node.name } : { text: `Add texture ${name}`, place: "from the resources" };
  const values = [id, ...(isReplaced ? partAndId(index) : [undefined, undefined])];
  const texture = await edit(async (source) => {
    try {
      return await source.edit({ method: "useImage", values, note });
    } catch (error) {
      if (error.message !== STOPPED) showMessage(`${name} was not used: ${error.message}`, true, CLOSE);
      throw error;
    }
  });
  if (texture === undefined || source !== from) return;
  createdNode = { part: undefined, id: texture };
  // It can only be seen there
  if (element("graph-toggle").getAttribute("aria-expanded") !== "true") element("graph-toggle").click();
}

function showBuild() {
  element("mode").value = "build";
  showChoice();
}

// What was shown before the preview
let beforePreview = ["build", ""];

/// Shows an object of a resource on its own, without changing the file.
function previewObject(object) {
  if (!source || isLost) return;
  const isShown = shownChoice[0] === "resource" && shownChoice[1].id === object.id && shownChoice[1].index === object.index;
  if (isShown && !loading) return;
  if (shownChoice[0] !== "resource") beforePreview = shownChoice;
  preview = object;
  element("mode").value = "resource";
  showChoice();
}

/// Updates the bar above the preview.
function showPreview() {
  const isShown = shownChoice[0] === "resource";
  element("preview-bar").hidden = !isShown;
  resources.mark(isShown ? preview : undefined);
  if (isShown) element("preview-name").textContent = `Preview: ${preview.name}, from ${preview.file}`;
}
element("preview-add").addEventListener("click", () => useObject(preview, true));
element("preview-close").addEventListener("click", () => {
  const [mode, object] = beforePreview;
  element("mode").value = mode;
  if (mode === "objects") element("object").value = object;
  showChoice();
});

// The resource that the menu is open for
let menuResource;

function openResourceMenu(resource, button) {
  const menu = element("resource-menu");
  menuResource = resource;
  menu.querySelector("[value=use]").disabled = usesOf(resource).length === 0;
  menu.querySelector("[value=unit]").hidden = !resource.unit;
  menu.showPopover();
  const box = button.getBoundingClientRect();
  const { width, height } = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(4, Math.min(box.left, innerWidth - width - 4))}px`;
  menu.style.top = `${box.bottom + height + 4 < innerHeight ? box.bottom + 4 : Math.max(4, box.top - height - 4)}px`;
}
element("rename-cancel").addEventListener("click", () => element("rename-resource").close());
element("file-unit-cancel").addEventListener("click", () => element("file-unit").close());
element("resource-menu").addEventListener("submit", (event) => event.preventDefault());
element("resource-menu").addEventListener("click", async ({ target }) => {
  if (!target.matches("button")) return;
  element("resource-menu").hidePopover();
  const { id, name, format, files } = menuResource;
  const from = source;
  if (target.value === "use") {
    showUse(usesOf(menuResource), name);
  } else if (target.value === "replace") {
    replacedResource = menuResource;
    element("replace-files").accept = format === "image" ? ".png,.jpg,.jpeg" : ".3mf,.stl,.obj,.mtl,.png,.jpg,.jpeg";
    element("replace-files").click();
  } else if (target.value === "unit") {
    replaceResource(menuResource);
  } else if (target.value === "rename") {
    const input = element("rename-name");
    input.value = name;
    const answer = ask(element("rename-resource"));
    input.select();
    const isAccepted = await answer;
    const newName = input.value.trim();
    if (!isAccepted || !newName || newName === name || source !== from) return;
    const note = { text: `Rename ${name}`, place: `to ${newName}` };
    edit((source) => source.edit({ method: "renameResource", values: [id, newName], note }), false);
  } else if (target.value === "remove") {
    const isShown = element("mode").value === "resource" && preview.id === id;
    const note = { text: `Remove ${name}`, place: "Resources" };
    edit((source) => source.edit({ method: "removeResource", values: [id], note }), isShown);
  } else {
    try {
      const bytes = await from.call("resourceFile", id);
      const extension = { package: ".3mf", stl: ".stl", obj: ".obj" }[format] ?? (bytes[0] === 0x89 ? ".png" : ".jpg");
      const hasExtension = name.toLowerCase().endsWith(extension) || (extension === ".jpg" && isImageFile({ name }));
      download(new Blob([bytes], { type: format === "package" ? FILE.type : "" }), hasExtension ? name : `${name}${extension}`);
      for (const [index, file] of files.entries()) download(new Blob([await from.call("resourceFile", id, index)]), file);
    } catch (error) {
      if (source === from) showMessage(`${name} was not saved: ${error.message}`, true, CLOSE);
    }
  }
});

function foldResources(isFolded) {
  element("resource-panel").classList.toggle("folded", isFolded);
  element("resources-toggle").setAttribute("aria-expanded", String(!isFolded));
  element("resources-toggle").title = isFolded ? "Show the resources" : "Hide the resources";
}
element("resources-toggle").addEventListener("click", () => {
  const isFolded = !element("resource-panel").classList.contains("folded");
  foldResources(isFolded);
  try {
    localStorage.setItem("resources", isFolded ? "folded" : "");
  } catch {
    // The browser does not let the page store anything
  }
});
try {
  foldResources(localStorage.getItem("resources") === "folded");
} catch {
  foldResources(false);
}

// ---- The toolbar

for (const button of document.querySelectorAll("[popovertarget]")) {
  const menu = element(button.getAttribute("popovertarget"));
  menu.addEventListener("beforetoggle", ({ newState }) => {
    if (newState !== "open") return;
    // Below the whole button if it has a part of its own for the menu
    const box = (button.closest(".split") ?? button).getBoundingClientRect();
    const below = innerHeight - box.bottom;
    const isAbove = below < 240 && box.top > below;
    menu.style.top = isAbove ? "auto" : `${box.bottom + 4}px`;
    menu.style.bottom = isAbove ? `${innerHeight - box.top + 4}px` : "auto";
    menu.style.maxHeight = `${(isAbove ? box.top : below) - 8}px`;
    const width = parseFloat(getComputedStyle(menu).width);
    menu.style.left = `${Math.max(4, Math.min(box.left, innerWidth - width - 4))}px`;
  });
  menu.addEventListener("submit", (event) => event.preventDefault());
  // Boxes and choices leave it open, so that several can be changed
  menu.addEventListener("click", ({ target }) => {
    if (target.matches("button")) menu.hidePopover();
  });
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
{
  loading?.cancel();
  source?.stop();
  source = undefined;
  show("Gyroid", () => viewer.loadSurface(GYROID, [0, 0, 0], [50, 50, 50], 1), {
    summary: NO_FILE,
    isNew: true,
  });
});

element("mode").addEventListener("change", showChoice);
element("object").addEventListener("change", showChoice);

element("view-menu").addEventListener("click", ({ target }) => {
  const button = target.closest("button");
  if (!button) return;
  const [yaw, pitch] = button.value.split(",").map(Number);
  turn = undefined;
  change((viewer) => viewer.setView(yaw, pitch));
});
element("only-selected").addEventListener("change", ({ target }) =>
  change((viewer) => viewer.setOnlySelected(target.checked)),
);

function showSettings(isShown) {
  element("settings").hidden = !isShown;
  element("settings-toggle").setAttribute("aria-expanded", String(isShown));
}
element("settings-toggle").addEventListener("click", () => {
  const isShown = element("settings").hidden;
  showSettings(isShown);
  try {
    localStorage.setItem("settings", isShown ? "shown" : "");
  } catch {
    // The browser does not let the page store anything
  }
});
try {
  showSettings(localStorage.getItem("settings") === "shown");
} catch {
  showSettings(false);
}

function collapseTree(isCollapsed) {
  element("tree-panel").classList.toggle("collapsed", isCollapsed);
  element("tree-toggle").setAttribute("aria-expanded", String(!isCollapsed));
  element("tree-toggle").title = isCollapsed ? "Show the objects and resources" : "Hide the objects and resources";
}
element("tree-toggle").addEventListener("click", () => {
  const isCollapsed = !element("tree-panel").classList.contains("collapsed");
  collapseTree(isCollapsed);
  try {
    localStorage.setItem("tree", isCollapsed ? "collapsed" : "");
  } catch {
    // The browser does not let the page store anything
  }
});
try {
  collapseTree(localStorage.getItem("tree") === "collapsed");
} catch {
  collapseTree(false);
}

element("fit").addEventListener("click", () => change((viewer) => viewer.fit()));

for (const [id, set] of [
  ["perspective", "setPerspective"],
  ["axes", "setAxes"],
  ["grid", "setGrid"],
  ["colors", "setModelColors"],
  ["supports", "setMarkSupports"],
  ["open-edges", "setOpenEdges"],
  ["surface", "setSurface"],
  ["wireframe", "setWireframe"],
]) {
  element(id).addEventListener("change", ({ target }) =>
    change((viewer) => viewer[set](target.checked)),
  );
}

element("see-through").addEventListener("click", toggleSeeThrough);

// ---- Displacements

const displacementViews = [...document.querySelectorAll("[name=displacement]")];
const displacementView = () => displacementViews.find((input) => input.checked).value;

/// Shows what is only for files with displaced surfaces.
function showDisplacementNotes() {
  const isDisplaced = viewer.hasDisplacement();
  element("displacement-options").hidden = !isDisplaced;
  element("section-displaced").hidden =
    !isDisplaced || !element("section-filled").checked || displacementView() !== "shape";
}

try {
  const view = localStorage.getItem("displacement");
  for (const input of displacementViews) if (input.value === view) input.checked = true;
} catch {
  // Nothing was stored
}
change((viewer) => viewer.setDisplacement(displacementView()));
element("displacement-options").addEventListener("change", ({ target }) => {
  change((viewer) => viewer.setDisplacement(target.value));
  showDisplacementNotes();
  try {
    localStorage.setItem("displacement", target.value);
  } catch {
    // It is only used until the page is closed then
  }
});

// ---- The scale

const scaleRuler = createScaleRuler(element("scale-ruler"));
element("scale").addEventListener("change", ({ target }) => {
  element("scale-ruler").hidden = !target.checked;
});

// ---- The ruler, and the tool that turns the view along a vector

const ruler = createRuler(element("ruler"));
const indicator = createIndicator(element("indicator"));
// The tool that clicks are for: `measure`, `indicate`, `cut` for the direction of the section, `frame` to select with
// drags of a finger, or nothing to select objects
let tool;
// Where the pointer is, until the point there was found
let hover;
let isFinding = false;

const TOOL_BUTTONS = { measure: "measure", indicate: "indicate", cut: "section-pick", frame: "frame-select" };

/// Whether clicks are for a tool that needs points of the model.
const needsPoints = () => tool !== undefined && tool !== "frame";

const overlay = () => (tool === "measure" ? ruler : indicator);

function setTool(name) {
  tool = name;
  hover = undefined;
  ruler.clear();
  indicator.clear();
  element("ruler").hidden = tool !== "measure";
  element("indicator").hidden = tool !== "indicate" && tool !== "cut";
  element("indicate-settings").hidden = tool !== "indicate";
  stopFrame();
  for (const [name, id] of Object.entries(TOOL_BUTTONS)) {
    element(id).setAttribute("aria-pressed", String(tool === name));
  }
  element("section-hint").textContent = tool === "cut" ? "Click the model, or enter a direction" : "";
  canvas.classList.toggle("measures", tool !== undefined);
  change((viewer) => {
    // To start from the current view
    if (tool === "indicate") showVector(viewer.towardCamera());
  });
}

const toggleTool = (name) => setTool(tool === name ? undefined : name);

/// Returns what the tool needs at a point of the window: a point of the model, or a direction there.
async function findPoint(x, y) {
  const box = canvas.getBoundingClientRect();
  while (busy) await new Promise(requestAnimationFrame);
  busy = true;
  try {
    const place = [(x - box.left) / box.width, (y - box.top) / box.height];
    if (tool === "measure") return await viewer.pickPoint(...place);
    const settings = element(tool === "cut" ? "section-settings" : "indicate-settings");
    const isEdge = settings.elements.kind.value === "edge";
    return await (isEdge ? viewer.pickEdge(...place) : viewer.pickNormal(...place));
  } catch (error) {
    showMessage(`Picking failed: ${error.message ?? error}`, true);
  } finally {
    busy = false;
  }
}

async function useToolAt(x, y) {
  hover = undefined;
  const used = tool;
  const point = await findPoint(x, y);
  if (!point || tool !== used) return;
  if (tool === "cut") {
    setTool(undefined);
    cutAt([...point.direction], [...point.position]);
    return;
  }
  if (tool === "indicate") {
    indicator.clear();
    showVector(point.direction);
    lookAlong(point.direction, point.position);
    return;
  }
  ruler.add(point);
  ruler.update(viewer, unit);
}

/// Shows the point below the pointer. Only the last one counts if it moves faster than they are found.
async function hoverAt(x, y) {
  hover = { x, y };
  if (isFinding) return;
  isFinding = true;
  while (hover) {
    const current = hover;
    const used = tool;
    const point = await findPoint(current.x, current.y);
    // It has moved on, or a click came first
    if (hover === current) hover = undefined;
    else if (!hover) break;
    if (tool && tool === used && !busy) {
      overlay().hover(point);
      overlay().update(viewer);
    }
  }
  isFinding = false;
}

for (const [name, id] of Object.entries(TOOL_BUTTONS)) {
  element(id).addEventListener("click", () => toggleTool(name));
}

const vectorInputs = ["x", "y", "z"].map((axis) => element(`indicate-${axis}`));

function showVector(vector) {
  // Adding 0 leaves no -0
  vectorInputs.forEach((input, i) => (input.value = Number(vector[i].toFixed(4)) + 0));
  checkVector();
}

/// Returns the vector that was entered. One without a length is marked as wrong.
function checkVector() {
  const vector = vectorInputs.map((input) => Number(input.value));
  const isZero = vector.every((value) => value === 0);
  vectorInputs[0].setCustomValidity(isZero ? "The vector needs a length" : "");
  return vector;
}

/// Turns the camera so that a vector points to it. With a point, that stays in view.
function lookAlong(vector, point) {
  change((viewer) => {
    if (point) viewer.turnAround(...point);
    const angles = viewer.anglesToward(...vector);
    if (angles) turnTo(...angles);
  });
}

vectorInputs.forEach((input) => input.addEventListener("input", checkVector));
element("indicate-settings").addEventListener("submit", (event) => {
  event.preventDefault();
  lookAlong(checkVector());
});
element("indicate-reverse").addEventListener("click", () => {
  if (!element("indicate-settings").reportValidity()) return;
  const vector = checkVector().map((value) => -value);
  showVector(vector);
  lookAlong(vector);
});

// ---- The handles that move and turn the selection

// Whether they are shown, unless a tool needs the clicks
let isMoving = false;
// The last movement that the viewer does not know yet, and what came out of the one before
let dragged;
let dragResult;

const gizmo = createGizmo(element("gizmo"), {
  drag: (request) => {
    const isQueued = dragged !== undefined;
    dragged = request;
    if (!isQueued) change(applyDrag);
  },
  drop: () => change((viewer) => {
    applyDrag(viewer);
    keepDrag(viewer);
  }),
  cancel: () => change(endDrag),
  refuse: () => {
    const name = viewer.gizmo(canvas.clientWidth, canvas.clientHeight)?.uprightFor;
    if (!name) return;
    const text = `${name} has slices, so it can only be turned around Z. To tilt it, remove the link from its slices first.`;
    showMessage(text, false, SHOW_NODES);
  },
});

/// Returns why nothing can change what `viewer.gizmo` returns, or nothing if it can.
function whyLocked({ isBuilt, lockedBy }) {
  if (isBuilt) return "The build has toolpaths, which only fit it as it is. To change it, remove their link to the build in the Nodes view";
  if (lockedBy) return `${lockedBy} has slices that show it as a whole. To change its parts, remove the link from the slices in the Nodes view`;
}

function applyDrag(viewer) {
  if (!dragged) return;
  const { handle, points, isRound, turnsEach } = dragged;
  dragged = undefined;
  const { clientWidth, clientHeight } = canvas;
  const result = viewer.dragGizmo(handle, points, clientWidth, clientHeight, unit.size, isRound, turnsEach);
  dragResult = result ?? dragResult;
}

function endDrag(viewer) {
  dragged = undefined;
  dragResult = undefined;
  viewer.endDrag();
}

/// Changes the file to where the selection was dragged. The preview stays until the view is updated.
async function keepDrag(viewer) {
  if (!dragResult?.isChanged) {
    endDrag(viewer);
    return;
  }
  const { part, id, keys, values, degrees, angles } = dragResult;
  const moved = viewer.gizmo(canvas.clientWidth, canvas.clientHeight)?.count ?? 1;
  const note = { place: nodes[Math.min(...selected)].name };
  if (moved > 1) {
    note.text = `${degrees === undefined ? "Move" : "Turn"}: ${describeDrag(dragResult, unit)}`;
    note.place += ` and ${moved - 1} more`;
  } else {
    const isTurn = degrees !== undefined;
    const field = isTurn ? { kind: "rotation", label: "Rotation" } : { kind: "position", label: "Position" };
    note.text = describeEdit(field, angles ?? values[0], unit);
  }
  const count = changeCount;
  await edit((source) => source.edit({ method: "setAll", values: [part, id, keys, values], note }));
  if (changeCount !== count) return;
  change(endDrag);
  showMessage(element("edit-error").textContent || "The change was not made.", true, CLOSE);
}

function updateGizmo() {
  const isVisible = isMoving && !tool;
  element("gizmo").hidden = !isVisible;
  if (!isVisible) return;
  const waits = changeCount !== shownCount;
  if (!waits && !gizmo.isGrabbed() && !dragged) dragResult = undefined;
  const found = viewer.gizmo(canvas.clientWidth, canvas.clientHeight);
  const locked = found && whyLocked(found);
  const shown = locked ? undefined : found;
  let hintText = "";
  if (locked) hintText = locked;
  else if (selected.size > 1) hintText = "To move things together, select items of the build, or parts of the same assembly";
  else if (selected.size === 1) hintText = "This has no position of its own. Select a part of it, or show the build";
  else if (nodes.length > 0) hintText = "Select something to move it";
  const remarks = [];
  if (shown?.copies > 1) remarks.push(`Also changes ${shown.copies - 1} other ${shown.copies === 2 ? "copy" : "copies"}`);
  const hasToolpaths = ![...element("mode").options].find(({ value }) => value === "toolpaths").disabled;
  if (hasToolpaths && shown) remarks.push("Toolpaths stay where they are");
  gizmo.update(shown, { hintText, result: dragResult, remarks, waits, unit });
}

function toggleMoving() {
  isMoving = !isMoving || tool !== undefined;
  element("move").setAttribute("aria-pressed", String(isMoving));
  if (isMoving && tool) setTool(undefined);
  change(() => {});
}
element("move").addEventListener("click", toggleMoving);
// The view below still zooms
element("gizmo").addEventListener("wheel", (event) => {
  event.preventDefault();
  if (!gizmo.isGrabbed()) canvas.dispatchEvent(new WheelEvent("wheel", event));
}, { passive: false });

// ---- Saving an image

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
  changes.splice(0).forEach((apply) => apply(viewer));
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

function download(blob, name) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  // The browser may still be reading it
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}

async function saveImage(factor) {
  while (busy) await new Promise(requestAnimationFrame);
  if (isLost || !hasScene()) return;
  busy = true;
  const notice = "Saving the image…";
  showMessage(notice);
  try {
    download(await drawImage(imageSize(factor)), `${baseName(shownName)}.png`);
    if (messageText() === notice) showMessage("");
  } catch (error) {
    showMessage(`Saving the image failed: ${error.message ?? error}`, true, isLost ? RELOAD : CLOSE);
  }
  busy = false;
  // Freeing the large image takes time, which says nothing about the next ones
  isFirst = true;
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

// ---- The view cube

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

const updateCube = createViewCube(element("view-cube"), {
  turnTo,
  orbit: (dx, dy) => {
    turn = undefined;
    change((viewer) => viewer.orbit(-dx, dy));
  },
});

// ---- The section view

// Points to the side that is cut off, unless the other side is chosen
let sectionNormal;
// More exact than the slider, so that the plane can go right through a point
let sectionPosition = 0.5;
const sectionPlane = element("section-menu").elements.plane;
const sectionInputs = ["x", "y", "z"].map((axis) => element(`section-${axis}`));
// A plane through a face on the outside cuts nothing off
const OUTERMOST = 0.995;

/// Shows the controls for the section only while there is one.
function showSection() {
  const isOn = sectionPlane.value !== "";
  element("section-settings").hidden = !isOn;
  element("section-direction").hidden = sectionPlane.value !== "any";
  element("section-button").classList.toggle("active", isOn);
}

function updateSection() {
  for (const id of ["section-position", "section-flip"]) element(id).disabled = !sectionNormal;
  if (!sectionNormal) {
    change((viewer) => viewer.clearSection());
    return;
  }
  // The plane stays where it is when the sides are swapped
  const isFlipped = element("section-flip").checked;
  const position = sectionPosition;
  const normal = sectionNormal.map((value) => (isFlipped ? -value : value));
  change((viewer) => viewer.setSection(...normal, isFlipped ? 1 - position : position));
}

function setSectionPosition(position) {
  sectionPosition = position;
  element("section-position").value = position;
}

/// Shows the direction in the fields, or leaves them empty without one.
function showSectionNormal() {
  // Adding 0 leaves no -0
  sectionInputs.forEach((input, i) => (input.value = sectionNormal ? Number(sectionNormal[i].toFixed(4)) + 0 : ""));
  sectionInputs[0].setCustomValidity("");
}

/// Cuts across a direction, through a point of the model.
function cutAt(direction, point) {
  change((viewer) => {
    sectionNormal = direction;
    showSectionNormal();
    element("section-flip").checked = false;
    const position = viewer.sectionPositionAt(...direction, point) ?? 0.5;
    setSectionPosition(position > OUTERMOST ? 0.5 : position);
    updateSection();
  });
}

function resetSection() {
  if (tool === "cut") setTool(undefined);
  setSectionPosition(0.5);
  // "Off". Browsers ignore an empty value for the whole list
  sectionPlane[0].checked = true;
  showSection();
  sectionNormal = undefined;
  // After those that were chosen while the file was loading
  updateSection();
}

element("section-menu").addEventListener("change", ({ target }) => {
  showSection();
  if (target.value === "any") {
    // The current section stays until there is another direction
    showSectionNormal();
    updateSection();
    element("section-menu").hidePopover();
    setTool("cut");
    return;
  }
  if (tool === "cut") setTool(undefined);
  setSectionPosition(0.5);
  element("section-flip").checked = false;
  if (target.value === "view") {
    change((viewer) => {
      sectionNormal = [...viewer.towardCamera()];
      updateSection();
    });
    return;
  }
  sectionNormal = target.value ? target.value.split(",").map(Number) : undefined;
  updateSection();
});
for (const input of sectionInputs) {
  input.addEventListener("input", () => {
    const vector = sectionInputs.map((input) => Number(input.value));
    const isZero = vector.every((value) => value === 0);
    sectionInputs[0].setCustomValidity(isZero ? "The direction needs a length" : "");
    if (!sectionInputs.every((input) => input.validity.valid)) return;
    sectionNormal = vector;
    updateSection();
  });
}
element("section-settings").addEventListener("submit", (event) => event.preventDefault());
element("section-position").addEventListener("input", ({ target }) => {
  sectionPosition = Number(target.value);
  updateSection();
});
element("section-flip").addEventListener("change", updateSection);
element("section-filled").addEventListener("change", ({ target }) => {
  change((viewer) => viewer.setSectionFilled(target.checked));
  showDisplacementNotes();
});

// ---- The unit

let fileUnit = NO_FILE.unit;
// How lengths are shown and entered. The file keeps its own unit
let unit = createUnit(fileUnit);

/// Shows all lengths again, after the choice or the unit of the file changed.
function updateUnit() {
  unit = createUnit(fileUnit, element("unit").value);
  element("unit").options[0].text = `As in the file (${createUnit(fileUnit).symbol})`;
  showUnit();
  showPlatformSizes();
  if (layerHeights.length > 0) showLayerHeight();
  showGraphInfo();
  const { size } = unit;
  change((viewer) => {
    viewer.setGridUnit(size);
    showDetails(viewer);
  });
}

/// Shows the unit below the view cube.
function showUnit() {
  const button = element("view-unit");
  const list = element("unit");
  // Without the symbol, which the button has
  const nameOf = (option) => option.text.replace(/ \(.*/, "");
  const names = [...list.options].slice(1);
  const name = nameOf(names.find(({ text }) => text.endsWith(`(${unit.symbol})`)));
  button.textContent = unit.symbol;
  button.title = `Unit: ${name}${list.value ? "" : ", as in the file"}\nAll lengths are in this unit. Click to choose another one`;
  button.ariaLabel = `Unit: ${name}. Choose another one`;
}

function setFileUnit(name) {
  fileUnit = name;
  updateUnit();
}

// What was chosen while no project was open. Projects have settings of their own
const preferences = { unit: "", platform: {} };
try {
  preferences.unit = localStorage.getItem("unit") ?? "";
  preferences.platform = JSON.parse(localStorage.getItem("platform")) ?? {};
} catch {
  // Nothing useful was stored
}

/// Remembers the settings after the user has changed them.
function keepSettings() {
  if (source?.isProject) {
    updateHistory();
    return;
  }
  preferences.unit = element("unit").value;
  preferences.platform = { shape: element("platform").value, ...platformSizes, origin: platformInput("origin").value };
  try {
    localStorage.setItem("unit", preferences.unit);
    localStorage.setItem("platform", JSON.stringify(preferences.platform));
  } catch {
    // They are only used until the page is closed then
  }
}

/// Returns the settings as they are in a project file.
function settingsText() {
  const shape = element("platform").value;
  const { width, depth, height, radius } = platformSizes;
  const origin = platformInput("origin").value;
  const platform = {
    cuboid: { shape, width, depth, height, origin },
    rounded: { shape: "roundedCuboid", width, depth, height, cornerRadius: radius, origin },
    cylinder: { shape, diameter: width, height, origin },
  }[shape];
  return JSON.stringify({ unit: element("unit").value || undefined, platform });
}

/// Uses the settings of a project, or those that were chosen before for everything else.
function adoptSettings(text) {
  if (text === undefined) {
    element("unit").value = preferences.unit;
    setPlatform(preferences.platform);
  } else {
    const { unit = "", platform } = JSON.parse(text);
    element("unit").value = unit;
    const { shape, width, diameter = width, cornerRadius, ...others } = platform ?? { shape: "" };
    setPlatform({ ...others, width: diameter, radius: cornerRadius, shape: shape === "roundedCuboid" ? "rounded" : shape });
  }
  if (!source) return;
  if (text !== undefined) source.isProject = true;
  if (source.isProject) source.savedSettings = settingsText();
}

element("unit").value = preferences.unit;
// Something else may have been stored
if (element("unit").selectedIndex < 0) element("unit").value = preferences.unit = "";
unit = createUnit(fileUnit, element("unit").value);
showUnit();
change((viewer) => viewer.setGridUnit(unit.size));

element("view-unit").addEventListener("click", () => {
  showSettings(true);
  element("unit").focus();
});
element("unit").addEventListener("change", () => {
  updateUnit();
  keepSettings();
});

// ---- The build platform

const platformInput = (name) => element(`platform-${name}`);
// In millimeters, whatever unit they are shown in
const platformSizes = { width: 250, depth: 250, height: 250, radius: 20 };

/// Shows the sizes in the chosen unit.
function showPlatformSizes() {
  for (const symbol of document.querySelectorAll("#platform-settings .unit")) symbol.textContent = unit.symbol;
  for (const [name, size] of Object.entries(platformSizes)) {
    const input = platformInput(name);
    input.min = name === "radius" ? 0 : 0.001 / unit.millimeters;
    input.max = 100000 / unit.millimeters;
    input.value = Number((size / unit.millimeters).toPrecision(7));
  }
}

/// Shows the platform with the sizes that were entered. Wrong ones are marked, and change nothing.
function updatePlatform() {
  const shape = element("platform").value;
  element("platform-settings").hidden = !shape;
  element("platform-width-name").textContent = shape === "cylinder" ? "Diameter" : "Width";
  // What is hidden must not be checked
  for (const [name, isUsed] of [["depth", shape !== "cylinder"], ["radius", shape === "rounded"]]) {
    element(`platform-${name}-label`).hidden = !isUsed;
    platformInput(name).disabled = !isUsed;
  }
  if (!shape) {
    change((viewer) => viewer.clearPlatform());
  } else if (element("platform-settings").checkValidity()) {
    const { width, depth, height, radius } = platformSizes;
    const isCentered = platformInput("origin").value === "center";
    change((viewer) => viewer.setPlatform(shape, width, depth, height, radius, isCentered));
  }
}

let isCylinder = false;

/// Shows the platform with these values. Sizes that are missing stay.
function setPlatform({ shape = "", origin, ...sizes }) {
  for (const name of Object.keys(platformSizes)) {
    const size = Number(sizes[name] ?? NaN);
    if (Number.isFinite(size)) platformSizes[name] = size;
  }
  if (origin) platformInput("origin").value = origin;
  element("platform").value = shape;
  // Lists have no choice for something else that was stored
  for (const list of [element("platform"), platformInput("origin")]) {
    if (list.selectedIndex < 0) list.selectedIndex = 0;
  }
  isCylinder = element("platform").value === "cylinder";
  showPlatformSizes();
  updatePlatform();
}
setPlatform(preferences.platform);

element("platform").addEventListener("change", ({ target }) => {
  if (target.value && isCylinder !== (target.value === "cylinder")) {
    // Where the origin usually is
    isCylinder = !isCylinder;
    platformInput("origin").value = isCylinder ? "center" : "corner";
  }
  updatePlatform();
  keepSettings();
  // It can be much larger than the model
  if (target.value) change((viewer) => viewer.fitPlatform());
});
for (const name of Object.keys(platformSizes)) {
  platformInput(name).addEventListener("input", ({ target }) => {
    if (target.validity.valid) platformSizes[name] = Number((Number(target.value) * unit.millimeters).toPrecision(12));
    updatePlatform();
    keepSettings();
  });
}
platformInput("origin").addEventListener("input", () => {
  updatePlatform();
  keepSettings();
});
element("platform-fit").addEventListener("click", () => change((viewer) => viewer.fitPlatform()));
element("platform-settings").addEventListener("submit", (event) => event.preventDefault());

// ---- Light and dark

const systemTheme = matchMedia("(prefers-color-scheme: dark)");

/// Gives the 3D view the colors of the page.
function applyTheme() {
  const theme = element("theme").value;
  document.documentElement.dataset.theme = theme;
  const isDark = theme === "dark" || (theme === "auto" && systemTheme.matches);
  const background = getComputedStyle(document.body).backgroundColor.match(/\d+/g).map(Number);
  // On surfaces, black lines are easy to see in both
  const lines = isDark && !element("surface").checked ? [210, 210, 215] : [0, 0, 0];
  change((viewer) => {
    viewer.setBackground(...background.slice(0, 3));
    viewer.setWireframeColor(...lines);
  });
}

element("theme").value = document.documentElement.dataset.theme ?? "auto";
// Something else may have been stored
if (element("theme").selectedIndex < 0) element("theme").value = "auto";
element("theme").addEventListener("change", ({ target }) => {
  applyTheme();
  try {
    localStorage.setItem("theme", target.value);
  } catch {
    // It is only used until the page is closed then
  }
});
systemTheme.addEventListener("change", applyTheme);
element("surface").addEventListener("change", applyTheme);
applyTheme();

// ---- The canvas

const pointers = new Map();
// Where the pointer went down and with which button, until it moves too far for a click
let click;
// The frame that is dragged, with its corners `from` and `to`
let frame;

function showFrame() {
  const area = element("frame");
  area.hidden = !frame;
  if (!frame) return;
  const box = canvas.getBoundingClientRect();
  const { from, to } = frame;
  area.style.left = `${Math.min(from.x, to.x) - box.left}px`;
  area.style.top = `${Math.min(from.y, to.y) - box.top}px`;
  area.style.width = `${Math.abs(from.x - to.x)}px`;
  area.style.height = `${Math.abs(from.y - to.y)}px`;
}

function stopFrame() {
  frame = undefined;
  showFrame();
}

const pivot = createPivot(element("pivot"));
// The drag that turns the view, with what it is about to turn by until it is known around which point
let dragging;

/// Starts to turn the view around what is at a point of the window. Without anything there, the view turns around its
/// middle.
async function startTurning(x, y) {
  const current = { yaw: 0, pitch: 0 };
  dragging = current;
  const box = canvas.getBoundingClientRect();
  // The point has to be found in the image that is turned
  while (busy || changes.length > 0) await new Promise(requestAnimationFrame);
  if (hasScene()) {
    busy = true;
    try {
      current.point = await viewer.pickPosition((x - box.left) / box.width, (y - box.top) / box.height);
    } catch {
      // It still turns around the middle, and drawing reports what is wrong
    } finally {
      busy = false;
    }
  }
  current.isReady = true;
  // It can be over already
  if (dragging === current) pivot.show(current.point);
  turnBy(current, 0, 0);
}

function turnBy(drag, yaw, pitch) {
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

function stopTurning() {
  if (!dragging) return;
  dragging = undefined;
  pivot.show(undefined);
}

/// Returns the middle of all fingers and how far they are apart.
function grip() {
  const points = [...pointers.values()];
  const x = points.reduce((sum, p) => sum + p.x, 0) / points.length;
  const y = points.reduce((sum, p) => sum + p.y, 0) / points.length;
  const spread = points.length > 1
    ? Math.hypot(points[0].x - points[1].x, points[0].y - points[1].y)
    : 0;
  return { x, y, spread };
}

/// Returns a point as fractions of the height of the canvas, from its middle.
function fromMiddle(x, y) {
  const box = canvas.getBoundingClientRect();
  return [
    (x - box.left - box.width / 2) / box.height,
    (box.top + box.height / 2 - y) / box.height,
  ];
}

/// Whether a drag with the left button, a finger or a pen selects with a frame. Otherwise, it turns the view. Alt is for
/// devices without a middle button.
function canFrame(event) {
  if (event.shiftKey || event.altKey || needsPoints() || nodes.length === 0) return false;
  return tool === "frame" || event.pointerType === "mouse";
}

// The browser would scroll with the middle button
element("view-area").addEventListener("mousedown", (event) => {
  if (event.button !== 1) return;
  event.preventDefault();
  canvas.focus({ preventScroll: true });
});
// The handles are only for the left button
element("gizmo").addEventListener("pointerdown", (event) => {
  if (event.button !== 0) canvas.dispatchEvent(new PointerEvent("pointerdown", event));
});

canvas.addEventListener("pointerdown", (event) => {
  turn = undefined;
  canvas.setPointerCapture(event.pointerId);
  const isClick = pointers.size === 0 && (event.button === 0 || event.button === 2);
  const { clientX: x, clientY: y, button } = event;
  click = isClick ? { x, y, button, isFrame: button === 0 && canFrame(event) } : undefined;
  pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
});
for (const type of ["pointerup", "pointercancel"]) {
  canvas.addEventListener(type, (event) => {
    pointers.delete(event.pointerId);
    canvas.classList.remove("dragged");
    stopTurning();
    if (type === "pointerup" && frame) selectFrame(frame.from, frame.to, isAdding(event));
    stopFrame();
    if (type === "pointerup" && click?.button === 2) {
      openSceneMenuAt(click.x, click.y);
    } else if (type === "pointerup" && click && needsPoints()) {
      useToolAt(click.x, click.y);
    } else if (type === "pointerup" && click && nodes.length > 0) {
      selectAt(click.x, click.y, isAdding(event));
    }
    click = undefined;
  });
}
canvas.addEventListener("pointermove", (event) => {
  if (needsPoints() && pointers.size === 0) hoverAt(event.clientX, event.clientY);
  if (!pointers.has(event.pointerId)) return;
  const slop = event.pointerType === "mouse" ? 4 : TOUCH_SLOP;
  if (click && Math.hypot(event.clientX - click.x, event.clientY - click.y) < slop) return;
  const start = click;
  click = undefined;
  const before = grip();
  pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
  if (start?.isFrame) frame = { from: start };
  // A second finger moves the view
  if (frame && pointers.size > 1) stopFrame();
  if (frame) {
    frame.to = { x: event.clientX, y: event.clientY };
    showFrame();
    return;
  }
  canvas.classList.add("dragged");
  const after = grip();
  const [dx, dy] = [after.x - before.x, after.y - before.y];

  const moves = pointers.size > 1 || event.shiftKey || (event.buttons & 2) !== 0;
  if (!moves) {
    if (!dragging) startTurning(start?.x ?? before.x, start?.y ?? before.y);
    turnBy(dragging, -dx * 0.4, dy * 0.4);
    return;
  }
  stopTurning();
  const height = canvas.clientHeight;
  change((viewer) => viewer.pan(dx / height, -dy / height));
  if (before.spread > 0 && after.spread > 0) {
    const factor = after.spread / before.spread;
    change((viewer) => viewer.zoom(factor, ...fromMiddle(after.x, after.y)));
  }
});
canvas.addEventListener("contextmenu", (event) => {
  event.preventDefault();
  // The mouse opens the menu when its button is released. This is for the keyboard
  if (event.button !== 2 && event.pointerType !== "mouse") {
    const box = canvas.getBoundingClientRect();
    openSceneMenu(box.left + box.width / 2, box.top + box.height / 2);
  }
});
onLongTouch(canvas, (x, y) => {
  // Nothing else happens until the finger is released
  click = undefined;
  pointers.clear();
  openSceneMenuAt(x, y, true);
});
canvas.addEventListener("wheel", (event) => {
  event.preventDefault();
  const lines = event.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? 1 : 30;
  const factor = Math.exp(-event.deltaY * lines * 0.0015);
  const point = fromMiddle(event.clientX, event.clientY);
  change((viewer) => viewer.zoom(factor, ...point));
}, { passive: false });
canvas.addEventListener("pointerleave", () => {
  hover = undefined;
  if (!needsPoints()) return;
  overlay().hover(undefined);
  if (!busy) overlay().update(viewer);
});
/// Returns the button of the view menu for a number key, also if a keyboard has the numbers on the second level.
function viewButton({ key, code, shiftKey }) {
  const number = /^\d$/.test(key) ? key : !shiftKey && /^Digit(\d)$/.exec(code)?.[1];
  return number && document.querySelector(`#view-menu [aria-keyshortcuts="${number}"]`);
}

const isSelectAll = (event) =>
  (event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "a";

/// Keys that also work from the toolbar, the tree and the layer slider, where the focus is after a click.
document.addEventListener("keydown", (event) => {
  const isLayerKey = ["PageUp", "PageDown"].includes(event.key) && layerHeights.length > 0;
  const isPlain = !event.ctrlKey && !event.metaKey && !event.altKey;
  const isViewKey = ["f", "h", "H", "r", "t", "v"].includes(event.key) || viewButton(event);
  if (!(isPlain && (isLayerKey || isViewKey)) && !isSelectAll(event)) return;
  if (document.querySelector("dialog[open]")) return;
  if (event.target !== document.body && !event.target.closest("header button, #tree, #layer-bar")) return;
  event.preventDefault();
  const { key, code, ctrlKey, metaKey, shiftKey } = event;
  canvas.dispatchEvent(new KeyboardEvent("keydown", { key, code, ctrlKey, metaKey, shiftKey }));
});

canvas.addEventListener("keydown", (event) => {
  const step = 10;
  const actions = {
    ArrowLeft: (viewer) => viewer.orbit(step, 0),
    ArrowRight: (viewer) => viewer.orbit(-step, 0),
    ArrowUp: (viewer) => viewer.orbit(0, -step),
    ArrowDown: (viewer) => viewer.orbit(0, step),
    "+": (viewer) => viewer.zoom(1.25, 0, 0),
    "-": (viewer) => viewer.zoom(0.8, 0, 0),
    f: (viewer) => viewer.fitSelection(),
  };
  const layerStep = { PageUp: 1, PageDown: -1 }[event.key];
  if (layerStep && layerHeights.length > 0) {
    event.preventDefault();
    moveLayer(layerStep);
    return;
  }
  if (event.key === "Escape" && frame) {
    stopFrame();
    return;
  }
  if (event.key === "Escape" && tool) {
    // First the points, then the ruler itself
    setTool(ruler.hasPoints() ? tool : undefined);
    return;
  }
  if (event.key === "Escape") select(undefined, false);
  const toolKey = { r: "measure", v: "indicate" }[event.key];
  if (toolKey && !event.ctrlKey && !event.metaKey && layerHeights.length === 0) {
    toggleTool(toolKey);
    return;
  }
  if (event.key === "t" && !event.ctrlKey && !event.metaKey && layerHeights.length === 0) {
    toggleMoving();
    return;
  }
  if (isSelectAll(event)) {
    event.preventDefault();
    if (nodes.length > 0) selectAll();
    return;
  }
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  if (event.key.toLowerCase() === "h" && nodes.length > 0) {
    if (event.shiftKey) showEverything();
    else if (selected.size > 0) hideSelection();
    return;
  }
  const action = actions[event.key];
  if (action) {
    event.preventDefault();
    turn = undefined;
    change(action);
    return;
  }
  viewButton(event)?.click();
});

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
new ResizeObserver(() => change(() => {})).observe(canvas);

// ---- Controls and About

for (const id of ["controls", "about"]) {
  const dialog = element(id);
  element(`${id}-button`).addEventListener("click", () => dialog.showModal());
  dialog.addEventListener("click", (event) => {
    // The backdrop belongs to the dialog, but is outside of its box
    const box = dialog.getBoundingClientRect();
    const isInside =
      event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom;
    if (event.target === dialog && !isInside) dialog.close();
  });
}
document.addEventListener("keydown", (event) => {
  if (event.key !== "?" || event.ctrlKey || event.metaKey || document.querySelector("dialog[open]")) return;
  if (event.target.matches?.("input:not([type=checkbox], [type=radio], [type=range]), select, textarea")) return;
  event.preventDefault();
  element("controls-button").click();
});

/// Stops showing the hint about the controls, also the next time.
function closeControlsHint() {
  element("controls-hint").hidden = true;
  try {
    localStorage.setItem("controls-hint", "seen");
  } catch {
    // It comes back the next time
  }
}
element("controls-button").addEventListener("click", closeControlsHint);
element("controls-hint-more").addEventListener("click", () => element("controls-button").click());
element("controls-hint-close").addEventListener("click", () => {
  closeControlsHint();
  canvas.focus({ preventScroll: true });
});
try {
  element("controls-hint").hidden = localStorage.getItem("controls-hint") === "seen";
} catch {
  element("controls-hint").hidden = false;
}

// ---- Start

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
  wasmModule = await WebAssembly.compileStreaming(fetch(new URL("pkg/threemf2_viewer_bg.wasm", import.meta.url)));
  await init({ module_or_path: wasmModule });
  element("about-version").textContent = `Version ${version()}`;
  element("about-version").hidden = false;
  resize(1);
  viewer = await Viewer.create(canvas);
  busy = false;
  requestAnimationFrame(draw);

  // The viewer also works without them
  listDemos().catch((error) => console.warn("The demo files cannot be listed.", error));

  // For links to a file on the same server: ?file=path/to/model.3mf
  const link = new URLSearchParams(location.search).get("file");
  if (link) await openLink(link, link.split("/").pop());
} catch (error) {
  if (!viewer) disablePage();
  showMessage(`The viewer cannot start. ${error.message ?? error}`, true, viewer || gpuProblem ? undefined : RELOAD);
}
