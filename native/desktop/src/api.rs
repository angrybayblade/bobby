#![allow(dead_code)] // the API is typed whole; views come to its fields one by one
//! The Bobby server's HTTP API, as this app reads it (native/WEBAPP.md §1, §2). The server is the engine; this app
//! is one of its views. Calls block: run them on the background executor.
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

// ── Home ────────────────────────────────────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct CommitRef {
    pub sha: String,
    pub from: Option<String>,
    #[serde(default)]
    pub subject: String,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub number: u64,
    #[serde(default)]
    pub title: String,
    pub author: Option<String>,
    pub url: Option<String>,
    pub commit: Option<CommitRef>,
    pub branch: Option<String>,
    pub base_ref: Option<String>,
    pub arg: Option<String>,
    pub repo_dir: Option<String>,
    #[serde(default)]
    pub opened_at: String,
    pub progress: Option<Progress>,
    #[serde(default)]
    pub drafts: u32,
    #[serde(default)]
    pub approved: bool,
    #[serde(default)]
    pub open: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Me {
    pub login: String,
    #[serde(default)]
    pub avatar: String,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Release {
    pub version: String,
    #[serde(default)]
    pub url: String,
    pub how: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Home {
    #[serde(default)]
    pub settings: Value,
    pub me: Option<Me>,
    pub release: Option<Release>,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub recents: Vec<Recent>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListedPr {
    pub owner: String,
    pub repo: String,
    pub number: u64,
    pub title: String,
    #[serde(default)]
    pub author: String,
    pub url: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub comments: u32,
    #[serde(default)]
    pub approved: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct PrLists {
    #[serde(default)]
    pub review: Vec<ListedPr>,
    #[serde(default)]
    pub mine: Vec<ListedPr>,
    #[serde(default)]
    pub all: Vec<ListedPr>,
    pub error: Option<String>,
    #[serde(default)]
    pub stale: bool,
}

// ── Review graph (SPEC.md) ──────────────────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Pr {
    #[serde(default)]
    pub provider: String,
    pub branch: Option<String>,
    pub base_ref: Option<String>,
    pub owner: String,
    pub repo: String,
    #[serde(default)]
    pub number: u64,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub base_sha: String,
    #[serde(default)]
    pub head_sha: String,
    pub commit: Option<CommitRef>,
    pub onto: Option<u64>,
}

impl Pr {
    pub fn local(&self) -> bool {
        self.provider == "local"
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GFile {
    pub path: String,
    #[serde(default)]
    pub old_path: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub binary: bool,
    #[serde(default)]
    pub additions: u32,
    #[serde(default)]
    pub deletions: u32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct DiffLine {
    pub t: String,
    pub o: Option<u32>,
    pub n: Option<u32>,
    pub s: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GHunk {
    pub id: String,
    pub file: String,
    #[serde(default)]
    pub header: String,
    #[serde(default)]
    pub old_start: u32,
    #[serde(default)]
    pub new_start: u32,
    pub hash: String,
    pub lines: Vec<DiffLine>,
    pub low_signal: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Location {
    pub path: String,
    pub line: u32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Snippet {
    pub start: u32,
    pub lines: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GNode {
    #[serde(rename_all = "camelCase")]
    Change { id: String, name: String, file: String, #[serde(default)] symbols: Vec<String>, hunk_ids: Vec<String> },
    Context { id: String, name: String, #[serde(default)] symbol: String, location: Location, snippet: Snippet },
}

impl GNode {
    pub fn id(&self) -> &str {
        match self {
            GNode::Change { id, .. } | GNode::Context { id, .. } => id,
        }
    }
    pub fn path(&self) -> &str {
        match self {
            GNode::Change { file, .. } => file,
            GNode::Context { location, .. } => &location.path,
        }
    }
    pub fn is_change(&self) -> bool {
        matches!(self, GNode::Change { .. })
    }
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Band {
    UpUnchanged,
    UpChanged,
    Core,
    DownChanged,
    DownUnchanged,
}

pub const BANDS: [Band; 5] = [Band::UpUnchanged, Band::UpChanged, Band::Core, Band::DownChanged, Band::DownUnchanged];

impl Band {
    pub fn text(self) -> &'static str {
        match self {
            Band::UpUnchanged => "Relies on · untouched",
            Band::UpChanged => "Relies on · changed",
            Band::Core => "Core change",
            Band::DownChanged => "Affects · changed",
            Band::DownUnchanged => "Affects · untouched",
        }
    }
    /// The short label a file viewer's header wears.
    pub fn label(self) -> &'static str {
        match self {
            Band::UpUnchanged => "relies on · untouched",
            Band::UpChanged => "relies on · changed",
            Band::Core => "core",
            Band::DownChanged => "affects · changed",
            Band::DownUnchanged => "affects · untouched",
        }
    }
    pub fn untouched(self) -> bool {
        matches!(self, Band::UpUnchanged | Band::DownUnchanged)
    }
    pub fn up(self) -> bool {
        matches!(self, Band::UpUnchanged | Band::UpChanged)
    }
    pub fn index(self) -> usize {
        BANDS.iter().position(|b| *b == self).unwrap_or(2)
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GPlacement {
    pub id: String,
    pub node: String,
    pub band: Band,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub why: String,
    pub risk: Option<String>,
    pub repeat_of: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct GCore {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub summary: String,
    pub hook: Option<String>,
    pub bands: HashMap<Band, Vec<GPlacement>>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct GEdge {
    pub core: String,
    pub from: String,
    pub to: String,
    pub label: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Reaction {
    pub content: String,
    pub count: u32,
    #[serde(default)]
    pub mine: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct GDiscussion {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub line: u32,
    #[serde(default)]
    pub side: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub body: String,
    /// GitHub's own rendering of the body, when it gave one.
    #[serde(default)]
    pub html: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub created_at: String,
    pub reply_to: Option<String>,
    pub start_line: Option<u32>,
    pub start_side: Option<String>,
    pub avatar: Option<String>,
    #[serde(default)]
    pub resolved: bool,
    pub thread: Option<String>,
    pub node: Option<String>,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    #[serde(default)]
    pub pending: bool,
    #[serde(default)]
    pub file: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct GOutdated {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub comments: u32,
    #[serde(default)]
    pub resolved: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct PendingReview {
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub comments: u32,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Graph {
    pub pr: Pr,
    #[serde(default)]
    pub intent: String,
    #[serde(default)]
    pub files: Vec<GFile>,
    #[serde(default)]
    pub hunks: Vec<GHunk>,
    #[serde(default)]
    pub nodes: Vec<GNode>,
    #[serde(default)]
    pub cores: Vec<GCore>,
    #[serde(default)]
    pub edges: Vec<GEdge>,
    #[serde(default)]
    pub walk: Vec<String>,
    #[serde(default)]
    pub low_signal: Vec<String>,
    #[serde(default)]
    pub discussion: Vec<GDiscussion>,
    #[serde(default)]
    pub outdated: Vec<GOutdated>,
    pub pending: Option<PendingReview>,
    #[serde(default)]
    pub generator: Generator,
    /// The names on each file's new lines and where each is declared: from imports and the syntax tree, or the
    /// language servers' answers once they have them.
    #[serde(default)]
    pub definitions: std::collections::HashMap<String, Vec<Definition>>,
}

/// A name on a line (`col` and `len` in UTF-16 units, as the server counts) and where it's declared.
#[derive(Deserialize, Clone, Debug)]
pub struct Definition {
    pub line: u32,
    pub col: usize,
    pub len: usize,
    #[serde(default)]
    pub name: String,
    pub to: Option<Location>,
    pub ext: Option<String>,
    /// How it was found: "lsp" (a language server) or "syntax" (imports and the syntax tree); syntax when unsaid.
    #[serde(default)]
    pub via: Option<String>,
}

impl Definition {
    /// What tells one symbol from another of the same name: where it's declared, or the package it's from. None
    /// for a name nothing places: it's never guessed at.
    pub fn symbol(&self) -> Option<String> {
        match (&self.to, &self.ext) {
            (Some(to), _) => Some(format!("{}:{}:{}", to.path, to.line, self.name)),
            (None, Some(ext)) => Some(format!("{ext}:{}", self.name)),
            _ => None,
        }
    }
}

/// A question to Claude about some lines, with its answers: the last turn's is on its way while `running`, with what
/// Claude is doing (`step`) and the answer so far (`partial`).
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub side: String,
    pub line: u32,
    pub start_line: Option<u32>,
    #[serde(default)]
    pub turns: Vec<AskTurn>,
    #[serde(default)]
    pub running: bool,
    pub step: Option<String>,
    pub partial: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct AskTurn {
    #[serde(default)]
    pub q: String,
    pub a: Option<String>,
    pub error: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Asks {
    #[serde(default)]
    pub asks: Vec<Ask>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Asked1 {
    pub ask: Ask,
}

/// Claude reviewing the PR, as the status says: what it's doing while it runs, how it ended, and the last review's
/// time and its findings still open.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct AgentStatus {
    #[serde(default)]
    pub running: bool,
    pub step: Option<String>,
    #[serde(default)]
    pub steps: Vec<String>,
    pub focus: Option<String>,
    pub error: Option<String>,
    pub at: Option<String>,
    #[serde(default)]
    pub open: u64,
}

/// Claude's review of this head: a summary, and findings to add to your review or dismiss.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct AgentReview {
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub findings: Vec<Finding>,
    pub focus: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub side: String,
    pub line: u32,
    pub start_line: Option<u32>,
    /// "bug", "risk", "question" or "nit".
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// "open", "drafted" or "dismissed".
    #[serde(default)]
    pub status: String,
}

impl Finding {
    pub fn severity_name(&self) -> &str {
        match self.severity.as_str() {
            "bug" => "Bug",
            "risk" => "Risk",
            "question" => "Question",
            "nit" => "Nit",
            other => other,
        }
    }
    pub fn severity_rank(&self) -> u8 {
        match self.severity.as_str() {
            "bug" => 0,
            "risk" => 1,
            "question" => 2,
            _ => 3,
        }
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct AgentAnswer {
    pub review: Option<AgentReview>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct FindingAnswer {
    pub review: AgentReview,
    pub comment: Option<Comment>,
}

/// What made the graph: `tree` is "claude" when Claude organised it, else "static".
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Generator {
    #[serde(default)]
    pub tree: String,
}

// ── Review state ────────────────────────────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub path: String,
    pub line: u32,
    pub side: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_side: Option<String>,
    pub body: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wip: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default)]
    pub in_diff: bool,
}

impl Comment {
    /// A draft that submitting the review posts: finished, and not a private note.
    pub fn ready(&self) -> bool {
        !self.wip && self.kind.as_deref() != Some("note")
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PrivateNote {
    pub id: String,
    pub body: String,
    #[serde(default)]
    pub created_at: String,
    pub path: Option<String>,
    pub line: Option<u32>,
    pub side: Option<String>,
    pub start_line: Option<u32>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReviewState {
    #[serde(default)]
    pub marks: HashMap<String, String>,
    #[serde(default)]
    pub comments: Vec<Comment>,
    #[serde(default)]
    pub notes: Vec<PrivateNote>,
    pub last_node_id: Option<String>,
    pub last_level: Option<u8>,
    pub last_seen_at: Option<String>,
    pub note: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Caps {
    #[serde(default)]
    pub files: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Session {
    /// Claude organising the PR: "pending", "done", "failed" or "off".
    #[serde(default)]
    pub llm: String,
    #[serde(default)]
    pub state: ReviewState,
    #[serde(default)]
    pub settings: Value,
    pub me: Option<Me>,
    #[serde(default)]
    pub caps: Caps,
    #[serde(default)]
    pub servers: Vec<Value>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    #[serde(default)]
    pub head_sha: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub refresh: bool,
    #[serde(default)]
    pub same: bool,
    #[serde(default)]
    pub rebuilding: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    #[serde(default)]
    pub discussion_at: f64,
    #[serde(default)]
    pub llm: String,
    /// Claude's tree is built, whether or not it's the one shown.
    #[serde(default)]
    pub claude_ready: bool,
    /// How many questions to Claude are being answered.
    #[serde(default)]
    pub asking: u64,
    #[serde(default)]
    pub agent: AgentStatus,
    pub release: Option<Release>,
    pub update: Option<Update>,
    /// The language servers behind inspection: each `{ id, title, state }`.
    #[serde(default)]
    pub servers: Vec<Value>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Discussion {
    #[serde(default)]
    pub comments: Vec<GDiscussion>,
    #[serde(default)]
    pub outdated: Vec<GOutdated>,
}

// ── Conversation ────────────────────────────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Person {
    #[serde(default)]
    pub login: String,
    pub avatar: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TimelineItem {
    pub kind: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub author: Person,
    #[serde(default)]
    pub body: String,
    /// GitHub's own rendering of the body, when it gave one.
    #[serde(default)]
    pub html: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub url: String,
    pub state: Option<String>,
    pub sha: Option<String>,
    pub subject: Option<String>,
    pub node: Option<String>,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ThreadComment {
    pub id: String,
    #[serde(default)]
    pub author: Person,
    #[serde(default)]
    pub body: String,
    /// GitHub's own rendering of the body, when it gave one.
    #[serde(default)]
    pub html: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub url: String,
    pub node: Option<String>,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    #[serde(default)]
    pub path: String,
    pub line: Option<u32>,
    pub start_line: Option<u32>,
    #[serde(default)]
    pub side: String,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default)]
    pub outdated: bool,
    pub review_id: Option<String>,
    #[serde(default)]
    pub hunk: String,
    #[serde(default)]
    pub comments: Vec<ThreadComment>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Verdict {
    #[serde(default)]
    pub author: Person,
    #[serde(default)]
    pub state: String,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Check {
    #[serde(default)]
    pub name: String,
    pub workflow: Option<String>,
    #[serde(default)]
    pub status: String,
    pub url: Option<String>,
    pub description: Option<String>,
    #[serde(rename = "startedAt")]
    pub started_at: Option<String>,
    #[serde(rename = "completedAt")]
    pub completed_at: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    #[serde(default)]
    pub author: Person,
    #[serde(default)]
    pub body: String,
    /// GitHub's own rendering of the body, when it gave one.
    #[serde(default)]
    pub html: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub head: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub mergeable: String,
    pub decision: Option<String>,
    #[serde(default)]
    pub timeline: Vec<TimelineItem>,
    #[serde(default)]
    pub threads: Vec<Thread>,
    #[serde(default)]
    pub verdicts: Vec<Verdict>,
    #[serde(default)]
    pub requested: Vec<Person>,
    #[serde(default)]
    pub checks: Vec<Check>,
    pub node: Option<String>,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct PrCommit {
    pub sha: String,
    #[serde(default)]
    pub parent: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub merge: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Since {
    pub sha: String,
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub commits: u32,
    pub arg: String,
}

// ── Client ──────────────────────────────────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Building {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub elapsed: f64,
    pub error: Option<String>,
}

/// Why a review's status didn't come.
pub enum Polled {
    /// The server didn't answer, or answered with an error: what it said.
    Lost(String),
    /// It answered that it isn't holding the review.
    Closed,
    /// It's building it again.
    Building,
}

/// What asking for a review's graph can answer.
pub enum Asked {
    Ready(Box<Graph>),
    Building(Building),
    /// The server isn't holding it: ask it to open (`open_review`) first. Whether you've opened it before.
    Closed(bool),
}

/// Why opening a review failed, and what would help.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct OpenError {
    #[serde(default)]
    pub error: String,
    pub setup: Option<String>,
    pub ask: Option<String>,
}

#[derive(Clone)]
pub struct Client {
    base: String,
    agent: ureq::Agent,
}

type Response = ureq::http::Response<ureq::Body>;

impl Client {
    pub fn new(base: &str) -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(180)))
            .build();
        Self { base: base.trim_end_matches('/').to_string(), agent: config.into() }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The address of an avatar, through the server's week-long cache.
    pub fn avatar(&self, login_or_url: &str) -> String {
        format!("{}/api/avatar?u={}", self.base, encode(login_or_url))
    }

    fn get(&self, path: &str) -> Result<Response, String> {
        self.agent.get(format!("{}{path}", self.base)).call().map_err(|e| self.unreachable(e))
    }

    fn post(&self, path: &str, body: Value) -> Result<Response, String> {
        self.agent.post(format!("{}{path}", self.base)).send_json(body).map_err(|e| self.unreachable(e))
    }

    fn delete(&self, path: &str) -> Result<Response, String> {
        self.agent.delete(format!("{}{path}", self.base)).call().map_err(|e| self.unreachable(e))
    }

    fn unreachable(&self, e: ureq::Error) -> String {
        format!("Bobby isn't answering at {} ({e}). Is it still running?", self.base)
    }

    /// A route of the server itself, not of a review: GET, or POST with a body. A failure that still says how
    /// things stand (GitHub setup's) comes back as its JSON.
    pub fn global(&self, route: &str, body: Option<Value>) -> Result<Value, String> {
        let mut res = match body {
            Some(body) => self.post(&format!("/api/{route}"), body)?,
            None => self.get(&format!("/api/{route}"))?,
        };
        res.body_mut().read_json().map_err(|e| e.to_string())
    }

    pub fn home(&self) -> Result<Home, String> {
        read(self.get("/api/home")?)
    }

    pub fn pr_lists(&self, repo: &str, author: &str, q: &str, flag: &str) -> Result<PrLists, String> {
        let mut query = Vec::new();
        for (k, v) in [("repo", repo), ("author", author), ("q", q)] {
            if !v.is_empty() {
                query.push(format!("{k}={}", encode(v)));
            }
        }
        if !flag.is_empty() {
            query.push(format!("{flag}=1"));
        }
        read(self.get(&format!("/api/home/prs?{}", query.join("&")))?)
    }

    /// Opens a PR by link (`arg`), or a local branch (`repo` and `base`). Answers its id at once; it builds behind.
    pub fn open(&self, mut body: Value) -> Result<String, OpenError> {
        // A screenshot run never starts Claude: what it opens, it opens without.
        if crate::ui::shot() {
            body["noLlm"] = Value::Bool(true);
        }
        let mut res = self.post("/api/open", body).map_err(|error| OpenError { error, ..Default::default() })?;
        if res.status().is_success() {
            #[derive(Deserialize)]
            struct Id {
                id: String,
            }
            return res.body_mut().read_json::<Id>().map(|x| x.id).map_err(|e| OpenError { error: e.to_string(), ..Default::default() });
        }
        Err(res.body_mut().read_json::<OpenError>().unwrap_or_else(|_| OpenError { error: "Bobby couldn't open this review.".into(), ..Default::default() }))
    }

    /// How a review stands. `Err(Polled::Closed)`: the server isn't holding it (any more), as after it restarted.
    pub fn status(&self, id: &str) -> Result<Status, Polled> {
        let mut res = self.get(&format!("/r/{id}/api/status")).map_err(Polled::Lost)?;
        if res.status().as_u16() == 202 {
            return Err(Polled::Building);
        }
        if res.status().as_u16() == 404 {
            let answer: Value = res.body_mut().read_json().unwrap_or_default();
            if answer["closed"].as_bool() == Some(true) {
                return Err(Polled::Closed);
            }
            return Err(Polled::Lost(answer["error"].as_str().map_or_else(|| "Bobby answered 404".into(), str::to_string)));
        }
        read(res).map_err(Polled::Lost)
    }

    /// Asks the server to hold a review it knows (from recents, or a PR's id). Without Claude from a screenshot run.
    pub fn open_review(&self, id: &str) -> Result<(), String> {
        let body = if crate::ui::shot() { json!({ "noLlm": true }) } else { json!({}) };
        let mut res = self.post(&format!("/r/{id}/api/open"), body)?;
        if res.status().is_success() { Ok(()) } else { Err(error_of(&mut res)) }
    }

    pub fn graph(&self, id: &str) -> Result<Asked, String> {
        self.graph_of(id, false)
    }

    /// The review's graph: the static tree (`fixed`), else Claude's once it's ready.
    pub fn graph_of(&self, id: &str, fixed: bool) -> Result<Asked, String> {
        let mut res = self.get(&format!("/r/{id}/api/graph{}", if fixed { "?tree=static" } else { "" }))?;
        match res.status().as_u16() {
            200 => {
                let body = res.body_mut().with_config().limit(1 << 30).read_to_vec().map_err(|e| e.to_string())?;
                serde_json::from_slice(&body).map(Asked::Ready).map_err(|e| format!("Bobby's review graph didn't read: {e}"))
            }
            202 => res.body_mut().read_json().map(Asked::Building).map_err(|e| e.to_string()),
            404 => Ok(Asked::Closed(res.body_mut().read_json::<Value>().ok().and_then(|v| v.get("known").and_then(Value::as_bool)).unwrap_or(true))),
            _ => {
                let building: Building = res.body_mut().read_json().unwrap_or_default();
                Err(building.error.unwrap_or_else(|| "Bobby couldn't build this review.".into()))
            }
        }
    }

    /// A review's GET route, read as `T`.
    pub fn review<T: DeserializeOwned>(&self, id: &str, route: &str) -> Result<T, String> {
        read(self.held(id, || self.get(&format!("/r/{id}/api/{route}")))?)
    }

    /// A review's POST route. A failure the server explains (`error`) comes back as `Err`.
    pub fn send<T: DeserializeOwned>(&self, id: &str, route: &str, body: Value) -> Result<T, String> {
        read(self.held(id, || self.post(&format!("/r/{id}/api/{route}"), body.clone()))?)
    }

    /// Like `send`, for the routes whose failures still carry data (`/api/submit`): the JSON whatever the status.
    pub fn send_raw(&self, id: &str, route: &str, body: Value) -> Result<Value, String> {
        let mut res = self.held(id, || self.post(&format!("/r/{id}/api/{route}"), body.clone()))?;
        res.body_mut().read_json().map_err(|e| e.to_string())
    }

    pub fn remove(&self, id: &str, route: &str) -> Result<(), String> {
        let mut res = self.held(id, || self.delete(&format!("/r/{id}/api/{route}")))?;
        if res.status().is_success() { Ok(()) } else { Err(error_of(&mut res)) }
    }

    /// Makes a review's request, and if the server has let the review go meanwhile (it unloads one nothing has
    /// asked about for 15 minutes, and the polls that keep it held stop while the Mac sleeps or naps the app), opens
    /// it again, waits for it to build, and makes the request once more: what you asked for is answered, not refused
    /// with "No review … is open". The web's page reloads for the same reason.
    fn held(&self, id: &str, request: impl Fn() -> Result<Response, String>) -> Result<Response, String> {
        let mut res = request()?;
        if res.status().as_u16() != 404 {
            return Ok(res);
        }
        let answer: Value = res.body_mut().read_json().unwrap_or_default();
        if answer["closed"].as_bool() != Some(true) {
            return Err(answer["error"].as_str().map_or_else(|| "Bobby answered 404".into(), str::to_string));
        }
        self.open_review(id).map_err(|error| format!("Bobby had closed this review and couldn't open it again: {error}"))?;
        // Built again from the cache: seconds, as a rule. Past two minutes, the request goes on and says why it can't.
        let until = std::time::Instant::now() + Duration::from_secs(120);
        while matches!(self.status(id), Err(Polled::Building)) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(400));
        }
        request()
    }

    pub fn file(&self, id: &str, path: &str, base: bool) -> Result<Vec<String>, String> {
        #[derive(Deserialize)]
        struct Lines {
            lines: Vec<String>,
        }
        let side = if base { "&side=base" } else { "" };
        self.review::<Lines>(id, &format!("file?path={}{side}", encode(path))).map(|l| l.lines)
    }
}

fn read<T: DeserializeOwned>(mut res: Response) -> Result<T, String> {
    if !res.status().is_success() {
        return Err(error_of(&mut res));
    }
    let body = res.body_mut().with_config().limit(1 << 30).read_to_vec().map_err(|e| e.to_string())?;
    serde_json::from_slice(&body).map_err(|e| format!("Bobby's answer didn't read: {e}"))
}

fn error_of(res: &mut Response) -> String {
    let status = res.status();
    res.body_mut()
        .read_json::<Value>()
        .ok()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| format!("Bobby answered {status}"))
}

/// Percent-encodes a query value.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// How long ago an ISO time was, as the home page says it.
pub fn ago(iso: &str) -> String {
    let Some(then) = parse_iso(iso) else { return String::new() };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let s = (now - then).max(0);
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{}m ago", s / 60),
        3600..=86399 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86400),
    }
}

/// An ISO time in the local time zone, as the web's `toLocaleString()` says it in English: `12/20/2026, 2:00:00 AM`.
pub fn local_time(iso: &str) -> String {
    let Some(secs) = parse_iso(iso) else { return iso.to_string() };
    let t = secs as libc::time_t;
    // SAFETY: localtime_r only writes the `tm` it's given.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return iso.to_string();
    }
    let hour = if tm.tm_hour % 12 == 0 { 12 } else { tm.tm_hour % 12 };
    format!("{}/{}/{}, {hour}:{:02}:{:02} {}", tm.tm_mon + 1, tm.tm_mday, tm.tm_year + 1900, tm.tm_min, tm.tm_sec, if tm.tm_hour < 12 { "AM" } else { "PM" })
}

/// Seconds since 1970 of an ISO 8601 UTC time (`2026-11-24T00:25:25.418Z`).
pub fn parse_iso(iso: &str) -> Option<i64> {
    let num = |range: std::ops::Range<usize>| iso.get(range)?.parse::<i64>().ok();
    let (y, m, d, h, min, s) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
    // Days from civil (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146097 + doe - 719468) * 86400 + h * 3600 + min * 60 + s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_time_reads_as_the_web_says_it() {
        // Whatever the zone, ten in the morning UTC is still the 20th, on a 12-hour clock with seconds.
        let said = local_time("2026-12-20T10:00:00.000Z");
        let re = regex::Regex::new(r"^12/20/2026, (1[0-2]|[1-9]):[0-5]\d:00 (AM|PM)$").unwrap();
        assert!(re.is_match(&said), "{said}");
    }

    #[test]
    fn a_time_it_cannot_read_stays_as_it_was() {
        assert_eq!(local_time("soon"), "soon");
    }
}
