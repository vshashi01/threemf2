// The nodes and links of a file. What is used is on the left, and the build is on the right.

import { layOut, NODE_HEIGHT, NODE_WIDTH } from "./graph-layout.js";
import { svg } from "./ruler.js";

const MIN_ZOOM = 0.05;
const MAX_ZOOM = 2;
// Text is too small to read below
const READABLE_ZOOM = 0.45;
// Larger graphs start with everything folded except the build
const MAX_OPEN = 1500;
// What can be used by others, and links that can be changed
const SOURCES = ["object", "colors", "slices", "toolpath"];
const IMAGE_SOURCES = ["displacement image", "texture"];
const ROLES = ["item", "component", "base", "operand", "colors", "slices", "toolpath", "clipping mesh", "representation mesh", "displacement image", "texture"];
// How far the pointer can move for a click
const CLICK_DISTANCE = 4;

const create = (name, className, text = "") => {
  const element = document.createElement(name);
  element.className = className;
  element.textContent = text;
  return element;
};

/// Names a node or link, whatever else changes in the graph.
const keyOfNode = ({ kind, part, id, details }) =>
  kind === "build" ? "build" : id === undefined ? `file ${details[0]?.[1]}` : `${part ?? ""}#${id}`;
const keyOfLink = (graph, { source, user, role }) =>
  [graph.nodes[source], graph.nodes[user]].map(keyOfNode).concat(role).join(">");

/// Whether a link can lead to something else.
export const isChangeable = (graph, { role, user }) => ROLES.includes(role) && graph.nodes[user].kind !== "slices";

/// Returns the first detail of a node as text, such as `1 item`.
function countText({ kind, details: [detail] }) {
  if (!detail || kind === "file" || kind === "missing") return "";
  const [name, value] = [detail[0].toLowerCase(), Number(detail[1])];
  return `, ${value.toLocaleString("en")} ${value === 1 ? name.replace(/ies$/, "y").replace(/s$/, "") : name}`;
}

/// Returns what to write on a link, or nothing if it is clear.
function linkText({ role, count, isCircular }, isBesideOther) {
  const text = !isBesideOther && ["item", "component", "operand", "colors", "image", "texture"].includes(role) ? "" : role;
  const times = count > 1 ? `× ${count.toLocaleString("en")}` : "";
  return [isCircular ? "leads in a circle" : "", text, times].filter(Boolean).join(" ");
}

/// Fills an element with the graph.
///
/// `choose` is called with the node that was clicked, or nothing for the background, and `open` with one that was
/// clicked twice. `chooseLink` is called with the link that was clicked. When the user draws a new link, `connect` is
/// called with the node to use and its user, and `reconnect` with a link and the node that it should use from now on.
/// `describePlace` returns the text for one of the `places` of a link.
export function createGraphView(area, { choose, open, chooseLink, connect: addLink, reconnect, describePlace }) {
  const scene = create("div", "graph-scene");
  const drawing = svg("svg", "graph-links");
  const list = create("div", "graph-nodes");
  const wirePath = svg("path", "graph-wire");
  const hint = create("div", "graph-hint");
  hint.hidden = true;
  scene.append(drawing, list);
  area.replaceChildren(scene, hint);

  let graph = { nodes: [], links: [] };
  // The links of each node to what it uses, and to its users
  let inputs = [];
  let users = [];
  let folded = new Set();
  let places = new Map();
  let lanes = new Map();
  let view = { x: 0, y: 0, zoom: 1 };
  let marked = new Set();
  let chosen;
  let chosenLink;
  // The link that the user draws: `{ source }` for a new one, or `{ link }` to let one use something else. While the button
  // is down, it also has the `pointer`
  let wire;
  let found = new Set();
  let isWaiting = false;
  // Everything stays in view until the user moves it
  let isFitted = true;
  // Only what is in view has elements
  const nodeElements = new Map();
  const linkElements = new Map();

  const update = () => {
    if (isWaiting) return;
    isWaiting = true;
    requestAnimationFrame(() => {
      isWaiting = false;
      draw();
    });
  };

  function createNode(index) {
    const node = graph.nodes[index];
    const element = create("div", `graph-node ${node.kind}`);
    element.dataset.index = index;
    const place = places.get(index);
    element.style.translate = `${place.x}px ${place.y}px`;
    const main = create("button", "graph-main");
    const partText = node.part ? [`in ${node.part}`] : [];
    main.title = [node.name, node.description, ...partText, ...node.details.map((entry) => entry.join(": "))].join("\n");
    main.append(create("b", "", node.name));
    main.append(create("small", "", node.description + countText(node)));
    if (node.colors.length > 0) {
      const colors = create("span", "graph-colors");
      colors.append(
        ...node.colors.map((color) => {
          const sample = create("i", "");
          sample.style.background = color;
          return sample;
        }),
      );
      main.append(colors);
    }
    main.addEventListener("click", () => (wire ? finishWire(index) : choose(index)));
    main.addEventListener("dblclick", () => open(index));
    element.append(main);
    if (SOURCES.includes(node.kind) || IMAGE_SOURCES.includes(node.description)) {
      const plug = create("button", "graph-plug");
      plug.title = "Drag to what should use it, or click both";
      plug.setAttribute("aria-label", `Link ${node.name} to what should use it`);
      plug.addEventListener("pointerdown", (event) => startWire({ source: index }, event));
      // Only from the keyboard, as the pointer is captured
      plug.addEventListener("click", () => setWire({ source: index }));
      element.append(plug);
    }
    if (inputs[index].length > 0) {
      const fold = create("button", "graph-fold");
      fold.addEventListener("click", () => toggle(index));
      element.append(fold);
    }
    return element;
  }

  function createLink(index) {
    const link = graph.links[index];
    const group = svg("g", "");
    const [from, to] = [places.get(link.source), places.get(link.user)];
    const [x1, y1] = [from.x + NODE_WIDTH, from.y + NODE_HEIGHT / 2];
    const [x2, y2] = [to.x, to.y + NODE_HEIGHT / 2];
    let route = `M${x1} ${y1}`;
    let [x, y] = [x1, y1];
    // Links between the same nodes would hide each other
    const same = inputs[link.user].filter((other) => other.source === link.source);
    const shift = (same.indexOf(link) - (same.length - 1) / 2) * 40;
    const goTo = (nextX, nextY) => {
      const bend = Math.max(45, Math.abs(nextX - x) / 2);
      route += `C${x + bend} ${y + shift} ${nextX - bend} ${nextY + shift} ${nextX} ${nextY}`;
      [x, y] = [nextX, nextY];
    };
    for (const lane of lanes.get(`${link.source}>${link.user}`) ?? []) {
      goTo(lane.x, lane.y);
      route += `H${lane.x + NODE_WIDTH}`;
      x += NODE_WIDTH;
    }
    // The text is on the last part, next to what the link is for
    const [textX, textY] = [(x + x2) / 2, (y + y2) / 2 + shift * 0.75];
    goTo(x2, y2);
    const path = svg("path", "");
    path.setAttribute("d", route);
    const title = svg("title", "");
    const help = isChangeable(graph, link) ? ["Drag it to another node to use that instead"] : [];
    const names = `${graph.nodes[link.source].name} → ${graph.nodes[link.user].name}`;
    // Only now, as the unit of the places can change
    group.addEventListener("pointerenter", () => {
      title.textContent = [names, link.role, ...link.places.map(describePlace), ...help].join("\n");
    });
    // Easier to hit than the line
    const grip = path.cloneNode();
    grip.setAttribute("class", "graph-grip");
    grip.addEventListener("pointerdown", (event) => startWire({ link: index }, event));
    group.append(path, grip, title);
    const text = linkText(link, same.length > 1);
    if (text) {
      const label = svg("text", "");
      label.textContent = text;
      label.setAttribute("x", textX);
      label.setAttribute("y", textY - 5);
      group.append(label);
    }
    return group;
  }

  /// Keeps the elements for the given indices, and creates the others.
  function keep(elements, parent, indices, build) {
    for (const [index, element] of elements) {
      if (indices.has(index)) continue;
      // The keyboard would lose its place
      if (element.contains(document.activeElement)) continue;
      element.remove();
      elements.delete(index);
    }
    for (const index of indices) {
      if (elements.has(index)) continue;
      const element = build(index);
      elements.set(index, element);
      parent.append(element);
    }
  }

  function draw() {
    const { width, height } = area.getBoundingClientRect();
    if (width === 0 || height === 0) return;
    scene.style.transform = `translate(${view.x}px, ${view.y}px) scale(${view.zoom})`;
    area.classList.toggle("unreadable", view.zoom < READABLE_ZOOM);
    const [left, top] = [-view.x / view.zoom, -view.y / view.zoom];
    const [right, bottom] = [left + width / view.zoom, top + height / view.zoom];

    const nodes = new Set();
    for (const [index, { x, y }] of places) {
      if (x < right && x + NODE_WIDTH > left && y < bottom && y + NODE_HEIGHT > top) nodes.add(index);
    }
    const links = new Set();
    graph.links.forEach((link, index) => {
      const [from, to] = [places.get(link.source), places.get(link.user)];
      if (!from || !to || folded.has(link.user)) return;
      const isBeside = Math.max(from.x + NODE_WIDTH, to.x) < left || Math.min(from.x, to.x) > right;
      const heights = (lanes.get(`${link.source}>${link.user}`) ?? []).map((lane) => lane.y);
      const isAbove =
        Math.max(from.y, to.y, ...heights) + NODE_HEIGHT < top || Math.min(from.y, to.y, ...heights) > bottom;
      if (!isBeside && !isAbove) links.add(index);
    });
    keep(linkElements, drawing, links, createLink);
    keep(nodeElements, list, nodes, createNode);

    for (const [index, element] of nodeElements) {
      element.classList.toggle("chosen", index === chosen);
      element.classList.toggle("marked", marked.has(index));
      element.classList.toggle("found", found.has(index));
      element.querySelector(".graph-main").setAttribute("aria-pressed", String(index === chosen || marked.has(index)));
      const fold = element.querySelector(".graph-fold");
      if (!fold) continue;
      const isFolded = folded.has(index);
      fold.textContent = isFolded ? `+${inputs[index].length}` : "−";
      fold.title = isFolded ? "Show what it uses" : "Hide what only it uses";
      fold.setAttribute("aria-label", fold.title);
      fold.setAttribute("aria-expanded", String(!isFolded));
    }
    for (const [index, element] of linkElements) {
      const link = graph.links[index];
      element.classList.toggle("active", link.source === chosen || link.user === chosen);
      element.classList.toggle("chosen", index === chosenLink);
      element.classList.toggle("moved", index === wire?.link && Boolean(wire.end));
      element.classList.toggle("circular", link.isCircular);
    }
  }

  // ---- Drawing a link

  const nodeAt = (event) => {
    const element = document.elementFromPoint(event.clientX, event.clientY)?.closest(".graph-node");
    return element && area.contains(element) ? Number(element.dataset.index) : undefined;
  };

  function setWire(next) {
    wire = next;
    for (const element of nodeElements.values()) element.classList.remove("target");
    area.classList.toggle("wiring", Boolean(wire));
    hint.hidden = !wire || wire.link !== undefined;
    if (wire?.source !== undefined) {
      hint.textContent = `Choose what should use "${graph.nodes[wire.source].name}", or press Esc`;
    }
    drawWire();
    update();
  }

  function startWire(next, event) {
    // Another finger or button moves the view
    if (event.button !== 0 || pointers.size > 0 || wire?.pointer !== undefined) return;
    event.stopPropagation();
    area.setPointerCapture(event.pointerId);
    wire = { ...next, pointer: event.pointerId, start: position(event) };
  }

  function moveWire(event) {
    const now = position(event);
    if (!wire.end) {
      if (Math.hypot(now.x - wire.start.x, now.y - wire.start.y) < CLICK_DISTANCE) return;
      if (wire.link !== undefined && !isChangeable(graph, graph.links[wire.link])) return;
    }
    wire.end = { x: (now.x - view.x) / view.zoom, y: (now.y - view.y) / view.zoom };
    const target = nodeAt(event);
    for (const [index, element] of nodeElements) element.classList.toggle("target", index === target);
    drawWire();
    update();
  }

  /// Draws the line from the end of the link that stays to the pointer.
  function drawWire() {
    if (!wire?.end) {
      wirePath.remove();
      return;
    }
    const isNew = wire.source !== undefined;
    const fixed = places.get(isNew ? wire.source : graph.links[wire.link].user);
    const middle = fixed.y + NODE_HEIGHT / 2;
    const [from, to] = isNew ? [{ x: fixed.x + NODE_WIDTH, y: middle }, wire.end] : [wire.end, { x: fixed.x, y: middle }];
    const bend = Math.max(45, Math.abs(to.x - from.x) / 2);
    wirePath.setAttribute("d", `M${from.x} ${from.y}C${from.x + bend} ${from.y} ${to.x - bend} ${to.y} ${to.x} ${to.y}`);
    drawing.append(wirePath);
  }

  function finishWire(target) {
    const { source, link } = wire;
    setWire(undefined);
    if (target === undefined) return;
    if (link !== undefined) {
      if (target !== graph.links[link].source) reconnect(link, target);
    } else if (target !== source) {
      addLink(source, target);
    }
  }

  function dropWire(event) {
    const { source, link, end } = wire;
    if (event.type === "pointercancel") setWire(undefined);
    else if (end) finishWire(nodeAt(event));
    // Without moving, it was a click
    else if (link !== undefined) {
      setWire(undefined);
      chooseLink(link);
    } else setWire({ source });
  }

  // Before others that react to the key
  addEventListener(
    "keydown",
    (event) => {
      if (event.key !== "Escape" || !wire) return;
      event.stopPropagation();
      setWire(undefined);
    },
    { capture: true },
  );

  /// Places all nodes again. One of them can stay where it is on the screen, which was at `before`.
  function place(fixed, before = places.get(fixed)) {
    const sources = inputs.map((links) => [
      ...new Set(links.filter((link) => !link.isCircular).map((link) => link.source)),
    ]);
    ({ places, lanes } = layOut(sources, folded));
    const after = places.get(fixed);
    if (before && after) {
      view.x += (before.x - after.x) * view.zoom;
      view.y += (before.y - after.y) * view.zoom;
    }
    nodeElements.clear();
    linkElements.clear();
    list.replaceChildren();
    drawing.replaceChildren();
    update();
  }

  function toggle(index) {
    if (!folded.delete(index)) folded.add(index);
    isFitted = false;
    place(index);
    // The button was replaced
    draw();
    nodeElements.get(index)?.querySelector(".graph-fold")?.focus({ preventScroll: true });
  }

  /// Unfolds everything that hides a node, and moves it into view if it is not there.
  function reveal(index) {
    if (!places.has(index)) {
      const open = [index];
      const seen = new Set(open);
      while (open.length > 0) {
        for (const { user } of users[open.pop()]) {
          folded.delete(user);
          if (!seen.has(user)) open.push(user);
          seen.add(user);
        }
      }
      place(0);
    }
    const { x, y } = places.get(index);
    const { width, height } = area.getBoundingClientRect();
    const [screenX, screenY] = [view.x + x * view.zoom, view.y + y * view.zoom];
    const isInView =
      screenX >= 0 &&
      screenY >= 0 &&
      screenX + NODE_WIDTH * view.zoom <= width &&
      screenY + NODE_HEIGHT * view.zoom <= height;
    if (!isInView) {
      isFitted = false;
      view.zoom = Math.max(view.zoom, READABLE_ZOOM);
      view.x = width / 2 - (x + NODE_WIDTH / 2) * view.zoom;
      view.y = height / 2 - (y + NODE_HEIGHT / 2) * view.zoom;
    }
    update();
  }

  /// Shows everything, or what is around the build if the text could not be read then.
  function fit() {
    const { width, height } = area.getBoundingClientRect();
    if (places.size === 0 || width === 0) return;
    const all = [...places.values()];
    const range = (values) => values.reduce(([min, max], v) => [Math.min(min, v), Math.max(max, v)], [Infinity, -Infinity]);
    const [left, right] = range(all.map((place) => place.x));
    const [top, bottom] = range(all.map((place) => place.y));
    const [sceneWidth, sceneHeight] = [right - left + NODE_WIDTH + 80, bottom - top + NODE_HEIGHT + 40];
    const whole = Math.min(width / sceneWidth, height / sceneHeight);
    const zoom = Math.min(1, Math.max(READABLE_ZOOM, whole));
    const center = (low, high, size) => (low + high + size) / 2;
    const build = places.get(0);
    const fitsAcross = sceneWidth * zoom <= width;
    const x = fitsAcross ? center(left, right, NODE_WIDTH) : right + NODE_WIDTH + 40 - width / zoom / 2;
    const y = sceneHeight * zoom <= height ? center(top, bottom, NODE_HEIGHT) : build.y + NODE_HEIGHT / 2;
    view = { x: width / 2 - x * zoom, y: height / 2 - y * zoom, zoom };
    isFitted = true;
    update();
  }

  function zoomBy(factor, x = area.clientWidth / 2, y = area.clientHeight / 2) {
    const zoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, view.zoom * factor));
    const change = zoom / view.zoom;
    isFitted = false;
    view = { x: x - (x - view.x) * change, y: y - (y - view.y) * change, zoom };
    update();
  }

  // Fingers or the mouse, by their id
  const pointers = new Map();
  let start;
  const grip = () => {
    const all = [...pointers.values()];
    const middle = (axis) => all.reduce((sum, point) => sum + point[axis], 0) / all.length;
    const spread = all.length > 1 ? Math.hypot(all[0].x - all[1].x, all[0].y - all[1].y) : 0;
    return { x: middle("x"), y: middle("y"), spread };
  };
  const position = (event) => {
    const box = area.getBoundingClientRect();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  };
  area.addEventListener("pointerdown", (event) => {
    pointers.set(event.pointerId, position(event));
    start = pointers.size === 1 ? position(event) : undefined;
  });
  area.addEventListener("pointermove", (event) => {
    if (wire?.pointer === event.pointerId) {
      moveWire(event);
      return;
    }
    if (!pointers.has(event.pointerId)) return;
    const now = position(event);
    if (start && Math.hypot(now.x - start.x, now.y - start.y) < CLICK_DISTANCE) return;
    // From now on, a node does not get a click anymore
    if (start) area.setPointerCapture(event.pointerId);
    start = undefined;
    const before = grip();
    pointers.set(event.pointerId, now);
    const after = grip();
    isFitted = false;
    view.x += after.x - before.x;
    view.y += after.y - before.y;
    if (before.spread > 0 && after.spread > 0) zoomBy(after.spread / before.spread, after.x, after.y);
    update();
  });
  for (const type of ["pointerup", "pointercancel"]) {
    addEventListener(type, (event) => {
      if (wire?.pointer === event.pointerId) {
        dropWire(event);
        return;
      }
      if (!pointers.delete(event.pointerId)) return;
      if (type === "pointerup" && start && !event.target.closest?.(".graph-node")) {
        if (wire) setWire(undefined);
        else choose(undefined);
      }
      start = undefined;
    });
  }
  area.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      const { x, y } = position(event);
      zoomBy(Math.exp(-event.deltaY * (event.deltaMode === 1 ? 0.05 : 0.0015)), x, y);
    },
    { passive: false },
  );
  // The browser scrolls to what gets the focus
  area.addEventListener("scroll", () => area.scrollTo(0, 0));
  new ResizeObserver(() => {
    if (isFitted) fit();
    update();
  }).observe(area);

  function connect(other) {
    graph = other;
    inputs = graph.nodes.map(() => []);
    users = graph.nodes.map(() => []);
    for (const link of graph.links) {
      inputs[link.user].push(link);
      users[link.source].push(link);
    }
  }

  return {
    /// Returns the node under the pointer of an event.
    nodeAt,
    /// Shows another graph, as from `Loader.graph`.
    show: (other) => {
      setWire(undefined);
      connect(other);
      chosenLink = undefined;
      marked = new Set();
      chosen = undefined;
      found = new Set();
      folded = new Set();
      if (graph.nodes.length > MAX_OPEN) {
        inputs.forEach((links, index) => index > 0 && links.length > 0 && folded.add(index));
      }
      places = new Map();
      isFitted = true;
      place();
      fit();
    },
    /// Shows the graph after a change. What is still there stays folded or chosen.
    update: (other) => {
      setWire(undefined);
      const before = graph;
      const indices = new Map(other.nodes.map((node, index) => [keyOfNode(node), index]).reverse());
      const find = (index) => (index === undefined ? undefined : indices.get(keyOfNode(before.nodes[index])));
      const findAll = (all) => new Set([...all].map(find).filter((index) => index !== undefined));
      // The chosen node stays where it is, or else the build
      const fixed = find(chosen) !== undefined && places.has(chosen) ? chosen : 0;
      const place0 = places.get(fixed);
      const link = chosenLink === undefined ? undefined : keyOfLink(before, before.links[chosenLink]);
      const next = [find(fixed) ?? 0, find(chosen)];
      [folded, marked, found] = [folded, marked, found].map(findAll);
      connect(other);
      chosen = next[1];
      const linkIndex = link === undefined ? -1 : graph.links.findIndex((other) => keyOfLink(graph, other) === link);
      chosenLink = linkIndex < 0 ? undefined : linkIndex;
      place(next[0], place0);
      if (isFitted) fit();
    },
    /// Returns the index of a node by its model part and id.
    indexOf: (part, id) => {
      const index = graph.nodes.findIndex((node) => (node.part ?? undefined) === (part ?? undefined) && node.id === id);
      return index < 0 ? undefined : index;
    },
    link: (index) => graph.links[index],
    isChangeable: (index) => isChangeable(graph, graph.links[index]),
    chosenLink: () => chosenLink,
    /// Highlights a link instead of a node.
    markLink: (index) => {
      marked = new Set();
      chosen = undefined;
      chosenLink = index;
      update();
    },
    nodes: () => graph.nodes,
    node: (index) => graph.nodes[index],
    /// The links to what a node uses, and to its users.
    inputs: (index) => inputs[index],
    users: (index) => users[index],
    chosen: () => chosen,
    /// Highlights nodes, and one of them more than the others.
    mark: (indices, one) => {
      marked = new Set(indices);
      chosen = one;
      if (one !== undefined || marked.size > 0) chosenLink = undefined;
      if (one !== undefined) reveal(one);
      update();
    },
    /// Highlights the nodes with a text, and returns their indices.
    find: (text) => {
      const wanted = text.trim().toLowerCase();
      const has = (node) =>
        [node.name, node.description, node.part, node.id].join(" ").toLowerCase().includes(wanted) ||
        node.details.some(([, value]) => value.toLowerCase().includes(wanted));
      const indices = wanted ? graph.nodes.flatMap((node, index) => (has(node) ? [index] : [])) : [];
      found = new Set(indices);
      update();
      return indices;
    },
    fold: (isFolded) => {
      folded = new Set();
      if (isFolded) inputs.forEach((links, index) => index > 0 && links.length > 0 && folded.add(index));
      place(0);
      fit();
    },
    fit,
    zoomBy,
  };
}
