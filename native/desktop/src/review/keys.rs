//! Every action with its keys: the web app's defaults, your own from the settings (`keys`, in the web app's
//! spelling, so one set of bindings serves both), and the editor that changes them (native/WEBAPP.md §7).
use super::*;
use crate::model::Review;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Sizable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use serde_json::{json, Value};

/// An action: its id in the settings, what it does, its group in the lists, its default keys, and how to make it.
pub struct Bound {
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    pub keys: &'static [&'static str],
    make: fn() -> Box<dyn Action>,
}

macro_rules! bound {
    ($id:literal, $title:literal, $group:literal, [$($key:literal),*], $action:ident) => {
        Bound { id: $id, title: $title, group: $group, keys: &[$($key),*], make: || Box::new($action) }
    };
}

pub const ACTIONS: &[Bound] = &[
    bound!("next", "Next page", "Moving", ["j", " "], Next),
    bound!("prev", "Previous page", "Moving", ["k"], Prev),
    bound!("left", "Back along an edge: in Diff, a node that leads into this one (Outline: parent)", "Moving", ["ArrowLeft"], Left),
    bound!("right", "On along an edge: in Diff, a node this one leads into (Outline: first nested page)", "Moving", ["ArrowRight"], Right),
    bound!("up", "Previous page at the same level (Outline: row; Diff: the node above)", "Moving", ["ArrowUp"], Up),
    bound!("down", "Next page at the same level (Outline: row; Diff: the node below)", "Moving", ["ArrowDown"], Down),
    bound!("treeUp", "As ↑", "Moving", ["Shift+ArrowUp"], TreeUp),
    bound!("treeDown", "As ↓", "Moving", ["Shift+ArrowDown"], TreeDown),
    bound!("back", "Back: in Diff, the node you were on before (elsewhere, as ←)", "Moving", ["Shift+ArrowLeft"], Back),
    bound!("forth", "Forth: in Diff, the node you came back from (elsewhere, as →)", "Moving", ["Shift+ArrowRight"], Forth),
    bound!("nextCore", "Next core", "Moving", ["J"], NextCore),
    bound!("prevCore", "Previous core", "Moving", ["K"], PrevCore),
    bound!("entry", "Back to the entry point, where a load starts", "Moving", ["!"], Entry),
    bound!("nextUnreviewed", "Next unreviewed page", "Moving", ["n"], NextUnreviewed),
    bound!("nextFlagged", "Next flagged page", "Moving", ["F"], NextFlagged),
    bound!("nextUnresolved", "Next unresolved GitHub thread", "Moving", ["N"], NextUnresolved),
    bound!("zoomIn", "Zoom in: overview → core → page", "Moving", ["Enter", "+", "="], ZoomIn),
    bound!("zoomOut", "Zoom out (esc also closes what's open first)", "Moving", ["Escape", "-", "_"], ZoomOut),
    bound!("focus", "Focus mode: what you're on fills the screen; again to go back", "Reading", ["f"], Fill),
    bound!("fit", "Fit: the file you're on, as wide as it goes with its top at the top (as a double-click in the file tree); again to go back", "Reading", ["d"], Fit),
    bound!("fullScreen", "Details: the page on its own, with what it relies on and affects; again to go back", "Reading", ["g"], FullScreen),
    bound!("expand", "Open collapsed code, then more context", "Reading", ["e"], Expand),
    bound!("nextView", "Next view, to the right: Conversation, Map, Lens, Outline, Flow, Diff", "Reading", ["v", "Ctrl+."], NextView),
    bound!("prevView", "Previous view, to the left", "Reading", ["Ctrl+,"], PrevView),
    bound!("view:conversation", "Switch to Conversation", "Reading", ["Ctrl+1"], ViewConversation),
    bound!("view:map", "Switch to Map", "Reading", ["Ctrl+2"], ViewMap),
    bound!("view:lens", "Switch to Lens", "Reading", ["Ctrl+3"], ViewLens),
    bound!("view:outline", "Switch to Outline", "Reading", ["Ctrl+4"], ViewOutline),
    bound!("view:flow", "Switch to Flow", "Reading", ["Ctrl+5"], ViewFlow),
    bound!("view:diff", "Switch to Diff", "Reading", ["Ctrl+6"], ViewDiff),
    bound!("layout", "Diff layout: inline or split", "Reading", ["l"], Layout),
    bound!("files", "Show or hide the file tree", "Reading", ["t"], Files),
    bound!("tests", "Show or hide test files, in every view", "Reading", ["T"], Tests),
    bound!("generated", "Show or hide generated files, in every view", "Reading", ["G"], Generated),
    bound!("untouched", "Show or hide unchanged code the changes rely on or affect, in every view", "Reading", ["U"], Untouched),
    bound!("comments", "Show or collapse every comment in the PR", "Reading", ["C"], Comments),
    bound!("reviewed", "Looks good: mark reviewed and move on", "Reviewing", ["a"], Reviewed),
    bound!("unmark", "Un-mark this page", "Reviewing", ["u"], Unmark),
    bound!("flag", "Flag or unflag, to come back to", "Reviewing", ["x"], Flag),
    bound!("lineDown", "Select the next line, to comment on", "Reviewing", ["]"], LineDown),
    bound!("lineUp", "Select the previous line", "Reviewing", ["["], LineUp),
    bound!("lineDownMore", "Grow the selection down", "Reviewing", ["}"], LineDownMore),
    bound!("lineUpMore", "Grow the selection up", "Reviewing", ["{"], LineUpMore),
    bound!("ask", "Ask Claude about the selected lines (else the likeliest)", "Reviewing", ["q"], AskClaude),
    bound!("claudeReview", "Review with Claude: what it's doing, or its findings once it's done", "Reviewing", ["Q"], ClaudeReview),
    bound!("comment", "Comment on a line (the selected ones, else the likeliest)", "Reviewing", ["c"], Comment),
    bound!("note", "Private note on a line: only you see it", "Reviewing", ["m"], Note),
    bound!("notes", "Your notes", "Reviewing", ["M"], NotesDialog),
    bound!("park", "Park a thought, shown when you return", "Reviewing", ["p"], ParkThought),
    bound!("submit", "Submit review", "Reviewing", ["s"], Submit),
    bound!("switchTree", "Switch to Claude's tree, when it's ready", "Bobby", ["R"], SwitchTree),
    bound!("settings", "Settings", "Bobby", [","], OpenSettings),
    bound!("help", "All keys", "Bobby", ["?"], Help),
];

/// An action's keys: yours if you've set them, else its defaults.
pub fn keys_of(settings: &Value, action: &Bound) -> Vec<String> {
    match settings.get("keys").and_then(|k| k.get(action.id)).and_then(Value::as_array) {
        Some(own) => own.iter().filter_map(|k| k.as_str().map(str::to_string)).collect(),
        None => action.keys.iter().map(|k| k.to_string()).collect(),
    }
}

/// An action's keys as their caps read; none when it's unbound.
pub fn caps(settings: &Value, id: &str) -> Vec<String> {
    ACTIONS.iter().find(|a| a.id == id).map(|a| keys_of(settings, a).iter().map(|k| key_name(k)).collect()).unwrap_or_default()
}

/// An action's first key, as its cap reads; empty when it's unbound.
pub fn cap(settings: &Value, id: &str) -> String {
    caps(settings, id).into_iter().next().unwrap_or_default()
}

/// Your key for the layout of every file, as its cap reads: kept as the keys are bound, for tooltips drawn far from
/// the settings.
struct LayoutKey(String);
impl Global for LayoutKey {}

/// What a file's layout button says: what it does, and your key for doing it to every file, when you have one.
pub fn layout_tip(split: bool, cx: &App) -> String {
    let what = if split { "Show this file inline" } else { "Show this file split" };
    let key = cx.try_global::<LayoutKey>().map(|k| k.0.clone()).unwrap_or_default();
    if key.is_empty() { what.to_string() } else { format!("{what} · {key} for every file") }
}

/// The action with this id, to run.
pub fn make(id: &str) -> Option<Box<dyn Action>> {
    ACTIONS.iter().find(|a| a.id == id).map(|a| (a.make)())
}

/// A key in the web app's spelling (`J`, `Shift+ArrowLeft`, `Ctrl+1`, ` `) as GPUI spells it.
fn keystroke_of(key: &str) -> String {
    let named = |k: &str| match k {
        " " => "space".to_string(),
        "ArrowLeft" => "left".into(),
        "ArrowRight" => "right".into(),
        "ArrowUp" => "up".into(),
        "ArrowDown" => "down".into(),
        "Escape" => "escape".into(),
        other if other.chars().count() > 1 => other.to_lowercase(),
        other => match other.chars().next() {
            Some(c) if c.is_alphabetic() && c.is_uppercase() => format!("shift-{}", c.to_lowercase()),
            _ => other.to_string(),
        },
    };
    if let Some(rest) = key.strip_prefix("Ctrl+") {
        format!("ctrl-{}", named(rest))
    } else if let Some(rest) = key.strip_prefix("Shift+") {
        format!("shift-{}", named(rest))
    } else {
        named(key)
    }
}

/// A pressed key in the web app's spelling; none for one that can't be bound.
fn spelling_of(stroke: &Keystroke) -> Option<String> {
    let m = &stroke.modifiers;
    if m.platform || m.alt || (m.control && m.shift) || matches!(stroke.key.as_str(), "tab" | "shift" | "control" | "alt" | "capslock" | "") {
        return None;
    }
    let named = match stroke.key.as_str() {
        "space" => Some(" "),
        "left" => Some("ArrowLeft"),
        "right" => Some("ArrowRight"),
        "up" => Some("ArrowUp"),
        "down" => Some("ArrowDown"),
        "escape" => Some("Escape"),
        "enter" => Some("Enter"),
        "backspace" => Some("Backspace"),
        "delete" => Some("Delete"),
        _ => None,
    };
    if m.control {
        return (stroke.key != "k").then(|| format!("Ctrl+{}", named.unwrap_or(&stroke.key)));
    }
    match named {
        Some(" ") => Some(" ".into()),
        Some(name) => Some(if m.shift { format!("Shift+{name}") } else { name.to_string() }),
        // A printed character already carries its shift.
        None => Some(stroke.key_char.clone().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| if m.shift { stroke.key.to_uppercase() } else { stroke.key.clone() })),
    }
}

/// How a key reads on a cap: `shift ←`, `ctrl 1`, `space`.
pub fn key_name(key: &str) -> String {
    let one = |k: &str| match k {
        " " => "space".to_string(),
        "Enter" => "enter".into(),
        "Escape" => "esc".into(),
        "ArrowLeft" => "←".into(),
        "ArrowRight" => "→".into(),
        "ArrowUp" => "↑".into(),
        "ArrowDown" => "↓".into(),
        "!" => "shift 1".into(),
        "Tab" => "tab".into(),
        "Backspace" => "⌫".into(),
        "Delete" => "del".into(),
        other => other.to_string(),
    };
    if let Some(rest) = key.strip_prefix("Ctrl+") {
        format!("ctrl {}", one(rest))
    } else if let Some(rest) = key.strip_prefix("Shift+") {
        format!("shift {}", one(rest))
    } else {
        one(key)
    }
}

/// Binds every action's keys, by the settings. Later bindings win, so binding again after a change is enough; a
/// key an action no longer has is bound to nothing, unless another action has taken it.
pub fn bind(settings: &Value, cx: &mut App) {
    let on = Some("Review && !Input");
    let mut keys: Vec<KeyBinding> = Vec::new();
    let taken: std::collections::HashSet<String> = ACTIONS.iter().flat_map(|a| keys_of(settings, a)).collect();
    // A shifted named key that nothing is bound to (shift+enter) does what the key alone does.
    let named = |k: &str| k == " " || (k.chars().count() > 1 && !k.contains('+'));
    let shifted: Vec<(String, &Bound)> = ACTIONS.iter().flat_map(|a| keys_of(settings, a).into_iter().filter(|k| named(k)).map(move |k| (format!("Shift+{k}"), a))).filter(|(k, _)| !taken.contains(k)).collect();
    let live: std::collections::HashSet<String> = taken.iter().cloned().chain(shifted.iter().map(|(k, _)| k.clone())).collect();
    // Every key bound since the app started, yours included: one that no action has any more is bound to nothing.
    thread_local! {
        static EVER: std::cell::RefCell<std::collections::BTreeSet<String>> = const { std::cell::RefCell::new(std::collections::BTreeSet::new()) };
    }
    let ever: Vec<String> = EVER.with(|ever| {
        let mut ever = ever.borrow_mut();
        ever.extend(live.iter().cloned());
        ever.iter().cloned().collect()
    });
    for key in ever.iter().filter(|k| !live.contains(*k) && !ACTIONS.iter().any(|a| a.keys.contains(&k.as_str()))) {
        if let Ok(binding) = KeyBinding::load(&keystroke_of(key), Box::new(NoAction), on.map(|c| KeyBindingContextPredicate::parse(c).unwrap().into()), false, None, &*cx) {
            keys.push(binding);
        }
    }
    for action in ACTIONS {
        for key in action.keys.iter().filter(|k| !live.contains(**k)) {
            if let Ok(binding) = KeyBinding::load(&keystroke_of(key), Box::new(NoAction), on.map(|c| KeyBindingContextPredicate::parse(c).unwrap().into()), false, None, &*cx) {
                keys.push(binding);
            }
        }
    }
    for (key, action) in &shifted {
        for context in ["Review && !Input", "Diff"].iter().take(if key.contains("Arrow") { 2 } else { 1 }) {
            if let Ok(binding) = KeyBinding::load(&keystroke_of(key), (action.make)(), Some(KeyBindingContextPredicate::parse(context).unwrap().into()), false, None, &*cx) {
                keys.push(binding);
            }
        }
    }
    for action in ACTIONS {
        for key in keys_of(settings, action) {
            let stroke = keystroke_of(&key);
            keys.push(KeyBinding::load(&stroke, (action.make)(), on.map(|c| KeyBindingContextPredicate::parse(c).unwrap().into()), false, None, &*cx).unwrap_or_else(|_| KeyBinding::new("f24", NoAction, on)));
            // The arrows move through the walk, not the code: bound on the code viewer too, where they'd scroll.
            if key.contains("Arrow") {
                if let Ok(binding) = KeyBinding::load(&stroke, (action.make)(), Some(KeyBindingContextPredicate::parse("Diff").unwrap().into()), false, None, &*cx) {
                    keys.push(binding);
                }
            }
        }
    }
    keys.extend([
        KeyBinding::new("cmd-[", GoHome, Some("Review")),
        KeyBinding::new("cmd-k", Palette, Some("Review")),
        KeyBinding::new("cmd-=", CanvasIn, Some("Review")),
        KeyBinding::new("cmd--", CanvasOut, Some("Review")),
        KeyBinding::new("cmd-0", CanvasFrame, Some("Review")),
    ]);
    cx.set_global(LayoutKey(cap(settings, "layout")));
    cx.bind_keys(keys);
}

/// The keys editor: every action with its keys; + takes the next key you press.
pub struct KeysEditor {
    review: Entity<Review>,
    focus: FocusHandle,
    /// The action waiting for a key.
    recording: Option<&'static str>,
    said: Option<String>,
}

impl KeysEditor {
    pub fn open(review: Entity<Review>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self { review, focus: cx.focus_handle(), recording: None, said: None });
        let focus = view.read(cx).focus.clone();
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                focus.focus(window, cx);
            }
            dialog.title("Keyboard shortcuts").w(px(720.)).child(view.clone())
        });
    }

    /// Saves an action's keys, taking any of them from the action that had it, and binds them.
    fn set(&mut self, id: &'static str, keys: Vec<String>, cx: &mut Context<Self>) {
        let mut all = self.review.read(cx).settings.get("keys").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
        let settings = self.review.read(cx).settings.clone();
        for other in ACTIONS.iter().filter(|a| a.id != id) {
            let theirs = keys_of(&settings, other);
            if theirs.iter().any(|k| keys.contains(k)) {
                let left: Vec<String> = theirs.into_iter().filter(|k| !keys.contains(k)).collect();
                self.said = Some(format!("{} was bound to {}; it's here now.{}", keys.iter().map(|k| key_name(k)).collect::<Vec<_>>().join(", "), other.title, if left.is_empty() { " That action has no key left." } else { "" }));
                all[other.id] = json!(left);
            }
        }
        all[id] = json!(keys);
        // Only what differs from the defaults is kept.
        if let Some(map) = all.as_object_mut() {
            map.retain(|id, keys| ACTIONS.iter().find(|a| a.id == id).is_some_and(|a| json!(a.keys) != *keys));
        }
        self.review.update(cx, |r, cx| r.save_settings(json!({ "keys": all }), cx));
        let settings = self.review.read(cx).settings.clone();
        bind(&settings, cx);
        cx.notify();
    }
}

impl Render for KeysEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = crate::ui::look(cx);
        let settings = self.review.read(cx).settings.clone();
        let mut list = v_flex().id("keys").max_h(px(520.)).overflow_y_scrollbar().gap_1();
        let mut group = "";
        for action in ACTIONS {
            if action.group != group {
                group = action.group;
                list = list.child(div().pt_2().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(l.muted).child(group.to_uppercase()));
            }
            let keys = keys_of(&settings, action);
            let changed = json!(keys) != json!(action.keys);
            let recording = self.recording == Some(action.id);
            let id = action.id;
            let mut row = h_flex().gap_2().text_sm().child(div().flex_1().min_w_0().truncate().child(action.title));
            for key in &keys {
                let (rest, gone): (Vec<String>, String) = (keys.iter().filter(|k| *k != key).cloned().collect(), key.clone());
                row = row.child(
                    h_flex().flex_none().gap_1().child(crate::ui::kbd(key_name(key), &l)).child(div().id(SharedString::from(format!("x:{id}:{gone}"))).text_xs().text_color(l.faint).cursor_pointer().hover(|x| x.text_color(l.risk)).child("✕").on_click(cx.listener(move |this, _, _, cx| this.set(id, rest.clone(), cx)))),
                );
            }
            if keys.is_empty() {
                row = row.child(div().flex_none().text_xs().text_color(l.faint).child("unbound"));
            }
            row = row.child(if recording {
                div().flex_none().text_xs().text_color(l.signal).child("press a key… esc to cancel").into_any_element()
            } else {
                Button::new(SharedString::from(format!("add:{id}"))).xsmall().ghost().label("+").on_click(cx.listener(move |this, _, window, cx| {
                    this.recording = Some(id);
                    this.said = None;
                    this.focus.focus(window, cx);
                    cx.notify();
                })).into_any_element()
            });
            if changed {
                let defaults: Vec<String> = action.keys.iter().map(|k| k.to_string()).collect();
                row = row.child(Button::new(SharedString::from(format!("reset:{id}"))).xsmall().ghost().label("reset").on_click(cx.listener(move |this, _, _, cx| this.set(id, defaults.clone(), cx))));
            }
            list = list.child(row);
        }
        v_flex()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let Some(id) = this.recording else { return };
                cx.stop_propagation();
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.shift {
                    this.recording = None;
                    return cx.notify();
                }
                // A key that can't be bound (tab, ⌘ or ⌥ with a key) is passed over: it still waits for one that can.
                let Some(key) = spelling_of(&event.keystroke) else { return };
                this.recording = None;
                let settings = this.review.read(cx).settings.clone();
                let mut keys = ACTIONS.iter().find(|a| a.id == id).map(|a| keys_of(&settings, a)).unwrap_or_default();
                if !keys.contains(&key) {
                    keys.push(key);
                }
                this.set(id, keys, cx)
            }))
            .gap_2()
            .child(div().text_sm().text_color(l.muted).child("Click + and press a key to bind it; a key bound elsewhere moves here. Saved for every review."))
            .children(self.said.clone().map(|said| div().text_sm().text_color(l.warn).child(said)))
            .child(list)
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .when(settings.get("keys").and_then(Value::as_object).is_some_and(|keys| !keys.is_empty()), |row| row.child(Button::new("reset-all").ghost().label("Reset all to defaults").on_click(cx.listener(|this, _, _, cx| {
                        this.review.update(cx, |r, cx| r.save_settings(json!({ "keys": {} }), cx));
                        // Their own keys back: unbind what was added, then the defaults.
                        bind(&json!({}), cx);
                        cx.notify();
                    }))))
                    .child(Button::new("done").primary().label("Done").on_click(|_, window, cx| window.close_dialog(cx))),
            )
    }
}

/// The id of the action a bound key ran, by the action's own name.
pub fn id_of(action: &dyn Action) -> Option<&'static str> {
    ACTIONS.iter().find(|a| (a.make)().name() == action.name()).map(|a| a.id)
}
