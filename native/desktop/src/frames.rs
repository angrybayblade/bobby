//! A log of what the window costs, for chasing a stall you can see but a screenshot run can't: `BOBBY_FRAMES=<file>`
//! writes every slow frame by phase, every time the main thread was held up (whatever held it, the GPU included),
//! and the keys, clicks and moves around them.
use gpui_kit::*;
use std::io::Write as _;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// A frame slower than this is written down.
const SLOW_MS: f64 = 12.;
/// A main thread late by more than this was held up.
const STALL_MS: f64 = 30.;

static LOG: OnceLock<Option<(Mutex<std::fs::File>, Instant)>> = OnceLock::new();

fn log() -> &'static Option<(Mutex<std::fs::File>, Instant)> {
    LOG.get_or_init(|| {
        let path = std::env::var_os("BOBBY_FRAMES")?;
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok()?;
        Some((Mutex::new(file), Instant::now()))
    })
}

pub fn on() -> bool {
    log().is_some()
}

/// Writes a line, stamped with the seconds since launch.
pub fn note(text: impl AsRef<str>) {
    if let Some((file, start)) = log() {
        if let Ok(mut file) = file.lock() {
            let _ = writeln!(file, "{:9.3}  {}", start.elapsed().as_secs_f64(), text.as_ref());
        }
    }
}

/// Watches the main thread: a tick every 5 ms that comes late means something held the thread that long. Only while
/// a window has focus: behind other windows macOS slows an app's timers on purpose (to 100 or 200 ms), which isn't a stall.
pub fn watch(cx: &mut App) {
    if !on() {
        return;
    }
    note("— frames log started");
    cx.spawn(async move |cx| {
        let mut last = Instant::now();
        loop {
            cx.background_executor().timer(Duration::from_millis(5)).await;
            let late = last.elapsed().as_secs_f64() * 1000. - 5.;
            if late > STALL_MS && cx.update(|cx| cx.active_window().is_some()) {
                note(format!("STALL  main thread held {late:.0} ms"));
            }
            last = Instant::now();
        }
    })
    .detach();
    cx.observe_keystrokes(|event, _, _| {
        note(format!("key    {}", event.keystroke.key));
        if let Ok(mut key) = KEY.lock() {
            *key = Some(Instant::now());
        }
    })
    .detach();
}

/// When the last key came, until the frame that answers it is painted: the wait you see, whatever it was spent on.
static KEY: Mutex<Option<Instant>> = Mutex::new(None);

/// Notes the first of a run of wheel or pinch events: one line per gesture, not one per event.
fn burst(what: &str) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let Ok(mut last) = LAST.lock() else { return };
    if last.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
        note(format!("{what:6} …"));
    }
    *last = Some(Instant::now());
}

/// Its child, timed: layout (the views' render included), prepaint and paint.
pub struct Timed {
    pub child: AnyElement,
    start: Option<Instant>,
    laid: Option<Instant>,
    prepainted: Option<Instant>,
}

impl Timed {
    pub fn new(child: AnyElement) -> Self {
        Self { child, start: None, laid: None, prepainted: None }
    }
}

impl Element for Timed {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        self.start = Some(Instant::now());
        let id = self.child.request_layout(window, cx);
        (id, ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.laid = Some(Instant::now());
        self.child.prepaint(window, cx);
        self.prepainted = Some(Instant::now());
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.paint(window, cx);
        window.on_mouse_event(|e: &MouseDownEvent, phase, _, _| {
            if phase == DispatchPhase::Capture {
                note(format!("click  {:.0},{:.0}", f32::from(e.position.x), f32::from(e.position.y)));
            }
        });
        window.on_mouse_event(|_: &ScrollEvent, phase, _, _| {
            if phase == DispatchPhase::Capture {
                burst("wheel");
            }
        });
        window.on_mouse_event(|_: &PinchEvent, phase, _, _| {
            if phase == DispatchPhase::Capture {
                burst("pinch");
            }
        });
        if let (Some(start), Some(laid), Some(prepainted)) = (self.start, self.laid, self.prepainted) {
            let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1000.;
            let end = Instant::now();
            let total = ms(start, end);
            if let Some(key) = KEY.lock().ok().and_then(|mut key| key.take()) {
                let wait = ms(key, end);
                if wait > SLOW_MS {
                    note(format!("answer {wait:5.1} ms after the key"));
                }
            }
            if total > SLOW_MS {
                note(format!("frame  {total:5.1} ms  (layout {:.1} · prepaint {:.1} · paint {:.1})", ms(start, laid), ms(laid, prepainted), ms(prepainted, end)));
            }
        }
    }
}
