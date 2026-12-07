// Pure graph logic stays usable from Node; browser rendering is guarded below.
const GRID_X = 280;
const GRID_Y = 72;
const CARD_LIMIT = 5000;

export function buildTree(data) {
  const source = data?.spans ?? [];
  const nodes = [{ name: data?.trace?.name ?? 'Trace', kind: 'trace', parent: null, children: [], sourceIndex: null, synthetic: false }];
  for (let i = 0; i < source.length; i++) {
    nodes.push({ ...source[i], parent: null, children: [], sourceIndex: i, synthetic: false });
  }

  for (let i = 0; i < source.length; i++) {
    const parent = source[i].parent;
    if (!source[i].orphan && parent == null) {
      nodes[0].children.push(i + 1);
      nodes[i + 1].parent = 0;
    } else if (!source[i].orphan && Number.isInteger(parent) && parent >= 0 && parent < source.length) {
      nodes[i + 1].parent = parent + 1;
      nodes[parent + 1].children.push(i + 1);
    }
  }

  const placed = new Uint8Array(nodes.length);
  const markReachable = start => {
    const stack = [start];
    while (stack.length) {
      const index = stack.pop();
      if (placed[index]) continue;
      placed[index] = 1;
      for (let i = nodes[index].children.length - 1; i >= 0; i--) stack.push(nodes[index].children[i]);
    }
  };
  markReachable(0);
  const orphanHeads = [];
  for (let i = 0; i < source.length; i++) if (!placed[i + 1] && source[i].orphan) orphanHeads.push(i + 1);
  if (orphanHeads.length || placed.some((value, index) => index > 0 && !value)) {
    const unattached = nodes.length;
    nodes.push({ name: 'Unattached', kind: 'unattached', parent: 0, children: [], sourceIndex: null, synthetic: true });
    nodes[0].children.push(unattached);
    for (const head of orphanHeads) {
      nodes[unattached].children.push(head);
      nodes[head].parent = unattached;
      markReachable(head);
    }
    const cycleHeads = [];
    for (let i = 1; i <= source.length; i++) {
      if (placed[i]) continue;
      cycleHeads.push(i);
      nodes[i].parent = unattached;
      markReachable(i);
    }
    for (const node of nodes) node.children = [];
    for (let i = 1; i < nodes.length; i++) nodes[nodes[i].parent].children.push(i);
    nodes[unattached].children = [...orphanHeads, ...cycleHeads];
  }
  return nodes;
}

function graphNodes(input) {
  if (!input.length) return [{ name: 'Trace', kind: 'trace', parent: null, children: [] }];
  if (input[0]?.kind === 'trace') return input;
  const nodes = [{ name: 'Trace', kind: 'trace', parent: null, children: [] }];
  for (let i = 0; i < input.length; i++) nodes.push({ ...input[i], parent: null, children: [] });
  for (let i = 0; i < input.length; i++) {
    const p = input[i].parent;
    const parent = p == null ? 0 : p + 1;
    nodes[i + 1].parent = parent;
    nodes[parent].children.push(i + 1);
  }
  return nodes;
}

export function layout(input) {
  const nodes = graphNodes(input);
  if (!nodes.length) return [];
  const positions = Array(nodes.length);
  let row = 0;
  const stack = [{ index: 0, depth: 0, exit: false }];
  while (stack.length) {
    const item = stack.pop();
    if (!item.exit) {
      stack.push({ ...item, exit: true });
      const children = nodes[item.index].children ?? [];
      for (let i = children.length - 1; i >= 0; i--) stack.push({ index: children[i], depth: item.depth + 1, exit: false });
    } else {
      const children = nodes[item.index].children ?? [];
      const y = children.length ? (positions[children[0]].y + positions[children[children.length - 1]].y) / 2 : row++ * GRID_Y;
      positions[item.index] = { x: item.depth * GRID_X, y };
    }
  }
  return positions;
}

export function failureOrigins(nodes) {
  const parentsWithFailedChild = new Set();
  for (let i = 1; i < nodes.length; i++) {
    if (nodes[i].state === 'failed' && nodes[i].parent != null && nodes[nodes[i].parent]?.state === 'failed') {
      parentsWithFailedChild.add(nodes[i].parent);
    }
  }
  const origins = [];
  for (let i = 1; i < nodes.length; i++) if (nodes[i].state === 'failed' && !parentsWithFailedChild.has(i)) origins.push(i);
  return origins;
}

export function failurePaths(nodes) {
  return failureOrigins(nodes).map(origin => {
    const path = [];
    for (let index = origin; index != null; index = nodes[index].parent) path.push(index);
    return path.reverse();
  });
}

function descendantCounts(nodes) {
  const counts = Array(nodes.length).fill(0);
  const stack = [{ index: 0, exit: false }];
  while (stack.length) {
    const item = stack.pop();
    if (!item.exit) {
      stack.push({ ...item, exit: true });
      for (const child of nodes[item.index].children ?? []) stack.push({ index: child, exit: false });
    } else {
      for (const child of nodes[item.index].children ?? []) counts[item.index] += counts[child] + 1;
    }
  }
  return counts;
}

function visibleNodes(nodes, expanded) {
  const visible = new Set([0]);
  const stack = [0];
  while (stack.length) {
    const parent = stack.pop();
    if (!expanded.has(parent)) continue;
    for (const child of nodes[parent].children ?? []) {
      visible.add(child);
      stack.push(child);
    }
  }
  return visible;
}

export function initialExpansion(nodes, { budget = 500 } = {}) {
  const limit = Math.min(CARD_LIMIT, Math.max(1, budget));
  const expanded = new Set();
  const visible = new Set([0]);
  for (const path of failurePaths(nodes)) {
    for (let i = 0; i < path.length - 1; i++) {
      const parent = path[i];
      const child = path[i + 1];
      if (!visible.has(parent) || visible.size >= limit) break;
      expanded.add(parent);
      for (const sibling of nodes[parent].children ?? []) {
        if (visible.size >= limit) break;
        visible.add(sibling);
      }
      if (!visible.has(child)) break;
    }
  }

  expanded.add(0);
  const queue = [...visible];
  for (let cursor = 0; cursor < queue.length; cursor++) {
    const index = queue[cursor];
    if (expanded.has(index)) continue;
    expanded.add(index);
    for (const child of nodes[index].children ?? []) {
      if (visible.size >= limit) break;
      if (!visible.has(child)) { visible.add(child); queue.push(child); }
    }
  }
  const counts = descendantCounts(nodes);
  const hiddenCounts = new Map();
  for (const index of visible) {
    if (!nodes[index].children?.length) continue;
    if (!expanded.has(index)) { hiddenCounts.set(index, counts[index]); continue; }
    let hidden = 0;
    const stack = [...nodes[index].children];
    while (stack.length) {
      const child = stack.pop();
      if (!visible.has(child)) hidden++;
      else stack.push(...(nodes[child].children ?? []));
    }
    if (hidden) hiddenCounts.set(index, hidden);
  }
  return { expanded, visible, hiddenCounts };
}

export function expand({ visibleCount, addedCount }) {
  const allowed = visibleCount + addedCount <= CARD_LIMIT;
  return { expanded: allowed, refused: !allowed };
}

export function nextFailure(nodes, origins, current, expanded, visibleLimit = CARD_LIMIT) {
  if (!origins.length) return { index: null, expanded: new Set(expanded), refused: false };
  const position = origins.indexOf(current);
  const index = origins[(position + 1 + origins.length) % origins.length];
  const nextExpanded = new Set(expanded);
  const path = [];
  for (let item = index; item != null; item = nodes[item].parent) path.push(item);
  for (const item of path.reverse().slice(0, -1)) nextExpanded.add(item);
  const visible = visibleNodes(nodes, nextExpanded);
  if (visible.size > Math.min(CARD_LIMIT, visibleLimit)) return { index: current, expanded: new Set(expanded), refused: true };
  return { index, expanded: nextExpanded, refused: false };
}

export function keyboardTarget(key, nodes, current, expanded, positions = layout(nodes)) {
  const children = nodes[current]?.children ?? [];
  if (key === 'ArrowRight') return children.length ? { index: children[0], action: expanded.has(current) ? 'move' : 'expand' } : { index: null, action: null };
  if (key === 'ArrowLeft') return { index: nodes[current]?.parent ?? null, action: 'move' };
  if (key === 'Home') return { index: 0, action: 'move' };
  if (key === 'Enter' || key === ' ') return { index: current, action: 'toggle' };
  if (key === 'Escape') return { index: current, action: 'close' };
  if (key.toLowerCase() === 'f') return { index: null, action: 'nextFailure' };
  if (key === 'ArrowUp' || key === 'ArrowDown') {
    const candidates = [];
    for (let i = 0; i < nodes.length; i++) if (positions[i]?.x === positions[current]?.x) candidates.push(i);
    candidates.sort((a, b) => positions[a].y - positions[b].y);
    const at = candidates.indexOf(current);
    return { index: candidates[at + (key === 'ArrowUp' ? -1 : 1)] ?? null, action: 'move' };
  }
  return { index: null, action: null };
}

export function clampZoom(value) { return Math.max(.25, Math.min(2, value)); }

export function zoomAroundPoint({ scale, x, y }, point, nextScale) {
  const next = clampZoom(nextScale);
  return { scale: next, x: point.x - (point.x - x) * (next / scale), y: point.y - (point.y - y) * (next / scale) };
}

export function fitZoom(bounds, viewport, margin = 20) {
  if (bounds.width <= 0 || bounds.height <= 0) return 1;
  return Math.min(1, (viewport.width - margin * 2) / bounds.width, (viewport.height - margin * 2) / bounds.height);
}

export function durationShare(duration, traceDuration) {
  if (!traceDuration) return null;
  return Math.min(100, Math.max(0, duration / traceDuration * 100));
}

if (typeof document !== 'undefined') {
  const data = JSON.parse(document.getElementById('graph-data').textContent);
  const root = document.getElementById('graph');
  root.textContent = '';
  const heading = document.createElement('h1'); heading.textContent = data.trace.name; root.append(heading);
  const canvas = document.createElement('section'); canvas.className = 'graph-canvas'; canvas.setAttribute('role', 'tree'); root.append(canvas);
  const positions = layout(data.spans);
  const nodes = [{name:data.trace.name,status:data.trace.status,duration:data.trace.duration}, ...data.spans];
  nodes.forEach((node, i) => { const card = document.createElement('button'); card.className = 'graph-card'; card.setAttribute('role','treeitem'); card.textContent = `${node.name} · ${node.status} · ${node.duration} ms`; card.style.transform = `translate(${positions[i].x}px, ${positions[i].y}px)`; canvas.append(card); });
}
