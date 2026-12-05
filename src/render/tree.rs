use std::{collections::HashMap, fmt::Write};

use crate::domain::{Span, StoredTrace};

use super::single_line;

pub(crate) fn render_trace_tree_text(stored: &StoredTrace) -> String {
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
    let _ = writeln!(
        out,
        "{} {}ms {}",
        single_line(&stored.trace.name),
        stored.trace.duration_ms,
        single_line(&stored.trace.status)
    );
    let mut pending = Vec::new();
    if let Some(roots) = children.get(&None) {
        for (index, span) in roots.iter().enumerate().rev() {
            pending.push((*span, String::new(), index + 1 == roots.len()));
        }
    }
    while let Some((span, prefix, last)) = pending.pop() {
        let branch = if last { "└── " } else { "├── " };
        let _ = writeln!(
            out,
            "{prefix}{branch}{} {}ms {}",
            single_line(&span.name),
            span.duration_ms,
            single_line(&span.status)
        );
        let child_prefix = format!("{prefix}{}", if last { "    " } else { "│   " });
        if let Some(descendants) = children.get(&Some(span.id.as_str())) {
            for (index, child) in descendants.iter().enumerate().rev() {
                pending.push((*child, child_prefix.clone(), index + 1 == descendants.len()));
            }
        }
    }
    out
}
