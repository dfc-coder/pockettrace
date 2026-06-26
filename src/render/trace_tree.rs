use std::{collections::HashMap, fmt::Write};

use anyhow::Result;

use crate::domain::{Span, StoredTrace};

pub fn render_trace(stored: &StoredTrace) -> Result<String> {
    let mut children: HashMap<Option<&str>, Vec<&Span>> = HashMap::new();
    for span in &stored.spans {
        children
            .entry(span.parent_span_id.as_ref().map(|id| id.0.as_str()))
            .or_default()
            .push(span);
    }
    for spans in children.values_mut() {
        spans.sort_by_key(|span| span.id.0.as_str());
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
        render_children(out, children, Some(span.id.0.as_str()), &child_prefix)?;
    }
    Ok(())
}
