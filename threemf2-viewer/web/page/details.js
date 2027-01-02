// What is known about the selection, in the corner of the view.

import { element } from "./dom.js";
import { showsObject } from "./file.js";
import { canChangeItems } from "./items.js";
import { nodes, selected, selectionDrawn, treeChanged } from "./selection.js";
import { unit, unitChanged } from "./unit.js";
import { change } from "./view.js";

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

selectionDrawn.on(showDetails);
treeChanged.on(() => (element("details").hidden = true));
unitChanged.on(() => change(showDetails));
