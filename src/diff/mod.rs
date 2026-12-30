mod align;
mod lines;
mod value;

use crate::domain::{Span, StoredTrace};
use align::{Key, Op, align};
pub use lines::{LineChange, LineRef};
use lines::{Outcome, Side};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
pub use value::{Change, ValueDiff, diff_value};

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub ignore_keys: Vec<String>,
    /// Adds source rows from each trace's `pt.src` to line splits.
    pub source: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct TraceRef {
    pub id: String,
    pub name: String,
    pub status: String,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub aligned: usize,
    pub changed: usize,
    pub added: usize,
    pub removed: usize,
    pub not_comparable: usize,
    pub code_changed_same_behavior: usize,
    pub approximate: bool,
    pub entries_omitted: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub lines_changed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub lines_not_comparable: usize,
}
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub scope: String,
    pub kind: String,
    pub function: String,
    pub path: Vec<String>,
    pub before_span_id: Option<String>,
    pub after_span_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_changed: Option<bool>,
    pub changes: Vec<Change>,
    #[serde(skip_serializing_if = "is_zero")]
    pub more_changes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<LineChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_count: Option<usize>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Diff {
    pub v: u32,
    pub baseline: TraceRef,
    pub candidate: TraceRef,
    pub summary: Summary,
    pub notes: Vec<String>,
    pub first_divergence: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_path_split: Option<usize>,
    pub entries: Vec<Entry>,
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

pub fn diff_traces(baseline: &StoredTrace, candidate: &StoredTrace, options: &Options) -> Diff {
    let left = Tree::new(&baseline.spans);
    let right = Tree::new(&candidate.spans);
    let mut state = State {
        options,
        baseline,
        candidate,
        summary: Summary::default(),
        notes: Vec::new(),
        entries: Vec::new(),
        funcs: HashMap::new(),
        // Trace input is observed before the first call-start event.
        stamp: 1,
        first_stamp: None,
    };
    if left.unreachable + right.unreachable > 0 {
        state.notes.push(format!(
            "{} spans unreachable from any root were skipped",
            left.unreachable + right.unreachable
        ));
    }
    let has_fn = |t: &StoredTrace| t.spans.iter().any(|s| fn_name(s).is_some());
    if !has_fn(baseline) && !has_fn(candidate) {
        state.notes.push("compared by span name; only status, error, input and output are compared; stored order is arrival order for OTLP".into());
    }
    state.walk_list(&left, &right, &left.roots, &right.roots, &mut Vec::new());
    state.compare_trace(baseline, candidate);
    add_trace_notes(&mut state.notes, baseline, candidate);
    if state.summary.lines_not_comparable > 0 {
        state.notes.push(format!(
            "line paths not compared for {} call(s): code changed or unusable line data",
            state.summary.lines_not_comparable
        ));
    }
    // Entries are listed in call-start order; the walk records them at return.
    state.entries.sort_by_key(|(seq, _)| *seq);
    let first_divergence = state
        .first_stamp
        .and_then(|(_, seq)| state.entries.iter().position(|(s, _)| *s == seq));
    let mut entries: Vec<Entry> = state.entries.into_iter().map(|(_, e)| e).collect();
    let total = entries.len();
    entries.truncate(1000);
    let first_path_split = entries.iter().position(|entry| entry.lines.is_some());
    state.entries = Vec::new();
    state.summary.entries_omitted = total.saturating_sub(entries.len());
    Diff {
        v: 1,
        baseline: TraceRef {
            id: baseline.trace.id.clone(),
            name: baseline.trace.name.clone(),
            status: baseline.trace.status.clone(),
        },
        candidate: TraceRef {
            id: candidate.trace.id.clone(),
            name: candidate.trace.name.clone(),
            status: candidate.trace.status.clone(),
        },
        summary: state.summary,
        notes: state.notes,
        first_divergence,
        first_path_split,
        entries,
    }
}

fn fn_name(span: &Span) -> Option<String> {
    span.payload
        .attributes
        .as_ref()?
        .get("pt")?
        .get("fn")?
        .as_str()
        .map(str::to_owned)
}
struct Tree<'a> {
    nodes: Vec<&'a Span>,
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
    unreachable: usize,
}
impl<'a> Tree<'a> {
    fn new(spans: &'a [Span]) -> Self {
        let ids: HashMap<_, _> = spans
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.as_str(), i))
            .collect();
        let mut children = vec![Vec::new(); spans.len()];
        let mut roots = Vec::new();
        for (i, s) in spans.iter().enumerate() {
            if let Some(parent) = s
                .parent_span_id
                .as_deref()
                .and_then(|p| ids.get(p))
                .copied()
            {
                children[parent].push(i)
            } else {
                roots.push(i)
            }
        }
        let mut seen = vec![false; spans.len()];
        let mut stack = roots.clone();
        while let Some(i) = stack.pop() {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            stack.extend(children[i].iter().copied());
        }
        let unreachable = seen.iter().filter(|seen| !**seen).count();
        Self {
            nodes: spans.iter().collect(),
            children,
            roots,
            unreachable,
        }
    }
}
struct State<'a> {
    options: &'a Options,
    baseline: &'a StoredTrace,
    candidate: &'a StoredTrace,
    summary: Summary,
    notes: Vec<String>,
    entries: Vec<(usize, Entry)>,
    funcs: HashMap<String, u32>,
    stamp: usize,
    first_stamp: Option<(usize, usize)>,
}
impl State<'_> {
    fn walk_list(
        &mut self,
        l: &Tree<'_>,
        r: &Tree<'_>,
        li: &[usize],
        ri: &[usize],
        path: &mut Vec<String>,
    ) {
        let lk: Vec<_> = li
            .iter()
            .map(|i| Key {
                func: self.intern_func(l.nodes[*i]),
                full: self.full_key(l.nodes[*i]),
            })
            .collect();
        let rk: Vec<_> = ri
            .iter()
            .map(|i| Key {
                func: self.intern_func(r.nodes[*i]),
                full: self.full_key(r.nodes[*i]),
            })
            .collect();
        let (ops, approx) = align(&lk, &rk);
        self.summary.approximate |= approx;
        for op in ops {
            match op {
                Op::Match(x, y) => {
                    let a = li[x];
                    let b = ri[y];
                    self.summary.aligned += 1;
                    let sa = l.nodes[a];
                    let sb = r.nodes[b];
                    let name = identity(sa);
                    if name != identity(sb) {
                        // Equal keys from different functions: never report them as one call.
                        self.summary.aligned -= 1;
                        self.record_removed(l, a, path);
                        self.record_added(r, b, path);
                        continue;
                    }
                    path.push(name.clone());
                    let mut changes = Vec::new();
                    let mut nc = 0;
                    let mut more = 0;
                    compare_field(
                        "status",
                        Some(&Value::String(sa.status.clone())),
                        Some(&Value::String(sb.status.clone())),
                        self.options,
                        &mut changes,
                        &mut nc,
                        &mut more,
                    );
                    compare_field(
                        "error",
                        sa.payload.error.as_ref(),
                        sb.payload.error.as_ref(),
                        self.options,
                        &mut changes,
                        &mut nc,
                        &mut more,
                    );
                    compare_field(
                        "input",
                        sa.payload.input.as_ref(),
                        sb.payload.input.as_ref(),
                        self.options,
                        &mut changes,
                        &mut nc,
                        &mut more,
                    );
                    let start_changed = changes
                        .iter()
                        .any(|c| c.path == "input" || c.path.starts_with("input."));
                    let stamp = self.stamp;
                    self.stamp += 1;
                    let before_fp = fp(sa);
                    let after_fp = fp(sb);
                    let code_changed = before_fp.zip(after_fp).map(|(a, b)| a != b);
                    self.walk_list(l, r, &l.children[a], &r.children[b], path);
                    compare_field(
                        "output",
                        sa.payload.output.as_ref(),
                        sb.payload.output.as_ref(),
                        self.options,
                        &mut changes,
                        &mut nc,
                        &mut more,
                    );
                    let status_error_changed = changes.iter().any(|c| !c.path.starts_with("input"));
                    self.summary.not_comparable += nc;
                    let line_change = self.line_change(sa, sb);
                    if !changes.is_empty() || line_change.is_some() {
                        self.summary.changed += 1;
                        let more_changes = cap_changes(&mut changes, more);
                        let entry = Entry {
                            scope: "call".into(),
                            kind: "changed".into(),
                            function: name,
                            path: bounded_path(path),
                            before_span_id: Some(sa.id.clone()),
                            after_span_id: Some(sb.id.clone()),
                            code_changed,
                            changes,
                            more_changes,
                            lines: line_change,
                            call_count: None,
                        };
                        self.entries.push((stamp, entry));
                        let observed = if start_changed { stamp } else { self.stamp };
                        if status_error_changed || start_changed {
                            self.mark_first(observed, stamp);
                        }
                    } else if code_changed == Some(true) {
                        self.summary.code_changed_same_behavior += 1;
                    }
                    path.pop();
                }
                Op::Remove(x) => self.record_removed(l, li[x], path),
                Op::Add(y) => self.record_added(r, ri[y], path),
            }
        }
    }
    fn record_removed(&mut self, tree: &Tree<'_>, i: usize, path: &[String]) {
        let name = identity(tree.nodes[i]);
        let seq = self.stamp;
        self.entries.push((
            seq,
            Entry {
                scope: "call".into(),
                kind: "removed".into(),
                function: name.clone(),
                path: with_path(path, &name),
                before_span_id: Some(tree.nodes[i].id.clone()),
                after_span_id: None,
                code_changed: None,
                changes: Vec::new(),
                more_changes: 0,
                lines: None,
                call_count: Some(subtree_count(tree, i)),
            },
        ));
        self.summary.removed += 1;
        self.mark_first(seq, seq);
        self.stamp += 1;
    }
    fn record_added(&mut self, tree: &Tree<'_>, i: usize, path: &[String]) {
        let name = identity(tree.nodes[i]);
        let seq = self.stamp;
        self.entries.push((
            seq,
            Entry {
                scope: "call".into(),
                kind: "added".into(),
                function: name.clone(),
                path: with_path(path, &name),
                before_span_id: None,
                after_span_id: Some(tree.nodes[i].id.clone()),
                code_changed: None,
                changes: Vec::new(),
                more_changes: 0,
                lines: None,
                call_count: Some(subtree_count(tree, i)),
            },
        ));
        self.summary.added += 1;
        self.mark_first(seq, seq);
        self.stamp += 1;
    }
    /// Compares executed paths of an aligned pair; line data never sets `first_divergence`.
    fn line_change(&mut self, sa: &Span, sb: &Span) -> Option<LineChange> {
        let null = Value::Null;
        let left = sa
            .payload
            .attributes
            .as_ref()
            .and_then(|value| value.get("pt"))
            .unwrap_or(&null);
        let right = sb
            .payload
            .attributes
            .as_ref()
            .and_then(|value| value.get("pt"))
            .unwrap_or(&null);
        if !lines::has_lines(left) && !lines::has_lines(right) {
            return None;
        }
        let outcome = lines::compare(
            Side {
                pt: left,
                complete: trace_complete(self.baseline),
            },
            Side {
                pt: right,
                complete: trace_complete(self.candidate),
            },
        );
        match outcome {
            Outcome::Same => None,
            Outcome::NotComparable => {
                self.summary.lines_not_comparable += 1;
                None
            }
            Outcome::Differs(mut change) => {
                self.summary.lines_changed += 1;
                if let (true, Some(fingerprint)) = (self.options.source, fp(sa)) {
                    change.attach_source(
                        source_text(self.baseline, &fingerprint),
                        source_text(self.candidate, &fingerprint),
                    );
                }
                Some(change)
            }
        }
    }
    fn mark_first(&mut self, stamp: usize, seq: usize) {
        if self.first_stamp.is_none_or(|(old, _)| stamp < old) {
            self.first_stamp = Some((stamp, seq));
        }
    }
    fn intern_func(&mut self, span: &Span) -> u32 {
        let next = self.funcs.len() as u32;
        *self.funcs.entry(identity(span)).or_insert(next)
    }
    fn full_key(&mut self, span: &Span) -> u32 {
        let func = self.intern_func(span);
        hash_input(span, &self.options.ignore_keys, func)
    }
    fn compare_trace(&mut self, a: &StoredTrace, b: &StoredTrace) {
        let mut changes = Vec::new();
        let mut nc = 0;
        let mut more = 0;
        compare_field(
            "input",
            a.trace.payload.input.as_ref(),
            b.trace.payload.input.as_ref(),
            self.options,
            &mut changes,
            &mut nc,
            &mut more,
        );
        let start = !changes.is_empty();
        compare_field(
            "status",
            Some(&Value::String(a.trace.status.clone())),
            Some(&Value::String(b.trace.status.clone())),
            self.options,
            &mut changes,
            &mut nc,
            &mut more,
        );
        compare_field(
            "error",
            a.trace.payload.error.as_ref(),
            b.trace.payload.error.as_ref(),
            self.options,
            &mut changes,
            &mut nc,
            &mut more,
        );
        compare_field(
            "output",
            a.trace.payload.output.as_ref(),
            b.trace.payload.output.as_ref(),
            self.options,
            &mut changes,
            &mut nc,
            &mut more,
        );
        self.summary.not_comparable += nc;
        if !changes.is_empty() {
            let more_changes = cap_changes(&mut changes, more);
            // Input is observed before the first call, the rest after the last.
            let seq = if start { 0 } else { usize::MAX };
            self.entries.push((
                seq,
                Entry {
                    scope: "trace".into(),
                    kind: "changed".into(),
                    function: a.trace.name.clone(),
                    path: Vec::new(),
                    before_span_id: None,
                    after_span_id: None,
                    code_changed: None,
                    changes,
                    more_changes,
                    lines: None,
                    call_count: None,
                },
            ));
            self.summary.changed += 1;
            self.mark_first(if start { 0 } else { usize::MAX - 1 }, seq);
        }
    }
}
fn compare_field(
    field: &str,
    a: Option<&Value>,
    b: Option<&Value>,
    options: &Options,
    changes: &mut Vec<Change>,
    nc: &mut usize,
    more: &mut usize,
) {
    let a = a.unwrap_or(&Value::Null);
    let b = b.unwrap_or(&Value::Null);
    let mut result = value::diff_value(a, b, &options.ignore_keys);
    for c in &mut result.changes {
        c.path = if c.path.is_empty() {
            field.into()
        } else {
            format!("{field}.{}", c.path)
        }
    }
    *nc += result.not_comparable;
    *more += result.more_changes;
    changes.extend(result.changes);
}
/// At most 20 changes per call; the rest are only counted.
fn cap_changes(changes: &mut Vec<Change>, more: usize) -> usize {
    let extra = changes.len().saturating_sub(20);
    changes.truncate(20);
    more + extra
}
fn identity(span: &Span) -> String {
    fn_name(span).unwrap_or_else(|| span.name.clone())
}
fn hash_input(span: &Span, ignored: &[String], func: u32) -> u32 {
    fn without_ignored(value: &Value, ignored: &[String]) -> Value {
        match value {
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .filter(|(key, _)| !ignored.iter().any(|ignored| ignored == *key))
                    .map(|(key, value)| (key.clone(), without_ignored(value, ignored)))
                    .collect(),
            ),
            Value::Array(values) => Value::Array(
                values
                    .iter()
                    .map(|value| without_ignored(value, ignored))
                    .collect(),
            ),
            _ => value.clone(),
        }
    }
    let value = without_ignored(span.payload.input.as_ref().unwrap_or(&Value::Null), ignored);
    let bytes = serde_json::to_vec(&value).unwrap_or_default();
    let mut hash = 2166136261u32;
    for byte in func.to_le_bytes().into_iter().chain(bytes) {
        hash = (hash ^ u32::from(byte)).wrapping_mul(16777619);
    }
    hash
}
fn add_trace_notes(notes: &mut Vec<String>, baseline: &StoredTrace, candidate: &StoredTrace) {
    if baseline.trace.name != candidate.trace.name {
        notes.push(format!(
            "different trace names: {} and {}",
            note_text(&baseline.trace.name),
            note_text(&candidate.trace.name)
        ));
    }
    let left_attrs = baseline.trace.payload.attributes.as_ref();
    let right_attrs = candidate.trace.payload.attributes.as_ref();
    let left_pt = left_attrs.and_then(|value| value.get("pt"));
    let right_pt = right_attrs.and_then(|value| value.get("pt"));
    let left_runtime = left_pt
        .and_then(|value| value.get("runtime"))
        .and_then(Value::as_str);
    let right_runtime = right_pt
        .and_then(|value| value.get("runtime"))
        .and_then(Value::as_str);
    if let Some((left, right)) = left_runtime
        .zip(right_runtime)
        .filter(|(left, right)| left != right)
    {
        notes.push(format!(
            "different runtimes: {} and {}",
            note_text(left),
            note_text(right)
        ));
    }
    let mut dropped = Vec::new();
    for (label, pt) in [("baseline", left_pt), ("candidate", right_pt)] {
        if let Some(counters) = pt
            .and_then(|value| value.get("dropped"))
            .and_then(Value::as_object)
        {
            for (name, count) in counters {
                if count.as_u64().is_some_and(|value| value > 0) {
                    dropped.push(format!("{label} {}={}", note_text(name), count));
                }
            }
        }
    }
    if !dropped.is_empty() {
        notes.push(format!(
            "capture dropped calls; added or removed calls may result from capture limits ({})",
            dropped.join(", ")
        ));
    }
}

fn note_text(value: &str) -> String {
    let line = crate::render::single_line(value);
    let mut shortened: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        shortened.push('…');
    }
    shortened
}

/// A trace whose capture failed may hold partial paths (`pt.error`).
fn trace_complete(trace: &StoredTrace) -> bool {
    trace
        .trace
        .payload
        .attributes
        .as_ref()
        .and_then(|value| value.get("pt"))
        .and_then(|pt| pt.get("error"))
        .is_none()
}

fn source_text<'a>(trace: &'a StoredTrace, fp: &str) -> Option<&'a str> {
    trace
        .trace
        .payload
        .attributes
        .as_ref()?
        .get("pt")?
        .get("src")?
        .get(fp)?
        .get("text")?
        .as_str()
}

fn fp(span: &Span) -> Option<String> {
    span.payload
        .attributes
        .as_ref()?
        .get("pt")?
        .get("fp")?
        .as_str()
        .map(str::to_owned)
}
fn with_path(path: &[String], name: &str) -> Vec<String> {
    let mut result = path.to_vec();
    result.push(name.into());
    bounded_path(&result)
}
fn bounded_path(path: &[String]) -> Vec<String> {
    if path.len() <= 16 {
        return path.to_vec();
    }
    let mut result = Vec::with_capacity(17);
    result.push("…".into());
    result.extend_from_slice(&path[path.len() - 16..]);
    result
}
fn subtree_count(tree: &Tree<'_>, root: usize) -> usize {
    let mut count = 0;
    let mut stack = vec![root];
    while let Some(i) = stack.pop() {
        count += 1;
        stack.extend(tree.children[i].iter().copied());
    }
    count
}

#[cfg(test)]
mod tests {
    use super::{LineChange, Options, diff_traces};
    use crate::domain::{Payload, Span, StoredTrace, Trace};
    use serde_json::{Value, json};

    fn span(id: &str, parent: Option<&str>, name: &str, output: i64) -> Span {
        Span {
            id: id.into(),
            trace_id: "trace".into(),
            parent_span_id: parent.map(str::to_owned),
            name: name.into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload {
                input: Some(json!({"args":{"amount":10}})),
                output: Some(json!(output)),
                attributes: Some(json!({"pt":{"fn":name,"fp":"same"}})),
                error: None,
            },
        }
    }
    fn stored(spans: Vec<Span>) -> StoredTrace {
        StoredTrace {
            trace: Trace {
                id: "trace".into(),
                app: "shop".into(),
                name: "checkout".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            spans,
        }
    }

    #[test]
    fn nested_return_difference_names_child_first() {
        let baseline = stored(vec![
            span("parent", None, "checkout", 10),
            span("child", Some("parent"), "calculate_discount", 10),
        ]);
        let candidate = stored(vec![
            span("parent", None, "checkout", 15),
            span("child", Some("parent"), "calculate_discount", 15),
        ]);
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        assert_eq!(
            diff.entries
                .iter()
                .map(|entry| entry.function.as_str())
                .collect::<Vec<_>>(),
            ["checkout", "calculate_discount"]
        );
        assert_eq!(
            diff.entries[diff.first_divergence.unwrap()].function,
            "calculate_discount"
        );
    }

    #[test]
    fn parent_argument_is_first_observed_difference() {
        let mut baseline = stored(vec![
            span("parent", None, "checkout", 10),
            span("child", Some("parent"), "calculate_discount", 10),
        ]);
        let mut candidate = stored(vec![
            span("parent", None, "checkout", 10),
            span("child", Some("parent"), "calculate_discount", 10),
        ]);
        baseline.spans[0].payload.input = Some(json!({"args":{"amount":10}}));
        candidate.spans[0].payload.input = Some(json!({"args":{"amount":20}}));
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        let first = diff.first_divergence.unwrap();
        assert_eq!(diff.entries[first].function, "checkout");
    }

    #[test]
    fn ignored_nested_key_does_not_break_alignment() {
        let mut baseline = stored(vec![span("a", None, "run", 1), span("b", None, "run", 2)]);
        let mut candidate = stored(vec![span("a2", None, "run", 1), span("b2", None, "run", 2)]);
        baseline.spans[0].payload.input = Some(json!({"args":{"request_id":"a"}}));
        baseline.spans[1].payload.input = Some(json!({"args":{"request_id":"b"}}));
        candidate.spans[0].payload.input = Some(json!({"args":{"request_id":"b"}}));
        candidate.spans[1].payload.input = Some(json!({"args":{"request_id":"a"}}));
        let diff = diff_traces(
            &baseline,
            &candidate,
            &Options {
                ignore_keys: vec!["request_id".into()],
                ..Options::default()
            },
        );
        assert_eq!(diff.summary.aligned, 2);
        assert_eq!(diff.summary.changed, 0);
    }

    #[test]
    fn trace_input_divergence_precedes_calls() {
        let mut baseline = stored(vec![span("root", None, "run", 1)]);
        let mut candidate = stored(vec![span("root2", None, "run", 2)]);
        baseline.trace.payload.input = Some(json!(1));
        candidate.trace.payload.input = Some(json!(2));
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        let first = diff.first_divergence.unwrap();
        assert_eq!(diff.entries[first].scope, "trace");
    }

    #[test]
    fn equal_traces_have_no_entries() {
        let trace = stored(vec![span("root", None, "run", 1)]);
        let diff = diff_traces(&trace, &trace, &Options::default());
        assert!(diff.entries.is_empty());
        assert_eq!(diff.summary.aligned, 1);
    }
    #[test]
    fn first_divergence_stays_inside_the_listed_entries() {
        let mut base = vec![span("root", None, "checkout", 0)];
        let mut cand = vec![span("root", None, "checkout", 1)];
        for i in 0..3000 {
            let id = format!("c{i}");
            base.push(span(&id, Some("root"), "step", 0));
            cand.push(span(&id, Some("root"), "step", 1));
        }
        let diff = diff_traces(&stored(base), &stored(cand), &Options::default());
        assert_eq!(diff.summary.changed, 3001);
        assert_eq!(diff.entries.len(), 1000);
        assert_eq!(diff.summary.entries_omitted, 2001);
        let first = diff.first_divergence.unwrap();
        assert!(first < diff.entries.len());
        assert_eq!(diff.entries[first].function, "step");
    }

    #[test]
    fn changes_per_call_are_capped_across_fields() {
        let mut base = span("a", None, "f", 0);
        let mut cand = span("a", None, "f", 0);
        let obj = |n: i64| {
            let map: serde_json::Map<String, serde_json::Value> =
                (0..25).map(|i| (format!("k{i}"), json!(n))).collect();
            serde_json::Value::Object(map)
        };
        base.payload.input = Some(obj(0));
        cand.payload.input = Some(obj(1));
        base.payload.output = Some(obj(0));
        cand.payload.output = Some(obj(1));
        let diff = diff_traces(
            &stored(vec![base]),
            &stored(vec![cand]),
            &Options::default(),
        );
        assert_eq!(diff.entries[0].changes.len(), 20);
        assert_eq!(diff.entries[0].more_changes, 30);
    }

    #[test]
    fn equal_redacted_values_deep_inside_are_not_comparable() {
        let mut base = span("a", None, "f", 0);
        let mut cand = span("a", None, "f", 0);
        let input =
            json!({"args":{"password":{"$pt":"redacted"},"x":[{"$pt":"str","head":"ab","len":9}]}});
        base.payload.input = Some(input.clone());
        cand.payload.input = Some(input);
        let diff = diff_traces(
            &stored(vec![base]),
            &stored(vec![cand]),
            &Options::default(),
        );
        assert!(diff.entries.is_empty());
        assert_eq!(diff.summary.not_comparable, 2);
    }

    fn with_lines(mut span: Span, fp: &str, offsets: &[i64]) -> Span {
        let path: Vec<i64> = offsets.iter().map(|offset| 10 + offset).collect();
        let hits: serde_json::Map<String, Value> = path
            .iter()
            .map(|line| (line.to_string(), json!(1)))
            .collect();
        span.payload.attributes = Some(json!({"pt": {
            "fn": span.name,
            "fp": fp,
            "line": 10,
            "lines": {"path": path, "hits": hits}
        }}));
        span
    }
    fn split_pair(baseline_path: &[i64], candidate_path: &[i64]) -> (StoredTrace, StoredTrace) {
        let root = |output: i64| span("root", None, "checkout", output);
        let child = |path: &[i64]| with_lines(span("child", Some("root"), "step", 1), "same", path);
        (
            stored(vec![root(1), child(baseline_path)]),
            stored(vec![root(1), child(candidate_path)]),
        )
    }
    fn checkout_trace(id: &str, amount: i64) -> StoredTrace {
        let root = Span {
            id: format!("{id}-root"),
            trace_id: id.into(),
            parent_span_id: None,
            name: "checkout".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload {
                output: Some(json!({"ok": true})),
                attributes: Some(json!({"pt": {"fn": "checkout", "fp": "aaaa"}})),
                ..Payload::default()
            },
        };
        let child = Span {
            id: format!("{id}-child"),
            trace_id: id.into(),
            parent_span_id: Some(format!("{id}-root")),
            name: "calculate_discount".into(),
            duration_ms: 1,
            status: "ok".into(),
            payload: Payload {
                input: Some(json!({"args": {"amount": 10}})),
                output: Some(json!({"amount": amount})),
                attributes: Some(json!({"pt": {"fn": "calculate_discount", "fp": "bbbb"}})),
                ..Payload::default()
            },
        };
        let leaf = Span {
            id: format!("{id}-leaf"),
            trace_id: id.into(),
            parent_span_id: Some(format!("{id}-child")),
            name: "tax".into(),
            duration_ms: 1,
            status: "failed".into(),
            payload: Payload {
                error: Some(json!({"type": "ValueError"})),
                attributes: Some(json!({"pt": {"fn": "tax"}})),
                ..Payload::default()
            },
        };
        StoredTrace {
            trace: Trace {
                id: id.into(),
                app: "shop".into(),
                name: "checkout".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            },
            spans: vec![root, child, leaf],
        }
    }

    #[test]
    fn path_only_split_is_a_changed_entry_with_lines() {
        let (baseline, candidate) = split_pair(&[1, 3], &[1, 2, 3]);
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        assert_eq!(diff.entries.len(), 1);
        let entry = &diff.entries[0];
        assert_eq!(entry.kind, "changed");
        assert_eq!(entry.function, "step");
        assert!(entry.changes.is_empty());
        assert!(matches!(
            entry.lines,
            Some(LineChange::Path { step: 1, .. })
        ));
        assert_eq!(diff.summary.changed, 1);
        assert_eq!(diff.summary.lines_changed, 1);
        assert_eq!(diff.first_divergence, None);
        assert_eq!(diff.first_path_split, Some(0));
    }

    #[test]
    fn parent_and_child_both_split_index_the_parent() {
        let root = |path: &[i64]| with_lines(span("root", None, "checkout", 1), "same", path);
        let child = |path: &[i64]| with_lines(span("child", Some("root"), "step", 1), "same", path);
        let baseline = stored(vec![root(&[1, 3]), child(&[1, 3])]);
        let candidate = stored(vec![root(&[1, 2, 3]), child(&[1, 2, 3])]);
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        assert_eq!(
            diff.entries
                .iter()
                .map(|entry| entry.function.as_str())
                .collect::<Vec<_>>(),
            ["checkout", "step"]
        );
        assert_eq!(diff.first_path_split, Some(0));
    }

    #[test]
    fn value_change_and_path_split_on_one_call_make_one_entry() {
        let mut baseline = split_pair(&[1, 3], &[1, 2, 3]).0;
        let mut candidate = split_pair(&[1, 3], &[1, 2, 3]).1;
        baseline.spans[1].payload.output = Some(json!(10));
        candidate.spans[1].payload.output = Some(json!(15));
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        assert_eq!(diff.entries.len(), 1);
        assert_eq!(diff.entries[0].changes.len(), 1);
        assert!(diff.entries[0].lines.is_some());
        assert_eq!(diff.first_divergence, Some(0));
        assert_eq!(diff.first_path_split, Some(0));
        assert_eq!(diff.summary.lines_changed, 1);
    }

    #[test]
    fn traces_without_line_data_serialize_exactly_as_before() {
        let diff = diff_traces(
            &checkout_trace("base", 10),
            &checkout_trace("cand", 15),
            &Options::default(),
        );
        assert_eq!(
            serde_json::to_string(&diff).unwrap(),
            r#"{"v":1,"baseline":{"id":"base","name":"checkout","status":"ok"},"candidate":{"id":"cand","name":"checkout","status":"ok"},"summary":{"aligned":3,"changed":1,"added":0,"removed":0,"not_comparable":0,"code_changed_same_behavior":0,"approximate":false,"entries_omitted":0},"notes":[],"first_divergence":0,"entries":[{"scope":"call","kind":"changed","function":"calculate_discount","path":["checkout","calculate_discount"],"before_span_id":"base-child","after_span_id":"cand-child","code_changed":false,"changes":[{"path":"output.amount","before":10,"after":15}]}]}"#
        );
        assert_eq!(
            crate::render::render_diff_text(&diff),
            "first observed difference: calculate_discount\nchanged calculate_discount code_changed=false\n  output.amount: 10 -> 15\nsummary: aligned=3 changed=1 added=0 removed=0 not_comparable=0 code_changed_same_behavior=0 approximate=false entries_omitted=0\n"
        );
    }

    #[test]
    fn different_fingerprints_are_not_comparable_and_noted_once() {
        let baseline = stored(vec![with_lines(
            span("child", None, "step", 1),
            "old",
            &[1, 3],
        )]);
        let candidate = stored(vec![with_lines(
            span("child", None, "step", 1),
            "new",
            &[1, 2, 3],
        )]);
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        assert!(diff.entries.is_empty());
        assert_eq!(diff.summary.lines_not_comparable, 1);
        assert_eq!(diff.summary.lines_changed, 0);
        assert_eq!(diff.first_path_split, None);
        assert_eq!(
            diff.notes,
            ["line paths not compared for 1 call(s): code changed or unusable line data"]
        );
    }

    #[test]
    fn one_side_without_line_data_is_not_comparable() {
        let baseline = stored(vec![with_lines(
            span("child", None, "step", 1),
            "same",
            &[1, 3],
        )]);
        let candidate = stored(vec![span("child", None, "step", 1)]);
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        assert!(diff.entries.is_empty());
        assert_eq!(diff.summary.lines_not_comparable, 1);
        assert_eq!(diff.notes.len(), 1);
    }

    #[test]
    fn neither_side_with_line_data_adds_nothing() {
        let (baseline, candidate) = (checkout_trace("base", 10), checkout_trace("cand", 10));
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        assert_eq!(diff.summary.lines_not_comparable, 0);
        assert_eq!(diff.summary.lines_changed, 0);
        assert!(diff.notes.is_empty());
    }

    #[test]
    fn first_path_split_indexes_a_listed_entry_after_the_cut() {
        let root = span("root", None, "checkout", 1);
        let mut base = vec![root.clone()];
        let mut cand = vec![root];
        for i in 0..1200 {
            let id = format!("c{i}");
            base.push(with_lines(
                span(&id, Some("root"), "step", 1),
                "same",
                &[1, 3],
            ));
            cand.push(with_lines(
                span(&id, Some("root"), "step", 1),
                "same",
                &[1, 2, 3],
            ));
        }
        let diff = diff_traces(&stored(base), &stored(cand), &Options::default());
        assert_eq!(diff.entries.len(), 1000);
        assert_eq!(diff.summary.entries_omitted, 200);
        assert_eq!(diff.first_path_split, Some(0));
        assert!(diff.entries[0].lines.is_some());
    }

    #[test]
    fn path_split_after_a_thousand_value_entries_is_not_listed() {
        let mut base = vec![span("root", None, "checkout", 0)];
        let mut cand = vec![span("root", None, "checkout", 0)];
        for i in 0..1000 {
            let id = format!("v{i}");
            base.push(span(&id, Some("root"), "value", 0));
            cand.push(span(&id, Some("root"), "value", 1));
        }
        for i in 0..200 {
            let id = format!("p{i}");
            base.push(with_lines(
                span(&id, Some("root"), "step", 1),
                "same",
                &[1, 3],
            ));
            cand.push(with_lines(
                span(&id, Some("root"), "step", 1),
                "same",
                &[1, 2, 3],
            ));
        }
        let diff = diff_traces(&stored(base), &stored(cand), &Options::default());
        assert_eq!(diff.entries.len(), 1000);
        assert_eq!(diff.summary.entries_omitted, 200);
        assert_eq!(diff.first_path_split, None);
    }

    #[test]
    fn language_field_does_not_change_line_comparison() {
        let mut baseline = stored(vec![with_lines(
            span("child", None, "step", 1),
            "same",
            &[1, 3],
        )]);
        let mut candidate = stored(vec![with_lines(
            span("child", None, "step", 1),
            "same",
            &[1, 2, 3],
        )]);
        baseline.trace.payload.attributes = Some(json!({"pt": {"lang": "lua"}}));
        candidate.trace.payload.attributes = Some(json!({"pt": {"lang": "lua"}}));
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        assert_eq!(diff.first_path_split, Some(0));
    }

    #[test]
    fn baseline_trace_with_capture_error_makes_its_shorter_path_not_comparable() {
        let mut baseline = stored(vec![with_lines(
            span("child", None, "step", 1),
            "same",
            &[1],
        )]);
        let candidate = stored(vec![with_lines(
            span("child", None, "step", 1),
            "same",
            &[1, 2, 3],
        )]);
        baseline.trace.payload.attributes =
            Some(json!({"pt": {"error": {"type": "RuntimeError"}}}));
        let diff = diff_traces(&baseline, &candidate, &Options::default());
        assert!(diff.entries.is_empty());
        assert_eq!(diff.summary.lines_not_comparable, 1);
    }

    #[test]
    fn source_text_comes_from_each_trace_only_with_the_option() {
        let (mut baseline, mut candidate) = split_pair(&[1, 3], &[1, 2, 3]);
        let src = |text: &str| json!({"pt": {"src": {"same": {"file": "x.py", "line": 10, "text": text, "exec": []}}}});
        baseline.trace.payload.attributes = Some(src("def step():\n    a\n    b\n    return\n"));
        candidate.trace.payload.attributes = Some(src("def step():\n    a\n    z\n    return\n"));
        let plain = diff_traces(&baseline, &candidate, &Options::default());
        let Some(LineChange::Path {
            candidate: plain_candidate,
            ..
        }) = &plain.entries[0].lines
        else {
            panic!("expected a path split");
        };
        assert!(plain_candidate.as_ref().unwrap().text.is_none());
        let with_source = diff_traces(
            &baseline,
            &candidate,
            &Options {
                source: true,
                ..Options::default()
            },
        );
        let Some(LineChange::Path {
            after,
            baseline: left,
            candidate: right,
            ..
        }) = &with_source.entries[0].lines
        else {
            panic!("expected a path split");
        };
        assert_eq!(after.as_ref().unwrap().text.as_deref(), Some("a"));
        assert_eq!(left.as_ref().unwrap().text.as_deref(), Some("return"));
        assert_eq!(right.as_ref().unwrap().text.as_deref(), Some("z"));
    }
}
