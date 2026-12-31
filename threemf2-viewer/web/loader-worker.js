// Reads a 3MF file away from the page, which stays responsive. See loader.js for the other side.
import init, { Loader } from "./pkg/threemf2_viewer.js";

let loader;

async function read({ module, file, edits }) {
  await init({ module_or_path: module });
  loader = new Loader(new Uint8Array(await file.arrayBuffer()));
  for (const { method, values } of edits) await call(method, values);
  return summary();
}

/// Calls a method of the loader, which gets the bytes of files.
async function call(method, values) {
  if (!Object.hasOwn(Loader.prototype, method) || typeof loader[method] !== "function") {
    throw new Error(`the loader has no method "${method}"`);
  }
  const read = async (value) => (value instanceof Blob ? new Uint8Array(await value.arrayBuffer()) : value);
  return loader[method](...(await Promise.all(values.map(read))));
}

function summary() {
  return {
    unit: loader.unit(),
    objects: loader.objects(),
    hasSlices: loader.hasSlices(),
    hasToolpaths: loader.hasToolpaths(),
    problems: loader.problems(),
    graph: loader.graph(),
  };
}

async function answer(data) {
  try {
    if (data.file) {
      postMessage({ result: await read(data) });
      return;
    }
    const result = data.method === "summary" ? summary() : await call(data.method, data.values);
    const buffers = result instanceof Uint8Array ? [result.buffer] : [];
    postMessage({ result }, result?.words ? [result.description.buffer, result.words.buffer] : buffers);
  } catch (error) {
    // Nothing can be used anymore after a crash
    const isCrash = error instanceof WebAssembly.RuntimeError || error instanceof RangeError;
    postMessage({ error: error.message ?? String(error), isCrash });
  }
}

// One request follows the other, so the answers need no number
let last = Promise.resolve();
addEventListener("message", ({ data }) => {
  last = last.then(() => answer(data));
});
