//! Places boxes as a left-to-right graph: each box one column right of the boxes that lead into it, near the
//! middle of them; boxes nothing links to go in a grid below (native/WEBAPP.md §4.6; a port of layered.js).
use std::collections::{HashMap, HashSet};

pub struct Placed {
    /// Each box's column.
    pub rank: Vec<usize>,
    /// Each box's top.
    pub y: Vec<f32>,
    /// The groups, top to bottom: where each starts, whether its boxes are linked, and the boxes.
    pub groups: Vec<(f32, bool, Vec<usize>)>,
}

/// `n` boxes in preferred order, `edges` between them (from, to), each `h` tall; `gap` between boxes in a column,
/// `comp_gap` between groups of linked boxes.
pub fn layered(n: usize, edges: &[(usize, usize)], h: &[f32], gap: f32, comp_gap: f32) -> Placed {
    const WRAP: usize = 3;
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut inn: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    for &(a, b) in edges {
        if a != b && a < n && b < n && seen.insert((a, b)) {
            out[a].push(b);
            inn[b].push(a);
        }
    }
    for list in out.iter_mut().chain(inn.iter_mut()) {
        list.sort();
    }
    // Break cycles: an edge back to a box the walk is still inside is dropped.
    let mut dag: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut state = vec![0u8; n];
    fn visit(a: usize, out: &[Vec<usize>], state: &mut [u8], dag: &mut [Vec<usize>]) {
        state[a] = 1;
        for &b in &out[a] {
            if state[b] == 1 {
                continue;
            }
            dag[a].push(b);
            if state[b] == 0 {
                visit(b, out, state, dag);
            }
        }
        state[a] = 2;
    }
    for a in 0..n {
        if state[a] == 0 {
            visit(a, &out, &mut state, &mut dag);
        }
    }
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
    for a in 0..n {
        for &b in &dag[a] {
            preds[b].push(a);
        }
    }
    // Groups of boxes linked to one another, in first-seen order.
    let mut comp = vec![usize::MAX; n];
    let mut comps: Vec<Vec<usize>> = Vec::new();
    for start in 0..n {
        if comp[start] != usize::MAX {
            continue;
        }
        let (id, mut stack, mut ids) = (comps.len(), vec![start], Vec::new());
        comp[start] = id;
        while let Some(a) = stack.pop() {
            ids.push(a);
            for &b in out[a].iter().chain(&inn[a]) {
                if comp[b] == usize::MAX {
                    comp[b] = id;
                    stack.push(b);
                }
            }
        }
        ids.sort();
        comps.push(ids);
    }
    let (mut rank, mut y) = (vec![0usize; n], vec![0f32; n]);
    let mut top = 0f32;
    let mut groups = Vec::new();
    for ids in comps.iter().filter(|ids| ids.len() > 1) {
        // Column: the longest path from a box nothing leads into.
        let mut left: HashMap<usize, usize> = ids.iter().map(|&a| (a, preds[a].len())).collect();
        let mut queue: Vec<usize> = ids.iter().copied().filter(|a| left[a] == 0).collect();
        let mut at = 0;
        while at < queue.len() {
            let a = queue[at];
            at += 1;
            for &b in &dag[a] {
                rank[b] = rank[b].max(rank[a] + 1);
                let l = left.get_mut(&b).unwrap();
                *l -= 1;
                if *l == 0 {
                    queue.push(b);
                }
            }
        }
        let ranks = ids.iter().map(|&a| rank[a]).max().unwrap_or(0) + 1;
        let mut cols: Vec<Vec<usize>> = vec![Vec::new(); ranks];
        for &a in ids {
            cols[rank[a]].push(a);
        }
        // Order within a column: four sweeps, towards the middle of the neighbours on the side just placed.
        let mut pos: HashMap<usize, f32> = HashMap::new();
        for col in &cols {
            for (i, &a) in col.iter().enumerate() {
                pos.insert(a, i as f32);
            }
        }
        for sweep in 0..4 {
            let forward = sweep % 2 == 0;
            let order: Vec<usize> = if forward { (0..ranks).collect() } else { (0..ranks).rev().collect() };
            for r in order {
                let key = |a: usize| {
                    let near = if forward { &preds[a] } else { &dag[a] };
                    if near.is_empty() { pos[&a] } else { near.iter().map(|b| pos[b]).sum::<f32>() / near.len() as f32 }
                };
                let mut keyed: Vec<(f32, usize)> = cols[r].iter().map(|&a| (key(a), a)).collect();
                keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                cols[r] = keyed.into_iter().map(|k| k.1).collect();
                for (i, &a) in cols[r].iter().enumerate() {
                    pos.insert(a, i as f32);
                }
            }
        }
        // Height: beside the middle of what leads in; a box nothing leads into, beside what it leads to.
        let centre = |a: usize, y: &[f32]| y[a] + h[a] / 2.;
        for col in &cols {
            let mut floor = f32::MIN;
            for &a in col {
                let want = if preds[a].is_empty() { 0. } else { preds[a].iter().map(|&p| centre(p, &y)).sum::<f32>() / preds[a].len() as f32 - h[a] / 2. };
                y[a] = want.max(floor);
                floor = y[a] + h[a] + gap;
            }
        }
        for r in (0..ranks.saturating_sub(1)).rev() {
            let mut floor = f32::MIN;
            for &a in &cols[r] {
                if preds[a].is_empty() && !dag[a].is_empty() {
                    y[a] = (dag[a].iter().map(|&s| centre(s, &y)).sum::<f32>() / dag[a].len() as f32 - h[a] / 2.).max(0.);
                }
                y[a] = y[a].max(floor);
                floor = y[a] + h[a] + gap;
            }
        }
        let min = ids.iter().map(|&a| y[a]).fold(f32::MAX, f32::min);
        let mut bottom = top;
        for &a in ids {
            y[a] += top - min;
            bottom = bottom.max(y[a] + h[a]);
        }
        groups.push((top, true, ids.clone()));
        top = bottom + comp_gap;
    }
    // Boxes nothing links to: a grid, three across.
    let singles: Vec<usize> = comps.iter().filter(|ids| ids.len() == 1).map(|ids| ids[0]).collect();
    if !singles.is_empty() {
        groups.push((top, false, singles.clone()));
    }
    for row in singles.chunks(WRAP) {
        let tallest = row.iter().map(|&a| h[a]).fold(0., f32::max);
        for (col, &a) in row.iter().enumerate() {
            rank[a] = col;
            y[a] = top;
        }
        top += tallest + gap;
    }
    Placed { rank, y, groups }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_runs_left_to_right_and_singles_go_below() {
        let placed = layered(4, &[(0, 1), (1, 2)], &[100., 100., 100., 50.], 64., 162.);
        assert_eq!(&placed.rank[..3], &[0, 1, 2]);
        assert_eq!(placed.y[0], placed.y[1]);
        assert_eq!(placed.rank[3], 0);
        assert!(placed.y[3] >= 100. + 162.);
    }

    #[test]
    fn a_cycle_still_places_every_box() {
        let placed = layered(3, &[(0, 1), (1, 2), (2, 0)], &[10., 10., 10.], 4., 8.);
        assert_eq!(placed.rank, vec![0, 1, 2]);
    }

    #[test]
    fn boxes_in_a_column_do_not_overlap() {
        let placed = layered(3, &[(0, 1), (0, 2)], &[40., 100., 100.], 10., 20.);
        assert_eq!(placed.rank[1], placed.rank[2]);
        assert!((placed.y[1] - placed.y[2]).abs() >= 110.);
    }
}
