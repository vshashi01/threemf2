// Taking objects from another 3MF file.

import { STOPPED } from "../loader.js";
import { ask, element } from "./dom.js";
import { edit, expectItems, source } from "./file.js";
import { CLOSE, messageText, showMessage } from "./message.js";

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
    if (count > 0 && element("mode").value === "build") expectItems({ added: count });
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
