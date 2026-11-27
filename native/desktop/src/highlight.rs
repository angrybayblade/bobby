//! Syntax colours for diff lines, by tree-sitter. A hunk is a fragment of its file, so each side of it is parsed as
//! one: the new side colours its context and added lines, the old side its removed ones.
use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

/// The captures coloured, each with its place in `Theme::syntax`. A capture takes the longest name here that
/// starts it (`function.method` is a `function`).
const CAPTURES: [(&str, u8); 16] = [
    ("keyword", 0),
    ("string", 1),
    ("comment", 2),
    ("function", 3),
    ("constructor", 3),
    ("constant", 4),
    ("number", 4),
    ("boolean", 4),
    ("type", 5),
    ("tag", 5),
    ("attribute", 5),
    ("property", 6),
    ("punctuation", 7),
    ("operator", 7),
    ("escape", 4),
    ("label", 4),
];

/// A coloured stretch of one line: its bytes, and its place in `Theme::syntax`.
pub type Span = (Range<usize>, u8);

fn configs() -> &'static HashMap<&'static str, HighlightConfiguration> {
    static CONFIGS: OnceLock<HashMap<&'static str, HighlightConfiguration>> = OnceLock::new();
    CONFIGS.get_or_init(|| {
        let names: Vec<&str> = CAPTURES.iter().map(|(n, _)| *n).collect();
        let js = tree_sitter_javascript::HIGHLIGHT_QUERY;
        let ts = format!("{}\n{js}", tree_sitter_typescript::HIGHLIGHTS_QUERY);
        let all: Vec<(&str, tree_sitter::Language, String)> = vec![
            ("js", tree_sitter_javascript::LANGUAGE.into(), js.to_string()),
            ("ts", tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), ts.clone()),
            ("tsx", tree_sitter_typescript::LANGUAGE_TSX.into(), ts),
            ("rs", tree_sitter_rust::LANGUAGE.into(), tree_sitter_rust::HIGHLIGHTS_QUERY.to_string()),
            ("py", tree_sitter_python::LANGUAGE.into(), tree_sitter_python::HIGHLIGHTS_QUERY.to_string()),
            ("go", tree_sitter_go::LANGUAGE.into(), tree_sitter_go::HIGHLIGHTS_QUERY.to_string()),
            ("json", tree_sitter_json::LANGUAGE.into(), tree_sitter_json::HIGHLIGHTS_QUERY.to_string()),
        ];
        let mut map = HashMap::new();
        for (ext, language, query) in all {
            if let Ok(mut config) = HighlightConfiguration::new(language, ext, &query, "", "") {
                config.configure(&names);
                map.insert(ext, config);
            }
        }
        map
    })
}

fn language_of(path: &str) -> Option<&'static HighlightConfiguration> {
    let ext = path.rsplit('.').next()?;
    let key = match ext {
        "js" | "mjs" | "cjs" | "jsx" => "js",
        "ts" | "mts" | "cts" => "ts",
        "tsx" => "tsx",
        "rs" => "rs",
        "py" | "pyi" => "py",
        "go" => "go",
        "json" => "json",
        _ => return None,
    };
    configs().get(key)
}

/// Colours `lines` (one side of a hunk, in order) as a fragment of the file at `path`: a list of spans per line.
/// A language this doesn't know, or one that fails to parse, colours nothing.
pub fn lines(path: &str, lines: &[&str]) -> Vec<Vec<Span>> {
    let mut out = vec![Vec::new(); lines.len()];
    let Some(config) = language_of(path) else { return out };
    let source = lines.join("\n");
    let mut starts = Vec::with_capacity(lines.len());
    let mut at = 0;
    for line in lines {
        starts.push(at);
        at += line.len() + 1;
    }
    let mut highlighter = Highlighter::new();
    let Ok(events) = highlighter.highlight(config, source.as_bytes(), None, |_| None) else { return out };
    let mut stack: Vec<u8> = Vec::new();
    let mut row = 0;
    for event in events {
        match event {
            Ok(HighlightEvent::HighlightStart(h)) => stack.push(CAPTURES[h.0].1),
            Ok(HighlightEvent::HighlightEnd) => {
                stack.pop();
            }
            Ok(HighlightEvent::Source { mut start, end }) => {
                let Some(&colour) = stack.last() else { continue };
                // A stretch can run over line ends (a block comment, a template string): one span per line.
                while start < end {
                    while row + 1 < starts.len() && starts[row + 1] <= start {
                        row += 1;
                    }
                    let line_end = starts[row] + lines[row].len(); // where its newline is
                    let stop = end.min(line_end);
                    if start < stop {
                        out[row].push((start - starts[row]..stop - starts[row], colour));
                    }
                    start = if end > line_end { line_end + 1 } else { end };
                }
            }
            Err(_) => return vec![Vec::new(); lines.len()],
        }
    }
    out
}
