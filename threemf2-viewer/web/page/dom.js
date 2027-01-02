// Small helpers for the page itself.

export const element = (id) => document.getElementById(id);
export const canvas = element("canvas");

/// Returns what the browser has stored for the page under a name, or nothing.
export function recall(name) {
  try {
    return localStorage.getItem(name) ?? undefined;
  } catch {
    // The browser does not let the page store anything
    return undefined;
  }
}

/// Stores a text for the next visit, if the browser lets the page do so.
export function remember(name, value) {
  try {
    localStorage.setItem(name, value);
  } catch {
    // It is only used until the page is closed then
  }
}

/// Shows a dialog, and returns whether it was closed with "Save".
export function ask(dialog) {
  dialog.returnValue = "";
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => resolve(dialog.returnValue === "save"), { once: true });
  });
}

export function download(blob, name) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  // The browser may still be reading it
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
