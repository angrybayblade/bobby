//! Bobby's look: its three styles (GitHub, Warm, Silverpoint) light and dark as the component library's themes; the
//! fonts they and the reading font use; and the text size. `look` applies all of it, in that order: loading a theme
//! puts the library's own fonts and sizes back, so those come after.
use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{px, App, Global, SharedString, Window};
use serde_json::Value;
use std::borrow::Cow;

const THEMES: [(&str, &str); 3] = [
    ("GitHub", include_str!("../assets/github.json")),
    ("Warm", include_str!("../assets/warm.json")),
    ("Silverpoint", include_str!("../assets/silverpoint.json")),
];

/// The fonts the styles and the reading font name, bundled (SIL Open Font License; assets/fonts/OFL.md).
const FONTS: [&[u8]; 9] = [
    include_bytes!("../assets/fonts/Inter-400.ttf"),
    include_bytes!("../assets/fonts/Inter-600.ttf"),
    include_bytes!("../assets/fonts/Inter-700.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-400.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-600.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegible-400.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegible-700.ttf"),
    include_bytes!("../assets/fonts/Literata-400.ttf"),
    include_bytes!("../assets/fonts/Literata-600.ttf"),
];

/// What's in use: the style, the reading font, the word spacing; and a light or dark the command line asked for, which
/// wins over the settings.
#[derive(Clone, Default)]
pub struct Look {
    pub palette: String,
    pub prose: Option<SharedString>,
    pub spacing: String,
    forced: Option<String>,
    /// The settings last applied: what a change of the system's light or dark is applied to again.
    settings: Value,
}

impl Global for Look {}

pub fn current(cx: &App) -> Look {
    cx.try_global::<Look>().cloned().unwrap_or_default()
}

/// Loads the themes and the fonts; GitHub's style follows the system's light or dark until `look` says otherwise.
pub fn install(cx: &mut App) {
    for (name, json) in THEMES {
        if let Err(error) = ThemeRegistry::global_mut(cx).load_themes_from_str(json) {
            eprintln!("bobby: the {name} theme didn't load: {error}");
        }
    }
    if let Err(error) = cx.text_system().add_fonts(FONTS.iter().map(|f| Cow::Borrowed(*f)).collect()) {
        eprintln!("bobby: the fonts didn't load: {error}");
    }
    cx.set_global(Look { palette: "github".into(), ..Default::default() });
    look(&Value::Null, None, None, cx);
}

/// The system went light or dark: the look is applied again, which follows it unless the theme is set to one.
pub fn follow_system(window: &mut Window, cx: &mut App) {
    let settings = current(cx).settings;
    look(&settings, None, Some(window), cx);
}

fn setting<'a>(settings: &'a Value, key: &str, default: &'a str) -> String {
    match settings.get(key) {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => default.to_string(),
    }
}

/// Applies the saved look: `palette`, `theme` (light, dark, or the system's), `font`, `size` and `spacing`. `forced` is
/// a light or dark from the command line; once given, it's kept.
pub fn look(settings: &Value, forced: Option<&str>, window: Option<&mut Window>, cx: &mut App) {
    let mut now = current(cx);
    if let Some(forced) = forced {
        now.forced = Some(forced.to_string());
    }
    let palette = match setting(settings, "palette", "github").as_str() {
        p @ ("warm" | "silverpoint") => p.to_string(),
        _ => "github".to_string(),
    };
    let name = THEMES.iter().find(|t| t.0.to_lowercase() == palette).map_or("GitHub", |t| t.0);
    let themes = ThemeRegistry::global(cx).themes();
    let (light, dark) = (themes.get(&SharedString::from(format!("{name} Light"))).cloned(), themes.get(&SharedString::from(format!("{name} Dark"))).cloned());
    Theme::update(cx, |theme| {
        if let Some(light) = light {
            theme.light_theme = light;
        }
        if let Some(dark) = dark {
            theme.dark_theme = dark;
        }
    });
    // Loading the mode's theme now: it brings the style's colours, and the library's fonts and sizes with them.
    match now.forced.clone().unwrap_or_else(|| setting(settings, "theme", "system")).as_str() {
        "dark" => Theme::change(ThemeMode::Dark, window, cx),
        "light" => Theme::change(ThemeMode::Light, window, cx),
        _ => Theme::sync_system_appearance(window, cx),
    }
    // Then Bobby's: the style's fonts (the system's for GitHub's), and the text size, the code's 0.87 of it less a
    // pixel, as the web app sizes them.
    let own = palette != "github";
    let size = setting(settings, "size", "15").parse::<f32>().unwrap_or(15.);
    Theme::update(cx, |theme| {
        if own {
            theme.font_family = "Inter".into();
            theme.mono_font_family = "JetBrains Mono".into();
        }
        theme.font_size = px(size);
        theme.mono_font_size = px((size * 0.87).round() - 1.);
        theme.radius = px(3.);
        theme.radius_lg = px(4.);
    });
    now.prose = match setting(settings, "font", "sans").as_str() {
        "hyper" => Some("Atkinson Hyperlegible".into()),
        "serif" => Some("Literata".into()),
        "mono" => Some("JetBrains Mono".into()),
        _ => None,
    };
    now.palette = palette;
    now.spacing = setting(settings, "spacing", "normal");
    now.settings = settings.clone();
    cx.set_global(now);
    cx.refresh_windows();
}
