//! GitHub's colours, light and dark, as the component library's theme; and the look settings Bobby saves.
use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{px, App, SharedString, Window};

const GITHUB: &str = include_str!("../assets/github.json");

/// Makes GitHub's palette the theme, following the system's light or dark until `apply` says otherwise.
pub fn install(cx: &mut App) {
    if let Err(error) = ThemeRegistry::global_mut(cx).load_themes_from_str(GITHUB) {
        eprintln!("bobby: the GitHub theme didn't load: {error}");
        return;
    }
    let themes = ThemeRegistry::global(cx).themes();
    let (light, dark) = (themes.get(&SharedString::from("GitHub Light")).cloned(), themes.get(&SharedString::from("GitHub Dark")).cloned());
    Theme::update(cx, |theme| {
        if let Some(light) = light {
            theme.light_theme = light;
        }
        if let Some(dark) = dark {
            theme.dark_theme = dark;
        }
        theme.font_size = px(15.);
        theme.mono_font_size = px(12.);
        theme.radius = px(3.);
        theme.radius_lg = px(4.);
    });
}

/// Applies the saved `theme` setting: "dark", "light", or anything else for the system's.
pub fn apply(setting: &str, window: Option<&mut Window>, cx: &mut App) {
    match setting {
        "dark" => Theme::change(ThemeMode::Dark, window, cx),
        "light" => Theme::change(ThemeMode::Light, window, cx),
        _ => Theme::sync_system_appearance(window, cx),
    }
}

/// Applies the saved text size: the UI's, and the code's at 0.87 of it less a pixel, as the web app sizes them.
pub fn apply_size(settings: &serde_json::Value, cx: &mut App) {
    let size = settings.get("size").and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(15.) as f32;
    Theme::update(cx, |theme| {
        theme.font_size = px(size);
        theme.mono_font_size = px((size * 0.87).round() - 1.);
    });
}
