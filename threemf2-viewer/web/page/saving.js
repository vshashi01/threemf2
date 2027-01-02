// Saving the file as a project or 3MF.

import { STOPPED } from "../loader.js";
import { ask, download, element } from "./dom.js";
import { FILE, PROJECT, baseName, loading, renameFile, shownName, source } from "./file.js";
import { isSaving, isUnsaved, setSaving } from "./history.js";
import { CLOSE, messageText, showMessage } from "./message.js";
import { resources } from "./resource-panel.js";
import { settingsText } from "./settings.js";

/// Asks whether to save a file without some of its content.
function acceptLosses(losses) {
  element("losses-list").replaceChildren(
    ...losses.map((text) => Object.assign(document.createElement("li"), { textContent: text })),
  );
  return ask(element("losses"));
}

element("save-as-cancel").addEventListener("click", () => element("save-as").close());

// What the user has accepted after being asked to keep the resources
const KEEP_RESOURCES = "resources";

/// Writes a file where the user has chosen before.
async function write(target, bytes) {
  const writer = await target.createWritable();
  await writer.write(bytes);
  await writer.close();
}

/// Lets the user choose where to save a file, and stores it there. Returns `{ name, target }`, or nothing if the user
/// cancels. Not every browser has a `target`, which is for `write`.
async function store(bytes, name, { extension, type, about, title }) {
  const hasWindow = "showSaveFilePicker" in window;
  // Browsers only open the window right after a click, but writing a large file takes longer
  if (!hasWindow || !navigator.userActivation.isActive) {
    const input = element("save-as-name");
    element("save-as-title").textContent = title;
    element("save-as-place").hidden = hasWindow;
    input.value = name;
    const answer = ask(element("save-as"));
    input.focus();
    input.setSelectionRange(0, baseName(name).length);
    if (!(await answer)) return undefined;
    name = `${baseName(input.value.trim()).replace(/[\\/:*?"<>|]/g, "_") || "model"}${extension}`;
  }
  if (!hasWindow) {
    download(new Blob([bytes], { type }), name);
    return { name };
  }
  let target;
  try {
    target = await showSaveFilePicker({
      suggestedName: name,
      types: [{ description: about, accept: { [type]: [extension] } }],
    });
  } catch (error) {
    if (error.name === "AbortError") return undefined;
    throw error;
  }
  await write(target, bytes);
  return { name: target.name, target };
}

/// Saves everything as a project or 3MF file where the user wants, but a project that was saved before in the same place.
/// A 3MF file made from a project is only a copy, and the project stays open.
async function saveFile(kind = source?.isProject ? PROJECT : FILE, isAsked = false) {
  const from = source;
  // The last change may not have arrived yet
  await from?.edited();
  if (isSaving || !from || source !== from || !(isAsked || isUnsaved())) return;
  if (kind === FILE && !from.isProject && !resources.isEmpty() && !from.accepted.has(KEEP_RESOURCES)) {
    const dialog = element("keep-resources");
    if (dialog.open) return;
    if (await ask(dialog)) return saveFile(PROJECT, true);
    if (dialog.returnValue !== "file" || source !== from) return;
    // Once is enough
    from.accepted.add(KEEP_RESOURCES);
  }
  setSaving(true);
  const isCopy = kind === FILE && from.isProject;
  const base = baseName(shownName);
  let name = `${base}${kind.extension}`;
  if (isCopy) name = from.exportName ?? name;
  // Not the name of the opened file, so that it is not replaced by accident
  else if (kind === FILE) name = from.savedName ?? `${base}-edited.3mf`;
  const settings = kind === PROJECT ? settingsText() : undefined;
  const start = performance.now();
  let isWriting = true;
  let notice;
  const update = () => {
    // Other messages are more important
    if (!isWriting || loading || (messageText() && messageText() !== notice)) return;
    const seconds = Math.floor((performance.now() - start) / 1000);
    notice = `Writing ${name}…${seconds > 1 ? ` ${seconds} s` : ""}`;
    showMessage(notice, false, { name: "Cancel", run: () => from.stop() });
  };
  const timer = setInterval(update, 500);
  try {
    const file = await from.save(async (losses) => {
      // Projects are saved often. The same again is not worth a question, however often it happens in the file
      const keyOf = (text) => text.replace(/^\d+ /, "");
      const news = kind === PROJECT ? losses.filter((text) => !from.accepted.has(keyOf(text))) : losses;
      if (news.length === 0) return true;
      isWriting = false;
      const isAccepted = await acceptLosses(news);
      isWriting = true;
      if (isAccepted && kind === PROJECT) for (const text of news) from.accepted.add(keyOf(text));
      return isAccepted;
    }, settings);
    isWriting = false;
    if (messageText() === notice) showMessage("");
    let stored;
    if (file && kind === PROJECT && from.target && !isAsked) {
      await write(from.target, file.bytes);
      stored = { name: from.target.name, target: from.target };
    } else if (file) {
      stored = await store(file.bytes, name, kind);
    }
    if (stored && isCopy) {
      from.exportName = stored.name;
    } else if (stored) {
      from.markSaved(file.last, stored.name);
      if (kind === PROJECT) {
        from.isProject = true;
        from.savedSettings = settings;
        from.target = stored.target;
      }
      if (source === from) renameFile(stored.name);
    }
  } catch (error) {
    // Nothing to say if the user has stopped it, or has opened another file
    const isStopped = error.message === STOPPED;
    if (source === from && !isStopped) showMessage(`The file was not saved: ${error.message}`, true, CLOSE);
    else if (messageText() === notice) showMessage("");
  }
  clearInterval(timer);
  setSaving(false);
}
element("save-file").addEventListener("click", () => saveFile());
element("save-project-as").addEventListener("click", () => saveFile(PROJECT, true));
element("export-file").addEventListener("click", () => saveFile(FILE, true));
addEventListener("keydown", (event) => {
  if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== "s") return;
  // Not the page itself
  event.preventDefault();
  if (document.querySelector("dialog[open]")) return;
  // What is typed only counts once the field is left
  if (event.target.matches?.("#graph-fields input")) event.target.blur();
  saveFile();
});
