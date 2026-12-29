// Pure graph logic stays usable from Node; browser rendering is guarded below.
const GRID_X = 280;
const GRID_Y = 72;
const CARD_LIMIT = 5000;
export const CARD_W = 220;
export const CARD_H = 56;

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

// Positions for every card in `visible` (all cards when omitted). Collapsed
// subtrees take no rows, so the layout closes up around them.
export function layoutBounds(positions, visible = null, detail = null) {
  const indices = visible ?? new Set(positions.map((_, index) => index));
  let left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity;
  for (const index of indices) {
    const point = positions[index];
    if (!point) continue;
    left = Math.min(left, point.x);
    top = Math.min(top, point.y);
    right = Math.max(right, point.x + CARD_W);
    bottom = Math.max(bottom, point.y + CARD_H);
    if (detail?.index === index) {
      right = Math.max(right, point.x + detail.width);
      bottom = Math.max(bottom, point.y + detail.height);
    }
  }
  return { x: left, y: top, width: right - left, height: bottom - top };
}

export function layout(input, visible = null, detail = null) {
  const nodes = graphNodes(input);
  const positions = Array(nodes.length);
  const shown = index => !visible || visible.has(index);
  if (detail) {
    const depths = depthsOf(nodes);
    const widths = new Map();
    for (let i = 0; i < nodes.length; i++) if (shown(i)) widths.set(depths[i], Math.max(widths.get(depths[i]) ?? CARD_W, i === detail.index ? detail.width : CARD_W));
    const columns = new Map([[0, 0]]);
    for (let depth = 1; widths.has(depth); depth++) columns.set(depth, columns.get(depth - 1) + widths.get(depth - 1) + 60);
    const sizes = Array(nodes.length);
    const stack = [{ index: 0, exit: false }];
    while (stack.length) {
      const item = stack.pop();
      if (!item.exit) {
        stack.push({ ...item, exit: true });
        for (let i = nodes[item.index].children.length - 1; i >= 0; i--) if (shown(nodes[item.index].children[i])) stack.push({ index: nodes[item.index].children[i], exit: false });
      } else {
        const children = nodes[item.index].children.filter(shown);
        const own = item.index === detail.index ? detail.height : CARD_H;
        const total = children.reduce((sum, child) => sum + sizes[child].height, 0) + Math.max(0, children.length - 1) * 16;
        sizes[item.index] = { height: Math.max(own, total), own };
      }
    }
    const place = [{ index: 0, top: 0 }];
    while (place.length) {
      const { index, top } = place.pop();
      const children = nodes[index].children.filter(shown);
      const childHeight = children.reduce((sum, child) => sum + sizes[child].height, 0) + Math.max(0, children.length - 1) * 16;
      const ownTop = top + (sizes[index].height - sizes[index].own) / 2;
      positions[index] = { x: columns.get(depths[index]) ?? depths[index] * GRID_X, y: ownTop };
      let nextTop = top + (sizes[index].height - childHeight) / 2;
      for (const child of children) {
        place.push({ index: child, top: nextTop });
        nextTop += sizes[child].height + 16;
      }
    }
    return positions;
  }
  let row = 0;
  const stack = [{ index: 0, depth: 0, exit: false }];
  while (stack.length) {
    const item = stack.pop();
    const children = (nodes[item.index].children ?? []).filter(shown);
    if (!item.exit) {
      stack.push({ ...item, exit: true });
      for (let i = children.length - 1; i >= 0; i--) stack.push({ index: children[i], depth: item.depth + 1, exit: false });
    } else {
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

// Depth of every card below the trace card (0), by a pre-order walk, so a child
// stored before its parent and the Unattached subtree get the right level.
export function depthsOf(nodes) {
  const depths = new Array(nodes.length).fill(0);
  const stack = [0];
  while (stack.length) {
    const index = stack.pop();
    for (const child of nodes[index].children) { depths[child] = depths[index] + 1; stack.push(child); }
  }
  return depths;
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

export function visibleNodes(nodes, expanded) {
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

// Which cards are open on first paint, within `budget` visible cards. A card
// opens only when all its children fit, so the visible set is always exactly
// what `expanded` implies. Priority: the path to the first failure origin
// (always opened, up to the ceiling), the paths to later origins, then level by
// level from the trace card.
export function initialExpansion(nodes, { budget = 500 } = {}) {
  const limit = Math.min(CARD_LIMIT, Math.max(1, budget));
  const expanded = new Set();
  let count = 1;
  const open = (index, force = false) => {
    if (expanded.has(index)) return true;
    const added = nodes[index].children.length;
    if (!added || (!force && count + added > limit) || count + added > CARD_LIMIT) return false;
    expanded.add(index);
    count += added;
    return true;
  };

  failurePaths(nodes).forEach((path, n) => {
    for (let i = 0; i < path.length - 1; i++) if (!open(path[i], n === 0)) break;
  });

  const queue = [0];
  for (let head = 0; head < queue.length; head++) {
    const index = queue[head];
    if (!open(index)) continue;
    queue.push(...nodes[index].children);
  }

  const visible = visibleNodes(nodes, expanded);
  const counts = descendantCounts(nodes);
  const hiddenCounts = new Map();
  for (const index of visible) {
    if (!nodes[index].children.length) continue;
    const hidden = expanded.has(index) ? counts[index] - subtreeVisible(nodes, index, visible) : counts[index];
    if (hidden) hiddenCounts.set(index, hidden);
  }
  return { expanded, visible, hiddenCounts };
}

function subtreeVisible(nodes, index, visible) {
  let total = 0;
  const stack = [...nodes[index].children];
  while (stack.length) {
    const child = stack.pop();
    if (!visible.has(child)) continue;
    total++;
    stack.push(...nodes[child].children);
  }
  return total;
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
  if (key === 'Enter') return { index: current, action: 'toggleDetails' };
  if (key === ' ') return { index: current, action: 'toggle' };
  if (key === 'Escape') return { index: current, action: 'close' };
  if (key.toLowerCase() === 'f') return { index: null, action: 'nextFailure' };
  if (key === 'ArrowUp' || key === 'ArrowDown') {
    const candidates = [];
    const visible = visibleNodes(nodes, expanded);
    for (let i = 0; i < nodes.length; i++) if (visible.has(i) && positions[i]?.x === positions[current]?.x) candidates.push(i);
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

export function executedRows(lines, src, firstLine) {
  if (!lines || typeof lines !== 'object' || Array.isArray(lines)) return [];
  if (!Number.isSafeInteger(firstLine) || firstLine < 1 || firstLine > 10000000) return [];
  const start = firstLine;
  if (!src || typeof src !== 'object' || Array.isArray(src) || typeof src.text !== 'string' || !Array.isArray(src.exec)) return [];
  const text = src.text.slice(0, 100 * 1024);
  const source = src.exec.slice(0, 2000);
  const rows = text.split('\n').slice(0, Math.min(2000, 10000000 - start + 1));
  const hits = new Map();
  if (lines.hits && typeof lines.hits === 'object' && !Array.isArray(lines.hits)) {
    for (const [key, count] of Object.entries(lines.hits).slice(0, 10000)) {
      const number = Number(key);
      if (/^[1-9][0-9]*$/.test(key) && Number.isSafeInteger(number) && number <= 10000000 && Number.isSafeInteger(count) && count >= 1) hits.set(number, count);
    }
  }
  const executable = new Set(source.filter(value => Number.isSafeInteger(value) && value >= 0 && value < 10000000));
  return rows.map((row, index) => {
    const line = start + index;
    const count = hits.get(line) ?? 0;
    return { line, text: row, hits: count, state: count ? 'ran' : executable.has(index) ? 'idle' : 'none' };
  });
}

export function durationShare(duration, traceDuration) {
  if (!traceDuration) return null;
  return Math.min(100, Math.max(0, duration / traceDuration * 100));
}


// ---------------------------------------------------------------------------
// Browser part. Trace content only ever reaches the page through textContent;
// positions are set through CSSOM (element.style.x), never style attributes,
// because the CSP forbids inline styles.
// ---------------------------------------------------------------------------

const SVG_NS = 'http://www.w3.org/2000/svg';
const GLYPHS = { ok: '✓', failed: '✕', running: '…', unknown: '?' };
const ZOOM_STEP = 1.2;
const EDGE_PAD = 24;

function h(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function button(label, text, extra = {}) {
  const node = h('button', '', text);
  node.type = 'button';
  if (label) node.setAttribute('aria-label', label);
  if (extra.title) node.title = extra.title;
  return node;
}

function mountGraph(data, root) {
  performance.mark('graph-start');
  const nodes = buildTree(data);
  Object.assign(nodes[0], {
    state: data.trace.state, status: data.trace.status, duration_ms: data.trace.duration_ms,
    app: data.trace.app, id: data.trace.id,
    error: data.trace.error, input: data.trace.input, output: data.trace.output, attributes: data.trace.attributes,
  });
  const reduceMotion = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const origins = failureOrigins(nodes);
  const failedPaths = new Set(failurePaths(nodes).flat());

  let expanded = initialExpansion(nodes).expanded;
  let visible = visibleNodes(nodes, expanded);
  let positions = [];
  let selected = origins[0] ?? (data.trace.state === 'failed' ? 0 : null);
  if (selected != null && !visible.has(selected)) selected = 0;
  let tabStop = selected ?? 0;
  let scale = 1;
  let tx = 0;
  let ty = 0;
  let noticeTimer = 0;
  let restoringFocus = false; // focus moved back to a card without selecting it

  // --- structure ---------------------------------------------------------
  const canvas = h('section', 'graph-canvas');
  canvas.setAttribute('aria-label', 'Trace graph');
  const layer = h('div', 'graph-layer');
  layer.setAttribute('role', 'tree');
  layer.setAttribute('aria-label', `Spans of ${data.trace.name}`);
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('class', 'graph-connectors');
  svg.setAttribute('aria-hidden', 'true');
  layer.append(svg);

  const pill = h('span', 'graph-failure-pill');
  const nextButton = button('', 'Next failure');
  const failures = h('div', 'graph-failures');
  failures.append(pill, nextButton);
  const zoomOut = button('Zoom out', '−');
  const zoomReset = button('', '100%', { title: 'Reset to 100%. Ctrl + wheel zooms.' });
  const zoomIn = button('Zoom in', '+');
  const fit = button('', 'Fit');
  const zoomBar = h('div', 'graph-zoom');
  zoomBar.append(zoomOut, zoomReset, zoomIn, fit);
  const notice = h('div', 'graph-notice');
  notice.setAttribute('role', 'status');
  const detailsLayer = h('div', 'graph-detail-layer');
  const overlay = h('div', 'graph-overlay');
  overlay.append(failures, zoomBar, notice);
  canvas.append(layer, detailsLayer, overlay);

  root.append(canvas);

  // --- helpers -------------------------------------------------------------
  const cards = new Map();
  let detailIndex = null;
  let detailRegion = null;
  let pointerFocusIndex = null;
  const share = nodes.map(node => (node.kind === 'trace' || node.synthetic ? null : durationShare(node.duration_ms ?? 0, data.trace.duration_ms)));
  const depths = depthsOf(nodes);
  const totals = descendantCounts(nodes);
  const position = new Array(nodes.length).fill(0); // 0-based place among siblings
  for (const node of nodes) node.children.forEach((child, place) => { position[child] = place; });

  const statusText = node => node.synthetic ? `${node.children.length} unplaced` : `${node.status ?? 'unknown'} · ${node.duration_ms ?? 0} ms`;
  function announce(message, listLink = false) {
    clearTimeout(noticeTimer);
    notice.replaceChildren(message);
    if (listLink) {
      const link = h('a', '', 'Open the list view');
      link.href = document.querySelector('.view-switch a')?.href ?? '/';
      notice.append(' ', link);
    }
    notice.classList.add('show');
    noticeTimer = setTimeout(() => { notice.classList.remove('show'); notice.replaceChildren(); }, listLink ? 9000 : 3500);
  }

  function applyTransform(animated = false) {
    layer.classList.toggle('animated', animated && !reduceMotion);
    detailsLayer.classList.toggle('animated', animated && !reduceMotion);
    const transform = `translate(${tx}px, ${ty}px) scale(${scale})`;
    layer.style.transform = transform;
    detailsLayer.style.transform = transform;
    zoomReset.textContent = `${Math.round(scale * 100)}%`;
  }

  const area = () => ({ width: canvas.clientWidth, height: canvas.clientHeight });
  const screenBox = index => {
    const p = positions[index];
    const expanded = detailIndex === index && detailRegion;
    return { left: tx + p.x * scale, top: ty + p.y * scale, width: (expanded ? detailRegion.offsetWidth : CARD_W) * scale, height: (expanded ? CARD_H + detailRegion.offsetHeight : CARD_H) * scale };
  };
  const freeArea = () => {
    const canvasRect = canvas.getBoundingClientRect();
    const failureRect = failures.getBoundingClientRect();
    const zoomRect = zoomBar.getBoundingClientRect();
    const top = Math.max(EDGE_PAD, failureRect.bottom - canvasRect.top + EDGE_PAD);
    const bottom = Math.min(canvas.clientHeight - EDGE_PAD, zoomRect.top - canvasRect.top - EDGE_PAD);
    return { top, bottom: Math.max(top, bottom) };
  };

  function fitExpandedTarget(index) {
    if (detailIndex !== index || !detailRegion) return;
    const a = area();
    const free = freeArea();
    const width = Math.max(1, a.width - 2 * EDGE_PAD);
    const height = Math.max(1, free.bottom - free.top);
    const fitScale = Math.max(0.25, Math.min(2, width / detailRegion.offsetWidth, height / (CARD_H + detailRegion.offsetHeight)));
    scale = Math.min(scale, fitScale);
  }

  function avoidZoomOverlap(index, padY) {
    if (detailIndex !== index || !detailRegion) return;
    const canvasRect = canvas.getBoundingClientRect();
    const zoomRect = zoomBar.getBoundingClientRect();
    const zoom = { left: zoomRect.left - canvasRect.left, top: zoomRect.top - canvasRect.top, right: zoomRect.right - canvasRect.left, bottom: zoomRect.bottom - canvasRect.top };
    const current = screenBox(index);
    const overlapsZoom = current.left < zoom.right && current.left + current.width > zoom.left && current.top < zoom.bottom && current.top + current.height > zoom.top;
    if (!overlapsZoom) return;
    const overlap = current.top + current.height - (zoom.top - EDGE_PAD);
    ty -= Math.min(overlap, Math.max(0, current.top - padY));
  }

  function centerOn(index, animated) {
    const p = positions[index];
    if (!p || !canvas.clientWidth) return;
    fitExpandedTarget(index);
    const a = area();
    const free = freeArea();
    const box = screenBox(index);
    tx = a.width / 2 - (box.left - tx + box.width / 2);
    const centerY = (free.top + free.bottom) / 2;
    ty = centerY - (box.top - ty + box.height / 2);
    const padY = Math.min(EDGE_PAD, Math.max(0, (a.height - box.height) / 2));
    avoidZoomOverlap(index, padY);
    applyTransform(animated);
  }

  // Pan the least amount that brings a card fully inside the free canvas area.
  function keepVisible(index, animated = false) {
    if (index == null || !positions[index] || !canvas.clientWidth) return;
    const a = area();
    const box = screenBox(index);
    const pad = Math.min(EDGE_PAD, Math.max(0, (a.width - box.width) / 2));
    const padY = Math.min(EDGE_PAD, Math.max(0, (a.height - box.height) / 2));
    if (box.left < pad) tx += pad - box.left;
    else if (box.left + box.width > a.width - pad) tx -= box.left + box.width - (a.width - pad);
    if (box.top < padY) ty += padY - box.top;
    else if (box.top + box.height > a.height - padY) ty -= box.top + box.height - (a.height - padY);
    avoidZoomOverlap(index, padY);
    applyTransform(animated);
  }

  function fitAll() {
    const bounds = layoutBounds(positions, visible, detailIndex == null || !detailRegion ? null : {
      index: detailIndex, width: detailRegion.offsetWidth, height: CARD_H + detailRegion.offsetHeight,
    });
    const a = area();
    scale = Math.max(.25, fitZoom(bounds, a, 72));
    // At the 25% floor a deep graph cannot fit: keep the start (trace card) in view.
    tx = bounds.width * scale > a.width - 48 ? 24 - bounds.x * scale : (a.width - bounds.width * scale) / 2 - bounds.x * scale;
    ty = (a.height - bounds.height * scale) / 2 - bounds.y * scale;
    applyTransform(true);
  }

  // Zoom around selected card when possible, including its expanded payload footprint.
  function zoomAnchor() {
    const a = area();
    if (selected != null && positions[selected]) {
      const b = screenBox(selected);
      const x = b.left + b.width / 2, y = b.top + b.height / 2;
      if (x >= 0 && x <= a.width && y >= 0 && y <= a.height) return { x, y };
    }
    return { x: a.width / 2, y: a.height / 2 };
  }

  function zoomTo(next, point = zoomAnchor()) {
    const moved = zoomAroundPoint({ scale, x: tx, y: ty }, point, next);
    scale = moved.scale; tx = moved.x; ty = moved.y;
    applyTransform();
  }

  // --- cards -----------------------------------------------------------------
  function createCard(index) {
    const node = nodes[index];
    const card = h('div', `graph-card state-${node.state ?? 'unknown'}${node.synthetic ? ' unattached' : ''}${node.children.length ? ' has-children' : ''}${share[index] != null ? ' has-bar' : ''}`);
    card.setAttribute('role', 'treeitem');
    card.dataset.index = String(index);
    const marker = h('span', 'graph-marker', GLYPHS[node.state] ?? GLYPHS.unknown);
    marker.setAttribute('aria-hidden', 'true');
    const copy = h('span', 'graph-card-copy');
    copy.append(h('span', 'graph-name', node.name), h('span', 'graph-subtitle', statusText(node)));
    card.append(marker, copy);
    if (node.children.length) {
      const toggle = h('span', 'graph-toggle');
      toggle.setAttribute('aria-hidden', 'true');
      toggle.append(h('span', 'graph-badge'));
      toggle.addEventListener('click', event => {
        event.stopPropagation();
        pointerFocusIndex = null;
        const collapsingSelectedDescendant = expanded.has(index) && selected != null && selected !== index && isDescendant(selected, index);
        if (!collapsingSelectedDescendant) select(index);
        toggleCard(index);
      });
      card.append(toggle);
    }
    if (share[index] != null) {
      const bar = h('span', 'graph-duration');
      bar.setAttribute('aria-hidden', 'true');
      bar.style.width = `calc((100% - 24px) * ${share[index] / 100})`;
      bar.title = `${Math.round(share[index])}% of the trace`;
      card.append(bar);
    }
    card.addEventListener('click', () => { pointerFocusIndex = null; activateCard(index); });
    card.addEventListener('focus', () => { if (!restoringFocus && pointerFocusIndex !== index) select(index); });
    cards.set(index, card);
    return card;
  }

  // Cards are kept in pre-order so assistive technology reads them in the same
  // order as the picture. Re-inserting a card drops focus, so restore it.
  function renderStructure() {
    visible = visibleNodes(nodes, expanded);
    if (detailIndex != null && !visible.has(detailIndex)) detailIndex = null;
    ensureDetails();
    const detailSize = detailIndex == null ? null : { index: detailIndex, width: detailRegion.offsetWidth, height: CARD_H + detailRegion.offsetHeight };
    positions = layout(nodes, visible, detailSize);
    const hadFocus = layer.contains(document.activeElement);
    for (const [index, card] of cards) if (!visible.has(index)) { card.remove(); cards.delete(index); }

    const order = [];
    const stack = [0];
    while (stack.length) {
      const index = stack.pop();
      order.push(index);
      if (!expanded.has(index)) continue;
      for (let i = nodes[index].children.length - 1; i >= 0; i--) stack.push(nodes[index].children[i]);
    }
    const shownBelow = new Array(nodes.length).fill(0); // visible descendants, children before parents
    for (let k = order.length - 1; k > 0; k--) shownBelow[nodes[order[k]].parent] += shownBelow[order[k]] + 1;
    let cursor = svg.nextSibling;
    for (const index of order) {
      const card = cards.get(index) ?? createCard(index);
      if (card !== cursor) layer.insertBefore(card, cursor);
      else cursor = cursor.nextSibling;
      const node = nodes[index];
      const p = positions[index];
      card.style.transform = `translate(${p.x}px, ${p.y}px)`;
      card.setAttribute('aria-level', String(depths[index] + 1));
      card.setAttribute('aria-posinset', String(position[index] + 1));
      card.setAttribute('aria-setsize', String(node.parent == null ? 1 : nodes[node.parent].children.length));
      card.setAttribute('aria-label', node.synthetic ? `${node.name}, ${statusText(node)}` : `${node.name}, ${node.status ?? 'unknown'}, ${node.duration_ms ?? 0} ms`);
      if (detailIndex === index) card.setAttribute('aria-controls', detailRegion.id);
      else card.removeAttribute('aria-controls');
      if (node.children.length) {
        card.setAttribute('aria-expanded', String(expanded.has(index)));
        const hidden = totals[index] - shownBelow[index];
        const badge = card.querySelector('.graph-badge');
        badge.textContent = hidden ? `+${hidden}` : String(node.children.length);
        badge.title = hidden ? `${hidden} hidden below` : `${node.children.length} ${node.children.length === 1 ? 'child' : 'children'}`;
      }
    }
    if (!visible.has(tabStop)) tabStop = 0;
    renderConnectors();
    renderSelection();
    positionDetails();
    if (hadFocus) cards.get(tabStop)?.focus({ preventScroll: true });
  }

  function renderConnectors() {
    svg.replaceChildren();
    for (const index of visible) {
      const from = positions[index];
      for (const child of nodes[index].children) {
        if (!visible.has(child)) continue;
        const to = positions[child];
        const x1 = from.x + CARD_W, y1 = from.y + CARD_H / 2, x2 = to.x, y2 = to.y + CARD_H / 2;
        const mid = (x1 + x2) / 2;
        const path = document.createElementNS(SVG_NS, 'path');
        path.setAttribute('d', `M${x1} ${y1}C${mid} ${y1} ${mid} ${y2} ${x2} ${y2}`);
        if (failedPaths.has(child)) path.setAttribute('class', 'failure-edge');
        svg.append(path);
      }
    }
  }

  function renderSelection() {
    for (const [index, card] of cards) {
      card.setAttribute('aria-selected', String(index === selected));
      card.tabIndex = index === tabStop ? 0 : -1;
    }
    const at = origins.indexOf(selected);
    pill.textContent = !origins.length ? '' : at >= 0 ? `Failure ${at + 1} of ${origins.length}` : `${origins.length} ${origins.length === 1 ? 'failure' : 'failures'}`;
    nextButton.disabled = !origins.length;
  }

  // Keep same region node through geometry changes so focus and scroll survive.
  function ensureDetails() {
    if (detailRegion && detailIndex != null && Number(detailRegion.dataset.index) === detailIndex) return;
    detailRegion?.remove();
    detailRegion = null;
    if (detailIndex == null || !visible.has(detailIndex)) return;
    const node = nodes[detailIndex];
    const region = h('div', 'graph-detail');
    region.dataset.index = String(detailIndex);
    region.id = `graph-detail-${detailIndex}`;
    region.setAttribute('role', 'region');
    region.setAttribute('aria-label', `Payload for ${node.name}`);
    region.tabIndex = 0;
    let any = false;
    for (const [label, value] of [['Error', node.error], ['Input', node.input], ['Output', node.output], ['Attributes', node.attributes]]) {
      if (value == null) continue;
      any = true;
      region.append(h('h3', '', label));
      const pre = h('pre', '', JSON.stringify(value, null, 2));
      pre.tabIndex = 0;
      pre.setAttribute('role', 'group');
      pre.setAttribute('aria-label', label);
      region.append(pre);
    }
    const pt = node.attributes?.pt;
    if (pt?.lines && typeof pt.lines === 'object') {
      region.append(h('h3', '', 'Executed code'));
      const src = nodes[0].attributes?.pt?.src?.[pt.fp];
      const rows = executedRows(pt.lines, src, pt.line);
      if (!src || typeof src.text !== 'string' || !Array.isArray(src.exec)) {
        region.append(h('p', 'graph-detail-empty', 'Source not stored.'));
        const list = h('pre', 'graph-executed-numbers');
        const hits = pt.lines.hits && typeof pt.lines.hits === 'object' ? pt.lines.hits : {};
        list.textContent = Object.entries(hits).slice(0, 2000).filter(([line, count]) => /^[1-9][0-9]*$/.test(line) && Number.isSafeInteger(Number(line)) && Number(line) <= 10000000 && Number.isSafeInteger(count) && count >= 1).map(([line, count]) => `${line}: ${count}×`).join('\n');
        region.append(list);
      } else if (!Number.isSafeInteger(pt.line) || pt.line < 1 || pt.line > 10000000) {
        region.append(h('p', 'graph-detail-empty', 'Source line unavailable.'));
        const list = h('pre', 'graph-executed-numbers');
        const hits = pt.lines.hits && typeof pt.lines.hits === 'object' ? pt.lines.hits : {};
        list.textContent = Object.entries(hits).slice(0, 2000).filter(([line, count]) => /^[1-9][0-9]*$/.test(line) && Number.isSafeInteger(Number(line)) && Number(line) <= 10000000 && Number.isSafeInteger(count) && count >= 1).map(([line, count]) => `${line}: ${count}×`).join('\n');
        region.append(list);
      } else {
        if (typeof src.file === 'string') region.append(h('p', 'graph-detail-empty', src.file));
        const code = h('pre', 'graph-executed-code');
        for (const row of rows) {
          const line = h('span', `graph-executed-row ${row.state}`, `${row.line}  ${row.state === 'ran' ? `▶ ${row.hits}×` : row.state === 'idle' ? '·' : ' '}  ${row.text}`);
          code.append(line);
        }
        region.append(code);
      }
      if (Number.isSafeInteger(pt.lines.more) && pt.lines.more > 0) region.append(h('p', 'graph-detail-empty', `Path cut; ${pt.lines.more} path entries omitted.`));
      if (pt.lines.cut === true) region.append(h('p', 'graph-detail-empty', 'Path cut; counts may be incomplete.'));
    }
    if (!any && !pt?.lines) region.append(h('p', 'graph-detail-empty', 'No payload was recorded.'));
    region.addEventListener('wheel', event => {
      if (!event.ctrlKey && !event.metaKey) event.stopPropagation();
    }, { passive: true });
    region.addEventListener('keydown', event => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      const index = detailIndex;
      detailIndex = null;
      renderStructure();
      selected = null;
      renderSelection();
      restoringFocus = true;
      cards.get(index)?.focus({ preventScroll: true });
      restoringFocus = false;
    });
    detailsLayer.append(region);
    detailRegion = region;
  }

  function positionDetails() {
    if (detailRegion && detailIndex != null) {
      detailRegion.style.transform = `translate(${positions[detailIndex].x}px, ${positions[detailIndex].y + CARD_H}px)`;
    }
  }

  // --- actions -------------------------------------------------------------------
  function select(index, { center = false } = {}) {
    selected = index;
    tabStop = index;
    renderSelection();
    if (detailIndex != null && detailIndex !== index) { detailIndex = null; renderStructure(); }
    if (index == null) return;
    // Layout includes any expanded payload wrapper.
    if (center) centerOn(index, true); else keepVisible(index, true);
  }

  // Selection follows focus: the focus handler selects and pans the card into view.
  function focusCard(index) {
    const card = cards.get(index);
    if (document.activeElement === card) select(index);
    else card?.focus({ preventScroll: true });
  }

  function activateCard(index) {
    detailIndex = detailIndex === index ? null : index;
    selected = index;
    tabStop = index;
    renderStructure();
    renderSelection();
    fitExpandedTarget(index);
    keepVisible(index, true);
  }

  function setExpanded(next, anchor) {
    const before = anchor == null ? null : screenBox(anchor);
    expanded = next;
    renderStructure();
    if (before) { // keep the card under the pointer where it was
      const after = screenBox(anchor);
      tx += before.left - after.left;
      ty += before.top - after.top;
      applyTransform();
    }
  }

  function wouldExceed(next) {
    const result = expand({ visibleCount: visible.size, addedCount: visibleNodes(nodes, next).size - visible.size });
    if (result.refused) announce(`Showing more than ${CARD_LIMIT.toLocaleString('en-US')} cards would slow the page.`, true);
    return result.refused;
  }

  function toggleCard(index) {
    if (!nodes[index].children.length) return;
    const next = new Set(expanded);
    if (next.has(index)) {
      next.delete(index);
      const inside = selected != null && selected !== index && isDescendant(selected, index);
      setExpanded(next, index);
      if (inside) { select(index); announce(`Selection moved to ${nodes[index].name}.`); }
      return;
    }
    next.add(index);
    if (wouldExceed(next)) return;
    setExpanded(next, index);
  }

  function isDescendant(index, ancestor) {
    for (let p = nodes[index].parent; p != null; p = nodes[p].parent) if (p === ancestor) return true;
    return false;
  }

  function goToNextFailure() {
    if (!origins.length) return;
    const result = nextFailure(nodes, origins, selected, expanded);
    if (result.refused) { announce(`Showing that failure would exceed ${CARD_LIMIT.toLocaleString('en-US')} cards.`, true); return; }
    if (result.expanded.size !== expanded.size) setExpanded(result.expanded);
    detailIndex = result.index;
    renderStructure();
    select(result.index, { center: true });
    cards.get(result.index)?.focus({ preventScroll: true });
    announce(`Failure ${origins.indexOf(result.index) + 1} of ${origins.length}: ${nodes[result.index].name}`);
  }

  // --- input -----------------------------------------------------------------------
  canvas.addEventListener('pointerdown', event => {
    const card = event.target.closest('.graph-card');
    pointerFocusIndex = card ? Number(card.dataset.index) : null;
  }, true);
  canvas.addEventListener('pointercancel', () => { pointerFocusIndex = null; });
  canvas.addEventListener('pointerup', () => { setTimeout(() => { pointerFocusIndex = null; }, 0); }, true);
  nextButton.addEventListener('click', goToNextFailure);
  zoomOut.addEventListener('click', () => zoomTo(scale / ZOOM_STEP));
  zoomIn.addEventListener('click', () => zoomTo(scale * ZOOM_STEP));
  zoomReset.addEventListener('click', () => zoomTo(1));
  fit.addEventListener('click', fitAll);

  canvas.addEventListener('keydown', event => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const { key } = event;
    if (key === '+' || key === '=') { event.preventDefault(); zoomTo(scale * ZOOM_STEP); return; }
    if (key === '-') { event.preventDefault(); zoomTo(scale / ZOOM_STEP); return; }
    if (key === '0') { event.preventDefault(); zoomTo(1); return; }
    if (key === '1') { event.preventDefault(); fitAll(); return; }
    const current = Number(document.activeElement?.dataset?.index);
    if (!Number.isInteger(current)) return;
    const target = keyboardTarget(key, nodes, current, expanded, positions);
    if (target.action == null) return;
    event.preventDefault();
    if (target.action === 'toggle') toggleCard(current);
    else if (target.action === 'toggleDetails') activateCard(current);
    else if (target.action === 'nextFailure') goToNextFailure();
    else if (target.action === 'close') {
      detailIndex = null; selected = null; renderStructure();
      cards.get(current)?.focus({ preventScroll: true });
      renderSelection();
    }
    else if (target.index != null) {
      if (target.action === 'expand') {
        const next = new Set(expanded).add(current);
        if (wouldExceed(next)) return;
        setExpanded(next);
      }
      focusCard(target.index);
    }
  });

  canvas.addEventListener('wheel', event => {
    event.preventDefault();
    const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? canvas.clientHeight : 1;
    if (event.ctrlKey || event.metaKey) {
      const box = canvas.getBoundingClientRect();
      zoomTo(scale * Math.exp(-event.deltaY * unit * .01), { x: event.clientX - box.left, y: event.clientY - box.top });
    } else {
      tx -= event.deltaX * unit;
      ty -= event.deltaY * unit;
      applyTransform();
    }
  }, { passive: false });

  let drag = null;
  canvas.addEventListener('pointerdown', event => {
    if (event.button !== 0 || event.target.closest('.graph-card, .graph-detail, button, a, .graph-failures')) return;
    drag = { id: event.pointerId, x: event.clientX, y: event.clientY, tx, ty, moved: false };
    canvas.setPointerCapture(event.pointerId);
  });
  canvas.addEventListener('pointermove', event => {
    if (!drag || event.pointerId !== drag.id) return;
    const dx = event.clientX - drag.x, dy = event.clientY - drag.y;
    if (!drag.moved && Math.hypot(dx, dy) < 4) return;
    drag.moved = true;
    canvas.classList.add('dragging');
    tx = drag.tx + dx; ty = drag.ty + dy;
    applyTransform();
  });
  const endDrag = event => {
    if (!drag || event.pointerId !== drag.id) return;
    canvas.classList.remove('dragging');
    if (!drag.moved && event.type === 'pointerup') { detailIndex = null; selected = null; renderStructure(); renderSelection(); }
    drag = null;
  };
  canvas.addEventListener('pointerup', endDrag);
  canvas.addEventListener('pointercancel', endDrag);

  new ResizeObserver(() => { renderStructure(); fitExpandedTarget(detailIndex); keepVisible(selected); }).observe(canvas);

  // --- first paint -------------------------------------------------------------------
  renderStructure();
  if (selected == null) fitAll();
  else centerOn(selected, false);
  requestAnimationFrame(() => requestAnimationFrame(() => performance.mark('graph-painted')));
}

if (typeof document !== 'undefined') {
  const root = document.getElementById('graph-root');
  const block = document.getElementById('graph-data');
  if (root && block) {
    root.textContent = '';
    mountGraph(JSON.parse(block.textContent), root);
  }
}
