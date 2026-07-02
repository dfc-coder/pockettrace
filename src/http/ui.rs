use std::{collections::HashMap, fmt::Write};

use anyhow::Result;
use serde_json::Value;

use crate::{
    domain::{Payload, Span, StoredTrace},
    storage::{TraceFilter, TraceSummary},
};

pub const APP_CSS: &str = r#":root {
  color-scheme: light;

  --acid: #edf70a;
  --paper: #f5f1e8;
  --paper-2: #fffaf0;
  --ink: #111111;
  --muted: #5a5a5a;
  --line: var(--ink);

  --cyan: #12dff3;
  --pink: #ff4bc8;
  --lime: #a8ff00;
  --red: #ff4d4d;
  --amber: #ffb322;
  --gray: #dfdfdf;

  --terminal: #0f0f0f;
  --terminal-fg: #f7f7ef;

  --grid-line: rgba(17, 17, 17, 0.08);

  --border-1: 2px solid var(--ink);
  --border-2: 3px solid var(--ink);

      --shadow: 7px 7px 0 var(--line);
  --shadow-1: 4px 4px 0 var(--ink);
  --shadow-2: 7px 7px 0 var(--ink);

  --s-1: 6px;
  --s-2: 8px;
  --s-3: 12px;
  --s-4: 16px;
  --s-5: 24px;

  --ui: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
  --display: Impact, Haettenschweiler, "Arial Black", system-ui, sans-serif;
  --mono: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}

* {
  box-sizing: border-box;
  min-width: 0;
}

html,
body {
  height: 100%;
}

body.screen {
  margin: 0;
  min-height: 100dvh;
  overflow: auto;
  padding: 12px;
  background:
    linear-gradient(90deg, var(--grid-line) 1px, transparent 1px),
    linear-gradient(var(--grid-line) 1px, transparent 1px),
    var(--acid);
  background-size: 28px 28px;
  color: var(--ink);
  font-family: var(--ui);
  line-height: 1.35;
}

a {
  color: inherit;
}

a:focus-visible,
button:focus-visible,
summary:focus-visible,
pre:focus-visible {
  outline: 3px solid var(--pink);
  outline-offset: 3px;
}

.app-shell {
  max-width: 1440px;
  margin: 0 auto;
  padding: clamp(12px, 1.25vw, 18px);
  border: var(--border-2);
  box-shadow: var(--shadow-2);
  background:
    radial-gradient(var(--grid-line) 0.8px, transparent 0.9px),
    var(--paper);
  background-size: 8px 8px, auto;
  display: grid;
  gap: var(--s-3);
  overflow: hidden;
}

body.screen-home {
  height: 100dvh;
  overflow: hidden;
}

.screen-home .app-shell {
  height: 100%;
}

.home-shell {
  grid-template-rows: auto auto minmax(0, 1fr);
}

body.screen-detail {
  height: 100dvh;
  overflow: hidden;
}

.screen-detail .app-shell {
  height: 100%;
}

.detail-shell {
  grid-template-rows: auto auto minmax(0, 1fr);
}

.topbar {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  gap: var(--s-3);
  align-items: center;
  font-family: var(--mono);
  font-size: 0.8rem;
  font-weight: 900;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.brand-mark {
  display: grid;
  place-items: center;
  width: 2.7rem;
  height: 2.1rem;
  text-decoration: none;
  background: var(--ink);
  color: var(--acid);
  border: var(--border-1);
  box-shadow: var(--shadow-1);
}

.topnav {
  display: flex;
  flex-wrap: wrap;
  gap: clamp(10px, 1.8vw, 26px);
  color: var(--muted);
}

.topnav a {
  text-decoration-thickness: 0.12em;
  text-underline-offset: 0.18em;
}

button {
  cursor: pointer;
  padding: 0.72rem 0.95rem;
  background: var(--paper-2);
  color: var(--ink);
  border: var(--border-1);
  box-shadow: var(--shadow-1);
  font: inherit;
  font-family: var(--mono);
  font-size: 0.9rem;
  font-weight: 900;
  text-transform: uppercase;
}

button:hover {
  background: #ffe8e8;
}

button:active {
  background: #ffdada;
}

.hero-compact,
.report-head {
  display: grid;
  gap: var(--s-2);
  align-content: start;
}

.eyebrow,
.badge,
.status-pill,
.section-kicker {
  display: inline-flex;
  align-items: center;
  width: fit-content;
  border: var(--border-1);
  font-family: var(--mono);
  font-weight: 900;
  text-transform: uppercase;
  line-height: 1;
}

.eyebrow {
  padding: 0.45rem 0.7rem;
  background: var(--cyan);
  box-shadow: var(--shadow-1);
  letter-spacing: 0.08em;
  font-size: 0.78rem;
}

.wordmark {
  margin: 0;
  font-family: var(--display);
  font-size: clamp(3.4rem, 8vw, 7rem);
  line-height: 0.76;
  letter-spacing: -0.07em;
  text-transform: uppercase;
  text-shadow: 0.055em 0.055em 0 var(--pink);
}

.trace-title {
  margin: 0;
  max-width: 14ch;
  font-family: var(--mono);
  font-size: clamp(2.2rem, 4.8vw, 4.35rem);
  line-height: 0.9;
  letter-spacing: -0.08em;
  overflow-wrap: anywhere;
  text-shadow: 0.045em 0.045em 0 var(--cyan);
}

.kicker {
  margin: 0;
  max-width: 60rem;
  color: var(--muted);
  font-family: var(--mono);
  font-size: clamp(0.94rem, 1.15vw, 1.12rem);
  font-weight: 900;
}

.trace-summary {
  display: flex;
  flex-wrap: wrap;
  gap: var(--s-2);
}

.badge,
.status-pill {
  padding: 0.38rem 0.58rem;
  background: #ffffff;
  font-size: 0.74rem;
}

.metric-badge {
  color: var(--muted);
}

.status-badge {
  background: var(--gray);
}

.status-badge.status-ok,
.status-pill.status-ok {
  background: var(--lime);
}

.status-badge.status-failed,
.status-pill.status-failed {
  background: var(--red);
}

.status-badge.status-running,
.status-pill.status-running {
  background: var(--amber);
}

.panel,
.run-console {
  background: var(--paper-2);
  border: var(--border-2);
  box-shadow: var(--shadow-2);
  padding: var(--s-3);
}

.run-console {
  display: grid;
  grid-template-rows: auto auto minmax(0, 1fr);
  min-height: 0;
  overflow: hidden;
}

.console-head {
  display: flex;
  align-items: end;
  justify-content: space-between;
  gap: var(--s-3);
  margin-bottom: var(--s-3);
}

.console-head.compact {
  margin-bottom: var(--s-2);
}

.console-head h2 {
  margin: 0.45rem 0 0;
  font-family: var(--mono);
  font-size: 0.98rem;
  text-transform: uppercase;
}

.console-help {
  margin: 0.42rem 0 0;
  color: var(--muted);
  font-family: var(--mono);
  font-size: 0.76rem;
  font-weight: 800;
}

.section-kicker {
  padding: 0.26rem 0.52rem;
  background: var(--ink);
  color: var(--acid);
  font-size: 0.68rem;
  letter-spacing: 0.08em;
}

.trace-filter {
  display: grid;
  grid-template-columns: minmax(12rem, 1fr) auto auto;
  gap: var(--s-2);
  align-items: end;
  margin-bottom: var(--s-3);
  font-family: var(--mono);
  font-size: 0.78rem;
  font-weight: 900;
  text-transform: uppercase;
}

.trace-filter label {
  display: grid;
  gap: 0.25rem;
}

.trace-filter input,
.trace-filter select {
  min-height: 2.35rem;
  padding: 0.45rem 0.55rem;
  border: var(--border-1);
  background: var(--paper);
  color: var(--ink);
  font: inherit;
}

.trace-filter input:focus,
.trace-filter select:focus {
  background: #ffffff;
  box-shadow: 0 0 0 3px var(--cyan);
}

.trace-filter button,
.trace-filter .reset-filter {
  min-height: 2.35rem;
  padding: 0.45rem 0.7rem;
}

.reset-filter {
  align-content: center;
  border: var(--border-1);
  background: var(--paper);
  box-shadow: var(--shadow-1);
  text-align: center;
  text-decoration: none;
}

.reset-filter:hover {
  background: #ffffff;
}

.trace-table {
  min-height: 0;
  overflow: auto;
  display: grid;
  gap: var(--s-2);
  padding-right: 2px;
  scrollbar-gutter: stable;
}

.run-console.is-refreshing .trace-table {
  opacity: 0.72;
}

.run-console.is-refreshing .section-kicker::after {
  content: " sync";
  color: var(--cyan);
}

.trace-row {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto auto;
  gap: var(--s-3);
  align-items: center;
  min-height: 3.6rem;
  padding: 0.78rem 0.95rem;
  border: var(--border-1);
  box-shadow: var(--shadow-1);
  background: var(--paper);
  text-decoration: none;
}

.trace-row-head {
  min-height: auto;
  padding: 0 0.95rem 0.35rem;
  background: transparent;
  border: 0;
  box-shadow: none;
  color: var(--muted);
  font-family: var(--mono);
  font-size: 0.72rem;
  font-weight: 900;
  text-transform: uppercase;
}

.trace-row:not(.trace-row-head):hover {
  background: #ffffff;
}

.trace-row:not(.trace-row-head):active {
  background: #ffe8e8;
}

.trace-row.status-ok {
  border-left: 0.55rem solid var(--lime);
}

.trace-row.status-failed {
  border-left: 0.55rem solid var(--red);
}

.trace-row.status-running {
  border-left: 0.55rem solid var(--amber);
}

.trace-row.status-unknown {
  border-left: 0.55rem solid var(--gray);
}

.trace-name {
  font-family: var(--mono);
  font-size: clamp(0.98rem, 1.18vw, 1.22rem);
  font-weight: 900;
  text-transform: uppercase;
  overflow-wrap: anywhere;
  text-decoration: underline;
  text-decoration-thickness: 0.08em;
  text-underline-offset: 0.18em;
}

.metric {
  justify-self: end;
  font-family: var(--mono);
  font-size: 0.98rem;
  font-weight: 900;
}

.status-pill {
  justify-self: end;
}

.empty-state {
  display: grid;
  gap: var(--s-2);
  padding: var(--s-3);
  border: var(--border-1);
  box-shadow: var(--shadow-1);
  background: var(--paper);
  font-family: var(--mono);
}

.empty-state strong {
  text-transform: uppercase;
}

.empty-state span {
  color: var(--muted);
}

.empty-state code {
  padding: 0.1rem 0.26rem;
  background: var(--terminal);
  color: var(--terminal-fg);
}

.workbench {
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(18rem, 0.9fr) minmax(18rem, 1.1fr);
  gap: var(--s-3);
  overflow: hidden;
}

.evidence-panel,
.timeline-panel {
  min-height: 0;
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  overflow: hidden;
}

.evidence-stack {
  min-height: 0;
  overflow: auto;
  display: grid;
  gap: var(--s-2);
  padding-right: 2px;
  scrollbar-gutter: stable;
}

.evidence-card {
  border: var(--border-1);
  box-shadow: var(--shadow-1);
  background: var(--paper);
  overflow: hidden;
}

.evidence-card summary {
  cursor: pointer;
  list-style: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--s-2);
  padding: 0.7rem 0.85rem;
  font-family: var(--mono);
  font-weight: 900;
  text-transform: uppercase;
  background: var(--paper);
}

.evidence-card summary h2 {
  margin: 0;
  padding: 0.34rem 0.5rem;
  border: var(--border-1);
  background: var(--cyan);
  font: inherit;
  font-size: 0.78rem;
  letter-spacing: 0.04em;
}

.evidence-card summary::-webkit-details-marker {
  display: none;
}

.evidence-card summary::after {
  content: "+";
  font-size: 1rem;
  line-height: 1;
}

.evidence-card[open] summary::after {
  content: "–";
}

.payload-output summary h2 {
  background: var(--lime);
}

.payload-attributes summary h2 {
  background: var(--amber);
}

.payload-error {
  background: #ffe8e8;
}

.payload-error summary h2 {
  background: var(--red);
}

.evidence-card pre,
.timeline-pre {
  margin: 0;
  min-height: 0;
  overflow: auto;
  scrollbar-gutter: stable;
  background: var(--terminal);
  color: var(--terminal-fg);
  font-family: var(--mono);
  font-size: 0.88rem;
  font-weight: 800;
  line-height: 1.52;
  tab-size: 2;
}

.evidence-card pre {
  max-height: 18rem;
  padding: 0.95rem 1rem;
  border-top: var(--border-1);
}

.timeline-pre {
  height: 100%;
  padding: 1rem;
  border: var(--border-1);
}

.empty-copy {
  margin: 0;
  color: var(--muted);
  font-family: var(--mono);
  font-size: 0.84rem;
  font-weight: 800;
}



@media (max-width: 1100px) {
  .workbench {
    grid-template-columns: 1fr;
  }

  .trace-row {
    grid-template-columns: minmax(0, 1fr);
    gap: var(--s-2);
  }

  .metric,
  .status-pill {
    justify-self: start;
  }

  .trace-row-head {
    display: none;
  }
}

@media (max-width: 720px) {
  .trace-filter {
    grid-template-columns: 1fr;
  }

  .topbar {
    grid-template-columns: 1fr;
  }

  .wordmark {
    font-size: clamp(3rem, 18vw, 5.8rem);
  }

  .trace-title {
    font-size: clamp(1.9rem, 10vw, 3rem);
  }
}
"#;

pub const APP_JS: &str = r#"(() => {
  const traces = document.getElementById('traces');
  if (!traces || !window.EventSource) return;

  const refresh = () => {
    traces.classList.add('is-refreshing');
    return fetch('/partials/traces' + window.location.search)
      .then((response) => response.ok ? response.text() : Promise.reject())
      .then((html) => { traces.innerHTML = html; })
      .catch(() => {})
      .finally(() => { traces.classList.remove('is-refreshing'); });
  };

      let events;

      const connect = () => {
        if (events || document.hidden) return;
        events = new EventSource('/api/events');
        events.addEventListener('traces', refresh);
      };

      const disconnect = () => {
        if (!events) return;
        events.close();
        events = undefined;
      };

      document.addEventListener('visibilitychange', () => {
        if (document.hidden) {
          disconnect();
        } else {
          refresh();
          connect();
        }
      });

      connect();

})();
"#;

pub fn render_index_page(
    traces: &[TraceSummary],
    page: usize,
    has_next: bool,
    filter: &TraceFilter,
) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>PocketTrace</title><link rel=\"stylesheet\" href=\"/assets/app.css\"></head><body class=\"screen screen-home\"><main class=\"app-shell home-shell\"><header class=\"topbar\"><a class=\"brand-mark\" href=\"/\" aria-label=\"PocketTrace home\">PT</a><nav class=\"topnav\" aria-label=\"Local collector status\"><span>LOCALHOST:4319</span><span>SQLITE/WAL</span><span>LIVE SSE</span><span>Snapshot contract</span></nav></header><section class=\"hero hero-compact\"><span class=\"eyebrow\">Local trace autopsy</span><h1 class=\"wordmark\">PocketTrace</h1><p class=\"kicker\">Local runs. Raw payloads. Failure evidence. Click a trace to open its autopsy.</p></section><section id=\"traces\" class=\"run-console\">{}</section></main><script src=\"/assets/app.js\" defer></script></body></html>",
        render_trace_list(traces, page, has_next, filter)
    )
}

pub fn render_trace_list(
    traces: &[TraceSummary],
    page: usize,
    has_next: bool,
    filter: &TraceFilter,
) -> String {
    let trace_count = traces.len();
    let trace_label = if trace_count == 1 {
        "1 trace".to_string()
    } else {
        format!("{trace_count} traces")
    };

    let mut html = format!(
        "<div class=\"console-head\"><div><span class=\"section-kicker\">/ Run buffer</span><h2 id=\"buffer-title\">Captured traces</h2><p class=\"console-help\">POST /api/snapshots → local buffer → trace autopsy.</p></div><span class=\"badge metric-badge\">{}</span></div>",
        html_escape(&trace_label)
    );

    html.push_str(&render_trace_filter(filter));

    let pager = if page <= 1 && !has_next {
        String::new()
    } else {
        let prev = if page > 1 {
            format!("<a href=\"{}\">Previous</a>", page_url(page - 1, filter))
        } else {
            "<span>Previous</span>".into()
        };
        let next = if has_next {
            format!("<a href=\"{}\">Next</a>", page_url(page + 1, filter))
        } else {
            "<span>Next</span>".into()
        };
        format!(
            "<nav class=\"pager\" aria-label=\"Trace pages\">{prev}<span>Page {page}</span>{next}</nav>"
        )
    };

    if traces.is_empty() {
        html.push_str(
            "<div class=\"empty-state\"><strong>No traces captured.</strong><span>POST a snapshot to <code>/api/snapshots</code> and this buffer will update locally.</span></div>",
        );
        html.push_str(&pager);
        return html;
    }

    html.push_str("<div class=\"trace-table\" role=\"list\" aria-label=\"Captured traces\"><div class=\"trace-row trace-row-head\" aria-hidden=\"true\"><span>App</span><span>Trace</span><span>Duration</span><span>Status</span></div>");

    for trace in traces {
        let status_class = status_class(&trace.status);

        html.push_str(&format!(
            "<a class=\"trace-row {status_class}\" role=\"listitem\" href=\"/traces/{}\"><span class=\"badge\">{}</span><span class=\"trace-name\">{}</span><span class=\"metric\">{}ms</span><span class=\"status-pill {status_class}\">{}</span></a>",
            html_escape(&trace.id),
            html_escape(display_app(&trace.app)),
            html_escape(&trace.name),
            trace.duration_ms,
            html_escape(&trace.status)
        ));
    }

    html.push_str("</div>");
    html.push_str(&pager);
    html
}

fn render_trace_filter(filter: &TraceFilter) -> String {
    format!(
        "<form class=\"trace-filter\" method=\"get\" action=\"/\"><label>Search<input name=\"q\" value=\"{}\" placeholder=\"trace id, app, name, or status\"></label><button type=\"submit\">Search</button><a class=\"reset-filter\" href=\"/\">Reset</a></form>",
        html_escape(&filter.q)
    )
}

fn page_url(page: usize, filter: &TraceFilter) -> String {
    let mut parts = vec![format!("page={page}")];
    if !filter.app.is_empty() {
        parts.push(format!("app={}", url_encode(&filter.app)));
    }
    if !filter.q.is_empty() {
        parts.push(format!("q={}", url_encode(&filter.q)));
    }
    if !filter.status.is_empty() {
        parts.push(format!("status={}", url_encode(&filter.status)));
    }
    html_escape(&format!("/?{}", parts.join("&")))
}

fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn display_app(app: &str) -> &str {
    if app.is_empty() { "local" } else { app }
}

pub fn render_trace_page(stored: &StoredTrace) -> Result<String> {
    let status_class = status_class(&stored.trace.status);
    let span_label = if stored.spans.len() == 1 {
        "1 span".to_string()
    } else {
        format!("{} spans", stored.spans.len())
    };

    let mut html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{}</title><link rel=\"stylesheet\" href=\"/assets/app.css\"></head><body class=\"screen screen-detail\"><main class=\"app-shell detail-shell\"><header class=\"topbar detail-topbar\"><a class=\"brand-mark\" href=\"/\" aria-label=\"PocketTrace home\">PT</a><nav class=\"topnav\" aria-label=\"Trace navigation\"><a href=\"/\">Run buffer</a><span>Trace autopsy</span></nav></header><section class=\"report-head\"><span class=\"eyebrow\">Autopsy report</span><h1 class=\"trace-title\">{}</h1><div class=\"trace-summary report-metrics\"><span class=\"badge metric-badge\">{}</span><span class=\"badge metric-badge\">{}ms</span><span class=\"badge metric-badge\">{}</span><span class=\"badge status-badge status-pill {status_class}\">{}</span></div></section><section class=\"workbench\">",
        html_escape(&stored.trace.id),
        html_escape(&stored.trace.name),
        html_escape(display_app(&stored.trace.app)),
        stored.trace.duration_ms,
        html_escape(&span_label),
        html_escape(&stored.trace.status)
    );

    render_payload_sections(&mut html, &stored.trace.payload)?;
    html.push_str("<section class=\"timeline-panel panel\" aria-labelledby=\"timeline-title\"><div class=\"console-head compact\"><div><span class=\"section-kicker\">/ Span timeline</span><h2 id=\"timeline-title\">Execution path</h2></div></div><pre class=\"timeline-pre\" tabindex=\"0\" aria-label=\"Span timeline\">");
    html.push_str(&html_escape(&render_trace_tree(stored)?));
    html.push_str("</pre></section></section></main></body></html>");

    Ok(html)
}

fn render_payload_sections(html: &mut String, payload: &Payload) -> Result<()> {
    html.push_str(
"<section class=\"evidence-panel panel\" aria-labelledby=\"evidence-title\"><div class=\"console-head compact\"><div><span class=\"section-kicker\">/ Evidence</span><h2 id=\"evidence-title\">Payload evidence</h2></div></div><div class=\"evidence-stack\">",
);

    let ordered_sections = [
        ("Error", &payload.error),
        ("Input", &payload.input),
        ("Output", &payload.output),
        ("Attributes", &payload.attributes),
    ];

    let mut rendered_any = false;

    for (title, value) in ordered_sections {
        if let Some(value) = value {
            render_json_section(html, title, value, !rendered_any)?;
            rendered_any = true;
        }
    }

    if !rendered_any {
        html.push_str("<p class=\"empty-copy\">No payload evidence captured.</p>");
    }

    html.push_str("</div></section>");
    Ok(())
}

fn render_json_section(html: &mut String, title: &str, value: &Value, open: bool) -> Result<()> {
    let json = serde_json::to_string_pretty(value)?;
    let payload_class = payload_class(title);
    let open_attr = if open { " open" } else { "" };

    html.push_str(&format!(
        "<details class=\"evidence-card {payload_class}\"{open_attr}><summary><h2>{}</h2></summary><pre tabindex=\"0\" aria-label=\"{} JSON\">{}</pre></details>",
        html_escape(title),
        html_escape(title),
        html_escape(&json)
    ));

    Ok(())
}

fn render_trace_tree(stored: &StoredTrace) -> Result<String> {
    let mut children: HashMap<Option<&str>, Vec<&Span>> = HashMap::new();
    for span in &stored.spans {
        children
            .entry(span.parent_span_id.as_deref())
            .or_default()
            .push(span);
    }
    for spans in children.values_mut() {
        spans.sort_by_key(|span| span.id.as_str());
    }

    let mut out = String::new();
    writeln!(
        out,
        "{} {}ms {}",
        stored.trace.name, stored.trace.duration_ms, stored.trace.status
    )?;
    render_children(&mut out, &children, None, "")?;
    Ok(out)
}

fn render_children(
    out: &mut String,
    children: &HashMap<Option<&str>, Vec<&Span>>,
    parent: Option<&str>,
    prefix: &str,
) -> Result<()> {
    let Some(spans) = children.get(&parent) else {
        return Ok(());
    };
    for (index, span) in spans.iter().enumerate() {
        let last = index + 1 == spans.len();
        let branch = if last { "└── " } else { "├── " };
        writeln!(
            out,
            "{prefix}{branch}{} {}ms {}",
            span.name, span.duration_ms, span.status
        )?;
        let child_prefix = format!("{prefix}{}", if last { "    " } else { "│   " });
        render_children(out, children, Some(span.id.as_str()), &child_prefix)?;
    }
    Ok(())
}

fn status_class(status: &str) -> &'static str {
    match status.trim().to_ascii_lowercase().as_str() {
        "ok" | "success" | "passed" => "status-ok",
        "failed" | "fail" | "error" => "status-failed",
        "running" | "pending" => "status-running",
        _ => "status-unknown",
    }
}

fn payload_class(title: &str) -> &'static str {
    match title {
        "Input" => "payload-input",
        "Output" => "payload-output",
        "Attributes" => "payload-attributes",
        "Error" => "payload-error",
        _ => "payload-generic",
    }
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
