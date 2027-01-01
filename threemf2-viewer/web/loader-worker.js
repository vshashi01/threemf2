// Reads a 3MF file away from the page, which stays responsive. See loader.js for the other side.

let Loader;
let loader;

async function read({ isFast, module, file, edits }) {
  // The same code, but built with another reader for the XML in the file
  const build = await (isFast ? import("./pkg-fast/threemf2_viewer.js") : import("./pkg/threemf2_viewer.js"));
  await build.default(isFast ? undefined : { module_or_path: module });
  Loader = build.Loader;
  loader = new Loader(new Uint8Array(await file.arrayBuffer()));
  for (const { method, values } of edits) await call(method, values);
  return summary();
}

/// Calls a method of the loader, which gets the bytes of files.
async function call(method, values) {
  if (!Object.hasOwn(Loader.prototype, method) || typeof loader[method] !== "function") {
    throw new Error(`the loader has no method "${method}"`);
  }
  const read = async (value) => {
    if (Array.isArray(value)) return Promise.all(value.map(read));
    return value instanceof Blob ? new Uint8Array(await value.arrayBuffer()) : value;
  };
  return loader[method](...(await Promise.all(values.map(read))));
}

function summary() {
  return {
    settings: loader.settings(),
    unit: loader.unit(),
    objects: loader.objects(),
    hasSlices: loader.hasSlices(),
    hasToolpaths: loader.hasToolpaths(),
    problems: loader.problems(),
    graph: loader.graph(),
    resources: loader.resources(),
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
