mod escape;

use anyhow::Result;
use serde_json::Value;

use crate::{
    domain::{Payload, StoredTrace},
    render::render_trace_tree_text,
    storage::{TraceFilter, TraceSummary},
};

pub(crate) use assets::{APP_CSS, APP_JS};

mod assets;

#[cfg(test)]
mod tests;

use escape::{
    display_app, html_escape, payload_class, status_class, url_encode, url_encode_path_segment,
};

pub(crate) fn render_index_page(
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

pub(crate) fn render_trace_list(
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
            url_encode_path_segment(&trace.id),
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

pub(crate) fn render_trace_page(stored: &StoredTrace) -> Result<String> {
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
    html.push_str(&html_escape(&render_trace_tree_text(stored)));
    html.push_str("</pre></section>");
    render_span_payloads(&mut html, &stored.spans)?;
    html.push_str("</section></main></body></html>");

    Ok(html)
}

fn render_span_payloads(html: &mut String, spans: &[crate::domain::Span]) -> Result<()> {
    let spans_with_payload = spans.iter().filter(|span| {
        span.payload.input.is_some()
            || span.payload.output.is_some()
            || span.payload.attributes.is_some()
            || span.payload.error.is_some()
    });
    let mut rendered = false;

    for span in spans_with_payload {
        if !rendered {
            html.push_str(
                "<section class=\"evidence-panel panel\" aria-labelledby=\"span-evidence-title\"><div class=\"console-head compact\"><div><span class=\"section-kicker\">/ Span evidence</span><h2 id=\"span-evidence-title\">Span payloads</h2></div></div><div class=\"evidence-stack\">",
            );
            rendered = true;
        }
        html.push_str(&format!("<h3>{}</h3>", html_escape(&span.name)));
        for (title, value) in [
            ("Error", &span.payload.error),
            ("Input", &span.payload.input),
            ("Output", &span.payload.output),
            ("Attributes", &span.payload.attributes),
        ] {
            if let Some(value) = value {
                render_json_section(html, title, value, false)?;
            }
        }
    }

    if rendered {
        html.push_str("</div></section>");
    }
    Ok(())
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
