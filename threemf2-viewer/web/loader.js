// Reads a 3MF file in a web worker.

const CRASH = "it cannot be read. It may be too large for the memory of the browser";

/// A file, and the worker that has read it. The worker only runs once it is needed, and starts again after a stop.
export class FileLoader {
  #file;
  #module;
  #worker;
  /// Settles once the last request is done, but never fails.
  #last = Promise.resolve();
  #reject;

  /// `module` is the compiled WebAssembly module, so that every worker does not have to compile it.
  constructor(file, module) {
    this.#file = file;
    this.#module = module;
  }

  /// Returns `{ objects, hasSlices, hasToolpaths, problems, graph }`.
  open() {
    this.stop();
    this.#worker = new Worker(new URL("loader-worker.js", import.meta.url), { type: "module" });
    return this.#request({ file: this.#file, module: this.#module });
  }

  /// Calls a method of the `Loader` that prepares something, and returns its result.
  async prepare(method, ...values) {
    if (!this.#worker) await this.open();
    return this.#request({ method, values });
  }

  /// Waits for the last request, whatever its result is.
  idle() {
    return this.#last;
  }

  /// Frees the memory, and lets a running request fail.
  stop(reason = "it was stopped") {
    this.#worker?.terminate();
    this.#worker = undefined;
    this.#reject?.(new Error(reason));
  }

  #request(message) {
    const worker = this.#worker;
    const result = new Promise((resolve, reject) => {
      this.#reject = reject;
      worker.onmessage = ({ data }) => {
        if (data.isCrash) this.stop(CRASH);
        else if (data.error !== undefined) reject(new Error(data.error));
        else resolve(data.result);
      };
      worker.onerror = () => this.stop(CRASH);
    });
    this.#last = result.then(
      () => {},
      () => {},
    );
    worker.postMessage(message);
    return result;
  }
}
