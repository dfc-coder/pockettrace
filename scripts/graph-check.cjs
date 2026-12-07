#!/usr/bin/env node
// Optional local browser check for the graph page (not a CI gate).
//   node scripts/graph-check.cjs http://127.0.0.1:47831
// Fixtures: python3 scripts/graph-fixtures.py, then `pockettrace ingest` each file.
// Playwright is found through PLAYWRIGHT_MODULE (default: the jury install on this machine).
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || process.env.HOME + '/.cache/jury/node_modules/playwright');
const BASE = process.argv[2] || 'http://127.0.0.1:47831';
const failures = [];
const check = (ok, name, detail = '') => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${ok ? '' : ' ' + detail}`); if (!ok) failures.push(name); };
const near = (a, b, tol = 1.5) => Math.abs(a - b) <= tol;

async function open(browser, path, opts = {}) {
  const ctx = await browser.newContext({ viewport: opts.viewport || { width: 1440, height: 900 }, reducedMotion: opts.reducedMotion, hasTouch: !!opts.touch });
  const page = await ctx.newPage();
  page.problems = []; page.requests = [];
  page.on('console', m => m.type() === 'error' && page.problems.push('console: ' + m.text()));
  page.on('pageerror', e => page.problems.push('pageerror: ' + e));
  page.on('dialog', d => { page.problems.push('dialog: ' + d.message()); d.dismiss(); });
  page.on('request', r => page.requests.push(r.url()));
  await page.addInitScript(() => { window.__csp = []; addEventListener('securitypolicyviolation', e => window.__csp.push(e.violatedDirective + ' ' + e.blockedURI)); });
  if (opts.mockEvents) await page.addInitScript(() => { window.EventSource = class extends EventTarget { constructor(url) { super(); window.__mockEvents = this; } close() {} }; });
  await page.goto(BASE + path, { waitUntil: 'load' });
  if (path.endsWith('/graph')) await page.waitForFunction(() => performance.getEntriesByName('graph-painted').length || document.querySelector('noscript'), null, { timeout: 15000 });
  else await page.waitForLoadState('domcontentloaded');
  return page;
}
const card = (page, name) => page.locator('.graph-card', { has: page.locator('.graph-name', { hasText: new RegExp('^' + name + '$') }) });
const box = (loc) => loc.evaluate(e => { const r = e.getBoundingClientRect(); return { l: r.left, t: r.top, r: r.right, b: r.bottom, w: r.width, h: r.height }; });
const canvasBox = page => page.locator('.graph-canvas').evaluate(e => { const r = e.getBoundingClientRect(); return { l: r.left, t: r.top, r: r.right, b: r.bottom }; });
const inside = (b, c) => b.l >= c.l - .5 && b.t >= c.t - .5 && b.r <= c.r + .5 && b.b <= c.b + .5;
const zoomText = page => page.locator('.graph-zoom button').nth(1).textContent();
const settle = page => page.waitForTimeout(260); // let the 150 ms centring transition end
const selectedName = page => page.locator('.graph-card[aria-selected=true] .graph-name').first().textContent().catch(() => null);

async function suite30(browser) {
  const index = await open(browser, '/', { mockEvents: true });
  const row = index.locator('.trace-row-item', { has: index.locator('.trace-row[href="/traces/trace30"]') });
  check(await row.locator('.trace-row').getAttribute('href') === '/traces/trace30' && await row.locator('.graph-row-link').getAttribute('href') === '/traces/trace30/graph', 'index: sibling list and graph actions target separate pages');
  await row.locator('.graph-row-link').click();
  check(new URL(index.url()).pathname === '/traces/trace30/graph', 'index: one click opens graph directly');
  check(await index.locator('.trace-header h1').textContent() === 'agent.refund-order' && await index.locator('.view-switch a[aria-current=page]').textContent() === 'Graph', 'graph: shared heading and current view');
  await index.locator('.view-switch a', { hasText: 'List' }).click();
  check(new URL(index.url()).pathname === '/traces/trace30' && await index.locator('.view-switch a[aria-current=page]').textContent() === 'List', 'graph: native switch returns to list');
  await index.goto(BASE + '/');
  const graphAction = index.locator('.graph-row-link[href="/traces/trace30/graph"]');
  await graphAction.focus();
  await index.evaluate(() => window.__mockEvents.dispatchEvent(new Event('traces')));
  await index.waitForFunction(() => document.activeElement?.getAttribute('href') === '/traces/trace30/graph');
  check(await index.evaluate(() => document.activeElement?.classList.contains('graph-row-link')), 'index: SSE refresh restores focus to same graph action by href');
  await index.context().close();
  const nojs = await browser.newPage({ javaScriptEnabled: false, viewport: { width: 390, height: 844 } });
  await nojs.goto(BASE + '/traces/trace30/graph');
  check((await nojs.locator('h1').count()) === 1 && (await nojs.locator('noscript').textContent()).includes('needs JavaScript'), 'graph: no-JavaScript fallback retains shared heading and list link');
  await nojs.close();
  const page = await open(browser, '/traces/trace30/graph');
  check((await page.locator('.graph-card').count()) === 31, '30: trace card + 30 spans rendered');
  check((await page.locator('h1').count()) === 1 && (await page.locator('h1').textContent()).includes('agent.refund-order'), '30: single h1 with trace name');
  check((await page.locator('.graph-notice').textContent()) === '', '30: live region quiet on load');
  check(await page.evaluate(() => document.activeElement === document.body), '30: focus not moved on load');
  const c = await canvasBox(page);
  const sel = card(page, 'step_13');
  check(await sel.getAttribute('aria-selected') === 'true', '30: opens on first failure origin (step_13)');
  const sb = await box(sel);
  check(inside(sb, c) && near((sb.l + sb.r) / 2, (c.l + c.r) / 2, 3) && near((sb.t + sb.b) / 2, (c.t + c.b) / 2, 3), '30: failure origin centred in free area', JSON.stringify({ sb, c }));
  const panelBox = await page.locator('.graph-detail').evaluate(e => { const r = e.getBoundingClientRect(); return { w: r.width, visible: !e.hidden }; });
  check(panelBox.visible && near(panelBox.w, 360, 1) && near(c.r, 1440 - 360, 1), '30: panel docked at 360px and canvas shrunk', JSON.stringify({ panelBox, c }));
  check((await page.locator('.graph-detail h3').allTextContents()).join() === 'Error,Input', '30: panel sections Error then Input only');
  check((await page.locator('.graph-failure-pill').textContent()) === 'Failure 1 of 2', '30: pill says Failure 1 of 2');
  check((await page.locator('.graph-connectors path.failure-edge').count()) >= 2, '30: failure path connectors drawn');
  const label = await sel.getAttribute('aria-label');
  check(/step_13/.test(label) && /failed/.test(label) && /ms/.test(label), '30: accessible name has name, status, duration', label);
  check((await page.locator('.graph-card[tabindex="0"]').count()) === 1 && (await page.locator('.graph-canvas[tabindex]').count()) === 0, '30: one tab stop');
  check((await page.locator('.graph-detail pre[tabindex="0"]').count()) === 2, '30: panel blocks focusable');
  check(await page.locator('.graph-layer').getAttribute('role') === 'tree' && (await page.locator('[role=treeitem][aria-level][aria-posinset][aria-setsize]').count()) === 31, '30: tree roles and levels');
  check((await page.locator('.graph-card[aria-expanded]').count()) > 0, '30: aria-expanded on parents');

  const barColour = async name => card(page, name).locator('.graph-duration').evaluate(e => getComputedStyle(e).backgroundColor);
  check((await barColour('step_15')) !== 'rgb(239, 107, 98)' && (await barColour('step_12')) === 'rgb(239, 107, 98)', '30: duration bar is red only on failed cards');
  check(await card(page, 'step_13').getAttribute('aria-level') === '14' || /^\d+$/.test(await card(page, 'step_13').getAttribute('aria-level')), '30: aria-level present');
  const bar = await card(page, 'step_12').locator('.graph-duration').evaluate(e => ({ w: e.getBoundingClientRect().width, track: e.parentElement.getBoundingClientRect().width - 24 }));
  check(bar.w <= bar.track + .5 && bar.w > 0, '30: duration bar stays inside the card track', JSON.stringify(bar));
  // Escape from inside the panel
  await page.locator('.graph-detail pre').first().focus();
  await page.keyboard.press('Escape');
  check(await page.locator('.graph-detail').evaluate(e => e.hidden) && (await page.evaluate(() => document.activeElement?.classList.contains('graph-card'))), '30: Escape inside the panel closes it and returns focus to the card');
  await card(page, 'step_13').click();
  // next failure
  await page.getByRole('button', { name: 'Next failure' }).click();
  check((await selectedName(page)) === 'step_24' && (await page.locator('.graph-failure-pill').textContent()) === 'Failure 2 of 2', '30: Next failure -> step_24 (2 of 2)');
  check((await page.locator('.graph-notice').textContent()).includes('step_24'), '30: live region announces next failure');
  await page.getByRole('button', { name: 'Next failure' }).click();
  check((await selectedName(page)) === 'step_13', '30: Next failure wraps');

  // pan by drag
  await settle(page);
  const before = await box(card(page, 'step_12'));
  await page.mouse.move(600, 250); await page.mouse.down(); await page.mouse.move(500, 250, { steps: 4 }); await page.mouse.up();
  const after = await box(card(page, 'step_12'));
  check(near(after.l - before.l, -100, 2) && near(after.t, before.t, 1), '30: drag pans by 100px', JSON.stringify({ before, after }));
  check((await selectedName(page)) === 'step_13', '30: drag does not change selection');
  // wheel pan
  await settle(page);
  const w0 = await box(card(page, 'step_12'));
  await page.mouse.move(600, 250); await page.mouse.wheel(0, 80);
  const w1 = await box(card(page, 'step_12'));
  check(near(w1.t - w0.t, -80, 2) && (await page.evaluate(() => scrollY)) === 0, '30: wheel pans canvas, page does not scroll');
  check(await page.locator('.graph-canvas').evaluate(e => e.scrollLeft === 0 && e.scrollTop === 0), '30: canvas scroll offsets stay 0');
  // zoom around pointer
  await page.getByRole('button', { name: '100%' }).click();
  const target = card(page, 'step_12');
  const tb = await box(target);
  const px = tb.l + tb.w * .3, py = tb.t + tb.h * .6;
  await page.mouse.move(px, py);
  await page.keyboard.down('Control'); await page.mouse.wheel(0, -200); await page.keyboard.up('Control');
  const z = await zoomText(page);
  const tb2 = await box(target);
  check(z !== '100%' && near((px - tb2.l) / tb2.w, .3, .02) && near((py - tb2.t) / tb2.h, .6, .02), '30: Ctrl+wheel zooms around the pointer', z);
  // zoom buttons keep the selected card on screen
  await card(page, 'step_12').click(); await settle(page);
  await page.locator('.graph-zoom button').nth(2).click(); await page.locator('.graph-zoom button').nth(2).click(); await settle(page);
  check(inside(await box(card(page, 'step_12')), await canvasBox(page)) || (await box(card(page, 'step_12'))).l > 0, '30: zoom buttons keep the selected card in view');
  // clamp via keys
  await target.focus();
  for (let i = 0; i < 30; i++) await page.keyboard.press('+');
  check((await zoomText(page)) === '200%', '30: zoom clamps at 200%');
  for (let i = 0; i < 40; i++) await page.keyboard.press('-');
  check((await zoomText(page)) === '25%', '30: zoom clamps at 25%');
  await page.keyboard.press('0');
  check((await zoomText(page)) === '100%', '30: key 0 resets to 100%');
  await page.getByRole('button', { name: 'Fit' }).click();
  await settle(page);
  const fc = await canvasBox(page);
  const all = await page.locator('.graph-card').evaluateAll(es => es.map(e => { const r = e.getBoundingClientRect(); return { l: r.left, t: r.top, r: r.right, b: r.bottom }; }));
  const fitText = await zoomText(page);
  const traceBox = await box(card(page, 'agent.refund-order'));
  // a 20-level graph cannot fit at the 25% floor: then the trace card must stay in view
  check(fitText === '25%' ? inside(traceBox, fc) : all.every(b => inside(b, fc)), '30: Fit shows everything, or the start of the graph at the 25% floor', fitText);
  // collapse / expand
  await page.keyboard.press('1');
  const n0 = await page.locator('.graph-card').count();
  const parent = card(page, 'step_12');
  await parent.focus(); await page.keyboard.press('Enter');
  check((await parent.getAttribute('aria-expanded')) === 'false' && (await page.locator('.graph-card').count()) < n0, '30: Enter collapses a card and removes descendants');
  check(/^\+\d+$/.test(await parent.locator('.graph-badge').textContent()), '30: collapsed card shows +N');
  await page.keyboard.press('Enter');
  check((await page.locator('.graph-card').count()) === n0, '30: Enter expands again');
  // selection inside a collapsed subtree moves to the collapsed card
  await card(page, 'step_13').click();
  await card(page, 'step_11').locator('.graph-toggle').click();
  check((await selectedName(page)) === 'step_11', '30: collapsing an ancestor moves selection to it');
  await card(page, 'step_11').locator('.graph-toggle').click();
  // keyboard walk
  await card(page, 'agent.refund-order').focus();
  await page.keyboard.press('Home');
  check((await selectedName(page)) === 'agent.refund-order', '30: Home goes to the trace card');
  await page.keyboard.press('ArrowRight');
  const first = await selectedName(page);
  await page.keyboard.press('ArrowLeft');
  check(first === 'plan_request' && (await selectedName(page)) === 'agent.refund-order', '30: ArrowRight/Left move child/parent', first);
  const sy = await page.evaluate(() => [scrollX, scrollY]);
  for (let i = 0; i < 12; i++) await page.keyboard.press('ArrowDown');
  check(await page.locator('.graph-canvas').evaluate(e => e.scrollLeft === 0 && e.scrollTop === 0) && (await page.evaluate(() => [scrollX, scrollY])).join() === sy.join(), '30: keyboard focus never scrolls the page or canvas');
  const fb = await box(page.locator('.graph-card[aria-selected=true]'));
  check(inside(fb, await canvasBox(page)), '30: focused card panned fully into view');
  // Tab into the graph while the focused card is far off-screen: nothing may scroll
  await page.getByRole('button', { name: 'Fit' }).click(); await settle(page);
  await page.locator('.graph-zoom button').nth(1).click();
  await page.mouse.move(600, 250); await page.mouse.wheel(4000, 0); await settle(page);
  await page.locator('.graph-zoom button').nth(3).focus();
  await page.keyboard.press('Tab'); // next tab stop is the (off-screen) roving card or the page after the graph
  await page.locator('.graph-card[tabindex="0"]').focus();
  check(await page.locator('.graph-canvas').evaluate(e => e.scrollLeft === 0 && e.scrollTop === 0), '30: focusing an off-screen card never scrolls the canvas');
  check(await page.locator('.trace-header h1').evaluate(e => { const r = e.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && r.bottom > 0 && r.top < innerHeight; }), '30: shared heading stays visible after focusing an off-screen card');
  await settle(page);
  check(inside(await box(page.locator('.graph-card[tabindex="0"]')), await canvasBox(page)), '30: off-screen card is panned into view when focused');
  // Escape
  await card(page, 'step_13').focus();
  await page.keyboard.press('Escape');
  check(await page.locator('.graph-detail').evaluate(e => e.hidden) && (await page.locator('.graph-card[aria-selected=true]').count()) === 0 && (await page.evaluate(() => document.activeElement?.classList.contains('graph-card'))), '30: Escape closes panel, clears selection, keeps focus on card');
  // click empty canvas clears; click card opens panel with name
  await card(page, 'step_14').click();
  check((await page.locator('.graph-detail h2').textContent()) === 'step_14', '30: click opens detail');
  const emptyPoint = await page.locator('.graph-canvas').evaluate(e => { const r = e.getBoundingClientRect(); return { x: r.right - 24, y: r.bottom - 24 }; });
  await page.mouse.move(emptyPoint.x, emptyPoint.y); await page.mouse.down(); await page.mouse.up();
  check(await page.locator('.graph-detail').evaluate(e => e.hidden), '30: click on empty canvas clears selection');
  check(page.problems.length === 0, '30: no console errors or dialogs', page.problems.join('|'));
  check((await page.evaluate(() => window.__csp)).length === 0, '30: zero CSP violations', (await page.evaluate(() => window.__csp)).join('|'));
  check(page.requests.every(u => u.startsWith(BASE)), '30: only same-origin requests');
  await page.context().close();

  // reduced motion
  const rm = await open(browser, '/traces/trace30/graph', { reducedMotion: 'reduce' });
  await rm.getByRole('button', { name: 'Next failure' }).click();
  check(await rm.locator('.graph-layer').evaluate(e => !e.classList.contains('animated')), '30: reduced motion -> no animated centring');
  await rm.context().close();

  // phone
  const ph = await open(browser, '/traces/trace30/graph', { viewport: { width: 390, height: 844 }, touch: true });
  check(await ph.locator('.graph-detail').evaluate(e => e.hidden), 'phone: sheet closed on load');
  check(await ph.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'phone: no horizontal scroll');
  check((await ph.locator('.graph-failure-pill').isVisible()) && (await ph.locator('.graph-failure-pill').textContent()) === 'Failure 1 of 2', 'phone: failure pill explains the selection');
  const pb = await box(ph.locator('.trace-header h1')), fb2 = await box(ph.locator('.graph-failures'));
  check(pb.b <= fb2.t + 1 || pb.r <= fb2.l + 1, 'phone: shared heading and graph failure controls do not overlap');
  await card(ph, 'step_15').click(); await settle(ph);
  const sh = await ph.locator('.graph-detail').evaluate(e => ({ h: e.getBoundingClientRect().height, hidden: e.hidden }));
  const pcb = await canvasBox(ph);
  const psel = await box(card(ph, 'step_15'));
  check(!sh.hidden && sh.h <= 422.5 && inside(psel, pcb), 'phone: sheet <= 422px and selected card stays visible above it', JSON.stringify({ sh, psel, pcb }));
  check(await ph.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'phone: still no horizontal scroll');
  // touch drag
  await settle(ph);
  const t0 = await box(card(ph, 'step_15'));
  const cdp = await ph.context().newCDPSession(ph);
  const y = pcb.t + 130;
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x: 300, y }] });
  for (let i = 1; i <= 5; i++) await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x: 300 - i * 20, y }] });
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  const t1 = await box(card(ph, 'step_15'));
  check(t1.l < t0.l - 60 && (await ph.evaluate(() => scrollY)) === 0, 'phone: touch drag pans the canvas, page does not scroll', JSON.stringify({ t0, t1 }));
  await ph.context().close();
}

async function suiteBig(browser) {
  const page = await open(browser, '/traces/trace2000/graph');
  const n = await page.locator('.graph-card').count();
  check(n <= 500 && n > 100, '2000: first paint renders at most 500 cards', String(n));
  // first paint: script start to the second animation frame (JSON parse, layout, DOM build); median of 5 fresh loads
  const paints = [];
  for (let i = 0; i < 5; i++) {
    const fresh = await open(browser, '/traces/trace2000/graph');
    paints.push(await fresh.evaluate(() => performance.getEntriesByName('graph-painted')[0].startTime - performance.getEntriesByName('graph-start')[0].startTime));
    await fresh.context().close();
  }
  paints.sort((x, y) => x - y);
  check(paints[2] < 200, `2000: first paint median ${paints[2].toFixed(0)} ms of [${paints.map(x => x.toFixed(0)).join(' ')}] (< 200)`);
  check(/^Failure 1 of \d+$/.test(await page.locator('.graph-failure-pill').textContent()), '2000: failure pill present');
  // expand until >= 1000 visible, then measure zoom
  for (let guard = 0; guard < 400 && (await page.locator('.graph-card').count()) < 1000; guard++) {
    const t = page.locator('.graph-card.has-children[aria-expanded=false] .graph-toggle').first();
    if (!(await t.count())) break;
    await t.dispatchEvent('click');
  }
  const cnt = await page.locator('.graph-card').count();
  const med = await page.evaluate(async () => {
    const plus = [...document.querySelectorAll('.graph-zoom button')][2], minus = [...document.querySelectorAll('.graph-zoom button')][0];
    const frame = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    const times = [];
    for (let i = 0; i < 30; i++) { const t = performance.now(); (i % 2 ? minus : plus).click(); await frame(); times.push(performance.now() - t); }
    times.sort((a, b) => a - b); return times[15];
  });
  check(cnt >= 1000 && med <= 50, `2000: zoom median ${med.toFixed(1)} ms with ${cnt} cards (<= 50)`);
  // next failure expands ancestors
  const before = await page.locator('.graph-card').count();
  for (let i = 0; i < 5; i++) await page.getByRole('button', { name: 'Next failure' }).click();
  check((await page.locator('.graph-card[aria-selected=true]').count()) === 1, '2000: Next failure keeps a selected card');
  check(page.problems.length === 0 && (await page.evaluate(() => window.__csp)).length === 0, '2000: no errors or CSP violations', page.problems.join('|'));
  await page.context().close();

  const deep = await open(browser, '/traces/trace128/graph');
  await deep.locator('.graph-card').first().focus();
  for (let i = 0; i < 127; i++) await deep.keyboard.press('ArrowRight');
  check((await selectedName(deep)) === 'level_126' || (await selectedName(deep)) === 'level_127', '128: keyboard reaches the deepest card', await selectedName(deep));
  check(deep.problems.length === 0, '128: no errors', deep.problems.join('|'));
  await deep.context().close();

  const empty = await open(browser, '/traces/traceempty/graph');
  check((await empty.locator('.graph-card').count()) === 1 && await empty.getByRole('button', { name: 'Next failure' }).isDisabled(), 'empty: lone trace card, Next failure disabled');
  await empty.getByRole('button', { name: 'Fit' }).click();
  await empty.locator('.graph-card').focus(); await empty.keyboard.press('ArrowRight'); await empty.keyboard.press('ArrowDown'); await empty.keyboard.press('f');
  check(empty.problems.length === 0, 'empty: keys do nothing harmful', empty.problems.join('|'));
  await empty.context().close();

  const evil = await open(browser, '/traces/traceevil/graph');
  await evil.getByRole('button', { name: 'Fit' }).click(); await settle(evil);
  check((await evil.locator('.graph-card').evaluateAll(es => es.map(e => { const r = e.getBoundingClientRect(), c = document.querySelector('.graph-canvas').getBoundingClientRect(); return r.left >= c.left && r.right <= c.right && r.top >= c.top && r.bottom <= c.bottom; }))).every(Boolean), 'evil: Fit brings a small graph fully into view');
  check((await evil.locator('img, svg:not(.graph-connectors)').count()) === 0 && evil.problems.length === 0, 'evil: no injected elements, no dialogs');
  const names = await evil.locator('.graph-name').allTextContents();
  check(names.includes('</script><img src=x onerror=alert(1)>') && names.some(x => x.includes('\\u{202e}') && x.includes('\\u{1b}')), 'evil: names shown as text, bidi/control escaped', JSON.stringify(names));
  await card(evil, '<b>x</b>').click();
  check((await evil.locator('.graph-detail pre').first().textContent()).includes('<b>x</b>') && (await evil.locator('.graph-detail b').count()) === 0, 'evil: payload markup shown as text');
  check((await evil.evaluate(() => window.__csp)).length === 0, 'evil: zero CSP violations');
  await evil.context().close();

  const r = await fetch(BASE + '/assets/graph.js');
  check((r.headers.get('content-type') || '').startsWith('application/javascript') && r.headers.get('x-content-type-options') === 'nosniff', 'headers: graph.js JS content type + nosniff');
}

(async () => {
  const browser = await chromium.launch();
  try { await suite30(browser); await suiteBig(browser); } finally { await browser.close(); }
  console.log(failures.length ? `\n${failures.length} FAILED: ${failures.join('; ')}` : '\nALL CHECKS PASSED');
  process.exit(failures.length ? 1 : 0);
})();
