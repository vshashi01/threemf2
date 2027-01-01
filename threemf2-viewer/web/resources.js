// Lists the files to take objects from, next to the objects of the build.

import { createUnit } from "./units.js";

/// The type of what is dragged from the list, as browsers only drag something with data.
const DRAG_TYPE = "application/x-threemf2-resource";

const keyOf = ({ part, id }) => `${part ?? ""}#${id}`;

function formatSize(bytes) {
  if (bytes < 1000) return `${bytes} B`;
  const [size, unit] = bytes < 1e6 ? [bytes / 1e3, "kB"] : [bytes / 1e6, "MB"];
  return `${size.toLocaleString("en", { maximumFractionDigits: size < 10 ? 1 : 0 })} ${unit}`;
}

/// Returns the nodes `{ part, id }` in the opened file that come from a resource.
export const usesOf = ({ copies, users }) => [...copies.map(({ copy }) => ({ part: undefined, id: copy })), ...users];

const create = (tag, values) => Object.assign(document.createElement(tag), values);

/// Shows resources as returned by the `Loader` in a list. `read` gets the id of one and returns a promise with its objects,
/// and `readImage` with the bytes of an image. `use` and `preview` get `{ id, index, name, file, copy }` of an object, where
/// `copy` is its id in the opened file if it was taken before. `use` also gets images as `{ id, name, isImage }`. `openMenu`
/// gets a resource and the button of its menu. `showUse` gets the nodes `{ part, id }` of something that is used, and its
/// name. `describeUse` returns a text about them.
export function createResources(list, { read, readImage, use, preview, openMenu, showUse, describeUse }) {
  let resources = [];
  // The objects of those that were opened, or the address of the image. They never change
  let objects = new Map();
  let opened = new Set();
  // What is shown in the 3D view as `id:index`
  let marked;
  let dragged;

  /// Returns a button that shows where nodes are used.
  function createUsed(name, nodes) {
    const button = create("button", { className: "used", textContent: "used", ariaLabel: `Show where ${name} is used` });
    // Only when it is needed, as others can change what uses them
    const describe = () => (button.title = `${describeUse(nodes)}\nClick to select it`);
    button.addEventListener("pointerenter", describe);
    button.addEventListener("focus", describe);
    button.addEventListener("click", () => showUse(nodes, name));
    return button;
  }

  function makeDraggable(row, what) {
    row.draggable = true;
    row.addEventListener("dragstart", (event) => {
      dragged = what;
      event.dataTransfer.setData(DRAG_TYPE, "");
      event.dataTransfer.effectAllowed = "copy";
      document.body.classList.add(what.isImage ? "drags-image" : "drags-resource");
    });
    row.addEventListener("dragend", () => {
      dragged = undefined;
      document.body.classList.remove("drags-image", "drags-resource");
    });
  }

  function createObject(resource, { name, kind, part, id }, index) {
    const copy = resource.copies.find((other) => keyOf(other) === keyOf({ part, id }))?.copy;
    const object = { id: resource.id, index, name, file: resource.name, copy };
    const row = create("div", { className: "row" });
    row.classList.toggle("selected", marked === `${resource.id}:${index}`);
    // Buttons cannot be dragged in every browser
    const title = create("span", {
      className: "name",
      tabIndex: 0,
      role: "button",
      textContent: name,
      title: `${name}, ${kind}${part ? ` in ${part}` : ""}\nClick to look at it, double-click to add it to the build, or drag it into the Nodes view`,
    });
    title.append(create("small", { textContent: ` ${kind}` }));
    const press = (event) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      event.preventDefault();
      preview(object);
    };
    // Not again for a double click
    title.addEventListener("click", (event) => event.detail < 2 && preview(object));
    title.addEventListener("dblclick", () => use(object));
    title.addEventListener("keydown", press);
    row.append(title);
    if (copy !== undefined) row.append(createUsed(name, [{ part: undefined, id: copy }]));
    const add = create("button", {
      textContent: "+",
      ariaLabel: `Add ${name} to the build`,
      title:
        copy === undefined
          ? "Adds it to the build, next to everything else"
          : "Adds another item to the build. It uses the object that is in the file already, with your changes to it",
    });
    add.addEventListener("click", () => use(object));
    row.append(add);
    makeDraggable(row, object);
    const entry = document.createElement("li");
    entry.append(row);
    return entry;
  }

  function createResource(resource) {
    const { id, name, size, unit } = resource;
    const isImage = resource.format === "image";
    const inside = isImage ? "the image" : "its objects";
    const isOpen = opened.has(id);
    const entry = document.createElement("li");
    const row = create("div", { className: "row" });
    const toggle = () => {
      if (!opened.delete(id)) opened.add(id);
      update();
    };
    const arrow = create("button", {
      className: "open",
      textContent: isOpen ? "▾" : "▸",
      ariaLabel: isImage ? `Image ${name}` : `Objects of ${name}`,
      title: `${isOpen ? "Hide" : "Show"} ${inside}`,
      ariaExpanded: String(isOpen),
    });
    arrow.addEventListener("click", toggle);
    const title = create(isImage ? "span" : "button", {
      className: "name",
      textContent: name,
      title: `${name}\n${isOpen ? "Hides" : "Shows"} ${inside}${isImage ? ". Drag it into the Nodes view to use it" : ""}`,
    });
    title.addEventListener("click", toggle);
    const symbol = unit ? `, ${createUnit(unit).symbol}` : "";
    title.append(create("small", { textContent: ` ${formatSize(size)}${symbol}` }));
    const menu = create("button", { textContent: "⋯", ariaLabel: `More for ${name}`, title: "Replace, rename, download or remove" });
    menu.setAttribute("aria-haspopup", "menu");
    menu.addEventListener("click", () => openMenu(resource, menu));
    row.append(arrow, title, menu);
    const nodes = usesOf(resource);
    if (nodes.length > 0) menu.before(createUsed(name, nodes));
    if (isImage) {
      const image = { id, name, isImage };
      const add = create("button", { textContent: "+", ariaLabel: `Add ${name} as a texture`, title: "Adds it to the Nodes view as a texture" });
      add.addEventListener("click", () => use(image));
      menu.before(add);
      makeDraggable(row, image);
    }
    entry.append(row);
    if (!isOpen) return entry;

    const inner = document.createElement("ul");
    const known = objects.get(id);
    if (known?.url) inner.append(create("img", { src: known.url, alt: name, draggable: false }));
    else if (Array.isArray(known)) inner.append(...known.map((object, index) => createObject(resource, object, index)));
    else inner.append(create("li", { className: "note", textContent: known ?? "Reading…" }));
    entry.append(inner);
    if (known === undefined) readInside(id, isImage);
    return entry;
  }

  const forget = (known) => known?.url && URL.revokeObjectURL(known.url);

  const reading = new Set();
  async function readInside(id, isImage) {
    if (reading.has(id)) return;
    reading.add(id);
    const current = objects;
    const versionOf = () => resources.find((resource) => resource.id === id)?.version;
    const version = versionOf();
    let result;
    try {
      result = isImage ? { url: URL.createObjectURL(new Blob([await readImage(id)])) } : await read(id);
    } catch (error) {
      result = `It cannot be read: ${error.message ?? error}`;
    }
    reading.delete(id);
    // Another file was opened in the meantime, or this one was replaced
    if (objects !== current || versionOf() !== version) {
      forget(result);
      return update();
    }
    objects.set(id, result);
    update();
  }

  function update() {
    const { scrollTop } = list;
    const focused = [...list.querySelectorAll("button, [tabindex]")].indexOf(document.activeElement);
    list.replaceChildren(...resources.map(createResource));
    if (resources.length === 0) {
      list.append(create("li", { className: "note", textContent: "Add 3MF, STL or OBJ files to take objects from, or images for textures. You can also drop them here." }));
    }
    list.scrollTop = scrollTop;
    if (focused >= 0) list.querySelectorAll("button, [tabindex]")[focused]?.focus({ preventScroll: true });
  }

  return {
    /// `isNew` is for those of another file. With `opensNew`, resources that were not there are opened.
    show(others, { isNew = false, opensNew = false } = {}) {
      const before = new Map(resources.map(({ id, version }) => [id, version]));
      resources = others;
      if (isNew) {
        objects.forEach(forget);
        objects = new Map();
        opened = new Set();
        reading.clear();
      }
      const ids = new Map(resources.map(({ id, version }) => [id, version]));
      // An id can be used for another file after an undo, or for another version
      for (const [id, version] of before) {
        if (ids.get(id) === version) continue;
        forget(objects.get(id));
        objects.delete(id);
      }
      if (opensNew) for (const id of ids.keys()) if (!before.has(id)) opened.add(id);
      update();
    },
    /// Marks what is shown in the 3D view, or nothing.
    mark(object) {
      const next = object && `${object.id}:${object.index}`;
      if (next === marked) return;
      marked = next;
      update();
    },
    has: (id) => resources.some((resource) => resource.id === id),
    isEmpty: () => resources.length === 0,
    dragged: () => dragged,
  };
}
