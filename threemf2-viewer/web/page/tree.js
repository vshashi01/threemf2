// The tree of objects next to the view.

import { element } from "./dom.js";
import { createEvent } from "./events.js";
import { showsObject } from "./file.js";
import {
  hidden, isAdding, isInside, nodes, revealed, rowsChanged, seeThrough, select, selected, treeChanged,
} from "./selection.js";
import { change } from "./view.js";

/// When the menu should open, with the place in the window and the position of a node.
export const menuRequested = createEvent();

function showTree({ before, follow, keepsView }) {
  const top = element("tree").scrollTop;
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
}
treeChanged.on(showTree);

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
    setTimeout(() => menuRequested.emit(event.clientX, event.clientY, node.index));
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

function updateRow(node) {
  const isOff = isInside(hidden, node);
  const isSelected = selected.has(node.index);
  node.row.classList.toggle("off", isOff);
  node.row.classList.toggle("see-through", isInside(seeThrough, node));
  node.row.classList.toggle("selected", isSelected);
  const visible = node.row.querySelector("input");
  if (visible) visible.checked = !hidden.has(node.index);
  node.row.querySelector(".name").setAttribute("aria-pressed", String(isSelected));
}

function updateRows() {
  nodes.filter((node) => node.row).forEach(updateRow);
}
rowsChanged.on(updateRows);

/// Moves the row of a node into view.
function showRow(index) {
  // Opens everything around the node, from the outside
  const around = [];
  for (let other = nodes[index].parent; other; other = other.parent) around.unshift(other);
  around.forEach((other) => toggleNode(other, true));
  nodes[index].row.scrollIntoView({ block: "nearest" });
}
revealed.on(showRow);
