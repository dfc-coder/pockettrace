use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub func: u32,
    pub full: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Match(usize, usize),
    Remove(usize),
    Add(usize),
}
const MAX_CELLS: usize = 4_000_000;

pub fn align(a: &[Key], b: &[Key]) -> (Vec<Op>, bool) {
    let mut pairs = Vec::new();
    let mut approx = false;
    align_range(a, b, 0, a.len(), 0, b.len(), false, &mut pairs, &mut approx);
    pairs.sort_unstable();
    let mut result = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (x, y) in pairs {
        while i < x {
            result.push(Op::Remove(i));
            i += 1;
        }
        while j < y {
            result.push(Op::Add(j));
            j += 1;
        }
        result.push(Op::Match(x, y));
        i = x + 1;
        j = y + 1;
    }
    while i < a.len() {
        result.push(Op::Remove(i));
        i += 1;
    }
    while j < b.len() {
        result.push(Op::Add(j));
        j += 1;
    }
    (result, approx)
}

#[allow(clippy::too_many_arguments)]
fn align_range(
    a: &[Key],
    b: &[Key],
    ai: usize,
    ae: usize,
    bi: usize,
    be: usize,
    functions: bool,
    out: &mut Vec<(usize, usize)>,
    approx: &mut bool,
) {
    let key = |v: Key| if functions { v.func } else { v.full };
    let (mut left, mut right) = (ai, bi);
    while left < ae && right < be && key(a[left]) == key(b[right]) {
        out.push((left, right));
        left += 1;
        right += 1;
    }
    let (mut lend, mut rend) = (ae, be);
    let mut suffix = Vec::new();
    while lend > left && rend > right && key(a[lend - 1]) == key(b[rend - 1]) {
        lend -= 1;
        rend -= 1;
        suffix.push((lend, rend));
    }
    let mut counts_a = HashMap::new();
    let mut counts_b = HashMap::new();
    for v in &a[left..lend] {
        *counts_a.entry(key(*v)).or_insert(0usize) += 1;
    }
    for v in &b[right..rend] {
        *counts_b.entry(key(*v)).or_insert(0usize) += 1;
    }
    let aa: Vec<_> = (left..lend)
        .filter(|i| counts_b.contains_key(&key(a[*i])))
        .collect();
    let bb: Vec<_> = (right..rend)
        .filter(|j| counts_a.contains_key(&key(b[*j])))
        .collect();
    if aa.is_empty() || bb.is_empty() {
        if !functions {
            align_range(a, b, left, lend, right, rend, true, out, approx);
        }
        out.extend(suffix);
        return;
    }
    if aa
        .len()
        .saturating_add(1)
        .saturating_mul(bb.len().saturating_add(1))
        > MAX_CELLS
    {
        *approx = true;
        let mut by_key: HashMap<u32, Vec<usize>> = HashMap::new();
        for j in bb {
            by_key.entry(key(b[j])).or_default().push(j);
        }
        let mut last = right;
        for i in aa {
            #[allow(clippy::collapsible_if)]
            if let Some(list) = by_key.get_mut(&key(a[i])) {
                if let Some(pos) = list.iter().position(|j| *j >= last) {
                    let j = list.remove(pos);
                    out.push((i, j));
                    last = j + 1;
                }
            }
        }
    } else {
        let width = bb.len() + 1;
        let mut dp = vec![0u16; (aa.len() + 1) * width];
        for x in (0..aa.len()).rev() {
            for y in (0..bb.len()).rev() {
                let at = x * width + y;
                dp[at] = if key(a[aa[x]]) == key(b[bb[y]]) {
                    1 + dp[(x + 1) * width + y + 1]
                } else {
                    dp[(x + 1) * width + y].max(dp[x * width + y + 1])
                };
            }
        }
        let (mut x, mut y) = (0, 0);
        while x < aa.len() && y < bb.len() {
            if key(a[aa[x]]) == key(b[bb[y]]) {
                out.push((aa[x], bb[y]));
                x += 1;
                y += 1;
            } else if dp[(x + 1) * width + y] >= dp[x * width + y + 1] {
                x += 1;
            } else {
                y += 1;
            }
        }
    }
    if !functions {
        let anchors = out.clone();
        let mut previous_a = left;
        let mut previous_b = right;
        for (x, y) in anchors
            .into_iter()
            .filter(|(x, y)| *x >= left && *x < lend && *y >= right && *y < rend)
        {
            align_range(a, b, previous_a, x, previous_b, y, true, out, approx);
            previous_a = x + 1;
            previous_b = y + 1;
        }
        align_range(a, b, previous_a, lend, previous_b, rend, true, out, approx);
    }
    out.extend(suffix);
}

#[cfg(test)]
mod tests {
    use super::{Key, Op, align};

    fn keys(values: &[u32]) -> Vec<Key> {
        values
            .iter()
            .map(|full| Key {
                func: *full,
                full: *full,
            })
            .collect()
    }

    #[test]
    fn insert_and_remove_preserve_ordered_matches() {
        let (ops, approximate) = align(&keys(&[1, 2, 3, 4]), &keys(&[1, 9, 3, 4]));
        assert!(!approximate);
        assert_eq!(
            ops,
            vec![
                Op::Match(0, 0),
                Op::Remove(1),
                Op::Add(1),
                Op::Match(2, 2),
                Op::Match(3, 3)
            ]
        );
    }

    #[test]
    fn changed_arguments_match_by_function_in_gap() {
        let left = [Key { func: 1, full: 10 }];
        let right = [Key { func: 1, full: 20 }];
        assert_eq!(align(&left, &right).0, vec![Op::Match(0, 0)]);
    }
}
