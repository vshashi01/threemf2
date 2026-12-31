// The fields to change the chosen node, next to the graph.

/// How many groups of fields are shown at once.
export const PAGE_SIZE = 50;

const TYPES = [
  ["model", "Model"],
  ["solidsupport", "Solid support"],
  ["support", "Support"],
  ["surface", "Surface"],
  ["other", "Other"],
];
const OPERATIONS = [
  ["union", "Union"],
  ["difference", "Difference"],
  ["intersection", "Intersection"],
];
const TILINGS = [
  ["wrap", "Repeat"],
  ["mirror", "Repeat mirrored"],
  ["clamp", "Extend the edge"],
  ["none", "None"],
];
// What can be chosen for some kinds of fields, and what it means
const CHOICES = {
  type: { options: TYPES },
  operation: { options: OPERATIONS },
  channel: {
    options: [
      ["R", "Red"],
      ["G", "Green"],
      ["B", "Blue"],
      ["A", "Alpha"],
    ],
    title: "Which color of the image raises the surface",
  },
  tiling: { options: TILINGS, title: "What is outside of the image. U goes across, and V up" },
  filter: {
    options: [
      ["auto", "Automatic"],
      ["linear", "Smooth"],
      ["nearest", "Steps"],
    ],
    title: "What is between the pixels of the image",
  },
};
const LENGTHS = {
  height: "How far white raises the surface. Black leaves it where it is",
  offset: "Moves the whole surface, also where the image is black",
};
const AXES = ["X", "Y", "Z"];

/// Whether angles in degrees turn things the same way, as there are always several that do.
function isSameRotation(one, other) {
  // Where the axes point to, turned around X, then Y, then Z
  const axes = (angles) => {
    const [x, y, z] = angles.map((angle) => (angle * Math.PI) / 180);
    const [sx, cx, sy, cy, sz, cz] = [x, y, z].flatMap((angle) => [Math.sin(angle), Math.cos(angle)]);
    return [cz * cy, sz * cy, -sy, cz * sy * sx - sz * cx, sz * sy * sx + cz * cx, cy * sx];
  };
  const target = axes(other);
  return axes(one).every((value, i) => Math.abs(value - target[i]) < 1e-5);
}

const create = (name, properties = {}, ...children) => {
  const element = Object.assign(document.createElement(name), properties);
  element.append(...children);
  return element;
};

const keyOf = ({ part, id, key, kind, group }) => JSON.stringify([part, id, key, kind, group]);

/// Describes the new value of a field for the history, with lengths in a unit from units.js.
export function describeEdit({ kind, label }, value, unit) {
  let text = value;
  if (kind === "position") text = `${value.split(" ").map((length) => unit.fromFile(Number(length))).join(", ")} ${unit.symbol}`;
  else if (kind === "rotation") text = value.split(" ").map((angle) => `${angle}°`).join(", ");
  else if (kind === "length") text = `${unit.fromFile(Number(value))} ${unit.symbol}`;
  else if (CHOICES[kind]) text = CHOICES[kind].options.find(([name]) => name === value)?.[1] ?? value;
  return `${label}: ${text || "none"}`;
}

/// Creates the inputs of a field. Returns its row, and a function that sets its value.
function createField(field, edit, replaceImage) {
  const name = field.group ? `${field.label}, ${field.group}` : field.label;
  const isRotation = field.kind === "rotation";
  if (field.kind === "position" || isRotation) {
    // The numbers of the file, and the unit that they are shown in
    let stored = [];
    let unit;
    const shown = (number) => (isRotation ? number : String(unit.fromFile(Number(number))));    const inputs = AXES.map((axis) =>
      create("input", {
        type: "number",
        step: "any",
        required: true,
        ariaLabel: `${axis} of ${name}`,
        title: isRotation ? `Degrees around ${axis}` : axis,
      }),
    );
    for (const input of inputs) {
      input.addEventListener("change", () => {
        const wrong = inputs.find((input) => !input.checkValidity());
        if (wrong) wrong.reportValidity();
        else if (isRotation) edit(field, inputs.map((input) => input.value).join(" "));
        else {
          // Those that were not touched stay exactly as they are in the file
          const read = ({ value }, i) => (value === shown(stored[i]) ? stored[i] : unit.toFile(Number(value)));
          edit(field, inputs.map(read).join(" "));
        }
      });
    }
    const label = create("span", { textContent: field.label });
    const row = create("div", { className: "field numbers" }, label, ...inputs);
    if (isRotation) row.title = "In degrees, around X, then Y, then Z. The position stays";
    const set = (value, shownUnit) => {
      const numbers = value.split(" ");
      // Angles that were entered stay, even if the file has others for the same rotation
      const isEntered = isRotation && inputs.every((input) => input.value !== "");
      if (isEntered && isSameRotation(inputs.map((input) => Number(input.value)), numbers.map(Number))) return;
      [stored, unit] = [numbers, shownUnit];
      if (!isRotation) label.replaceChildren(field.label, create("small", { textContent: ` ${unit.symbol}` }));
      numbers.forEach((number, i) => (inputs[i].value = shown(number)));
    };
    return { row, inputs, set };
  }

  if (field.kind === "image") {
    const button = create("button", { type: "button", title: "Replace the image\nLets you choose a PNG or JPEG file to use instead" });
    button.addEventListener("click", () => replaceImage(field));
    const row = create("div", { className: "field" }, create("span", { textContent: field.label }), button);
    return { row, inputs: [button], set: (value) => (button.textContent = value ? `Replace ${value}…` : "Choose…") };
  }

  const label = create("span", { textContent: field.label });
  let input;
  let set;
  let read = () => input.value;
  if (CHOICES[field.kind]) {
    const { options, title = "" } = CHOICES[field.kind];
    input = create("select", { title }, ...options.map(([value, text]) => new Option(text, value)));
    set = (value) => (input.value = value);
  } else if (field.kind === "length") {
    // The number of the file, which stays as it is if only the unit changes
    let stored = "0";
    let unit;
    input = create("input", { type: "number", step: "any", required: true, title: LENGTHS[field.key] ?? "" });
    set = (value, shownUnit) => {
      [stored, unit] = [value, shownUnit];
      input.value = String(unit.fromFile(Number(value)));
      label.replaceChildren(field.label, create("small", { textContent: ` ${unit.symbol}` }));
    };
    read = () => (input.value === String(unit.fromFile(Number(stored))) ? stored : String(unit.toFile(Number(input.value))));
  } else if (field.kind === "number") {
    input = create("input", { type: "number", min: 1, step: 1, title: "Which color of the group everything without its own has" });
    set = (value) => (input.value = value);
  } else if (field.kind === "count") {
    input = create("input", { type: "number", min: 1, max: 10000, step: 1, required: true, title: "New ones are placed next to the others" });
    set = (value) => (input.value = value);
  } else if (field.kind === "color") {
    // The browser has no input for how opaque a color is, so this stays as it is
    let opacity = "";
    input = create("input", { type: "color" });
    set = (value) => {
      input.value = value.slice(0, 7).toLowerCase() || "#000000";
      opacity = value.slice(7);
    };
    read = () => input.value + opacity;
  } else {
    input = create("input", { type: "text" });
    set = (value) => (input.value = value);
  }
  input.ariaLabel = name;
  input.addEventListener("change", () => {
    if (input.checkValidity()) edit(field, read());
    else input.reportValidity();
  });
  const row = create("label", { className: "field" }, label, input);
  return { row, inputs: [input], set };
}

/// Fills an element with fields. `edit` is called with a field and its new value, `remove` with a field of a place to
/// remove, `replaceImage` with a field for an image, and `turn` with the first group to show when another page is chosen.
export function createNodeFields(area, { edit, remove, replaceImage, turn }) {
  let shown = [];
  let signature = "";

  return {
    /// Shows what `Loader.fields` returned for groups from `first`, or nothing. Lengths are in a unit from units.js.
    show: (page, unit, first = 0) => {
      const fields = page?.fields ?? [];
      area.hidden = fields.length === 0;
      const next = JSON.stringify([first, page?.groupCount, fields.map(keyOf)]);
      // The same inputs stay, so that the keyboard does not lose its place
      if (next !== signature) {
        signature = next;
        shown = fields.map((field) => createField(field, edit, replaceImage));
        const parts = [];
        fields.forEach((field, i) => {
          if (field.group && field.group !== fields[i - 1]?.group) {
            const title = create("h3", {}, create("span", { textContent: field.group }));
            if (/^(item|component|operand)\./.test(field.key)) {
              const name = `Remove ${field.group}`;
              const button = create("button", { type: "button", textContent: "✕", title: name, ariaLabel: name });
              button.addEventListener("click", () => remove(field));
              title.append(button);
            }
            parts.push(title);
          }
          parts.push(shown[i].row);
        });
        if (page?.groupCount > PAGE_SIZE) {
          const last = Math.min(first + PAGE_SIZE, page.groupCount);
          const button = (textContent, disabled, target) => {
            const element = create("button", { type: "button", textContent, disabled });
            element.addEventListener("click", () => turn(target));
            return element;
          };
          parts.push(
            create(
              "div",
              { className: "pages" },
              button("‹ Previous", first === 0, first - PAGE_SIZE),
              `${first + 1}–${last} of ${page.groupCount.toLocaleString("en")}`,
              button("Next ›", last === page.groupCount, first + PAGE_SIZE),
            ),
          );
        }
        area.replaceChildren(...parts);
        area.scrollTop = 0;
      }
      fields.forEach((field, i) => shown[i].set(field.value, unit));
    },
  };
}
