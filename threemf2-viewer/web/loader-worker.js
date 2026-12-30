// Reads a 3MF file away from the page, which stays responsive. See loader.js for the other side.
import init, { Loader } from "./pkg/threemf2_viewer.js";

let loader;

async function read({ module, file }) {
  await init({ module_or_path: module });
  loader = new Loader(new Uint8Array(await file.arrayBuffer()));
  return {
    objects: loader.objects(),
    hasSlices: loader.hasSlices(),
    hasToolpaths: loader.hasToolpaths(),
    problems: loader.problems(),
    graph: loader.graph(),
  };
}

// One request follows the other, so the answers need no number
addEventListener("message", async ({ data }) => {
  try {
    if (data.file) {
      postMessage({ result: await read(data) });
      return;
    }
    const result = loader[data.method](...data.values);
    postMessage({ result }, [result.description.buffer, result.words.buffer]);
  } catch (error) {
    // Nothing can be used anymore after a crash
    const isCrash = error instanceof WebAssembly.RuntimeError || error instanceof RangeError;
    postMessage({ error: error.message ?? String(error), isCrash });
  }
});
