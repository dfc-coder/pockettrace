use std::{collections::HashMap, fmt::Write};

use crate::domain::{Span, StoredTrace};

use super::single_line;

/// Depth-first span order, with the ancestry guide and last-sibling marker.
pub(crate) fn span_branches(stored: &StoredTrace) -> impl Iterator<Item = (&Span, String, bool)> {
    let known: std::collections::HashSet<&str> =
        stored.spans.iter().map(|span| span.id.as_str()).collect();
    let mut children: HashMap<Option<&str>, Vec<&Span>> = HashMap::new();
    for span in &stored.spans {
        let parent = span
            .parent_span_id
            .as_deref()
            .filter(|id| known.contains(id));
        children.entry(parent).or_default().push(span);
    }

    let mut pending = Vec::new();
    if let Some(roots) = children.get(&None) {
        for (index, span) in roots.iter().enumerate().rev() {
            pending.push((*span, String::new(), index + 1 == roots.len()));
        }
    }
    std::iter::from_fn(move || {
        let (span, prefix, last) = pending.pop()?;
        if let Some(descendants) = children.get(&Some(span.id.as_str())) {
            let child_prefix = format!("{prefix}{}", if last { "    " } else { "│   " });
            for (index, child) in descendants.iter().enumerate().rev() {
                pending.push((*child, child_prefix.clone(), index + 1 == descendants.len()));
            }
        }
        Some((span, prefix, last))
    })
}

pub(crate) fn render_trace_tree_text(stored: &StoredTrace) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} {}ms {}",
        single_line(&stored.trace.name),
        stored.trace.duration_ms,
        single_line(&stored.trace.status)
    );
    for (span, prefix, last) in span_branches(stored) {
        let branch = if last { "└── " } else { "├── " };
        let _ = writeln!(
            out,
            "{prefix}{branch}{} {}ms {}",
            single_line(&span.name),
            span.duration_ms,
            single_line(&span.status)
        );
    }
    out
}
