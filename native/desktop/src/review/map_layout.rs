//! Layout for the Map's diagram (public/app/views/maplayout.js): a layered drawing, top to bottom (Sugiyama's method).
//! Each box sits a row below the furthest box that leads into it. Between two rows of boxes there's a row for what
//! crosses it: an edge's label, in the row just after where it leaves, and a waypoint in every other row it passes, so
//! a long edge goes round the boxes in its way and no label can land on a box or another label. Rows are ordered to
//! cross as few lines as they can, then each item moves as close to what it's linked to as the items beside it allow.
use std::collections::{HashMap, HashSet};

/// The least room beside an item of each sort, a row of waypoints only, and the room above and below a row of labels.
const GAP_NODE: f32 = 36.;
const GAP_LABEL: f32 = 14.;
const GAP_WAY: f32 = 10.;
const ROW: f32 = 22.;
const PAD: f32 = 10.;

pub struct Node {
    pub id: String,
    pub w: f32,
    pub h: f32,
}

pub struct Edge {
    pub from: String,
    pub to: String,
    /// Its label's size, if it has one.
    pub label: Option<(f32, f32)>,
}

/// Where an edge runs, from its tail to its head, and where its label's centre is.
pub struct Placed {
    pub points: Vec<(f32, f32)>,
    pub label: Option<(f32, f32)>,
}

pub struct Layout {
    /// Each box's top left, by id.
    pub nodes: HashMap<String, (f32, f32)>,
    /// In the edges' order; none for a loop or an edge whose ends aren't drawn.
    pub edges: Vec<Option<Placed>>,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Node,
    Label,
    Way,
}

struct Item {
    kind: Kind,
    w: f32,
    h: f32,
    row: usize,
}

fn gap(kind: Kind) -> f32 {
    match kind {
        Kind::Node => GAP_NODE,
        Kind::Label => GAP_LABEL,
        Kind::Way => GAP_WAY,
    }
}

/// Lays out `nodes` (in preferred order: it breaks ties and cycles) and `edges`.
pub fn layout(nodes: &[Node], edges: &[Edge]) -> Layout {
    let idx: HashMap<&str, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let live: Vec<usize> = (0..edges.len()).filter(|i| edges[*i].from != edges[*i].to && idx.contains_key(edges[*i].from.as_str()) && idx.contains_key(edges[*i].to.as_str())).collect();
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for &i in &live {
        out[idx[edges[i].from.as_str()]].push(i);
    }

    // Cycles: walk depth-first in preferred order; an edge back up the path is laid out the other way round.
    let mut flip: HashSet<usize> = HashSet::new();
    let mut state = vec![0u8; nodes.len()];
    fn visit(a: usize, out: &[Vec<usize>], edges: &[Edge], idx: &HashMap<&str, usize>, state: &mut [u8], flip: &mut HashSet<usize>) {
        state[a] = 1;
        for &i in &out[a] {
            let b = idx[edges[i].to.as_str()];
            if state[b] == 1 {
                flip.insert(i);
                continue;
            }
            if state[b] == 0 {
                visit(b, out, edges, idx, state, flip);
            }
        }
        state[a] = 2;
    }
    for a in 0..nodes.len() {
        if state[a] == 0 {
            visit(a, &out, edges, &idx, &mut state, &mut flip);
        }
    }
    let ends = |i: usize| -> (usize, usize) {
        let (a, b) = (idx[edges[i].from.as_str()], idx[edges[i].to.as_str()]);
        if flip.contains(&i) { (b, a) } else { (a, b) }
    };

    // Rows: the longest path from a source; then a source with nothing else above it moves down to just above what
    // it feeds, so a caller sits by what it calls.
    let mut rank = vec![0i64; nodes.len()];
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let mut succs: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for &i in &live {
        let (a, b) = ends(i);
        succs[a].push(b);
        preds[b].push(a);
    }
    let mut indeg: Vec<usize> = preds.iter().map(Vec::len).collect();
    let mut queue: std::collections::VecDeque<usize> = (0..nodes.len()).filter(|a| indeg[*a] == 0).collect();
    while let Some(a) = queue.pop_front() {
        for &b in &succs[a] {
            rank[b] = rank[b].max(rank[a] + 1);
            indeg[b] -= 1;
            if indeg[b] == 0 {
                queue.push_back(b);
            }
        }
    }
    for a in 0..nodes.len() {
        if preds[a].is_empty() && !succs[a].is_empty() {
            rank[a] = succs[a].iter().map(|b| rank[*b]).min().unwrap_or(0) - 1;
        }
    }
    let low = rank.iter().copied().min().unwrap_or(0).min(0);
    let rank: Vec<usize> = rank.iter().map(|r| (r - low) as usize).collect();

    // Items: a box at row 2r; an edge's label and waypoints in the rows between its ends.
    let mut items: Vec<Item> = Vec::new();
    let mut layers: Vec<Vec<usize>> = Vec::new();
    let put = |item: Item, items: &mut Vec<Item>, layers: &mut Vec<Vec<usize>>| {
        let k = items.len();
        if layers.len() <= item.row {
            layers.resize(item.row + 1, Vec::new());
        }
        layers[item.row].push(k);
        items.push(item);
        k
    };
    let boxes: Vec<usize> = nodes.iter().enumerate().map(|(a, n)| put(Item { kind: Kind::Node, w: n.w, h: n.h, row: rank[a] * 2 }, &mut items, &mut layers)).collect();
    let mut chains: Vec<(usize, Vec<usize>)> = Vec::new();
    for &i in &live {
        let (a, b) = ends(i);
        let mut chain = vec![boxes[a]];
        let (from, top) = (items[boxes[a]].row, items[boxes[b]].row);
        for row in from + 1..top {
            let label = if row == from + 1 { edges[i].label } else { None };
            let item = match label {
                Some((w, h)) => Item { kind: Kind::Label, w, h, row },
                None => Item { kind: Kind::Way, w: 0., h: 0., row },
            };
            chain.push(put(item, &mut items, &mut layers));
        }
        chain.push(boxes[b]);
        chains.push((i, chain));
    }
    let mut up: Vec<Vec<usize>> = vec![Vec::new(); items.len()];
    let mut down: Vec<Vec<usize>> = vec![Vec::new(); items.len()];
    for (_, chain) in &chains {
        for j in 1..chain.len() {
            down[chain[j - 1]].push(chain[j]);
            up[chain[j]].push(chain[j - 1]);
        }
    }

    // Order inside each row: barycentre sweeps, keeping the order with the fewest crossings.
    let mut pos = vec![0usize; items.len()];
    let index = |layers: &Vec<Vec<usize>>, pos: &mut Vec<usize>| {
        for l in layers {
            for (j, it) in l.iter().enumerate() {
                pos[*it] = j;
            }
        }
    };
    let crossings = |layers: &Vec<Vec<usize>>, pos: &Vec<usize>| {
        let mut c = 0;
        for r in 0..layers.len().saturating_sub(1) {
            let segs: Vec<(usize, usize)> = layers[r].iter().flat_map(|a| down[*a].iter().map(|b| (pos[*a], pos[*b]))).collect();
            for p in 0..segs.len() {
                for q in p + 1..segs.len() {
                    if (segs[p].0 as i64 - segs[q].0 as i64) * (segs[p].1 as i64 - segs[q].1 as i64) < 0 {
                        c += 1;
                    }
                }
            }
        }
        c
    };
    index(&layers, &mut pos);
    let mut best = layers.clone();
    let mut fewest = crossings(&layers, &pos);
    let mut sweep = 0;
    while sweep < 12 && fewest > 0 {
        let going_down = sweep % 2 == 0;
        let rows: Vec<usize> = if going_down { (1..layers.len()).collect() } else { (0..layers.len().saturating_sub(1)).rev().collect() };
        for r in rows {
            let by: HashMap<usize, f32> = layers[r]
                .iter()
                .map(|it| {
                    let ns = if going_down { &up[*it] } else { &down[*it] };
                    (*it, if ns.is_empty() { pos[*it] as f32 } else { ns.iter().map(|n| pos[*n] as f32).sum::<f32>() / ns.len() as f32 })
                })
                .collect();
            let before = pos.clone();
            layers[r].sort_by(|p, q| by[p].partial_cmp(&by[q]).unwrap_or(std::cmp::Ordering::Equal).then(before[*p].cmp(&before[*q])));
            for (j, it) in layers[r].iter().enumerate() {
                pos[*it] = j;
            }
        }
        let c = crossings(&layers, &pos);
        if c < fewest {
            fewest = c;
            best = layers.clone();
        }
        sweep += 1;
    }
    layers = best;
    index(&layers, &mut pos);

    // Across: packed, then each item pulled toward the middle of what it links to, the rows above then the rows
    // below, as near as its neighbours in the row allow. A waypoint pulls hardest, so a long edge runs straight.
    let mut x = vec![0f32; items.len()];
    let room = |p: &Item, q: &Item| (p.w + q.w) / 2. + gap(p.kind).max(gap(q.kind));
    for l in &layers {
        for j in 0..l.len() {
            x[l[j]] = if j == 0 { items[l[j]].w / 2. } else { x[l[j - 1]] + room(&items[l[j - 1]], &items[l[j]]) };
        }
    }
    let weight = |p: &Item, q: &Item| match (p.kind, q.kind) {
        (Kind::Way, Kind::Way) => 8.,
        (Kind::Node, Kind::Node) => 1.,
        _ => 2.,
    };
    for pass in 0..10 {
        let going_down = pass % 2 == 0;
        let rows: Vec<usize> = if going_down { (0..layers.len()).collect() } else { (0..layers.len()).rev().collect() };
        for r in rows {
            let l = &layers[r];
            let want: Vec<f32> = l
                .iter()
                .map(|it| {
                    let ns: Vec<usize> = if pass < 2 { if going_down { up[*it].clone() } else { down[*it].clone() } } else { up[*it].iter().chain(&down[*it]).copied().collect() };
                    if ns.is_empty() {
                        return x[*it];
                    }
                    let (mut s, mut w) = (0., 0.);
                    for n in ns {
                        let k = weight(&items[*it], &items[n]);
                        s += k * x[n];
                        w += k;
                    }
                    s / w
                })
                .collect();
            let row: Vec<&Item> = l.iter().map(|it| &items[*it]).collect();
            for (j, v) in settle(&row, &want, room).into_iter().enumerate() {
                x[l[j]] = v;
            }
        }
    }
    let left = items.iter().enumerate().map(|(k, it)| x[k] - it.w / 2.).fold(f32::INFINITY, f32::min);
    if left.is_finite() {
        for v in x.iter_mut() {
            *v -= left;
        }
    }

    // Down: each row as tall as its tallest item; a row with labels gets room around them.
    let mut y = vec![0f32; items.len()];
    let mut top = 0.;
    for l in &layers {
        let has_box = l.iter().any(|it| items[*it].kind == Kind::Node);
        let has_label = l.iter().any(|it| items[*it].kind == Kind::Label);
        let tall = l.iter().map(|it| items[*it].h).fold(0., f32::max) + if has_box { 0. } else if has_label { 2. * PAD } else { 0. };
        let h = if has_box { tall } else { tall.max(ROW) + 18. };
        for it in l {
            y[*it] = top + h / 2.;
        }
        top += h;
    }

    // Edges: from the bottom of the box above to the top of the one below, through its items. Edges leaving one side
    // of a box spread along it, in the order of where they go, so each meets the box at a point of its own.
    let mut ports: HashMap<(usize, bool), f32> = HashMap::new();
    for &b in &boxes {
        for bottom in [true, false] {
            let mut mine: Vec<&(usize, Vec<usize>)> = chains.iter().filter(|(_, c)| if bottom { c[0] == b } else { *c.last().unwrap() == b }).collect();
            mine.sort_by(|(_, p), (_, q)| {
                let (a, c) = if bottom { (p[1], q[1]) } else { (p[p.len() - 2], q[q.len() - 2]) };
                x[a].partial_cmp(&x[c]).unwrap_or(std::cmp::Ordering::Equal)
            });
            let step = if mine.len() > 1 { 18f32.min((items[b].w - 40.) / (mine.len() - 1) as f32) } else { 0. };
            for (j, (i, _)) in mine.iter().enumerate() {
                ports.insert((*i, bottom), x[b] + (j as f32 - (mine.len() - 1) as f32 / 2.) * step);
            }
        }
    }
    let mut placed: Vec<Option<Placed>> = (0..edges.len()).map(|_| None).collect();
    for (i, chain) in &chains {
        let (a, b) = (chain[0], *chain.last().unwrap());
        let mut points = vec![(ports[&(*i, true)], y[a] + items[a].h / 2.)];
        points.extend(chain[1..chain.len() - 1].iter().map(|it| (x[*it], y[*it])));
        points.push((ports[&(*i, false)], y[b] - items[b].h / 2.));
        if flip.contains(i) {
            points.reverse();
        }
        let label = chain.iter().find(|it| items[**it].kind == Kind::Label).map(|it| (x[*it], y[*it]));
        placed[*i] = Some(Placed { points, label });
    }
    Layout {
        nodes: nodes.iter().enumerate().map(|(a, n)| (n.id.clone(), (x[boxes[a]] - n.w / 2., y[boxes[a]] - n.h / 2.))).collect(),
        edges: placed,
        width: items.iter().enumerate().map(|(k, it)| x[k] + it.w / 2.).fold(0., f32::max),
        height: top,
    }
}

/// The positions nearest to `want` (least squares) that keep the row's order and room between neighbours: subtract
/// each item's least offset from the first, fit a non-decreasing sequence (pool adjacent violators), add them back.
fn settle(row: &[&Item], want: &[f32], room: impl Fn(&Item, &Item) -> f32) -> Vec<f32> {
    let mut off = vec![0f32];
    for j in 1..row.len() {
        off.push(off[j - 1] + room(row[j - 1], row[j]));
    }
    let mut blocks: Vec<(f32, usize)> = Vec::new();
    for (j, w) in want.iter().enumerate() {
        blocks.push((w - off[j], 1));
        while blocks.len() > 1 {
            let (s1, c1) = blocks[blocks.len() - 2];
            let (s2, c2) = blocks[blocks.len() - 1];
            if s1 / c1 as f32 <= s2 / c2 as f32 {
                break;
            }
            blocks.pop();
            let last = blocks.len() - 1;
            blocks[last] = (s1 + s2, c1 + c2);
        }
    }
    let fit: Vec<f32> = blocks.iter().flat_map(|(s, c)| std::iter::repeat_n(s / *c as f32, *c)).collect();
    fit.iter().enumerate().map(|(j, v)| v + off[j]).collect()
}

#[cfg(test)]
mod tests {
    use super::{layout, Edge, Node};

    fn node(id: &str) -> Node {
        Node { id: id.into(), w: 100., h: 40. }
    }

    fn edge(from: &str, to: &str, label: bool) -> Edge {
        Edge { from: from.into(), to: to.into(), label: label.then_some((60., 16.)) }
    }

    #[test]
    fn a_chain_runs_top_to_bottom_with_its_labels_between() {
        let l = layout(&[node("a"), node("b"), node("c")], &[edge("a", "b", true), edge("b", "c", false)]);
        let (ya, yb, yc) = (l.nodes["a"].1, l.nodes["b"].1, l.nodes["c"].1);
        assert!(ya < yb && yb < yc);
        let label = l.edges[0].as_ref().and_then(|e| e.label).unwrap();
        assert!(label.1 > ya + 40. && label.1 < yb);
        // straight down, one above the other
        assert!((l.nodes["a"].0 - l.nodes["b"].0).abs() < 1.);
    }

    #[test]
    fn an_edge_leaves_the_bottom_of_its_tail_and_meets_the_top_of_its_head() {
        let l = layout(&[node("a"), node("b")], &[edge("a", "b", false)]);
        let points = &l.edges[0].as_ref().unwrap().points;
        assert_eq!(points.first().unwrap().1, l.nodes["a"].1 + 40.);
        assert_eq!(points.last().unwrap().1, l.nodes["b"].1);
    }

    #[test]
    fn a_cycle_is_still_laid_out_and_loops_are_left_out() {
        let l = layout(&[node("a"), node("b")], &[edge("a", "b", false), edge("b", "a", true), edge("a", "a", false)]);
        assert!(l.edges[0].is_some() && l.edges[1].is_some() && l.edges[2].is_none());
        // a above b; the edge back runs up, from b's top to a's bottom
        assert!(l.nodes["a"].1 < l.nodes["b"].1);
        let back = &l.edges[1].as_ref().unwrap().points;
        assert_eq!(back.first().unwrap().1, l.nodes["b"].1);
        assert_eq!(back.last().unwrap().1, l.nodes["a"].1 + 40.);
    }

    #[test]
    fn boxes_in_a_row_keep_their_room() {
        let l = layout(&[node("root"), node("x"), node("y"), node("z")], &[edge("root", "x", false), edge("root", "y", false), edge("root", "z", false)]);
        let mut xs: Vec<f32> = ["x", "y", "z"].iter().map(|id| l.nodes[*id].0).collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!(xs[1] - xs[0] >= 136. - 0.01 && xs[2] - xs[1] >= 136. - 0.01);
    }
}
