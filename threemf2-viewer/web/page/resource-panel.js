// The files to take objects and images from.

import { STOPPED } from "../loader.js";
import { createResources, usesOf } from "../resources.js";
import { createUnit } from "../units.js";
import { ask, download, element, recall, remember } from "./dom.js";
import {
  FILE, edit, expectItems, isRefreshing, isShowing, loading, preview, resourcesChanged, showBuild, showChoice,
  showResource, shown, shownChoice, source, summarized,
} from "./file.js";
import {
  chooseInGraph, expectNode, graphView, isImageNode, markGraph, nodesUsing, objectsUsing, partAndId,
} from "./graph.js";
import { CLOSE, messageText, showMessage } from "./message.js";
import { revealed, selected, setSelected } from "./selection.js";
import { busy, isLost } from "./view.js";

export const resources = createResources(element("resources"), {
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
export const needsUnit = isNamed(/\.(stl|obj)$/i);

/// Returns the bytes of a file. The history needs them again after a restart, when the file may have changed.
const copyOf = async (file) => new Blob([await file.arrayBuffer()]);

/// Returns files as the loader takes them, each name followed by the bytes.
const withNames = async (files) => (await Promise.all(files.map(async (file) => [file.name, await copyOf(file)]))).flat();

/// Asks for the unit of files. Returns its name, or nothing if the user does not want to go on.
async function askUnit(names, before) {
  const list = element("file-unit-value");
  element("file-unit-names").textContent = names.slice(0, 5).join(", ") + (names.length > 5 ? ` and ${names.length - 5} more` : "");
  list.value = before ?? recall("file-unit") ?? "";
  if (!list.value) list.value = "millimeter";
  if (!(await ask(element("file-unit")))) return undefined;
  if (!before) remember("file-unit", list.value);
  return list.value;
}

/// Adds files to take something from, one after the other. Materials and their images go with the OBJ file that uses them.
export async function addResources(files) {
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
  setSelected(nodesUsing(users), indices.length === 1 ? indices[0] : undefined);
  if (selected.size > 0) {
    revealed.emit([...selected][0]);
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
export async function useObject({ id, index, name, file, copy }, addsItem) {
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
  if (!addsItem) expectNode(undefined, object);
  else if (element("mode").value === "build") expectItems({ added: 1 });
  else if (element("mode").value === "resource") showBuild();
}

/// Lets a node use an image of the resources, or adds a texture with it.
export async function useImage({ id, name }, index) {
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
  expectNode(undefined, texture);
  // It can only be seen there
  if (element("graph-toggle").getAttribute("aria-expanded") !== "true") element("graph-toggle").click();
}

// What was shown before the preview
let beforePreview = ["build", ""];

/// Shows an object of a resource on its own, without changing the file.
function previewObject(object) {
  if (!source || isLost) return;
  const isShown = shownChoice[0] === "resource" && shownChoice[1].id === object.id && shownChoice[1].index === object.index;
  if (isShown && !loading) return;
  if (shownChoice[0] !== "resource") beforePreview = shownChoice;
  showResource(object);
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
  remember("resources", isFolded ? "folded" : "");
});
foldResources(recall("resources") === "folded");

summarized.on((summary, isNew) => showResources(summary.resources, isNew));
resourcesChanged.on((list) => showResources(list));
shown.on(showPreview);
