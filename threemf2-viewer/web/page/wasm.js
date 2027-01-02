// The code of the viewer, which the page and its workers share.

import init from "../pkg/threemf2_viewer.js";

/// What a worker needs to start quickly.
export let wasmModule;

export async function loadWasm() {
  wasmModule = await WebAssembly.compileStreaming(fetch(new URL("../pkg/threemf2_viewer_bg.wasm", import.meta.url)));
  await init({ module_or_path: wasmModule });
}
