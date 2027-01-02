// The menu of the right button, a long touch and the button next to the selection.

import { onLongTouch } from "../long-touch.js";
import { stopTurn } from "./camera.js";
import { canvas, element } from "./dom.js";
import { canChangeItems, changeItems, combineItems } from "./items.js";
import { isMoving, toggleMoving } from "./moving.js";
import {
  addsAlways, chooseLevel, hidden, hideSelection, isInside, isolateSelection, nodes, revealed, seeThrough, select,
  selected, selectedToHide, setSelected, showEverything, toggleSeeThrough,
} from "./selection.js";
import { tool } from "./tools.js";
import { menuRequested } from "./tree.js";
import { change, hasScene, pick, toPlace, viewer } from "./view.js";

// The item that the others are cut from
let menuBase;

// Whether a finger or button is down. It may be released before the menu is there
let isTouched = false;
addEventListener("pointerdown", () => { isTouched = true; }, { capture: true });
for (const type of ["pointerup", "pointercancel"]) {
  addEventListener(type, () => {
    isTouched = false;
    dispatchEvent(new Event("touchrelease"));
  }, { capture: true });
}

/// Shows what can be done with the selection, or with everything if nothing is selected, at a point of the window. The
/// menu is for the node with the `index` if there is one. With `isHeld`, a finger is still there.
export function openSceneMenu(x, y, index, isHeld = false) {
  if (!hasScene()) return;
  const menu = element("scene-menu");
  if (menu.matches(":popover-open")) menu.hidePopover();
  // The browser would close it when the finger is released
  menu.popover = isHeld ? "manual" : "auto";
  menu.classList.toggle("held", isHeld);
  if (isHeld) {
    // Releasing the finger must not choose what is under it
    const release = () => setTimeout(() => menu.classList.remove("held"), 100);
    if (isTouched) addEventListener("touchrelease", release, { once: true });
    else release();
  }
  const chosen = [...selected].map((index) => nodes[index]);
  const has = chosen.length > 0;
  const isSolid = !(has ? chosen : nodes.filter((node) => !node.parent)).every((node) => isInside(seeThrough, node));
  const areItems = has && chosen.every((node) => !node.parent);
  const show = (value, isShown, name) => {
    const button = menu.querySelector(`[value=${value}]`);
    button.hidden = !isShown;
    if (name) button.firstElementChild.textContent = name;
  };
  menu.querySelector("b").textContent = chosen.length > 1 ? `${chosen.length} selected` : chosen[0]?.name ?? "Everything";
  const isSingle = chosen.length === 1;
  show("fit", true, has ? `Zoom to ${isSingle ? "it" : "them"}` : "Fit into the view");
  show("item", has && !areItems, `Select the whole item${isSingle ? "" : "s"}`);
  const isWhole = selectedToHide().every(({ index }) => selected.has(index));
  show("hide", has, isWhole ? "Hide" : "Hide the whole shape");
  show("isolate", has, !isWhole ? "Show only the whole shape" : isSingle ? "Show only this" : "Show only these");
  show("show", hidden.size > 0 || element("only-selected").checked);
  show("see-through", nodes.length > 0, isSolid ? "See-through" : "Solid");
  show("move", has && !(isMoving && !tool));
  show("copy", areItems && canChangeItems());
  show("remove", areItems && canChangeItems());
  menuBase = chosen.findLast((node) => index >= node.index && index < node.end) ?? chosen.at(-1);
  const canCombine = areItems && !isSingle && canChangeItems();
  show("union", canCombine);
  show("difference", canCombine, `Cut the other${chosen.length > 2 ? "s" : ""} from ${menuBase?.name}`);
  show("intersection", canCombine);
  menu.querySelector("hr").hidden = !(areItems && canChangeItems());
  menu.showPopover();
  const { width, height } = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(4, Math.min(x, innerWidth - width - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, innerHeight - height - 4))}px`;
  menu.querySelector("button:not([hidden])").focus();
}

/// Opens the menu for what is at a point of the window. It becomes the selection if it is not in it yet.
export async function openSceneMenuAt(x, y, isHeld = false) {
  const all = nodes;
  const part = nodes.length > 0 ? await pick(() => viewer.pick(...toPlace(x, y), "part")) : undefined;
  if (nodes !== all) return;
  if (part === undefined) {
    if (selected.size > 0 && !addsAlways) select(undefined, false);
  } else if (!isInside(selected, nodes[part])) {
    const index = chooseLevel(part, false);
    select(index, addsAlways);
    revealed.emit(index);
  }
  openSceneMenu(x, y, part, isHeld);
}

// What the browser does for other menus
addEventListener("pointerdown", ({ target }) => {
  const menu = element("scene-menu");
  if (menu.popover === "manual" && menu.matches(":popover-open") && !menu.contains(target)) menu.hidePopover();
}, { capture: true });
addEventListener("keydown", (event) => {
  const menu = element("scene-menu");
  if (event.key !== "Escape" || menu.popover !== "manual" || !menu.matches(":popover-open")) return;
  event.stopPropagation();
  menu.hidePopover();
}, { capture: true });

onLongTouch(element("tree"), (x, y, target) => {
  const row = target.closest(".row");
  const node = row && nodes.find((node) => node.row === row);
  if (!node) return;
  if (!isInside(selected, node)) select(node.index, addsAlways);
  openSceneMenu(x, y, node.index, true);
});
element("selection-actions").addEventListener("click", (event) => {
  // It would also open or close the details
  event.preventDefault();
  const { left, top } = event.currentTarget.getBoundingClientRect();
  openSceneMenu(left, top);
});

element("scene-menu").addEventListener("submit", (event) => event.preventDefault());
element("scene-menu").addEventListener("contextmenu", (event) => event.preventDefault());
element("scene-menu").addEventListener("click", ({ target }) => {
  const button = target.closest("button");
  if (!button) return;
  element("scene-menu").hidePopover();
  canvas.focus({ preventScroll: true });
  const actions = {
    fit: () => change((viewer) => viewer.fitSelection()),
    item: () => {
      const items = [...selected].map((index) => nodes.findLast((node) => !node.parent && node.index <= index).index);
      setSelected(items);
    },
    hide: hideSelection,
    isolate: isolateSelection,
    show: showEverything,
    "see-through": toggleSeeThrough,
    move: toggleMoving,
    union: () => combineItems("union", menuBase),
    difference: () => combineItems("difference", menuBase),
    intersection: () => combineItems("intersection", menuBase),
    copy: () => changeItems("copyItems"),
    remove: () => changeItems("removeItems"),
  };
  stopTurn();
  actions[button.value]();
});
menuRequested.on(openSceneMenu);
