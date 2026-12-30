use super::single_line;
use crate::diff::{Diff, Entry, LineChange, LineRef, Summary};
use std::fmt::Write;

/// The text lists this many entries; a path split beyond them is marked as not shown.
const LISTED_ENTRIES: usize = 50;

pub(crate) fn render_diff_text(diff: &Diff) -> String {
    let mut out = String::new();
    let first = diff.first_divergence.and_then(|i| diff.entries.get(i));
    let found = diff.summary.changed + diff.summary.added + diff.summary.removed;
    if let Some(entry) = first {
        let _ = writeln!(out, "first observed difference: {}", safe(&entry.function));
    } else if found == 0 {
        out.push_str("no behavioral differences were found\n");
    }
    if let Some(index) = diff.first_path_split
        && let Some(entry) = diff.entries.get(index)
    {
        let _ = write!(out, "outermost path split: {}", safe(&entry.function));
        if index >= LISTED_ENTRIES {
            out.push_str(" (not shown)");
        }
        out.push('\n');
    }
    for entry in diff.entries.iter().take(LISTED_ENTRIES) {
        render_entry(&mut out, entry);
    }
    let remaining = diff.summary.changed + diff.summary.added + diff.summary.removed;
    if remaining > LISTED_ENTRIES {
        let _ = writeln!(
            out,
            "{} more entries not shown (--json lists up to 1000)",
            remaining - LISTED_ENTRIES
        );
    }
    for note in &diff.notes {
        let _ = writeln!(out, "note: {}", safe(note));
    }
    let _ = writeln!(
        out,
        "summary: aligned={} changed={} added={} removed={} not_comparable={} code_changed_same_behavior={} approximate={} entries_omitted={}{}",
        diff.summary.aligned,
        diff.summary.changed,
        diff.summary.added,
        diff.summary.removed,
        diff.summary.not_comparable,
        diff.summary.code_changed_same_behavior,
        diff.summary.approximate,
        diff.summary.entries_omitted,
        line_counters(&diff.summary)
    );
    out
}
/// Line counters appear only when line data produced something to report.
fn line_counters(summary: &Summary) -> String {
    if summary.lines_changed == 0 && summary.lines_not_comparable == 0 {
        return String::new();
    }
    format!(
        " lines_changed={} lines_not_comparable={}",
        summary.lines_changed, summary.lines_not_comparable
    )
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
    if let Some(change) = &entry.lines {
        render_lines(out, change);
    }
    out.push('\n');
}
fn render_lines(out: &mut String, change: &LineChange) {
    match change {
        LineChange::Counts => out.push_str("\n  lines: same path, different counts"),
        LineChange::Path {
            after,
            baseline,
            candidate,
            ..
        } => {
            out.push_str("\n  lines: split");
            if let Some(after) = after {
                let _ = write!(out, " after line {} ({:+})", after.line, after.offset);
            }
            let _ = write!(
                out,
                ": {}, {}",
                ran("baseline", baseline.as_ref()),
                ran("candidate", candidate.as_ref())
            );
            for (label, reference) in [
                ("after", after),
                ("baseline", baseline),
                ("candidate", candidate),
            ] {
                if let Some(text) = reference.as_ref().and_then(|line| line.text.as_deref()) {
                    let _ = write!(out, "\n    {label}: {}", safe(text));
                }
            }
        }
    }
}
fn ran(label: &str, reference: Option<&LineRef>) -> String {
    match reference {
        Some(line) => format!("{label} ran line {} ({:+})", line.line, line.offset),
        None => format!("{label} ended"),
    }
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
    use crate::diff::{Change, Diff, Entry, LineChange, LineRef, Summary, TraceRef};
    use serde_json::json;

    fn line_ref(line: i64, offset: i64, text: Option<&str>) -> LineRef {
        LineRef {
            line,
            offset,
            text: text.map(str::to_owned),
        }
    }
    fn split(
        step: usize,
        after: Option<LineRef>,
        baseline: Option<LineRef>,
        candidate: Option<LineRef>,
    ) -> LineChange {
        LineChange::Path {
            step,
            after,
            baseline,
            candidate,
        }
    }
    fn entry(function: &str, lines: Option<LineChange>) -> Entry {
        Entry {
            scope: "call".into(),
            kind: "changed".into(),
            function: function.into(),
            path: vec![function.into()],
            before_span_id: Some("a".into()),
            after_span_id: Some("b".into()),
            code_changed: None,
            changes: Vec::new(),
            more_changes: 0,
            lines,
            call_count: None,
        }
    }
    fn diff_of(
        entries: Vec<Entry>,
        first_divergence: Option<usize>,
        first_path_split: Option<usize>,
        summary: Summary,
    ) -> Diff {
        Diff {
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
            summary,
            notes: vec![],
            first_divergence,
            first_path_split,
            entries,
        }
    }
    fn counted(entries: usize) -> Summary {
        Summary {
            changed: entries,
            ..Summary::default()
        }
    }
    fn normalize_split() -> LineChange {
        split(
            1,
            Some(line_ref(12, 1, None)),
            Some(line_ref(14, 3, None)),
            Some(line_ref(13, 2, None)),
        )
    }

    #[test]
    fn renders_path_split_after_a_line_with_both_next_lines() {
        let diff = diff_of(
            vec![entry("normalize_credit", Some(normalize_split()))],
            None,
            Some(0),
            counted(1),
        );
        let text = render_diff_text(&diff);
        assert!(text.contains(
            "  lines: split after line 12 (+1): baseline ran line 14 (+3), candidate ran line 13 (+2)\n"
        ));
    }

    #[test]
    fn renders_step_zero_split_without_after() {
        let change = split(
            0,
            None,
            Some(line_ref(14, 3, None)),
            Some(line_ref(13, 2, None)),
        );
        let text = render_diff_text(&diff_of(
            vec![entry("f", Some(change))],
            None,
            Some(0),
            counted(1),
        ));
        assert!(
            text.contains(
                "  lines: split: baseline ran line 14 (+3), candidate ran line 13 (+2)\n"
            )
        );
    }

    #[test]
    fn renders_ended_path_as_ended() {
        let change = split(
            2,
            Some(line_ref(12, 1, None)),
            Some(line_ref(14, 3, None)),
            None,
        );
        let text = render_diff_text(&diff_of(
            vec![entry("f", Some(change))],
            None,
            Some(0),
            counted(1),
        ));
        assert!(text.contains(
            "  lines: split after line 12 (+1): baseline ran line 14 (+3), candidate ended\n"
        ));
    }

    #[test]
    fn renders_counts_split_without_step() {
        let text = render_diff_text(&diff_of(
            vec![entry("f", Some(LineChange::Counts))],
            None,
            Some(0),
            counted(1),
        ));
        assert!(text.contains("  lines: same path, different counts\n"));
    }

    #[test]
    fn renders_outermost_header_beside_first_observed_difference() {
        let mut value_entry = entry("checkout", None);
        value_entry.changes.push(Change {
            path: "output.amount".into(),
            before: json!(10),
            after: json!(15),
        });
        let text = render_diff_text(&diff_of(
            vec![
                value_entry,
                entry("normalize_credit", Some(normalize_split())),
            ],
            Some(0),
            Some(1),
            counted(2),
        ));
        assert!(text.starts_with(
            "first observed difference: checkout\noutermost path split: normalize_credit\n"
        ));
    }

    #[test]
    fn renders_outermost_header_alone_when_there_is_no_value_difference() {
        let text = render_diff_text(&diff_of(
            vec![entry("normalize_credit", Some(normalize_split()))],
            None,
            Some(0),
            counted(1),
        ));
        assert!(
            text.starts_with("outermost path split: normalize_credit\nchanged normalize_credit\n")
        );
        assert!(!text.contains("first observed difference"));
    }

    #[test]
    fn marks_outermost_header_not_shown_beyond_fifty_listed_entries() {
        let mut entries: Vec<Entry> = (0..50)
            .map(|i| {
                let mut plain = entry(&format!("value{i}"), None);
                plain.changes.push(Change {
                    path: "output".into(),
                    before: json!(0),
                    after: json!(1),
                });
                plain
            })
            .collect();
        entries.push(entry("normalize_credit", Some(normalize_split())));
        let text = render_diff_text(&diff_of(entries.clone(), None, Some(50), counted(51)));
        assert!(text.contains("outermost path split: normalize_credit (not shown)\n"));
        assert!(text.contains("1 more entries not shown"));
        let shown = render_diff_text(&diff_of(entries, None, Some(49), counted(51)));
        assert!(!shown.contains("(not shown)"));
    }

    #[test]
    fn summary_line_gains_line_counters_only_when_non_zero() {
        let plain = render_diff_text(&diff_of(vec![], None, None, Summary::default()));
        assert!(plain.ends_with("approximate=false entries_omitted=0\n"));
        assert!(!plain.contains("lines_changed"));
        let summary = Summary {
            changed: 1,
            lines_changed: 2,
            lines_not_comparable: 1,
            ..Summary::default()
        };
        let text = render_diff_text(&diff_of(
            vec![entry("f", Some(normalize_split()))],
            None,
            Some(0),
            summary,
        ));
        assert!(text.ends_with("entries_omitted=0 lines_changed=2 lines_not_comparable=1\n"));
    }

    #[test]
    fn source_rows_appear_only_where_text_exists() {
        let change = split(
            1,
            Some(line_ref(12, 1, Some("a"))),
            Some(line_ref(14, 3, Some("return limit"))),
            Some(line_ref(13, 2, None)),
        );
        let text = render_diff_text(&diff_of(
            vec![entry("f", Some(change))],
            None,
            Some(0),
            counted(1),
        ));
        assert!(text.contains(
            "  lines: split after line 12 (+1): baseline ran line 14 (+3), candidate ran line 13 (+2)\n    after: a\n    baseline: return limit\n"
        ));
        assert!(!text.contains("candidate:"));
    }

    #[test]
    fn source_text_is_escaped_on_one_line_and_cut() {
        let hostile = "\u{1b}[31m\nfake\u{202e}evil";
        let long = "x".repeat(200);
        let change = split(
            1,
            Some(line_ref(12, 1, Some(hostile))),
            Some(line_ref(14, 3, Some(&long))),
            Some(line_ref(13, 2, None)),
        );
        let text = render_diff_text(&diff_of(
            vec![entry("f", Some(change))],
            None,
            Some(0),
            counted(1),
        ));
        assert!(!text.contains('\u{1b}'));
        assert!(!text.contains('\u{202e}'));
        assert!(text.contains("    after: \\u{1b}[31m\\nfake\\u{202e}evil\n"));
        assert!(text.contains(&format!("    baseline: {}…\n", "x".repeat(80))));
        assert!(!text.contains(&"x".repeat(81)));
    }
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
            first_path_split: None,
            entries: vec![],
        };
        assert!(render_diff_text(&diff).contains("no behavioral differences were found"));
    }
}
