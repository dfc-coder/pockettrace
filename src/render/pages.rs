use anyhow::Result;
use serde_json::Value;

use crate::{
    domain::{Payload, StoredTrace},
    storage::TraceSummary,
};

use super::{html_escape, render_trace};

pub fn render_index_page(traces: &[TraceSummary]) -> String {
    let mut html = String::from("<!doctype html><title>PocketTrace</title><h1>Traces</h1><ul>");
    for trace in traces {
        html.push_str(&format!(
            "<li><a href=\"/traces/{}\">{}</a> {}ms {}</li>",
            html_escape(&trace.id),
            html_escape(&trace.name),
            trace.duration_ms,
            html_escape(&trace.status)
        ));
    }
    html.push_str("</ul>");
    html
}

pub fn render_trace_page(stored: &StoredTrace) -> Result<String> {
    let mut html = format!(
        "<!doctype html><title>{}</title><p><a href=\"/\">← traces</a></p>",
        html_escape(&stored.trace.id.0)
    );
    render_payload_sections(&mut html, &stored.trace.payload)?;
    html.push_str("<pre>");
    html.push_str(&html_escape(&render_trace(stored)?));
    html.push_str("</pre>");
    Ok(html)
}

fn render_payload_sections(html: &mut String, payload: &Payload) -> Result<()> {
    for (title, value) in [
        ("Input", &payload.input),
        ("Output", &payload.output),
        ("Attributes", &payload.attributes),
        ("Error", &payload.error),
    ] {
        if let Some(value) = value {
            render_json_section(html, title, value)?;
        }
    }
    Ok(())
}

fn render_json_section(html: &mut String, title: &str, value: &Value) -> Result<()> {
    let json = serde_json::to_string_pretty(value)?;
    html.push_str(&format!(
        "<h2>{}</h2><pre>{}</pre>",
        title,
        html_escape(&json)
    ));
    Ok(())
}
