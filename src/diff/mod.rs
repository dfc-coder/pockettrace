mod align;
mod value;

use crate::domain::{Span, StoredTrace};
use align::{Key, Op, align};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
pub use value::{Change, ValueDiff, diff_value};

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub ignore_keys: Vec<String>,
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
    // Entries are listed in call-start order; the walk records them at return.
    state.entries.sort_by_key(|(seq, _)| *seq);
    let first_divergence = state
        .first_stamp
        .and_then(|(_, seq)| state.entries.iter().position(|(s, _)| *s == seq));
    let mut entries: Vec<Entry> = state.entries.into_iter().map(|(_, e)| e).collect();
    let total = entries.len();
    entries.truncate(1000);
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
                    if !changes.is_empty() {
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
                call_count: Some(subtree_count(tree, i)),
            },
        ));
        self.summary.added += 1;
        self.mark_first(seq, seq);
        self.stamp += 1;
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
    use super::{Options, diff_traces};
    use crate::domain::{Payload, Span, StoredTrace, Trace};
    use serde_json::json;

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
}
