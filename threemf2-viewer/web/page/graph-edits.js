// Changing the file in the Nodes view: the fields of a node, links, and nodes themselves.

import { PAGE_SIZE, createNodeFields, describeEdit } from "../node-fields.js";
import { element } from "./dom.js";
import { edit, edited, source } from "./file.js";
import { canDelete, expectNode, graphView, infoShown, isImageNode, linkDrawn, linkMoved, partAndId } from "./graph.js";
import { unit } from "./unit.js";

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
    if (source === from) expectNode(node?.part, id);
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

linkDrawn.on(connectNodes);
linkMoved.on(reconnectNodes);
edited.on(() => showFields(shownFields.first));
infoShown.on(() => showFields(graphView.chosen() === shownFields.index ? shownFields.first : 0));
