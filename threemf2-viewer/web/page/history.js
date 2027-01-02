// What can be undone, made again and saved.

import { element } from "./dom.js";
import { countChange, edit, edited, shownName, source, summarized } from "./file.js";
import { settingsChanged, settingsText } from "./settings.js";

// How many changes the menus list
const MAX_STEPS = 100;

/// Whether there is something to save. Projects also have settings.
export const isUnsaved = () =>
  Boolean(source?.isUnsaved || (source?.savedSettings !== undefined && source.savedSettings !== settingsText()));

// Whether a file is being written
export let isSaving = false;

/// Keeps the user from saving twice at once.
export function setSaving(isOn) {
  isSaving = isOn;
  updateHistory();
}

function updateHistory() {
  element("save-file").disabled = !isUnsaved() || isSaving;
  const [command, about] = source?.isProject
    ? ["Save project", "Saves everything that you work on, with the imported files"]
    : ["Save as", "Saves the file with your changes as 3MF"];
  element("save-file").title = `${command} (Ctrl+S)\n${about}`;
  element("save-file").ariaLabel = command;
  element("save-list").disabled = !source || isSaving;
  document.title = shownName ? `${isUnsaved() ? "• " : ""}${shownName} – 3MF viewer` : "3MF viewer";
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

/// Undoes or makes several changes again at once, so that the view only updates once.
const step = (method, count) =>
  edit(async (source) => {
    try {
      await source[method](count);
    } catch (error) {
      // Some of the steps may be done
      countChange();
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

export const mayClose = () =>
  !isUnsaved() || confirm("The changes to the current file are not saved. Close it anyway?");

for (const event of [summarized, edited, settingsChanged]) event.on(updateHistory);
