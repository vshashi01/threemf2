// Changing the items of the build: duplicating, deleting and combining them.

import { canvas, element } from "./dom.js";
import { changeCount, edit, expectItems, isUpToDate, itemChange, source } from "./file.js";
import { showMessage } from "./message.js";
import { nodes, selected, setSelected } from "./selection.js";

export const canChangeItems = () => Boolean(source) && element("mode").value === "build" && nodes.length > 0;

/// Changes the selected items of the build with a method of the `Loader`.
export async function changeItems(method) {
  // The positions are only right for what is shown
  if (!canChangeItems() || selected.size === 0 || itemChange || !isUpToDate()) return;
  const chosen = [...selected].map((index) => nodes[index]);
  if (chosen.some((node) => node.parent)) {
    showMessage("Only whole items can be deleted or duplicated here. Use the Nodes view for what is inside of them.", false, {
      name: "Select the whole item",
      run: () => {
        showMessage("");
        setSelected(
          chosen.map((node) => {
            while (node.parent) node = node.parent;
            return node.index;
          }),
        );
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
  expectItems(isCopy ? { added: positions.length } : { removed: positions });
  const count = changeCount;
  await edit((source) => source.edit({ method, values, note }));
  // It was refused
  if (changeCount === count) expectItems(undefined);
}

/// Replaces the selected items with a boolean shape. `base` is what the others are cut from.
export async function combineItems(operation, base) {
  if (!canChangeItems() || itemChange || !isUpToDate()) return;
  const items = nodes.filter((node) => !node.parent);
  const positions = [...selected].map((index) => items.indexOf(nodes[index])).sort((a, b) => a - b);
  const first = items.indexOf(base);
  const operands = positions.filter((position) => position !== first);
  const names = { union: "Join", difference: "Cut from", intersection: "Overlap of" };
  const what = operation === "difference" ? base.name : `${positions.length} items`;
  const note = { text: `${names[operation]} ${what}`, place: "Build" };
  expectItems({ removed: positions, added: 1 });
  const count = changeCount;
  const values = [first, operands, operation, crypto.randomUUID()];
  await edit((source) => source.edit({ method: "combineItems", values, note }));
  // It was refused
  if (changeCount === count) expectItems(undefined);
}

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
