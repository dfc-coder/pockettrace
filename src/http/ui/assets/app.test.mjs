import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

const source = readFileSync(new URL('../assets.rs', import.meta.url), 'utf8');
const appScript = source.match(/pub const APP_JS: &str = r#"([\s\S]*?)"#;/)?.[1];
assert.ok(appScript, 'APP_JS must remain embedded in assets.rs');

test('refreshes the trace list when the SSE connection opens', async () => {
  const documentListeners = new Map();
  const eventListeners = new Map();
  let fetchCount = 0;
  const results = {
    innerHTML: '',
    contains: () => false,
    querySelectorAll: () => [],
  };
  const document = {
    hidden: false,
    activeElement: null,
    getElementById: id => id === 'trace-results' ? results : null,
    addEventListener: (name, callback) => documentListeners.set(name, callback),
  };
  class EventSourceMock {
    addEventListener(name, callback) { eventListeners.set(name, callback); }
    close() {}
  }
  const window = {
    EventSource: EventSourceMock,
    location: { search: '?q=permission' },
    matchMedia: () => ({ matches: false }),
  };
  const fetch = async url => {
    fetchCount++;
    assert.equal(url, '/partials/traces?q=permission');
    return { ok: true, text: async () => '<latest trace rows>' };
  };

  runInNewContext(appScript, { document, window, fetch, EventSource: EventSourceMock });
  assert.ok(eventListeners.has('open'), 'SSE open should trigger a resync');
  eventListeners.get('open')();
  await new Promise(resolve => setImmediate(resolve));

  assert.equal(fetchCount, 1);
  assert.equal(results.innerHTML, '<latest trace rows>');
  assert.ok(documentListeners.has('visibilitychange'));
});
