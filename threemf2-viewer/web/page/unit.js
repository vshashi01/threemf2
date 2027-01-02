// The unit that lengths are shown and entered in.

import { createUnit } from "../units.js";
import { element } from "./dom.js";
import { createEvent } from "./events.js";
import { change } from "./view.js";

let fileUnit = "millimeter";
// How lengths are shown and entered. The file keeps its own unit
export let unit = createUnit(fileUnit);

/// After all lengths have to be shown again.
export const unitChanged = createEvent();

/// Shows all lengths again, after the choice or the unit of the file changed.
export function updateUnit() {
  unit = createUnit(fileUnit, element("unit").value);
  element("unit").options[0].text = `As in the file (${createUnit(fileUnit).symbol})`;
  showUnit();
  const { size } = unit;
  change((viewer) => viewer.setGridUnit(size));
  unitChanged.emit();
}

/// Shows the unit below the view cube.
function showUnit() {
  const button = element("view-unit");
  const list = element("unit");
  // Without the symbol, which the button has
  const nameOf = (option) => option.text.replace(/ \(.*/, "");
  const names = [...list.options].slice(1);
  const name = nameOf(names.find(({ text }) => text.endsWith(`(${unit.symbol})`)));
  button.textContent = unit.symbol;
  button.title = `Unit: ${name}${list.value ? "" : ", as in the file"}\nAll lengths are in this unit. Click to choose another one`;
  button.ariaLabel = `Unit: ${name}. Choose another one`;
}

export function setFileUnit(name) {
  fileUnit = name;
  updateUnit();
}
