// The objects in the 3D view: which are selected, hidden and see-through. Everything that shows or changes them uses this.

import { element } from "./dom.js";
import { createEvent } from "./events.js";
import { closed, objectKey, shown, showsObject, takeItemChange } from "./file.js";
import { change, pick, toPlace, viewer } from "./view.js";

// The nodes in the order of the viewer, each with the elements of its row once it was opened
export let nodes = [];
export let selected = new Set();
export let hidden = new Set();
export let seeThrough = new Set();

/// After the nodes are others, with `{ before, follow, keepsView }`. `follow` finds the positions of nodes from before.
export const treeChanged = createEvent();
/// After something about the rows of the tree changed.
export const rowsChanged = createEvent();
/// After others are selected, with the node of the graph that was chosen for it, if any.
export const selectionChanged = createEvent();
/// Once the viewer knows the selection, which it gets.
export const selectionDrawn = createEvent();
/// To show the row of a node, with its position.
export const revealed = createEvent();

function updateNodes(keepsView) {
  const before = nodes;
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
  const change = takeItemChange();
  const follow = keepsView ? followNodes(before, nodes, change?.removed) : () => undefined;
  const followAll = (all) => new Set([...all].map(follow).filter((index) => index !== undefined));
  hidden = followAll(hidden);
  seeThrough = followAll(seeThrough);
  selected = followAll(selected);
  if (keepsView && change?.added) {
    const items = nodes.filter((node) => !node.parent);
    selected = new Set(items.slice(-change.added).map((node) => node.index));
  }
  treeChanged.emit({ before, follow, keepsView });
  if (!keepsView) return;
  viewer.hide([...hidden]);
  viewer.setSeeThrough([...seeThrough]);
  updateSelection();
}
shown.on(({ keepsView }) => updateNodes(keepsView));

/// Returns whether a set has a node or something around it.
export function isInside(set, node) {
  for (let other = node; other; other = other.parent) {
    if (set.has(other.index)) return true;
  }
  return false;
}

/// Returns a function that finds nodes from before a change. Items of the same object are told apart by their order.
function followNodes(before, after, removed) {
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
  const old = nameItems(before, (i) => removed?.includes(i));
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

/// Whether a click or frame adds to the selection. The switch is for devices without a keyboard.
export const isAdding = (event) => event.ctrlKey || event.metaKey || addsAlways;
export let addsAlways = false;

function setAddsAlways(adds) {
  addsAlways = adds;
  element("select-several").setAttribute("aria-pressed", adds);
}
element("select-several").addEventListener("click", () => setAddsAlways(!addsAlways));

/// Selects nodes instead of those before. `graphNode` is what was chosen for it in the graph.
export function setSelected(indices, graphNode) {
  selected = new Set(indices);
  selectionChanged.emit(graphNode);
  updateSelection();
}

/// Selects a node, or nothing for `undefined`. With `adds`, the others stay selected, and a node that is
/// selected already is not anymore.
export function select(index, adds) {
  const wasSelected = selected.has(index);
  if (!adds) selected.clear();
  if (index !== undefined) {
    if (adds && wasSelected) selected.delete(index);
    else selected.add(index);
  }
  selectionChanged.emit();
  updateSelection();
}

function updateSelection() {
  rowsChanged.emit();
  change((viewer) => {
    // It may have changed again until then
    viewer.select([...selected]);
    selectionDrawn.emit(viewer);
  });
}

/// Makes the selection see-through, or solid if it is see-through already. Without a selection, this
/// applies to everything.
export function toggleSeeThrough() {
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
  rowsChanged.emit();
  const list = [...seeThrough];
  change((viewer) => viewer.setSeeThrough(list));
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
export function chooseLevel(part, goesDeeper) {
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
export async function selectAt(x, y, adds) {
  const all = nodes;
  const part = await pick(() => viewer.pick(...toPlace(x, y), "part"));
  if (nodes !== all || (part === undefined && adds)) return;
  const index = part === undefined ? undefined : chooseLevel(part, !adds);
  select(index, adds);
  if (index !== undefined) revealed.emit(index);
}

/// Selects everything in a frame between two points of the window.
export async function selectFrame(from, to, adds) {
  const [a, b] = [from, to].map(({ x, y }) => toPlace(x, y).map((value) => Math.min(1, Math.max(0, value))));
  const frame = [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[0], b[0]), Math.max(a[1], b[1])];
  const all = nodes;
  const isOnlyInside = element("frame-inside").checked;
  const found = await pick(() => viewer.pickFrame(...frame, selectionUnit(), isOnlyInside));
  if (!found || nodes !== all) return;
  if (!adds) selected.clear();
  found.forEach((index) => selected.add(index));
  selectionChanged.emit();
  updateSelection();
  if (found.length > 0) revealed.emit(found[0]);
}

/// Selects everything that is not hidden, in the same way as a frame.
export function selectAll() {
  const parts = nodes.filter((node) => node.end === node.index + 1 && !isInside(hidden, node));
  selected = new Set(parts.map(({ index }) => levelsAt(index)[0]));
  selectionChanged.emit();
  updateSelection();
}

/// Returns the nodes that can be hidden for the selection. The parts of a finished boolean shape are not drawn on their
/// own.
export function selectedToHide() {
  const isPart = ({ role }) => role === "base" || role === "operand";
  return [...selected].map((index) => {
    let node = nodes[index];
    while (!showsObject() && node.parent && isPart(node)) node = node.parent;
    return node;
  });
}

function updateHidden() {
  rowsChanged.emit();
  const list = [...hidden];
  change((viewer) => viewer.hide(list));
}

export function hideSelection() {
  selectedToHide().forEach(({ index }) => hidden.add(index));
  select(undefined, false);
  updateHidden();
}

/// Hides everything besides the selection.
export function isolateSelection() {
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

export function showEverything() {
  hidden.clear();
  element("only-selected").checked = false;
  change((viewer) => viewer.setOnlySelected(false));
  updateHidden();
}

closed.on(() => {
  setAddsAlways(false);
  element("only-selected").checked = false;
});
