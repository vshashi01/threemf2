// The menus of the toolbar, and the panels that can be folded.

import { stopTurn } from "./camera.js";
import { element, recall, remember } from "./dom.js";
import { toggleSeeThrough } from "./selection.js";
import { change } from "./view.js";

for (const button of document.querySelectorAll("[popovertarget]")) {
  const menu = element(button.getAttribute("popovertarget"));
  menu.addEventListener("beforetoggle", ({ newState }) => {
    if (newState !== "open") return;
    // Below the whole button if it has a part of its own for the menu
    const box = (button.closest(".split") ?? button).getBoundingClientRect();
    const below = innerHeight - box.bottom;
    const isAbove = below < 240 && box.top > below;
    menu.style.top = isAbove ? "auto" : `${box.bottom + 4}px`;
    menu.style.bottom = isAbove ? `${innerHeight - box.top + 4}px` : "auto";
    menu.style.maxHeight = `${(isAbove ? box.top : below) - 8}px`;
    const width = parseFloat(getComputedStyle(menu).width);
    menu.style.left = `${Math.max(4, Math.min(box.left, innerWidth - width - 4))}px`;
  });
  menu.addEventListener("submit", (event) => event.preventDefault());
  // Boxes and choices leave it open, so that several can be changed
  menu.addEventListener("click", ({ target }) => {
    if (target.matches("button")) menu.hidePopover();
  });
}

element("view-menu").addEventListener("click", ({ target }) => {
  const button = target.closest("button");
  if (!button) return;
  const [yaw, pitch] = button.value.split(",").map(Number);
  stopTurn();
  change((viewer) => viewer.setView(yaw, pitch));
});
element("fit").addEventListener("click", () => change((viewer) => viewer.fit()));
element("see-through").addEventListener("click", toggleSeeThrough);

function showSettings(isShown) {
  element("settings").hidden = !isShown;
  element("settings-toggle").setAttribute("aria-expanded", String(isShown));
}
element("settings-toggle").addEventListener("click", () => {
  const isShown = element("settings").hidden;
  showSettings(isShown);
  remember("settings", isShown ? "shown" : "");
});
showSettings(recall("settings") === "shown");

element("view-unit").addEventListener("click", () => {
  showSettings(true);
  element("unit").focus();
});

function collapseTree(isCollapsed) {
  element("tree-panel").classList.toggle("collapsed", isCollapsed);
  element("tree-toggle").setAttribute("aria-expanded", String(!isCollapsed));
  element("tree-toggle").title = isCollapsed ? "Show the objects and resources" : "Hide the objects and resources";
}
element("tree-toggle").addEventListener("click", () => {
  const isCollapsed = !element("tree-panel").classList.contains("collapsed");
  collapseTree(isCollapsed);
  remember("tree", isCollapsed ? "collapsed" : "");
});
collapseTree(recall("tree") === "collapsed");
