#!/bin/bash
# Temporary: finds the options with which the viewer works in Chrome on this computer.
browser=${BROWSER:-google-chrome}
folder=$(mktemp -d)
base=${BASE:-http://localhost:8000}
page=threemf2-viewer/web/probe.html
cat > "$page" <<'H'
<body><canvas width="300" height="200"></canvas>
<script type="module">
  const log = (...parts) => console.log("PROBE", ...parts);
  const wait = (time) => new Promise((resolve) => setTimeout(resolve, time));
  try {
    const adapter = await navigator.gpu.requestAdapter();
    log("adapter", adapter && `${adapter.info.vendor} ${adapter.info.architecture}`);
    const device = await adapter.requestDevice();
    device.lost.then(({ reason, message }) => log("lost", reason, message));
    device.onuncapturederror = ({ error }) => log("error", error.message);
    const clear = (texture) => {
      const encoder = device.createCommandEncoder();
      encoder.beginRenderPass({ colorAttachments: [{ view: texture.createView(), loadOp: "clear", storeOp: "store", clearValue: [1, 0, 0, 1] }] }).end();
      device.queue.submit([encoder.finish()]);
      return device.queue.onSubmittedWorkDone();
    };
    await clear(device.createTexture({ size: [300, 200], format: "rgba8unorm", usage: 16 }));
    log("texture done");
    const context = document.querySelector("canvas").getContext("webgpu");
    context.configure({ device, format: navigator.gpu.getPreferredCanvasFormat() });
    for (let i = 0; i < 3; i++) { await clear(context.getCurrentTexture()); await wait(100); }
    log("canvas done", navigator.gpu.getPreferredCanvasFormat());
  } catch (error) { log("failed", String(error)); }
  const frame = document.createElement("iframe");
  frame.width = 800; frame.height = 600;
  frame.src = new URLSearchParams(location.search).get("file") ?? "/?file=probe.3mf";
  document.body.append(frame);
  let text = "";
  for (let i = 0; i < 100; i++) {
    await wait(300);
    const page = frame.contentDocument;
    if (!page) { text = "no access"; continue; }
    text = page.querySelector("#message-text")?.textContent;
    if (page.querySelector("#message.error")) break;
    if (page.querySelector("#canvas.shown") && !text) { await wait(3000); text = page.querySelector("#message-text").textContent || "SHOWN"; break; }
  }
  log("viewer:", text);
  log("END");
</script>
H
count=0
while read -r options; do
  count=$((count + 1))
  echo "== $options"
  log=$folder/$count.log
  # shellcheck disable=SC2086
  $RUNNER_PREFIX "$browser" --no-first-run --enable-unsafe-webgpu --enable-logging=stderr \
    --user-data-dir="$folder/$count" $options "$base/probe.html" > "$log" 2>&1 &
  process=$!
  for _ in $(seq 1 90); do grep -q "PROBE END" "$log" && break; kill -0 $process 2>/dev/null || break; sleep 0.5; done
  kill $process 2>/dev/null; wait $process 2>/dev/null
  grep -o "PROBE.*" "$log" | sed 's/", source.*//'
  grep -v PROBE "$log" | grep -iE "error|warn|fatal|crash" | grep -viE "dbus|gcm|registration" | sed 's/^\[[^]]*:\([A-Z]*\)/[\1/' | cut -c1-280 | sort | uniq -c | head -8
done
