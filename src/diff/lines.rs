use serde::Serialize;
use serde_json::Value;

/// Bounds on untrusted line data (design D6); beyond them a call is not comparable.
const MAX_PATH: usize = 1024;
const MAX_HITS: usize = 4096;
const MAX_LINE: i64 = 2_147_483_647;
const SOURCE_CHARS: usize = 80;

/// One span's `attributes.pt` and whether its trace is complete (no `pt.error`).
pub struct Side<'a> {
    pub pt: &'a Value,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LineRef {
    pub line: i64,
    pub offset: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum LineChange {
    Path {
        step: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        after: Option<LineRef>,
        baseline: Option<LineRef>,
        candidate: Option<LineRef>,
    },
    Counts,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Same,
    Differs(LineChange),
    NotComparable,
}

/// Whether a span carries line data at all, malformed or not.
pub fn has_lines(pt: &Value) -> bool {
    pt.get("lines").is_some()
}

/// Compares the executed paths of two aligned calls (design D2).
pub fn compare(baseline: Side<'_>, candidate: Side<'_>) -> Outcome {
    let (Some(a), Some(b)) = (parse(&baseline), parse(&candidate)) else {
        return Outcome::NotComparable;
    };
    if a.fp != b.fp {
        return Outcome::NotComparable;
    }
    let shared = a.path.len().min(b.path.len());
    if let Some(step) = (0..shared).find(|&i| a.path[i] != b.path[i]) {
        return Outcome::Differs(LineChange::Path {
            step,
            after: a.line_ref(step.checked_sub(1)),
            baseline: a.line_ref(Some(step)),
            candidate: b.line_ref(Some(step)),
        });
    }
    if a.path.len() != b.path.len() {
        return compare_ended(&a, &b);
    }
    if a.cut || b.cut || !a.complete || !b.complete {
        return Outcome::NotComparable;
    }
    if a.more != b.more || a.hits != b.hits {
        return Outcome::Differs(LineChange::Counts);
    }
    Outcome::Same
}

/// The shorter path ended; that is only a fact when its trace kept every step.
fn compare_ended(a: &Parsed<'_>, b: &Parsed<'_>) -> Outcome {
    let baseline_is_shorter = a.path.len() < b.path.len();
    let (short, long) = if baseline_is_shorter { (a, b) } else { (b, a) };
    if short.cut || short.more > 0 || !short.complete {
        return Outcome::NotComparable;
    }
    let step = short.path.len();
    let next = long.line_ref(Some(step));
    let (baseline, candidate) = if baseline_is_shorter {
        (None, next)
    } else {
        (next, None)
    };
    Outcome::Differs(LineChange::Path {
        step,
        after: a.line_ref(step.checked_sub(1)),
        baseline,
        candidate,
    })
}

/// The row at `offset` of a function's source text: trimmed, cut to 80 characters.
pub fn source_row(text: &str, offset: i64) -> Option<String> {
    let index = usize::try_from(offset).ok()?;
    let row = text.split('\n').nth(index)?.trim();
    if row.is_empty() {
        return None;
    }
    let mut cut: String = row.chars().take(SOURCE_CHARS).collect();
    if row.chars().count() > SOURCE_CHARS {
        cut.push('…');
    }
    Some(cut)
}

impl LineChange {
    /// Attaches source rows to the refs of a split: `after` and `baseline` read the baseline's text.
    pub fn attach_source(&mut self, baseline: Option<&str>, candidate: Option<&str>) {
        let LineChange::Path {
            after,
            baseline: left,
            candidate: right,
            ..
        } = self
        else {
            return;
        };
        for (target, text) in [(after, baseline), (left, baseline), (right, candidate)] {
            if let Some(reference) = target.as_mut() {
                reference.text = text.and_then(|text| source_row(text, reference.offset));
            }
        }
    }
}

/// A side's line data after bounds and shape checks; offsets are `line - pt.line`.
struct Parsed<'a> {
    fp: &'a str,
    first_line: i64,
    path: Vec<i64>,
    /// (offset, count) pairs sorted by offset.
    hits: Vec<(i64, u64)>,
    more: u64,
    cut: bool,
    complete: bool,
}

impl Parsed<'_> {
    fn line_ref(&self, step: Option<usize>) -> Option<LineRef> {
        let offset = *self.path.get(step?)?;
        Some(LineRef {
            line: self.first_line + offset,
            offset,
            text: None,
        })
    }
}

fn parse<'a>(side: &Side<'a>) -> Option<Parsed<'a>> {
    let fp = side.pt.get("fp")?.as_str().filter(|fp| !fp.is_empty())?;
    let first_line = line_number(side.pt.get("line")?)?;
    let lines = side.pt.get("lines")?.as_object()?;
    let path = offsets(lines.get("path")?.as_array()?, first_line)?;
    let hits = hits(lines.get("hits")?.as_object()?, first_line)?;
    let more = match lines.get("more") {
        Some(value) => value.as_u64()?,
        None => 0,
    };
    let cut = match lines.get("cut") {
        Some(value) => value.as_bool()?,
        None => false,
    };
    Some(Parsed {
        fp,
        first_line,
        path,
        hits,
        more,
        cut,
        complete: side.complete,
    })
}

fn line_number(value: &Value) -> Option<i64> {
    value.as_i64().filter(|line| (1..=MAX_LINE).contains(line))
}

fn offsets(path: &[Value], first_line: i64) -> Option<Vec<i64>> {
    if path.len() > MAX_PATH {
        return None;
    }
    path.iter()
        .map(|value| line_number(value).map(|line| line - first_line))
        .collect()
}

/// Keys are decimal line numbers; two keys naming one line are malformed.
fn hits(map: &serde_json::Map<String, Value>, first_line: i64) -> Option<Vec<(i64, u64)>> {
    if map.len() > MAX_HITS {
        return None;
    }
    let mut result = Vec::with_capacity(map.len());
    for (key, value) in map {
        if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let line = key
            .parse::<i64>()
            .ok()
            .filter(|line| (1..=MAX_LINE).contains(line))?;
        let count = value.as_u64().filter(|count| *count > 0)?;
        result.push((line - first_line, count));
    }
    result.sort_unstable_by_key(|(offset, _)| *offset);
    if result.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return None;
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::{LineChange, LineRef, Outcome, Side, compare, has_lines, source_row};
    use serde_json::{Value, json};

    fn pt(line: Value, path: Value, hits: Value) -> Value {
        json!({"line": line, "fp": "fp-1", "lines": {"path": path, "hits": hits}})
    }
    fn side(pt: &Value) -> Side<'_> {
        Side { pt, complete: true }
    }
    fn incomplete(pt: &Value) -> Side<'_> {
        Side {
            pt,
            complete: false,
        }
    }
    fn at(line: i64, offset: i64) -> Option<LineRef> {
        Some(LineRef {
            line,
            offset,
            text: None,
        })
    }
    fn path_split(
        step: usize,
        after: Option<LineRef>,
        baseline: Option<LineRef>,
        candidate: Option<LineRef>,
    ) -> Outcome {
        Outcome::Differs(LineChange::Path {
            step,
            after,
            baseline,
            candidate,
        })
    }

    #[test]
    fn equal_paths_and_counts_are_same() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        assert_eq!(compare(side(&base), side(&cand)), Outcome::Same);
    }

    #[test]
    fn split_in_the_middle_reports_both_next_lines() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = pt(
            json!(10),
            json!([11, 12, 13]),
            json!({"11": 1, "12": 1, "13": 1}),
        );
        assert_eq!(
            compare(side(&base), side(&cand)),
            path_split(1, at(11, 1), at(13, 3), at(12, 2))
        );
    }

    #[test]
    fn split_at_step_zero_has_no_after() {
        let base = pt(json!(10), json!([13]), json!({"13": 1}));
        let cand = pt(json!(10), json!([12]), json!({"12": 1}));
        assert_eq!(
            compare(side(&base), side(&cand)),
            path_split(0, None, at(13, 3), at(12, 2))
        );
    }

    #[test]
    fn candidate_prefix_of_baseline_ends_candidate() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = pt(json!(10), json!([11]), json!({"11": 1}));
        assert_eq!(
            compare(side(&base), side(&cand)),
            path_split(1, at(11, 1), at(13, 3), None)
        );
    }

    #[test]
    fn baseline_prefix_of_candidate_ends_baseline() {
        let base = pt(json!(10), json!([11]), json!({"11": 1}));
        let cand = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        assert_eq!(
            compare(side(&base), side(&cand)),
            path_split(1, at(11, 1), None, at(13, 3))
        );
    }

    #[test]
    fn shorter_side_that_is_cut_is_not_comparable() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = json!({"line": 10, "fp": "fp-1", "lines": {"path": [11], "hits": {"11": 1}, "cut": true}});
        assert_eq!(compare(side(&base), side(&cand)), Outcome::NotComparable);
    }

    #[test]
    fn shorter_side_with_more_entries_is_not_comparable() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = json!({"line": 10, "fp": "fp-1", "lines": {"path": [11], "hits": {"11": 1}, "more": 2}});
        assert_eq!(compare(side(&base), side(&cand)), Outcome::NotComparable);
    }

    #[test]
    fn shorter_side_from_incomplete_trace_is_not_comparable() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = pt(json!(10), json!([11]), json!({"11": 1}));
        assert_eq!(
            compare(side(&base), incomplete(&cand)),
            Outcome::NotComparable
        );
    }

    #[test]
    fn split_inside_both_paths_is_reported_when_candidate_is_cut() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = json!({"line": 10, "fp": "fp-1", "lines": {"path": [11, 12], "hits": {"11": 1, "12": 1}, "cut": true}});
        assert_eq!(
            compare(side(&base), side(&cand)),
            path_split(1, at(11, 1), at(13, 3), at(12, 2))
        );
    }

    #[test]
    fn split_inside_both_paths_is_reported_when_candidate_is_incomplete() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = pt(json!(10), json!([11, 12]), json!({"11": 1, "12": 1}));
        assert_eq!(
            compare(side(&base), incomplete(&cand)),
            path_split(1, at(11, 1), at(13, 3), at(12, 2))
        );
    }

    #[test]
    fn equal_paths_with_different_counts_are_counts() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = pt(json!(10), json!([11, 13]), json!({"11": 2, "13": 1}));
        assert_eq!(
            compare(side(&base), side(&cand)),
            Outcome::Differs(LineChange::Counts)
        );
    }

    #[test]
    fn equal_paths_with_different_more_are_counts() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = json!({"line": 10, "fp": "fp-1", "lines": {"path": [11, 13], "hits": {"11": 1, "13": 1}, "more": 4}});
        assert_eq!(
            compare(side(&base), side(&cand)),
            Outcome::Differs(LineChange::Counts)
        );
    }

    #[test]
    fn equal_paths_with_a_cut_side_are_not_comparable() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = json!({"line": 10, "fp": "fp-1", "lines": {"path": [11, 13], "hits": {"11": 1, "13": 1}, "cut": true}});
        assert_eq!(compare(side(&base), side(&cand)), Outcome::NotComparable);
    }

    #[test]
    fn equal_paths_with_an_incomplete_side_are_not_comparable() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        assert_eq!(
            compare(incomplete(&base), side(&cand)),
            Outcome::NotComparable
        );
    }

    #[test]
    fn different_or_missing_fingerprints_are_not_comparable() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let mut other = base.clone();
        other["fp"] = json!("fp-2");
        assert_eq!(compare(side(&base), side(&other)), Outcome::NotComparable);
        let mut missing = base.clone();
        missing.as_object_mut().unwrap().remove("fp");
        assert_eq!(compare(side(&base), side(&missing)), Outcome::NotComparable);
        let mut empty = base.clone();
        empty["fp"] = json!("");
        assert_eq!(compare(side(&base), side(&empty)), Outcome::NotComparable);
    }

    #[test]
    fn missing_or_non_integer_pt_line_is_not_comparable() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        for line in [json!("10"), json!(10.5), Value::Null] {
            let cand = pt(line, json!([11, 13]), json!({"11": 1, "13": 1}));
            assert_eq!(compare(side(&base), side(&cand)), Outcome::NotComparable);
        }
        let mut missing = base.clone();
        missing.as_object_mut().unwrap().remove("line");
        assert_eq!(compare(side(&base), side(&missing)), Outcome::NotComparable);
    }

    #[test]
    fn shifted_absolute_lines_with_equal_offsets_are_same() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = pt(json!(20), json!([21, 23]), json!({"21": 1, "23": 1}));
        assert_eq!(compare(side(&base), side(&cand)), Outcome::Same);
    }

    #[test]
    fn line_bounds_are_checked_without_overflow() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        for line in [0, i64::MIN, i64::MAX, 2_147_483_648] {
            let cand = pt(json!(line), json!([11, 13]), json!({"11": 1, "13": 1}));
            assert_eq!(
                compare(side(&base), side(&cand)),
                Outcome::NotComparable,
                "pt.line {line}"
            );
        }
        let top = pt(
            json!(2_147_483_647),
            json!([2_147_483_647]),
            json!({"2147483647": 1}),
        );
        assert_eq!(compare(side(&top), side(&top)), Outcome::Same);
    }

    #[test]
    fn duplicate_hits_keys_are_malformed() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let cand = pt(
            json!(10),
            json!([11, 13]),
            json!({"11": 1, "013": 1, "13": 1}),
        );
        assert_eq!(compare(side(&base), side(&cand)), Outcome::NotComparable);
    }

    #[test]
    fn malformed_line_data_is_not_comparable() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let bad_cases = [
            (
                "path string entry",
                json!({"path": [11, "13"], "hits": {"11": 1, "13": 1}}),
            ),
            (
                "path negative entry",
                json!({"path": [11, -13], "hits": {"11": 1, "13": 1}}),
            ),
            (
                "path zero entry",
                json!({"path": [11, 0], "hits": {"11": 1, "13": 1}}),
            ),
            (
                "path above range",
                json!({"path": [11, 2_147_483_648i64], "hits": {"11": 1, "13": 1}}),
            ),
            (
                "path of 1025 entries",
                json!({"path": vec![11; 1025], "hits": {"11": 1}}),
            ),
            (
                "hits key not numeric",
                json!({"path": [11, 13], "hits": {"x": 1, "13": 1}}),
            ),
            (
                "hits key signed",
                json!({"path": [11, 13], "hits": {"+11": 1, "13": 1}}),
            ),
            (
                "hits key out of range",
                json!({"path": [11, 13], "hits": {"0": 1, "13": 1}}),
            ),
            (
                "hits count zero",
                json!({"path": [11, 13], "hits": {"11": 0, "13": 1}}),
            ),
            (
                "hits count string",
                json!({"path": [11, 13], "hits": {"11": "1", "13": 1}}),
            ),
            (
                "hits of 4097 entries",
                json!({"path": [11, 13], "hits": (0..4097).map(|n| (format!("{}", n + 1), json!(1))).collect::<serde_json::Map<_, _>>()}),
            ),
            (
                "more negative",
                json!({"path": [11, 13], "hits": {"11": 1, "13": 1}, "more": -1}),
            ),
            (
                "more null",
                json!({"path": [11, 13], "hits": {"11": 1, "13": 1}, "more": null}),
            ),
            (
                "cut not boolean",
                json!({"path": [11, 13], "hits": {"11": 1, "13": 1}, "cut": "yes"}),
            ),
            ("hits missing", json!({"path": [11, 13]})),
            ("path missing", json!({"hits": {"11": 1, "13": 1}})),
            ("lines not an object", json!([11, 13])),
        ];
        for (label, lines) in bad_cases {
            let cand = json!({"line": 10, "fp": "fp-1", "lines": lines});
            assert_eq!(
                compare(side(&base), side(&cand)),
                Outcome::NotComparable,
                "{label}"
            );
        }
    }

    #[test]
    fn path_of_exactly_1024_entries_is_read() {
        let path: Vec<i64> = (1..=1024).collect();
        let base = pt(json!(10), json!(path), json!({"11": 1}));
        assert_eq!(compare(side(&base), side(&base)), Outcome::Same);
    }

    #[test]
    fn hits_of_exactly_4096_entries_are_read() {
        let hits: serde_json::Map<String, serde_json::Value> =
            (1..=4096).map(|n| (n.to_string(), json!(1))).collect();
        let base = pt(json!(10), json!([11, 13]), json!(hits));
        assert_eq!(compare(side(&base), side(&base)), Outcome::Same);
    }

    #[test]
    fn side_without_line_data_is_not_comparable() {
        let base = pt(json!(10), json!([11, 13]), json!({"11": 1, "13": 1}));
        let without = json!({"line": 10, "fp": "fp-1"});
        assert_eq!(compare(side(&base), side(&without)), Outcome::NotComparable);
        assert_eq!(compare(side(&without), side(&base)), Outcome::NotComparable);
    }

    #[test]
    fn has_lines_checks_key_presence() {
        assert!(has_lines(&json!({"lines": {}})));
        assert!(has_lines(&json!({"lines": null})));
        assert!(!has_lines(&json!({"fp": "x"})));
    }

    #[test]
    fn change_serializes_without_inapplicable_fields() {
        let split = LineChange::Path {
            step: 1,
            after: at(11, 1),
            baseline: at(13, 3),
            candidate: at(12, 2),
        };
        assert_eq!(
            serde_json::to_string(&split).unwrap(),
            r#"{"kind":"path","step":1,"after":{"line":11,"offset":1},"baseline":{"line":13,"offset":3},"candidate":{"line":12,"offset":2}}"#
        );
        let ended = LineChange::Path {
            step: 0,
            after: None,
            baseline: at(13, 3),
            candidate: None,
        };
        assert_eq!(
            serde_json::to_string(&ended).unwrap(),
            r#"{"kind":"path","step":0,"baseline":{"line":13,"offset":3},"candidate":null}"#
        );
        assert_eq!(
            serde_json::to_string(&LineChange::Counts).unwrap(),
            r#"{"kind":"counts"}"#
        );
    }

    #[test]
    fn source_row_picks_the_offset_row_trimmed_and_cut() {
        let text = "def f(x):\n    if x:\n        return x\n";
        assert_eq!(source_row(text, 0).as_deref(), Some("def f(x):"));
        assert_eq!(source_row(text, 2).as_deref(), Some("return x"));
        assert_eq!(source_row(text, 9), None);
        assert_eq!(source_row(text, -1), None);
        assert_eq!(source_row("a\r\n   \nb", 1), None);
        let long = "é".repeat(200);
        let cut = source_row(&long, 0).unwrap();
        assert_eq!(cut.chars().count(), 81);
        assert!(cut.ends_with('…'));
    }
}
