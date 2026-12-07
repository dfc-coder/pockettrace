import test from 'node:test';
import assert from 'node:assert/strict';
import { layout, failureOrigins, clampZoom } from './graph.js';

test('layout puts a span beside its trace and child beside parent', () => {
  const result = layout([{parent:null},{parent:0}]);
  assert.deepEqual(result.map(point => point.x), [0, 280, 560]);
  assert.equal(result[1].y, result[0].y);
});
test('failure origins include deepest failed spans in stored order', () => {
  assert.deepEqual(failureOrigins([{state:'failed', parent:null},{state:'failed', parent:0},{state:'failed', parent:null}]), [1,2]);
});
test('zoom clamps to 25 and 200 percent', () => {
  assert.equal(clampZoom(8), 2);
  assert.equal(clampZoom(0), .25);
});
