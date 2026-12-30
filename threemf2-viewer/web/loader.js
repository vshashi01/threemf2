// Reads a 3MF file in a web worker, and changes it there.

/// The error of requests that did not finish because of `stop`.
export const STOPPED = "it was stopped";

const CRASH = "it cannot be read. It may be too large for the memory of the browser";

/// A file, and the worker that has read it. The worker only runs once it is needed, and starts again after a stop.
export class FileLoader {
  #file;
  #module;
  #worker;
  /// Settles once the last request is done, but never fails.
  #last = Promise.resolve();
  /// What to call with the answers, in the order of the requests.
  #waiting = [];
  /// What was changed as `{ part, id, key, value, old, note }`, and what was undone since. A new worker reads the file as it
  /// was, and gets the changes again.
  #edits = [];
  #undone = [];
  /// The last change that is in a saved file.
  #saved;
  /// The name of the saved file.
  savedName;
  /// Settles once the last change is done, but never fails.
  #lastEdit = Promise.resolve();

  /// `module` is the compiled WebAssembly module, so that every worker does not have to compile it.
  constructor(file, module) {
    this.#file = file;
    this.#module = module;
  }

  /// Returns `{ objects, hasSlices, hasToolpaths, problems, graph }`.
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
    return this.#request({ file: this.#file, module: this.#module, edits: this.#edits });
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

  /// Changes a value, see `Loader.set`. `note` is only kept for the history.
  edit({ part, id, key, value, note }) {
    return this.#inOrder(async () => {
      const old = await this.call("set", part, id, key, value);
      this.#edits.push({ part, id, key, value, old, note });
      this.#undone = [];
    });
  }

  /// Takes the last changes back, or all if there are fewer.
  undo(count = 1) {
    return this.#inOrder(async () => {
      for (let i = 0; i < count && this.#edits.length > 0; i++) {
        const edit = this.#edits.at(-1);
        await this.call("restore", edit.part, edit.id, edit.key, edit.old);
        this.#undone.push(this.#edits.pop());
      }
    });
  }

  /// Makes the last changes again that were taken back, or all if there are fewer.
  redo(count = 1) {
    return this.#inOrder(async () => {
      for (let i = 0; i < count && this.#undone.length > 0; i++) {
        const edit = this.#undone.at(-1);
        await this.call("set", edit.part, edit.id, edit.key, edit.value);
        this.#edits.push(this.#undone.pop());
      }
    });
  }

  /// Writes the file with all changes. `accept` gets the texts about what would be lost, and returns whether to go on.
  /// Returns the bytes, or nothing if it was not accepted. Call `markSaved` with the same `last` once they are stored.
  save(accept) {
    return this.#inOrder(async () => {
      // The user may replace the opened file, which cannot be read again then
      this.#file = new Blob([await this.#file.arrayBuffer()]);
      const losses = await this.call("losses");
      if (losses.length > 0 && !(await accept(losses))) return undefined;
      return { bytes: await this.call("save"), last: this.#edits.at(-1) };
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
