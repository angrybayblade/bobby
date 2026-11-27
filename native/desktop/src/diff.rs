//! A review's diff as one flat list of rows, all the same height, so the list draws only the ones on screen.
use crate::api::Graph;
use crate::highlight::{self, Span};
use gpui::SharedString;
use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Context,
    Added,
    Removed,
}

pub enum Row {
    /// The space above a file.
    Gap,
    /// A file's header: its place in the graph's files.
    File(usize),
    Hunk(SharedString),
    Line { kind: Kind, old: Option<u32>, new: Option<u32>, text: SharedString },
}

pub struct Rows {
    pub rows: Vec<Row>,
    /// Each file's header row, by the file's place in the graph.
    pub file_rows: Vec<usize>,
    /// Each hunk's lines, with its file's path: what `colour` parses.
    hunks: Vec<(String, Range<usize>)>,
}

pub fn build(graph: &Graph) -> Rows {
    let mut by_file: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, hunk) in graph.hunks.iter().enumerate() {
        by_file.entry(hunk.file.as_str()).or_default().push(i);
    }
    let mut out = Rows { rows: Vec::new(), file_rows: Vec::new(), hunks: Vec::new() };
    for (f, file) in graph.files.iter().enumerate() {
        if f > 0 {
            out.rows.push(Row::Gap);
        }
        out.file_rows.push(out.rows.len());
        out.rows.push(Row::File(f));
        let hunks = by_file.get(file.path.as_str()).map(Vec::as_slice).unwrap_or(&[]);
        if hunks.is_empty() {
            out.rows.push(Row::Hunk(if file.binary { "Binary file" } else { "No changes to its text" }.into()));
        }
        for &h in hunks {
            let hunk = &graph.hunks[h];
            let header = if hunk.context.is_empty() { hunk.header.clone() } else { format!("{}  {}", hunk.header, hunk.context) };
            out.rows.push(Row::Hunk(header.into()));
            let start = out.rows.len();
            for line in &hunk.lines {
                let kind = match line.t.as_str() {
                    "+" => Kind::Added,
                    "-" => Kind::Removed,
                    _ => Kind::Context,
                };
                out.rows.push(Row::Line { kind, old: line.o, new: line.n, text: line.s.replace('\t', "    ").into() });
            }
            out.hunks.push((file.path.clone(), start..out.rows.len()));
        }
    }
    out
}

/// The syntax colours of every row (none for a row that isn't a line). Slow next to `build`: run it off the main
/// thread, and draw without colours until it's done.
pub fn colour(rows: &Rows) -> Vec<Vec<Span>> {
    let mut spans = vec![Vec::new(); rows.rows.len()];
    for (path, range) in &rows.hunks {
        // The new side colours context and added lines; the old side, the removed ones.
        for old_side in [false, true] {
            let mut at = Vec::new();
            let mut text = Vec::new();
            for i in range.clone() {
                let Row::Line { kind, text: line, .. } = &rows.rows[i] else { continue };
                if *kind == if old_side { Kind::Added } else { Kind::Removed } {
                    continue;
                }
                at.push((i, *kind));
                text.push(line.as_ref());
            }
            if old_side && !at.iter().any(|(_, kind)| *kind == Kind::Removed) {
                continue;
            }
            for ((i, kind), line) in at.into_iter().zip(highlight::lines(path, &text)) {
                if (kind == Kind::Removed) == old_side {
                    spans[i] = line;
                }
            }
        }
    }
    spans
}
