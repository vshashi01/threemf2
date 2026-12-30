// Reads a 3MF file away from the page, which stays responsive. See loader.js for the other side.
import init, { Loader } from "./pkg/threemf2_viewer.js";

let loader;

async function read({ module, file, edits }) {
  await init({ module_or_path: module });
  loader = new Loader(new Uint8Array(await file.arrayBuffer()));
  for (const { part, id, key, value } of edits) loader.set(part, id, key, value);
  return summary();
}

function summary() {
  return {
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
    const result = data.method === "summary" ? summary() : loader[data.method](...data.values);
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
