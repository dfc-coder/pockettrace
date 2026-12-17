use super::single_line;
use crate::diff::{Diff, Entry};
use std::fmt::Write;

pub(crate) fn render_diff_text(diff: &Diff) -> String {
    let mut out = String::new();
    let first = diff.first_divergence.and_then(|i| diff.entries.get(i));
    let found = diff.summary.changed + diff.summary.added + diff.summary.removed;
    if let Some(entry) = first {
        let _ = writeln!(out, "first observed difference: {}", safe(&entry.function));
    } else if found == 0 {
        out.push_str("no behavioral differences were found\n");
    }
    for entry in diff.entries.iter().take(50) {
        render_entry(&mut out, entry);
    }
    let remaining = diff.summary.changed + diff.summary.added + diff.summary.removed;
    if remaining > 50 {
        let _ = writeln!(
            out,
            "{} more entries not shown (--json lists up to 1000)",
            remaining - 50
        );
    }
    for note in &diff.notes {
        let _ = writeln!(out, "note: {}", safe(note));
    }
    let _ = writeln!(
        out,
        "summary: aligned={} changed={} added={} removed={} not_comparable={} code_changed_same_behavior={} approximate={} entries_omitted={}",
        diff.summary.aligned,
        diff.summary.changed,
        diff.summary.added,
        diff.summary.removed,
        diff.summary.not_comparable,
        diff.summary.code_changed_same_behavior,
        diff.summary.approximate,
        diff.summary.entries_omitted
    );
    out
}
fn render_entry(out: &mut String, entry: &Entry) {
    let _ = write!(out, "{} {}", entry.kind, safe(&entry.function));
    if let Some(count) = entry.call_count {
        let _ = write!(out, " ({count} calls)");
    }
    if let Some(changed) = entry.code_changed {
        let _ = write!(out, " code_changed={changed}");
    }
    for change in &entry.changes {
        let _ = write!(
            out,
            "\n  {}: {} -> {}",
            safe(&change.path),
            value(&change.before),
            value(&change.after)
        );
    }
    if entry.more_changes > 0 {
        let _ = write!(out, "\n  +{} more changes", entry.more_changes);
    }
    out.push('\n');
}
fn value(value: &serde_json::Value) -> String {
    let rendered = serde_json::to_string(value).unwrap_or_default();
    safe(&rendered)
}
fn safe(text: &str) -> String {
    let cut: String = text.chars().take(80).collect();
    let shortened = if text.chars().count() > 80 {
        format!("{cut}…")
    } else {
        cut
    };
    single_line(&shortened).into_owned()
}

#[cfg(test)]
mod tests {
    use super::render_diff_text;
    use crate::diff::{Diff, Summary, TraceRef};
    #[test]
    fn renders_no_difference_summary() {
        let diff = Diff {
            v: 1,
            baseline: TraceRef {
                id: "a".into(),
                name: "a".into(),
                status: "ok".into(),
            },
            candidate: TraceRef {
                id: "b".into(),
                name: "b".into(),
                status: "ok".into(),
            },
            summary: Summary::default(),
            notes: vec![],
            first_divergence: None,
            entries: vec![],
        };
        assert!(render_diff_text(&diff).contains("no behavioral differences were found"));
    }
}
