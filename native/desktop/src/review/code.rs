//! The shared code page: pages of the walk as sections of one diff viewer, each under a header that says what it
//! is and why it's here (native/WEBAPP.md §5). Views differ in which pages they hand it.
use crate::api::{Band, GNode};
use crate::model::{Changed, Review, LOW};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::diff::{Diff, DiffAnnotation, DiffFile, DiffHunkSeparator, DiffMode, DiffState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use std::rc::Rc;

/// One section of the viewer: a page's code in one file.
#[derive(Clone)]
pub struct Section {
    /// The viewer's name for it: `<pid>/<path>`, so two pages of one file are two sections.
    pub key: SharedString,
    pub pid: String,
    pub path: String,
}

pub struct CodePane {
    review: Entity<Review>,
    pids: Vec<String>,
    sections: Rc<HashMap<SharedString, Section>>,
    pub diff: Entity<DiffState>,
    _subscriptions: Vec<Subscription>,
}

pub fn glyph(band: Band, change: bool) -> &'static str {
    match (band, change) {
        (Band::Core, _) => "◆",
        (_, true) => "●",
        _ => "○",
    }
}

fn mode_of(review: &Review) -> DiffMode {
    if review.setting("diffLayout", "inline") == "split" { DiffMode::Split } else { DiffMode::Unified }
}

/// A page's code as the viewer's files: one per file it touches (a page is one file's, but the low-signal page is
/// every low-signal hunk).
fn files_of(review: &Review, pid: &str) -> Vec<(Section, DiffFile)> {
    let mut out = Vec::new();
    if let Some(GNode::Context { location, snippet, .. }) = review.node_of(pid) {
        let key: SharedString = format!("{pid}/{}", location.path).into();
        let text = snippet.lines.join("\n");
        out.push((Section { key: key.clone(), pid: pid.into(), path: location.path.clone() }, DiffFile::excerpts(key, [(snippet.start as usize, text.as_str())])));
        return out;
    }
    let mut by_file: Vec<(&str, String)> = Vec::new();
    for hunk in review.hunks_of(pid) {
        if by_file.last().is_none_or(|(file, _)| *file != hunk.file) {
            by_file.push((&hunk.file, String::new()));
        }
        let patch = &mut by_file.last_mut().unwrap().1;
        let (mut old, mut new) = (0, 0);
        for line in &hunk.lines {
            old += (line.t != "+") as u32;
            new += (line.t != "-") as u32;
        }
        let context = hunk.header.splitn(3, "@@").nth(2).unwrap_or("").trim();
        patch.push_str(&format!("@@ -{},{old} +{},{new} @@ {context}\n", hunk.old_start, hunk.new_start));
        for line in &hunk.lines {
            patch.push_str(&line.t);
            patch.push_str(&line.s);
            patch.push('\n');
        }
    }
    for (file, hunks) in by_file {
        let key = format!("{pid}/{file}");
        let patch = format!("--- a/{key}\n+++ b/{key}\n{hunks}");
        match DiffFile::parse(&patch) {
            Ok(files) => out.extend(files.into_iter().map(|f| (Section { key: f.path().clone(), pid: pid.into(), path: file.to_string() }, f))),
            Err(error) => eprintln!("bobby: {file} didn't read as a diff: {error:?}"),
        }
    }
    out
}

impl CodePane {
    pub fn new(review: Entity<Review>, pids: Vec<String>, cx: &mut Context<Self>) -> Self {
        let (sections, files, mode) = Self::build(review.read(cx), &pids);
        let diff = cx.new(|cx| DiffState::new(files, cx).with_mode(mode));
        let subscription = cx.subscribe(&review, |this: &mut Self, review, change: &Changed, cx| match change {
            Changed::Settings => {
                let mode = mode_of(review.read(cx));
                this.diff.update(cx, |diff, cx| {
                    if diff.mode() != mode {
                        diff.set_mode(mode, cx);
                    }
                });
                cx.notify();
            }
            Changed::Marks | Changed::Comments => cx.notify(),
            _ => {}
        });
        Self { review, pids, sections: Rc::new(sections), diff, _subscriptions: vec![subscription] }
    }

    fn build(review: &Review, pids: &[String]) -> (HashMap<SharedString, Section>, Vec<DiffFile>, DiffMode) {
        let (mut sections, mut files) = (HashMap::new(), Vec::new());
        for pid in pids {
            for (section, file) in files_of(review, pid) {
                sections.insert(section.key.clone(), section);
                files.push(file);
            }
        }
        (sections, files, mode_of(review))
    }

    pub fn pages(&self) -> &[String] {
        &self.pids
    }

    /// Shows other pages.
    pub fn set_pages(&mut self, pids: Vec<String>, cx: &mut Context<Self>) {
        let (sections, files, _) = Self::build(self.review.read(cx), &pids);
        self.pids = pids;
        self.sections = Rc::new(sections);
        self.diff.update(cx, |diff, cx| diff.set_files(files, cx));
        cx.notify();
    }

    /// Scrolls to a page's first section.
    pub fn reveal(&mut self, pid: &str, cx: &mut Context<Self>) {
        let prefix = format!("{pid}/");
        let key = self.diff.read(cx).files().iter().map(|f| f.path().clone()).find(|path| path.starts_with(&prefix));
        if let Some(key) = key {
            self.diff.update(cx, |diff, cx| diff.scroll_to_file(&key, cx));
        }
    }
}

impl Render for CodePane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (review, sections) = (self.review.clone(), self.sections.clone());
        let why_sections = self.sections.clone();
        let why_review = self.review.clone();
        // Why each page is here, under its header.
        let annotations: Vec<DiffAnnotation> = {
            let review = self.review.read(cx);
            self.diff.read(cx).files().iter().filter(|f| self.sections.get(f.path()).and_then(|s| review.get(&s.pid)).is_some_and(|p| !p.pl.why.is_empty())).map(|f| DiffAnnotation::file(SharedString::from(format!("why:{}", f.path())), f.path().clone())).collect()
        };
        Diff::new(&self.diff)
            .size_full()
            .hunk_separator(DiffHunkSeparator::Metadata)
            .annotations(annotations)
            .render_annotation(move |annotation, _, cx| {
                let why = why_sections.get(annotation.path()).and_then(|s| why_review.read(cx).get(&s.pid)).map(|p| p.pl.why.clone()).unwrap_or_default();
                div().px_3().py_1p5().text_sm().text_color(cx.theme().muted_foreground).font_family(cx.theme().font_family.clone()).child(why)
            })
            .render_header(move |file, _, cx| {
                let Some(section) = sections.get(file.path()).cloned() else { return div().into_any_element() };
                let model = review.read(cx);
                let theme = cx.theme();
                let (muted, ok, danger, focus) = (theme.muted_foreground, theme.green, theme.red, theme.link);
                let placed = model.get(&section.pid);
                let (title, band, change) = match placed {
                    Some(p) => (p.pl.title.clone(), Some(p.pl.band), model.node_of(&section.pid).is_some_and(GNode::is_change)),
                    None if section.pid == LOW => ("Low-signal changes".to_string(), None, true),
                    None => (String::new(), None, true),
                };
                let reviewed = model.is_reviewed(&section.pid);
                let flagged = model.is_flagged(&section.pid);
                let current = model.focus == section.pid;
                let (dir, name) = section.path.rsplit_once('/').map(|(d, n)| (format!("{d}/"), n.to_string())).unwrap_or((String::new(), section.path.clone()));
                let (pid, mark_review) = (section.pid.clone(), review.clone());
                let (focus_pid, focus_review) = (section.pid.clone(), review.clone());
                h_flex()
                    .id(SharedString::from(format!("head:{}", section.key)))
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .font_family(theme.font_family.clone())
                    .text_sm()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| focus_review.update(cx, |r, cx| r.set_focus(&focus_pid, None, cx)))
                    .child(div().text_color(if current { focus } else { muted }).child(glyph(band.unwrap_or(Band::Core), change)))
                    .child(div().flex_none().max_w(relative(0.5)).truncate().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(h_flex().min_w_0().flex_1().text_xs().font_family(theme.mono_font_family.clone()).child(div().truncate().text_color(muted).child(dir)).child(div().flex_none().child(name)))
                    .children(band.map(|b| div().flex_none().px_1p5().rounded_full().border_1().border_color(theme.border).text_xs().text_color(muted).child(b.label())))
                    .when(file.additions() + file.deletions() > 0, |row| {
                        row.child(h_flex().flex_none().gap_1().text_xs().child(div().text_color(ok).child(format!("+{}", file.additions()))).child(div().text_color(danger).child(format!("−{}", file.deletions()))))
                    })
                    .when(flagged, |row| row.child(div().flex_none().text_color(theme.yellow).child("⚑")))
                    .child(
                        Button::new(SharedString::from(format!("mark:{}", section.key)))
                            .xsmall()
                            .icon(IconName::Check)
                            .when(reviewed, |b| b.success())
                            .when(!reviewed, |b| b.outline())
                            .tooltip(if reviewed { "Reviewed. Click to unmark" } else { "Mark this page reviewed" })
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                mark_review.update(cx, |r, cx| r.mark(&pid, (!reviewed).then_some("reviewed"), cx))
                            }),
                    )
                    .into_any_element()
            })
    }
}

/// A plain message where a view has nothing to draw.
pub fn empty(text: impl Into<SharedString>, cx: &App) -> Div {
    v_flex().size_full().items_center().justify_center().text_color(cx.theme().muted_foreground).child(text.into())
}
