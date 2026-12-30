// Places the nodes of a graph in columns, so that everything is to the left of what uses it.

export const NODE_WIDTH = 210;
export const NODE_HEIGHT = 58;
const COLUMN_STEP = NODE_WIDTH + 90;
const GAP = 16;
// Links that pass a column get a place there, as they would be behind the nodes otherwise
const LANE_HEIGHT = 6;
const MAX_LANES = 20000;
// How often to move nodes next to those they are linked to
const ROUNDS = 6;

const mean = (values) => values.reduce((sum, value) => sum + value, 0) / values.length;

/// Returns `{ places, lanes }`: the places `{ x, y }` of nodes by their index, without those that are only used by
/// folded nodes, and the points that links have to pass on their way, by `source>user`.
///
/// `inputs` has the indices of what each node uses. They must not lead back to the node.
export function layOut(inputs, folded) {
  const used = new Set(inputs.flat());
  const shown = new Set();
  const inputsOf = (index) => (folded.has(index) ? [] : inputs[index]);
  // In this order, the inputs of a node are next to each other
  const order = [];
  const open = inputs.map((_, index) => index).filter((index) => !used.has(index)).reverse();
  while (open.length > 0) {
    const index = open.pop();
    if (shown.has(index)) continue;
    shown.add(index);
    order.push(index);
    for (const input of [...inputsOf(index)].reverse()) open.push(input);
  }

  // The column is given by the longest way to the end, so a node comes after all of its users
  const usersOf = new Map(order.map((index) => [index, []]));
  for (const index of order) inputsOf(index).forEach((input) => usersOf.get(input).push(index));
  const column = new Map();
  const waiting = new Map(order.map((index) => [index, usersOf.get(index).length]));
  const ready = order.filter((index) => waiting.get(index) === 0);
  ready.forEach((index) => column.set(index, 0));
  for (const index of ready) {
    for (const input of inputsOf(index)) {
      column.set(input, Math.max(column.get(input) ?? 0, column.get(index) + 1));
      waiting.set(input, waiting.get(input) - 1);
      if (waiting.get(input) === 0) ready.push(input);
    }
  }

  // From here on, lanes are like nodes, and nothing is linked over more than one column
  const near = new Map(order.map((index) => [index, { inputs: [], users: [] }]));
  const connect = (input, user) => {
    near.get(user).inputs.push(input);
    near.get(input).users.push(user);
  };
  const columns = [];
  const lanes = new Map();
  let laneCount = 0;
  for (const index of order) {
    (columns[column.get(index)] ??= []).push(index);
    for (const input of inputsOf(index)) {
      let user = index;
      for (let at = column.get(index) + 1; at < column.get(input) && laneCount < MAX_LANES; at++) {
        const key = `${input}>${index}`;
        const lane = `${key}:${at}`;
        laneCount += 1;
        column.set(lane, at);
        near.set(lane, { inputs: [], users: [] });
        (columns[at] ??= []).push(lane);
        if (!lanes.has(key)) lanes.set(key, []);
        lanes.get(key).push(lane);
        connect(lane, user);
        user = lane;
      }
      connect(input, user);
    }
  }
  // These are the middles
  const y = new Map();
  const height = (index) => (typeof index === "string" ? LANE_HEIGHT : NODE_HEIGHT);
  for (const nodes of columns) nodes.forEach((index, row) => y.set(index, row * (NODE_HEIGHT + GAP)));

  /// Moves the nodes of a column to the middle of others, without letting them overlap.
  const align = (nodes, othersOf) => {
    const wanted = new Map(
      nodes.map((index) => {
        const others = othersOf(index);
        return [index, others.length > 0 ? mean(others.map((other) => y.get(other))) : y.get(index)];
      }),
    );
    nodes.sort((a, b) => wanted.get(a) - wanted.get(b));
    let end = -Infinity;
    for (const index of nodes) {
      y.set(index, Math.max(wanted.get(index), end + GAP + height(index) / 2));
      end = y.get(index) + height(index) / 2;
    }
    // They were only moved down until now
    const shift = mean(nodes.map((index) => wanted.get(index) - y.get(index)));
    nodes.forEach((index) => y.set(index, y.get(index) + shift));
  };
  for (let round = 0; round < ROUNDS; round++) {
    for (const nodes of columns.toReversed()) align(nodes, (index) => near.get(index).inputs);
    for (const nodes of columns) align(nodes, (index) => near.get(index).users);
  }
  const x = (index) => -column.get(index) * COLUMN_STEP;
  const point = (lane) => ({ x: x(lane), y: y.get(lane) });
  return {
    places: new Map(order.map((index) => [index, { x: x(index), y: y.get(index) - NODE_HEIGHT / 2 }])),
    // From the input to the user, like the links
    lanes: new Map([...lanes].map(([key, all]) => [key, all.map(point).reverse()])),
  };
}
