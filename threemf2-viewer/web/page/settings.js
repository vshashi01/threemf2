// The settings that projects have as well: the unit and the build platform.

import { element, recall, remember } from "./dom.js";
import { createEvent } from "./events.js";
import { source, summarized } from "./file.js";
import { platformInput, platformSizes, setPlatform } from "./platform.js";
import { setFileUnit, updateUnit } from "./unit.js";

/// After the user has changed a setting of a project.
export const settingsChanged = createEvent();

// What was chosen while no project was open. Projects have settings of their own
export const preferences = { unit: "", platform: {} };
try {
  preferences.unit = recall("unit") ?? "";
  preferences.platform = JSON.parse(recall("platform") ?? null) ?? {};
} catch {
  // Nothing useful was stored
}

/// Remembers the settings after the user has changed them.
function keepSettings() {
  if (source?.isProject) {
    settingsChanged.emit();
    return;
  }
  preferences.unit = element("unit").value;
  preferences.platform = { shape: element("platform").value, ...platformSizes, origin: platformInput("origin").value };
  remember("unit", preferences.unit);
  remember("platform", JSON.stringify(preferences.platform));
}

/// Returns the settings as they are in a project file.
export function settingsText() {
  const shape = element("platform").value;
  const { width, depth, height, radius } = platformSizes;
  const origin = platformInput("origin").value;
  const platform = {
    cuboid: { shape, width, depth, height, origin },
    rounded: { shape: "roundedCuboid", width, depth, height, cornerRadius: radius, origin },
    cylinder: { shape, diameter: width, height, origin },
  }[shape];
  return JSON.stringify({ unit: element("unit").value || undefined, platform });
}

/// Uses the settings of a project, or those that were chosen before for everything else.
function adoptSettings(text) {
  if (text === undefined) {
    element("unit").value = preferences.unit;
    setPlatform(preferences.platform);
  } else {
    const { unit = "", platform } = JSON.parse(text);
    element("unit").value = unit;
    const { shape, width, diameter = width, cornerRadius, ...others } = platform ?? { shape: "" };
    setPlatform({ ...others, width: diameter, radius: cornerRadius, shape: shape === "roundedCuboid" ? "rounded" : shape });
  }
  if (!source) return;
  if (text !== undefined) source.isProject = true;
  if (source.isProject) source.savedSettings = settingsText();
}

summarized.on((summary, isNew) => {
  if (isNew) adoptSettings(summary.settings);
  setFileUnit(summary.unit);
});

element("unit").value = preferences.unit;
// Something else may have been stored
if (element("unit").selectedIndex < 0) element("unit").value = preferences.unit = "";
updateUnit();
setPlatform(preferences.platform);

element("unit").addEventListener("change", () => {
  updateUnit();
  keepSettings();
});
// After those of the platform itself
element("platform").addEventListener("change", keepSettings);
for (const name of [...Object.keys(platformSizes), "origin"]) platformInput(name).addEventListener("input", keepSettings);
