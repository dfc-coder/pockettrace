import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

const themeScript = readFileSync(new URL('./theme.js', import.meta.url), 'utf8');

function loadTheme(initialTheme) {
  const documentListeners = new Map();
  const windowListeners = new Map();
  const stored = new Map();
  const buttonListeners = new Map();
  const root = { dataset: {} };
  const button = {
    hidden: true,
    attributes: {},
    setAttribute(name, value) { this.attributes[name] = value; },
    addEventListener(name, callback) { buttonListeners.set(name, callback); },
  };
  const window = {
    matchMedia: () => ({ matches: initialTheme === 'dark' }),
    localStorage: {
      getItem: key => stored.get(key) ?? null,
      setItem: (key, value) => stored.set(key, value),
    },
    addEventListener: (name, callback) => windowListeners.set(name, callback),
  };
  const document = {
    documentElement: root,
    querySelector: selector => selector === '.theme-toggle' ? button : null,
    addEventListener: (name, callback) => documentListeners.set(name, callback),
  };
  runInNewContext(themeScript, { document, window });
  documentListeners.get('DOMContentLoaded')();
  return { button, buttonListeners, root };
}

test('theme button names the available theme and updates after toggling', () => {
  const { button, buttonListeners, root } = loadTheme('dark');
  assert.equal(button.textContent, 'Light theme');
  assert.equal(button.attributes['aria-pressed'], 'true');

  buttonListeners.get('click')();
  assert.equal(root.dataset.theme, 'light');
  assert.equal(button.textContent, 'Dark theme');
  assert.equal(button.attributes['aria-pressed'], 'false');
});
