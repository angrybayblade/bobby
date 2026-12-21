//! Bobby's look: the colours of its GitHub palette by the names its stylesheet gives them, and the few controls
//! every screen shares (native/WEBAPP.md §8.9).
use crate::api::Band;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// The palette, for the theme in use.
#[derive(Clone)]
pub struct Look {
    pub bg: Hsla,
    /// Hover, the track of a segmented control, file headers, buttons.
    pub raised: Hsla,
    pub line: Hsla,
    /// Hairlines between bars and rows.
    pub line_soft: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    /// Tertiary text, line numbers.
    pub faint: Hsla,
    /// The one accent: you are here, or this needs you.
    pub signal: Hsla,
    pub signal_ink: Hsla,
    /// A selected row or line, the current file.
    pub signal_soft: Hsla,
    pub risk: Hsla,
    pub ok: Hsla,
    pub hunk: Hsla,
    pub warn: Hsla,
    pub note: Hsla,
    pub mono: SharedString,
    pub sans: SharedString,
    /// The reading font: for what's said rather than what's labelled (a page's why, comments, notes, a dialog's text).
    pub prose: SharedString,
}

pub fn look(cx: &App) -> Look {
    let theme = cx.theme();
    let style = crate::theme::current(cx);
    use crate::palettes::*;
    let c = match (style.palette.as_str(), theme.is_dark()) {
        ("warm", true) => WARM_DARK,
        ("warm", false) => WARM_LIGHT,
        ("silverpoint", true) => SILVERPOINT_DARK,
        ("silverpoint", false) => SILVERPOINT_LIGHT,
        (_, true) => GITHUB_DARK,
        (_, false) => GITHUB_LIGHT,
    };
    let at = |i: usize| -> Hsla { rgba(c[i]).into() };
    Look {
        bg: at(0),
        raised: at(1),
        line: at(2),
        line_soft: at(3),
        text: at(4),
        muted: at(5),
        faint: at(6),
        signal: at(7),
        signal_ink: at(8),
        signal_soft: at(9),
        risk: at(10),
        ok: at(11),
        hunk: at(12),
        warn: at(13),
        note: at(14),
        mono: theme.mono_font_family.clone(),
        sans: theme.font_family.clone(),
        prose: style.prose.unwrap_or_else(|| theme.font_family.clone()),
    }
}

/// What a page is, as a mark: ◆ a core change, ● changed code, ○ untouched code around it.
pub fn glyph(band: Band, change: bool, l: &Look) -> AnyElement {
    match (band, change) {
        (Band::Core, _) => div().flex_none().text_size(px(10.)).line_height(px(10.)).text_color(l.signal).child("◆").into_any_element(),
        (_, true) => div().flex_none().size(px(9.)).rounded_full().bg(l.muted).into_any_element(),
        _ => div().flex_none().size(px(9.)).rounded_full().border_1().border_color(l.muted).into_any_element(),
    }
}

/// A key, as a cap.
pub fn kbd(key: impl Into<SharedString>, l: &Look) -> Div {
    div().flex_none().px(px(6.)).py(px(2.)).rounded(px(2.)).border_1().border_b_2().border_color(l.line).bg(l.bg).font_family(l.mono.clone()).text_size(px(11.)).line_height(px(14.)).text_color(l.muted).child(key.into())
}

/// A segmented control: one of a few, the chosen one raised.
pub fn seg<T: Clone + 'static>(id: &'static str, items: Vec<(T, SharedString, bool, SharedString)>, l: &Look, on_pick: impl Fn(&T, &mut Window, &mut App) + Clone + 'static) -> Div {
    let mut track = div().flex().flex_none().items_center().gap(px(2.)).p(px(3.)).rounded(px(3.)).bg(l.raised);
    for (i, (value, label, on, tip)) in items.into_iter().enumerate() {
        let pick = on_pick.clone();
        let (text, muted, bg, hover) = (l.text, l.muted, l.bg, l.text);
        track = track.child(
            div()
                .id(SharedString::from(format!("{id}:{i}")))
                .px(px(11.))
                .py(px(3.))
                .rounded(px(2.))
                .text_size(px(13.))
                .cursor_pointer()
                .text_color(if on { text } else { muted })
                .when(on, |b| b.bg(bg).shadow_sm())
                .hover(move |b| b.text_color(hover))
                .when(!tip.is_empty(), |b| b.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)))
                .on_click(move |_, window, cx| pick(&value, window, cx))
                .child(label),
        );
    }
    track
}

/// A pill: a short fact in the top bar, or (signal) something to act on.
pub fn pill(label: impl Into<SharedString>, signal: bool, l: &Look) -> Div {
    div().flex_none().px(px(10.)).py(px(3.)).rounded_full().border_1().border_color(if signal { l.signal } else { l.line }).text_size(px(12.)).text_color(if signal { l.signal } else { l.muted }).child(label.into())
}

/// A small outlined box that reads as checked or not, with a label: "Viewed", "Mark viewed".
pub fn check(label: &'static str, on: bool, l: &Look) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(rems(0.3))
        .px(rems(0.45))
        .py(rems(0.1))
        .rounded(px(3.))
        .border_1()
        .border_color(if on { l.ok } else { l.line })
        .text_size(rems(0.72))
        .text_color(if on { l.ok } else { l.muted })
        .cursor_pointer()
        .child(div().size(rems(0.62)).rounded(px(2.)).border_1().border_color(if on { l.ok } else { l.muted }).when(on, |b| b.bg(l.ok)))
        .child(label)
}

/// Whether this run only draws a picture of itself: it must not reach outside the window.
pub fn shot() -> bool {
    std::env::args().any(|a| a == "--shot")
}

/// Opens a page in the browser; a screenshot run says where it would have gone.
pub fn open_url(url: &str, cx: &mut App) {
    if shot() { eprintln!("open: {url}") } else { cx.open_url(url) }
}

/// Copies text to the clipboard; a screenshot run says what it would have copied.
pub fn copy(text: &str, cx: &mut App) {
    if shot() { eprintln!("copy: {text}") } else { cx.write_to_clipboard(ClipboardItem::new_string(text.to_string())) }
}

/// A part of a view drawn as a view of its own, so it can be kept from one frame to the next: `draw` is asked for
/// it only when the island is told something changed, not each time its owner's surroundings redraw.
pub struct Island<V: 'static> {
    owner: WeakEntity<V>,
    draw: fn(&mut V, &mut Context<V>) -> AnyElement,
}

impl<V: 'static> Island<V> {
    pub fn new(owner: WeakEntity<V>, draw: fn(&mut V, &mut Context<V>) -> AnyElement) -> Self {
        Self { owner, draw }
    }
}

impl<V: 'static> Render for Island<V> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let draw = self.draw;
        self.owner.update(cx, |owner, cx| draw(owner, cx)).unwrap_or_else(|_| div().into_any_element())
    }
}

/// Whether things glide, for the Motion setting: on, off, or as the system asks (macOS: Accessibility › Display ›
/// Reduce motion), looked up each time so a change there is followed.
pub fn moves(setting: &str) -> bool {
    match setting {
        "off" => false,
        "on" => true,
        _ => !reduce_motion(),
    }
}

#[cfg(target_os = "macos")]
#[allow(unexpected_cfgs)] // the objc macros ask after a feature of their own
fn reduce_motion() -> bool {
    use objc::{class, msg_send, sel, sel_impl};
    unsafe {
        let workspace: *mut objc::runtime::Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let reduce: objc::runtime::BOOL = msg_send![workspace, accessibilityDisplayShouldReduceMotion];
        reduce != objc::runtime::NO
    }
}

#[cfg(not(target_os = "macos"))]
fn reduce_motion() -> bool {
    false
}

/// Whether a click was really a drag: the pointer came up more than a little way from where it went down. A stage
/// that pans under the pointer keeps the card it started on beneath it, so the card would take the release as a click.
pub fn dragged(event: &ClickEvent) -> bool {
    match event {
        ClickEvent::Mouse(click) => {
            let (dx, dy) = (f32::from(click.up.position.x - click.down.position.x), f32::from(click.up.position.y - click.down.position.y));
            dx.abs() > 4. || dy.abs() > 4.
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    /// Motion: on and off are yours; system asks the OS each time, so a change to Reduce motion is followed.
    #[test]
    fn motion_follows_the_setting_then_the_system() {
        assert!(super::moves("on"));
        assert!(!super::moves("off"));
        assert_eq!(super::moves("system"), !super::reduce_motion());
        assert_eq!(super::moves(""), !super::reduce_motion());
    }
}
