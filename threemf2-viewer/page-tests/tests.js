// The tests of the page. `examples/test_page.rs` runs them in a browser and prints what they report.

import { check, checkEqual, openPage, until } from "./page.js";

const ASSEMBLY = "mesh-composedpart.3mf";
const BOOLEANS = "mesh-booleans-operations-material.3mf";
const SLICES = "mesh-slice.3mf";

const MIDDLE = [0.5, 0.5];

/// A pyramid as a text STL file.
function createStl() {
  const [a, b, c, d] = ["0 0 0", "10 0 0", "0 10 0", "0 0 10"];
  const facets = [[a, c, b], [a, b, d], [a, d, c], [b, c, d]];
  const lines = facets.map((corners) => {
    const vertices = corners.map((corner) => `vertex ${corner}`).join("\n");
    return `facet normal 0 0 0\nouter loop\n${vertices}\nendloop\nendfacet`;
  });
  return new File([`solid pyramid\n${lines.join("\n")}\nendsolid pyramid\n`], "pyramid.stl");
}

/// Duplicates the first item of the tree.
async function duplicate(page) {
  const count = page.items().length;
  page.click("#tree > ul > li > .row > .name");
  page.key("d", { ctrlKey: true });
  await page.itemCount(count + 1);
}

/// Opens the Nodes view and chooses what is found first.
async function chooseNode(page, text) {
  if (page.find("#graph").hidden) page.click("#graph-toggle");
  page.enter("#graph-search", text);
  page.key("Enter", {}, "#graph-search");
  await until(`there are fields for ${text}`, () => page.find("#graph-fields:not([hidden]) input"));
}

const TESTS = {
  async "opens a file"() {
    const page = await openPage(ASSEMBLY);
    check(page.items().length > 0, "the tree has items");
    check(page.document.title.startsWith("mesh-composedpart.3mf"), "the title has the name of the file");
    check(page.find("#undo").disabled && page.find("#save-file").disabled, "nothing was changed");
    checkEqual(page.find("#mode").value, "build", "mode");
  },

  async "opens a demo file and clears it"() {
    const page = await openPage();
    const demo = await until("there is a demo", () => page.find("#demos-menu button"));
    page.click(demo);
    await page.shown();
    check(page.items().length > 0, "the tree has items");
    page.click("#clear");
    await until("the page is empty", () => page.items().length === 0 && !page.find("#canvas.shown"));
    check(page.text("#message-text").startsWith("Open a 3MF file"), "the page is as in the beginning");
    page.checkNoError();
  },

  async "says what is wrong with a broken file"() {
    const page = await openPage(ASSEMBLY);
    page.choose("#file", new File(["not a package"], "broken.3mf"));
    await until("there is an error", () => page.isFailed());
    check(page.text("#message-text").startsWith("broken.3mf"), "the message names the file");
    check(page.items().length > 0, "the file before is still there");
  },

  async "selects in the tree and the 3D view"() {
    const page = await openPage(ASSEMBLY);
    page.click("#tree .row > .name");
    await until("there are details", () => !page.find("#details").hidden);
    checkEqual(page.selected(), [page.items()[0]], "selected");
    page.key("Escape");
    await until("there are no details", () => page.find("#details").hidden);
    page.drag([0.02, 0.02], [0.98, 0.98]);
    await until("the frame has selected something", () => page.selected().length > 0);
    page.key("Escape");
    checkEqual(page.selected(), [], "selected after Escape");
    page.key("a", { ctrlKey: true });
    check(page.selected().length > 0, "everything is selected");
    await until("there are details", () => !page.find("#details").hidden);
    page.checkNoError();
  },

  async "selects what is clicked, and its part with the second click"() {
    const page = await openPage(BOOLEANS);
    // In the middle of the view
    page.click("#tree > ul > li > .row > .name");
    page.key("f");
    page.key("Escape");
    page.clickView(MIDDLE);
    const first = await until("something is selected", () => page.find("#tree .row.selected"));
    page.clickView(MIDDLE);
    await until("something inside is selected", () => {
      const second = page.find("#tree .row.selected");
      return second && second !== first && first.parentElement.contains(second);
    });
    page.checkNoError();
  },

  async "survives quick changes of the selection"() {
    const page = await openPage(ASSEMBLY);
    for (let i = 0; i < 30; i++) {
      page.click("#tree .row > .name");
      if (i % 3 === 0) await new Promise((resolve) => setTimeout(resolve, 5));
      page.key("Escape");
    }
    await until("nothing is selected", () => page.find("#details").hidden);
    await new Promise((resolve) => setTimeout(resolve, 300));
    page.checkNoError();
  },

  async "hides and shows objects"() {
    const page = await openPage(ASSEMBLY);
    page.click("#tree .row > .name");
    page.key("h");
    check(page.find("#tree .row.off"), "the object is hidden");
    page.key("H", { shiftKey: true });
    check(!page.find("#tree .row.off"), "the object is shown again");
    await page.shown();
  },

  async "duplicates, deletes, undoes and redoes"() {
    const page = await openPage(ASSEMBLY);
    const count = page.items().length;
    await duplicate(page);
    checkEqual(page.selected().length, 1, "number of selected copies");
    check(page.document.title.startsWith("•"), "the title shows that something is not saved");
    page.key("Delete");
    await page.itemCount(count);
    page.key("z", { ctrlKey: true });
    await page.itemCount(count + 1);
    page.key("z", { ctrlKey: true });
    await page.itemCount(count);
    check(page.find("#undo").disabled, "there is nothing to undo");
    page.key("y", { ctrlKey: true });
    await page.itemCount(count + 1);
  },

  async "joins two items from the menu"() {
    const page = await openPage();
    page.click("#new-project");
    await until("there is a project", () => !page.find("#import").disabled);
    page.choose("#resource-files", createStl());
    const unit = await until("the page asks for the unit", () => page.find("#file-unit[open] button[value=save]"));
    page.click(unit);
    const add = await until("the object is listed", () => page.find("#resources ul button[aria-label$='to the build']"));
    page.click(add);
    await page.itemCount(1);
    await duplicate(page);
    page.key("a", { ctrlKey: true });
    await until("both are selected", () => page.selected().length === 2);
    page.click("#selection-actions");
    page.click("#scene-menu [value=union]");
    await page.itemCount(1);
    page.key("z", { ctrlKey: true });
    await page.itemCount(2);
  },

  async "changes a name in the Nodes view"() {
    const page = await openPage(ASSEMBLY);
    await chooseNode(page, page.items()[0]);
    const input = page.find("#graph-fields input[type=text]");
    const before = input.value;
    page.enter(input, "Renamed by the test");
    await until("the tree has the name", () => page.items().includes("Renamed by the test") || page.text("#edit-error"));
    checkEqual(page.text("#edit-error"), "", "error");
    page.click("#undo");
    await until("the name is back", () => !page.items().includes("Renamed by the test"));
    await page.shown();
    check(before !== "Renamed by the test", "the name was another one");
  },

  async "refuses changes that a file must not have"() {
    const page = await openPage(BOOLEANS);
    const isPart = (row) => /base|operand/.test(row.querySelector("small").textContent);
    page.findAll("#tree .open[aria-expanded=false]").forEach((button) => button.click());
    const row = page.findAll("#tree .row").find(isPart);
    check(row, "there is a part of a boolean shape");
    page.click("#graph-toggle");
    page.click(row.querySelector(".name"));
    const type = await until("there is a type", () =>
      page.findAll("#graph-fields select").find((list) => [...list.options].some(({ value }) => value === "support")));
    page.enter(type, "support");
    await until("there is an error", () => page.text("#edit-error").startsWith("Not changed"));
    check(page.find("#undo").disabled, "nothing was changed");
    await until("the type is as before", () => type.value === "model");
  },

  async "shows the handles for a selected item"() {
    const page = await openPage(ASSEMBLY);
    page.click("#tree > ul > li > .row > .name");
    page.key("t");
    await until("the handles are there", () => !page.find("#gizmo").hidden && page.find("#gizmo svg *"));
    page.key("t");
    await until("the handles are gone", () => page.find("#gizmo").hidden);
    await page.shown();
  },

  async "saves a file that can be opened again"() {
    const page = await openPage(ASSEMBLY);
    await duplicate(page);
    const items = page.items();
    const file = await page.save("#save-file");
    checkEqual(file.name, "mesh-composedpart-edited.3mf", "name of the file");
    check(page.find("#save-file").disabled, "everything is saved");
    await page.open(new File([file], "again.3mf"));
    checkEqual(page.items(), items, "items");
  },

  async "saves a project with its resources and settings"() {
    const page = await openPage();
    page.click("#new-project");
    await until("there is a project", () => !page.find("#import").disabled);
    page.choose("#resource-files", createStl());
    page.click(await until("the page asks for the unit", () => page.find("#file-unit[open] button[value=save]")));
    page.click(await until("the object is listed", () => page.find("#resources ul button[aria-label$='to the build']")));
    await page.itemCount(1);
    page.enter("#unit", "inch");
    page.enter("#platform", "cylinder");
    checkEqual(page.text("#view-unit"), "in", "unit");
    const file = await page.save("#save-file");
    check(file.name.endsWith(".threemf2proj"), "it is a project");
    page.enter("#unit", "meter");
    page.enter("#platform", "");
    await page.open(new File([file], "again.threemf2proj"));
    checkEqual(page.items().length, 1, "items");
    check(page.text("#resources").includes("pyramid.stl"), "the resource is there");
    checkEqual([page.find("#unit").value, page.find("#platform").value], ["inch", "cylinder"], "settings");
  },

  async "imports objects of another file"() {
    const page = await openPage(ASSEMBLY);
    const count = page.items().length;
    const answer = await fetch(`/demos/threemf2/tests/data/${BOOLEANS}`);
    page.choose("#import-file", new File([await answer.blob()], "other.3mf"));
    const accept = await until("the objects are listed", () => page.find("#import-objects[open] #import-accept"));
    page.enter("#import-items", true);
    page.click(accept);
    await until("there are more items", () => page.isFailed() || page.items().length > count);
    await page.shown();
  },

  async "previews a resource and goes back"() {
    const page = await openPage(ASSEMBLY);
    const items = page.items();
    page.choose("#resource-files", createStl());
    page.click(await until("the page asks for the unit", () => page.find("#file-unit[open] button[value=save]")));
    page.click(await until("the object is listed", () => page.find("#resources ul .name")));
    await until("the preview is there", () => !page.find("#preview-bar").hidden);
    await page.shown();
    page.click("#preview-close");
    await until("the build is back", () => page.find("#preview-bar").hidden);
    await page.shown();
    checkEqual(page.items(), items, "items");
  },

  async "shows objects and slices"() {
    const page = await openPage(SLICES);
    page.enter("#mode", "objects");
    await until("the object is shown", () => page.find("body.shows-object"));
    await page.shown();
    page.enter("#mode", "slices");
    await until("there are layers", () => !page.find("#layer-bar").hidden);
    await page.shown();
    const before = page.text("#layer-text");
    page.key("PageDown");
    check(page.text("#layer-text") !== before, "another layer is shown");
    page.enter("#mode", "build");
    await until("the layers are gone", () => page.find("#layer-bar").hidden);
    await page.shown();
  },

  async "cuts, measures and looks from a side"() {
    const page = await openPage(ASSEMBLY);
    page.click("#section-menu [value='0,0,1']");
    check(!page.find("#section-settings").hidden, "the section has settings");
    page.enter("#section-position", "0.3");
    page.click("#section-menu [name=plane]");
    check(page.find("#section-settings").hidden, "the section is off");
    page.key("r");
    checkEqual(page.find("#measure").getAttribute("aria-pressed"), "true", "ruler is on");
    page.key("Escape");
    checkEqual(page.find("#measure").getAttribute("aria-pressed"), "false", "ruler is on");
    page.key("5");
    page.key("f");
    page.drag(MIDDLE, [0.6, 0.6], { altKey: true });
    await new Promise((resolve) => setTimeout(resolve, 500));
    await page.shown();
  },

  async "opens the menu with a long touch"() {
    const page = await openPage(ASSEMBLY);
    const finger = { pointerType: "touch" };
    page.pointer("pointerdown", MIDDLE, finger);
    await until("the menu is open", () => page.find("#scene-menu:popover-open"));
    page.pointer("pointerup", MIDDLE, finger);
    await new Promise((resolve) => setTimeout(resolve, 200));
    check(page.find("#scene-menu:popover-open"), "the menu stays open");
    page.click("#scene-menu [value=fit]");
    check(!page.find("#scene-menu:popover-open"), "the menu is closed");
    await page.shown();
  },

  async "remembers settings"() {
    const page = await openPage(ASSEMBLY, { unit: "inch", theme: "dark", graph: "shown", tree: "collapsed" });
    checkEqual(page.text("#view-unit"), "in", "unit");
    checkEqual(page.document.documentElement.dataset.theme, "dark", "theme");
    check(!page.find("#graph").hidden, "the nodes are shown");
    check(page.find("#tree-panel.collapsed"), "the tree is hidden");
    page.enter("#unit", "centimeter");
    checkEqual(localStorage.getItem("unit"), "centimeter", "stored unit");
    await page.shown();
  },

  async "reads with the fast reader"() {
    const page = await openPage(ASSEMBLY, { "fast-read": "on" });
    check(page.items().length > 0, "the tree has items");
    await duplicate(page);
  },

  async "saves an image"() {
    const page = await openPage(ASSEMBLY);
    let image;
    page.window.URL.createObjectURL = (blob) => {
      image = blob;
      return "about:blank#";
    };
    page.window.HTMLAnchorElement.prototype.click = () => {};
    page.click("#save-menu [value='1']");
    await until("the image is there", () => image || page.isFailed());
    page.checkNoError();
    checkEqual(image.type, "image/png", "type");
    const { width, height } = await createImageBitmap(image);
    check(width > 100 && height > 100, "the image has a size");
  },
};

const report = (text) => fetch("/", { method: "POST", body: text });

const options = new URLSearchParams(location.search);
const only = options.get("only") ?? "";
// Drawing without a graphics card takes much longer
if (options.has("small")) document.body.classList.add("small");
/// Waits until the browser offers a graphics card. Right after its start, it can say that there is none.
async function waitForGpu() {
  for (let attempt = 0; attempt < 60; attempt++) {
    if (await navigator.gpu?.requestAdapter().catch(() => null)) return;
    await new Promise((resolve) => setTimeout(resolve, 500));
  }
  await report("The browser has no WebGPU, so most tests will fail");
}

await waitForGpu();
const names = Object.keys(TESTS).filter((name) => name.includes(only));
let failures = 0;
for (const name of names) {
  const start = performance.now();
  try {
    await TESTS[name]();
    await report(`ok      ${name} (${Math.round(performance.now() - start)} ms)`);
  } catch (error) {
    failures += 1;
    await report(`FAILED  ${name}: ${error.message ?? error}`);
  }
}
if (names.length === 0) await report("end: there is no test with this name");
else await report(failures > 0 ? `end: ${failures} of ${names.length} tests failed` : "end: passed");
