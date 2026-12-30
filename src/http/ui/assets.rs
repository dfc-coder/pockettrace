pub const APP_CSS: &str = r#"
:root {
  color-scheme: light;
  --paper: #f5f3e9;
  --sheet: #fcfbf5;
  --ink: #222523;
  --muted: #585e58;
  --rule: #d4d3c5;
  --accent: #e8f43b;
  --error: #a1262e;
  --error-paper: #faeae4;
  --focus: #245abe;
  --accent-ink: #222523;
  --control-border: #797c70;
  --hover: #efeee1;
  --button-hover: #404b42;
  --status-ok: #285c44;
  --status-running: #75520b;
  --status-ok-mark: #dce9df;
  --status-running-mark: #f0e2bd;
  --pre-paper: #252b28;
  --pre-ink: #f6f4e8;
  --edge: #797c70;
  --release: cubic-bezier(0.2, 0.72, 0.28, 1);
  --mono: ui-monospace, 'Cascadia Mono', Consolas, monospace;
  font: 16px/1.5 system-ui, sans-serif;
  color: var(--ink);
  background: var(--paper);
}
:root[data-theme='dark'] {
  color-scheme: dark;
  --paper: #171b19;
  --sheet: #222825;
  --ink: #f0f1e9;
  --muted: #b9c1b8;
  --rule: #59645c;
  --accent: #d7e84a;
  --error: #ff8f89;
  --error-paper: #382322;
  --focus: #82b4ff;
  --accent-ink: #222523;
  --control-border: #87938a;
  --hover: #303a33;
  --button-hover: #3c493f;
  --status-ok: #a3d8b8;
  --status-running: #f0ce7b;
  --status-ok-mark: #344b3c;
  --status-running-mark: #55472a;
  --pre-paper: #101311;
  --pre-ink: #f0f1e9;
  --edge: #aeb8af;
}

*, *::before, *::after { box-sizing: border-box; }
body { margin: 0; }
h1, h2, h3, p, ul { margin: 0; }
a { color: inherit; text-underline-offset: 0.2em; }
:focus-visible { outline: 2px solid var(--focus); outline-offset: 3px; }
code, pre, .duration, .trace-label strong, .trace-title, .span-line strong { font-family: var(--mono); }

.masthead {
  display: flex;
  align-items: center;
  gap: 1rem;
  justify-content: space-between;
  padding: 0.85rem max(1.25rem, calc((100% - 62rem) / 2));
  background: var(--sheet);
  border-bottom: 1px solid var(--rule);
}
.brand { display: inline-flex; align-items: center; gap: 0.65rem; font-weight: 800; text-decoration: none; }
.brand-mark {
  display: grid;
  place-items: center;
  width: 2rem;
  height: 2rem;
  background: var(--accent);
  color: var(--accent-ink);
  font: 800 0.84rem var(--mono);
  letter-spacing: -0.06em;
}
.masthead-note, .result-count, .quiet, .section-heading > span { color: var(--muted); font-size: 0.9rem; }
.theme-toggle { min-height: 2.5rem; padding: 0.4rem 0.7rem; border: 1px solid var(--control-border); border-radius: 3px; background: var(--sheet); color: var(--ink); font: inherit; font-size: 0.85rem; font-weight: 650; cursor: pointer; }
.theme-toggle:hover { background: var(--hover); }
.theme-toggle:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
.view-switch { display: inline-flex; margin: 1rem 0 0; border: 1px solid var(--control-border); border-radius: 3px; overflow: hidden; }
.view-switch a { min-height: 2.5rem; padding: 0.4rem 1.1rem; display: inline-flex; align-items: center; font-size: 0.9rem; font-weight: 650; text-decoration: none; background: var(--sheet); }
.view-switch a + a { border-left: 1px solid var(--control-border); }
.view-switch a[aria-current='page'] { background: var(--ink); color: var(--sheet); }
.graph-page > .view-switch { display: flex; margin: 0; border: 0; border-bottom: 1px solid var(--rule); border-radius: 0; background: var(--sheet); padding: 0.35rem 1.25rem; gap: 0; overflow: visible; }
.graph-page > .view-switch a { min-height: 2.25rem; }
.graph-page > .view-switch a { border: 1px solid var(--control-border);}
.graph-page > .view-switch a:first-child { border-radius: 3px 0 0 3px; }
.graph-page > .view-switch a:last-child { border-radius: 0 3px 3px 0; border-left: 0; }
.workspace { width: min(62rem, calc(100% - 2.5rem)); margin: 3rem auto 5rem; }
h1 { font-size: clamp(1.8rem, 3.5vw, 2.65rem); line-height: 1.12; letter-spacing: -0.045em; overflow-wrap: anywhere; }
h2 { font-size: 1.15rem; line-height: 1.3; }

.trace-filter { margin: 1.75rem 0 1.5rem; }
.trace-filter label { display: block; margin-bottom: 0.35rem; font-size: 0.875rem; font-weight: 650; }
.search-controls { display: flex; align-items: center; gap: 0.5rem; max-width: 42rem; }
.search-controls :is(input, button) {
  font: inherit;
  min-height: 2.75rem;
  padding: 0.5rem 0.75rem;
  border: 1px solid var(--control-border);
  border-radius: 3px;
}
.search-controls input { background: var(--sheet); color: var(--ink); min-width: 0; flex: 1; }
.search-controls button { background: var(--ink); color: var(--sheet); cursor: pointer; font-weight: 650; }
.search-controls button:hover { background: var(--button-hover); }
.search-controls button:active { background: var(--accent); color: var(--accent-ink); }
.search-controls a { padding: 0.6rem 0.35rem; }
.result-count { margin-bottom: 0.7rem; }
.trace-list, .span-list { list-style: none; padding: 0; }
.trace-columns, .trace-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 4.75rem minmax(7rem, auto);
  gap: 1rem;
  align-items: center;
  padding-inline: 1rem;
}
.trace-row-item { display: grid; grid-template-columns: minmax(0, 1fr) 6rem; align-items: stretch; border-bottom: 1px solid var(--rule); }
.trace-row-item.status-failed { box-shadow: inset 3px 0 var(--error); }
.graph-row-link { display: inline-flex; align-items: center; justify-content: center; min-width: 4.5rem; min-height: 2.5rem; margin: auto 0.65rem; padding: 0.35rem 0.65rem; border: 1px solid var(--control-border); border-radius: 3px; font-size: .85rem; font-weight: 650; text-decoration: none; }
.graph-row-link:hover, .graph-row-link:focus-visible { background: var(--ink); color: var(--sheet); }
.trace-columns { grid-template-columns: minmax(0, 1fr) 4.75rem minmax(7rem, auto) 6rem; padding-block: 0.5rem; color: var(--muted); font-size: 0.85rem; font-weight: 650; }
.trace-list { background: var(--sheet); border-top: 1px solid var(--rule); }
.trace-row {
  text-decoration: none;
  padding-block: 0.7rem;
  min-height: 3.75rem;
}
.trace-row:hover { background: var(--hover); }
.trace-row:is(:hover, :focus-visible) strong { text-decoration: underline; text-underline-offset: 0.2em; }
.trace-label { min-width: 0; }
.trace-label > * { display: block; overflow-wrap: anywhere; }
.trace-label strong { font-size: 0.97rem; }
.trace-label small { color: var(--muted); font-size: 0.82rem; }
.duration { font-size: 0.875rem; font-variant-numeric: tabular-nums; overflow-wrap: anywhere; }
.status { justify-self: start; font-size: 0.875rem; font-weight: 650; overflow-wrap: anywhere; }
.status-ok { color: var(--status-ok); }
.status-running { color: var(--status-running); }
.status-unknown { color: var(--muted); }
.status-failed { color: var(--error); }
.trace-row-item .trace-row { color: var(--ink); }
.empty { background: var(--sheet); border-block: 1px solid var(--rule); padding: 1.1rem; }
.empty p { margin-top: 0.45rem; color: var(--muted); overflow-wrap: anywhere; }
.pager { display: flex; flex-wrap: wrap; align-items: center; gap: 1rem; margin-top: 0.85rem; }
.pager a { padding: 0.4rem 0; }

.trace-header { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: start; gap: 0.3rem 1.5rem; width: min(62rem, calc(100% - 2.5rem)); margin: 2rem auto 0; }
.trace-header .back { grid-column: 1 / -1; }
.trace-header .view-switch { grid-column: 1 / -1; justify-self: start; margin-top: 0.4rem; }
.back { display: inline-block; padding-block: 0.35rem; font-size: 0.9rem; }
.trace-title { font-size: clamp(1.4rem, 3.2vw, 2.35rem); }
.trace-meta { display: flex; flex-wrap: wrap; align-items: center; gap: 0.35rem 0.9rem; color: var(--muted); margin-top: 0.8rem; }
.trace-meta span { overflow-wrap: anywhere; min-width: 0; }
.trace-meta .status { background: var(--sheet); padding: 0.13rem 0.45rem; border: 1px solid var(--control-border); }
.trace-meta .status-failed { background: var(--error-paper); border-color: var(--error); }
.execution { margin-top: 2rem; }
.section-heading { display: flex; align-items: baseline; gap: 0.5rem 1rem; flex-wrap: wrap; justify-content: space-between; padding-bottom: 0.65rem; border-bottom: 2px solid var(--ink); }
.execution .quiet { margin-top: 0.7rem; }
.span { background: var(--sheet); border-bottom: 1px solid var(--rule); color: var(--ink); }
.span.status-failed { background: var(--error-paper); box-shadow: inset 3px 0 var(--error); }
.span summary, .span-static { padding: 0.75rem 1rem 0.75rem 2rem; }
.span summary { position: relative; display: block; cursor: pointer; }
.span summary::-webkit-details-marker { display: none; }
.span summary::before { content: '›'; position: absolute; top: 0.68rem; left: 0.85rem; font-size: 1.1rem; font-weight: 700; }
.span details[open] > summary::before { transform: rotate(90deg); }
.span summary:is(:hover, :focus-visible) strong { text-decoration: underline; text-underline-offset: 0.2em; }
.span-line { display: grid; grid-template-columns: auto minmax(0, 1fr) 8ch minmax(7rem, auto); gap: 0.65rem; align-items: baseline; }
.span-line strong { font-size: 0.95rem; overflow-wrap: anywhere; }
.branch { white-space: pre; font: 0.75rem var(--mono); color: var(--muted); }
.span-error { display: block; margin-top: 0.3rem; color: var(--error); font: 0.88rem/1.5 var(--mono); overflow-wrap: anywhere; }
.span-payload { padding: 0 1rem 1rem 2rem; }
.span-payload h3 { font-size: 0.85rem; margin: 0.5rem 0 0.3rem; }
pre { margin: 0; padding: 0.75rem; background: var(--pre-paper); color: var(--pre-ink); white-space: pre-wrap; overflow-wrap: anywhere; tab-size: 2; font-size: 0.875rem; }
.trace-payload { margin-top: 2.1rem; }
.trace-payload h2 { margin-bottom: 0.6rem; }
.trace-payload details { border-top: 1px solid var(--rule); }
.trace-payload summary { cursor: pointer; padding: 0.55rem 0; font-weight: 650; }

@media (max-width: 36rem) {
  .masthead { padding-inline: 1rem; gap: 0.45rem; }
  .theme-toggle { flex: none; padding-inline: 0.5rem; font-size: 0.78rem; }
  .brand { gap: 0.4rem; }
  .masthead-note { font-size: 0.78rem; text-align: right; }
  .workspace { width: calc(100% - 2rem); margin-block: 1.65rem 3rem; }
  .trace-columns { display: none; }
  .trace-header { grid-template-columns: minmax(0, 1fr); width: calc(100% - 2rem); margin-top: 1rem; gap: 0.35rem; }
  .trace-header .trace-meta { grid-column: 1; margin-top: 0; }
  .trace-row { grid-template-columns: minmax(0, 1fr) auto; gap: 0.25rem 0.5rem; padding-inline: 0.7rem; }
  .trace-label { grid-column: 1 / -1; }
  .trace-row-item { grid-template-columns: minmax(0, 1fr) auto; }
  .graph-row-link { min-width: 3.5rem; margin-inline: 0.35rem; padding-inline: 0.4rem; }
  .trace-row .status, .span-line .status { justify-self: end; }
  .span-line { grid-template-columns: auto minmax(0, 1fr) auto; gap: 0.15rem 0.5rem; }
  .span-line strong { grid-column: 2 / -1; }
  .span-line .duration { grid-column: 2; }
  .branch { max-width: 3.75rem; overflow: hidden; text-overflow: ellipsis; }
  .span-static, .span summary, .span-payload { padding-right: 0.6rem; }
}

@media (prefers-reduced-motion: no-preference) {
  @view-transition { navigation: auto; }
  ::view-transition-group(root) { animation-duration: 165ms; animation-timing-function: var(--release); }

  .search-controls button, .graph-row-link, .view-switch a {
    transition: transform 115ms var(--release), background-color 115ms, color 115ms;
  }
  .search-controls button:active, .graph-row-link:active, .view-switch a:active { transform: translateY(1px); }
  .view-switch a:focus-visible, .graph-row-link:focus-visible { outline-offset: 2px; }
  .trace-row { transition: background-color 135ms; }
  .trace-row .trace-label { transition: transform 150ms var(--release); }
  .trace-row:focus-visible .trace-label { transform: translateX(3px); }
  .span summary::before { transition: transform 165ms var(--release); }
  .span details[open] .span-payload,
  .trace-payload details[open] > pre { animation: unfold-note 195ms var(--release) both; }

  .trace-row.is-arriving { position: relative; }
  .trace-row.is-arriving::after {
    content: '';
    position: absolute;
    inset: 0;
    background: var(--accent);
    pointer-events: none;
    transform-origin: left center;
    animation: ledger-imprint 650ms var(--release) both;
  }
}

@media (hover: hover) and (prefers-reduced-motion: no-preference) {
  .trace-row:hover .trace-label { transform: translateX(3px); }
}

@keyframes unfold-note {
  from { opacity: 0.78; transform: translateY(-4px); }
  to { opacity: 1; transform: translateY(0); }
}

/* Ink marks new rows once; the rest of the ledger stays in place. */
@keyframes ledger-imprint {
  0% { opacity: 0; transform: scaleX(0.08); }
  24% { opacity: 0.34; }
  55% { opacity: 0.2; transform: scaleX(1); }
  100% { opacity: 0; transform: scaleX(1); }
}
"#;

pub const APP_JS: &str = r#"(() => {
  const results = document.getElementById('trace-results');
  if (!results || !window.EventSource) return;

  const motion = window.matchMedia('(prefers-reduced-motion: no-preference)');
  const traceLinks = () => [...results.querySelectorAll('.trace-row')];
  const markArrival = (link) => {
    link.classList.add('is-arriving');
    const clear = () => {
      link.classList.remove('is-arriving');
      link.removeEventListener('animationend', clear);
      link.removeEventListener('animationcancel', clear);
    };
    link.addEventListener('animationend', clear);
    link.addEventListener('animationcancel', clear);
  };

  let sequence = 0;
  const refresh = async () => {
    const current = ++sequence;
    try {
      const response = await fetch('/partials/traces' + window.location.search);
      if (!response.ok) return;
      const html = await response.text();
      if (current !== sequence) return;
      const active = document.activeElement;
      const focused = results.contains(active) ? active.getAttribute('href') : null;
      const previous = motion.matches ? new Set(traceLinks().map(link => link.getAttribute('href'))) : null;
      results.innerHTML = html;
      if (previous) {
        for (const link of traceLinks()) {
          if (!previous.has(link.getAttribute('href'))) markArrival(link);
        }
      }
      if (focused) {
        const link = [...results.querySelectorAll('a')].find(a => a.getAttribute('href') === focused);
        (link || document.getElementById('trace-search')).focus({ preventScroll: Boolean(link) });
      }
    } catch {
      // Keep the last usable results; the next update or page load can refresh them.
    }
  };

  let events;
  const connect = () => {
    if (events || document.hidden) return;
    events = new EventSource('/api/events');
    // SSE does not replay changes missed while disconnected; resync from the trace store on every successful connection.
    events.addEventListener('open', refresh);
    events.addEventListener('traces', refresh);
  };
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) {
      events?.close();
      events = undefined;
    } else {
      refresh();
      connect();
    }
  });
  connect();
})();
"#;
