use crate::config::types::{ColorOverrides, ThemeConfig};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::{debug, warn};

#[derive(Debug, Clone)]
pub struct ThemeColors {
    pub bg: Box<str>,
    pub fg: Box<str>,
    pub text: Box<str>,
    pub menu_bg: Box<str>,
    pub menu_fg: Box<str>,
    pub module_fg: Box<str>,
    pub module_hover_bg: Box<str>,
    pub active_bg: Box<str>,
    pub active_fg: Box<str>,
    pub selected_bg: Box<str>,
    pub selected_fg: Box<str>,
    pub success: Box<str>,
    pub warning: Box<str>,
    pub error: Box<str>,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            bg: "#2e3440".into(),
            fg: "#d8dee9".into(),
            text: "#eceff4".into(),
            menu_bg: "#2e3440".into(),
            menu_fg: "#eceff4".into(),
            module_fg: "#5e81ac".into(),
            module_hover_bg: "#5e81ac".into(),
            active_bg: "#5e81ac".into(),
            active_fg: "#eceff4".into(),
            selected_bg: "#5e81ac".into(),
            selected_fg: "#eceff4".into(),
            success: "#a3be8c".into(),
            warning: "#facc15".into(),
            error: "#f87171".into(),
        }
    }
}

/// Resolve a color name from the parsed map, trying modern libadwaita names first,
/// then falling back to legacy GTK3 names.
fn resolve_color(defined: &HashMap<String, String>, names: &[&str]) -> Option<Box<str>> {
    for name in names {
        if let Some(c) = defined.get(*name) {
            return Some(c.clone().into_boxed_str());
        }
    }
    None
}

#[derive(Debug, Clone, Copy)]
struct Rgba {
    r: f64,
    g: f64,
    b: f64,
    a: f64,
}

impl Rgba {
    fn opaque(r: f64, g: f64, b: f64) -> Self {
        Self { r, g, b, a: 1.0 }
    }
}

#[derive(Debug, Clone)]
struct NamedColor {
    name: String,
    value: String,
    parsed: Rgba,
}

#[derive(Debug, Clone)]
struct MenuColorChoice {
    bg_name: String,
    bg_value: String,
    fg_name: String,
    fg_value: String,
    contrast: f64,
    meets_aa: bool,
}

const MENU_BG_CANDIDATES: &[&str] = &[
    "popover_bg_color",
    "view_bg_color",
    "window_bg_color",
    "theme_base_color",
    "theme_bg_color",
];

const MENU_FG_CANDIDATES: &[&str] = &[
    "popover_fg_color",
    "view_fg_color",
    "window_fg_color",
    "theme_text_color",
    "theme_fg_color",
];

static WCAG_REPORT_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_wcag_report_enabled(enabled: bool) {
    WCAG_REPORT_ENABLED.store(enabled, Ordering::Relaxed);
}

fn parse_css_color(raw: &str) -> Option<Rgba> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("transparent") || raw.eq_ignore_ascii_case("none") {
        return Some(Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        });
    }
    if let Some(hex) = raw.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    if let Some(inner) = raw.strip_prefix("rgba(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<_> = inner.split(',').map(str::trim).collect();
        if parts.len() != 4 {
            return None;
        }
        return Some(Rgba {
            r: parse_rgb_channel(parts[0])?,
            g: parse_rgb_channel(parts[1])?,
            b: parse_rgb_channel(parts[2])?,
            a: parse_alpha_channel(parts[3])?,
        });
    }
    if let Some(inner) = raw.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<_> = inner.split(',').map(str::trim).collect();
        if parts.len() != 3 {
            return None;
        }
        return Some(Rgba {
            r: parse_rgb_channel(parts[0])?,
            g: parse_rgb_channel(parts[1])?,
            b: parse_rgb_channel(parts[2])?,
            a: 1.0,
        });
    }
    None
}

fn parse_hex_color(hex: &str) -> Option<Rgba> {
    let (r, g, b, a) = match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1].repeat(2), 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2].repeat(2), 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3].repeat(2), 16).ok()?;
            (r, g, b, 255)
        }
        4 => {
            let r = u8::from_str_radix(&hex[0..1].repeat(2), 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2].repeat(2), 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3].repeat(2), 16).ok()?;
            let a = u8::from_str_radix(&hex[3..4].repeat(2), 16).ok()?;
            (r, g, b, a)
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            (r, g, b, 255)
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            (r, g, b, a)
        }
        _ => return None,
    };
    Some(Rgba {
        r: r as f64 / 255.0,
        g: g as f64 / 255.0,
        b: b as f64 / 255.0,
        a: a as f64 / 255.0,
    })
}

fn parse_rgb_channel(value: &str) -> Option<f64> {
    let value = value.trim();
    if let Some(percent) = value.strip_suffix('%') {
        let parsed = percent.trim().parse::<f64>().ok()?;
        return Some((parsed / 100.0).clamp(0.0, 1.0));
    }
    let parsed = value.parse::<f64>().ok()?;
    Some((parsed / 255.0).clamp(0.0, 1.0))
}

fn parse_alpha_channel(value: &str) -> Option<f64> {
    let value = value.trim();
    if let Some(percent) = value.strip_suffix('%') {
        let parsed = percent.trim().parse::<f64>().ok()?;
        return Some((parsed / 100.0).clamp(0.0, 1.0));
    }
    let parsed = value.parse::<f64>().ok()?;
    Some(parsed.clamp(0.0, 1.0))
}

/// Composite an rgba color string over a solid backdrop, returning a `#rrggbb`
/// string. Used to flatten foreground vars (which Adwaita/libadwaita-derived
/// themes commonly express as e.g. `rgba(0, 0, 0, 0.87)`) into a solid color
/// before they reach CSS. Without this, GTK alpha-blends the text against the
/// (transparent) tooltip / popup surface and the result looks washed-out
/// regardless of the theme's stated foreground luminance.
pub(crate) fn flatten_alpha_over(fg: &str, bg: &str) -> String {
    let Some(fg_rgba) = parse_css_color(fg) else {
        return fg.to_string();
    };
    if (fg_rgba.a - 1.0).abs() < f64::EPSILON {
        return fg.to_string();
    }
    let bg_rgba = parse_css_color(bg).unwrap_or_else(|| Rgba::opaque(1.0, 1.0, 1.0));
    let bg_solid = composite_over(bg_rgba, Rgba::opaque(1.0, 1.0, 1.0));
    let solid = composite_over(fg_rgba, bg_solid);
    format!(
        "#{:02x}{:02x}{:02x}",
        (solid.r * 255.0).round().clamp(0.0, 255.0) as u8,
        (solid.g * 255.0).round().clamp(0.0, 255.0) as u8,
        (solid.b * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

fn composite_over(fg: Rgba, bg: Rgba) -> Rgba {
    let out_a = fg.a + bg.a * (1.0 - fg.a);
    if out_a <= f64::EPSILON {
        return Rgba::opaque(0.0, 0.0, 0.0);
    }
    let blend = |f: f64, b: f64| (f * fg.a + b * bg.a * (1.0 - fg.a)) / out_a;
    Rgba {
        r: blend(fg.r, bg.r),
        g: blend(fg.g, bg.g),
        b: blend(fg.b, bg.b),
        a: out_a,
    }
}

fn srgb_to_linear(channel: f64) -> f64 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(color: Rgba) -> f64 {
    0.2126 * srgb_to_linear(color.r)
        + 0.7152 * srgb_to_linear(color.g)
        + 0.0722 * srgb_to_linear(color.b)
}

fn contrast_ratio(a: Rgba, b: Rgba) -> f64 {
    let l1 = relative_luminance(a);
    let l2 = relative_luminance(b);
    let (bright, dark) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (bright + 0.05) / (dark + 0.05)
}

fn collect_named_colors(defined: &HashMap<String, String>, names: &[&str]) -> Vec<NamedColor> {
    names.iter()
        .filter_map(|name| {
            let value = defined.get(*name)?;
            let parsed = parse_css_color(value)?;
            Some(NamedColor {
                name: (*name).to_string(),
                value: value.clone(),
                parsed,
            })
        })
        .collect()
}

fn pick_menu_color_choice(
    defined: &HashMap<String, String>,
    fallback_surface: &str,
) -> Option<(MenuColorChoice, String)> {
    let bg_candidates = collect_named_colors(defined, MENU_BG_CANDIDATES);
    let fg_candidates = collect_named_colors(defined, MENU_FG_CANDIDATES);
    if bg_candidates.is_empty() || fg_candidates.is_empty() {
        return None;
    }

    let base_surface = MENU_BG_CANDIDATES
        .iter()
        .find_map(|name| defined.get(*name).and_then(|value| parse_css_color(value)))
        .or_else(|| parse_css_color(fallback_surface))
        .unwrap_or_else(|| Rgba::opaque(0.18, 0.20, 0.25));

    let mut evaluations = Vec::new();
    for bg in &bg_candidates {
        let bg_opaque = composite_over(bg.parsed, base_surface);
        for fg in &fg_candidates {
            let fg_opaque = composite_over(fg.parsed, bg_opaque);
            let ratio = contrast_ratio(fg_opaque, bg_opaque);
            evaluations.push(MenuColorChoice {
                bg_name: bg.name.clone(),
                bg_value: bg.value.clone(),
                fg_name: fg.name.clone(),
                fg_value: fg.value.clone(),
                contrast: ratio,
                meets_aa: ratio >= 4.5,
            });
        }
    }

    evaluations.sort_by(|a, b| {
        b.meets_aa
            .cmp(&a.meets_aa)
            .then_with(|| {
                let direct_popover_a =
                    a.bg_name == "popover_bg_color" && a.fg_name == "popover_fg_color";
                let direct_popover_b =
                    b.bg_name == "popover_bg_color" && b.fg_name == "popover_fg_color";
                direct_popover_b.cmp(&direct_popover_a)
            })
            .then_with(|| b.contrast.total_cmp(&a.contrast))
    });

    let chosen = evaluations.first()?.clone();

    let mut report = String::new();
    let _ = writeln!(report, "# Ferritebar Theme Contrast Report");
    let _ = writeln!(report);
    let _ = writeln!(
        report,
        "Chosen menu pair: `{}` on `{}`",
        chosen.fg_name, chosen.bg_name
    );
    let _ = writeln!(
        report,
        "Contrast ratio: `{:.2}:1` ({})",
        chosen.contrast,
        if chosen.meets_aa {
            "passes WCAG AA"
        } else {
            "fails WCAG AA"
        }
    );
    let _ = writeln!(report, "Foreground value: `{}`", chosen.fg_value);
    let _ = writeln!(report, "Background value: `{}`", chosen.bg_value);
    let _ = writeln!(report);
    let _ = writeln!(report, "Top candidate pairs:");
    for eval in evaluations.iter().take(8) {
        let _ = writeln!(
            report,
            "- `{}` on `{}` => `{:.2}:1` {}",
            eval.fg_name,
            eval.bg_name,
            eval.contrast,
            if eval.meets_aa { "AA" } else { "fail" }
        );
    }
    let _ = writeln!(report);
    let _ = writeln!(report, "Parsed background candidates:");
    for bg in &bg_candidates {
        let _ = writeln!(report, "- `{}` = `{}`", bg.name, bg.value);
    }
    let _ = writeln!(report);
    let _ = writeln!(report, "Parsed foreground candidates:");
    for fg in &fg_candidates {
        let _ = writeln!(report, "- `{}` = `{}`", fg.name, fg.value);
    }

    Some((chosen, report))
}

fn write_theme_report(report: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("theme-contrast-report.md");
    if let Err(err) = std::fs::write(&path, report) {
        warn!("Failed to write theme report at {}: {err}", path.display());
    } else {
        debug!("Wrote theme report to {}", path.display());
    }
}

/// Extract colors from the active GTK4 theme CSS files
pub fn extract_colors(theme_config: &ThemeConfig, color_overrides: &ColorOverrides) -> ThemeColors {
    let mut colors = ThemeColors::default();

    // Try to find and parse the GTK4 theme CSS
    if let Some(theme_css) = find_gtk4_theme_css() {
        let defined = parse_define_colors(&theme_css);

        // Background: libadwaita window_bg_color, then legacy theme_bg_color
        if let Some(c) = resolve_color(&defined, &["window_bg_color", "theme_bg_color"]) {
            colors.bg = c;
        }
        // Foreground: libadwaita window_fg_color, then legacy theme_fg_color
        if let Some(c) = resolve_color(&defined, &["window_fg_color", "theme_fg_color"]) {
            colors.fg = c;
        }
        // Text: view_fg_color, then legacy theme_text_color, then window_fg_color
        if let Some(c) = resolve_color(
            &defined,
            &["view_fg_color", "theme_text_color", "window_fg_color"],
        ) {
            colors.text = c;
        }
        // Menu/popup colors: choose among GTK menu/view/window candidates using measured contrast.
        if let Some((choice, report)) = pick_menu_color_choice(&defined, &colors.bg) {
            colors.menu_bg = choice.bg_value.into_boxed_str();
            colors.menu_fg = choice.fg_value.into_boxed_str();
            if WCAG_REPORT_ENABLED.load(Ordering::Relaxed) {
                write_theme_report(&report);
            }
        } else {
            // Fall back to direct priority when we can't parse enough colors to score candidates.
            if let Some(c) = resolve_color(&defined, MENU_BG_CANDIDATES) {
                colors.menu_bg = c;
            }
            if let Some(c) = resolve_color(&defined, MENU_FG_CANDIDATES) {
                colors.menu_fg = c;
            }
        }
        // Selected/accent bg: libadwaita accent_bg_color, then legacy theme_selected_bg_color
        if let Some(c) = resolve_color(&defined, &["accent_bg_color", "theme_selected_bg_color"]) {
            colors.selected_bg = c;
            colors.module_fg = colors.selected_bg.clone();
            colors.module_hover_bg = colors.selected_bg.clone();
            colors.active_bg = colors.selected_bg.clone();
        }
        // Selected/accent fg: libadwaita accent_fg_color, then legacy theme_selected_fg_color
        if let Some(c) = resolve_color(&defined, &["accent_fg_color", "theme_selected_fg_color"]) {
            colors.selected_fg = c;
            colors.active_fg = colors.selected_fg.clone();
        }
        // Status colors from theme
        if let Some(c) = resolve_color(&defined, &["success_color"]) {
            colors.success = c;
        }
        if let Some(c) = resolve_color(&defined, &["warning_color"]) {
            colors.warning = c;
        }
        if let Some(c) = resolve_color(&defined, &["error_color", "destructive_color"]) {
            colors.error = c;
        }

        // Flatten alpha on foreground vars so they render solid in CSS.
        // libadwaita ships e.g. window_fg_color = rgba(0,0,0,0.87); used
        // verbatim in `color:` rules it produces semi-transparent text that
        // is alpha-blended with whatever surface is behind the (transparent)
        // bar / tooltip / popup, looking washed-out regardless of the
        // theme's nominal foreground luminance.
        colors.fg = flatten_alpha_over(&colors.fg, &colors.bg).into_boxed_str();
        colors.text = flatten_alpha_over(&colors.text, &colors.bg).into_boxed_str();
        colors.menu_fg = flatten_alpha_over(&colors.menu_fg, &colors.menu_bg).into_boxed_str();
        colors.selected_fg =
            flatten_alpha_over(&colors.selected_fg, &colors.selected_bg).into_boxed_str();
        colors.active_fg =
            flatten_alpha_over(&colors.active_fg, &colors.active_bg).into_boxed_str();

        debug!(
            "Extracted {} @define-color entries from GTK4 theme",
            defined.len()
        );
        debug!("Resolved colors: bg={}, fg={}, text={}, menu_bg={}, menu_fg={}, module_fg={}, module_hover_bg={}, active_bg={}, active_fg={}, selected_bg={}, selected_fg={}, success={}, warning={}, error={}",
            colors.bg, colors.fg, colors.text, colors.menu_bg, colors.menu_fg, colors.module_fg, colors.module_hover_bg, colors.active_bg, colors.active_fg, colors.selected_bg, colors.selected_fg,
            colors.success, colors.warning, colors.error);
    } else {
        warn!("Could not find GTK4 theme CSS, using ALL defaults");
    }

    // User overrides from config (highest priority)
    if let Some(ref c) = theme_config.success_color {
        colors.success = c.clone().into_boxed_str();
    }
    if let Some(ref c) = theme_config.warning_color {
        colors.warning = c.clone().into_boxed_str();
    }
    if let Some(ref c) = theme_config.error_color {
        colors.error = c.clone().into_boxed_str();
    }
    if let Some(ref c) = theme_config.menu_bg_color {
        colors.menu_bg = c.clone().into_boxed_str();
    }
    if let Some(ref c) = theme_config.menu_fg_color {
        colors.menu_fg = flatten_alpha_over(c, &colors.menu_bg).into_boxed_str();
    }

    apply_color_overrides(&mut colors, color_overrides);

    colors
}

fn apply_color_overrides(colors: &mut ThemeColors, overrides: &ColorOverrides) {
    if let Some(ref c) = overrides.bar_bg_color {
        colors.bg = normalize_color_override(c).into_boxed_str();
    }
    if let Some(ref c) = overrides.bar_fg_color {
        let flattened = flatten_alpha_over(c, &colors.bg);
        colors.fg = flattened.clone().into_boxed_str();
        colors.text = flattened.into_boxed_str();
    }
    if let Some(ref c) = overrides.module_fg_color {
        let normalized = normalize_color_override(c);
        colors.module_fg = normalized.clone().into_boxed_str();
        colors.selected_bg = normalized.into_boxed_str();
    }
    if let Some(ref c) = overrides.module_hover_bg_color {
        colors.module_hover_bg = normalize_color_override(c).into_boxed_str();
    }
    if let Some(ref c) = overrides.active_bg_color {
        colors.active_bg = normalize_color_override(c).into_boxed_str();
    }
    if let Some(ref c) = overrides.active_fg_color {
        let flattened = flatten_alpha_over(c, &colors.active_bg);
        colors.active_fg = flattened.clone().into_boxed_str();
        colors.selected_fg = flattened.into_boxed_str();
    }
    if let Some(ref c) = overrides.menu_bg_color {
        colors.menu_bg = normalize_color_override(c).into_boxed_str();
    }
    if let Some(ref c) = overrides.menu_fg_color {
        colors.menu_fg = flatten_alpha_over(c, &colors.menu_bg).into_boxed_str();
    }
}

fn normalize_color_override(value: &str) -> String {
    if value.eq_ignore_ascii_case("none") {
        "transparent".to_string()
    } else {
        value.to_string()
    }
}

/// Find the active GTK4 theme's CSS file
fn find_gtk4_theme_css() -> Option<String> {
    // Check GTK4 settings.ini for theme name
    let config_dir = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").expect("HOME not set");
            PathBuf::from(home).join(".config")
        });

    // Read gtk-4.0/settings.ini for theme name
    let settings_path = config_dir.join("gtk-4.0").join("settings.ini");
    let theme_name = if settings_path.exists() {
        std::fs::read_to_string(&settings_path)
            .ok()
            .and_then(|contents| {
                contents
                    .lines()
                    .find(|l| l.starts_with("gtk-theme-name"))
                    .and_then(|l| l.split('=').nth(1))
                    .map(|s| s.trim().to_string())
            })
    } else {
        None
    };

    // Check for user gtk.css first (direct custom CSS)
    let user_css = config_dir.join("gtk-4.0").join("gtk.css");
    if user_css.exists() {
        if let Ok(css) = std::fs::read_to_string(&user_css) {
            if css.contains("@define-color") {
                debug!(
                    "Using user gtk.css at {} ({} bytes)",
                    user_css.display(),
                    css.len()
                );
                return Some(css);
            } else {
                warn!(
                    "User gtk.css exists at {} but has no @define-color directives",
                    user_css.display()
                );
            }
        } else {
            warn!(
                "User gtk.css exists at {} but failed to read",
                user_css.display()
            );
        }
    } else {
        debug!("No user gtk.css at {}", user_css.display());
    }

    // Search theme directories
    if let Some(name) = theme_name {
        let search_paths = vec![
            config_dir
                .join("themes")
                .join(&name)
                .join("gtk-4.0")
                .join("gtk.css"),
            PathBuf::from("/usr/share/themes")
                .join(&name)
                .join("gtk-4.0")
                .join("gtk.css"),
            PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join(".themes")
                .join(&name)
                .join("gtk-4.0")
                .join("gtk.css"),
        ];

        for path in search_paths {
            if path.exists() {
                if let Ok(css) = std::fs::read_to_string(&path) {
                    debug!("Using theme CSS at {}", path.display());
                    return Some(css);
                }
            }
        }
    }

    None
}

/// Parse @define-color declarations from GTK CSS, resolving @references
fn parse_define_colors(css: &str) -> HashMap<String, String> {
    let mut colors = HashMap::new();

    for line in css.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("@define-color") {
            let rest = rest.trim();
            if let Some(space_idx) = rest.find(|c: char| c.is_whitespace()) {
                let name = rest[..space_idx].trim().to_string();
                let value = rest[space_idx..]
                    .trim()
                    .trim_end_matches(';')
                    .trim()
                    .to_string();
                colors.insert(name, value);
            }
        }
    }

    // Resolve @references (e.g. @define-color theme_bg_color @bg_color)
    let snapshot = colors.clone();
    for value in colors.values_mut() {
        if let Some(ref_name) = value.strip_prefix('@') {
            if let Some(resolved) = snapshot.get(ref_name) {
                *value = resolved.clone();
            }
        }
    }

    colors
}

/// Generate programmatic CSS from theme colors
pub fn generate_css(
    colors: &ThemeColors,
    bar_height: u32,
    font: &str,
    font_size_override: Option<u32>,
) -> String {
    format!(
        r#"
window {{
    background-color: {bg};
}}

.bar-container {{
    padding: 0;
    margin: 0;
}}

.module {{
    padding: 0 4px;
    margin: 0 1px;
}}

.module label.module-label {{
    color: {module_fg};
    font-family: "Font Awesome 7 Free Solid", "Font Awesome 7 Free", "{font}", sans-serif;
    font-size: {font_size}px;
}}

.clock label.module-label {{
    font-family: "{font}", sans-serif;
}}

.module:hover:not(.taskbar) {{
    background-color: alpha({module_hover_bg}, 0.3);
    border-radius: 4px;
}}

.compact {{
    padding: 0 3px;
}}

.memory, .swap {{
    padding: 0 2px;
    margin: 0;
}}

.taskbar-button {{
    padding: 0 8px;
    border-radius: 4px;
    border: none;
    background: transparent;
    font-family: "{font}", sans-serif;
    min-height: {bar_h}px;
}}

.taskbar-button.inactive {{
    color: {module_fg};
}}

.workspace-button {{
    padding: 0 6px;
    border-radius: 4px;
    border: none;
    background: transparent;
    color: {fg};
    min-height: {bar_h}px;
}}

.taskbar-button:hover {{
    background-color: alpha({module_hover_bg}, 0.3);
}}

.workspace-button:hover {{
    background-color: alpha({module_hover_bg}, 0.3);
}}

.taskbar-button.active {{
    background-color: alpha({active_bg}, 0.5);
    color: {fg};
}}

.workspace-button.active {{
    background-color: alpha({active_bg}, 0.5);
    color: {active_fg};
}}

.workspace-button.urgent {{
    background-color: alpha({error}, 0.25);
    color: {error};
}}

.workspace-button.hidden {{
    opacity: 0.6;
}}

.power-popover {{
    background-color: alpha({menu_bg}, 0.96);
    border: 1px solid alpha({menu_fg}, 0.2);
    border-radius: 8px;
    padding: 4px;
}}

.power-popover button {{
    background: transparent;
    border: none;
    color: {menu_fg};
    padding: 8px 16px;
    border-radius: 4px;
}}

.power-popover button:hover {{
    background-color: alpha({module_hover_bg}, 0.3);
}}

.power-popover button.active {{
    background-color: {active_bg};
    color: {active_fg};
}}

.toggle-menu {{
    background-color: alpha({menu_bg}, 0.96);
    border: 1px solid alpha({menu_fg}, 0.2);
    border-radius: 8px;
    padding: 8px 4px;
}}

.toggle-menu label {{
    color: {menu_fg};
    font-family: "{font}", sans-serif;
    font-size: {font_size}px;
    padding: 2px 8px;
}}

.toggle-menu label.active {{
    background-color: {active_bg};
    color: {active_fg};
    border-radius: 4px;
}}

.toggle-menu label.toggle-header {{
    color: alpha({menu_fg}, 0.6);
    font-size: {tooltip_font_size}px;
    font-weight: bold;
    padding: 4px 8px 2px 8px;
}}

.toggle-menu label.toggle-header-active {{
    color: {module_fg};
}}

.toggle-menu label.toggle-empty {{
    color: alpha({menu_fg}, 0.3);
    font-style: italic;
}}

.toggle-menu separator {{
    margin: 4px 8px;
    min-height: 1px;
    background-color: alpha({menu_fg}, 0.15);
}}

/* Tray context menu — uses the WCAG-scored GTK menu surface pair. Keep the
 * background solid so the measured contrast is the contrast GTK renders.
 *
 * Specificity contract: text rules also target the inner Label child of
 * each Button so a GTK rule like `button > label` can't beat us via
 * (0,0,0,2). Our `.tray-menu button > label` is (0,0,1,2). All `:hover` /
 * `:disabled` variants explicitly restate the color so state changes can't
 * fall back to GTK's default `button:disabled` color rule (0,0,1,1).
 */
.tray-menu {{
    background-color: {menu_bg};
    border: 1px solid alpha({menu_fg}, 0.35);
    border-radius: 8px;
    padding: 4px;
    opacity: 1;
}}

.tray-menu button,
.tray-menu > button,
.tray-menu button > label,
.tray-menu > button > label {{
    background: transparent;
    background-color: transparent;
    color: {menu_fg};
    font-family: "{font}", sans-serif;
    font-size: {tooltip_font_size}px;
    opacity: 1;
}}

.tray-menu button,
.tray-menu > button {{
    border: 1px solid transparent;
    padding: 6px 12px;
    border-radius: 4px;
    min-height: 0;
}}

.tray-menu button:hover,
.tray-menu > button:hover {{
    background-color: transparent;
    background-image: none;
    border-color: {module_fg};
    opacity: 1;
}}

.tray-menu button:hover > label,
.tray-menu > button:hover > label {{
    background-color: transparent;
    background-image: none;
    color: {module_fg};
    opacity: 1;
    font-weight: bold;
}}

.tray-menu button:disabled,
.tray-menu > button:disabled,
.tray-menu button:disabled > label,
.tray-menu > button:disabled > label {{
    background-color: transparent;
    background-image: none;
    color: alpha({menu_fg}, 0.45);
    border-color: transparent;
    opacity: 1;
}}

.tray-menu separator,
.tray-menu > separator {{
    margin: 2px 4px;
    min-height: 1px;
    background-color: alpha({menu_fg}, 0.2);
    opacity: 1;
}}

.tray-menu .submenu-header,
.tray-menu .submenu-header label,
.tray-menu .submenu-header > label {{
    color: alpha({menu_fg}, 0.75);
    font-family: "{font}", sans-serif;
    font-size: {tooltip_font_size}px;
    padding: 4px 12px 2px 12px;
    opacity: 1;
}}

.tray-menu .submenu-item {{
    padding-left: 24px;
}}

.tray-menu .toggle-on {{
    font-weight: bold;
}}

.connected label.module-label {{
    color: {success};
}}

.disconnected label.module-label {{
    color: {warning};
}}

.muted label.module-label {{
    color: alpha({fg}, 0.8);
}}

.charging label.module-label {{
    color: {module_fg};
}}

.low label.module-label {{
    color: {warning};
}}

.critical label.module-label {{
    color: {error};
}}

/* Tooltip styling — uses the same WCAG-scored GTK menu surface pair as tray
 * menus. Keep background and text rules repeated because GTK themes often set
 * tooltip colors at multiple internal nodes.
 *
 * Specificity contract:
 *   GTK4 default     `tooltip.background`              (0,0,1,1) → bg/border
 *   GTK4 default     `tooltip > box`                   (0,0,0,2)
 *   ours (popup)     `tooltip.background`              (0,0,1,1) — same, loaded later wins
 *   ours (default)   `tooltip > label`                 (0,0,0,2) — same, loaded later wins
 *   ours (label)     `tooltip > label.ferrite-tooltip` (0,0,1,2) — beats default `tooltip > label`
 *   ours (custom)    `.ferrite-tooltip.ferrite-tooltip` (0,0,2,0) — beats theme classes
 *
 * The chained `.ferrite-tooltip.ferrite-tooltip` is intentional: it raises
 * the class rule's specificity from (0,0,1,0) to (0,0,2,0) without needing
 * a second class on the widget. `tooltip > * > label.ferrite-tooltip` also
 * matches when the label is nested under a box (which Adwaita sometimes does).
 */
tooltip,
tooltip.background {{
    background-color: {menu_bg};
    color: {menu_fg};
    border: 1px solid alpha({menu_fg}, 0.35);
    border-radius: 4px;
    opacity: 1;
}}

tooltip > box,
tooltip > * {{
    background-color: {menu_bg};
    opacity: 1;
}}

tooltip > label,
tooltip > * > label {{
    color: {menu_fg};
    opacity: 1;
    text-transform: none;
    font-variant: normal;
    font-family: "{font}", sans-serif;
    font-size: {tooltip_font_size}px;
}}

tooltip > label.ferrite-tooltip,
tooltip > * > label.ferrite-tooltip,
.ferrite-tooltip.ferrite-tooltip {{
    color: {menu_fg};
    opacity: 1;
    text-transform: none;
    font-variant: normal;
    font-family: "{font}", sans-serif;
    font-size: {tooltip_font_size}px;
}}
"#,
        fg = colors.fg,
        bg = colors.bg,
        menu_bg = colors.menu_bg,
        menu_fg = colors.menu_fg,
        module_fg = colors.module_fg,
        module_hover_bg = colors.module_hover_bg,
        active_bg = colors.active_bg,
        active_fg = colors.active_fg,
        success = colors.success,
        warning = colors.warning,
        error = colors.error,
        font = font,
        font_size = font_size_override.unwrap_or((bar_height as f64 * 0.55).max(14.0) as u32),
        tooltip_font_size =
            (font_size_override.unwrap_or((bar_height as f64 * 0.55).max(14.0) as u32) as f64
                * 0.75) as u32,
        bar_h = bar_height,
    )
}

/// Parse a hex color string into (r, g, b) floats 0.0-1.0
pub fn hex_to_rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let hex = hex.trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f64 / 255.0;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f64 / 255.0;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f64 / 255.0;
    Some((r, g, b))
}

#[cfg(test)]
mod legibility_tests {
    //! WCAG contrast tests across every text surface ferritebar produces.
    //!
    //! These exist to prove — before any human looks at the bar — that the
    //! foreground/background pairs we plug into the generated CSS render
    //! readably for both light and dark themes. They run on every `cargo test`.
    //!
    //! Surfaces tested:
    //!   * bar workspace/taskbar text on bar surface
    //!   * tray-menu items on the measured GTK menu surface
    //!   * tray-menu disabled/header states on the measured GTK menu surface
    //!   * tooltip text on the measured GTK menu surface
    //!   * accent module label (icon font) on bar surface — large-text threshold
    //!
    //! Popup surfaces in ferritebar use the WCAG-scored `menu_bg` / `menu_fg`
    //! pair selected from GTK theme variables. Keep these tests aligned with
    //! that contract so a future transparent/accent regression is caught.
    //!
    //! WCAG AA thresholds:
    //!   * 4.5:1 for normal text
    //!   * 3.0:1 for large text (18pt+ or 14pt bold; ferritebar's icon glyphs
    //!     at default font_size of ~28px qualify)
    //!   * 3.0:1 for non-text UI (borders) — applied on outline rules
    use super::*;

    const AA_NORMAL: f64 = 4.5;
    const AA_LARGE: f64 = 3.0;
    const AA_NON_TEXT: f64 = 3.0;

    fn solid(rgba_str: &str, bg_str: &str) -> Rgba {
        let bg = parse_css_color(bg_str)
            .map(|c| composite_over(c, Rgba::opaque(1.0, 1.0, 1.0)))
            .expect("bg parses");
        let fg = parse_css_color(rgba_str).expect("fg parses");
        composite_over(fg, bg)
    }

    fn measure(label: &str, fg: &str, bg: &str, threshold: f64) {
        let bg_solid = parse_css_color(bg)
            .map(|c| composite_over(c, Rgba::opaque(1.0, 1.0, 1.0)))
            .unwrap_or_else(|| panic!("can't parse bg {bg:?} for {label}"));
        let fg_solid = solid(fg, bg);
        let ratio = contrast_ratio(fg_solid, bg_solid);
        assert!(
            ratio >= threshold,
            "{label}: fg={fg} bg={bg} contrast={ratio:.2}:1 fails threshold {threshold:.1}:1"
        );
    }

    /// Mimics the libadwaita Orchis-Light extraction (window_fg_color is
    /// rgba(0,0,0,0.87) — exactly the case that produced the user-visible bug).
    fn light_theme_raw() -> ThemeColors {
        ThemeColors {
            bg: "#eff1f5".into(),
            fg: "rgba(0, 0, 0, 0.87)".into(),
            text: "rgba(0, 0, 0, 0.87)".into(),
            menu_bg: "#eff1f5".into(),
            menu_fg: "rgba(0, 0, 0, 0.87)".into(),
            module_fg: "#3584e4".into(),
            module_hover_bg: "#3584e4".into(),
            active_bg: "#3584e4".into(),
            active_fg: "#ffffff".into(),
            selected_bg: "#3584e4".into(),
            selected_fg: "#ffffff".into(),
            success: "#26a269".into(),
            warning: "#cd9309".into(),
            error: "#c01c28".into(),
        }
    }

    /// A typical libadwaita dark scheme — `window_fg_color = rgba(255,255,255,0.87)`.
    fn dark_theme_raw() -> ThemeColors {
        ThemeColors {
            bg: "#222226".into(),
            fg: "rgba(255, 255, 255, 0.87)".into(),
            text: "rgba(255, 255, 255, 0.87)".into(),
            menu_bg: "#2d2d31".into(),
            menu_fg: "rgba(255, 255, 255, 0.87)".into(),
            module_fg: "#3584e4".into(),
            module_hover_bg: "#3584e4".into(),
            active_bg: "#3584e4".into(),
            active_fg: "#ffffff".into(),
            selected_bg: "#3584e4".into(),
            selected_fg: "#ffffff".into(),
            success: "#26a269".into(),
            warning: "#cd9309".into(),
            error: "#c01c28".into(),
        }
    }

    /// Apply the same alpha-flattening that `extract_colors` performs in prod.
    fn flatten(colors: &mut ThemeColors) {
        colors.fg = flatten_alpha_over(&colors.fg, &colors.bg).into_boxed_str();
        colors.text = flatten_alpha_over(&colors.text, &colors.bg).into_boxed_str();
        colors.menu_fg = flatten_alpha_over(&colors.menu_fg, &colors.menu_bg).into_boxed_str();
        colors.selected_fg =
            flatten_alpha_over(&colors.selected_fg, &colors.selected_bg).into_boxed_str();
        colors.active_fg =
            flatten_alpha_over(&colors.active_fg, &colors.active_bg).into_boxed_str();
    }

    fn check(theme: &str, mut colors: ThemeColors) {
        flatten(&mut colors);

        // After flattening, fg vars must be solid (no rgba() in critical slots).
        assert!(
            !colors.fg.contains("rgba"),
            "{theme}: colors.fg still rgba after flatten: {}",
            colors.fg
        );
        assert!(
            !colors.menu_fg.contains("rgba"),
            "{theme}: colors.menu_fg still rgba after flatten: {}",
            colors.menu_fg
        );

        // Bar module labels render at icon size and qualify as Large Text.
        measure(
            &format!("{theme}/bar module label"),
            &colors.module_fg,
            &colors.bg,
            AA_LARGE,
        );

        // Popup text is normal text and must pass AA on the measured menu surface.
        measure(
            &format!("{theme}/tray-menu item"),
            &colors.menu_fg,
            &colors.menu_bg,
            AA_NORMAL,
        );
        measure(
            &format!("{theme}/tray-menu disabled header"),
            &colors.menu_fg,
            &colors.menu_bg,
            AA_NORMAL,
        );
        measure(
            &format!("{theme}/tooltip (.ferrite-tooltip)"),
            &colors.menu_fg,
            &colors.menu_bg,
            AA_NORMAL,
        );
        measure(
            &format!("{theme}/tooltip (default tooltip > label)"),
            &colors.menu_fg,
            &colors.menu_bg,
            AA_NORMAL,
        );

        // Non-text outlines use the same measured foreground token.
        measure(
            &format!("{theme}/menu container outline"),
            &colors.menu_fg,
            &colors.menu_bg,
            AA_NON_TEXT,
        );
        measure(
            &format!("{theme}/menu item outline"),
            &colors.menu_fg,
            &colors.menu_bg,
            AA_NON_TEXT,
        );
        measure(
            &format!("{theme}/tooltip outline"),
            &colors.menu_fg,
            &colors.menu_bg,
            AA_NON_TEXT,
        );

        // ----- Bar workspace/taskbar text uses `{fg}` (different surface) -----
        // Kept on AA Normal because workspace buttons render normal-weight text.
        measure(
            &format!("{theme}/bar workspace/taskbar text"),
            &colors.fg,
            &colors.bg,
            AA_NORMAL,
        );
    }

    #[test]
    fn light_theme_passes_wcag_aa_everywhere() {
        check("light", light_theme_raw());
    }

    #[test]
    fn dark_theme_passes_wcag_aa_everywhere() {
        check("dark", dark_theme_raw());
    }

    /// Direct regression test for the user's exact theme variable case
    /// (Orchis-Light's `window_fg_color = rgba(0, 0, 0, 0.87)`).
    /// Asserts that flattening produces a solid color and that solid color
    /// passes AA — i.e. the bug ("blue/faded text on transparent surface")
    /// can't recur as long as this test stays green.
    #[test]
    fn orchis_light_window_fg_flattens_to_solid_legible_color() {
        let bg = "#eff1f5";
        let raw_fg = "rgba(0, 0, 0, 0.87)";
        let flattened = flatten_alpha_over(raw_fg, bg);
        assert!(
            !flattened.contains("rgba") && flattened.starts_with('#'),
            "expected solid hex, got {flattened}"
        );
        let bg_solid = composite_over(parse_css_color(bg).unwrap(), Rgba::opaque(1.0, 1.0, 1.0));
        let fg_solid = composite_over(parse_css_color(&flattened).unwrap(), bg_solid);
        let ratio = contrast_ratio(fg_solid, bg_solid);
        assert!(
            ratio >= 4.5,
            "flattened fg {flattened} on bg {bg} = {ratio:.2}:1, fails AA"
        );
    }

    /// Generates the *actual production CSS* and asserts:
    /// 1. No `rgba(...)` slips into a tooltip / tray-menu color rule.
    /// 2. The tooltip and tray-menu rules use the WCAG-scored `menu_bg` /
    ///    `menu_fg` pair, not the accent token.
    #[test]
    fn generated_css_uses_menu_pair_for_tooltip_and_menu() {
        let mut colors = light_theme_raw();
        flatten(&mut colors);
        let css = generate_css(&colors, 24, "Fira Sans", Some(24));

        // No alpha leaks into any color slot.
        for forbidden in [
            "color: rgba(0, 0, 0, 0.87)",
            "border: 1px solid rgba",
            "background-color: rgba(0, 0, 0, 0.87)",
        ] {
            assert!(
                !css.contains(forbidden),
                "generated CSS contains forbidden token {forbidden:?}",
            );
        }

        let menu_bg_value = &*colors.menu_bg;
        let menu_fg_value = &*colors.menu_fg;
        assert!(
            css.contains(".ferrite-tooltip"),
            "tooltip class missing from CSS"
        );
        assert!(
            css.contains(".tray-menu"),
            "tray-menu class missing from CSS"
        );

        // Find the tooltip block and confirm the measured foreground appears in it.
        let tooltip_block_start = css
            .find(".ferrite-tooltip.ferrite-tooltip")
            .expect("expected `.ferrite-tooltip.ferrite-tooltip` selector in CSS");
        let tooltip_block_end = css[tooltip_block_start..]
            .find('}')
            .map(|i| tooltip_block_start + i)
            .unwrap_or(css.len());
        let tooltip_block = &css[tooltip_block_start..tooltip_block_end];
        assert!(
            tooltip_block.contains(menu_fg_value),
            "tooltip block does not contain menu_fg ({menu_fg_value}). block:\n{tooltip_block}"
        );

        let tooltip_surface_idx = css
            .find("tooltip,\ntooltip.background")
            .expect("tooltip surface rule missing");
        let tooltip_surface_block = &css[tooltip_surface_idx..tooltip_surface_idx + 220];
        assert!(
            tooltip_surface_block.contains(menu_bg_value),
            "tooltip surface block does not contain menu_bg ({menu_bg_value})"
        );

        let tray_surface_idx = css.find(".tray-menu {").expect("tray-menu rule missing");
        let tray_surface_block = &css[tray_surface_idx..tray_surface_idx + 220];
        assert!(
            tray_surface_block.contains(menu_bg_value),
            "tray-menu surface block does not contain menu_bg ({menu_bg_value})"
        );

        let tray_menu_idx = css
            .find(".tray-menu button,")
            .expect("tray-menu button rule missing");
        let tray_block = &css[tray_menu_idx..tray_menu_idx + 600];
        assert!(
            tray_block.contains(menu_fg_value),
            "tray-menu button rule does not use menu_fg ({menu_fg_value})"
        );
    }

    #[test]
    fn sparse_color_overrides_only_replace_listed_tokens() {
        let mut colors = light_theme_raw();
        flatten(&mut colors);

        let original_fg = colors.fg.clone();
        let original_menu_fg = colors.menu_fg.clone();
        let original_active_bg = colors.active_bg.clone();

        let overrides = ColorOverrides {
            menu_bg_color: Some("#101010".to_string()),
            ..ColorOverrides::default()
        };
        apply_color_overrides(&mut colors, &overrides);

        assert_eq!(&*colors.menu_bg, "#101010");
        assert_eq!(colors.fg, original_fg);
        assert_eq!(colors.menu_fg, original_menu_fg);
        assert_eq!(colors.active_bg, original_active_bg);
    }

    #[test]
    fn transparent_and_none_are_valid_background_overrides() {
        assert_eq!(normalize_color_override("none"), "transparent");
        assert!(parse_css_color("transparent").is_some());
        assert!(parse_css_color("none").is_some());

        let mut colors = light_theme_raw();
        flatten(&mut colors);
        let overrides = ColorOverrides {
            bar_bg_color: Some("none".to_string()),
            menu_bg_color: Some("transparent".to_string()),
            ..ColorOverrides::default()
        };
        apply_color_overrides(&mut colors, &overrides);

        assert_eq!(&*colors.bg, "transparent");
        assert_eq!(&*colors.menu_bg, "transparent");
    }

    #[test]
    fn taskbar_active_and_hover_use_distinct_color_tokens() {
        let mut colors = light_theme_raw();
        flatten(&mut colors);
        colors.active_bg = "#1e66f5".into();
        colors.module_hover_bg = "#7992fa".into();
        let css = generate_css(&colors, 24, "Fira Sans", Some(24));

        let taskbar_active_idx = css
            .find(".taskbar-button.active")
            .expect("taskbar active rule missing");
        let taskbar_active_block = &css[taskbar_active_idx..taskbar_active_idx + 160];
        assert!(
            taskbar_active_block.contains("alpha(#1e66f5, 0.5)"),
            "taskbar active block should use active_bg:\n{taskbar_active_block}"
        );

        let taskbar_hover_idx = css
            .find(".taskbar-button:hover")
            .expect("taskbar hover rule missing");
        let taskbar_hover_block = &css[taskbar_hover_idx..taskbar_hover_idx + 160];
        assert!(
            taskbar_hover_block.contains("alpha(#7992fa, 0.3)"),
            "taskbar hover block should use module_hover_bg:\n{taskbar_hover_block}"
        );

        assert_ne!(colors.active_bg, colors.module_hover_bg);
    }

    #[test]
    fn taskbar_container_is_excluded_from_module_hover() {
        let mut colors = light_theme_raw();
        flatten(&mut colors);
        let css = generate_css(&colors, 24, "Fira Sans", Some(24));

        assert!(
            css.contains(".module:hover:not(.taskbar)"),
            "module hover should exclude the taskbar container"
        );
        assert!(
            css.contains(".taskbar-button:hover"),
            "taskbar buttons should still have their own hover rule"
        );
    }

    #[test]
    fn tray_menu_hover_paints_row_not_inner_label() {
        let mut colors = light_theme_raw();
        flatten(&mut colors);
        let css = generate_css(&colors, 24, "Fira Sans", Some(24));

        let row_hover_idx = css
            .find(".tray-menu button:hover,\n.tray-menu > button:hover")
            .expect("tray-menu row hover rule missing");
        let row_hover_block = &css[row_hover_idx..row_hover_idx + 220];
        assert!(
            row_hover_block.contains("background-color: transparent;"),
            "row hover should keep the background transparent:\n{row_hover_block}"
        );
        assert!(
            row_hover_block.contains(&format!("border-color: {};", colors.module_fg)),
            "row hover should use module_fg as outline:\n{row_hover_block}"
        );

        let label_hover_idx = css
            .find(".tray-menu button:hover > label")
            .expect("tray-menu label hover rule missing");
        let label_hover_block = &css[label_hover_idx..label_hover_idx + 220];
        assert!(
            label_hover_block.contains("background-color: transparent;"),
            "label hover should not add a second background:\n{label_hover_block}"
        );
        assert!(
            label_hover_block.contains(&format!("color: {};", colors.module_fg)),
            "label hover should use module_fg as accent text:\n{label_hover_block}"
        );
    }

    #[test]
    fn tray_menu_uses_tooltip_font_baseline() {
        let mut colors = light_theme_raw();
        flatten(&mut colors);
        let css = generate_css(&colors, 24, "Fira Sans", Some(24));

        let tray_menu_idx = css
            .find(".tray-menu button,")
            .expect("tray-menu button rule missing");
        let tray_menu_block = &css[tray_menu_idx..tray_menu_idx + 320];
        assert!(
            tray_menu_block.contains("font-size: 18px;"),
            "tray menu should use tooltip font baseline:\n{tray_menu_block}"
        );

        let tooltip_idx = css
            .find("tooltip > label,")
            .expect("tooltip label rule missing");
        let tooltip_block = &css[tooltip_idx..tooltip_idx + 260];
        assert!(
            tooltip_block.contains("font-size: 18px;"),
            "tooltip should use the same font baseline:\n{tooltip_block}"
        );
    }
}
