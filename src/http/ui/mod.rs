mod assets;
mod escape;

#[cfg(test)]
mod tests;

use std::{collections::HashSet, fmt::Write};

use anyhow::Result;
use serde_json::Value;

use crate::{
    domain::{Payload, Span, StoredTrace},
    render::span_branches,
    storage::{TraceFilter, TraceSummary},
};

pub(crate) use assets::{APP_CSS, APP_JS};
pub(crate) const THEME_JS: &str = include_str!("assets/theme.js");
pub(crate) const GRAPH_JS: &str = include_str!("assets/graph.js");
pub(crate) const GRAPH_CSS: &str = include_str!("assets/graph.css");

use escape::{display_app, html_escape, status_class, url_encode, url_encode_path_segment};

const BRAND: &str = r#"<header class="masthead"><a class="brand" href="/"><span class="brand-mark" aria-hidden="true">PT</span>PocketTrace</a><span class="masthead-note">Local trace inspector</span><button class="theme-toggle" type="button" aria-label="Toggle dark theme" aria-pressed="false" hidden>Dark theme</button></header>"#;

fn page_start(title: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{}</title><script src=\"/assets/theme.js\"></script><link rel=\"stylesheet\" href=\"/assets/app.css\"></head><body>{BRAND}",
        html_escape(title)
    )
}

pub(crate) fn render_index_page(
    traces: &[TraceSummary],
    page: usize,
    has_next: bool,
    filter: &TraceFilter,
) -> String {
    format!(
        "{}<main class=\"workspace\"><h1>Captured traces</h1>{}<div id=\"trace-results\">{}</div></main><script src=\"/assets/app.js\" defer></script></body></html>",
        page_start("PocketTrace"),
        render_trace_filter(filter),
        render_trace_list(traces, page, has_next, filter)
    )
}

pub(crate) fn render_trace_list(
    traces: &[TraceSummary],
    page: usize,
    has_next: bool,
    filter: &TraceFilter,
) -> String {
    let count = traces.len();
    let noun = if count == 1 { "trace" } else { "traces" };
    let mut html = format!("<p class=\"result-count\">{count} {noun} on this page</p>");
    if count == 0 {
        let (title, help) =
            if filter.q.is_empty() && filter.app.is_empty() && filter.status.is_empty() {
                if page == 1 {
                    (
                        "No traces captured",
                        "Run <code>pockettrace ingest &lt;snapshot.json&gt;</code> to add a trace.",
                    )
                } else {
                    (
                        "No traces on this page",
                        "<a href=\"/\">Return to the first page</a>.",
                    )
                }
            } else {
                (
                    "No matching traces",
                    "Try a different search or clear the filters.",
                )
            };
        let _ = write!(
            html,
            "<section class=\"empty\"><h2>{title}</h2><p>{help}</p></section>"
        );
    } else {
        html.push_str("<div class=\"trace-columns\" aria-hidden=\"true\"><span>Trace</span><span>Duration</span><span>Status</span><span>Graph</span></div><ul class=\"trace-list\" role=\"list\" aria-label=\"Captured traces\">");
        for trace in traces {
            let encoded_id = url_encode_path_segment(&trace.id);
            let safe_name = html_escape(&trace.name);
            let _ = write!(
                html,
                "<li class=\"trace-row-item {}\"><a class=\"trace-row\" href=\"/traces/{encoded_id}\"><span class=\"trace-label\"><strong>{safe_name}</strong><small>{}</small></span><span class=\"duration\">{} ms</span>{}</a><a class=\"graph-row-link\" href=\"/traces/{encoded_id}/graph\" aria-label=\"Open graph for {safe_name}\">Graph</a></li>",
                status_class(&trace.status),
                html_escape(display_app(&trace.app)),
                trace.duration_ms,
                status(&trace.status)
            );
        }
        html.push_str("</ul>");
    }
    if page > 1 || has_next {
        html.push_str("<nav class=\"pager\" aria-label=\"Trace pages\">");
        if page > 1 {
            let _ = write!(
                html,
                "<a href=\"{}\">Previous</a>",
                page_url(page - 1, filter)
            );
        }
        let _ = write!(html, "<span>Page {page}</span>");
        if has_next {
            let _ = write!(html, "<a href=\"{}\">Next</a>", page_url(page + 1, filter));
        }
        html.push_str("</nav>");
    }
    html
}

fn render_trace_filter(filter: &TraceFilter) -> String {
    format!(
        "<form class=\"trace-filter\" method=\"get\" action=\"/\"><label for=\"trace-search\">Search traces</label><div class=\"search-controls\"><input id=\"trace-search\" name=\"q\" value=\"{}\" placeholder=\"Name, app, ID, or status\"><button type=\"submit\">Search</button><a href=\"/\">Clear</a></div></form>",
        html_escape(&filter.q)
    )
}

fn page_url(page: usize, filter: &TraceFilter) -> String {
    let mut parts = vec![format!("page={page}")];
    for (name, value) in [
        ("app", &filter.app),
        ("q", &filter.q),
        ("status", &filter.status),
    ] {
        if !value.is_empty() {
            parts.push(format!("{name}={}", url_encode(value)));
        }
    }
    html_escape(&format!("/?{}", parts.join("&")))
}

fn status(value: &str) -> String {
    format!(
        "<span class=\"status {}\">{}</span>",
        status_class(value),
        html_escape(value)
    )
}

fn render_trace_header(stored: &StoredTrace, graph: bool) -> String {
    let trace = &stored.trace;
    let trace_url = url_encode_path_segment(&trace.id);
    format!(
        "<header class=\"trace-header\"><a class=\"back\" href=\"/\">← All traces</a><h1 class=\"trace-title\">{}</h1><div class=\"trace-meta\">{}<span class=\"duration\">{} ms</span><span>{}</span></div><nav class=\"view-switch\" aria-label=\"Trace view\"><a {} href=\"/traces/{trace_url}\">List</a><a {} href=\"/traces/{trace_url}/graph\">Graph</a></nav></header>",
        html_escape(&trace.name),
        status(&trace.status),
        trace.duration_ms,
        html_escape(display_app(&trace.app)),
        if graph { "" } else { "aria-current=\"page\"" },
        if graph { "aria-current=\"page\"" } else { "" }
    )
}

pub(crate) fn render_graph_page(stored: &StoredTrace) -> Result<String> {
    let parents: std::collections::HashMap<&str, usize> = stored
        .spans
        .iter()
        .enumerate()
        .map(|(i, span)| (span.id.as_str(), i))
        .collect();
    let spans: Vec<serde_json::Value> = stored
        .spans
        .iter()
        .map(|span| {
            serde_json::json!({
                "id": crate::render::single_line(&span.id),
                "name": crate::render::single_line(&span.name),
                "status": crate::render::single_line(&span.status),
                "state": status_class(&span.status).trim_start_matches("status-"),
                "duration_ms": span.duration_ms,
                "parent": span.parent_span_id.as_deref().and_then(|id| parents.get(id).copied()),
                "orphan": span.parent_span_id.as_deref().is_some_and(|id| !parents.contains_key(id)),
                "error": span.payload.error,
                "input": span.payload.input,
                "output": span.payload.output,
                "attributes": span.payload.attributes,
            })
        })
        .collect();
    let data = serde_json::json!({
        "trace": {
            "id": crate::render::single_line(&stored.trace.id),
            "name": crate::render::single_line(&stored.trace.name),
            "app": crate::render::single_line(&stored.trace.app),
            "status": crate::render::single_line(&stored.trace.status),
            "state": status_class(&stored.trace.status).trim_start_matches("status-"),
            "duration_ms": stored.trace.duration_ms,
            "error": stored.trace.payload.error,
            "input": stored.trace.payload.input,
            "output": stored.trace.payload.output,
            "attributes": stored.trace.payload.attributes,
        },
        "spans": spans
    });
    // Escape markup delimiters and JavaScript line separators after JSON serialization.
    let json = serde_json::to_string(&data)?
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    let page = format!(
        "{}<link rel=\"stylesheet\" href=\"/assets/graph.css\">{}<main class=\"graph-page\"><noscript><p>The graph needs JavaScript. <a href=\"/traces/{}\">View the trace list</a>.</p></noscript><div id=\"graph-root\"></div><script id=\"graph-data\" type=\"application/json\">{json}</script><script type=\"module\" src=\"/assets/graph.js\"></script></main></body></html>",
        page_start(&format!("{} — Graph", stored.trace.name)),
        render_trace_header(stored, true),
        url_encode_path_segment(&stored.trace.id)
    );
    Ok(page)
}

pub(crate) fn render_trace_page(stored: &StoredTrace) -> Result<String> {
    let trace = &stored.trace;
    let count = stored.spans.len();
    let noun = if count == 1 { "span" } else { "spans" };
    let mut html = format!(
        "{}{}<main class=\"workspace report\"><section class=\"execution\" aria-labelledby=\"execution-path\"><header class=\"section-heading\"><h2 id=\"execution-path\">Execution path</h2><span>{count} {noun}</span></header>",
        page_start(&format!("{} — PocketTrace", trace.name)),
        render_trace_header(stored, false)
    );

    if count == 0 {
        html.push_str("<p class=\"quiet\">No spans captured for this trace.</p>");
    } else {
        html.push_str("<ul class=\"span-list\" role=\"list\" aria-label=\"Spans\">");
        let mut placed = HashSet::with_capacity(count);
        for (span, prefix, last) in span_branches(stored) {
            placed.insert(span.id.as_str());
            // Keep the nearest ancestor guides visible even at narrow widths.
            let start = prefix.char_indices().rev().nth(11).map_or(0, |(i, _)| i);
            render_span(
                &mut html,
                span,
                &prefix[start..],
                if last { "└─" } else { "├─" },
            )?;
        }
        // Older databases can contain spans disconnected from the root.
        for span in &stored.spans {
            if !placed.contains(span.id.as_str()) {
                render_span(&mut html, span, "", "? ")?;
            }
        }
        html.push_str("</ul>");
    }
    html.push_str("</section>");
    if payload_fields(&trace.payload)
        .iter()
        .any(|(_, value)| value.is_some())
    {
        html.push_str("<section class=\"trace-payload\" aria-labelledby=\"trace-payload\"><h2 id=\"trace-payload\">Trace payload</h2>");
        for (title, value) in payload_fields(&trace.payload) {
            if let Some(value) = value {
                let _ = write!(html, "<details><summary>{title}</summary>");
                render_json(&mut html, title, value)?;
                html.push_str("</details>");
            }
        }
        html.push_str("</section>");
    }
    html.push_str("</main></body></html>");
    Ok(html)
}

fn render_span(html: &mut String, span: &Span, guide: &str, branch: &str) -> Result<()> {
    let fields = payload_fields(&span.payload);
    let has_payload = fields.iter().any(|(_, value)| value.is_some());
    let _ = write!(html, "<li class=\"span {}\">", status_class(&span.status));
    html.push_str(if has_payload {
        "<details><summary>"
    } else {
        "<div class=\"span-static\">"
    });
    let _ = write!(
        html,
        "<span class=\"span-line\"><span class=\"branch\" aria-hidden=\"true\">{guide}{branch}</span><strong>{}</strong><span class=\"duration\">{} ms</span>{}</span>",
        html_escape(&span.name),
        span.duration_ms,
        status(&span.status)
    );
    if let Some(message) = span.payload.error.as_ref().and_then(|value| {
        value
            .as_str()
            .or_else(|| value.get("message").and_then(Value::as_str))
    }) {
        let preview: String = message.chars().take(160).collect();
        let suffix = if message.chars().nth(160).is_some() {
            "…"
        } else {
            ""
        };
        let _ = write!(
            html,
            "<span class=\"span-error\">{}{suffix}</span>",
            html_escape(&preview)
        );
    }
    if has_payload {
        html.push_str("</summary><div class=\"span-payload\">");
        for (title, value) in fields {
            if let Some(value) = value {
                let _ = write!(html, "<h3>{title}</h3>");
                render_json(html, title, value)?;
            }
        }
        html.push_str("</div></details>");
    } else {
        html.push_str("</div>");
    }
    html.push_str("</li>");
    Ok(())
}

fn payload_fields(payload: &Payload) -> [(&'static str, &Option<Value>); 4] {
    [
        ("Error", &payload.error),
        ("Input", &payload.input),
        ("Output", &payload.output),
        ("Attributes", &payload.attributes),
    ]
}

fn render_json(html: &mut String, title: &str, value: &Value) -> Result<()> {
    let json = serde_json::to_string_pretty(value)?;
    let _ = write!(
        html,
        "<pre tabindex=\"0\" aria-label=\"{title} JSON\">{}</pre>",
        html_escape(&json)
    );
    Ok(())
}
