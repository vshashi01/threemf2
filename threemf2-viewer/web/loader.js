// Reads a 3MF or project file in a web worker, and changes it there.

/// The error of requests that did not finish because of `stop`.
export const STOPPED = "it was stopped";

const CRASH = "it cannot be read. It may be too large for the memory of the browser";

/// A file, and the worker that has read it. The worker only runs once it is needed, and starts again after a stop.
export class FileLoader {
  #file;
  #module;
  #isFast;
  #worker;
  /// Settles once the last request is done, but never fails.
  #last = Promise.resolve();
  /// What to call with the answers, in the order of the requests.
  #waiting = [];
  /// What was changed as `{ method, values, note }`, and what was undone since. A new worker reads the file as it was, and
  /// gets the changes again.
  #edits = [];
  #undone = [];
  /// The last change that is in a saved file.
  #saved;
  /// The name of the saved file.
  savedName;
  /// Whether this is a project, and its settings as they are in the saved file. Only the page uses these.
  isProject = false;
  savedSettings;
  /// Where the browser lets the page save the project again without asking.
  target;
  /// The name of the last 3MF file that was made from a project.
  exportName;
  /// What the user has agreed to lose in this project.
  accepted = new Set();
  /// Settles once the last change is done, but never fails.
  #lastEdit = Promise.resolve();

  /// `module` is the compiled WebAssembly module, so that every worker does not have to compile it. With `isFast`, the
  /// worker loads the build with the experimental fast reader instead.
  constructor(file, module, isFast = false) {
    this.#file = file;
    this.#module = module;
    this.#isFast = isFast;
  }

  /// Returns `{ settings, unit, objects, hasSlices, hasToolpaths, problems, graph, resources }`. Only projects have `settings`.
  open() {
    this.stop();
    this.#worker = new Worker(new URL("loader-worker.js", import.meta.url), { type: "module" });
    this.#worker.onmessage = ({ data }) => {
      if (data.isCrash) {
        this.stop(CRASH);
        return;
      }
      const { resolve, reject } = this.#waiting.shift();
      if (data.error !== undefined) reject(new Error(data.error));
      else resolve(data.result);
    };
    this.#worker.onerror = () => this.stop(CRASH);
    return this.#request({ file: this.#file, module: this.#module, isFast: this.#isFast, edits: this.#edits });
  }

  /// Returns the same as `open`, with all changes.
  summary() {
    return this.call("summary");
  }

  /// Calls a method of the `Loader`, and returns its result.
  async call(method, ...values) {
    if (!this.#worker) await this.open();
    return this.#request({ method, values });
  }

  /// Changes the file with a method of the `Loader`, such as `set` or `connect`, and returns its result. `note` is only
  /// kept for the history.
  edit({ method, values, note }) {
    return this.#inOrder(async () => {
      const result = await this.call(method, ...values);
      this.#edits.push({ method, values, note });
      this.#undone = [];
      return result;
    });
  }

  /// Takes the last changes back, or all if there are fewer.
  undo(count = 1) {
    return this.#inOrder(async () => {
      for (let i = 0; i < count && this.#edits.length > 0; i++) {
        await this.call("undo");
        this.#undone.push(this.#edits.pop());
      }
    });
  }

  /// Makes the last changes again that were taken back, or all if there are fewer.
  redo(count = 1) {
    return this.#inOrder(async () => {
      for (let i = 0; i < count && this.#undone.length > 0; i++) {
        const edit = this.#undone.at(-1);
        await this.call(edit.method, ...edit.values);
        this.#edits.push(this.#undone.pop());
      }
    });
  }

  /// Writes the file with all changes. `accept` gets the texts about what would be lost, and returns whether to go on.
  /// Returns the bytes, or nothing if it was not accepted. Call `markSaved` with the same `last` once they are stored.
  /// `settings` makes it a project file with these.
  save(accept, settings) {
    return this.#inOrder(async () => {
      // The user may replace the opened file, which cannot be read again then
      this.#file = new Blob([await this.#file.arrayBuffer()]);
      const losses = await this.call("losses");
      if (losses.length > 0 && !(await accept(losses))) return undefined;
      const bytes = await (settings === undefined ? this.call("save") : this.call("saveProject", settings));
      return { bytes, last: this.#edits.at(-1) };
    });
  }

  markSaved(last, name) {
    this.#saved = last;
    this.savedName = name;
  }

  /// Whether there are changes that are not in a saved file.
  get isUnsaved() {
    return this.#edits.at(-1) !== this.#saved;
  }

  /// The notes of the changes that `undo` takes back, starting with the next one.
  get undoNotes() {
    return this.#edits.map(({ note }) => note).reverse();
  }

  /// The notes of the changes that `redo` makes again, starting with the next one.
  get redoNotes() {
    return this.#undone.map(({ note }) => note).reverse();
  }

  /// Waits for all changes so far.
  edited() {
    return this.#lastEdit;
  }

  /// Waits for all requests so far, whatever their results are.
  idle() {
    return this.#last;
  }

  /// Frees the memory, and lets running requests fail.
  stop(reason = STOPPED) {
    this.#worker?.terminate();
    this.#worker = undefined;
    for (const { reject } of this.#waiting.splice(0)) reject(new Error(reason));
  }

  /// Lets every change see the history that the ones before it have left.
  #inOrder(change) {
    const result = this.#lastEdit.then(change);
    this.#lastEdit = result.catch(() => {});
    return result;
  }

  #request(message) {
    const result = new Promise((resolve, reject) => this.#waiting.push({ resolve, reject }));
    const settled = result.then(
      () => {},
      () => {},
    );
    this.#last = Promise.all([this.#last, settled]);
    this.#worker.postMessage(message);
    return result;
  }
}
