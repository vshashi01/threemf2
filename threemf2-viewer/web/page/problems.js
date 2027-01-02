// What is ignored or shown differently than the file intends.

import { element } from "./dom.js";
import { shown } from "./file.js";

/// Lists what is ignored or shown differently than the file intends.
function showProblems(problems) {
  const list = element("problems");
  const texts = JSON.stringify(problems);
  if (list.dataset.texts === texts) return;
  list.dataset.texts = texts;
  list.hidden = problems.length === 0;
  list.open = false;
  const count = problems.length === 1 ? "1 problem" : `${problems.length} problems`;
  list.querySelector("summary").textContent = `${count} in this file`;
  const items = problems.map((text) => {
    const item = document.createElement("li");
    item.textContent = text;
    return item;
  });
  list.querySelector("ul").replaceChildren(...items);
}
shown.on(({ problems }) => showProblems(problems));
