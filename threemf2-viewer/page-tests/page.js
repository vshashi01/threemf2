// Uses the page of the viewer like a person would: through what is on it, and not through its code.

const TIMEOUT = 60000;
const DEMOS = "demos/threemf2/tests/data/";

const nextFrame = () => new Promise((resolve) => setTimeout(resolve, 10));

/// Waits until a function returns something, and returns it.
export async function until(what, find) {
  const end = performance.now() + TIMEOUT;
  for (;;) {
    const found = find();
    if (found) return found;
    if (performance.now() > end) throw new Error(`waited too long until ${what}`);
    await nextFrame();
  }
}

export function check(isTrue, what) {
  if (!isTrue) throw new Error(`it is not true that ${what}`);
}

export function checkEqual(value, expected, what) {
  const [a, b] = [value, expected].map((value) => JSON.stringify(value));
  if (a !== b) throw new Error(`${what}: ${a} instead of ${b}`);
}

/// Opens the page with a test file, or without one. `settings` are what the browser has stored for the page.
export async function openPage(file, settings = {}) {
  document.querySelector("iframe")?.remove();
  localStorage.clear();
  for (const [name, value] of Object.entries({ "controls-hint": "seen", ...settings })) localStorage.setItem(name, value);
  const frame = document.createElement("iframe");
  frame.src = file ? `/?file=${DEMOS}${file}` : "/";
  document.body.append(frame);
  const page = new Page(frame);
  let watched;
  let failure;
  // The start of the page is over once it has its version
  await until("the page is ready", () => {
    // The first window is only there until the page is
    if (watched !== page.window && page.window.location.href !== "about:blank") {
      watched = page.window;
      watched.addEventListener("error", ({ message, filename }) => (failure = `${message} in ${filename}`), { capture: true });
    }
    if (failure) throw new Error(`the page does not start: ${failure}`);
    return page.find("#about-version:not([hidden])") || page.isFailed();
  });
  page.watch();
  if (file) await page.shown();
  else await until("the demo files are listed", () => page.find("#demos:not([hidden])"));
  page.checkNoError();
  return page;
}

class Page {
  #errors = [];

  constructor(frame) {
    this.frame = frame;
  }

  get window() {
    return this.frame.contentWindow;
  }

  get document() {
    return this.frame.contentDocument;
  }

  watch() {
    const { window } = this;
    window.confirm = () => true;
    window.addEventListener("error", ({ message }) => this.#errors.push(message));
    window.addEventListener("unhandledrejection", ({ reason }) => this.#errors.push(String(reason)));
    const report = window.console.error;
    window.console.error = (...values) => {
      this.#errors.push(values.join(" "));
      report.apply(window.console, values);
    };
    // Pointers that do not exist cannot be captured
    window.Element.prototype.setPointerCapture = () => {};
  }

  find(selector) {
    return this.document.querySelector(selector);
  }

  findAll(selector) {
    return [...this.document.querySelectorAll(selector)];
  }

  text(selector) {
    return this.find(selector).textContent.trim();
  }

  isFailed() {
    return Boolean(this.find("#message.error"));
  }

  checkNoError() {
    if (this.isFailed()) throw new Error(`the page says: ${this.text("#message-text")}`);
    if (this.#errors.length > 0) throw new Error(`an error was not handled: ${this.#errors[0]}`);
  }

  /// Waits until something is shown, and nothing is going on anymore.
  async shown() {
    await until("the file is shown", () => this.isFailed() || (this.find("#canvas.shown") && !this.text("#message-text")));
    this.checkNoError();
  }

  click(selector) {
    const button = typeof selector === "string" ? this.find(selector) : selector;
    check(button, `there is ${selector}`);
    check(!button.disabled, `${selector} can be clicked`);
    button.click();
  }

  key(key, options = {}, selector = "#canvas") {
    this.find(selector).dispatchEvent(new this.window.KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options }));
  }

  /// Sets the value of an input or list like a user.
  enter(selector, value) {
    const input = typeof selector === "string" ? this.find(selector) : selector;
    check(input, `there is ${selector}`);
    if (typeof value === "boolean") input.checked = value;
    else input.value = value;
    for (const type of ["input", "change"]) input.dispatchEvent(new this.window.Event(type, { bubbles: true }));
  }

  /// Chooses files in an input.
  choose(selector, ...files) {
    const transfer = new this.window.DataTransfer();
    for (const file of files) transfer.items.add(file);
    const input = this.find(selector);
    input.files = transfer.files;
    input.dispatchEvent(new this.window.Event("change", { bubbles: true }));
  }

  /// Sends an event of a pointer at fractions of the size of the 3D view.
  pointer(type, [x, y], options = {}) {
    const canvas = this.find("#canvas");
    const box = canvas.getBoundingClientRect();
    const isDown = type !== "pointerup";
    canvas.dispatchEvent(new this.window.PointerEvent(type, {
      pointerId: 1, pointerType: "mouse", isPrimary: true, bubbles: true, cancelable: true, button: type === "pointermove" ? -1 : 0,
      buttons: isDown ? 1 : 0, clientX: box.left + x * box.width, clientY: box.top + y * box.height, ...options,
    }));
  }

  clickView(place, options) {
    this.pointer("pointerdown", place, options);
    this.pointer("pointerup", place, options);
  }

  drag(from, to, options) {
    this.pointer("pointerdown", from, options);
    this.pointer("pointermove", [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2], options);
    this.pointer("pointermove", to, options);
    this.pointer("pointerup", to, options);
  }

  /// The names of the rows at the top of the tree.
  items() {
    return this.findAll("#tree > ul > li > .row > .name").map((name) => name.firstChild.textContent);
  }

  selected() {
    return this.findAll("#tree .row.selected .name").map((name) => name.firstChild.textContent);
  }

  /// Waits until the tree has a number of items, and nothing is going on anymore.
  async itemCount(count) {
    await until(`there are ${count} items, not ${this.items().length}`, () => this.isFailed() || this.items().length === count);
    await this.shown();
  }

  /// Lets everything that is saved end up here instead of on the disk.
  catchFiles() {
    const saved = [];
    this.window.showSaveFilePicker = async ({ suggestedName }) => ({
      name: suggestedName,
      createWritable: async () => ({
        write: async (bytes) => saved.push(new File([bytes], suggestedName)),
        close: async () => {},
      }),
    });
    return saved;
  }

  /// Saves with a button, and returns the file.
  async save(selector) {
    const saved = this.catchFiles();
    this.click(selector);
    // Without a real click, the page asks for the name itself
    await until("the file is saved", () => {
      const button = this.find("dialog[open] button[value=save]");
      if (button) button.click();
      return saved.length > 0;
    });
    await until("saving is over", () => !this.find("#save-list").disabled);
    this.checkNoError();
    return saved[0];
  }

  /// Opens a file with the button, and waits until it is shown.
  async open(file) {
    const title = this.document.title;
    this.choose("#file", file);
    await until(`${file.name} is open`, () => this.isFailed() || (this.document.title.includes(file.name) && this.document.title !== title));
    await this.shown();
  }
}
