//! One review, as every view reads it: the graph and its index, your marks and drafts, and where you are in the walk
//! (native/WEBAPP.md §2). The model changes itself at once and tells the server behind; a save that fails is undone.
use crate::api::*;
use gpui_kit::{AppContext as _, Context, EventEmitter};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Every low-signal hunk, as one page of the walk.
pub const LOW: &str = "@low";
/// The end of the walk.
pub const DONE: &str = "@done";
pub const LEVELS: [&str; 3] = ["Overview", "Core", "Page"];

#[derive(Clone, Debug, PartialEq)]
pub enum Changed {
    Focus,
    Level,
    Marks,
    Comments,
    Graph,
    Settings,
    /// Something to tell you, briefly: a save that failed.
    Toast(String),
    /// A draft or a note was deleted, and `undo_delete` would bring it back: what to call it.
    Deleted(&'static str),
    /// Open another PR, by its link: a layer of the stack.
    OpenPr(String),
    /// A release of Bobby newer than this one came out.
    Release,
    /// Claude's tree came ready while the static one is shown.
    ClaudeReady,
    /// Claude finished answering a question (its id), or failed to.
    Answered(String),
    /// Claude's review moved on: started, a step, done, or its findings changed.
    Agent,
    /// The PR moved on (new commits, another base) or stopped having moved on.
    Update,
    /// Take the tour: its callouts, from the first.
    Tour,
    /// Show what's new: the piece of news the chip offers.
    News,
    /// Show a language server's card again (its id): you looked again and it's still not there.
    ServerCard(String),
}

/// A placement and the core it's in.
pub struct Placed {
    pub pl: GPlacement,
    /// Its core's place among the cores.
    pub ci: usize,
}

#[derive(Default)]
pub struct Index {
    placed: Vec<Placed>,
    by_id: HashMap<String, usize>,
    nodes: HashMap<String, usize>,
    hunks: HashMap<String, usize>,
    /// The placements the three switches leave in.
    shown: HashSet<String>,
    /// The review in order: the shown placements, then `LOW` when there is low-signal code, then `DONE`.
    pub walk: Vec<String>,
    walk_pos: HashMap<String, usize>,
}

pub struct Progress3 {
    pub done: usize,
    pub total: usize,
    pub mins: usize,
}

/// GitHub's Viewed boxes and what Bobby last saw of them.
struct GhViewed {
    /// Each file's box as GitHub has it: VIEWED, UNVIEWED or DISMISSED (viewed, but changed since); kept up to date
    /// with what Bobby sends.
    github: HashMap<String, String>,
    /// Whether each file GitHub lists, and Bobby shows pages of, was viewed here when last looked.
    known: HashMap<String, bool>,
    /// A failed update has been said this visit.
    told: bool,
}

pub struct Review {
    pub id: String,
    pub client: Client,
    pub graph: Arc<Graph>,
    pub state: ReviewState,
    pub settings: Value,
    pub me: Option<Me>,
    pub caps: Caps,
    pub ix: Index,
    /// A placement's id, or `LOW` or `DONE`.
    pub focus: String,
    /// 0 overview · 1 core · 2 page.
    pub level: u8,
    pub view: String,
    pub update: Option<Update>,
    /// A newer Bobby, when one is out.
    pub release: Option<Release>,
    /// Claude organising the PR: "pending", "done", "failed" or "off"; and whether its tree is ready.
    pub llm: String,
    pub claude_ready: bool,
    /// Your questions to Claude on this head, as last fetched; whether they've been fetched, and whether one was
    /// being answered at the last look.
    pub asks: Vec<Ask>,
    asks_loaded: bool,
    was_asking: bool,
    /// Claude reviewing the PR, as the status last said; and its last review of this head, with the findings.
    pub agent: AgentStatus,
    pub agent_review: Option<AgentReview>,
    /// The failure the pill last said, once you've opened the review dialog: it's said.
    pub agent_error_seen: Option<String>,
    /// The whole PR's commits, oldest first, once read.
    pub commits: Vec<PrCommit>,
    /// What's new since your last review on GitHub, if there's any.
    pub since: Option<Since>,
    /// The other reviews you've opened, for the palette.
    pub recents: Vec<Recent>,
    /// GitHub's Viewed boxes, once read: none on a local or one-commit review, or till they're in.
    viewed: Option<GhViewed>,
    /// The status poll last went unanswered: said once.
    lost: bool,
    /// The language servers, as the server last said they stand.
    pub servers: Vec<Value>,
    /// The language servers' definitions, read once a server finishes after the graph was: they stand in for the
    /// graph's own until the next graph.
    definitions: Option<Arc<HashMap<String, Vec<crate::api::Definition>>>>,
    /// What the pointer is on in the code: every viewer reads it, to light up the same symbol.
    pub pointed: gpui_kit::Entity<Pointed>,
    /// The PRs this one sits on and the ones built on it, bottom first, with `at` its place: none when it's alone.
    pub stack: Option<Value>,
    /// What the stack's other PRs do with this one's code (`/api/stack/context`): `below` and `above`, by node.
    pub stack_ctx: Option<Value>,
    discussion_at: f64,
    saving_position: usize,
    /// What was last deleted, for undoing it.
    deleted: Option<Value>,
    /// Where you were when you last left this review, if it's still in the walk.
    pub resume: Option<String>,
    /// Whether the review opened at an entry point (rather than where you left off, or the first page).
    pub at_entry: bool,
    /// The focus last moved because you clicked into that code: it's already in front of you, so nothing scrolls
    /// to it.
    pub from_code: bool,
    /// The line a jump landed on (a note, a thread, a use of a name): marked until the focus next moves.
    pub target: Option<(String, u32)>,
    /// A file whose outdated threads Conversation is to open on: its first unresolved one, brought into view.
    pub conv_target: Option<String>,
    /// An outdated thread Conversation is to open on, by its first comment's id (`N` sends it there).
    pub conv_thread: Option<String>,
    /// The thread `N` went to, by its first comment's id (an answer's, `q:<ask id>`, from its notice), and when: it
    /// opens, and flashes for a moment.
    pub reveal_thread: Option<(String, std::time::Instant)>,
}

impl EventEmitter<Changed> for Review {}

fn test_path() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(^|/)(__tests__|__mocks__|tests?|specs?|e2e|fixtures?|testdata|test-?utils?)/|[._-](test|spec|e2e)\.[a-z0-9]+$|(^|/)test_[^/]+\.py$|_test\.(go|py|rb|exs?)$").unwrap())
}
fn generated_path() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(^|/)(__generated__|generated|gen)/|\.(generated|gen|g|pb)\.[a-z0-9]+$|_pb2(_grpc)?\.py$|(^|/)openapi[^/]*\.(json|ya?ml)$").unwrap())
}
fn generated_mark() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)@generated\b|\bDO NOT EDIT\b|\bcode generated by\b|\bauto-?generated\b|\bautomatically generated\b|^\s*(//|#|/\*+|\*)\s*generated by\b").unwrap())
}
fn comment_line() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"^\s*(//|#|/\*|\*|<!--|--|;|"""|''')"#).unwrap())
}

/// A saved setting as text, or `default`.
pub fn setting<'a>(settings: &'a Value, key: &str, default: &'a str) -> &'a str {
    settings.get(key).and_then(Value::as_str).unwrap_or(default)
}

/// What the pointer is on in the code: the symbol under it, and whether ⌘ is held (a click would inspect).
#[derive(Default, PartialEq, Clone)]
pub struct Pointed {
    pub symbol: Option<String>,
    pub held: bool,
}

impl Review {
    /// The names on a file's new lines, and where each is declared.
    pub fn definitions(&self, path: &str) -> &[crate::api::Definition] {
        self.definitions.as_deref().unwrap_or(&self.graph.definitions).get(path).map_or(&[], Vec::as_slice)
    }

    /// Reads the definitions again: a language server has finished, and its answers replace the syntax tree's.
    fn load_definitions(&mut self, cx: &mut Context<Self>) {
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let Ok(definitions) = cx.background_spawn(async move { client.review::<HashMap<String, Vec<crate::api::Definition>>>(&id, "definitions") }).await else { return };
            this.update(cx, |this, cx| {
                this.definitions = Some(Arc::new(definitions));
                this.pointed.update(cx, |_, cx| cx.notify());
            })
            .ok();
        })
        .detach();
    }

    pub fn new(id: String, client: Client, graph: Graph, session: Session, cx: &mut Context<Self>) -> Self {
        let mut review = Self {
            id,
            client,
            graph: Arc::new(graph),
            state: session.state,
            settings: session.settings,
            me: session.me,
            caps: session.caps,
            ix: Index::default(),
            focus: DONE.into(),
            level: 0,
            view: String::new(),
            update: None,
            release: None,
            llm: session.llm.clone(),
            claude_ready: false,
            asks: Vec::new(),
            asks_loaded: false,
            was_asking: false,
            agent: AgentStatus::default(),
            agent_review: None,
            agent_error_seen: None,
            commits: Vec::new(),
            since: None,
            recents: Vec::new(),
            viewed: None,
            lost: false,
            servers: session.servers,
            definitions: None,
            pointed: cx.new(|_| Pointed::default()),
            stack: None,
            stack_ctx: None,
            discussion_at: 0.,
            saving_position: 0,
            deleted: None,
            resume: None,
            at_entry: false,
            from_code: false,
            target: None,
            conv_target: None,
            conv_thread: None,
            reveal_thread: None,
        };
        review.claude_ready = review.graph.generator.tree == "claude";
        review.ix = review.index();
        review.view = review.setting("view", "diff").to_string();
        if review.view == "map" || (review.view == "conversation" && review.graph.pr.local()) {
            review.view = "diff".into();
        }
        // Start at the entry point: the core with the least around it. Else where you left off, else the first
        // page you haven't reviewed.
        let resume = review.state.last_node_id.clone().and_then(|node| review.ix.walk.iter().find(|pid| review.get(pid).is_some_and(|p| p.pl.node == node)).cloned());
        let entry = review.entry_point();
        review.resume = resume.clone();
        review.at_entry = entry.is_some();
        review.level = if entry.is_some() { 1 } else if resume.is_some() { review.state.last_level.unwrap_or(2).min(2) } else { 0 };
        review.focus = entry.or(resume).or_else(|| review.ix.walk.iter().find(|p| p.as_str() != DONE && !review.is_reviewed(p)).cloned()).unwrap_or_else(|| review.ix.walk[0].clone());
        review.poll(cx);
        review.load_asks(cx);
        review.load_agent(cx);
        review.read_github(cx);
        review
    }

    pub fn setting<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        setting(&self.settings, key, default)
    }

    // ── Index ───────────────────────────────────────────────────────────────────────────────────────────────────────

    fn index(&self) -> Index {
        let g = &self.graph;
        let mut ix = Index::default();
        for (i, node) in g.nodes.iter().enumerate() {
            ix.nodes.insert(node.id().to_string(), i);
        }
        for (i, hunk) in g.hunks.iter().enumerate() {
            ix.hunks.insert(hunk.id.clone(), i);
        }
        for (ci, core) in g.cores.iter().enumerate() {
            for band in BANDS {
                for pl in core.bands.get(&band).into_iter().flatten() {
                    ix.by_id.insert(pl.id.clone(), ix.placed.len());
                    ix.placed.push(Placed { pl: pl.clone(), ci });
                }
            }
        }
        let hide_untouched = self.setting("untouched", "hide") == "hide";
        let hide_tests = self.setting("tests", "hide") == "hide";
        let hide_generated = self.setting("generated", "hide") == "hide";
        let mut generated: HashMap<&str, bool> = HashMap::new();
        for placed in &ix.placed {
            let Some(node) = ix.nodes.get(&placed.pl.node).map(|i| &g.nodes[*i]) else { continue };
            let path = node.path();
            let hidden = (hide_untouched && placed.pl.band.untouched())
                || (hide_tests && test_path().is_match(path))
                || (hide_generated && *generated.entry(path).or_insert_with(|| self.is_generated(path)));
            if !hidden {
                ix.shown.insert(placed.pl.id.clone());
            }
        }
        ix.walk = g.walk.iter().filter(|pid| ix.shown.contains(*pid)).cloned().collect();
        if !g.low_signal.is_empty() {
            ix.walk.push(LOW.into());
        }
        ix.walk.push(DONE.into());
        ix.walk_pos = ix.walk.iter().enumerate().map(|(i, pid)| (pid.clone(), i)).collect();
        ix
    }

    /// Generated code: by its path, or a comment in its first ten lines that says so.
    fn is_generated(&self, path: &str) -> bool {
        if generated_path().is_match(path) {
            return true;
        }
        let says = |n: u32, text: &str| n <= 10 && comment_line().is_match(text) && generated_mark().is_match(text);
        self.graph.hunks.iter().filter(|h| h.file == path).any(|h| h.lines.iter().any(|l| says(l.n.or(l.o).unwrap_or(u32::MAX), &l.s)))
            || self.graph.nodes.iter().any(|n| match n {
                GNode::Context { location, snippet, .. } if location.path == path => snippet.lines.iter().enumerate().any(|(i, text)| says(snippet.start + i as u32, text)),
                _ => false,
            })
    }

    fn reindex(&mut self, cx: &mut Context<Self>) {
        self.ix = self.index();
        if !self.ix.walk_pos.contains_key(&self.focus) {
            let core = self.ix.by_id.get(&self.focus).map(|i| self.ix.placed[*i].ci);
            self.focus = core
                .and_then(|ci| self.ix.walk.iter().find(|pid| self.get(pid).is_some_and(|p| p.ci == ci && p.pl.band == Band::Core)).cloned())
                .or_else(|| self.entry_point())
                .unwrap_or_else(|| self.ix.walk[0].clone());
        }
        cx.emit(Changed::Graph);
        cx.notify();
    }

    // ── Lookups ─────────────────────────────────────────────────────────────────────────────────────────────────────

    pub fn get(&self, pid: &str) -> Option<&Placed> {
        self.ix.by_id.get(pid).map(|i| &self.ix.placed[*i])
    }

    pub fn shown(&self, pid: &str) -> bool {
        self.ix.shown.contains(pid)
    }

    /// The placement a repeat stands for.
    pub fn canonical(&self, pid: &str) -> String {
        self.get(pid).and_then(|p| p.pl.repeat_of.clone()).unwrap_or_else(|| pid.to_string())
    }

    pub fn node(&self, id: &str) -> Option<&GNode> {
        self.ix.nodes.get(id).map(|i| &self.graph.nodes[*i])
    }

    pub fn node_of(&self, pid: &str) -> Option<&GNode> {
        self.get(pid).and_then(|p| self.node(&p.pl.node))
    }

    /// A renamed file's old path, for after its name in a header.
    pub fn moved_from(&self, path: &str) -> Option<&str> {
        self.graph.files.iter().find(|f| f.path == path).filter(|f| f.status == "renamed" && !f.old_path.is_empty() && f.old_path != path).map(|f| f.old_path.as_str())
    }

    pub fn hunk(&self, id: &str) -> Option<&GHunk> {
        self.ix.hunks.get(id).map(|i| &self.graph.hunks[*i])
    }

    pub fn hunks_of(&self, pid: &str) -> Vec<&GHunk> {
        if pid == LOW {
            return self.graph.low_signal.iter().filter_map(|id| self.hunk(id)).collect();
        }
        match self.node_of(pid) {
            Some(GNode::Change { hunk_ids, .. }) => hunk_ids.iter().filter_map(|id| self.hunk(id)).collect(),
            _ => Vec::new(),
        }
    }

    /// Lines added and removed on a page.
    pub fn stat(&self, pid: &str) -> (usize, usize) {
        let mut stat = (0, 0);
        for line in self.hunks_of(pid).iter().flat_map(|h| &h.lines) {
            match line.t.as_str() {
                "+" => stat.0 += 1,
                "-" => stat.1 += 1,
                _ => {}
            }
        }
        stat
    }

    pub fn walk_pos(&self, pid: &str) -> Option<usize> {
        self.ix.walk_pos.get(pid).copied()
    }

    /// A band's shown placements in a core.
    pub fn band<'a>(&'a self, core: &'a GCore, band: Band) -> impl Iterator<Item = &'a GPlacement> {
        core.bands.get(&band).into_iter().flatten().filter(|pl| self.shown(&pl.id))
    }

    pub fn core_placements<'a>(&'a self, core: &'a GCore) -> impl Iterator<Item = &'a GPlacement> {
        BANDS.into_iter().flat_map(move |band| self.band(core, band))
    }

    /// How far each of a core's pages is from its core change, along the core's edges: 0 the core change, 1, 2…
    /// what it affects, −1, −2… what it relies on. A page no edge reaches takes its band's level.
    pub fn core_levels(&self, ci: usize) -> HashMap<String, i32> {
        let core = &self.graph.cores[ci];
        let pls: Vec<&GPlacement> = self.core_placements(core).collect();
        let band: HashMap<&str, Band> = pls.iter().map(|pl| (pl.id.as_str(), pl.band)).collect();
        let up = |b: Band| matches!(b, Band::UpChanged | Band::UpUnchanged);
        let mut levels: HashMap<String, i32> = pls.iter().filter(|pl| pl.band == Band::Core).map(|pl| (pl.id.clone(), 0)).collect();
        let edges: Vec<&GEdge> = self.edges_of(&core.id).collect();
        for _ in 0..pls.len() {
            let mut changed = false;
            for e in &edges {
                let (Some(a), Some(b)) = (band.get(e.from.as_str()), band.get(e.to.as_str())) else { continue };
                match (levels.get(&e.from).copied(), levels.get(&e.to).copied()) {
                    (Some(from), None) if !up(*b) => {
                        levels.insert(e.to.clone(), from + 1);
                        changed = true;
                    }
                    (None, Some(to)) if up(*a) => {
                        levels.insert(e.from.clone(), to - 1);
                        changed = true;
                    }
                    _ => {}
                }
            }
            if !changed {
                break;
            }
        }
        for pl in pls {
            levels.entry(pl.id.clone()).or_insert(pl.band.index() as i32 - 2);
        }
        levels
    }

    /// The core change of the previous or next core that has something to show; none past either end.
    pub fn core_over(&self, by: i32) -> Option<String> {
        let cores = self.graph.cores.len() as i32;
        let mut ci = self.get(&self.focus).map_or(if by > 0 { -1 } else { cores }, |p| p.ci as i32) + by;
        while ci >= 0 && ci < cores {
            let core = &self.graph.cores[ci as usize];
            let root = self.band(core, Band::Core).next().map(|pl| pl.id.clone()).filter(|id| self.ix.walk_pos.contains_key(id)).or_else(|| self.core_placements(core).map(|pl| pl.id.clone()).find(|id| self.ix.walk_pos.contains_key(id)));
            if root.is_some() {
                return root;
            }
            ci += by;
        }
        None
    }

    /// The walk's pages in a file.
    pub fn file_pages(&self, path: &str) -> Vec<String> {
        self.ix.walk.iter().filter(|pid| self.node_of(pid).is_some_and(|n| n.path() == path)).cloned().collect()
    }

    /// The walk's pages, without the one after the last.
    pub fn walk_pages(&self) -> impl Iterator<Item = &String> {
        self.ix.walk.iter().filter(|p| p.as_str() != DONE)
    }

    /// The walk's files, in the walk's order.
    pub fn walk_files(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        self.ix.walk.iter().filter_map(|pid| self.node_of(pid)).map(|n| n.path().to_string()).filter(|p| seen.insert(p.clone())).collect()
    }

    /// The page showing a line of a file: the first whose code holds it, else the file's first.
    pub fn pid_at(&self, path: &str, line: Option<u32>) -> Option<String> {
        let pages = self.file_pages(path);
        let holds = |pid: &String, line: u32| match self.node_of(pid) {
            Some(GNode::Context { snippet, .. }) => (snippet.start..snippet.start + snippet.lines.len() as u32).contains(&line),
            _ => self.hunks_of(pid).iter().any(|h| {
                let n = h.lines.len() as u32;
                (h.new_start..h.new_start + n).contains(&line) || (h.old_start..h.old_start + n).contains(&line)
            }),
        };
        line.and_then(|line| pages.iter().find(|pid| holds(pid, line)).cloned()).or_else(|| pages.first().cloned())
    }

    /// Edges of a core between shown placements.
    pub fn edges_of<'a>(&'a self, core: &'a str) -> impl Iterator<Item = &'a GEdge> {
        self.graph.edges.iter().filter(move |e| e.core == core && self.shown(&e.from) && self.shown(&e.to))
    }

    /// What a page relies on (edges into it) and what it affects (edges out of it).
    pub fn neighbours(&self, pid: &str) -> (Vec<&GEdge>, Vec<&GEdge>) {
        let Some(core) = self.get(pid).map(|p| self.graph.cores[p.ci].id.as_str()) else { return Default::default() };
        (self.edges_of(core).filter(|e| e.to == pid).collect(), self.edges_of(core).filter(|e| e.from == pid).collect())
    }

    // ── Marks and progress ──────────────────────────────────────────────────────────────────────────────────────────

    pub fn mark_keys(&self, pid: &str) -> Vec<String> {
        let pid = self.canonical(pid);
        match self.node_of(&pid) {
            Some(GNode::Context { location, .. }) => vec![format!("ref:{}:{}", location.path, location.line)],
            _ => self.hunks_of(&pid).iter().map(|h| h.hash.clone()).collect(),
        }
    }

    pub fn is_reviewed(&self, pid: &str) -> bool {
        let keys = self.mark_keys(pid);
        !keys.is_empty() && keys.iter().all(|k| self.state.marks.get(k).is_some_and(|m| m == "reviewed"))
    }

    pub fn is_flagged(&self, pid: &str) -> bool {
        self.mark_keys(pid).iter().any(|k| self.state.marks.get(k).is_some_and(|m| m == "flagged"))
    }

    /// How many comments and notes a file has: the discussion's, your drafts, your notes.
    pub fn talk_on(&self, path: &str) -> usize {
        self.graph.discussion.iter().filter(|c| c.path == path).count() + self.state.comments.iter().filter(|c| c.path == path).count() + self.state.notes.iter().filter(|n| n.path.as_deref() == Some(path)).count()
    }

    pub fn is_file_read(&self, path: &str) -> bool {
        let pages = self.file_pages(path);
        !pages.is_empty() && pages.iter().all(|pid| self.is_reviewed(pid))
    }

    pub fn progress(&self) -> Progress3 {
        let pages: Vec<&String> = self.ix.walk.iter().filter(|p| p.as_str() != DONE).collect();
        let done = pages.iter().filter(|p| self.is_reviewed(p)).count();
        let secs: f32 = pages.iter().filter(|p| !self.is_reviewed(p)).map(|p| self.stat(p)).map(|(a, d)| 12. + (a + d) as f32 * 1.1).sum();
        Progress3 { done, total: pages.len(), mins: (secs / 60.).round() as usize }
    }

    /// A core's pages reviewed, and its pages.
    pub fn core_progress(&self, ci: usize) -> (usize, usize) {
        let pages: Vec<&String> = self.ix.walk.iter().filter(|p| self.get(p).is_some_and(|x| x.ci == ci)).collect();
        (pages.iter().filter(|p| self.is_reviewed(p)).count(), pages.len())
    }

    /// Marks a page reviewed or flagged, or (`None`) unmarks it.
    pub fn mark(&mut self, pid: &str, mark: Option<&str>, cx: &mut Context<Self>) {
        let keys = self.mark_keys(pid);
        self.mark_all(keys, mark, cx);
    }

    /// GitHub's Viewed boxes follow the files that became viewed here, or stopped being, however their pages were
    /// marked (a page, a file, the low-signal page, a mark put back after a failed save): each box ticked or cleared
    /// unless GitHub says so already. As the web app's `viewed.js`: a file GitHub didn't list, or that Bobby shows no
    /// pages of, is left alone; "viewed, but changed since" counts as not viewed.
    fn sync_viewed(&mut self, cx: &mut Context<Self>) {
        let Some(mut viewed) = self.viewed.take() else { return };
        let mut tell: Vec<(String, bool)> = Vec::new();
        for (path, was) in viewed.known.iter_mut() {
            let now = self.is_file_read(path);
            if now == *was {
                continue;
            }
            *was = now;
            if now == (viewed.github.get(path).map(String::as_str) == Some("VIEWED")) {
                continue;
            }
            viewed.github.insert(path.clone(), if now { "VIEWED" } else { "UNVIEWED" }.into());
            tell.push((path.clone(), now));
        }
        self.viewed = Some(viewed);
        for (path, now) in tell {
            self.tell_viewed(path, now, cx);
        }
    }

    /// Ticks or clears GitHub's Viewed box for a file. A failure is said once a visit: it would repeat for every file.
    /// A screenshot run never writes to GitHub: it prints what it would have sent.
    fn tell_viewed(&mut self, path: String, viewed: bool, cx: &mut Context<Self>) {
        if crate::ui::shot() {
            eprintln!("viewed on GitHub: {path} {viewed}");
            return;
        }
        let (client, id, body) = (self.client.clone(), self.id.clone(), json!({ "path": path, "viewed": viewed }));
        cx.spawn(async move |this, cx| {
            let sent = cx.background_spawn(async move { client.send::<Value>(&id, "viewed", body) }).await;
            if let Err(error) = sent {
                this.update(cx, |this, cx| {
                    if let Some(viewed) = this.viewed.as_mut().filter(|v| !v.told) {
                        viewed.told = true;
                        let name = path.rsplit('/').next().unwrap_or(&path);
                        cx.emit(Changed::Toast(format!("Couldn't update GitHub's Viewed box for {name}: {error}")));
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Marks every page of a file viewed, or none of them.
    pub fn mark_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let on = !self.is_file_read(path);
        self.mark_file_as(path, on, cx);
    }

    fn mark_file_as(&mut self, path: &str, on: bool, cx: &mut Context<Self>) {
        let mut keys: Vec<String> = self.file_pages(path).iter().flat_map(|pid| self.mark_keys(pid)).collect();
        keys.sort();
        keys.dedup();
        self.mark_all(keys, on.then_some("reviewed"), cx);
    }

    fn mark_all(&mut self, keys: Vec<String>, mark: Option<&str>, cx: &mut Context<Self>) {
        if keys.is_empty() {
            return;
        }
        let before: Vec<(String, Option<String>)> = keys.iter().map(|k| (k.clone(), self.state.marks.get(k).cloned())).collect();
        for key in &keys {
            match mark {
                Some(mark) => self.state.marks.insert(key.clone(), mark.to_string()),
                None => self.state.marks.remove(key),
            };
        }
        cx.emit(Changed::Marks);
        cx.notify();
        self.report_progress(cx);
        self.sync_viewed(cx);
        let (client, id, body) = (self.client.clone(), self.id.clone(), json!({ "keys": keys, "mark": mark }));
        cx.spawn(async move |this, cx| {
            let sent = cx.background_spawn(async move { client.send::<Value>(&id, "mark", body) }).await;
            if let Err(error) = sent {
                this.update(cx, |this, cx| {
                    for (key, was) in before {
                        match was {
                            Some(was) => this.state.marks.insert(key, was),
                            None => this.state.marks.remove(&key),
                        };
                    }
                    cx.emit(Changed::Marks);
                    this.sync_viewed(cx);
                    cx.emit(Changed::Toast(format!("Not saved: {error}")));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// Sends a write the review doesn't wait on; a failure is said in a toast.
    pub fn post(&mut self, route: &'static str, body: Value, cx: &mut Context<Self>) {
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let sent = cx.background_spawn(async move { client.send::<Value>(&id, route, body) }).await;
            if let Err(error) = sent {
                this.update(cx, |_, cx| cx.emit(Changed::Toast(format!("Not saved: {error}")))).ok();
            }
        })
        .detach();
    }

    /// A language server's card's choice (`install`, `check` or `decline`): the servers as the answer says they now
    /// stand, and after looking again for one that's still missing, its card again.
    pub fn server_act(&mut self, act: &'static str, id: String, never: bool, cx: &mut Context<Self>) {
        let (client, review) = (self.client.clone(), self.id.clone());
        let route = match act {
            "install" => "servers/install",
            "check" => "servers/check",
            _ => "servers/decline",
        };
        let body = json!({ "id": id, "never": never });
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { client.send::<Value>(&review, route, body) }).await;
            this.update(cx, |this, cx| match answer {
                Ok(answer) => {
                    if let Some(servers) = answer.get("servers").and_then(Value::as_array) {
                        this.servers = servers.clone();
                        cx.notify();
                    }
                    if act == "check" && this.servers.iter().any(|s| s["id"] == id.as_str() && s["state"] == "missing") {
                        cx.emit(Changed::ServerCard(id));
                    }
                }
                Err(error) => cx.emit(Changed::Toast(error)),
            })
            .ok();
        })
        .detach();
    }

    fn report_progress(&mut self, cx: &mut Context<Self>) {
        let p = self.progress();
        self.post("progress", json!({ "done": p.done, "total": p.total }), cx);
    }

    // ── Focus, level, the walk ──────────────────────────────────────────────────────────────────────────────────────

    /// Claude's review, once at the start: how it stands, and its findings.
    fn load_agent(&mut self, cx: &mut Context<Self>) {
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let Ok(answer) = cx.background_spawn(async move { client.review::<Value>(&id, "agent") }).await else { return };
            this.update(cx, |this, cx| {
                this.agent = serde_json::from_value(answer.clone()).unwrap_or_default();
                let review = answer.get("review").cloned().and_then(|r| serde_json::from_value(r).ok());
                this.set_agent_review(review, cx);
            })
            .ok();
        })
        .detach();
    }

    fn set_agent_review(&mut self, review: Option<AgentReview>, cx: &mut Context<Self>) {
        self.agent_review = review;
        cx.emit(Changed::Agent);
        cx.emit(Changed::Comments);
        cx.notify();
    }

    /// Claude's findings still open, worst first, then in the walk's order.
    pub fn open_findings(&self) -> Vec<Finding> {
        let mut open: Vec<Finding> = self.agent_review.iter().flat_map(|r| &r.findings).filter(|f| f.status == "open").cloned().collect();
        let pos = |f: &Finding| self.pid_at(&f.path, Some(f.line)).and_then(|p| self.walk_pos(&p)).unwrap_or(usize::MAX);
        open.sort_by_key(|f| (f.severity_rank(), pos(f), f.line));
        open
    }

    /// Asks Claude to review the PR, about `focus` if you said.
    pub fn start_agent(&mut self, focus: String, cx: &mut Context<Self>) {
        let body = if focus.trim().is_empty() { json!({}) } else { json!({ "focus": focus.trim() }) };
        self.agent.running = true;
        self.agent.error = None;
        self.agent.step = Some("Starting".into());
        self.agent.steps = vec!["Starting".into()];
        self.agent.focus = (!focus.trim().is_empty()).then(|| focus.trim().to_string());
        cx.emit(Changed::Agent);
        cx.notify();
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let started = cx.background_spawn(async move { client.send::<Value>(&id, "agent/start", body) }).await;
            if let Err(error) = started {
                this.update(cx, |this, cx| {
                    this.agent.running = false;
                    this.agent.error = Some(error);
                    cx.emit(Changed::Agent);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn cancel_agent(&mut self, cx: &mut Context<Self>) {
        self.post("agent/cancel", json!({}), cx);
    }

    /// Adds a finding to your drafts (as it is, or as you edited it), dismisses it, or brings a dismissed one back.
    pub fn finding_act(&mut self, finding: &str, act: &'static str, body: Option<String>, undo: bool, cx: &mut Context<Self>) {
        let mut req = json!({ "id": finding, "act": act });
        if let Some(body) = body {
            req["body"] = json!(body);
        }
        let gone = finding.to_string();
        self.write("Couldn't do that", "agent/finding", req, cx, move |this, answer: FindingAnswer, cx| {
            this.agent.open = answer.review.findings.iter().filter(|f| f.status == "open").count() as u64;
            if let Some(comment) = answer.comment {
                this.state.comments.push(comment);
            }
            this.agent_review = Some(answer.review);
            if act == "dismiss" && undo {
                this.deleted = Some(json!({ "finding": gone }));
                cx.emit(Changed::Deleted("Finding dismissed"));
            }
            cx.emit(Changed::Agent);
            cx.emit(Changed::Comments);
            cx.notify();
        });
    }

    /// Your questions to Claude, once at the start.
    fn load_asks(&mut self, cx: &mut Context<Self>) {
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            if let Ok(asks) = cx.background_spawn(async move { client.review::<Asks>(&id, "asks") }).await {
                this.update(cx, |this, cx| {
                    this.was_asking = asks.asks.iter().any(|a| a.running);
                    this.set_asks(asks.asks, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    /// The questions as the server has them now: an answer that came in says so, unless you stopped it.
    fn set_asks(&mut self, asks: Vec<Ask>, cx: &mut Context<Self>) {
        let first = !self.asks_loaded;
        self.asks_loaded = true;
        if asks == self.asks {
            return;
        }
        if !first {
            for ask in &asks {
                let was_running = self.asks.iter().any(|a| a.id == ask.id && a.running);
                let stopped = ask.turns.last().and_then(|t| t.error.as_deref()) == Some("Stopped");
                if was_running && !ask.running && !stopped {
                    cx.emit(Changed::Answered(ask.id.clone()));
                }
            }
        }
        self.asks = asks;
        cx.emit(Changed::Comments);
        cx.notify();
    }

    /// Asks Claude about some lines: `start` is a range's first line.
    pub fn ask(&mut self, path: &str, side: &str, line: u32, start: Option<u32>, question: String, cx: &mut Context<Self>) {
        let mut body = json!({ "path": path, "side": side, "line": line, "question": question });
        if let Some(start) = start.filter(|s| *s < line) {
            body["startLine"] = json!(start);
        }
        self.write("Couldn't ask Claude", "ask", body, cx, |this, asked: Asked1, cx| {
            this.asks.push(asked.ask);
            this.was_asking = true;
            cx.emit(Changed::Comments);
            cx.notify();
        });
    }

    /// Asks more, under an answer.
    pub fn follow_up(&mut self, ask: &str, question: String, cx: &mut Context<Self>) {
        if question.trim().is_empty() {
            return;
        }
        self.write("Couldn't ask Claude", "ask", json!({ "id": ask, "question": question }), cx, |this, asked: Asked1, cx| {
            match this.asks.iter_mut().find(|a| a.id == asked.ask.id) {
                Some(slot) => *slot = asked.ask,
                None => this.asks.push(asked.ask),
            }
            this.was_asking = true;
            cx.emit(Changed::Comments);
            cx.notify();
        });
    }

    pub fn stop_ask(&mut self, ask: &str, cx: &mut Context<Self>) {
        self.post("ask/stop", json!({ "id": ask }), cx);
    }

    pub fn delete_ask(&mut self, ask: &str, cx: &mut Context<Self>) {
        self.asks.retain(|a| a.id != ask);
        cx.emit(Changed::Comments);
        cx.notify();
        let (client, id, route) = (self.client.clone(), self.id.clone(), format!("ask/{ask}"));
        cx.spawn(async move |this, cx| {
            if let Err(error) = cx.background_spawn(async move { client.remove(&id, &route) }).await {
                this.update(cx, |_, cx| cx.emit(Changed::Toast(format!("Not deleted: {error}")))).ok();
            }
        })
        .detach();
    }

    /// Keeps a conversation with Claude as a private note on its lines.
    pub fn ask_as_note(&mut self, ask: &str, cx: &mut Context<Self>) {
        let Some(a) = self.asks.iter().find(|a| a.id == ask) else { return };
        let body = a.turns.iter().filter_map(|t| t.a.as_ref().map(|answer| format!("**Q:** {}\n\n**Claude:** {answer}", t.q))).collect::<Vec<_>>().join("\n\n---\n\n");
        let mut note = json!({ "body": body, "path": a.path, "line": a.line, "side": a.side });
        if let Some(start) = a.start_line {
            note["startLine"] = json!(start);
            note["startSide"] = json!(a.side);
        }
        self.add_note(note, cx);
        cx.emit(Changed::Toast("Kept as a private note on these lines.".into()));
    }

    /// Whether Claude's tree is ready and not the one shown: what the top bar offers, and R switches to.
    pub fn tree_offered(&self) -> bool {
        self.claude_ready && self.graph.generator.tree != "claude"
    }

    /// Shows Claude's tree in place of the static one, on the same code.
    pub fn switch_tree(&mut self, cx: &mut Context<Self>) {
        if !self.tree_offered() {
            return;
        }
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let asked = cx.background_spawn(async move { client.graph(&id) }).await;
            this.update(cx, |this, cx| match asked {
                Ok(Asked::Ready(graph)) => {
                    this.replace_graph(*graph, cx);
                    cx.emit(Changed::Toast("Switched to Claude's tree. You're on the same code.".into()));
                }
                Ok(_) => cx.emit(Changed::Toast("Claude's tree isn't ready after all.".into())),
                Err(error) => cx.emit(Changed::Toast(format!("Couldn't switch: {error}"))),
            })
            .ok();
        })
        .detach();
    }

    /// After a refresh: the PR's new graph and your marks as they now stand, swapped in under you. The focus stays
    /// on the code it was on, if the new graph still walks it. Answers, by a toast, how it went.
    pub fn swap_refreshed(&mut self, sha: String, cx: &mut Context<Self>) {
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let (c, i) = (client.clone(), id.clone());
            let graph = cx.background_spawn(async move { c.graph(&i) }).await;
            let session = cx.background_spawn(async move { client.review::<Session>(&id, "session") }).await;
            this.update(cx, |this, cx| match (graph, session) {
                (Ok(Asked::Ready(graph)), Ok(session)) => {
                    this.state = session.state;
                    this.update = None;
                    this.replace_graph(*graph, cx);
                    cx.emit(Changed::Marks);
                    this.sync_viewed(cx);
                    cx.emit(Changed::Comments);
                    cx.emit(Changed::Update);
                    cx.emit(Changed::Toast(format!("Up to date at {sha}. What the new work changed is unreviewed; the rest keeps its marks.")));
                }
                _ => cx.emit(Changed::Toast("Refreshed, but the new graph isn't ready: open the review again from home.".into())),
            })
            .ok();
        })
        .detach();
    }

    /// For a screenshot: the static tree in place of Claude's, as if Claude had finished after the review opened.
    pub fn show_static(&mut self, cx: &mut Context<Self>) {
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            if let Ok(Asked::Ready(graph)) = cx.background_spawn(async move { client.graph_of(&id, true) }).await {
                this.update(cx, |this, cx| this.replace_graph(*graph, cx)).ok();
            }
        })
        .detach();
    }

    /// Another graph of the same PR: the focus stays on the node it was on, if the new one walks it.
    fn replace_graph(&mut self, graph: Graph, cx: &mut Context<Self>) {
        let keep = self.node_of(&self.focus).map(|n| n.id().to_string());
        self.graph = Arc::new(graph);
        self.definitions = None;
        self.ix = self.index();
        let pid = keep.and_then(|node| self.graph.cores.iter().flat_map(|c| self.core_placements(c)).find(|pl| pl.node == node && pl.repeat_of.is_none()).map(|pl| pl.id.clone()));
        self.focus = pid.filter(|p| self.ix.walk_pos.contains_key(p)).unwrap_or_else(|| self.ix.walk[0].clone());
        cx.emit(Changed::Graph);
        cx.emit(Changed::Focus);
        cx.notify();
    }

    /// The PR moved on, or the move was taken in.
    pub fn set_update(&mut self, update: Option<Update>, cx: &mut Context<Self>) {
        self.update = update;
        cx.emit(Changed::Update);
        cx.notify();
    }

    /// A release came out, or the one there was went away.
    pub fn set_release(&mut self, release: Option<Release>, cx: &mut Context<Self>) {
        let out = release.is_some();
        self.release = release;
        if out {
            cx.emit(Changed::Release);
        }
        cx.notify();
    }

    /// The focus follows a click into a page's code.
    pub fn focus_from_code(&mut self, pid: &str, cx: &mut Context<Self>) {
        self.set_focus(pid, None, cx);
        self.from_code = true;
    }

    /// Goes to the page showing a line of a file, and marks the line.
    pub fn go_to_line(&mut self, path: &str, line: Option<u32>, level: u8, cx: &mut Context<Self>) {
        if let Some(pid) = self.pid_at(path, line) {
            self.set_focus(&pid, Some(level), cx);
            self.target = line.map(|line| (path.to_string(), line));
            cx.emit(Changed::Comments);
            cx.notify();
        }
    }

    pub fn set_focus(&mut self, pid: &str, level: Option<u8>, cx: &mut Context<Self>) {
        self.from_code = false;
        self.target = None;
        let pid = self.canonical(pid);
        if !self.ix.walk_pos.contains_key(&pid) {
            return;
        }
        if let Some(level) = level.map(|l| l.min(2)).filter(|l| *l != self.level) {
            self.level = level;
            cx.emit(Changed::Level);
        }
        if pid != self.focus {
            self.focus = pid;
            cx.emit(Changed::Focus);
        }
        cx.notify();
        self.save_position(cx);
    }

    pub fn set_level(&mut self, level: u8, cx: &mut Context<Self>) {
        let level = level.min(2);
        if level != self.level {
            self.level = level;
            cx.emit(Changed::Level);
            cx.notify();
            self.save_position(cx);
        }
    }

    fn save_position(&mut self, cx: &mut Context<Self>) {
        self.saving_position += 1;
        let turn = self.saving_position;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            this.update(cx, |this, cx| {
                if this.saving_position == turn {
                    let node = this.get(&this.focus).map(|p| p.pl.node.clone()).unwrap_or_else(|| this.focus.clone());
                    this.post("position", json!({ "nodeId": node, "level": this.level }), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn step(&mut self, by: i32, cx: &mut Context<Self>) {
        let at = self.walk_pos(&self.focus).unwrap_or(0) as i32;
        let to = (at + by).clamp(0, self.ix.walk.len() as i32 - 1) as usize;
        let pid = self.ix.walk[to].clone();
        self.set_focus(&pid, None, cx);
    }

    /// To the first page of the next (or previous) core that has any; past the last, the pseudo pages.
    pub fn step_core(&mut self, by: i32, cx: &mut Context<Self>) {
        let ci = self.get(&self.focus).map(|p| p.ci as i32);
        let cores = self.graph.cores.len() as i32;
        let first_of = |ci: i32| self.ix.walk.iter().find(|pid| self.get(pid).is_some_and(|p| p.ci as i32 == ci)).cloned();
        let target = match ci {
            Some(ci) => {
                let mut next = ci + by;
                let mut found = None;
                while next >= 0 && next < cores && found.is_none() {
                    found = first_of(next);
                    next += by;
                }
                found.or_else(|| (by > 0).then(|| self.ix.walk.iter().find(|p| self.get(p).is_none()).cloned()).flatten())
            }
            // On a pseudo page: forward along the walk, back to the last core.
            None if by > 0 => self.walk_pos(&self.focus).and_then(|at| self.ix.walk.get(at + 1).cloned()),
            None => (0..cores).rev().find_map(first_of),
        };
        if let Some(pid) = target {
            self.set_focus(&pid, None, cx);
        }
    }

    pub fn next_unreviewed(&self) -> String {
        let n = self.ix.walk.len();
        let at = self.walk_pos(&self.focus).unwrap_or(0);
        (1..=n).map(|i| &self.ix.walk[(at + i) % n]).find(|pid| pid.as_str() != DONE && !self.is_reviewed(pid)).cloned().unwrap_or_else(|| DONE.into())
    }

    /// Where to start: in the core with the least around it that still has pages to review.
    pub fn entry_point(&self) -> Option<String> {
        let mut best: Option<(bool, usize, usize, String)> = None;
        for (ci, core) in self.graph.cores.iter().enumerate() {
            let pages: Vec<&String> = self.ix.walk.iter().filter(|p| self.get(p).is_some_and(|x| x.ci == ci) && !self.is_reviewed(p)).collect();
            if pages.is_empty() {
                continue;
            }
            let deps: usize = BANDS.iter().filter(|b| **b != Band::Core).map(|b| core.bands.get(b).map_or(0, Vec::len)).sum();
            let size: usize = self.core_placements(core).map(|pl| self.stat(&pl.id)).map(|(a, d)| a + d).sum();
            let page = pages
                .iter()
                .find(|p| self.get(p).is_some_and(|x| x.pl.band == Band::Core))
                .or_else(|| pages.iter().find(|p| self.node_of(p).is_some_and(GNode::is_change)))
                .unwrap_or(&pages[0]);
            let candidate = (deps == 0, deps, size, (*page).clone());
            if best.as_ref().is_none_or(|b| (candidate.0, candidate.1, candidate.2) < (b.0, b.1, b.2)) {
                best = Some(candidate);
            }
        }
        best.map(|b| b.3)
    }

    // ── Settings ────────────────────────────────────────────────────────────────────────────────────────────────────

    pub fn save_settings(&mut self, patch: Value, cx: &mut Context<Self>) {
        let reindex = ["untouched", "tests", "generated"].iter().any(|k| patch.get(k).is_some());
        if let (Some(settings), Some(patch)) = (self.settings.as_object_mut(), patch.as_object()) {
            for (key, value) in patch {
                settings.insert(key.clone(), value.clone());
            }
        } else {
            self.settings = patch.clone();
        }
        self.post("settings", patch, cx);
        cx.emit(Changed::Settings);
        if reindex {
            self.reindex(cx);
        }
        cx.notify();
    }

    /// Reads the stack (`fresh` asks GitHub again), and then what its other PRs do with this one's code: the server
    /// may answer `pending` while it works that out, so it's asked again every 3 s, at most 20 times.
    pub fn load_stack(&mut self, fresh: bool, cx: &mut Context<Self>) {
        if self.graph.pr.local() {
            return;
        }
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let (c, i) = (client.clone(), id.clone());
            let route = if fresh { "stack?fresh" } else { "stack" };
            let Ok(answer) = cx.background_spawn(async move { c.review::<Value>(&i, route) }).await else { return };
            let stacked = this
                .update(cx, |this, cx| {
                    this.stack = answer.get("stack").filter(|s| s["layers"].as_array().is_some_and(|l| l.len() > 1)).cloned();
                    cx.notify();
                    this.stack.is_some()
                })
                .unwrap_or(false);
            if !stacked {
                return;
            }
            for _ in 0..20 {
                let (c, i) = (client.clone(), id.clone());
                let Ok(ctx) = cx.background_spawn(async move { c.review::<Value>(&i, "stack/context") }).await else { return };
                if ctx.get("pending").and_then(Value::as_bool) != Some(true) {
                    this.update(cx, |this, cx| {
                        this.stack_ctx = Some(ctx);
                        cx.emit(Changed::Comments);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(3)).await;
            }
        })
        .detach();
    }

/// What the stack's other PRs do with a page's code: its note's heading, its lines, and the PRs to open.
    pub fn stack_note(&self, pid: &str) -> Option<(String, Vec<String>, Vec<u64>)> {
        let ctx = self.stack_ctx.as_ref()?;
        let node = self.get(pid).map(|p| p.pl.node.clone())?;
        let trunk = self.stack.as_ref().and_then(|s| s["trunk"].as_str()).unwrap_or("the base").to_string();
        if let Some(below) = ctx["below"].get(&node) {
            let layer = below["layer"].as_u64()?;
            let lines: Vec<u64> = below["lines"].as_array()?.iter().filter_map(Value::as_u64).collect();
            let (a, b) = (lines.iter().min()?, lines.iter().max()?);
            let which = if a == b { format!("line {a}") } else { format!("lines {a}–{b}") };
            let open = self.layer(layer).is_some_and(|l| l["state"] == "OPEN");
            let text = if open {
                format!("lower in the stack and still open: {which} of this code are that PR's, so they're under review there, not on {trunk} yet.")
            } else {
                format!("lower in the stack: {which} of this code are that PR's, already merged.")
            };
            return Some((format!("From #{layer}, {text}"), Vec::new(), vec![layer]));
        }
        let above = ctx["above"].get(&node)?.as_array()?;
        if above.is_empty() {
            return None;
        }
        let mut layers: Vec<u64> = Vec::new();
        let lines = above
            .iter()
            .map(|hit| {
                let layer = hit["layer"].as_u64().unwrap_or(0);
                if !layers.contains(&layer) {
                    layers.push(layer);
                }
                let file = hit["path"].as_str().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
                let (line, text) = (hit["line"].as_u64().unwrap_or(0), hit["text"].as_str().unwrap_or("").trim().to_string());
                match hit["kind"].as_str() {
                    Some("uses") => format!("#{layer} uses {} in {file}:{line}  {text}", hit["name"].as_str().unwrap_or("it")),
                    _ => format!("#{layer} changes this further, at {file}:{line}  {text}"),
                }
            })
            .collect();
        Some(("Later in the stack".into(), lines, layers))
    }

    /// A section's chip: `from #n`, or `#a, #b builds on this`, and what it means.
    pub fn stack_chip(&self, pid: &str) -> Option<(String, String)> {
        let ctx = self.stack_ctx.as_ref()?;
        let node = self.get(pid).map(|p| p.pl.node.clone())?;
        if let Some(below) = ctx["below"].get(&node) {
            let layer = below["layer"].as_u64()?;
            let n = below["lines"].as_array().map_or(0, Vec::len);
            return Some((format!("from #{layer}"), format!("{n} line{} of this code are #{layer}'s, lower in the stack", if n == 1 { "" } else { "s" })));
        }
        let above = ctx["above"].get(&node)?.as_array()?;
        let mut layers: Vec<String> = Vec::new();
        let mut tip: Vec<String> = Vec::new();
        for hit in above {
            let layer = format!("#{}", hit["layer"]);
            if !layers.contains(&layer) {
                layers.push(layer.clone());
            }
            let at = format!("{}:{}", hit["path"].as_str().unwrap_or(""), hit["line"]);
            tip.push(match hit["kind"].as_str() {
                Some("uses") => format!("{layer} uses {} at {at}", hit["name"].as_str().unwrap_or("it")),
                _ => format!("{layer} changes this further at {at}"),
            });
        }
        (!layers.is_empty()).then(|| (format!("{} builds on this", layers.join(", ")), tip.join("\n")))
    }

    /// The stack's layer by its number.
    pub fn layer(&self, number: u64) -> Option<&Value> {
        self.stack.as_ref()?["layers"].as_array()?.iter().find(|l| l["number"].as_u64() == Some(number))
    }

    /// A layer's link, for opening it.
    pub fn layer_url(&self, number: u64) -> String {
        self.layer(number).and_then(|l| l["url"].as_str()).map(str::to_string).unwrap_or_else(|| format!("https://github.com/{}/{}/pull/{number}", self.graph.pr.owner, self.graph.pr.repo))
    }

    pub fn set_view(&mut self, view: &str, cx: &mut Context<Self>) {
        if self.view != view {
            self.view = view.to_string();
            self.save_settings(json!({ "view": view }), cx);
        }
    }

    // ── Comments ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// Drafts that submitting posts.
    pub fn ready_drafts(&self) -> Vec<&Comment> {
        self.state.comments.iter().filter(|c| c.ready()).collect()
    }

    /// Threads nobody has resolved.
    pub fn unresolved(&self) -> usize {
        self.graph.discussion.iter().filter(|c| c.reply_to.is_none() && !c.resolved && !c.pending).count()
    }

    pub fn set_discussion(&mut self, comments: Vec<GDiscussion>, outdated: Vec<GOutdated>, cx: &mut Context<Self>) {
        let graph = Arc::make_mut(&mut self.graph);
        graph.discussion = comments;
        graph.outdated = outdated;
        cx.emit(Changed::Comments);
        cx.notify();
    }

    /// GitHub's review comments as threads, oldest first: each a root comment and its replies.
    pub fn threads(&self) -> Vec<Vec<&GDiscussion>> {
        let mut comments: Vec<&GDiscussion> = self.graph.discussion.iter().collect();
        comments.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        let ids: HashSet<&str> = comments.iter().map(|c| c.id.as_str()).collect();
        let mut threads: Vec<Vec<&GDiscussion>> = Vec::new();
        let mut at: HashMap<&str, usize> = HashMap::new();
        for c in comments {
            let root = c.reply_to.as_deref().filter(|r| ids.contains(r)).unwrap_or(&c.id);
            match at.get(root) {
                Some(i) => threads[*i].push(c),
                None => {
                    at.insert(root, threads.len());
                    threads.push(vec![c]);
                }
            }
        }
        threads
    }

    /// Runs a write on the background, then `then` with its answer; a failure is said as "`what`: why".
    fn write<T: serde::de::DeserializeOwned + Send + 'static>(
        &mut self,
        what: &'static str,
        route: &'static str,
        body: Value,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        self.write_or(route, body, cx, move |this, sent, cx| match sent {
            Ok(answer) => then(this, answer, cx),
            Err(error) => cx.emit(Changed::Toast(format!("{what}: {error}"))),
        });
    }

    /// As `write`, for a caller that says what went wrong itself: it's handed the answer or the error.
    fn write_or<T: serde::de::DeserializeOwned + Send + 'static>(&mut self, route: &'static str, body: Value, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Result<T, String>, &mut Context<Self>) + 'static) {
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            let sent = cx.background_spawn(async move { client.send::<T>(&id, route, body) }).await;
            this.update(cx, |this, cx| then(this, sent.map_err(|error| error.to_string()), cx)).ok();
        })
        .detach();
    }

    /// Saves a draft comment (or, with `wip`, an unfinished one) for the review you'll submit.
    pub fn add_draft(&mut self, draft: Comment, cx: &mut Context<Self>) {
        self.save_draft(draft, cx, |_, _| {});
    }

    /// As `add_draft`, and `done` hears whether it was saved: a box that wrote it opens again with it if it wasn't.
    pub fn save_draft(&mut self, draft: Comment, cx: &mut Context<Self>, done: impl FnOnce(bool, &mut gpui_kit::App) + 'static) {
        let body = serde_json::to_value(&draft).unwrap_or_default();
        self.write_or("comment", body, cx, move |this, sent: Result<Comment, String>, cx| match sent {
            Ok(saved) => {
                this.state.comments.push(saved);
                cx.emit(Changed::Comments);
                cx.notify();
                done(true, cx);
            }
            Err(error) => {
                cx.emit(Changed::Toast(format!("Not saved: {error}")));
                done(false, cx);
            }
        });
    }

    pub fn delete_draft(&mut self, draft: &str, cx: &mut Context<Self>) {
        if let Some(gone) = self.state.comments.iter().find(|c| c.id == draft) {
            let mut body = serde_json::to_value(gone).unwrap_or_default();
            body.as_object_mut().map(|o| o.remove("id"));
            self.deleted = Some(json!({ "draft": body }));
            cx.emit(Changed::Deleted("Draft deleted"));
        }
        self.drop_draft(draft, cx);
    }

    /// Deletes a draft that another has replaced (an unfinished one, finished): nothing to undo, it lives on in that.
    pub fn drop_draft(&mut self, draft: &str, cx: &mut Context<Self>) {
        self.state.comments.retain(|c| c.id != draft);
        cx.emit(Changed::Comments);
        cx.notify();
        let (client, id, route) = (self.client.clone(), self.id.clone(), format!("comment/{draft}"));
        cx.spawn(async move |this, cx| {
            if let Err(error) = cx.background_spawn(async move { client.remove(&id, &route) }).await {
                this.update(cx, |_, cx| cx.emit(Changed::Toast(format!("Not deleted: {error}")))).ok();
            }
        })
        .detach();
    }

    /// Adds a private note: on lines (path, line, side), on a file (path), or on the PR (neither).
    pub fn add_note(&mut self, note: Value, cx: &mut Context<Self>) {
        self.save_note(note, cx, |_, _| {});
    }

    /// As `add_note`, and `done` hears whether it was saved, as `save_draft`'s does.
    pub fn save_note(&mut self, note: Value, cx: &mut Context<Self>, done: impl FnOnce(bool, &mut gpui_kit::App) + 'static) {
        self.write_or("notes", note, cx, move |this, sent: Result<PrivateNote, String>, cx| match sent {
            Ok(saved) => {
                this.state.notes.push(saved);
                cx.emit(Changed::Comments);
                cx.notify();
                done(true, cx);
            }
            Err(error) => {
                cx.emit(Changed::Toast(format!("Not saved: {error}")));
                done(false, cx);
            }
        });
    }

    pub fn delete_note(&mut self, note: &str, cx: &mut Context<Self>) {
        if let Some(gone) = self.state.notes.iter().find(|n| n.id == note) {
            self.deleted = Some(json!({ "note": { "body": gone.body, "path": gone.path, "line": gone.line, "side": gone.side, "startLine": gone.start_line } }));
            cx.emit(Changed::Deleted("Note deleted"));
        }
        self.state.notes.retain(|n| n.id != note);
        cx.emit(Changed::Comments);
        cx.notify();
        let (client, id, route) = (self.client.clone(), self.id.clone(), format!("notes/{note}"));
        cx.spawn(async move |this, cx| {
            if let Err(error) = cx.background_spawn(async move { client.remove(&id, &route) }).await {
                this.update(cx, |_, cx| cx.emit(Changed::Toast(format!("Not deleted: {error}")))).ok();
            }
        })
        .detach();
    }

    /// Brings back the draft or note last deleted (as a new one: the server gives it a new id).
    pub fn undo_delete(&mut self, cx: &mut Context<Self>) {
        let Some(deleted) = self.deleted.take() else { return };
        if let Some(draft) = deleted.get("draft").and_then(|d| serde_json::from_value::<Comment>(d.clone()).ok()) {
            self.add_draft(draft, cx);
        } else if let Some(finding) = deleted.get("finding").and_then(Value::as_str) {
            self.finding_act(finding, "restore", None, false, cx);
        } else if let Some(note) = deleted.get("note") {
            let mut note = note.clone();
            note.as_object_mut().map(|o| o.retain(|_, v| !v.is_null()));
            self.add_note(note, cx);
        }
    }

    /// Edits a comment of yours that's already on GitHub.
    /// `done` hears `None` once it's saved, or why it wasn't: the box stays open with that, as on the web.
    pub fn edit_posted(&mut self, kind: &'static str, comment: &str, body: String, cx: &mut Context<Self>, done: impl FnOnce(Option<String>, &mut gpui_kit::App) + 'static) {
        self.write_or("posted/edit", json!({ "kind": kind, "id": comment, "body": body }), cx, move |this, sent: Result<Discussion, String>, cx| match sent {
            Ok(d) => {
                this.set_discussion(d.comments, d.outdated, cx);
                done(None, cx);
            }
            Err(error) => done(Some(error), cx),
        });
    }

    /// Deletes a comment of yours from GitHub.
    pub fn delete_posted(&mut self, kind: &'static str, comment: &str, cx: &mut Context<Self>) {
        self.write("Couldn't delete it", "posted/delete", json!({ "kind": kind, "id": comment }), cx, |this, d: Discussion, cx| this.set_discussion(d.comments, d.outdated, cx));
    }

    /// Replies in a thread on GitHub, at once.
    pub fn reply(&mut self, root: &str, body: String, cx: &mut Context<Self>) {
        self.write("Couldn't post the reply", "conversation/reply", json!({ "body": body, "to": root }), cx, |this, _: Value, cx| this.reread_discussion(cx));
    }

    pub fn resolve(&mut self, thread: &str, resolved: bool, cx: &mut Context<Self>) {
        let what = if resolved { "Couldn't resolve it" } else { "Couldn't unresolve it" };
        self.write(what, "thread", json!({ "thread": thread, "resolved": resolved }), cx, |this, d: Discussion, cx| this.set_discussion(d.comments, d.outdated, cx));
    }

    /// Adds your reaction to a comment, or takes it back.
    pub fn react(&mut self, subject: String, content: String, on: bool, cx: &mut Context<Self>) {
        #[derive(serde::Deserialize)]
        struct Reacted {
            #[serde(default)]
            reactions: Vec<Reaction>,
        }
        let node = subject.clone();
        self.write("Couldn't react", "react", json!({ "subject": subject, "content": content, "on": on }), cx, move |this, r: Reacted, cx| {
            if let Some(c) = Arc::make_mut(&mut this.graph).discussion.iter_mut().find(|c| c.node.as_deref() == Some(&node)) {
                c.reactions = r.reactions;
            }
            cx.emit(Changed::Comments);
            cx.notify();
        });
    }

    pub fn reread_discussion(&mut self, cx: &mut Context<Self>) {
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| {
            if let Ok(d) = cx.background_spawn(async move { client.review::<Discussion>(&id, "discussion") }).await {
                this.update(cx, |this, cx| this.set_discussion(d.comments, d.outdated, cx)).ok();
            }
        })
        .detach();
    }

    /// After opening: the PR's commits, what's new since your review, and the files GitHub has as viewed (which
    /// count as reviewed here too).
    fn read_github(&mut self, cx: &mut Context<Self>) {
        if self.graph.pr.local() {
            return;
        }
        #[derive(serde::Deserialize)]
        struct Commits {
            #[serde(default)]
            commits: Vec<PrCommit>,
        }
        #[derive(serde::Deserialize)]
        struct SinceAnswer {
            since: Option<Since>,
        }
        #[derive(serde::Deserialize)]
        struct Viewed {
            #[serde(default)]
            files: HashMap<String, String>,
        }
        let (client, id, whole) = (self.client.clone(), self.id.clone(), self.graph.pr.commit.is_none());
        cx.spawn(async move |this, cx| {
            let c = client.clone();
            if let Ok(home) = cx.background_spawn(async move { c.home() }).await {
                this.update(cx, |this, _| this.recents = home.recents.into_iter().filter(|r| r.id != this.id).collect()).ok();
            }
            let (c, i) = (client.clone(), id.clone());
            if let Ok(answer) = cx.background_spawn(async move { c.review::<Commits>(&i, "commits") }).await {
                this.update(cx, |this, cx| {
                    this.commits = answer.commits;
                    cx.notify();
                })
                .ok();
            }
            this.update(cx, |this, cx| this.load_stack(false, cx)).ok();
            if !whole {
                return;
            }
            let (c, i) = (client.clone(), id.clone());
            if let Ok(answer) = cx.background_spawn(async move { c.review::<SinceAnswer>(&i, "since") }).await {
                this.update(cx, |this, cx| {
                    this.since = answer.since;
                    cx.notify();
                })
                .ok();
            }
            if let Ok(answer) = cx.background_spawn(async move { client.review::<Viewed>(&id, "viewed") }).await {
                this.update(cx, |this, cx| {
                    // A file ticked on GitHub is viewed here: every page of it, as Mark viewed does. Then each file
                    // GitHub lists that Bobby shows pages of is watched from where it stands.
                    let ours = |this: &Self, path: &str| !this.file_pages(path).is_empty();
                    let ticked: Vec<String> = answer.files.iter().filter(|(path, state)| state.as_str() == "VIEWED" && ours(this, path) && !this.is_file_read(path)).map(|(path, _)| path.clone()).collect();
                    for path in ticked {
                        this.mark_file_as(&path, true, cx);
                    }
                    let known = answer.files.keys().filter(|path| ours(this, path)).map(|path| (path.clone(), this.is_file_read(path))).collect();
                    this.viewed = Some(GhViewed { github: answer.files, known, told: false });
                })
                .ok();
            }
        })
        .detach();
    }

    /// The commits this review covers, as places in `commits`: all of them, one, or a range.
    pub fn span(&self) -> Option<(usize, usize)> {
        let n = self.commits.len();
        if n == 0 {
            return None;
        }
        let Some(commit) = &self.graph.pr.commit else { return Some((0, n - 1)) };
        let hi = self.commits.iter().position(|c| c.sha == commit.sha)?;
        match &commit.from {
            None => Some((hi, hi)),
            Some(from) if *from == self.commits[0].parent => Some((0, hi)),
            Some(from) => self.commits.iter().position(|c| c.sha == *from).filter(|before| *before < hi).map(|before| (before + 1, hi)),
        }
    }

    // ── Keeping current ─────────────────────────────────────────────────────────────────────────────────────────────

    /// Asks the server how the review stands every ten seconds, which also keeps the server holding it.
    fn poll(&mut self, cx: &mut Context<Self>) {
        let (client, id) = (self.client.clone(), self.id.clone());
        cx.spawn(async move |this, cx| loop {
            // Sooner while something's under way: an answer coming in, Claude organising, a language server
            // installing or loading.
            let wait = this
                .update(cx, |this, _| {
                    if this.was_asking {
                        700
                    } else if this.agent.running {
                        1500
                    } else if this.llm == "pending" || this.servers.iter().any(|s| matches!(s["state"].as_str(), Some("pending" | "installing"))) {
                        3000
                    } else {
                        10_000
                    }
                })
                .unwrap_or(10_000);
            cx.background_executor().timer(Duration::from_millis(wait)).await;
            let status = {
                let (client, id) = (client.clone(), id.clone());
                cx.background_spawn(async move { client.status(&id) }).await
            };
            // The server didn't answer: said once, until it does again.
            let status = match status {
                Ok(status) => {
                    this.update(cx, |this, _| this.lost = false).ok();
                    status
                }
                // It restarted, or let the review go while nothing asked: it opens it again, and you stay as you are,
                // with whatever you were writing. Asked once; the polls go on while it builds.
                Err(crate::api::Polled::Closed) => {
                    if this.update(cx, |this, _| !std::mem::replace(&mut this.lost, true)).unwrap_or(false) {
                        let (client, id) = (client.clone(), id.clone());
                        if let Err(error) = cx.background_spawn(async move { client.open_review(&id) }).await {
                            this.update(cx, |_, cx| cx.emit(Changed::Toast(format!("Bobby had closed this review and couldn't open it again: {error}")))).ok();
                        }
                    }
                    continue;
                }
                Err(crate::api::Polled::Building) => continue,
                Err(crate::api::Polled::Lost(error)) => {
                    this.update(cx, |this, cx| {
                        if !std::mem::replace(&mut this.lost, true) {
                            cx.emit(Changed::Toast(format!("Bobby's server isn't answering: {error}")));
                        }
                    })
                    .ok();
                    continue;
                }
            };
            // Claude's review: its findings fetched again when a review lands.
            let reload = this
                .update(cx, |this, cx| {
                    if this.agent == status.agent {
                        return false;
                    }
                    let landed = status.agent.at != this.agent.at || (status.agent.at.is_none() && this.agent_review.is_some());
                    this.agent = status.agent.clone();
                    cx.emit(Changed::Agent);
                    cx.notify();
                    landed
                })
                .unwrap_or(false);
            if reload {
                let (client, id) = (client.clone(), id.clone());
                if let Ok(answer) = cx.background_spawn(async move { client.review::<AgentAnswer>(&id, "agent") }).await {
                    this.update(cx, |this, cx| this.set_agent_review(answer.review, cx)).ok();
                }
            }
            // The questions: fetched once, then while one is being answered, and once more as it ends.
            let fetch = this.update(cx, |this, _| !this.asks_loaded || status.asking > 0 || this.was_asking).unwrap_or(false);
            if fetch {
                let (client, id) = (client.clone(), id.clone());
                if let Ok(asks) = cx.background_spawn(async move { client.review::<Asks>(&id, "asks") }).await {
                    this.update(cx, |this, cx| {
                        this.was_asking = status.asking > 0;
                        this.set_asks(asks.asks, cx)
                    })
                    .ok();
                }
            }
            let Ok(reread) = this.update(cx, |this, cx| {
                if this.update.as_ref().map(|u| &u.head_sha) != status.update.as_ref().map(|u| &u.head_sha) || this.update.is_some() != status.update.is_some() {
                    this.set_update(status.update.clone(), cx);
                }
                if this.release.as_ref().map(|r| &r.version) != status.release.as_ref().map(|r| &r.version) {
                    this.set_release(status.release.clone(), cx);
                }
                if this.llm != status.llm {
                    this.llm = status.llm.clone();
                    cx.notify();
                }
                if status.claude_ready && !this.claude_ready {
                    this.claude_ready = true;
                    cx.emit(Changed::ClaudeReady);
                    cx.notify();
                }
                if this.servers != status.servers {
                    let done = |servers: &[Value]| servers.iter().filter(|s| s["state"] == "done").count();
                    let finished = done(&status.servers) > done(&this.servers);
                    this.servers = status.servers.clone();
                    if finished {
                        this.load_definitions(cx);
                    }
                    cx.notify();
                }
                let first = this.discussion_at == 0.;
                let changed = this.discussion_at != status.discussion_at;
                this.discussion_at = status.discussion_at;
                changed && !first
            }) else {
                return;
            };
            if reread {
                let (client, id) = (client.clone(), id.clone());
                if let Ok(d) = cx.background_spawn(async move { client.review::<Discussion>(&id, "discussion") }).await {
                    this.update(cx, |this, cx| {
                        let me = this.me.as_ref().map(|m| m.login.as_str()).unwrap_or("");
                        if let Some(news) = new_comments(&this.graph.discussion, &d.comments, me) {
                            cx.emit(Changed::Toast(news));
                        }
                        this.set_discussion(d.comments, d.outdated, cx)
                    })
                    .ok();
                }
            }
        })
        .detach();
    }
}

/// Who wrote what's new in a reread of the discussion, unless it was only you: `2 new comments from ana, bo.`
fn new_comments(before: &[GDiscussion], now: &[GDiscussion], me: &str) -> Option<String> {
    let known: HashSet<&str> = before.iter().map(|c| c.id.as_str()).collect();
    let fresh: Vec<&GDiscussion> = now.iter().filter(|c| !known.contains(c.id.as_str()) && c.author != me).collect();
    let mut authors: Vec<&str> = fresh.iter().map(|c| c.author.as_str()).collect();
    authors.sort();
    authors.dedup();
    (!fresh.is_empty()).then(|| format!("{} new comment{} from {}.", fresh.len(), if fresh.len() == 1 { "" } else { "s" }, authors.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(id: &str, author: &str) -> GDiscussion {
        GDiscussion { id: id.into(), author: author.into(), ..Default::default() }
    }

    #[test]
    fn new_comments_name_their_authors_once() {
        let before = [comment("1", "ana")];
        let now = [comment("1", "ana"), comment("2", "bo"), comment("3", "ana"), comment("4", "bo")];
        assert_eq!(new_comments(&before, &now, "me").as_deref(), Some("3 new comments from ana, bo."));
        assert_eq!(new_comments(&before, &now[..2], "me").as_deref(), Some("1 new comment from bo."));
    }

    #[test]
    fn your_own_comments_and_known_ones_are_not_news() {
        let before = [comment("1", "ana")];
        assert_eq!(new_comments(&before, &[comment("1", "ana"), comment("2", "me")], "me"), None);
    }
}
