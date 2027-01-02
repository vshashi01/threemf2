#!/bin/bash
# Temporary: finds the options with which Chrome offers WebGPU on this computer.
browser=${BROWSER:-google-chrome}
folder=$(mktemp -d)
page=${PAGE:-$folder/probe.html}
cat > "$page" <<'H'
<script type="module">
  const name = (a) => a && `${a.info.vendor} ${a.info.architecture} ${a.info.description} fallback=${a.info.isFallbackAdapter}`;
  const ask = (options) => navigator.gpu.requestAdapter(options).then(name, String);
  if (!navigator.gpu) console.log("PROBE no navigator.gpu");
  else console.log(`PROBE default: ${await ask()} | high: ${await ask({ powerPreference: "high-performance" })} | fallback: ${await ask({ forceFallbackAdapter: true })}`);
</script>
H
"$browser" --version
count=0
while read -r options; do
  count=$((count + 1))
  echo "== $options"
  # shellcheck disable=SC2086
  timeout 12 "$browser" --headless=new --no-first-run --enable-unsafe-webgpu --enable-logging=stderr \
    --user-data-dir="$folder/$count" $options "file://$page" > "$folder/$count.log" 2>&1
  grep -o "PROBE.*" "$folder/$count.log" || echo "no answer"
  grep -iE "vulkan|gpu process|swiftshader|dawn|adapter" "$folder/$count.log" | grep -v PROBE | cut -c1-250 | sort -u | head -4
done <<'O'
--use-webgpu-adapter=swiftshader --enable-features=Vulkan
--use-webgpu-adapter=swiftshader
--use-webgpu-adapter=swiftshader --enable-features=Vulkan --disable-vulkan-surface
--use-webgpu-adapter=swiftshader --use-angle=swiftshader --enable-unsafe-swiftshader
--use-webgpu-adapter=swiftshader --use-angle=swiftshader --use-vulkan=swiftshader --enable-features=Vulkan --disable-vulkan-surface
--use-angle=vulkan --enable-features=Vulkan --disable-vulkan-surface
--use-webgpu-adapter=swiftshader --no-sandbox --enable-features=Vulkan --disable-vulkan-surface
O
