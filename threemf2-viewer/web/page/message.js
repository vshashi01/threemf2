// The message over the view.

import { element } from "./dom.js";

/// Shows a text over the view, with a button if there is an `action` of `{ name, run }`.
export function showMessage(text, isError = false, action = undefined) {
  const button = element("message-action");
  // Only what changes is touched, as the button may be about to be clicked
  if (messageText() !== text) element("message-text").textContent = text;
  element("message").classList.toggle("error", isError);
  button.hidden = !action;
  if (action && button.textContent !== action.name) button.textContent = action.name;
  button.onclick = action?.run;
}

export const messageText = () => element("message-text").textContent;

export const RELOAD = { name: "Reload the page", run: () => location.reload() };
export const CLOSE = { name: "Close", run: () => showMessage("") };
