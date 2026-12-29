import test from 'node:test';
import assert from 'node:assert/strict';
import {
  buildTree, layout, failureOrigins, failurePaths, initialExpansion, expand,
  nextFailure, keyboardTarget, clampZoom, zoomAroundPoint, fitZoom, durationShare, visibleNodes, depthsOf, layoutBounds, executedRows,
} from './graph.js';

const span = (name, parent = null, state = 'ok', orphan = false) => ({ name, parent, state, orphan });
const tree = (spans) => buildTree({ trace: { name: 'Trace' }, spans });

function assertNoOverlap(nodes, positions) {
  const seen = new Set();
  for (let i = 0; i < positions.length; i++) {
    const point = positions[i];
    assert.ok(point && Number.isFinite(point.x) && Number.isFinite(point.y), `missing position ${i}`);
    const cell = `${point.x}:${point.y}`;
    assert.ok(!seen.has(cell), `overlap at ${cell}`);
    seen.add(cell);
  }
}

test('buildTree preserves nested and parallel stored order under trace root', () => {
  const nodes = tree([span('A'), span('B', 0), span('C', 0), span('D', 1)]);
  assert.equal(nodes[0].name, 'Trace');
  assert.deepEqual(nodes[0].children.map(i => nodes[i].name), ['A']);
  assert.deepEqual(nodes[1].children.map(i => nodes[i].name), ['B', 'C']);
  assert.deepEqual(nodes[2].children.map(i => nodes[i].name), ['D']);
  const positions = layout(nodes);
  assertNoOverlap(nodes, positions);
  assert.equal(positions[1].y, (positions[2].y + positions[3].y) / 2);
});

test('layout gives several trace roots separate rows and handles empty trace', () => {
  const nodes = tree([span('A'), span('B'), span('C')]);
  const positions = layout(nodes);
  assertNoOverlap(nodes, positions);
  assert.equal(positions[0].x, 0);
  assert.deepEqual(nodes[0].children, [1, 2, 3]);
  assert.equal(nodes[0].children.length, 3);
  const empty = tree([]);
  assert.deepEqual(layout(empty), [{ x: 0, y: 0 }]);
  assert.deepEqual(layout([]), [{ x: 0, y: 0 }]);
});

test('layout places orphan descendants and head-less cycle in required Unattached order once', () => {
  const nodes = tree([
    span('normal'), span('orphan', null, 'ok', true), span('orphan-child', 1),
    span('P', 4), span('Q', 3), span('second-orphan', null, 'ok', true),
  ]);
  const unattached = nodes.findIndex(node => node.name === 'Unattached');
  assert.notEqual(unattached, -1);
  assert.deepEqual(nodes[unattached].children.map(i => nodes[i].name), ['orphan', 'second-orphan', 'P']);
  assert.deepEqual(nodes[unattached].children.map(i => nodes[i].name), ['orphan', 'second-orphan', 'P']);
  assert.equal(nodes.filter(node => !node.synthetic).length, 7);
  assert.equal(nodes.find(node => node.name === 'orphan').children.length, 1);
  assert.equal(nodes.find(node => node.name === 'P').children.map(i => nodes[i].name)[0], 'Q');
  assertNoOverlap(nodes, layout(nodes));
});

test('128-deep chain is iterative, centred and non-overlapping', () => {
  const nodes = tree(Array.from({ length: 128 }, (_, i) => span(String(i), i ? i - 1 : null)));
  const positions = layout(nodes);
  assert.equal(nodes.length, 129);
  assert.equal(positions[128].x, 128 * 280);
  assertNoOverlap(nodes, positions);
});

test('expanded layout reflows sibling subtrees around a larger selected card without overlap', () => {
  const nodes = tree([span('A'), span('B'), span('A1', 0), span('A2', 0), span('B1', 1)]);
  const visible = new Set(nodes.map((_, i) => i));
  const normal = layout(nodes, visible);
  const opened = layout(nodes, visible, { index: 1, width: 340, height: 300 });
  const rects = opened.map((point, index) => ({
    index, x: point.x, y: point.y,
    width: index === 1 ? 340 : 220,
    height: index === 1 ? 300 : 56,
  }));
  for (let i = 0; i < rects.length; i++) for (let j = i + 1; j < rects.length; j++) {
    const a = rects[i], b = rects[j];
    assert.ok(a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y,
      `expanded rectangles ${a.index} and ${b.index} intersect`);
  }
  assert.deepEqual(nodes[0].children.map(i => nodes[i].name), ['A', 'B']);
  assert.deepEqual(nodes[1].children.map(i => nodes[i].name), ['A1', 'A2']);
  assert.ok(opened[1].y < opened[2].y, 'root rows retain tree order');
  assert.ok(opened[3].y < opened[4].y, 'sibling rows retain tree order');
  assert.deepEqual(layout(nodes, visible), normal, 'closed-card layout keeps its existing coordinates');
});

test('expanded layout uses rendered payload dimensions for tiny and capped 100-KiB content', () => {
  const nodes = tree([span('A'), span('B'), span('A1', 0), span('B1', 1)]);
  const visible = new Set(nodes.map((_, i) => i));
  const positions = layout(nodes, visible, { index: 1, width: 340, height: 56 + 42 });
  const boxes = nodes.map((_, index) => ({
    x: positions[index].x, y: positions[index].y,
    width: index === 1 ? 340 : 220,
    height: index === 1 ? 56 + 42 : 56,
  }));
  assertNoRectIntersections(boxes);
  const tiny = layoutBounds(positions, visible, { index: 1, width: 340, height: 56 + 42 });
  assert.equal(tiny.height, Math.max(...boxes.map(box => box.y + box.height)) - tiny.y);
  assert.equal(tiny.width, Math.max(...boxes.map(box => box.x + box.width)) - tiny.x);

  // A 100-KiB payload is scroll-capped; use rendered region height, not viewport cap.
  const cappedHeight = 360;
  const tall = layout(nodes, visible, { index: 1, width: 340, height: 56 + cappedHeight });
  const tallBoxes = nodes.map((_, index) => ({
    x: tall[index].x, y: tall[index].y,
    width: index === 1 ? 340 : 220,
    height: index === 1 ? 56 + cappedHeight : 56,
  }));
  assertNoRectIntersections(tallBoxes);
  const bounds = layoutBounds(tall, visible, { index: 1, width: 340, height: 56 + cappedHeight });
  assert.equal(bounds.height, Math.max(...tallBoxes.map(box => box.y + box.height)) - bounds.y);
  assert.equal(bounds.width, Math.max(...tallBoxes.map(box => box.x + box.width)) - bounds.x);
});

function assertNoRectIntersections(boxes) {
  for (let i = 0; i < boxes.length; i++) for (let j = i + 1; j < boxes.length; j++) {
    const a = boxes[i], b = boxes[j];
    assert.ok(a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y,
      `rectangles ${i} and ${j} intersect`);
  }
}

test('5,000-span layout is linear, below 50 ms, and returns each card once', () => {
  const nodes = tree(Array.from({ length: 5000 }, (_, i) => span(String(i), i ? i - 1 : null)));
  const start = performance.now();
  const positions = layout(nodes);
  const elapsed = performance.now() - start;
  assert.equal(positions.length, 5001);
  assert.equal(new Set(positions.map(p => `${p.x}:${p.y}`)).size, positions.length);
  assert.ok(elapsed < 50, `layout took ${elapsed.toFixed(2)} ms`);
  const expandedStart = performance.now();
  const expandedPositions = layout(nodes, null, { index: 2500, width: 340, height: 300 });
  const expandedElapsed = performance.now() - expandedStart;
  assert.equal(expandedPositions.length, 5001);
  assert.ok(expandedElapsed < 50, `expanded layout took ${expandedElapsed.toFixed(2)} ms`);
});

test('failure origins and paths preserve failure-chain order', () => {
  const nodes = tree([span('P', null, 'failed'), span('Q', 0, 'failed'), span('R', null, 'failed')]);
  assert.deepEqual(failureOrigins(nodes), [2, 3]);
  assert.deepEqual(failurePaths(nodes), [[0, 1, 2], [0, 3]]);
});

test('initial expansion opens the first failure path, then fills level by level without partial cards', () => {
  const nodes = tree([span('A', null, 'failed'), span('B', 0, 'failed'), span('C', 0), span('D', 2), span('E')]);
  const result = initialExpansion(nodes, { budget: 4 });
  // the path to the first failure (trace -> A) is always opened, even over budget
  assert.deepEqual([...result.visible].sort(), [0, 1, 2, 3, 5]);
  assert.equal(result.hiddenCounts.get(3), 1); // C hides D
  assert.equal(result.hiddenCounts.get(0), 1); // the trace card still hides D below C
  const roomy = initialExpansion(nodes, { budget: 500 });
  assert.equal(roomy.visible.size, nodes.length);
  assert.equal(roomy.hiddenCounts.size, 0);
});

test('initial expansion keeps a deep 1,000-failure cascade within the 500-card budget', () => {
  const spans = [span('f0', null, 'failed')];
  for (let i = 1; i < 1000; i++) spans.push(span(`f${i}`, Math.floor((i - 1) / 2), 'failed'));
  const nodes = tree(spans);
  const result = initialExpansion(nodes, { budget: 500 });
  assert.ok(result.visible.size <= 500);
  assert.ok(result.visible.has(failureOrigins(nodes)[0]));
  for (const index of result.visible) assert.ok(!nodes[index].children.length || result.expanded.has(index) || result.hiddenCounts.has(index));
  // every visible card is exactly what `expanded` implies
  assert.deepEqual([...result.visible].sort((a, b) => a - b), [...visibleNodes(nodes, result.expanded)].sort((a, b) => a - b));
});

test('a single wide level over budget opens only because it holds the first failure', () => {
  const nodes = tree(Array.from({ length: 1000 }, () => span('failure', null, 'failed')));
  const result = initialExpansion(nodes, { budget: 500 });
  assert.equal(result.visible.size, 1001); // documented exception; still under the 5,000 ceiling
  const calm = tree([span('first', null, 'ok'), ...Array.from({ length: 999 }, () => span('ok', null, 'ok'))]);
  assert.equal(initialExpansion(calm, { budget: 500 }).visible.size, 1); // nothing failed: wide level stays closed
});

test('expand refuses the 5,000 visible-card ceiling', () => {
  assert.deepEqual(expand({ visibleCount: 5000, addedCount: 1 }), { expanded: false, refused: true });
  assert.deepEqual(expand({ visibleCount: 4999, addedCount: 1 }), { expanded: true, refused: false });
});

test('nextFailure cycles origins, expands required ancestors and observes ceiling', () => {
  const nodes = tree([span('P', null, 'failed'), span('Q', 0, 'failed'), span('R', null, 'failed')]);
  const origins = failureOrigins(nodes);
  const result = nextFailure(nodes, origins, 2, new Set([0, 1]), 5000);
  assert.equal(result.index, 3);
  assert.ok(result.expanded.has(0));
  assert.equal(nextFailure(nodes, origins, 3, new Set([0, 1, 3]), 5000).index, 2);
  const refused = nextFailure(nodes, origins, 2, new Set([0, 1]), 2);
  assert.equal(refused.refused, true);
});

test('keyboard targets cover child, parent, column arrows, home, failure and actions', () => {
  const nodes = tree([span('A'), span('B', 0), span('C'), span('D', 2, 'failed')]);
  const positions = layout(nodes);
  const expanded = new Set(nodes.map((_, i) => i));
  assert.equal(keyboardTarget('ArrowRight', nodes, 0, expanded, positions).index, 1);
  assert.equal(keyboardTarget('ArrowLeft', nodes, 2, expanded, positions).index, 1);
  assert.equal(keyboardTarget('ArrowDown', nodes, 2, expanded, positions).index, 4);
  assert.equal(keyboardTarget('ArrowUp', nodes, 4, expanded, positions).index, 2);
  assert.equal(keyboardTarget('Home', nodes, 3, expanded, positions).index, 0);
  assert.equal(keyboardTarget('f', nodes, 1, expanded, positions).action, 'nextFailure');
  assert.equal(keyboardTarget('Enter', nodes, 1, expanded, positions).action, 'toggleDetails');
  assert.equal(keyboardTarget(' ', nodes, 1, expanded, positions).action, 'toggle');
  assert.equal(keyboardTarget('Escape', nodes, 1, expanded, positions).action, 'close');
  assert.equal(keyboardTarget('ArrowRight', nodes, 1, new Set([0]), positions).action, 'expand');
  assert.equal(keyboardTarget('ArrowLeft', nodes, 0, expanded, positions).index, null);
  assert.equal(keyboardTarget('ArrowUp', nodes, 2, expanded, positions).index, null);
});

test('zoom clamp, pointer anchoring and fit math', () => {
  assert.equal(clampZoom(8), 2);
  assert.equal(clampZoom(0), .25);
  assert.deepEqual(zoomAroundPoint({ scale: 1, x: 10, y: 20 }, { x: 100, y: 80 }, 2), { scale: 2, x: -80, y: -40 });
  assert.equal(fitZoom({ x: 0, y: 0, width: 1000, height: 500 }, { width: 500, height: 300 }), .46);
  assert.ok(fitZoom({ x: 0, y: 0, width: 100, height: 100 }, { width: 1000, height: 1000 }) <= 1);
});

test('duration share caps at 100 percent and omits zero-duration trace', () => {
  assert.equal(durationShare(25, 100), 25);
  assert.equal(durationShare(400, 100), 100);
  assert.equal(durationShare(25, 0), null);
});

test('layout over a visible subset closes up collapsed subtrees', () => {
  const nodes = tree([span('A'), span('B', 0), span('C', 0), span('D', 1), span('E')]);
  const all = layout(nodes);
  const shown = visibleNodes(nodes, new Set([0])); // A collapsed: trace, A, E
  const closed = layout(nodes, shown);
  assert.equal(closed[2], undefined);
  assert.equal(closed[5].y - closed[1].y, 72); // A and E on consecutive rows
  assert.ok(closed[5].y < all[5].y);
});

test('depthsOf gives every card its level, including children stored before parents and the Unattached subtree', () => {
  const stored = tree([span('child', 1), span('parent'), span('gc', 0)]); // child stored before its parent
  const levels = depthsOf(stored);
  assert.deepEqual([levels[0], levels[2], levels[1], levels[3]], [0, 1, 2, 3]); // trace, parent, child, gc
  const loose = tree([span('ok'), span('orphan', null, 'ok', true), span('orphanChild', 1), span('cycP', 4), span('cycQ', 3)]);
  const unattached = loose.findIndex(n => n.kind === 'unattached');
  const l = depthsOf(loose);
  assert.equal(l[unattached], 1);
  assert.equal(l[2], 2); // orphan
  assert.equal(l[3], 3); // its child
  assert.equal(l[4], 2); // head of the cycle
});


test('executedRows marks executed and executable idle rows, not else rows', () => {
  assert.deepEqual(executedRows({ hits: { '10': 2 }, path: [10] }, { text: 'if x:\n    yes\nelse:\n    no', exec: [0, 1, 3] }, 10), [
    { line: 10, text: 'if x:', hits: 2, state: 'ran' },
    { line: 11, text: '    yes', hits: 0, state: 'idle' },
    { line: 12, text: 'else:', hits: 0, state: 'none' },
    { line: 13, text: '    no', hits: 0, state: 'idle' },
  ]);
});

test('executedRows handles absent source and hostile malformed data within row cap', () => {
  assert.deepEqual(executedRows({ hits: { '22': 3, bad: 4, '10000001': 1, '23': -1 } }, null, 22), []);
  const rows = executedRows({ hits: { '1': 2, bad: 9, '10000001': 1, '2': -1 } }, { text: '<script>\n'.repeat(100000), exec: Array.from({ length: 2500 }, (_, i) => i) }, 1);
  assert.equal(rows.length, 2000);
  assert.equal(rows[0].text, '<script>');
  assert.equal(rows[0].state, 'ran');
});

test('executedRows uses each span first line for shared source', () => {
  const src = { text: 'one\ntwo', exec: [0, 1] };
  assert.equal(executedRows({ hits: { '40': 1 } }, src, 40)[0].line, 40);
  assert.equal(executedRows({ hits: { '80': 1 } }, src, 80)[0].line, 80);
});
