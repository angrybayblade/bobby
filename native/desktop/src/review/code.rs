//! The shared code page: pages of the walk as sections of one diff viewer, each under a header that says what it
//! is and why it's here (native/WEBAPP.md §5). Views differ in which pages they hand it.
use crate::api::{ago, Band, Comment, GDiscussion, GNode, PrivateNote};
use crate::model::{Changed, Review, LOW};
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::diff::{Diff, DiffAnnotation, DiffEvent, DiffFile, DiffGutterMarker, DiffHunkSeparator, DiffLinePosition, DiffLineRange, DiffMode, DiffSide, DiffState};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, IconName, Selectable as _, Sizable as _};
use serde_json::json;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// One section of the viewer: a page's code in one file.
#[derive(Clone)]
pub struct Section {
    /// The viewer's name for it: `<pid>/<path>`, so two pages of one file are two sections.
    pub key: SharedString,
    pub pid: String,
    pub path: String,
    /// Its hunks' headings, in order; none when the file is shown whole.
    pub hunks: Vec<HunkHead>,
    /// The new side's last line of its last hunk, which "more below" goes on; none when the file is shown whole.
    pub last: Option<u32>,
}

/// What heads a hunk: the line it starts at, the function it's in, what it adds and removes, and the line before
/// it in the viewer (the last of the hunk above), which its heading is drawn under; none for a section's first.
#[derive(Clone)]
pub struct HunkHead {
    line: u32,
    context: String,
    added: usize,
    removed: usize,
    after: Option<(DiffSide, u32)>,
    /// That line on the old side too, when it's one both sides have: side by side, the heading is drawn across both.
    across: Option<u32>,
    /// Its last line in the new file, and the viewer's line it ends on: what's said about the comments below it.
    end: u32,
    tail: Option<(DiffSide, u32)>,
}

/// How much of a hunk's heading a card draws: all of it, or side by side its old half (where it starts and what
/// it's in) or its new half (what it changes).
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Whole,
    Old,
    New,
}

/// What the composer writes: a draft comment, a question to Claude, or a private note.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Comment,
    Ask,
    Note,
}

/// Starters for a question, as chips: a click asks it.
const STARTERS: [&str; 4] = ["Explain what this does", "What could break here?", "Is this tested?", "Review these lines"];

/// A comment or note being written under a line.
struct Composer {
    key: SharedString,
    side: DiffSide,
    line: usize,
    /// A range's first line, when it's more than the one.
    start: Option<(DiffSide, usize)>,
    kind: Kind,
    /// The unfinished draft this continues: replaced when it's saved.
    editing: Option<String>,
    input: Entity<TextareaState>,
    _subscription: Subscription,
}

/// A reply being written in a GitHub thread.
struct Reply {
    root: String,
    input: Entity<TextareaState>,
    /// Sent, and not yet heard back: it closes when the thread comes back with it, and stays if posting failed.
    sending: bool,
    _subscription: Subscription,
}

/// Something on a line that isn't showing: its file, its line in the new file, how many comments, and whether it's
/// a note.
struct Away {
    path: String,
    line: u32,
    n: usize,
    note: bool,
}

/// A line's number in the new file: an old one (GitHub's LEFT) moved by what the hunks above it added and removed.
fn new_line(review: &Review, path: &str, side: &str, line: u32) -> u32 {
    if side != "LEFT" {
        return line;
    }
    let shift: i64 = review
        .graph
        .hunks
        .iter()
        .filter(|h| h.file == path)
        .filter_map(|h| {
            let (old, new) = h.lines.iter().fold((0i64, 0i64), |(o, n), l| (o + (l.t != "+") as i64, n + (l.t != "-") as i64));
            (h.old_start as i64 + old <= line as i64).then_some(new - old)
        })
        .sum();
    (line as i64 + shift).max(1) as u32
}

/// A renamed file's old path, after its name in a header, with what it means on hover.
pub fn moved(old: &str, gap: Rems, color: Hsla) -> Stateful<Div> {
    let tip = SharedString::from(format!("Renamed from {old}"));
    div().id("moved").min_w_0().truncate().pl(gap).text_color(color).child(format!("← {old}")).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
}

/// What an annotation under a line (or a header) draws.
#[derive(Clone)]
enum Card {
    Why(String),
    /// What the stack's other PRs do with this code: a heading, its lines, and the PRs to open.
    Stack(String, Vec<String>, Vec<u64>),
    /// `edit`: the comment of yours being edited, and its text; `confirm`: the one a second click deletes.
    Thread { comments: Vec<GDiscussion>, open: bool, reply: Option<(Entity<TextareaState>, bool)>, edit: Option<(String, Entity<TextareaState>)>, edit_error: Option<String>, edit_saving: bool, confirm: Option<String>, full: std::collections::HashSet<String> },
    /// A draft or a note, and whether it's open: folded, it's a line with its first words.
    Draft(Comment, bool),
    Note(PrivateNote, bool),
    /// `suggest`: whether a suggestion can go on these lines (new ones only, GitHub's rule), and the lines as they
    /// are now if they're loaded.
    Composer { kind: Kind, range: Option<String>, input: Entity<TextareaState>, suggest: Option<Option<String>> },
    /// Threads on lines this diff no longer has: how many, and how many of them are resolved.
    Outdated(usize, usize),
    /// Comments, drafts and notes on lines of this file that aren't showing: the file, and how many.
    Beyond(String, usize),
    /// A note on the file, being written.
    FileNote(Entity<TextareaState>),
    /// What to do with the lines you've selected: how many they are.
    Selection(usize),
    /// A hunk's heading; with the section and its file when more of the file can be shown above it.
    Hunk(HunkHead, Part, Option<(SharedString, String)>),
    /// Under a section's last hunk: more of the file below it, from this line on.
    Below(SharedString, String, u32),
    /// Comments, drafts or notes on lines near a hunk that aren't showing: "2 comments below", and the lines that
    /// open down to them; `open` when the server has the file to show them from.
    Away { key: SharedString, path: String, label: String, lines: std::ops::Range<usize>, open: bool },
    /// A question to Claude and its answers; `follow` is the box for the next question, once it's answered.
    Ask { ask: crate::api::Ask, open: bool, follow: Option<Entity<TextareaState>> },
    /// One of Claude's findings, until you add it to your review or dismiss it.
    Finding { finding: crate::api::Finding, open: bool },
}

pub struct CodePane {
    review: Entity<Review>,
    pids: Vec<String>,
    sections: Rc<HashMap<SharedString, Section>>,
    pub diff: Entity<DiffState>,
    composer: Option<Composer>,
    reply: Option<Reply>,
    /// Threads you've opened or folded yourself; the rest are open unless resolved.
    folds: HashMap<String, bool>,
    /// Files shown whole: their lines at the head commit, fetched when you ask for one.
    whole: HashMap<String, Arc<Vec<String>>>,
    /// How many more unchanged lines show around each change of a file shown whole: ten more for each `e`.
    more: usize,
    /// Asked for by "show them": once the file is in, all of it opens, down to the comments on lines outside the changes.
    reveal_all: bool,
    /// Lines to show once the file being loaded whole comes: its section, and the lines.
    reveal: Option<(SharedString, std::ops::Range<usize>)>,
    /// Inside a file's own viewer: its sections needn't each name the file.
    in_file: bool,
    /// A posted comment of yours being edited.
    editing: Option<(String, Entity<TextareaState>)>,
    edit_keys: Option<Subscription>,
    /// The comments setting as last seen: when `C` flips it, your own choices for threads and files give way.
    comments_set: String,
    /// A posted comment of yours that a second click deletes: the first asked.
    confirm: Option<String>,
    /// Why the last save of the comment being edited failed: said under its box, which stays open.
    edit_error: Option<String>,
    /// Every thread here folded, whatever the setting says.
    quiet: bool,
    /// What the composer last wrote here: a second click on a selected line opens it for the same.
    last_kind: Kind,
    /// Sections you've unfolded yourself: they stay open when the pages are laid out again.
    opened: std::collections::HashSet<SharedString>,
    /// Long comments you've opened in full.
    full: std::collections::HashSet<String>,
    /// A note being written on the file itself.
    file_note: Option<(SharedString, Entity<TextareaState>)>,
    /// Hears ⌘↵ in the file note's box.
    file_note_keys: Option<Subscription>,
    /// The box under each answered question here, for the next one: kept across redraws.
    follows: HashMap<String, (Entity<TextareaState>, Subscription)>,
    /// The line a jump last brought into view here.
    scrolled_to: Option<(String, u32)>,
    /// When the thread last gone to here was gone to: a second go at the same one scrolls again.
    revealed: Option<std::time::Instant>,
    /// An answer to centre in the body as the frames after the jump draw it, by its card's key; the frame to stop
    /// at, and the last frame measured.
    centre: Option<(String, u64, u64)>,
    /// Where this frame drew the pages' headings: the canvas reads it back.
    pub drawn: Rc<std::cell::RefCell<Drawn>>,
    /// Where the viewer was scrolled to when each page was last the one being read, as rows past the page's own
    /// heading: a page you come back to opens there, wherever the rows above it have gone since.
    pub left: HashMap<String, (i64, Pixels)>,
    /// Where this frame laid out the lines that private notes float beside: each note's card id, and its line's
    /// cell. Filled as the viewer lays its rows out, then read (and emptied) by the layer that draws the notes.
    floats: Rc<std::cell::RefCell<Vec<(SharedString, Bounds<Pixels>)>>>,
    /// Composers whose text is on its way to the server, by ticket: one that isn't saved opens again with it.
    saving: Vec<(usize, Composer)>,
    tickets: usize,
    /// A composer opened again after a failed save: its box takes the keys at the next draw.
    refocus: bool,
    /// The edit of your posted comment is being saved: its button says so.
    edit_saving: bool,
    /// Where the box you're writing in was last drawn, in the window: a composer, a file note, a thread you're
    /// replying in or editing in. And for how many frames more the canvas is asked to bring it on stage: when it
    /// opens, and as you type.
    pub box_at: Rc<std::cell::RefCell<Option<Bounds<Pixels>>>>,
    pub stage_me: Rc<std::cell::Cell<u8>>,
    _subscriptions: Vec<Subscription>,
}

/// A pane asks the canvas it's on to bring the box you're writing in on stage.
pub struct OnStage;

impl EventEmitter<OnStage> for CodePane {}

/// Where a viewer drew its pages' headings this frame, read back by the canvas: to anchor its edges at them, and to
/// tell from a scroll which page you're reading. Written as the frame is laid out, so it's read when painting.
#[derive(Default)]
pub struct Drawn {
    pub body: Bounds<Pixels>,
    /// Each heading drawn: its page's place among the pages, and where it is in the window.
    pub heads: Vec<(usize, Bounds<Pixels>)>,
    /// The page at the body's top when no heading is in sight: kept from the last frame that had one.
    top: usize,
    /// The body's size and rem when last drawn.
    drawn_at: (Size<Pixels>, Pixels),
    /// Each open thread of Claude's painted, by its card's key (`q:<id>`), and its size. Only its size: a list
    /// scrolls a cached layer without painting it again, so where it was painted isn't where it is.
    pub threads: Vec<(String, Size<Pixels>)>,
    /// Frames drawn: tells a frame drawn after a scroll from the one before it.
    frames: u64,
}

/// Further than any window reaches: where a page out of sight starts.
pub const FAR: f32 = 1e9;

impl Drawn {
    /// The rem the body was last drawn with: how much the zoom scaled it.
    pub fn rem(&self) -> Pixels {
        self.drawn_at.1
    }

    /// Notes where the body is; whether its size or rem changed since the last frame.
    fn begin(&mut self, body: Bounds<Pixels>, rem: Pixels) -> bool {
        self.body = body;
        self.heads.clear();
        self.threads.clear();
        self.frames += 1;
        let changed = self.drawn_at != (body.size, rem);
        self.drawn_at = (body.size, rem);
        changed
    }

    /// Where each of `n` pages runs down the window, from its heading to the next one's. One wholly out of sight
    /// above runs from -FAR to -FAR; below, FAR to FAR; the one you're inside with no heading in sight, -FAR to FAR.
    pub fn spans(&mut self, n: usize) -> Vec<(f32, f32)> {
        let mut heads: Vec<(usize, f32)> = self.heads.iter().map(|(i, b)| (*i, f32::from(b.top()))).collect();
        heads.sort_by_key(|h| h.0);
        heads.dedup_by_key(|h| h.0);
        if let Some(&(first, _)) = heads.first() {
            let top = f32::from(self.body.top());
            self.top = heads.iter().rev().find(|h| h.1 <= top).map_or(first.saturating_sub(1), |h| h.0);
        }
        let start = |i: usize| match heads.iter().find(|h| h.0 == i) {
            Some(h) => h.1,
            None if heads.is_empty() => if i <= self.top { -FAR } else { FAR },
            None => if i < heads[0].0 { -FAR } else { FAR },
        };
        (0..n).map(|i| (start(i), if i + 1 < n { start(i + 1) } else { FAR })).collect()
    }

    /// The page you're reading: the last whose heading is at or above a third of the way down the body.
    pub fn reading(&mut self, n: usize) -> Option<usize> {
        if self.body.size.height <= px(0.) {
            return None;
        }
        let third = f32::from(self.body.top() + self.body.size.height / 3.);
        Some(self.spans(n).iter().rposition(|s| s.0 <= third).unwrap_or(0))
    }
}

fn side_of(side: &str) -> DiffSide {
    if side == "LEFT" { DiffSide::Original } else { DiffSide::Modified }
}

fn side_name(side: DiffSide) -> &'static str {
    if side == DiffSide::Original { "LEFT" } else { "RIGHT" }
}

const REACTIONS: [(&str, &str); 8] = [("THUMBS_UP", "👍"), ("THUMBS_DOWN", "👎"), ("LAUGH", "😄"), ("HOORAY", "🎉"), ("CONFUSED", "😕"), ("HEART", "❤️"), ("ROCKET", "🚀"), ("EYES", "👀")];

pub fn glyph(band: Band, change: bool) -> &'static str {
    match (band, change) {
        (Band::Core, _) => "◆",
        (_, true) => "●",
        _ => "○",
    }
}

fn mode_of(review: &Review) -> DiffMode {
    if review.setting("diffLayout", "split") == "split" { DiffMode::Split } else { DiffMode::Unified }
}

/// A page's code as the viewer's files: one per file it touches (a page is one file's, but the low-signal page is
/// every low-signal hunk). A file in `whole` (its lines at the head commit) is shown whole, its hunks in place, so
/// the viewer can unfold the code between them.
fn files_of(review: &Review, pid: &str, whole: &HashMap<String, Arc<Vec<String>>>) -> Vec<(Section, DiffFile)> {
    let mut out = Vec::new();
    if let Some(GNode::Context { location, snippet, .. }) = review.node_of(pid) {
        let key: SharedString = format!("{pid}/{}", location.path).into();
        let section = Section { key: key.clone(), pid: pid.into(), path: location.path.clone(), hunks: Vec::new(), last: None };
        match whole.get(&location.path) {
            Some(lines) => out.push((section, DiffFile::unchanged(key, &lines.join("\n")))),
            None => out.push((section, DiffFile::excerpts(key, [(snippet.start as usize, snippet.lines.join("\n").as_str())]))),
        }
        return out;
    }
    let mut by_file: Vec<(&str, Vec<&crate::api::GHunk>)> = Vec::new();
    for hunk in review.hunks_of(pid) {
        if by_file.last().is_none_or(|(file, _)| *file != hunk.file) {
            by_file.push((&hunk.file, Vec::new()));
        }
        by_file.last_mut().unwrap().1.push(hunk);
    }
    for (file, mut hunks) in by_file {
        let key = format!("{pid}/{file}");
        let mut patch = format!("--- a/{key}\n+++ b/{key}\n");
        let push = |patch: &mut String, hunk: &crate::api::GHunk| {
            for line in &hunk.lines {
                patch.push_str(&line.t);
                patch.push_str(&line.s);
                patch.push('\n');
            }
        };
        let mut heads: Vec<HunkHead> = Vec::new();
        if !whole.contains_key(file) {
            let (mut after, mut across) = (None, None);
            for hunk in &hunks {
                let tail = hunk.lines.last().and_then(|l| if l.t == "-" { l.o.map(|o| (DiffSide::Original, o)) } else { l.n.map(|n| (DiffSide::Modified, n)) });
                heads.push(HunkHead {
                    line: if hunk.new_start > 0 { hunk.new_start } else { hunk.old_start },
                    context: hunk.header.splitn(3, "@@").nth(2).unwrap_or("").trim().to_string(),
                    added: hunk.lines.iter().filter(|l| l.t == "+").count(),
                    removed: hunk.lines.iter().filter(|l| l.t == "-").count(),
                    after,
                    across,
                    end: hunk.lines.iter().filter_map(|l| l.n).max().unwrap_or(hunk.new_start.saturating_sub(1)),
                    tail,
                });
                across = hunk.lines.last().and_then(|l| l.n.and(l.o));
                after = tail;
            }
        }
        let last = (!whole.contains_key(file)).then(|| hunks.iter().filter_map(|h| h.lines.iter().rev().find_map(|l| l.n)).max()).flatten();
        match whole.get(file) {
            // One hunk from the first line to the last: the file's own lines between the changes.
            Some(lines) => {
                hunks.sort_by_key(|h| h.new_start);
                let (mut body, mut at, mut old, mut new) = (String::new(), 1usize, 0usize, 0usize);
                for hunk in hunks {
                    while at < hunk.new_start as usize && at <= lines.len() {
                        body.push_str(&format!(" {}\n", lines[at - 1]));
                        at += 1;
                        old += 1;
                        new += 1;
                    }
                    push(&mut body, hunk);
                    for line in &hunk.lines {
                        old += (line.t != "+") as usize;
                        new += (line.t != "-") as usize;
                        at += (line.t != "-") as usize;
                    }
                }
                while at <= lines.len() {
                    body.push_str(&format!(" {}\n", lines[at - 1]));
                    at += 1;
                    old += 1;
                    new += 1;
                }
                patch.push_str(&format!("@@ -1,{old} +1,{new} @@\n{body}"));
            }
            None => {
                for hunk in hunks {
                    let (mut old, mut new) = (0, 0);
                    for line in &hunk.lines {
                        old += (line.t != "+") as u32;
                        new += (line.t != "-") as u32;
                    }
                    let context = hunk.header.splitn(3, "@@").nth(2).unwrap_or("").trim();
                    patch.push_str(&format!("@@ -{},{old} +{},{new} @@ {context}\n", hunk.old_start, hunk.new_start));
                    push(&mut patch, hunk);
                }
            }
        }
        match DiffFile::parse(&patch) {
            Ok(files) => out.extend(files.into_iter().map(|f| (Section { key: f.path().clone(), pid: pid.into(), path: file.to_string(), hunks: heads.clone(), last }, f))),
            Err(error) => eprintln!("bobby: {file} didn't read as a diff: {error:?}"),
        }
    }
    out
}

impl Card {
    /// A private note on a line, or an unfinished one: it floats beside its line rather than sitting under it.
    fn floats(&self) -> bool {
        match self {
            Card::Note(note, _) => note.line.is_some(),
            Card::Draft(draft, _) => draft.wip && draft.kind.as_deref() == Some("note"),
            _ => false,
        }
    }
}

impl CodePane {
    /// Saves an edit to a comment of yours on GitHub. The box closes once it's saved; a failed save keeps it open
    /// with what went wrong, and an empty one does nothing, as on the web.
    fn save_edit(&mut self, review: &Entity<Review>, id: String, body: String, cx: &mut Context<Self>) {
        if body.is_empty() || self.edit_saving {
            return;
        }
        self.edit_saving = true;
        cx.notify();
        let me = cx.entity().downgrade();
        review.update(cx, |r, cx| {
            r.edit_posted("review", &id.clone(), body, cx, move |failed, cx| {
                me.update(cx, |this, cx| {
                    this.edit_saving = false;
                    cx.notify();
                    if this.editing.as_ref().is_some_and(|e| e.0 == id) {
                        match failed {
                            None => {
                                this.editing = None;
                                this.edit_error = None;
                            }
                            Some(error) => this.edit_error = Some(format!("Couldn't save it: {error}")),
                        }
                        cx.notify();
                    }
                })
                .ok();
            })
        });
    }

    pub fn new(review: Entity<Review>, pids: Vec<String>, cx: &mut Context<Self>) -> Self {
        let (sections, files, mode) = Self::build(review.read(cx), &pids, &HashMap::new());
        let diff = cx.new(|cx| DiffState::new(files, cx).with_mode(mode).with_expansion_lines(12));
        let subscription = cx.subscribe(&review, |this: &mut Self, review, change: &Changed, cx| match change {
            Changed::Settings => {
                let comments = review.read(cx).setting("comments", "open").to_string();
                let was = std::mem::replace(&mut this.comments_set, comments.clone());
                if was != comments && !was.is_empty() {
                    this.folds.clear();
                    this.quiet = false;
                }
                let mode = mode_of(review.read(cx));
                this.diff.update(cx, |diff, cx| {
                    if diff.mode() != mode {
                        diff.set_mode(mode, cx);
                    }
                });
                cx.notify();
            }
            Changed::Focus | Changed::Level => this.keep_draft(cx),
            Changed::Marks => cx.notify(),
            // A save that failed: the reply you sent is still yours to send again.
            Changed::Toast(_) => {
                if let Some(reply) = this.reply.as_mut() {
                    reply.sending = false;
                }
            }
            Changed::Comments => {
                // The thread came back with your reply on it.
                if this.reply.as_ref().is_some_and(|reply| reply.sending) {
                    this.reply = None;
                }
                // A jump to a line (a thread, a finding, an answer) brings it into view here, once.
                // Going to the same thread again brings it back too.
                let target = review.read(cx).target.clone();
                let reveal = review.read(cx).reveal_thread.clone().filter(|(_, at)| at.elapsed() < std::time::Duration::from_secs(2));
                let again = reveal.as_ref().is_some_and(|(_, at)| this.revealed != Some(*at));
                if target != this.scrolled_to || again {
                    this.scrolled_to = target.clone();
                    // `N` or a notice went to a thread here: it opens, however it was folded; Claude's answer is
                    // then centred, once it's drawn.
                    if let Some((id, at)) = reveal {
                        this.revealed = Some(at);
                        this.folds.insert(id.clone(), true);
                        let frames = this.drawn.borrow().frames;
                        this.centre = id.starts_with("q:").then(|| (id, frames + 12, frames));
                    }
                    if let Some(at) = target.and_then(|(path, line)| this.place(&path, DiffSide::Modified, line, cx)) {
                        this.diff.update(cx, |diff, cx| diff.scroll_to_line(at, cx));
                    }
                }
                cx.notify()
            }
            _ => {}
        });
        // Selecting lines offers what to do with them.
        let selection = cx.subscribe(&diff, |this: &mut Self, _, event: &DiffEvent, cx| match event {
            DiffEvent::SelectionEnded(_) | DiffEvent::SelectionChanged(_) => cx.notify(),
            DiffEvent::FileExpanded(key) => {
                this.opened.insert(key.clone());
                cx.notify();
            }
            DiffEvent::FileCollapsed(key) => {
                this.opened.remove(key);
                cx.notify();
            }
            _ => {}
        });
        let pointed = cx.observe(&review.read(cx).pointed.clone(), |_, _, cx| cx.notify());
        let mut pane = Self { review, pids, sections: Rc::new(sections), diff, composer: None, reply: None, folds: HashMap::new(), whole: HashMap::new(), more: 0, reveal_all: false, reveal: None, in_file: false, editing: None, edit_keys: None, edit_error: None, file_note_keys: None, comments_set: String::new(), confirm: None, quiet: false, last_kind: Kind::Comment, opened: Default::default(), full: Default::default(), file_note: None, follows: HashMap::new(), scrolled_to: None, revealed: None, centre: None, drawn: Default::default(), left: HashMap::new(), floats: Default::default(), saving: Vec::new(), tickets: 0, refocus: false, edit_saving: false, box_at: Default::default(), stage_me: Default::default(), _subscriptions: vec![subscription, selection, pointed] };
        pane.window(cx);
        pane.fold(cx);
        // For a screenshot run: show the first page's file whole, as its header's button would.
        #[cfg(feature = "shots")]
        if std::env::var_os("BOBBY_SHOT_WHOLE").is_some() {
            let path = pane.pids.first().and_then(|pid| pane.review.read(cx).node_of(pid).map(|n| n.path().to_string()));
            if let Some(path) = path {
                pane.toggle_whole(path, cx);
            }
        }
        pane
    }

    fn build(review: &Review, pids: &[String], whole: &HashMap<String, Arc<Vec<String>>>) -> (HashMap<SharedString, Section>, Vec<DiffFile>, DiffMode) {
        let (mut sections, mut files) = (HashMap::new(), Vec::new());
        for pid in pids {
            for (section, file) in files_of(review, pid, whole) {
                sections.insert(section.key.clone(), section);
                files.push(file);
            }
        }
        (sections, files, mode_of(review))
    }

    /// For a viewer that shows one file under the file's own header. Nothing folds there.
    pub fn in_file(mut self) -> Self {
        self.in_file = true;
        self
    }

    /// What a folded section says of itself, if its page folds: untouched code, or a change that only adds or only
    /// removes. A page that both adds and removes is always open.
    fn fold_label(review: &Review, section: &Section) -> Option<String> {
        if section.pid == LOW {
            // Skim, don't read: each low-signal file starts folded, under why it's low-signal.
                        return Some(String::new());
        }
        if let Some(GNode::Context { snippet, .. }) = review.node_of(&section.pid) {
            return Some(format!("untouched · {} lines", snippet.lines.len()));
        }
        let hunks: Vec<_> = review.hunks_of(&section.pid).into_iter().filter(|h| h.file == section.path).collect();
        let count = |t: &str| hunks.iter().flat_map(|h| &h.lines).filter(|l| l.t == t).count();
        let (added, removed) = (count("+"), count("-"));
        let status = review.graph.files.iter().find(|f| f.path == section.path).map(|f| f.status.as_str()).unwrap_or("");
        match (added, removed, status) {
            (0, 0, _) => None,
            (a, 0, "added") => Some(format!("new file · +{a}")),
            (0, d, "deleted") => Some(format!("deleted file · −{d}")),
            (a, 0, _) => Some(format!("{a} line{} added", if a == 1 { "" } else { "s" })),
            (0, d, _) => Some(format!("{d} line{} removed", if d == 1 { "" } else { "s" })),
            _ => None,
        }
    }

    /// Opens each untouched page on its line ± 6, the rest a click away, 12 lines a click; each e adds 10 more.
    fn window(&mut self, cx: &mut Context<Self>) {
        let windows: Vec<(SharedString, std::ops::Range<usize>)> = {
            let review = self.review.read(cx);
            self.sections
                .values()
                .filter_map(|section| match review.node_of(&section.pid) {
                    Some(GNode::Context { location, .. }) => {
                        let around = 6 + if self.whole.contains_key(&location.path) { self.more } else { 0 };
                        let line = location.line as usize;
                        Some((section.key.clone(), line.saturating_sub(around).max(1)..line + around + 1))
                    }
                    _ => None,
                })
                .collect()
        };
        self.diff.update(cx, |diff, cx| windows.into_iter().for_each(|(key, lines)| diff.show_lines(&key, Some(lines), cx)));
    }

    /// Folds the sections that start folded, but for the ones you've opened: only low-signal files, which are there
    /// to skim. All other code starts open, and folds when you fold it.
    fn fold(&mut self, cx: &mut Context<Self>) {
        let keys: Vec<SharedString> = self.sections.values().filter(|s| s.pid == LOW && !self.opened.contains(&s.key)).map(|s| s.key.clone()).collect();
        self.diff.update(cx, |diff, cx| {
            for key in keys {
                diff.set_file_collapsed(&key, true, cx);
            }
        });
    }

    /// Opens every folded section of a page; says whether any was folded.
    pub fn unfold(&mut self, pid: &str, cx: &mut Context<Self>) -> bool {
        let keys: Vec<SharedString> = self.sections.values().filter(|s| s.pid == pid && self.diff.read(cx).is_file_collapsed(&s.key)).map(|s| s.key.clone()).collect();
        for key in &keys {
            self.opened.insert(key.clone());
        }
        self.diff.update(cx, |diff, cx| {
            for key in &keys {
                diff.set_file_collapsed(key, false, cx);
            }
        });
        !keys.is_empty()
    }

    pub fn pages(&self) -> &[String] {
        &self.pids
    }

    /// Shows other pages.
    pub fn set_pages(&mut self, pids: Vec<String>, cx: &mut Context<Self>) {
        let (sections, files, _) = Self::build(self.review.read(cx), &pids, &self.whole);
        self.keep_draft(cx);
        self.pids = pids;
        self.sections = Rc::new(sections);
        self.diff.update(cx, |diff, cx| diff.set_files(files, cx));
        self.window(cx);
        self.fold(cx);
        cx.notify();
    }

    /// Shows a file whole (its hunks in place, the code between them folded), or goes back to its hunks alone.
    fn toggle_whole(&mut self, path: String, cx: &mut Context<Self>) {
        if self.whole.remove(&path).is_some() {
            if self.whole.is_empty() {
                self.more = 0;
                self.diff.update(cx, |diff, cx| diff.set_context_lines(Some(3), cx));
            }
            let pids = self.pids.clone();
            return self.set_pages(pids, cx);
        }
        let (client, id) = {
            let r = self.review.read(cx);
            (r.client.clone(), r.id.clone())
        };
        let review = self.review.clone();
        cx.spawn(async move |this, cx| {
            let asked = path.clone();
            let lines = cx.background_spawn(async move { client.file(&id, &asked, false) }).await;
            this.update(cx, |this, cx| match lines {
                Ok(lines) => {
                    this.whole.insert(path, Arc::new(lines));
                    let pids = this.pids.clone();
                    this.set_pages(pids, cx);
                    if let Some((key, lines)) = this.reveal.take() {
                        this.diff.update(cx, |diff, cx| diff.reveal_lines(&key, DiffSide::Modified, lines, cx));
                    }
                    if std::mem::take(&mut this.reveal_all) {
                        this.diff.update(cx, |diff, cx| diff.expand_unchanged(cx));
                    }
                }
                Err(error) => review.update(cx, |_, cx| cx.emit(Changed::Toast(format!("Couldn't read {path}: {error}")))),
            })
            .ok();
        })
        .detach();
    }

    /// Opens a file down to every line of it: where the comments on lines outside its changes are.
    fn show_all(&mut self, path: String, cx: &mut Context<Self>) {
        if self.whole.contains_key(&path) {
            return self.diff.update(cx, |diff, cx| diff.expand_unchanged(cx));
        }
        self.reveal_all = true;
        self.toggle_whole(path, cx);
    }

    /// The row of a page's first heading in the viewer.
    fn head_row(&self, pid: &str, cx: &App) -> Option<usize> {
        let prefix = format!("{pid}/");
        let diff = self.diff.read(cx);
        diff.files().iter().map(|f| f.path().clone()).find(|path| path.starts_with(&prefix)).and_then(|key| diff.header_row(&key))
    }

    /// Remembers where the viewer stands as where `pid` was left.
    pub fn leave(&mut self, pid: &str, cx: &App) {
        let Some(head) = self.head_row(pid, cx) else { return };
        let (row, offset) = self.diff.read(cx).scroll_top();
        self.left.insert(pid.to_string(), (row as i64 - head as i64, offset));
    }

    /// Scrolls back to where `pid` was left; says whether it had been.
    pub fn come_back(&mut self, pid: &str, cx: &mut Context<Self>) -> bool {
        let (Some((past, offset)), Some(head)) = (self.left.get(pid).copied(), self.head_row(pid, cx)) else { return false };
        let row = (head as i64 + past).max(0) as usize;
        self.diff.update(cx, |diff, cx| diff.set_scroll_top(row, offset, cx));
        true
    }

    /// Scrolls to a page's first section.
    pub fn reveal(&mut self, pid: &str, cx: &mut Context<Self>) {
        let prefix = format!("{pid}/");
        let key = self.diff.read(cx).files().iter().map(|f| f.path().clone()).find(|path| path.starts_with(&prefix));
        if let Some(key) = key {
            self.diff.update(cx, |diff, cx| diff.scroll_to_file(&key, cx));
        }
    }

    /// The section showing a line of a file, as the viewer names the line.
    /// A new-side line's text: from the whole file when it's shown, else from the page's hunks.
    fn line_text(&self, section: &Section, line: u32, cx: &App) -> Option<String> {
        if let Some(lines) = self.whole.get(&section.path) {
            return lines.get(line.checked_sub(1)? as usize).cloned();
        }
        self.review.read(cx).hunks_of(&section.pid).into_iter().flat_map(|h| h.lines.iter()).find(|l| l.n == Some(line)).map(|l| l.s.clone())
    }

    /// A line of the new file as it is at the head, from whatever has it here: the file's hunks, the file shown
    /// whole, or the code an untouched page shows around its line. None when none of them has it.
    fn new_text(&self, section: &Section, line: u32, cx: &App) -> Option<String> {
        let review = self.review.read(cx);
        let hunk = review.graph.hunks.iter().filter(|h| h.file == section.path).flat_map(|h| &h.lines).find(|l| l.t != "-" && l.n == Some(line));
        hunk.map(|l| l.s.clone()).or_else(|| self.whole.get(&section.path)?.get(line.checked_sub(1)? as usize).cloned()).or_else(|| match review.node_of(&section.pid) {
            Some(GNode::Context { location, snippet, .. }) if location.path == section.path => snippet.lines.get(line.checked_sub(snippet.start)? as usize).cloned(),
            _ => None,
        })
    }

    fn place(&self, path: &str, side: DiffSide, line: u32, cx: &App) -> Option<DiffLinePosition> {
        let diff = self.diff.read(cx);
        self.sections.values().filter(|s| s.path == path).map(|s| DiffLinePosition::new(s.key.clone(), side, line as usize)).find(|at| diff.has_line(at))
    }

    // ── Writing ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// Opens the composer under the last of some lines: for a draft comment, or a private note.
    fn compose(&mut self, range: &DiffLineRange, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.compose_with(range, kind, String::new(), None, window, cx)
    }

    fn compose_with(&mut self, range: &DiffLineRange, kind: Kind, text: String, editing: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_draft(cx);
        self.last_kind = kind;
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 12).placeholder(placeholder(kind)).default_value(text));
        input.update(cx, |state, cx| {
            state.focus(window, cx);
            // Continuing a draft: the caret goes after what's written.
            let end = state.value().len();
            state.set_selected_range(end..end, cx);
        });
        let subscription = cx.subscribe(&input, |this: &mut Self, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { secondary: true, .. } => this.save(false, cx),
            InputEvent::Change => this.keep_on_stage(false, cx),
            _ => {}
        });
        // A line that didn't change is the same line on both sides: it's commented on as the new one, as GitHub has it.
        let (review, path) = (self.review.read(cx), self.sections.get(range.path()).map(|s| s.path.clone()).unwrap_or_default());
        let now = |side: DiffSide, line: usize| match side {
            DiffSide::Original => review.graph.hunks.iter().filter(|h| h.file == path).flat_map(|h| &h.lines).find(|l| l.t == " " && l.o == Some(line as u32)).and_then(|l| l.n).map_or((side, line), |n| (DiffSide::Modified, n as usize)),
            _ => (side, line),
        };
        let ((start_side, start_line), (side, line)) = (now(range.side(), range.start()), now(range.end_side(), range.end()));
        let start = (start_line != line || start_side != side).then_some((start_side, start_line));
        self.composer = Some(Composer { key: range.path().clone(), side, line, start, kind, editing, input, _subscription: subscription });
        self.keep_on_stage(true, cx);
        cx.notify();
    }

    /// A box for the next question under each answered one here: made when a question first shows, as boxes need a
    /// window to be made in.
    /// Where an open answer is in the window: at the foot of its line's row, which holds the line and the cards
    /// under it. `None` if it's folded, not drawn, or its row isn't laid out.
    fn answer_bounds(&self, a: &crate::api::Ask, cx: &App) -> Option<Bounds<Pixels>> {
        let key = format!("q:{}", a.id);
        let size = self.drawn.borrow().threads.iter().find(|(k, _)| *k == key).map(|(_, s)| *s).filter(|s| s.width > px(0.))?;
        let diff = self.diff.read(cx);
        let (left, line) = (diff.viewport_bounds().left(), px(18.));
        // The annotation's own padding round the card (`py_3` and a border); the line above it.
        let bottom = match diff.line_span(&self.place(&a.path, side_of(&a.side), a.line, cx)?) {
            (_, Some(end)) => end - px(13.),
            (Some(start), None) => start + line + px(13.) + size.height,
            (None, None) => return None,
        };
        Some(Bounds::new(point(left, bottom - size.height), size))
    }

    /// Whether an answer is open here and at least partly in sight; `None` when the list can't say where its row
    /// is (it hasn't measured the rows round it since they last changed: a painted card's place is no guide, as the
    /// list paints rows into a layer it moves without painting again).
    pub fn answer_in_sight(&self, a: &crate::api::Ask, cx: &App) -> Option<bool> {
        if !self.answer_open(a, cx) {
            return Some(false);
        }
        let view = self.diff.read(cx).viewport_bounds();
        self.answer_bounds(a, cx).map(|b| b.bottom() > view.top() && b.top() < view.bottom())
    }

    /// Whether an answer's thread is open here: as you left it, else as threads start out.
    pub fn answer_open(&self, a: &crate::api::Ask, cx: &App) -> bool {
        let open = !self.quiet && self.review.read(cx).setting("comments", "open") != "collapsed";
        self.folds.get(&format!("q:{}", a.id)).copied().unwrap_or(open)
    }

    /// Centres the answer a jump went to: as the web's `scrollIntoView({ block: "center" })`. One taller than the
    /// viewer comes to its top instead. The viewer's first frames lay out at a size it had before and its rows settle
    /// as they're measured: it measures again each frame for a few, and scrolls as far as is left.
    fn centre_answer(&mut self, cx: &mut Context<Self>) {
        let Some((key, until, seen)) = self.centre.clone() else { return };
        let frames = self.drawn.borrow().frames;
        if frames >= until {
            self.centre = None;
            return;
        }
        if frames != seen {
            self.centre = Some((key.clone(), until, frames));
            let ask = self.review.read(cx).asks.iter().find(|a| format!("q:{}", a.id) == key).cloned();
            let view = self.diff.read(cx).viewport_bounds();
            if let Some(card) = ask.and_then(|a| self.answer_bounds(&a, cx)).filter(|_| view.size.height > px(0.)) {
                let by = if card.size.height > view.size.height { card.top() - view.top() } else { card.center().y - view.center().y };
                if by.abs() > px(4.) {
                    self.diff.update(cx, |diff, cx| diff.scroll_by(by, cx));
                }
            }
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    fn keep_follows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.review.read(cx).asks.iter().map(|a| a.id.clone()).collect();
        self.follows.retain(|id, _| ids.contains(id));
        for id in ids {
            if self.follows.contains_key(&id) {
                continue;
            }
            let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8).placeholder("Ask a follow-up…"));
            let asked = id.clone();
            let subscription = cx.subscribe(&input, move |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { secondary: true, .. }) {
                    this.follow_up(&asked, cx);
                }
            });
            self.follows.insert(id, (input, subscription));
        }
    }

    fn follow_up(&mut self, ask: &str, cx: &mut Context<Self>) {
        let Some((input, _)) = self.follows.remove(ask) else { return };
        let question = input.read(cx).value().trim().to_string();
        self.review.update(cx, |r, cx| r.follow_up(ask, question, cx));
        cx.notify();
    }

    /// Comment from it: the composer on the question's lines, with Claude's last answer to edit into a comment.
    fn comment_from(&mut self, ask: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.review.read(cx).asks.iter().find(|a| a.id == ask).cloned() else { return };
        let Some(at) = self.place(&a.path, side_of(&a.side), a.line, cx) else { return };
        let answer = a.turns.iter().rev().find_map(|t| t.a.clone()).unwrap_or_default();
        let range = DiffLineRange::new(at.path().clone(), at.side(), a.start_line.unwrap_or(a.line) as usize, a.line as usize);
        self.compose_with(&range, Kind::Comment, answer, None, window, cx);
    }

    /// Esc, or moving on with a composer open: what's written is kept as an unfinished draft, to continue later.
    pub fn keep_draft(&mut self, cx: &mut Context<Self>) {
        if self.composer.is_some() {
            self.save(true, cx);
        }
    }

    /// Continue: an unfinished draft back in the composer, where it was.
    fn continue_draft(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.review.read(cx).state.comments.iter().find(|c| c.id == id).cloned() else { return };
        let Some(at) = self.place(&draft.path, side_of(&draft.side), draft.line, cx) else { return };
        let mut range = DiffLineRange::new(at.path().clone(), draft.start_side.as_deref().map(side_of).unwrap_or(at.side()), draft.start_line.unwrap_or(draft.line) as usize, draft.line as usize);
        if range.side() != at.side() {
            range = range.with_end_side(at.side());
        }
        self.compose_with(&range, if draft.kind.as_deref() == Some("note") { Kind::Note } else { Kind::Comment }, draft.body, Some(draft.id), window, cx);
    }

    /// Saves what the composer holds: a draft or a note, or (`unfinished`) a draft to continue later.
    fn save(&mut self, unfinished: bool, cx: &mut Context<Self>) {
        let Some(composer) = self.composer.take() else { return };
        cx.notify();
        let text = composer.input.read(cx).value().trim().to_string();
        let Some(section) = self.sections.get(&composer.key).cloned() else { return };
        // Inline on GitHub only when the lines are the diff's own: a page of unchanged code isn't.
        let in_diff = self.review.read(cx).node_of(&section.pid).is_none_or(GNode::is_change);
        let (side, start) = (side_name(composer.side), composer.start);
        // Emptied, a continued draft goes; a question is asked, or (left unasked) not kept.
        if text.is_empty() || composer.kind == Kind::Ask {
            self.review.update(cx, |review, cx| {
                if let Some(old) = &composer.editing {
                    review.delete_draft(old, cx);
                }
                if !text.is_empty() && !unfinished {
                    review.ask(&section.path, side, composer.line as u32, start.map(|s| s.1 as u32), text, cx);
                }
            });
            return;
        }
        // The box goes now, and comes back with what you wrote if the server can't keep it, as the web's does. The
        // draft it continues goes only once the new one is saved.
        self.tickets += 1;
        let ticket = self.tickets;
        let (kind, line) = (composer.kind, composer.line);
        self.saving.push((ticket, composer));
        let me = cx.weak_entity();
        let done = move |saved: bool, cx: &mut App| {
            me.update(cx, |this, cx| this.saved(ticket, saved, cx)).ok();
        };
        self.review.update(cx, |review, cx| {
            if kind == Kind::Note && !unfinished {
                let mut note = json!({ "body": text, "path": section.path, "line": line, "side": side });
                if let Some((start_side, start_line)) = start {
                    note["startLine"] = json!(start_line);
                    note["startSide"] = json!(side_name(start_side));
                }
                review.save_note(note, cx, done);
            } else {
                review.save_draft(
                    Comment {
                        path: section.path,
                        line: line as u32,
                        side: side.into(),
                        start_line: start.map(|s| s.1 as u32),
                        start_side: start.map(|s| side_name(s.0).to_string()),
                        body: text,
                        in_diff,
                        wip: unfinished,
                        kind: (unfinished && kind == Kind::Note).then(|| "note".to_string()),
                        ..Default::default()
                    },
                    cx,
                    done,
                );
            }
        });
    }

    /// The server's answer to a composer's save: the draft it continued goes, or (not saved) the box opens again with
    /// what you wrote, unless you've opened another meanwhile.
    fn saved(&mut self, ticket: usize, saved: bool, cx: &mut Context<Self>) {
        let Some(at) = self.saving.iter().position(|s| s.0 == ticket) else { return };
        let (_, composer) = self.saving.remove(at);
        if saved {
            if let Some(old) = &composer.editing {
                self.review.update(cx, |r, cx| r.drop_draft(old, cx));
            }
        } else if self.composer.is_none() {
            self.composer = Some(composer);
            self.refocus = true;
            cx.notify();
        }
    }

    fn start_reply(&mut self, root: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 10).placeholder("Reply…"));
        input.update(cx, |state, cx| state.focus(window, cx));
        let subscription = cx.subscribe(&input, |this: &mut Self, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { secondary: true, .. } => this.send_reply(cx),
            InputEvent::Change => this.keep_on_stage(false, cx),
            _ => {}
        });
        self.reply = Some(Reply { root, input, sending: false, _subscription: subscription });
        self.keep_on_stage(true, cx);
        cx.notify();
    }

    fn send_reply(&mut self, cx: &mut Context<Self>) {
        let Some(reply) = self.reply.as_mut().filter(|reply| !reply.sending) else { return };
        let (root, text) = (reply.root.clone(), reply.input.read(cx).value().trim().to_string());
        // Nothing written: the box closes. Else it stays, with what you wrote, until GitHub has it.
        if text.is_empty() {
            self.reply = None;
        } else {
            reply.sending = true;
            self.review.update(cx, |review, cx| review.reply(&root, text, cx));
        }
        cx.notify();
    }

    /// The line a key acts on when none is selected: the page's first changed line, else its own line.
    fn target(&self, pid: &str, cx: &App) -> Option<DiffLineRange> {
        let review = self.review.read(cx);
        let path = review.node_of(pid)?.path().to_string();
        let key = self.sections.values().find(|s| s.pid == pid && s.path == path)?.key.clone();
        let (side, line) = match review.node_of(pid)? {
            GNode::Context { location, .. } => (DiffSide::Modified, location.line),
            _ => review.hunks_of(pid).iter().flat_map(|h| &h.lines).find(|l| l.t != " ").map(|l| if l.t == "-" { (DiffSide::Original, l.o.unwrap_or(1)) } else { (DiffSide::Modified, l.n.unwrap_or(1)) })?,
        };
        Some(DiffLineRange::new(key, side, line as usize, line as usize))
    }

    /// `c`, `q` and `m`: a comment, a question or a note on the selected lines, else on the page's likeliest line.
    pub fn compose_on(&mut self, pid: &str, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.unfold(pid, cx);
        let range = self.diff.read(cx).selected_lines().or_else(|| self.target(pid, cx));
        if let Some(range) = range {
            self.diff.update(cx, |diff, cx| diff.scroll_to_line(DiffLinePosition::new(range.path().clone(), range.end_side(), range.end()), cx));
            self.compose(&range, kind, window, cx);
        }
    }

    /// `]` `[` and, growing the selection, `}` `{`: selects the next or previous line of the page, through every
    /// row it shows: across its hunks, and from removed lines to added ones.
    pub fn move_line(&mut self, pid: &str, by: i32, extend: bool, cx: &mut Context<Self>) {
        self.unfold(pid, cx);
        let Some(current) = self.diff.read(cx).selected_lines().or_else(|| self.target(pid, cx)) else { return };
        let fresh = self.diff.read(cx).selected_lines().is_none();
        // The page's rows in the order they're read: each hunk's lines, a removed one on the old side.
        let rows: Vec<(DiffSide, usize)> = {
            let (review, diff) = (self.review.read(cx), self.diff.read(cx));
            let whole = self.sections.get(current.path()).and_then(|s| self.whole.get(&s.path)).map(|lines| lines.len());
            let from_hunks = review.hunks_of(pid).into_iter().flat_map(|h| h.lines.iter()).filter_map(|l| if l.t == "-" { l.o.map(|o| (DiffSide::Original, o as usize)) } else { l.n.map(|n| (DiffSide::Modified, n as usize)) });
            let mut rows: Vec<(DiffSide, usize)> = match whole {
                // Shown whole, the new file's lines are the rows, with each removed line where its hunk has it.
                Some(n) => {
                    let mut all: Vec<(DiffSide, usize)> = (1..=n).map(|line| (DiffSide::Modified, line)).collect();
                    let mut after = 0;
                    for (side, line) in from_hunks {
                        if side == DiffSide::Modified {
                            after = all.iter().position(|row| *row == (side, line)).map_or(after, |at| at + 1);
                        } else {
                            all.insert(after.min(all.len()), (side, line));
                            after += 1;
                        }
                    }
                    all
                }
                None => from_hunks.collect(),
            };
            rows.retain(|(side, line)| diff.has_line(&DiffLinePosition::new(current.path().clone(), *side, *line)));
            rows
        };
        let here = rows.iter().position(|row| *row == (current.end_side(), current.end()));
        let (side, line) = match here {
            Some(at) if !fresh => match rows.get((at as i32 + by).max(0) as usize) {
                Some(row) => *row,
                None => return,
            },
            Some(at) => rows[at],
            // Not one of the page's rows (context opened by hand): the line next to it, on its side.
            None => (current.end_side(), (current.end() as i32 + if fresh { 0 } else { by }).max(1) as usize),
        };
        let at = DiffLinePosition::new(current.path().clone(), side, line);
        if !self.diff.read(cx).has_line(&at) {
            return;
        }
        // A selection grows along one side: the viewer can't hold lines of both.
        let range = if extend && !fresh && side == current.side() { DiffLineRange::new(current.path().clone(), side, current.start().min(line), current.start().max(line)) } else { DiffLineRange::new(current.path().clone(), side, line, line) };
        self.diff.update(cx, |diff, cx| {
            diff.set_selected_lines(Some(range), cx);
            diff.scroll_to_line(at, cx);
        });
        cx.notify();
    }

    /// The page after the last: how the walk stands, and what you flagged to come back to.
    fn done_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let (l, review) = (crate::ui::look(cx), self.review.read(cx));
        let progress = review.progress();
        let (done, total) = (progress.done, progress.total);
        let key = |id: &str| super::keys::cap(&review.settings, id);
        let (title, said) = if total == 0 {
            ("Nothing to walk", "No pages to review here: the PR has no changes Bobby can show, or the Tests and Unchanged switches in the top bar hide them all.".to_string())
        } else if done == total {
            let drafts = review.state.comments.len();
            ("All reviewed ✓", format!("{drafts} draft comment{}. Press {} to submit your review.", if drafts == 1 { "" } else { "s" }, key("submit")))
        } else {
            ("End of the walk", format!("{} page{} still unreviewed. Press {} to jump to the next one.", total - done, if total - done == 1 { "" } else { "s" }, key("nextUnreviewed")))
        };
        let flagged: Vec<(String, String)> = review.walk_pages().filter(|p| review.is_flagged(p)).map(|p| (p.clone(), review.get(p).map_or_else(|| "Low-signal changes".to_string(), |x| x.pl.title.clone()))).collect();
        let model = self.review.clone();
        v_flex()
            .size_full()
            .items_center()
            .pt(relative(0.12))
            .gap_3()
            .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().max_w(px(520.)).text_center().text_color(l.muted).font_family(l.prose.clone()).child(said))
            .when(!flagged.is_empty(), |page| {
                page.child(div().pt_6().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(l.muted).child("FLAGGED FOR A SECOND LOOK")).children(flagged.into_iter().map(|(pid, title)| {
                    let model = model.clone();
                    div().id(SharedString::from(format!("flagged:{pid}"))).cursor_pointer().child(crate::ui::pill(title, false, &l)).on_click(move |_, _, cx| model.update(cx, |r, cx| r.set_focus(&pid, None, cx)))
                }))
            })
            .into_any_element()
    }

    /// A click on a line's code: selects it; with shift, from the line selected to it; on the one line already
    /// selected, opens the composer for what it last wrote.
    fn click_line(&mut self, at: &DiffLinePosition, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.diff.read(cx).selected_lines();
        let line = at.line();
        if let Some(range) = &selected {
            let same = range.path() == at.path() && range.side() == at.side() && range.end_side() == at.side();
            if same && !shift && range.start() == line && range.end() == line && self.composer.is_none() {
                let (range, kind) = (range.clone(), self.last_kind);
                return self.compose(&range, kind, window, cx);
            }
            if same && shift {
                let grown = DiffLineRange::new(at.path().clone(), at.side(), range.start().min(line), range.end().max(line));
                return self.diff.update(cx, |diff, cx| diff.set_selected_lines(Some(grown), cx));
            }
        }
        let one = DiffLineRange::new(at.path().clone(), at.side(), line, line);
        self.diff.update(cx, |diff, cx| diff.set_selected_lines(Some(one), cx));
    }

    /// How much has been said in what this shows: GitHub's comments, your drafts, your notes.
    pub fn talk(&self, cx: &App) -> usize {
        let review = self.review.read(cx);
        let paths: std::collections::HashSet<&str> = self.sections.values().map(|s| s.path.as_str()).collect();
        paths.iter().map(|path| review.talk_on(path)).sum()
    }

    /// Asks the canvas to bring the box you're writing in on stage: a box just opened (`fresh`) hasn't been drawn yet.
    fn keep_on_stage(&mut self, fresh: bool, cx: &mut Context<Self>) {
        if fresh {
            *self.box_at.borrow_mut() = None;
        }
        // For a few frames: the box is drawn a frame after it opens, and it grows with what you type, and the
        // viewer with it, a frame after that.
        self.stage_me.set(6);
        cx.emit(OnStage);
    }

    /// Whether a box is open here to write in: a comment or note, a reply, an edit, the file's note.
    pub fn writing(&self) -> bool {
        self.composer.is_some() || self.reply.is_some() || self.editing.is_some() || self.file_note.is_some()
    }

    /// This viewer alone inline or split, whatever the setting for every file says; the setting takes over again
    /// when it next changes.
    pub fn toggle_layout(&mut self, cx: &mut Context<Self>) {
        self.diff.update(cx, |diff, cx| {
            let other = if diff.mode() == DiffMode::Split { DiffMode::Unified } else { DiffMode::Split };
            diff.set_mode(other, cx)
        });
        cx.notify();
    }

    /// How tall this viewer's body would be to show all its rows, by the rows as drawn, and whether they all have
    /// been: see `DiffState::content_height`. The body holds more than the rows' list, which is that much shorter.
    pub fn content_height(&self, cx: &App) -> Option<(Pixels, bool)> {
        let (rows, all, list) = self.diff.read(cx).content_height()?;
        let body = self.drawn.borrow().body.size.height;
        Some((rows + (body - list).max(px(0.)), all))
    }

    pub fn is_split(&self, cx: &App) -> bool {
        self.diff.read(cx).mode() == DiffMode::Split
    }

    /// Folds every thread here, or opens them again.
    pub fn toggle_comments(&mut self, cx: &mut Context<Self>) {
        self.quiet = !self.quiet;
        self.folds.clear();
        cx.notify();
    }

    pub fn is_quiet(&self) -> bool {
        self.quiet
    }

    /// A private note on the file itself, written under its first header.
    pub fn note_on_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.diff.read(cx).files().first().map(|f| f.path().clone()) else { return };
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 10).placeholder("A private note on this file: only you see it"));
        input.update(cx, |state, cx| state.focus(window, cx));
        // ⌘↵ saves it, as the button does.
        self.file_note_keys = Some(cx.subscribe(&input, |this: &mut Self, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { secondary: true, .. } => this.save_file_note(cx),
            InputEvent::Change => this.keep_on_stage(false, cx),
            _ => {}
        }));
        self.file_note = Some((key, input));
        self.keep_on_stage(true, cx);
        cx.notify();
    }

    fn save_file_note(&mut self, cx: &mut Context<Self>) {
        let Some((key, input)) = self.file_note.take() else { return };
        cx.notify();
        let text = input.read(cx).value().trim().to_string();
        if let (false, Some(section)) = (text.is_empty(), self.sections.get(&key)) {
            let path = section.path.clone();
            // Not saved, its box opens again with what you wrote.
            let me = cx.weak_entity();
            self.review.update(cx, |r, cx| {
                r.save_note(json!({ "body": text, "path": path }), cx, move |saved, cx| {
                    me.update(cx, |this, cx| {
                        if !saved && this.file_note.is_none() {
                            this.file_note = Some((key, input));
                            cx.notify();
                        }
                    })
                    .ok();
                })
            });
        }
    }

    /// "More above" or "more below" a hunk: these lines of its file, shown whole (the code between hunks folded) if
    /// it isn't yet.
    fn more_at(&mut self, key: SharedString, path: String, lines: std::ops::Range<usize>, cx: &mut Context<Self>) {
        if self.whole.contains_key(&path) {
            self.diff.update(cx, |diff, cx| diff.reveal_lines(&key, DiffSide::Modified, lines, cx));
        } else {
            self.reveal = Some((key, lines));
            self.toggle_whole(path, cx);
        }
    }

    /// `e`: opens what's folded; then ten more lines around every change of the page's file, each time. The rest of
    /// the file stays folded between them, a click away (its header's button goes back to the changed lines).
    pub fn expand(&mut self, pid: &str, cx: &mut Context<Self>) {
        // Open what's folded first; more context after.
        if self.unfold(pid, cx) {
            return;
        }
        let review = self.review.read(cx);
        let path = review.node_of(pid).map(|n| n.path().to_string());
        let can = review.caps.files && path.as_ref().is_some_and(|p| review.graph.files.iter().find(|f| &f.path == p).is_none_or(|f| f.status != "deleted" && !f.binary));
        if let (true, Some(path)) = (can, path) {
            let shown = self.whole.contains_key(&path);
            self.more = if shown { self.more + 10 } else { self.more.max(10) };
            let lines = 3 + self.more;
            self.diff.update(cx, |diff, cx| diff.set_context_lines(Some(lines), cx));
            if shown {
                // The viewer lays its rows out again only for new files: hand it the same ones.
                let pids = self.pids.clone();
                self.set_pages(pids, cx);
            } else {
                self.toggle_whole(path, cx);
            }
        }
    }

    // ── What's under the lines ──────────────────────────────────────────────────────────────────────────────────────

    /// Everything drawn under a line or a header: why a page is here, GitHub's threads, your drafts and notes, and
    /// what you're writing.
    fn cards(&self, cx: &App) -> (Vec<DiffAnnotation>, HashMap<SharedString, Card>) {
        let review = self.review.read(cx);
        let (mut annotations, mut cards) = (Vec::new(), HashMap::new());
        let mut add = |id: String, at: Option<DiffLinePosition>, file: Option<SharedString>, card: Card| {
            let id = SharedString::from(id);
            match (at, file) {
                (Some(at), _) => annotations.push(DiffAnnotation::line(id.clone(), at)),
                (None, Some(file)) => annotations.push(DiffAnnotation::file(id.clone(), file)),
                _ => return,
            }
            cards.insert(id, card);
        };
        for file in self.diff.read(cx).files().iter().filter(|_| !self.in_file) {
            let why = self.sections.get(file.path()).and_then(|s| review.get(&s.pid)).map(|p| p.pl.why.clone()).filter(|w| !w.is_empty());
            if let Some(why) = why {
                add(format!("why:{}", file.path()), None, Some(file.path().clone()), Card::Why(why));
            }
            if let Some((title, lines, layers)) = self.sections.get(file.path()).and_then(|s| review.stack_note(&s.pid)) {
                add(format!("stack:{}", file.path()), None, Some(file.path().clone()), Card::Stack(title, lines, layers));
            }
        }
        // Threads whose lines the diff no longer has can't sit in the code: a line over the file says they exist.
        let mut seen_files: std::collections::HashSet<&str> = Default::default();
        for file in self.diff.read(cx).files() {
            let Some(section) = self.sections.get(file.path()) else { continue };
            if !seen_files.insert(section.path.as_str()) {
                continue;
            }
            let outdated: Vec<_> = review.graph.outdated.iter().filter(|o| o.path == section.path && !(o.resolved && review.setting("resolved", "collapsed") == "hidden")).collect();
            if !outdated.is_empty() {
                add(format!("outdated:{}", file.path()), None, Some(file.path().clone()), Card::Outdated(outdated.len(), outdated.iter().filter(|o| o.resolved).count()));
            }
        }
        // What's on a whole file sits under the file's first section here, not whichever the map gives first.
        let first_of = |path: &str| self.diff.read(cx).files().iter().map(|f| f.path().clone()).find(|key| self.sections.get(key).is_some_and(|s| s.path == path));
        let hide_resolved = review.setting("resolved", "collapsed") == "hidden";
        // What's on a line that isn't showing can't sit in the code: where it is in the new file, how many comments,
        // and whether it's a note, for a line by the nearest hunk (or over the file) that opens the code down to it.
        let mut away: Vec<Away> = Vec::new();
        let mut missed = |path: &str, side: &str, line: u32, n: usize, note: bool| away.push(Away { path: path.to_string(), line: new_line(review, path, side, line), n, note });
        for thread in review.threads() {
            let root = thread[0];
            // Only what's still open, when resolved threads are set to hidden.
            if hide_resolved && thread.iter().any(|c| c.resolved) {
                continue;
            }
            let open = self.folds.get(&root.id).copied().unwrap_or(!self.quiet && !thread.iter().any(|c| c.resolved) && review.setting("comments", "open") != "collapsed");
            let reply = self.reply.as_ref().filter(|r| r.root == root.id).map(|r| (r.input.clone(), r.sending));
            let card = Card::Thread { comments: thread.iter().map(|c| (*c).clone()).collect(), open, reply, edit: self.editing.clone(), edit_error: self.edit_error.clone(), edit_saving: self.edit_saving, confirm: self.confirm.clone(), full: self.full.clone() };
            if root.file {
                let key = first_of(&root.path);
                add(format!("t:{}", root.id), None, key, card);
            } else {
                let at = self.place(&root.path, side_of(&root.side), root.line, cx);
                if at.is_none() {
                    missed(&root.path, &root.side, root.line, thread.len(), false);
                }
                add(format!("t:{}", root.id), at, None, card);
            }
        }
        for draft in &review.state.comments {
            let at = self.place(&draft.path, side_of(&draft.side), draft.line, cx);
            if at.is_none() {
                missed(&draft.path, &draft.side, draft.line, 1, false);
            }
            // An unfinished one stays open till you fold it: it's waiting on you.
            let open = self.folds.get(&format!("d:{}", draft.id)).copied().unwrap_or(draft.wip || (!self.quiet && review.setting("comments", "open") != "collapsed"));
            add(format!("d:{}", draft.id), at, None, Card::Draft(draft.clone(), open));
        }
        for note in &review.state.notes {
            let Some(path) = &note.path else { continue };
            let open = self.folds.get(&format!("n:{}", note.id)).copied().unwrap_or(!self.quiet && review.setting("comments", "open") != "collapsed");
            match note.line {
                Some(line) => {
                    let at = self.place(path, side_of(note.side.as_deref().unwrap_or("RIGHT")), line, cx);
                    if at.is_none() {
                        missed(path, note.side.as_deref().unwrap_or("RIGHT"), line, 1, true);
                    }
                    add(format!("n:{}", note.id), at, None, Card::Note(note.clone(), open))
                }
                None => add(format!("n:{}", note.id), None, first_of(path), Card::Note(note.clone(), open)),
            }
        }
        // Over a file whose sections have no hunks to sit by (shown whole, or an untouched page).
        let by_hunks = |path: &str| self.sections.values().any(|s| s.path == path && !s.hunks.is_empty());
        let mut beyond: Vec<(String, usize)> = Vec::new();
        for a in away.iter().filter(|a| !by_hunks(&a.path)) {
            match beyond.iter_mut().find(|b| b.0 == a.path) {
                Some(b) => b.1 += a.n,
                None => beyond.push((a.path.clone(), a.n)),
            }
        }
        for (path, n) in beyond {
            if let Some(key) = first_of(&path) {
                add(format!("beyond:{key}"), None, Some(key), Card::Beyond(path, n));
            }
        }
        // Each hunk under its heading: where it starts, the function it's in, what it changes. Last of what sits
        // over a hunk, so it's the nearest thing to its code.
        let split = self.diff.read(cx).mode() == DiffMode::Split;
        for file in self.diff.read(cx).files() {
            let Some(section) = self.sections.get(file.path()) else { continue };
            // More of the file around a hunk, when the server has it and there's more to show.
            let more = review.caps.files && review.graph.files.iter().find(|f| f.path == section.path).is_none_or(|f| f.status != "deleted" && !f.binary);
            // What's on lines of this file outside its hunks: between a hunk and the file's next one (wherever that's
            // shown), or above the file's first.
            let here: Vec<&Away> = away.iter().filter(|a| a.path == section.path).collect();
            let starts: Vec<u32> = review.graph.hunks.iter().filter(|h| h.file == section.path && h.new_start > 0).map(|h| h.new_start).collect();
            let marker = |above: bool, i: usize| -> Option<Card> {
                let head = &section.hunks[i];
                if above && starts.iter().any(|s| *s < head.line) {
                    return None;
                }
                let next = starts.iter().copied().filter(|s| *s > head.end).min().unwrap_or(u32::MAX);
                let near: Vec<&&Away> = here.iter().filter(|a| if above { a.line < head.line } else { a.line > head.end && a.line < next }).collect();
                let n: usize = near.iter().map(|a| a.n).sum();
                if n == 0 {
                    return None;
                }
                let what = match (near.iter().all(|a| a.note), n) {
                    (true, 1) => "note",
                    (true, _) => "notes",
                    (false, 1) => "comment",
                    (false, _) => "comments",
                };
                // Down to them, and two lines past.
                let lines = if above {
                    let top = near.iter().map(|a| a.line).min().unwrap_or(head.line);
                    (top.saturating_sub(2).max(1) as usize)..head.line as usize
                } else {
                    let bottom = near.iter().map(|a| a.line).max().unwrap_or(head.end);
                    (head.end as usize + 1)..(bottom as usize + 3)
                };
                Some(Card::Away { key: section.key.clone(), path: section.path.clone(), label: format!("{n} {what} {}", if above { "above" } else { "below" }), lines, open: more })
            };
            for (i, head) in section.hunks.iter().enumerate() {
                let above = (more && head.line > 1).then(|| (section.key.clone(), section.path.clone()));
                let at = head.after.map(|(side, line)| DiffLinePosition::new(section.key.clone(), side, line as usize));
                // The comments below the hunk before sit under it, over this one's heading; above the first, over it.
                if let Some(card) = if i == 0 { marker(true, 0) } else { marker(false, i - 1) } {
                    add(format!("away:{}:{i}", section.key), at.clone(), at.is_none().then(|| section.key.clone()), card);
                }
                // Side by side a line's card sits on its own side: one on each, so the heading runs across.
                let old = head.across.filter(|_| split).map(|line| DiffLinePosition::new(section.key.clone(), DiffSide::Original, line as usize));
                let part = if old.is_some() { Part::New } else { Part::Whole };
                if let Some(old) = old {
                    add(format!("hunk:{}:{i}:old", section.key), Some(old), None, Card::Hunk(head.clone(), Part::Old, None));
                }
                add(format!("hunk:{}:{i}", section.key), at.clone(), at.is_none().then(|| section.key.clone()), Card::Hunk(head.clone(), part, above));
            }
            if let Some(last) = section.hunks.len().checked_sub(1) {
                if let (Some(card), Some((side, line))) = (marker(false, last), section.hunks[last].tail) {
                    add(format!("away:{}:end", section.key), Some(DiffLinePosition::new(section.key.clone(), side, line as usize)), None, card);
                }
            }
            if let (true, Some(line)) = (more, section.last) {
                let at = DiffLinePosition::new(section.key.clone(), DiffSide::Modified, line as usize);
                add(format!("below:{}", section.key), Some(at), None, Card::Below(section.key.clone(), section.path.clone(), line));
            }
        }
        if let (None, Some(range)) = (&self.composer, self.diff.read(cx).selected_lines()) {
            let lines = if range.side() == range.end_side() { range.end().saturating_sub(range.start()) + 1 } else { 2 };
            add("selection".into(), Some(DiffLinePosition::new(range.path().clone(), range.end_side(), range.end())), None, Card::Selection(lines));
        }
        if let Some((key, input)) = &self.file_note {
            add("filenote".into(), None, Some(key.clone()), Card::FileNote(input.clone()));
        }
        for finding in review.agent_review.iter().flat_map(|r| &r.findings).filter(|f| f.status == "open") {
            let key = format!("a:{}", finding.id);
            let open = self.folds.get(&key).copied().unwrap_or(!self.quiet && review.setting("comments", "open") != "collapsed");
            add(key, self.place(&finding.path, side_of(&finding.side), finding.line, cx), None, Card::Finding { finding: finding.clone(), open });
        }
        for ask in &review.asks {
            let key = format!("q:{}", ask.id);
            let open = self.folds.get(&key).copied().unwrap_or(!self.quiet && review.setting("comments", "open") != "collapsed");
            let follow = self.follows.get(&ask.id).map(|f| f.0.clone());
            add(key, self.place(&ask.path, side_of(&ask.side), ask.line, cx), None, Card::Ask { ask: ask.clone(), open, follow });
        }
        if let Some(composer) = &self.composer {
            let range = composer.start.map(|(side, line)| format!("{}L{line}–L{}", if side == DiffSide::Original { "old " } else { "" }, composer.line));
            // A suggestion starts from the lines as they are now: only for a comment on the new side.
            let suggest = self.sections.get(&composer.key).filter(|_| composer.kind == Kind::Comment && composer.side == DiffSide::Modified && composer.start.is_none_or(|s| s.0 == DiffSide::Modified)).map(|section| {
                let (from, to) = (composer.start.map_or(composer.line, |s| s.1) as u32, composer.line as u32);
                // Each line from wherever it's loaded: the file's hunks, the file shown whole, or the untouched code a
                // page shows; so lines outside the changes can be suggested on too.
                (from..=to).map(|line| self.new_text(section, line, cx)).collect::<Option<Vec<_>>>().filter(|lines| !lines.is_empty()).map(|lines| lines.join("\n"))
            });
            add("composer".into(), Some(DiffLinePosition::new(composer.key.clone(), composer.side, composer.line)), None, Card::Composer { kind: composer.kind, range, input: composer.input.clone(), suggest });
        }
        (annotations, cards)
    }

    /// One of Claude's findings on its lines: its title, its comment as it would be posted, and adding it to your
    /// review or dismissing it. Folded, a line with its title.
    fn render_finding(pane: &WeakEntity<Self>, review: &Entity<Review>, f: &crate::api::Finding, open: bool, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let l = crate::ui::look(cx);
        let (muted, border) = (theme.muted_foreground, theme.border);
        let key = format!("a:{}", f.id);
        let fold = {
            let (pane, key) = (pane.clone(), key.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                pane.update(cx, |this, cx| {
                    this.folds.insert(key.clone(), !open);
                    cx.notify();
                })
                .ok();
            }
        };
        let tag = |text: String, color: Hsla| div().px_1p5().rounded_full().border_1().border_color(color).text_xs().text_color(muted).child(text);
        let sev_color = match f.severity.as_str() {
            "bug" => theme.red,
            "risk" => theme.yellow,
            _ => border,
        };
        let card = v_flex().m_2().rounded_md().border_1().border_color(border).border_l_2().border_color(theme.blue).bg(theme.background).font_family(theme.font_family.clone()).text_sm();
        let head = h_flex()
            .id(SharedString::from(format!("fold:{key}")))
            .gap_2()
            .px_3()
            .py_1p5()
            .cursor_pointer()
            .on_click(fold)
            .child(div().text_color(theme.blue).child("✦"))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Claude"));
        if !open {
            return card.child(head.child(tag(f.severity_name().to_string(), sev_color)).child(div().flex_1().min_w_0().truncate().text_color(muted).child(f.title.clone()))).into_any_element();
        }
        let range = match f.start_line {
            Some(start) => format!("L{start}–L{}", f.line),
            None => format!("L{}", f.line),
        };
        let (add, dismiss) = ((review.clone(), f.id.clone()), (review.clone(), f.id.clone()));
        card.child(head.child(tag("suggestion".into(), border)).child(tag(f.severity_name().to_string(), sev_color)).child(div().text_xs().text_color(muted).child(range)).child(div().flex_1()))
            .child(v_flex().gap_1().px_3().pb_2().child(div().font_weight(FontWeight::SEMIBOLD).child(f.title.clone())).child(div().font_family(l.prose.clone()).child(super::dialogs::claude_md(format!("finding:{}", f.id), f.body.clone(), review))))
            .child(
                h_flex()
                    .gap_2()
                    .px_3()
                    .py_1p5()
                    .border_t_1()
                    .border_color(border)
                    .child(Button::new(SharedString::from(format!("fadd:{}", f.id))).xsmall().primary().label("Add to review").tooltip("Add it to your review as a draft comment: edit it there, and it's posted when you submit").on_click(move |_, _, cx| add.0.update(cx, |r, cx| r.finding_act(&add.1, "draft", None, false, cx))))
                    .child(Button::new(SharedString::from(format!("fdismiss:{}", f.id))).xsmall().outline().label("Dismiss").on_click(move |_, _, cx| dismiss.0.update(cx, |r, cx| r.finding_act(&dismiss.1, "dismiss", None, true, cx))))
                    .child(div().text_xs().text_color(muted).child("only you see it")),
            )
            .into_any_element()
    }

    /// A question to Claude on these lines: each question and its answer, the one being written filling in, then a
    /// box for the next. Folded, a line saying what you asked.
    fn render_ask(pane: &WeakEntity<Self>, review: &Entity<Review>, a: &crate::api::Ask, open: bool, follow: Option<Entity<TextareaState>>, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let l = crate::ui::look(cx);
        let (muted, border) = (theme.muted_foreground, theme.border);
        let key = format!("q:{}", a.id);
        let fold = {
            let (pane, key) = (pane.clone(), key.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                pane.update(cx, |this, cx| {
                    this.folds.insert(key.clone(), !open);
                    cx.notify();
                })
                .ok();
            }
        };
        let card = v_flex().m_2().rounded_md().border_1().border_color(border).border_l_2().border_color(theme.blue).bg(theme.background).font_family(theme.font_family.clone()).text_sm();
        if !open {
            return card
                .child(
                    h_flex()
                        .id(SharedString::from(format!("fold:{key}")))
                        .gap_2()
                        .px_3()
                        .py_1p5()
                        .cursor_pointer()
                        .on_click(fold)
                        .child(div().text_color(theme.blue).child("✦"))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("You asked Claude"))
                        .child(div().flex_1().min_w_0().truncate().text_color(muted).child(a.turns.last().map(|t| t.q.clone()).unwrap_or_default()))
                        .when(a.running, |row| row.child(div().px_1p5().rounded_full().border_1().border_color(border).text_xs().text_color(muted).child("answering…"))),
                )
                .into_any_element();
        }
        let range = match a.start_line {
            Some(start) => format!("{}L{start}–L{}", if a.side == "LEFT" { "old " } else { "" }, a.line),
            None => format!("{}L{}", if a.side == "LEFT" { "old " } else { "" }, a.line),
        };
        let me = review.read(cx).me.as_ref().map(|m| m.login.clone()).unwrap_or_else(|| "You".into());
        let last = a.turns.len().saturating_sub(1);
        let answered = a.turns.iter().any(|t| t.a.is_some());
        let mut body = v_flex().gap_2().px_3().py_2();
        for (k, turn) in a.turns.iter().enumerate() {
            let live = k == last && a.running;
            let answer: AnyElement = if live {
                match a.partial.as_deref().filter(|p| !p.is_empty()) {
                    Some(partial) => div().font_family(l.prose.clone()).child(super::dialogs::claude_md(format!("ans:{}:{k}", a.id), format!("{partial} ▍"), review)).into_any_element(),
                    None => div().text_color(muted).child(format!("{}…", a.step.clone().unwrap_or_else(|| "Starting".into()))).into_any_element(),
                }
            } else if let Some(text) = &turn.a {
                div().font_family(l.prose.clone()).child(super::dialogs::claude_md(format!("ans:{}:{k}", a.id), text.clone(), review)).into_any_element()
            } else {
                div().into_any_element()
            };
            let error: Option<AnyElement> = match turn.error.as_deref() {
                Some("Stopped") => Some(div().text_xs().text_color(muted).child("Stopped").into_any_element()),
                Some(error) => Some(div().text_xs().text_color(theme.red).child(error.to_string()).into_any_element()),
                None => None,
            };
            body = body
                .child(h_flex().gap_2().items_start().child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(me.clone())).child(div().flex_1().min_w_0().child(turn.q.clone())))
                .child(h_flex().gap_2().items_start().child(div().flex_none().text_color(theme.blue).child("✦")).child(v_flex().flex_1().min_w_0().gap_1().child(answer).children(error)));
        }
        let id = a.id.clone();
        let acts = (!a.running).then(|| {
            let (from, note, delete) = ((pane.clone(), id.clone()), (review.clone(), id.clone()), (review.clone(), id.clone()));
            h_flex()
                .gap_2()
                .when(answered, |row| {
                    row.child(Button::new(SharedString::from(format!("qcomment:{id}"))).xsmall().outline().label("Comment from it").tooltip("Start a comment from Claude's last answer: a draft, to edit").on_click(move |_, window, cx| {
                        from.0.update(cx, |this, cx| this.comment_from(&from.1, window, cx)).ok();
                    }))
                    .child(Button::new(SharedString::from(format!("qnote:{id}"))).xsmall().outline().label("Save as note").tooltip("Keep the questions and answers as a private note on these lines").on_click(move |_, _, cx| note.0.update(cx, |r, cx| r.ask_as_note(&note.1, cx))))
                })
                .child(Button::new(SharedString::from(format!("qdelete:{id}"))).xsmall().ghost().label("Delete").tooltip("Delete this conversation").on_click(move |_, _, cx| delete.0.update(cx, |r, cx| r.delete_ask(&delete.1, cx))))
        });
        let foot: AnyElement = if a.running {
            let (review, id) = (review.clone(), id.clone());
            h_flex()
                .gap_2()
                .px_3()
                .py_1p5()
                .border_t_1()
                .border_color(border)
                .child(div().flex_1().text_xs().text_color(muted).child("Claude is answering"))
                .child(Button::new(SharedString::from(format!("qstop:{id}"))).xsmall().outline().label("Stop").on_click(move |_, _, cx| review.update(cx, |r, cx| r.stop_ask(&id, cx))))
                .into_any_element()
        } else if let Some(input) = follow {
            let (pane, id) = (pane.clone(), id.clone());
            h_flex()
                .gap_2()
                .px_3()
                .py_1p5()
                .border_t_1()
                .border_color(border)
                .child(div().flex_1().child(Textarea::new(&input)))
                .child(Button::new(SharedString::from(format!("qfollow:{id}"))).xsmall().outline().label("Ask").tooltip("Ask (⌘↵)").on_click(move |_, _, cx| pane.update(cx, |this, cx| this.follow_up(&id, cx)).ok().unwrap_or(())))
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let card = card.child(
            h_flex()
                .id(SharedString::from(format!("head:{key}")))
                .gap_2()
                .px_3()
                .py_1p5()
                .border_b_1()
                .border_color(border)
                .cursor_pointer()
                .on_click(fold)
                .child(div().font_weight(FontWeight::SEMIBOLD).child("✦ Claude"))
                .child(div().text_xs().text_color(muted).child(range))
                .child(div().flex_1()),
        )
        .child(body.children(acts))
        .child(foot);
        flashed(card, &key, review.read(cx), cx)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_thread(pane: &WeakEntity<Self>, review: &Entity<Review>, comments: &[GDiscussion], open: bool, reply: Option<(Entity<TextareaState>, bool)>, edit: Option<(String, Entity<TextareaState>)>, edit_error: Option<String>, edit_saving: bool, confirm: Option<String>, full: &std::collections::HashSet<String>, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let (muted, border, panel) = (theme.muted_foreground, theme.border, theme.muted);
        let model = review.read(cx);
        let root = &comments[0];
        let resolved = comments.iter().any(|c| c.resolved);
        let fold = {
            let (pane, id) = (pane.clone(), root.id.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                pane.update(cx, |this, cx| {
                    this.folds.insert(id.clone(), !open);
                    cx.notify();
                })
                .ok();
            }
        };
        let tag = |text: &'static str| div().px_1p5().rounded_full().border_1().border_color(border).text_xs().text_color(muted).child(text);
        let mut card = v_flex().m_2().rounded_md().border_1().border_color(border).bg(theme.background).font_family(theme.font_family.clone()).text_sm();
        if !open {
            let preview: String = unlinked(&root.body.split_whitespace().collect::<Vec<_>>().join(" ")).chars().take(140).collect();
            return card
                .child(
                    h_flex()
                        .id(SharedString::from(format!("fold:{}", root.id)))
                        .gap_2()
                        .px_3()
                        .py_1p5()
                        .cursor_pointer()
                        .on_click(fold)
                        // Who's in it: as many as three faces, each once.
                        .children({
                            let mut seen: Vec<&str> = Vec::new();
                            comments.iter().filter(|c| !seen.contains(&c.author.as_str()) && { seen.push(c.author.as_str()); true }).take(3).map(|c| img(model.client.avatar(c.avatar.as_deref().unwrap_or(&c.author))).size(px(18.)).rounded_full()).collect::<Vec<_>>()
                        })
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(root.author.clone()))
                        .when(root.pending, |row| row.child(tag("pending")))
                        .when(resolved, |row| row.child(tag("resolved")))
                        .child(div().flex_1().min_w_0().truncate().text_color(muted).child(preview))
                        .when(comments.len() > 1, |row| row.child(div().flex_none().text_xs().text_color(muted).child(format!("{} comments", comments.len())))),
                )
                .into_any_element();
        }
        for (i, c) in comments.iter().enumerate() {
            let mut reactions = h_flex().gap_1().flex_wrap();
            if let (Some(node), false) = (&c.node, c.pending) {
                for (kind, emoji) in REACTIONS {
                    let Some(r) = c.reactions.iter().find(|r| r.content == kind) else { continue };
                    let (review, node, mine) = (review.clone(), node.clone(), r.mine);
                    reactions = reactions.child(
                        Button::new(SharedString::from(format!("react:{}:{kind}", c.id)))
                            .xsmall()
                            .label(format!("{emoji} {}", r.count))
                            .when(mine, |b| b.primary())
                            .when(!mine, |b| b.outline())
                            .on_click(move |_, _, cx| review.update(cx, |r, cx| r.react(node.clone(), kind.to_string(), !mine, cx))),
                    );
                }
            }
            if let (Some(node), false) = (&c.node, c.pending) {
                let (review, node, mine) = (review.clone(), node.clone(), c.reactions.clone());
                reactions = reactions.child(Button::new(SharedString::from(format!("react:{}", c.id))).xsmall().ghost().label("☺").tooltip("Add a reaction").dropdown_menu(move |mut menu, _, _| {
                    for (kind, emoji) in REACTIONS {
                        let on = !mine.iter().any(|r| r.content == kind && r.mine);
                        let (review, node) = (review.clone(), node.clone());
                        menu = menu.item(PopupMenuItem::new(format!("{emoji}  {}", kind.to_lowercase().replace('_', " "))).on_click(move |_, _, cx| review.update(cx, |r, cx| r.react(node.clone(), kind.to_string(), on, cx))));
                    }
                    menu
                }));
            }
            if !c.url.is_empty() {
                let url = c.url.clone();
                reactions = reactions.child(Button::new(SharedString::from(format!("out:{}", c.id))).xsmall().ghost().label("↗").tooltip("Open on GitHub").on_click(move |_, _, cx| crate::ui::open_url(&url, cx)));
            }
            let own = model.me.as_ref().is_some_and(|me| me.login == c.author);
            let editing = edit.as_ref().filter(|e| e.0 == c.id).map(|e| e.1.clone());
            let sure = confirm.as_deref() == Some(c.id.as_str());
            let (edit_pane, delete_pane, delete_review, id) = (pane.clone(), pane.clone(), review.clone(), c.id.clone());
            let (body, delete_id) = (c.body.clone(), c.id.clone());
            let own_actions = h_flex()
                .gap_1()
                .child(Button::new(SharedString::from(format!("edit:{}", c.id))).xsmall().ghost().label("Edit").tooltip("Edit your comment on GitHub").on_click(move |_, window, cx| {
                    edit_pane
                        .update(cx, |this, cx| {
                            let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 12).default_value(body.clone()));
                            input.update(cx, |state, cx| {
                                state.focus(window, cx);
                                let end = state.value().len();
                                state.set_selected_range(end..end, cx);
                            });
                            // ⌘↵ saves it; with nothing written, the box stays.
                            let (review, comment) = (this.review.clone(), id.clone());
                            this.edit_keys = Some(cx.subscribe(&input, move |this: &mut Self, input, event: &InputEvent, cx| match event {
                                InputEvent::PressEnter { secondary: true, .. } => {
                                    let body = input.read(cx).value().trim().to_string();
                                    this.save_edit(&review, comment.clone(), body, cx);
                                }
                                InputEvent::Change => this.keep_on_stage(false, cx),
                                _ => {}
                            }));
                            this.editing = Some((id.clone(), input));
                            this.edit_error = None;
                            this.keep_on_stage(true, cx);
                            cx.notify();
                        })
                        .ok();
                }))
                .child(Button::new(SharedString::from(format!("gone:{}", c.id))).xsmall().ghost().when(sure, |b| b.danger()).label(if sure { "Delete it? Click again" } else { "Delete" }).tooltip("Delete your comment from GitHub").on_click(move |_, _, cx| {
                    let id = delete_id.clone();
                    if sure {
                        delete_review.update(cx, |r, cx| r.delete_posted("review", &id, cx));
                    }
                    delete_pane
                        .update(cx, |this, cx| {
                            this.confirm = (!sure).then_some(id.clone());
                            cx.notify();
                            // The question lapses after four seconds.
                            cx.spawn(async move |this, cx| {
                                cx.background_executor().timer(std::time::Duration::from_secs(4)).await;
                                this.update(cx, |this, cx| {
                                    if this.confirm.as_ref() == Some(&id) {
                                        this.confirm = None;
                                        cx.notify();
                                    }
                                })
                                .ok();
                            })
                            .detach();
                        })
                        .ok();
                }));
            let text = match editing {
                Some(input) => {
                    let (save_pane, cancel_pane, save_review, id) = (pane.clone(), pane.clone(), review.clone(), c.id.clone());
                    v_flex()
                        .gap_1()
                        // Esc cancels the edit, and goes no further.
                        .on_key_down({
                            let pane = cancel_pane.clone();
                            move |event, _, cx| {
                                if event.keystroke.key == "escape" {
                                    cx.stop_propagation();
                                    pane.update(cx, |this, cx| {
                                        this.editing = None;
                                        this.edit_error = None;
                                        cx.notify();
                                    })
                                    .ok();
                                }
                            }
                        })
                        .child(Textarea::new(&input))
                        .child(
                            h_flex()
                                .gap_2()
                                .justify_end()
                                .children(edit_error.clone().map(|error| div().flex_1().min_w_0().text_xs().text_color(cx.theme().red).child(error)))
                                .child(Button::new("edit-cancel").xsmall().ghost().label("Cancel").on_click(move |_, _, cx| {
                                    cancel_pane
                                        .update(cx, |this, cx| {
                                            this.editing = None;
                                            this.edit_error = None;
                                            cx.notify();
                                        })
                                        .ok();
                                }))
                                .child(Button::new("edit-save").xsmall().primary().label(if edit_saving { "Saving…" } else { "Save" }).disabled(edit_saving).on_click(move |_, _, cx| {
                                    let body = input.read(cx).value().trim().to_string();
                                    save_pane.update(cx, |this, cx| this.save_edit(&save_review, id.clone(), body, cx)).ok();
                                })),
                        )
                        .into_any_element()
                }
                None => {
                    // A suggestion reads as the change it asks for: the lines as they are, then as suggested.
                    let body = match (root.side != "LEFT", root.line) {
                        (true, line) if line > 0 => suggestion_md(&c.body, &model.graph.hunks, &root.path, root.start_line.unwrap_or(line), line),
                        _ => c.body.clone(),
                    };
                    // GitHub's own rendering, unless it's a suggestion shown as its change.
                    let html = c.html.as_deref().filter(|_| body == c.body);
                    // A long comment shows its first lines, and the rest when asked.
                    let long = body.lines().count() > 14 || body.len() > 1200;
                    if long && !full.contains(&c.id) && html.is_some() {
                        let (pane, id) = (pane.clone(), c.id.clone());
                        v_flex()
                            .gap_1()
                            .child(div().max_h(rems(14.)).overflow_hidden().font_family(crate::ui::look(cx).prose).child(gh_body(format!("body:{}", c.id), html, body, review)))
                            .child(h_flex().child(Button::new(SharedString::from(format!("more:{}", c.id))).xsmall().outline().label("Show more").on_click(move |_, _, cx| {
                                pane.update(cx, |this, cx| {
                                    this.full.insert(id.clone());
                                    cx.notify();
                                })
                                .ok();
                            })))
                            .into_any_element()
                    } else if long && !full.contains(&c.id) {
                        let short: String = body.lines().take(10).collect::<Vec<_>>().join("\n").chars().take(900).collect();
                        let (pane, id) = (pane.clone(), c.id.clone());
                        v_flex()
                            .gap_1()
                            .child(div().font_family(crate::ui::look(cx).prose).child(gh_body(format!("body:{}", c.id), None, short, review)))
                            .child(h_flex().child(Button::new(SharedString::from(format!("more:{}", c.id))).xsmall().outline().label("Show more").on_click(move |_, _, cx| {
                                pane.update(cx, |this, cx| {
                                    this.full.insert(id.clone());
                                    cx.notify();
                                })
                                .ok();
                            })))
                            .into_any_element()
                    } else {
                        div().font_family(crate::ui::look(cx).prose).child(gh_body(format!("body:{}", c.id), html, body, review)).into_any_element()
                    }
                }
            };
            card = card.child(
                v_flex()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .when(i > 0, |item| item.border_t_1().border_color(border))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(img(model.client.avatar(c.avatar.as_deref().unwrap_or(&c.author))).size(px(18.)).rounded_full())
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(c.author.clone()))
                            .when(c.pending, |row| row.child(tag("pending")))
                            .child(div().text_xs().text_color(muted).child(ago(&c.created_at)))
                            .when(i == 0 && root.start_line.is_some_and(|s| s != root.line), |row| row.child(div().text_xs().text_color(muted).child(format!("L{}–L{}", root.start_line.unwrap_or(0), root.line))))
                            .when(i == 0 && resolved, |row| row.child(tag("resolved")))
                            .child(div().flex_1())
                            .when(own && edit.as_ref().is_none_or(|e| e.0 != c.id), |row| row.child(own_actions))
                            .when(i == 0, |row| row.child(Button::new(SharedString::from(format!("fold:{}", root.id))).xsmall().ghost().icon(IconName::ChevronUp).tooltip("Collapse this thread").on_click(fold.clone()))),
                    )
                    .child(text)
                    .child(reactions),
            );
        }
        if !root.pending {
            let mut footer = h_flex().gap_2().px_3().py_2().border_t_1().border_color(border).bg(panel).rounded_b_md();
            match reply {
                Some((input, posting)) => {
                    let (send, cancel) = (pane.clone(), pane.clone());
                    footer = footer.items_end().on_key_down({
                            let (pane, input) = (cancel.clone(), input.clone());
                            // Esc closes an empty box; one with something in it keeps it, and lets go of the keys.
                            move |event, window, cx| {
                                if event.keystroke.key == "escape" {
                                    cx.stop_propagation();
                                    if input.read(cx).value().trim().is_empty() {
                                        pane.update(cx, |this, cx| {
                                            this.reply = None;
                                            cx.notify();
                                        })
                                        .ok();
                                    } else {
                                        window.blur(cx);
                                    }
                                }
                            }
                        }).child(div().flex_1().child(Textarea::new(&input))).child(
                        v_flex()
                            .gap_1()
                            .child(Button::new("reply-send").small().primary().label(if posting { "Posting…" } else { "Reply" }).disabled(posting).on_click(move |_, _, cx| {
                                send.update(cx, |this, cx| this.send_reply(cx)).ok();
                            }))
                            .child(Button::new("reply-cancel").small().ghost().label("Cancel").on_click(move |_, _, cx| {
                                cancel
                                    .update(cx, |this, cx| {
                                        this.reply = None;
                                        cx.notify();
                                    })
                                    .ok();
                            })),
                    );
                }
                None => {
                    let (replying, id) = (pane.clone(), root.id.clone());
                    footer = footer.child(Button::new(SharedString::from(format!("reply:{}", root.id))).small().outline().label("Reply…").on_click(move |_, window, cx| {
                        replying.update(cx, |this, cx| this.start_reply(id.clone(), window, cx)).ok();
                    }));
                    if let Some(thread) = root.thread.clone() {
                        let review = review.clone();
                        footer = footer.child(
                            Button::new(SharedString::from(format!("resolve:{}", root.id)))
                                .small()
                                .ghost()
                                .label(if resolved { "Unresolve conversation" } else { "Resolve conversation" })
                                .on_click({
                                    let (pane, fold) = (pane.clone(), root.id.clone());
                                    move |_, _, cx| {
                                        // Your open or folded choice goes: resolved, it folds as resolved threads start out.
                                        pane.update(cx, |this, _| this.folds.remove(&fold)).ok();
                                        review.update(cx, |r, cx| r.resolve(&thread, !resolved, cx));
                                    }
                                }),
                        );
                    }
                }
            }
            card = card.child(footer);
        }
        flashed(card, &root.id, model, cx)
    }

    fn render_card(pane: &WeakEntity<Self>, review: &Entity<Review>, id: &SharedString, card: &Card, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let boxed = |accent: Hsla| v_flex().m_2().gap_1().px_3().py_2().rounded_md().border_1().border_color(border).border_l_2().border_color(accent).bg(theme.background).font_family(theme.font_family.clone()).text_sm();
        match card {
            Card::Stack(title, lines, layers) => {
                let l = crate::ui::look(cx);
                v_flex()
                    .mx_3()
                    .my_1()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .border_l_2()
                    .border_color(l.signal)
                    .bg(l.signal_soft)
                    .rounded_r(px(3.))
                    .text_sm()
                    .font_family(l.prose.clone())
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                    .children(lines.iter().map(|line| div().text_xs().font_family(l.mono.clone()).text_color(l.muted).truncate().child(line.clone())))
                    .child(h_flex().gap_2().pt_1().children(layers.iter().map(|n| {
                        let (n, review) = (*n, review.clone());
                        Button::new(SharedString::from(format!("{id}:open:{n}"))).xsmall().outline().label(format!("Open #{n}")).on_click(move |_, _, cx| {
                            review.update(cx, |r, cx| {
                                let url = r.layer_url(n);
                                cx.emit(Changed::OpenPr(url));
                            })
                        })
                    })))
                    .into_any_element()
            }
            Card::Why(why) => div().px_3().py_1p5().text_sm().text_color(muted).font_family(crate::ui::look(cx).prose).child(why.clone()).into_any_element(),
            Card::Thread { comments, open, reply, edit, edit_error, edit_saving, confirm, full } => Self::render_thread(pane, review, comments, *open, reply.clone(), edit.clone(), edit_error.clone(), *edit_saving, confirm.clone(), full, cx),
            Card::Draft(draft, open) => {
                let (review, draft_id) = (review.clone(), draft.id.clone());
                let linked = review.clone();
                let me = review.read(cx).me.as_ref().map(|m| m.login.clone()).unwrap_or_else(|| "you".into());
                let fold = fold_of(pane, id, *open);
                if !*open {
                    return boxed(theme.yellow)
                        .child(h_flex().id(SharedString::from(format!("unfold:{id}"))).gap_2().cursor_pointer().on_click(fold).child(div().text_color(muted).child("▸")).child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(me)).child(div().flex_none().px_1p5().rounded_full().border_1().border_color(border).text_xs().text_color(muted).child(if draft.wip { "unfinished" } else { "draft" })).child(div().flex_1().min_w_0().truncate().text_color(muted).child(first_words(&draft.body))))
                        .into_any_element();
                }
                boxed(theme.yellow)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().id(SharedString::from(format!("fold:{id}"))).text_color(muted).cursor_pointer().child("▾").on_click(fold))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(me))
                            .child(div().px_1p5().rounded_full().border_1().border_color(border).text_xs().text_color(muted).child(match (draft.wip, draft.kind.as_deref()) {
                                (true, Some("note")) => "unfinished note",
                                (true, _) => "unfinished draft",
                                _ => "draft",
                            }))
                            .when(draft.start_line.is_some_and(|s| s != draft.line), |row| row.child(div().text_xs().text_color(muted).child(format!("L{}–L{}", draft.start_line.unwrap_or(0), draft.line))))
                            .child(div().flex_1())
                            .when(draft.wip, |row| {
                                let (pane, id) = (pane.clone(), draft.id.clone());
                                row.child(Button::new(SharedString::from(format!("wip:{id}"))).xsmall().outline().label("Continue").tooltip("Open it again to finish").on_click(move |_, window, cx| {
                                    pane.update(cx, |this, cx| this.continue_draft(&id, window, cx)).ok();
                                }))
                            })
                            .child(Button::new(SharedString::from(format!("del:{id}"))).xsmall().ghost().label("Delete").tooltip("Discard this draft").on_click(move |_, _, cx| review.update(cx, |r, cx| r.delete_draft(&draft_id, cx)))),
                    )
                    .child(div().font_family(crate::ui::look(cx).prose).child(super::dialogs::claude_md(SharedString::from(format!("body:{id}")), draft.body.clone(), &linked)))
                    .into_any_element()
            }
            Card::Note(note, open) => {
                let (review, note_id) = (review.clone(), note.id.clone());
                let linked = review.clone();
                let fold = fold_of(pane, id, *open);
                if !*open {
                    return boxed(theme.magenta)
                        .child(h_flex().id(SharedString::from(format!("unfold:{id}"))).gap_2().cursor_pointer().on_click(fold).child(div().text_color(muted).child("▸")).child(div().flex_none().text_xs().text_color(muted).child("private note")).child(div().flex_1().min_w_0().truncate().text_color(muted).child(first_words(&note.body))))
                        .into_any_element();
                }
                boxed(theme.magenta)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().id(SharedString::from(format!("fold:{id}"))).text_color(muted).cursor_pointer().child("▾").on_click(fold))
                            .child(div().text_xs().text_color(muted).child(if note.line.is_some() { "private note" } else { "private note on this file" }))
                            .children(note.start_line.zip(note.line).filter(|(from, to)| from != to).map(|(from, to)| div().text_xs().text_color(muted).child(format!("L{from}–L{to}"))))
                            .child(div().text_xs().text_color(muted).child(ago(&note.created_at)))
                            .child(div().flex_1())
                            .child(Button::new(SharedString::from(format!("del:{id}"))).xsmall().ghost().icon(IconName::Close).tooltip("Delete note").on_click(move |_, _, cx| review.update(cx, |r, cx| r.delete_note(&note_id, cx)))),
                    )
                    .child(div().font_family(crate::ui::look(cx).prose).child(super::dialogs::claude_md(SharedString::from(format!("body:{id}")), note.body.clone(), &linked)))
                    .into_any_element()
            }
            Card::Hunk(head, part, above) => {
                let l = crate::ui::look(cx);
                let more = above.clone().map(|(key, path)| {
                    let (pane, line) = (pane.clone(), head.line as usize);
                    more_button(SharedString::from(format!("above:{key}:{line}")), "⋯ more above", l.signal, move |cx| {
                        pane.update(cx, |this, cx| this.more_at(key.clone(), path.clone(), line.saturating_sub(12).max(1)..line, cx)).ok();
                    })
                });
                h_flex()
                    .w_full()
                    .h(rems(1.5))
                    .px(rems(0.75))
                    .gap(rems(0.5))
                    .bg(l.hunk)
                    .font_family(l.mono.clone())
                    .text_size(rems(0.7))
                    .text_color(l.muted)
                    .when(*part != Part::New, |row| row.child(div().flex_none().child(format!("L{}", head.line))))
                    .child(div().flex_1().min_w_0().truncate().text_color(l.faint).child(if head.context.is_empty() || *part == Part::New { String::new() } else { format!("· {}", head.context) }))
                    .when(*part != Part::Old, |row| row.child(div().flex_none().text_color(l.ok).child(format!("+{}", head.added))).child(div().flex_none().text_color(l.risk).child(format!("−{}", head.removed))))
                    .children(more)
                    .into_any_element()
            }
            Card::Away { key, path, label, lines, open } => {
                let l = crate::ui::look(cx);
                let row = h_flex().w_full().h(rems(1.5)).px(rems(0.75)).font_family(l.mono.clone()).text_size(rems(0.7)).text_color(l.muted);
                if !*open {
                    return row.child(format!("◌ {label}, outside the diff")).into_any_element();
                }
                let (pane, key, path, lines) = (pane.clone(), key.clone(), path.clone(), lines.clone());
                row.child(
                    div()
                        .id(SharedString::from(format!("card:{id}")))
                        .flex_none()
                        .cursor_pointer()
                        .hover(move |t| t.text_color(l.signal))
                        .on_click(move |_, _, cx| {
                            pane.update(cx, |this, cx| this.more_at(key.clone(), path.clone(), lines.clone(), cx)).ok();
                        })
                        .child(format!("◌ {label}")),
                )
                .into_any_element()
            }
            Card::Below(key, path, line) => {
                let l = crate::ui::look(cx);
                let (pane, key, path, line) = (pane.clone(), key.clone(), path.clone(), *line as usize);
                h_flex()
                    .w_full()
                    .h(rems(1.5))
                    .px(rems(0.75))
                    .bg(l.hunk)
                    .font_family(l.mono.clone())
                    .text_size(rems(0.7))
                    .text_color(l.muted)
                    .child(more_button(SharedString::from(format!("below:{key}")), "⋯ more below", l.signal, move |cx| {
                        pane.update(cx, |this, cx| this.more_at(key.clone(), path.clone(), line + 1..line + 13, cx)).ok();
                    }))
                    .into_any_element()
            }
            Card::Selection(lines) => {
                let on = if *lines > 1 { format!(" on {lines} lines") } else { String::new() };
                let start = |kind: Kind, pane: WeakEntity<Self>| {
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        pane.update(cx, |this, cx| {
                            if let Some(range) = this.diff.read(cx).selected_lines() {
                                this.compose(&range, kind, window, cx);
                            }
                        })
                        .ok();
                    }
                };
                h_flex()
                    .mx_2()
                    .my_1()
                    .gap_2()
                    .font_family(theme.font_family.clone())
                    .child(Button::new("sel-comment").xsmall().outline().label(format!("Comment{on}")).tooltip("A draft for your GitHub review (c)").on_click(start(Kind::Comment, pane.clone())))
                    .child(Button::new("sel-ask").xsmall().ghost().label("✦ Ask Claude").tooltip(if *lines > 1 { format!("Ask Claude about these {lines} lines (q)") } else { "Ask Claude about this line (q)".to_string() }).on_click(start(Kind::Ask, pane.clone())))
                    .child(Button::new("sel-note").xsmall().ghost().label(format!("Private note{on}")).tooltip("Only you see it, never posted (m)").on_click(start(Kind::Note, pane.clone())))
                    .into_any_element()
            }
            Card::FileNote(input) => {
                let (save, cancel) = (pane.clone(), pane.clone());
                boxed(theme.magenta)
                    .gap_2()
                    .on_key_down({
                            let pane = cancel.clone();
                            move |event, _, cx| {
                                if event.keystroke.key == "escape" {
                                    cx.stop_propagation();
                                    pane.update(cx, |this, cx| {
                                        this.file_note = None;
                                        cx.notify();
                                    })
                                    .ok();
                                }
                            }
                        })
                    .child(div().text_xs().text_color(muted).child("Private note on this file"))
                    .child(Textarea::new(input))
                    .child(
                        h_flex()
                            .gap_2()
                            .justify_end()
                            .child(Button::new("filenote-cancel").small().ghost().label("Cancel").on_click(move |_, _, cx| {
                                cancel
                                    .update(cx, |this, cx| {
                                        this.file_note = None;
                                        cx.notify();
                                    })
                                    .ok();
                            }))
                            .child(Button::new("filenote-save").small().primary().label("Add note").on_click(move |_, _, cx| {
                                save.update(cx, |this, cx| this.save_file_note(cx)).ok();
                            })),
                    )
                    .into_any_element()
            }
            Card::Beyond(path, n) => {
                let (pane, path) = (pane.clone(), path.clone());
                div()
                    .id(SharedString::from(format!("card:{id}")))
                    .mx_2()
                    .my_1()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .font_family(theme.font_family.clone())
                    .text_sm()
                    .text_color(muted)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        pane.update(cx, |this, cx| this.show_all(path.clone(), cx)).ok();
                    })
                    .child(format!("◌ {n} comment{} on lines outside these changes  ·  Show {} →", if *n == 1 { "" } else { "s" }, if *n == 1 { "it" } else { "them" }))
                    .into_any_element()
            }
            Card::Outdated(n, resolved) => {
                let review = review.clone();
                let detail = if *resolved == 0 { String::new() } else if resolved == n { " (all resolved)".to_string() } else { format!(" ({} unresolved)", n - resolved) };
                div()
                    .id(SharedString::from(format!("card:{id}")))
                    .mx_2()
                    .my_1()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .font_family(theme.font_family.clone())
                    .text_sm()
                    .text_color(muted)
                    .cursor_pointer()
                    .on_click({
                        // The card is named for its section, `<page>/<path>`: Conversation opens on that file's threads.
                        let path = id.strip_prefix("outdated:").and_then(|key| key.split_once('/')).map(|(_, path)| path.to_string());
                        move |_, _, cx| {
                            review.update(cx, |r, cx| {
                                r.conv_target = path.clone();
                                r.set_view("conversation", cx)
                            })
                        }
                    })
                    .child(format!("◌ {n} outdated thread{}{detail} on this file  ·  Open in Conversation →", if *n == 1 { "" } else { "s" }))
                    .into_any_element()
            }
            Card::Ask { ask, open, follow } => Self::render_ask(pane, review, ask, *open, follow.clone(), cx),
            Card::Finding { finding, open } => Self::render_finding(pane, review, finding, *open, cx),
            Card::Composer { kind: now, range, input, suggest } => {
                let (now, note, ask) = (*now, *now == Kind::Note, *now == Kind::Ask);
                let kind = |to: Kind, pane: WeakEntity<Self>| {
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        pane.update(cx, |this, cx| {
                            if let Some(composer) = &mut this.composer {
                                composer.kind = to;
                                composer.input.update(cx, |state, cx| state.set_placeholder(placeholder(to), window, cx));
                            }
                            cx.notify();
                        })
                        .ok();
                    }
                };
                let (save, cancel) = (pane.clone(), pane.clone());
                let keep = pane.clone();
                boxed(if note { theme.magenta } else if ask { theme.blue } else { theme.yellow })
                    .gap_2()
                    .on_key_down(move |event, _, cx| {
                        if event.keystroke.key == "escape" {
                            cx.stop_propagation();
                            keep.update(cx, |this, cx| this.keep_draft(cx)).ok();
                        }
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                ButtonGroup::new("kind")
                                    .xsmall()
                                    .child(Button::new("kind-comment").label("Comment").selected(now == Kind::Comment).on_click(kind(Kind::Comment, pane.clone())))
                                    .child(Button::new("kind-ask").label("✦ Ask").selected(ask).on_click(kind(Kind::Ask, pane.clone())))
                                    .child(Button::new("kind-note").label("Private note").selected(note).on_click(kind(Kind::Note, pane.clone()))),
                            )
                            .child(div().flex_1())
                            .children(range.clone().map(|r| div().text_xs().text_color(muted).child(r))),
                    )
                    .child(Textarea::new(input))
                    .when(ask, |card| {
                        card.child(h_flex().flex_wrap().gap_1().children(STARTERS.iter().enumerate().map(|(i, starter)| {
                            let (pane, input) = (pane.clone(), input.clone());
                            Button::new(("starter", i)).xsmall().outline().label(*starter).on_click(move |_, window, cx| {
                                input.update(cx, |state, cx| state.set_value(starter.to_string(), window, cx));
                                pane.update(cx, |this, cx| this.save(false, cx)).ok();
                            })
                        })))
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .children(suggest.clone().map(|lines| {
                                let (input, review) = (input.clone(), review.clone());
                                Button::new("suggest").xsmall().outline().label("± Suggest change").tooltip("Suggest a change: these lines as they are, to edit. GitHub offers to commit it").on_click(move |_, window, cx| {
                                    let Some(lines) = &lines else {
                                        return review.update(cx, |_, cx| cx.emit(Changed::Toast("Those lines aren't loaded: open more of the file around them (e), and try again.".into())));
                                    };
                                    // Where the caret is, on a line of its own; the caret then at the end of its last line.
                                    input.update(cx, |state, cx| {
                                        let text = state.value().to_string();
                                        let before = text.get(..state.cursor().min(text.len())).unwrap_or(&text);
                                        let lead = if before.is_empty() || before.ends_with('\n') { "" } else { "\n" };
                                        state.insert(format!("{lead}```suggestion\n{lines}\n```\n"), window, cx);
                                        let end = state.cursor().saturating_sub(5);
                                        state.set_selected_range(end..end, cx);
                                        state.focus(window, cx);
                                    })
                                })
                            }))
                            .child(div().flex_1().text_xs().text_color(muted).child(if ask { "⌘↵ to ask · esc closes" } else if note { "⌘↵ to add · esc keeps it for later" } else { "⌘↵ to save · esc keeps it for later" }))
                            .child(Button::new("compose-cancel").small().ghost().label("Cancel").on_click(move |_, _, cx| {
                                cancel
                                    .update(cx, |this, cx| {
                                        this.composer = None;
                                        cx.notify();
                                    })
                                    .ok();
                            }))
                            .child(Button::new("compose-save").small().primary().label(if ask { "Ask Claude" } else if note { "Add note" } else { "Save draft" }).on_click(move |_, _, cx| {
                                save.update(cx, |this, cx| this.save(false, cx)).ok();
                            })),
                    )
                    .into_any_element()
            }
        }
    }
}

/// A pane as a child that's kept from the last frame while it has nothing new to show and is where it was: its
/// rows aren't laid out again for a frame something else asked for.
pub fn kept(pane: &Entity<CodePane>) -> impl IntoElement {
    AnyView::from(pane.clone()).cached(StyleRefinement::default().size_full())
}

impl Render for CodePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pids.len() == 1 && self.pids[0] == crate::model::DONE {
            return self.done_page(cx);
        }
        self.keep_follows(window, cx);
        if std::mem::take(&mut self.refocus) {
            if let Some(composer) = &self.composer {
                composer.input.update(cx, |state, cx| state.focus(window, cx));
            }
        }
        self.centre_answer(cx);
        // Where the body is this frame: laid out before the headings in it, which then say where they are.
        let (drawn, me) = (self.drawn.clone(), cx.entity_id());
        let diff = div().relative().size_full().child(canvas(
            move |bounds, window, cx| {
                // The viewer sizes its code by the size it had when last painted, and hears of a new one while the
                // frame is drawn, too late to ask for another: a new or resized viewer asks for it here, or it
                // shows blank space until the pointer moves.
                // And it's this pane that must be drawn again: kept from the last frame otherwise (`kept`), it
                // would go on showing its code at the old size.
                if drawn.borrow_mut().begin(bounds, window.rem_size()) {
                    window.request_animation_frame();
                    cx.defer(move |cx| cx.notify(me));
                }
            },
            |_, _, _, _| {},
        ).absolute().size_full()).child(self.render_diff(window, cx)).into_any_element();
        // The low-signal page says what it is, over its files.
        if self.in_file || self.sections.is_empty() || !self.sections.values().all(|s| s.pid == LOW) {
            return diff;
        }
        let (l, review) = (crate::ui::look(cx), self.review.read(cx));
        let key = super::keys::ACTIONS.iter().find(|a| a.id == "reviewed").and_then(|a| super::keys::keys_of(&review.settings, a).into_iter().next()).map(|k| super::keys::key_name(&k)).unwrap_or_else(|| "a".into());
        v_flex()
            .size_full()
            .child(
                v_flex()
                    .flex_none()
                    .gap(px(6.))
                    .px(px(24.))
                    .pt(px(20.))
                    .pb(px(14.))
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(l.muted).child("LOW-SIGNAL CHANGES"))
                    .child(h_flex().gap(px(10.)).child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child("Skim, don't read")).when(review.is_reviewed(LOW), |row| row.child(div().text_sm().text_color(l.ok).child("✓ reviewed"))))
                    .child(div().max_w(px(720.)).text_color(l.muted).font_family(l.prose.clone()).child(format!("Lockfiles, generated output, whitespace-only edits, binary files and moves without changes. Open anything that looks surprising, then press {key}."))),
            )
            .child(div().flex_1().min_h_0().child(diff))
            .into_any_element()
    }
}

impl CodePane {
    fn render_diff(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (review, sections) = (self.review.clone(), self.sections.clone());
        let (mut annotations, cards) = self.cards(cx);
        // A folded section is its header alone: what sits under its lines waits until it's opened.
        // The page's own notes (its why, the stack's) stay: they're about the page, not the code folded away.
        annotations.retain(|a| {
            let id = a.id().to_string();
            id.starts_with("why:") || id.starts_with("stack:") || id.starts_with("outdated:") || !self.diff.read(cx).is_file_collapsed(a.path())
        });
        // Private notes on lines (an unfinished one too) float beside their line, as the web's do: they take no rows.
        let annotations: Vec<DiffAnnotation> = annotations
            .into_iter()
            .map(|a| match (cards.get(&SharedString::from(a.id().to_string())), a.position()) {
                (Some(card), Some(at)) if card.floats() => DiffAnnotation::float(a.id().clone(), at.clone()),
                _ => a,
            })
            .collect();
        let cards = Rc::new(cards);
        let (pane, card_review) = (cx.weak_entity(), self.review.clone());
        let layer = self.float_layer(cards.clone(), cx);
        let floats = self.floats.clone();
        let header_pane = cx.weak_entity();
        let box_at = self.box_at.clone();
        let in_file = self.in_file;
        // A pane of one page is that page: its header wears the page's badges, as the web's page title does.
        let one_page = self.pids.len() == 1;
        let (drawn, order): (_, Rc<HashMap<String, usize>>) = (self.drawn.clone(), Rc::new(self.pids.iter().enumerate().map(|(i, pid)| (pid.clone(), i)).collect()));
        // Folded sections say what's in them.
        let folded: Rc<HashMap<SharedString, String>> = Rc::new({
            let (r, diff) = (self.review.read(cx), self.diff.read(cx));
            self.sections.values().filter(|s| diff.is_file_collapsed(&s.key)).filter_map(|s| Self::fold_label(r, s).map(|label| (s.key.clone(), label))).collect()
        });
        // A bar beside each changed line, in its colour.
        let bars: Vec<DiffGutterMarker> = {
            let r = self.review.read(cx);
            self.sections
                .values()
                .flat_map(|s| r.hunks_of(&s.pid).into_iter().filter(|h| h.file == s.path).flat_map(|h| &h.lines).filter_map(|l| match l.t.as_str() {
                    "+" => l.n.map(|n| (DiffSide::Modified, n)),
                    "-" => l.o.map(|o| (DiffSide::Original, o)),
                    _ => None,
                }).map(|(side, line)| DiffGutterMarker::new(SharedString::from(format!("bar:{}:{}:{line}", s.key, if side == DiffSide::Modified { "n" } else { "o" })), DiffLinePosition::new(s.key.clone(), side, line as usize)).with_label(if side == DiffSide::Modified { "add" } else { "del" })).collect::<Vec<_>>())
                .collect()
        };
        // The lines you've selected, and the line a jump landed on, wear the accent: before the others, as a line
        // shows the first marker it's given.
        let mut marks: Vec<DiffGutterMarker> = Vec::new();
        let mut tints: Vec<gpui_kit::component::diff::DiffDecoration> = Vec::new();
        if let Some(range) = self.diff.read(cx).selected_lines().filter(|r| r.side() == r.end_side()) {
            marks.extend((range.start()..=range.end()).map(|line| DiffGutterMarker::new(SharedString::from(format!("sel:{line}")), DiffLinePosition::new(range.path().clone(), range.side(), line)).with_label("sel")));
        }
        if let Some((path, line)) = self.review.read(cx).target.clone() {
            if let Some(at) = self.place(&path, DiffSide::Modified, line, cx) {
                tints.push(gpui_kit::component::diff::DiffDecoration::new(DiffLineRange::new(at.path().clone(), DiffSide::Modified, line as usize, line as usize)).with_background(crate::ui::look(cx).warn.opacity(0.15)));
                marks.push(DiffGutterMarker::new("target", at).with_label("sel"));
            }
        }
        marks.extend(bars);
        let bars = marks;
        let bar_sel = crate::ui::look(cx).signal;
        let (bar_add, bar_del) = (crate::ui::look(cx).ok, crate::ui::look(cx).risk);
        let whole_paths: std::collections::HashSet<String> = self.whole.keys().cloned().collect();
        // A deleted file has no lines at the head commit to show.
        let whole_status: HashMap<String, bool> = self.review.read(cx).graph.files.iter().map(|f| (f.path.clone(), f.status != "deleted" && !f.binary)).collect();
        // The symbol under the pointer, lit up wherever else it's used here; and a hand over the code while ⌘ is held.
        let pointed = self.review.read(cx).pointed.read(cx).clone();
        let mut lit: Vec<gpui_kit::component::diff::DiffSpanHighlight> = Vec::new();
        if let Some(symbol) = &pointed.symbol {
            let (review, diff) = (self.review.read(cx), self.diff.read(cx));
            let fill = crate::ui::look(cx).signal.opacity(0.22);
            for section in self.sections.values() {
                for d in review.definitions(&section.path).iter().filter(|d| d.symbol().as_ref() == Some(symbol)) {
                    let at = DiffLinePosition::new(section.key.clone(), DiffSide::Modified, d.line as usize);
                    let Some(text) = self.line_text(section, d.line, cx).filter(|_| diff.has_line(&at)) else { continue };
                    let (start, end) = (bytes_at(&text, d.col), bytes_at(&text, d.col + d.len));
                    if start < end {
                        lit.push(gpui_kit::component::diff::DiffSpanHighlight::new(at, start..end).with_background(fill));
                    }
                }
            }
        }
        let diff = Diff::new(&self.diff)
            .size_full()
            .span_highlights(lit)
            .when(pointed.held, |diff| diff.text_cursor(CursorStyle::PointingHand))
            .on_text_hover({
                let (sections, review) = (self.sections.clone(), self.review.clone());
                move |at, held, _, cx| {
                    let symbol = at.filter(|at| at.position().side() == DiffSide::Modified).and_then(|at| {
                        let section = sections.get(at.position().path())?;
                        let col = at.text().get(..at.offset())?.encode_utf16().count();
                        let line = at.position().line() as u32;
                        review.read(cx).definitions(&section.path).iter().find(|d| d.line == line && col >= d.col && col < d.col + d.len)?.symbol()
                    });
                    let now = crate::model::Pointed { symbol, held: held.platform && at.is_some() };
                    let pointed = review.read(cx).pointed.clone();
                    if *pointed.read(cx) != now {
                        pointed.update(cx, |pointed, cx| {
                            *pointed = now;
                            cx.notify();
                        });
                    }
                }
            })
            // The hunks' own headings are drawn as Bobby's (`Card::Hunk`); the viewer's would say `@@ -1,6 +1,6 @@`.
            .hunk_separator(if self.whole.is_empty() { DiffHunkSeparator::Simple } else { DiffHunkSeparator::Metadata })
            .gutter_markers(bars)
            .decorations(tints)
            .render_gutter_marker(move |marker, _, _| div().size_full().flex().justify_center().child(div().w(px(3.)).h_full().bg(match marker.label().as_ref() {
                "sel" => bar_sel,
                "add" => bar_add,
                _ => bar_del,
            })))
            .annotations(annotations)
            .render_annotation({
                let drawn = self.drawn.clone();
                move |annotation, _, cx| {
                    let id: SharedString = annotation.id().to_string().into();
                    // A floating note's place: where its line is, told to the layer that draws the notes.
                    if annotation.is_float() {
                        let floats = floats.clone();
                        return canvas(move |bounds, _, _| floats.borrow_mut().push((id, bounds)), |_, _, _, _| {}).size_full().into_any_element();
                    }
                    // An ElementId prints as its name: the id each annotation was made with.
                    match cards.iter().find(|(key, _)| ElementId::from((*key).clone()) == *annotation.id()) {
                        // A box you're writing in says where it's drawn, for the canvas to keep it on stage.
                        Some((key, card)) if writing_in(card) => {
                            let at = box_at.clone();
                            div().relative().w_full().child(Self::render_card(&pane, &card_review, key, card, cx)).child(canvas(move |bounds, _, _| *at.borrow_mut() = Some(bounds), |_, _, _, _| {}).absolute().size_full()).into_any_element()
                        }
                        // An open answer notes its size: where it is, under its line, for whether it's in sight when
                        // it comes in, and to centre it.
                        Some((key, card @ Card::Ask { open: true, .. })) => {
                            let (drawn, at) = (drawn.clone(), key.to_string());
                            div().relative().w_full().child(Self::render_card(&pane, &card_review, key, card, cx)).child(canvas(|_, _, _| {}, move |bounds, _, _, _| drawn.borrow_mut().threads.push((at, bounds.size))).absolute().size_full()).into_any_element()
                        }
                        Some((key, card)) => Self::render_card(&pane, &card_review, key, card, cx),
                        None => div().child(id).into_any_element(),
                    }
                }
            })
            .on_add_annotation(cx.listener(|this, range: &DiffLineRange, window, cx| this.compose(range, Kind::Comment, window, cx)))
            // ⌘-click a name: where it's declared and what it is; with shift, where it's used.
            .on_text_click({
                let (sections, review) = (self.sections.clone(), self.review.clone());
                move |at, event, window, cx| {
                    let held = event.modifiers();
                    if !held.platform {
                        return false;
                    }
                    let Some(section) = sections.get(at.position().path()) else { return false };
                    // The old side's unchanged lines are at the PR's head too, a few lines up or down: looked up there.
                    // Removed ones aren't.
                    let mut line = at.position().line() as u32;
                    if at.position().side() != DiffSide::Modified {
                        let model = review.read(cx);
                        let lines: Vec<_> = model.hunks_of(&section.pid).iter().flat_map(|h| h.lines.iter()).collect();
                        let removed = lines.iter().any(|l| l.t == "-" && l.o == Some(line));
                        // Outside the hunks (a file shown whole), as far from its new line as the nearest change above left it.
                        let shift = lines.iter().filter(|l| l.o.is_some_and(|o| o <= line)).filter_map(|l| l.o.zip(l.n)).last().map_or(0, |(o, n)| n as i64 - o as i64);
                        if removed {
                            gpui_kit::component::WindowExt::open_dialog(window, cx, |dialog, _, cx| dialog.w(px(480.)).child(div().text_sm().text_color(crate::ui::look(cx).muted).child("Removed lines can't be inspected yet: this code isn't at the PR's head.")));
                            return true;
                        }
                        line = (line as i64 + shift).max(1) as u32;
                    }
                    // The server counts columns in UTF-16 units; the viewer, in bytes of the line.
                    let col = at.text().get(..at.offset()).map(|before| before.encode_utf16().count()).unwrap_or(0);
                    // The name under the pointer, for the window's title until the server names it.
                    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
                    let text = at.text();
                    let start = text[..at.offset().min(text.len())].rfind(|c: char| !is_word(c)).map_or(0, |i| i + 1);
                    let end = text[start..].find(|c: char| !is_word(c)).map_or(text.len(), |i| start + i);
                    super::dialogs::inspect(review.clone(), section.path.clone(), line, col, text[start..end].to_string(), held.shift, window, cx);
                    true
                }
            })
            // Reading a section makes it the one you're on.
            .on_line_click({
                let (sections, review, pane) = (self.sections.clone(), self.review.clone(), cx.weak_entity());
                move |position, event, window, cx| {
                    let shift = event.modifiers().shift;
                    pane.update(cx, |pane, cx| pane.click_line(position, shift, window, cx)).ok();
                    if let Some(pid) = sections.get(position.path()).map(|s| s.pid.clone()) {
                        review.update(cx, |r, cx| {
                            if r.focus != pid {
                                r.focus_from_code(&pid, cx)
                            }
                        });
                    }
                }
            })
            .render_header(move |file, _, cx| {
                let Some(section) = sections.get(file.path()).cloned() else { return div().into_any_element() };
                let model = review.read(cx);
                let placed = model.get(&section.pid);
                let (title, band, change) = match placed {
                    Some(p) => (p.pl.title.clone(), Some(p.pl.band), model.node_of(&section.pid).is_some_and(GNode::is_change)),
                    None if section.pid == LOW => {
                        // Why it's low-signal: what the extraction said of this file's hunks.
                        let reason = model.graph.hunks.iter().find(|h| h.file == section.path && h.low_signal.is_some()).and_then(|h| h.low_signal.clone());
                        (reason.unwrap_or_else(|| "low-signal".into()), None, true)
                    }
                    None => (String::new(), None, true),
                };
                let can_unfold = model.caps.files && section.pid != LOW && whole_status.get(&section.path).copied().unwrap_or(true);
                let is_whole = whole_paths.contains(&section.path);
                let reviewed = model.is_reviewed(&section.pid);
                let flagged = model.is_flagged(&section.pid);
                let current = model.focus == section.pid;
                let (dir, name) = section.path.rsplit_once('/').map(|(d, n)| (format!("{d}/"), n.to_string())).unwrap_or((String::new(), section.path.clone()));
                let (pid, mark_review) = (section.pid.clone(), review.clone());
                let (focus_pid, focus_review) = (section.pid.clone(), review.clone());
                let l = crate::ui::look(cx);
                let (drawn, ix) = (drawn.clone(), order.get(&section.pid).copied());
                h_flex()
                    .id(SharedString::from(format!("head:{}", section.key)))
                    .relative()
                    .children(ix.map(|ix| canvas(move |bounds, _, _| drawn.borrow_mut().heads.push((ix, bounds)), |_, _, _, _| {}).absolute().size_full()))
                    .flex_1()
                    .min_w_0()
                    .gap(rems(0.5))
                    .font_family(l.sans.clone())
                    .text_size(rems(0.8))
                    .cursor_pointer()
                    // The section you're on wears the accent down its side.
                    .pl(rems(0.4))
                    .border_l_2()
                    .border_color(if current { l.signal } else { l.bg.opacity(0.) })
                    .on_click(move |_, _, cx| focus_review.update(cx, |r, cx| r.set_focus(&focus_pid, None, cx)))
                    .child(crate::ui::glyph(band.unwrap_or(Band::Core), change, &l))
                    .when(placed.is_some_and(|p| p.pl.risk.as_deref() == Some("high")), |head| head.child(div().id(SharedString::from(format!("risk:{}", section.key))).flex_none().size(rems(0.45)).rounded_full().bg(l.risk).tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("High risk").build(window, cx))))
                    .child(div().flex_none().max_w(relative(if in_file { 0.8 } else { 0.5 })).truncate().text_color(if current { l.text } else if reviewed { l.faint } else { l.muted }).when(current, |t| t.font_weight(FontWeight::SEMIBOLD)).child(title))
                    .child(if in_file { div().flex_1().into_any_element() } else { h_flex().min_w_0().flex_1().overflow_hidden().text_size(rems(0.72)).font_family(l.mono.clone()).child(div().truncate().text_color(l.faint).child(dir)).child(div().flex_none().text_color(l.muted).child(name)).children(model.moved_from(&section.path).map(|old| moved(old, rems(0.5), l.faint))).into_any_element() })
                    .children(band.filter(|_| !in_file).map(|b| div().flex_none().px(rems(0.3)).rounded(px(2.)).border_1().border_color(l.line).text_size(rems(0.62)).text_color(l.muted).child(b.label().to_uppercase())))
                    .when(one_page && placed.is_some_and(|p| p.pl.risk.as_deref() == Some("high")), |row| row.child(div().flex_none().px(rems(0.3)).rounded(px(2.)).border_1().border_color(l.risk).text_size(rems(0.62)).text_color(l.risk).child("HIGH RISK")))
                    .children(model.stack_chip(&section.pid).map(|(chip, tip)| {
                        div().id(SharedString::from(format!("chip:{}", section.key))).flex_none().px(rems(0.3)).rounded(px(2.)).border_1().border_color(l.signal).text_size(rems(0.62)).text_color(l.signal).child(chip).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                    }))
                    .when(file.additions() + file.deletions() > 0, |row| {
                        row.child(h_flex().flex_none().gap(rems(0.3)).font_family(l.mono.clone()).text_size(rems(0.72)).child(div().text_color(l.ok).child(format!("+{}", file.additions()))).child(div().text_color(l.risk).child(format!("−{}", file.deletions()))))
                    })
                    .children(folded.get(&section.key).cloned().map(|label| div().flex_none().text_size(rems(0.72)).text_color(l.faint).child(if label.is_empty() { "show".to_string() } else { format!("{label} · show") })))
                    .when(flagged, |row| row.child(div().flex_none().text_color(l.warn).child("⚑")))
                    .when(can_unfold, |row| {
                        let (pane, path) = (header_pane.clone(), section.path.clone());
                        row.child(Button::new(SharedString::from(format!("whole:{}", section.key))).xsmall().ghost().icon(if is_whole { IconName::Minimize } else { IconName::Maximize }).tooltip(if is_whole { "Back to the changed lines alone (e)" } else { "Show the whole file, to open the code between the changes (e)" }).on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            pane.update(cx, |this, cx| this.toggle_whole(path.clone(), cx)).ok();
                        }))
                    })
                    .child(div().id(SharedString::from(format!("mark:{}", section.key))).child(crate::ui::check("Viewed", reviewed, &l)).on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        mark_review.update(cx, |r, cx| r.mark(&pid, (!reviewed).then_some("reviewed"), cx))
                    }))
                    .into_any_element()
            });
        div().relative().size_full().child(diff).child(layer)
    }

    /// The layer the private notes on lines float in, over the code's right edge beside their lines, as the web's
    /// do: each at its line's top, stacked down with a gap so none covers another, and drawn only while its line is.
    /// Laid out after the viewer's rows, which say where the lines are this frame (`floats`), so a note moves with
    /// its line as you scroll, not a frame behind.
    fn float_layer(&self, cards: Rc<HashMap<SharedString, Card>>, cx: &mut Context<Self>) -> impl IntoElement {
        let (floats, pane, review) = (self.floats.clone(), cx.weak_entity(), self.review.clone());
        canvas(
            move |bounds, window, cx| {
                let mut marks = std::mem::take(&mut *floats.borrow_mut());
                marks.sort_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap_or(std::cmp::Ordering::Equal));
                let mut seen = std::collections::HashSet::new();
                marks.retain(|m| seen.insert(m.0.clone()));
                let width = (bounds.size.width * 0.45).min(px(300.));
                let mut below = px(-1e9);
                let mut notes = Vec::new();
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for (id, line) in marks {
                        let Some(card) = cards.get(&id) else { continue };
                        let mut note = Self::render_float(&pane, &review, &id, card, width, cx);
                        let size = note.layout_as_root(size(AvailableSpace::MinContent, AvailableSpace::MinContent), window, cx);
                        let top = line.top().max(below);
                        note.prepaint_at(point(bounds.right() - px(12.) - size.width, top), window, cx);
                        below = top + size.height + px(4.);
                        notes.push(note);
                    }
                });
                notes
            },
            |bounds, notes, window, cx| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for mut note in notes {
                        note.paint(window, cx);
                    }
                })
            },
        )
        .absolute()
        .inset_0()
    }

    /// A private note (or an unfinished one) beside its line: what it is, its lines, when, Continue for an unfinished
    /// one, delete and fold, then its text. Folded, its icon alone, its first words on hover.
    fn render_float(pane: &WeakEntity<Self>, review: &Entity<Review>, id: &SharedString, card: &Card, width: Pixels, cx: &App) -> AnyElement {
        let l = crate::ui::look(cx);
        let tint = cx.theme().magenta;
        let (body, open, wip, start, line, created) = match card {
            Card::Note(n, open) => (n.body.clone(), *open, false, n.start_line, n.line.unwrap_or(0), n.created_at.clone()),
            Card::Draft(d, open) => (d.body.clone(), *open, true, d.start_line, d.line, String::new()),
            _ => return div().into_any_element(),
        };
        let fold = fold_of(pane, id, open);
        if !open {
            let tip = SharedString::from(format!("Your private note: {}", first_words(&body)));
            return div()
                .id(SharedString::from(format!("unfold:{id}")))
                .px(px(5.))
                .py(px(2.))
                .rounded(px(4.))
                .border_1()
                .border_color(tint.opacity(0.35))
                .bg(l.bg.blend(tint.opacity(0.1)))
                .text_color(tint.opacity(0.8))
                .cursor_pointer()
                .block_mouse_except_scroll()
                .on_click(fold)
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                .child(gpui_kit::component::Icon::new(IconName::FileText).size(px(13.)))
                .into_any_element();
        }
        let delete = {
            let (review, gone) = (review.clone(), id.split_once(':').map(|(_, gone)| gone.to_string()).unwrap_or_default());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                review.update(cx, |r, cx| if wip { r.delete_draft(&gone, cx) } else { r.delete_note(&gone, cx) });
            }
        };
        let label = match (wip, start.filter(|s| *s != line)) {
            (true, Some(s)) => format!("unfinished note · L{s}–L{line}"),
            (true, None) => "unfinished note".to_string(),
            (false, Some(s)) => format!("private note · L{s}–L{line}"),
            (false, None) => "private note".to_string(),
        };
        v_flex()
            .id(SharedString::from(format!("float:{id}")))
            .w(width)
            .gap(px(4.))
            .px(px(10.))
            .pt(px(6.))
            .pb(px(8.))
            .rounded(px(4.))
            .border_1()
            .border_color(tint.opacity(0.35))
            .when(wip, |card| card.border_dashed())
            .bg(l.bg.blend(tint.opacity(0.1)))
            .shadow_md()
            .block_mouse_except_scroll()
            .font_family(l.prose.clone())
            .text_size(px(13.))
            .child(
                h_flex()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .text_color(l.muted)
                    .child(div().flex_none().text_color(tint.opacity(0.8)).child(gpui_kit::component::Icon::new(IconName::FileText).size(px(13.))))
                    .child(div().flex_none().child(label))
                    .when(!created.is_empty(), |row| row.child(div().flex_none().child(ago(&created))))
                    .child(div().flex_1())
                    .when(wip, |row| {
                        let (pane, draft) = (pane.clone(), id.trim_start_matches("d:").to_string());
                        row.child(Button::new(SharedString::from(format!("wip:{id}"))).xsmall().ghost().label("Continue").tooltip("Open it again to finish").on_click(move |_, window, cx| {
                            pane.update(cx, |this, cx| this.continue_draft(&draft, window, cx)).ok();
                        }))
                    })
                    .child(Button::new(SharedString::from(format!("del:{id}"))).xsmall().ghost().label("✕").tooltip("Delete").on_click(delete))
                    .child(Button::new(SharedString::from(format!("fold:{id}"))).xsmall().ghost().label("–").tooltip("Collapse").on_click(fold)),
            )
            .child(super::dialogs::claude_md(SharedString::from(format!("body:{id}")), body, review))
            .into_any_element()
    }
}

/// A plain message where a view has nothing to draw.
/// Whether a card holds a box you're writing in: the composer, the file's note, a thread you reply in or edit in.
fn writing_in(card: &Card) -> bool {
    match card {
        Card::Composer { .. } | Card::FileNote(_) => true,
        Card::Thread { comments, reply, edit, .. } => reply.is_some() || edit.as_ref().is_some_and(|(id, _)| comments.iter().any(|c| &c.id == id)),
        _ => false,
    }
}

/// What the composer's box says before you type, by what it writes.
/// A comment as GitHub rendered it, its images, mentions and task lists, when GitHub gave its HTML; else its Markdown,
/// Claude's links to code included. A link opens on GitHub's side; one to code, that code.
pub fn gh_body(id: impl Into<SharedString>, html: Option<&str>, body: String, review: &Entity<Review>) -> TextView {
    match html.filter(|h| !h.trim().is_empty()) {
        Some(html) => TextView::html(id.into(), gh_html(html)).selectable(true).on_link_click(|url, _, _, cx| crate::ui::open_url(url, cx)),
        None => super::dialogs::claude_md(id, body, review),
    }
}

/// GitHub's HTML for a comment, to read here: nothing that runs, a task list's boxes as ☐ and ☑ (shown, not ticked
/// from here; the viewer has no checkboxes), and links and images relative to GitHub made whole.
pub fn gh_html(html: &str) -> String {
    use std::sync::LazyLock;
    static DROP: LazyLock<regex::Regex> = LazyLock::new(|| {
        let tags = ["script", "style", "iframe", "object", "embed", "form", "template", "noscript", "button", "textarea", "select"];
        regex::Regex::new(&format!("(?is){}", tags.map(|t| format!(r"<{t}\b.*?</{t}\s*>")).join("|"))).unwrap()
    });
    static BOX: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<input\b[^>]*>").unwrap());
    static ROOTED: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"(?i)\b(href|src)="/([^/"])"#).unwrap());
    let html = DROP.replace_all(html, "");
    let html = BOX.replace_all(&html, |c: &regex::Captures| if c[0].to_lowercase().contains("checked") { "☑ " } else { "☐ " });
    ROOTED.replace_all(&html, "$1=\"https://github.com/$2").into_owned()
}

/// Where a UTF-16 column falls in a line, in bytes: the server counts the first way, the viewer the second.
fn bytes_at(text: &str, col: usize) -> usize {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        if units >= col {
            return at;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// A comment's first words, for one that's folded.
/// A comment's text with its suggestion as the change it asks for: lines `from..=to` of the new file as they are,
/// then as suggested. The text as it is when it holds no suggestion, or the lines aren't in the diff.
pub fn suggestion_md(body: &str, hunks: &[crate::api::GHunk], path: &str, from: u32, to: u32) -> String {
    let Some(start) = body.find("```suggestion") else { return body.to_string() };
    let now: Vec<&str> = hunks.iter().filter(|h| h.file == path).flat_map(|h| &h.lines).filter(|l| l.t != "-" && l.n.is_some_and(|n| n >= from && n <= to)).map(|l| l.s.as_str()).collect();
    let rest = &body[start..];
    let open_end = rest.find('\n').map_or(rest.len(), |i| i + 1);
    let Some(close) = rest[open_end..].find("```").map(|i| open_end + i).filter(|_| !now.is_empty()) else { return body.to_string() };
    let suggested = rest[open_end..close].trim_end_matches('\n');
    let block = format!("\n\n**Suggested change**\n```diff\n{}\n{}\n```", now.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"), suggested.lines().map(|l| format!("+ {l}")).collect::<Vec<_>>().join("\n"));
    format!("{}{block}{}", &body[..start], &rest[(close + 3).min(rest.len())..])
}

/// Text with each link as its words: `[L2](https://…)` as L2.
fn unlinked(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some((words, after)) = rest[open + 1..].split_once("](") else { break };
        let Some(close) = after.find(')') else { break };
        plain.push_str(&rest[..open]);
        plain.push_str(words);
        rest = &after[close + 1..];
    }
    plain.push_str(rest);
    plain
}

fn first_words(body: &str) -> String {
    let line = body.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let plain = unlinked(line);
    let line = plain.as_str();
    if line.chars().count() > 120 { format!("{}…", line.chars().take(120).collect::<String>()) } else { line.to_string() }
}

/// A click that folds a card, or opens it again.
fn fold_of(pane: &WeakEntity<CodePane>, key: &SharedString, open: bool) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (pane, key) = (pane.clone(), key.to_string());
    move |_, _, cx| {
        pane.update(cx, |this, cx| {
            this.folds.insert(key.clone(), !open);
            cx.notify();
        })
        .ok();
    }
}

fn placeholder(kind: Kind) -> &'static str {
    match kind {
        Kind::Ask => "What do you want to know about these lines? Claude checks the code around them; only you see it",
        Kind::Note => "A private note: only you see it, and it's never posted to GitHub",
        Kind::Comment => "Leave a comment: saved as a draft for your review",
    }
}

pub fn empty(text: impl Into<SharedString>, cx: &App) -> Div {
    v_flex().size_full().items_center().justify_center().text_color(cx.theme().muted_foreground).child(text.into())
}

/// "⋯ more above" or "⋯ more below" a hunk: 12 lines of its file a click.
fn more_button(id: SharedString, label: &'static str, hover: Hsla, on: impl Fn(&mut App) + 'static) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .hover(move |t| t.text_color(hover))
        .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("12 more lines of the file · e opens 10 around every change").build(window, cx))
        .on_click(move |_, _, cx| on(cx))
        .child(label)
}

/// A thread just gone to (with `N`, or a notice's Show answer): a ring that holds, then fades.
fn flashed<E: Styled + IntoElement + 'static>(card: E, key: &str, model: &Review, cx: &App) -> AnyElement {
    // None with motion off, as the web stops every animation.
    let moves = crate::ui::moves(model.setting("motion", "system"));
    match model.reveal_thread.as_ref().filter(|(id, at)| moves && id == key && at.elapsed() < std::time::Duration::from_millis(1400)) {
        Some((id, at)) => {
            let signal = crate::ui::look(cx).signal;
            card.with_animation(SharedString::from(format!("flash:{id}:{at:?}")), Animation::new(std::time::Duration::from_millis(1400)), move |card, t| {
                let alpha = if t < 0.4 { 0.35 } else { 0.35 * (1. - (t - 0.4) / 0.6) };
                card.shadow(vec![BoxShadow { color: signal.opacity(alpha), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(3.), inset: false }])
            })
            .into_any_element()
        }
        None => card.into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::gh_html;

    #[test]
    fn github_html_reads_here() {
        let html = r#"<ul class="contains-task-list"><li class="task-list-item"><input type="checkbox" id="" disabled="" class="task-list-item-checkbox" checked=""> done</li><li class="task-list-item"><input type="checkbox" id="" disabled="" class="task-list-item-checkbox"> open</li></ul><p><a class="user-mention" href="/angrybayblade">@angrybayblade</a> <img src="/x.png"><script>alert(1)</script></p>"#;
        let out = gh_html(html);
        assert!(out.contains("☑  done") && out.contains("☐  open"), "{out}");
        assert!(out.contains(r#"href="https://github.com/angrybayblade""#) && out.contains(r#"src="https://github.com/x.png""#), "{out}");
        assert!(!out.contains("script") && !out.contains("<input"), "{out}");
    }
}
