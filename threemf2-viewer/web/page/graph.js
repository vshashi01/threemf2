// The Nodes view with the graph of the file: choosing nodes and links, and what is known about them.

import { createGraphView } from "../graph-view.js";
import { element, recall, remember } from "./dom.js";
import { createEvent } from "./events.js";
import { objectKey, showChoice, shownChoice, source, summarized } from "./file.js";
import { nodes, revealed, selected, selectionChanged, setSelected, treeChanged } from "./selection.js";
import { unit, unitChanged } from "./unit.js";

/// When the user draws a link, with the node to use and its user.
export const linkDrawn = createEvent();
/// When the user drags a link to another node, with both.
export const linkMoved = createEvent();
/// After what is known about the chosen node or link was shown.
export const infoShown = createEvent();

export const graphView = createGraphView(element("graph-area"), {
  describePlace,
  choose: chooseInGraph,
  open: openFromGraph,
  chooseLink: chooseLinkInGraph,
  connect: linkDrawn.emit,
  reconnect: linkMoved.emit,
});
// The nodes of the graph for objects, by where they are in the file
let graphObjects = new Map();
// What was searched for, and which of the results is shown
let search = { text: "", indices: [], next: 0 };
// The part and id of a new node that is chosen once it is there
let createdNode;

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

/// Lets the next update choose a node that is new in the file.
export function expectNode(part, id) {
  createdNode = { part, id };
}

export const isImageNode = (node) => ["displacement image", "texture"].includes(node?.description);

export const partAndId = (index) => {
  const { part, id } = graphView.node(index);
  return [part, id];
};

/// Whether a node can be deleted. For something that is missing, this removes the links to it.
export function canDelete(index) {
  const node = index === undefined ? undefined : graphView.node(index);
  return Boolean(node && node.id !== undefined && (["object", "colors", "slices", "missing"].includes(node.kind) || node.description === "texture"));
}

/// Highlights the nodes of the selected objects, and shows more about one. Without it, this is the only one selected.
export function markGraph(chosen) {
  const objects = [...selected].map((index) => graphIndexOf(nodes[index]));
  const indices = new Set(objects.filter((index) => index !== undefined));
  graphView.mark(indices, chosen ?? (indices.size === 1 ? [...indices][0] : undefined));
  showGraphInfo();
}

/// Returns the object of a node, or the objects that use it.
export function objectsUsing(index) {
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
export const nodesUsing = (objects) => nodes.filter((node) => objects.has(graphIndexOf(node))).map((node) => node.index);

/// Selects the objects of a node wherever they are in the 3D view, or nothing.
export function chooseInGraph(index) {
  element("edit-error").textContent = "";
  const objects = index === undefined ? new Set() : objectsUsing(index);
  setSelected(nodesUsing(objects), index);
  if (selected.size > 0) revealed.emit([...selected][0]);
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
  infoShown.emit();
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
  infoShown.emit();
}
element("graph-toggle").addEventListener("click", () => {
  const isShown = element("graph").hidden;
  openGraph(isShown);
  remember("graph", isShown ? "shown" : "");
});
openGraph(recall("graph") === "shown");

function showGraphHelp(isShown) {
  element("graph-help").hidden = !isShown;
  element("graph-help-toggle").setAttribute("aria-expanded", String(isShown));
}
element("graph-help-toggle").addEventListener("click", () => {
  const isShown = element("graph-help").hidden;
  showGraphHelp(isShown);
  remember("graph-help", isShown ? "shown" : "");
});
showGraphHelp(recall("graph-help") === "shown");

summarized.on((summary, isNew) => showGraph(summary.graph, isNew));
treeChanged.on(() => markGraph(graphView.chosen()));
selectionChanged.on(markGraph);
unitChanged.on(showGraphInfo);
