use crate::models::{Channel, Provider};
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, TextureHandle, Ui, Vec2};

// livTvee "Glass" design tokens — Apple TV–inspired: dark, translucent surfaces over a soft,
// artwork-tinted backdrop, white focus, Apple system colours.
// Surfaces are premultiplied RGBA so they read as frosted layers, not flat paint.

/// Window canvas when Windows acrylic isn't available (opaque).
pub const BG: Color32 = Color32::from_rgb(12, 12, 16);
/// Canvas tint laid over Windows acrylic: dark enough for contrast, thin enough to see the blur.
pub const BG_OVER_ACRYLIC: Color32 = Color32::from_rgba_premultiplied(8, 8, 11, 150);
pub const SURFACE_LOWEST: Color32 = Color32::from_rgba_premultiplied(5, 5, 7, 170);
pub const SURFACE_LOW: Color32 = Color32::from_rgba_premultiplied(9, 10, 13, 120);
/// Frosted glass panel: sidebar, cards, groups.
pub const CARD: Color32 = Color32::from_rgba_premultiplied(17, 18, 24, 150);
/// White lift layer for hover / inner fills on glass.
pub const SURFACE: Color32 = Color32::from_rgba_premultiplied(18, 18, 18, 18);
pub const SURFACE2: Color32 = Color32::from_rgba_premultiplied(8, 8, 11, 160);
pub const SECONDARY: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 24);
pub const SURFACE_BRIGHT: Color32 = Color32::from_rgba_premultiplied(34, 34, 34, 34);
/// Dense glass for things floating over content (menus, toasts, popovers).
pub const POPOVER: Color32 = Color32::from_rgba_premultiplied(26, 27, 33, 236);
#[allow(dead_code)]
pub const BORDER: Color32 = Color32::from_rgba_premultiplied(30, 30, 30, 30);
#[allow(dead_code)]
pub const BORDER_HOVER: Color32 = Color32::from_rgba_premultiplied(64, 64, 64, 64);
#[allow(dead_code)]
pub const OUTLINE: Color32 = Color32::from_rgb(142, 142, 147);
pub const TEXT: Color32 = Color32::from_rgb(245, 245, 247); // Apple label
pub const TEXT2: Color32 = Color32::from_rgb(184, 184, 190); // secondary label
pub const MUTED: Color32 = Color32::from_rgb(152, 152, 159);
// Tertiary label: 4.8:1 on the darkest card tint (rgb 22,22,28), above the 4.5:1 floor.
pub const DIM: Color32 = Color32::from_rgb(132, 132, 140);
/// Text on the white focus / primary fill.
pub const INK: Color32 = Color32::from_rgb(20, 20, 23);
/// Links and selected labels (Apple system blue, dark mode).
pub const PRIMARY: Color32 = Color32::from_rgb(64, 156, 255);
/// Focus / primary fill: Apple TV uses white.
pub const ACCENT: Color32 = Color32::from_rgb(242, 242, 245);
pub const LIVE_RED: Color32 = Color32::from_rgb(255, 69, 58); // systemRed
#[allow(dead_code)]
pub const TERTIARY: Color32 = Color32::from_rgb(255, 159, 150);
pub const GREEN: Color32 = Color32::from_rgb(48, 209, 88); // systemGreen
#[allow(dead_code)]
pub const GREEN_CONTAINER: Color32 = Color32::from_rgb(0, 150, 70);
pub const AMBER: Color32 = Color32::from_rgb(255, 214, 10); // systemYellow
/// Card / panel outline: none — glass surfaces separate by tint and shadow alone.
pub const BORDER_SUBTLE: Color32 = Color32::TRANSPARENT;
/// Thin separator lines between rows inside a list or group.
pub const DIVIDER: Color32 = Color32::from_rgba_premultiplied(20, 20, 20, 20);

// Spacing scale
pub const SP_XS: f32 = 4.0;
pub const SP_S: f32 = 8.0;
pub const SP_M: f32 = 12.0;
pub const SP_L: f32 = 16.0;
pub const SP_XL: f32 = 24.0;
pub const SP_2XL: f32 = 32.0;

// Corner radii
pub const R_M: f32 = 12.0;
pub const R_L: f32 = 18.0;

// Type scale
pub const FS_DISPLAY: f32 = 32.0;
pub const FS_TITLE: f32 = 19.0;
pub const FS_BODY: f32 = 13.5;
pub const FS_SMALL: f32 = 12.0;
pub const FS_MICRO: f32 = 10.5;

/// Content column cap so pages don't stretch edge-to-edge on wide monitors.
pub const CONTENT_MAX_W: f32 = 1440.0;

/// Responsive sizing: returns `min` at or below `from`, `max` at or above `to`, and a linear
/// blend in between. Use it with the space a component actually has (width or height) so
/// sizes track the window smoothly instead of jumping at fixed breakpoints.
pub fn fluid(space: f32, from: f32, to: f32, min: f32, max: f32) -> f32 {
    if to <= from {
        return max;
    }
    let t = ((space - from) / (to - from)).clamp(0.0, 1.0);
    (min + (max - min) * t).round()
}

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Home,
    Tv,
    Radio,
    Sparkles,
    Calendar,
    #[allow(dead_code)]
    Star,
    #[allow(dead_code)]
    StarFilled,
    Heart,
    HeartFilled,
    Search,
    Settings,
    Refresh,
    Play,
    Pause,
    Volume,
    VolumeMute,
    Maximize,
    Close,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronDown,
    Lock,
    ExternalLink,
    Bolt,
    Bell,
    Clock,
    CheckCircle,
    FullscreenEnter,
    FullscreenExit,
    AspectFit,
    AspectFill,
    AudioTrack,
    List,
    Grid,
}

pub(crate) const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
pub(crate) const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
pub(crate) const INTER_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");

/// Font family for emphasised text (`RichText::strong` only brightens colour in egui).
pub fn semibold() -> egui::FontFamily {
    egui::FontFamily::Name("semibold".into())
}

/// Font family for large titles.
pub fn bold() -> egui::FontFamily {
    egui::FontFamily::Name("bold".into())
}

/// Font files, with the face to use in each, in the order to try them.
#[cfg(not(target_os = "linux"))]
fn system_fallback_fonts() -> Vec<(std::path::PathBuf, u32)> {
    let paths: &[&str] = if cfg!(windows) {
        &[
            "C:\\Windows\\Fonts\\malgun.ttf",
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\YuGothM.ttc",
            "C:\\Windows\\Fonts\\Nirmala.ttc",
            "C:\\Windows\\Fonts\\seguisym.ttf",
            "C:\\Windows\\Fonts\\seguiemj.ttf",
        ]
    } else {
        &[
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        ]
    };
    paths.iter().map(|p| (p.into(), 0)).collect()
}

/// Linux keeps fonts in different places, so ask fontconfig for one per script.
#[cfg(target_os = "linux")]
fn system_fallback_fonts() -> Vec<(std::path::PathBuf, u32)> {
    const LANGS: &[&str] = &[
        "ko", "zh-cn", "ja", "hi", "bn", "ta", "te", "kn", "ml", "gu", "pa", "or", "ar",
    ];
    // Start them all first: one after the other they would hold up the launch.
    let lookups: Vec<_> = LANGS
        .iter()
        .map(|lang| {
            let child = std::process::Command::new("fc-match")
                .args(["-f", "%{file}\n%{index}\n%{lang}"])
                .arg(format!("sans-serif:lang={lang}"))
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn();
            (lang, child)
        })
        .collect();
    let mut found: Vec<(std::path::PathBuf, u32)> = Vec::new();
    for (lang, child) in lookups {
        let Ok(out) = child.and_then(|c| c.wait_with_output()) else {
            tracing::warn!("fc-match failed for {lang}: that script may show as boxes");
            continue;
        };
        if let Some(font) = parse_fc_match(&String::from_utf8_lossy(&out.stdout), lang) {
            // One CJK file covers three languages.
            if !found.iter().any(|(path, _)| *path == font.0) {
                found.push(font);
            }
        }
    }
    found
}

/// Reads "file\nindex\nlanguages". fc-match always names some font, so check that it has `lang`.
#[cfg(target_os = "linux")]
fn parse_fc_match(out: &str, lang: &str) -> Option<(std::path::PathBuf, u32)> {
    let mut lines = out.lines();
    let (file, index, langs) = (lines.next()?, lines.next()?, lines.next()?);
    // The high bits of the index pick a variable font's named style.
    let index = index.parse::<u32>().ok()? & 0xffff;
    langs
        .split('|')
        .any(|l| l == lang)
        .then(|| (file.into(), index))
}

pub fn build_font_definitions() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        ("inter", INTER_REGULAR),
        ("inter_semibold", INTER_SEMIBOLD),
        ("inter_bold", INTER_BOLD),
    ] {
        fonts.font_data.insert(
            name.to_string(),
            std::sync::Arc::new(egui::FontData::from_static(bytes)),
        );
    }
    if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        fam.insert(0, "inter".to_string());
    }
    // Weighted families fall back to the regular stack for glyphs Inter lacks.
    let regular_stack = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (fam, face) in [(semibold(), "inter_semibold"), (bold(), "inter_bold")] {
        let mut stack = vec![face.to_string()];
        stack.extend(regular_stack.iter().cloned());
        fonts.families.insert(fam, stack);
    }

    // System fonts for the scripts Inter lacks (Korean, Chinese, Japanese, Indic, Arabic, symbols),
    // so channel names and programme titles never show as empty boxes.
    let families = [
        egui::FontFamily::Proportional,
        egui::FontFamily::Monospace,
        semibold(),
        bold(),
    ];
    for (i, (path, index)) in system_fallback_fonts().into_iter().enumerate() {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        // egui panics on a font it can't read.
        if ab_glyph::FontRef::try_from_slice_and_index(&bytes, index).is_err() {
            tracing::warn!("skipping unreadable font {}", path.display());
            continue;
        }
        let name = format!("system_{i}");
        let mut data = egui::FontData::from_owned(bytes);
        data.index = index;
        fonts
            .font_data
            .insert(name.clone(), std::sync::Arc::new(data));
        for family in &families {
            if let Some(stack) = fonts.families.get_mut(family) {
                stack.push(name.clone());
            }
        }
    }
    fonts
}

pub fn apply_shadcn_theme(ctx: &egui::Context) {
    ctx.set_fonts(build_font_definitions());

    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.window_fill = POPOVER;
    style.visuals.panel_fill = Color32::TRANSPARENT;
    style.visuals.faint_bg_color = SURFACE_LOW;
    style.visuals.extreme_bg_color = SURFACE_LOWEST;
    style.visuals.window_stroke = Stroke::NONE;
    style.visuals.window_corner_radius = CornerRadius::same(18);
    style.visuals.menu_corner_radius = CornerRadius::same(14);
    style.visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 12],
        blur: 36,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    style.visuals.window_shadow = style.visuals.popup_shadow;
    style.visuals.widgets.noninteractive.bg_fill = CARD;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT2);
    style.visuals.widgets.inactive.bg_fill = SURFACE;
    style.visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(R_M as u8);
    style.visuals.widgets.hovered.bg_fill = SURFACE_BRIGHT;
    style.visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(R_M as u8);
    style.visuals.widgets.active.bg_fill = ACCENT;
    style.visuals.widgets.active.bg_stroke = Stroke::NONE;
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, INK);
    style.visuals.widgets.open.bg_fill = SURFACE_BRIGHT;
    style.visuals.widgets.active.corner_radius = CornerRadius::same(R_M as u8);
    style.visuals.selection.bg_fill =
        Color32::from_rgba_unmultiplied(PRIMARY.r(), PRIMARY.g(), PRIMARY.b(), 70);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, PRIMARY);
    style.spacing.item_spacing = Vec2::new(SP_S, SP_S);
    style.spacing.button_padding = Vec2::new(SP_M, 6.0);
    let mut scroll = egui::style::ScrollStyle::solid();
    scroll.bar_width = 7.0;
    scroll.handle_min_length = 24.0;
    scroll.bar_inner_margin = 4.0;
    scroll.bar_outer_margin = 2.0;
    style.spacing.scroll = scroll;
    style.interaction.selectable_labels = false;
    // Slightly slower, smoother default animations (egui's own fades and collapses).
    style.animation_time = 0.2;
    // Wheel scrolling glides and settles instead of jumping.
    style.scroll_animation = egui::style::ScrollAnimation {
        points_per_second: 1400.0,
        duration: egui::Rangef::new(0.18, 0.4),
    };
    ctx.set_style(style);
}

pub fn draw_icon_at(painter: &egui::Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let r = size * 0.42;
    let s = Stroke::new(1.5_f32, color);
    let cx = center.x;
    let cy = center.y;

    match icon {
        Icon::Home => {
            painter.line_segment([Pos2::new(cx - r, cy - r * 0.1), Pos2::new(cx, cy - r)], s);
            painter.line_segment([Pos2::new(cx, cy - r), Pos2::new(cx + r, cy - r * 0.1)], s);
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.72, cy - r * 0.25),
                    Pos2::new(cx - r * 0.72, cy + r * 0.9),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.72, cy - r * 0.25),
                    Pos2::new(cx + r * 0.72, cy + r * 0.9),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.72, cy + r * 0.9),
                    Pos2::new(cx + r * 0.72, cy + r * 0.9),
                ],
                s,
            );
        }
        Icon::Tv => {
            let rect =
                Rect::from_center_size(Pos2::new(cx, cy + r * 0.15), Vec2::new(r * 1.9, r * 1.3));
            painter.rect_stroke(rect, 2.5, s, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.45, cy - r * 0.95),
                    Pos2::new(cx, cy - r * 0.5),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.45, cy - r * 0.95),
                    Pos2::new(cx, cy - r * 0.5),
                ],
                s,
            );
        }
        Icon::Radio => {
            painter.circle_filled(center, 2.0, color);
            let a1 = r * 0.6;
            let a2 = r * 1.0;
            painter.circle_stroke(center, a1, Stroke::new(1.2_f32, color));
            painter.circle_stroke(center, a2, Stroke::new(1.0_f32, color));
        }
        Icon::Sparkles => {
            painter.line_segment([Pos2::new(cx, cy - r), Pos2::new(cx, cy + r)], s);
            painter.line_segment([Pos2::new(cx - r, cy), Pos2::new(cx + r, cy)], s);
            let d = r * 0.55;
            painter.line_segment([Pos2::new(cx - d, cy - d), Pos2::new(cx + d, cy + d)], s);
            painter.line_segment([Pos2::new(cx + d, cy - d), Pos2::new(cx - d, cy + d)], s);
        }
        Icon::Calendar => {
            let rect =
                Rect::from_center_size(Pos2::new(cx, cy + r * 0.1), Vec2::new(r * 1.7, r * 1.6));
            painter.rect_stroke(rect, 2.5, s, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(rect.left(), cy - r * 0.2),
                    Pos2::new(rect.right(), cy - r * 0.2),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.4, rect.top() - 2.0),
                    Pos2::new(cx - r * 0.4, rect.top() + 2.5),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.4, rect.top() - 2.0),
                    Pos2::new(cx + r * 0.4, rect.top() + 2.5),
                ],
                s,
            );
        }
        Icon::Star | Icon::StarFilled => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let rad = if i % 2 == 0 { r } else { r * 0.44 };
                let ang = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                pts.push(Pos2::new(cx + rad * ang.cos(), cy + rad * ang.sin()));
            }
            if matches!(icon, Icon::StarFilled) {
                painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            } else {
                pts.push(pts[0]);
                painter.add(egui::Shape::line(pts, s));
            }
        }
        Icon::Heart | Icon::HeartFilled => {
            let pts = vec![
                Pos2::new(cx, cy + r * 0.85),
                Pos2::new(cx - r * 0.95, cy - r * 0.05),
                Pos2::new(cx - r * 0.52, cy - r * 0.72),
                Pos2::new(cx, cy - r * 0.28),
                Pos2::new(cx + r * 0.52, cy - r * 0.72),
                Pos2::new(cx + r * 0.95, cy - r * 0.05),
            ];
            if matches!(icon, Icon::HeartFilled) {
                painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            } else {
                let mut closed = pts;
                closed.push(closed[0]);
                painter.add(egui::Shape::line(closed, s));
            }
        }
        Icon::Search => {
            let c = Pos2::new(cx - r * 0.15, cy - r * 0.15);
            painter.circle_stroke(c, r * 0.65, s);
            painter.line_segment(
                [
                    Pos2::new(c.x + r * 0.46, c.y + r * 0.46),
                    Pos2::new(cx + r * 0.9, cy + r * 0.9),
                ],
                s,
            );
        }
        Icon::Settings => {
            painter.circle_stroke(center, r * 0.42, s);
            for i in 0..6 {
                let ang = (i as f32) * std::f32::consts::PI / 3.0;
                let p0 = Pos2::new(cx + r * 0.65 * ang.cos(), cy + r * 0.65 * ang.sin());
                let p1 = Pos2::new(cx + r * 0.95 * ang.cos(), cy + r * 0.95 * ang.sin());
                painter.line_segment([p0, p1], s);
            }
        }
        Icon::Refresh => {
            let n = 10;
            let mut pts = Vec::with_capacity(n);
            for i in 0..n {
                let ang = -0.4 + (i as f32) * (std::f32::consts::TAU * 0.78) / ((n - 1) as f32);
                pts.push(Pos2::new(
                    cx + r * 0.8 * ang.cos(),
                    cy + r * 0.8 * ang.sin(),
                ));
            }
            painter.add(egui::Shape::line(pts, s));
            let tip = Pos2::new(
                cx + r * 0.8 * (-0.4_f32).cos(),
                cy + r * 0.8 * (-0.4_f32).sin(),
            );
            painter.line_segment([tip, Pos2::new(tip.x - 4.0, tip.y - 2.0)], s);
            painter.line_segment([tip, Pos2::new(tip.x + 1.0, tip.y - 4.5)], s);
        }
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(cx - r * 0.55, cy - r * 0.78),
                    Pos2::new(cx + r * 0.85, cy),
                    Pos2::new(cx - r * 0.55, cy + r * 0.78),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            let w = (r * 0.36).max(2.0);
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(cx - r * 0.38, cy), Vec2::new(w, r * 1.4)),
                1.0,
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(cx + r * 0.38, cy), Vec2::new(w, r * 1.4)),
                1.0,
                color,
            );
        }
        Icon::Volume | Icon::VolumeMute => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(cx - r * 0.8, cy - r * 0.35),
                    Pos2::new(cx - r * 0.3, cy - r * 0.35),
                    Pos2::new(cx + r * 0.15, cy - r * 0.75),
                    Pos2::new(cx + r * 0.15, cy + r * 0.75),
                    Pos2::new(cx - r * 0.3, cy + r * 0.35),
                    Pos2::new(cx - r * 0.8, cy + r * 0.35),
                ],
                color,
                Stroke::NONE,
            ));
            if matches!(icon, Icon::Volume) {
                painter.line_segment(
                    [
                        Pos2::new(cx + r * 0.5, cy - r * 0.4),
                        Pos2::new(cx + r * 0.5, cy + r * 0.4),
                    ],
                    s,
                );
                painter.line_segment(
                    [
                        Pos2::new(cx + r * 0.85, cy - r * 0.65),
                        Pos2::new(cx + r * 0.85, cy + r * 0.65),
                    ],
                    s,
                );
            } else {
                painter.line_segment(
                    [
                        Pos2::new(cx + r * 0.4, cy - r * 0.4),
                        Pos2::new(cx + r * 0.9, cy + r * 0.4),
                    ],
                    s,
                );
                painter.line_segment(
                    [
                        Pos2::new(cx + r * 0.9, cy - r * 0.4),
                        Pos2::new(cx + r * 0.4, cy + r * 0.4),
                    ],
                    s,
                );
            }
        }
        Icon::Maximize => {
            let d = r * 0.8;
            let k = r * 0.4;
            painter.line_segment(
                [Pos2::new(cx - d, cy - d), Pos2::new(cx - d + k, cy - d)],
                s,
            );
            painter.line_segment(
                [Pos2::new(cx - d, cy - d), Pos2::new(cx - d, cy - d + k)],
                s,
            );
            painter.line_segment(
                [Pos2::new(cx + d, cy - d), Pos2::new(cx + d - k, cy - d)],
                s,
            );
            painter.line_segment(
                [Pos2::new(cx + d, cy - d), Pos2::new(cx + d, cy - d + k)],
                s,
            );
            painter.line_segment(
                [Pos2::new(cx - d, cy + d), Pos2::new(cx - d + k, cy + d)],
                s,
            );
            painter.line_segment(
                [Pos2::new(cx - d, cy + d), Pos2::new(cx - d, cy + d - k)],
                s,
            );
            painter.line_segment(
                [Pos2::new(cx + d, cy + d), Pos2::new(cx + d - k, cy + d)],
                s,
            );
            painter.line_segment(
                [Pos2::new(cx + d, cy + d), Pos2::new(cx + d, cy + d - k)],
                s,
            );
        }
        Icon::Close => {
            let d = r * 0.65;
            painter.line_segment([Pos2::new(cx - d, cy - d), Pos2::new(cx + d, cy + d)], s);
            painter.line_segment([Pos2::new(cx + d, cy - d), Pos2::new(cx - d, cy + d)], s);
        }
        Icon::ChevronLeft => {
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.3, cy - r * 0.7),
                    Pos2::new(cx - r * 0.4, cy),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.4, cy),
                    Pos2::new(cx + r * 0.3, cy + r * 0.7),
                ],
                s,
            );
        }
        Icon::ChevronRight => {
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.3, cy - r * 0.7),
                    Pos2::new(cx + r * 0.4, cy),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.4, cy),
                    Pos2::new(cx - r * 0.3, cy + r * 0.7),
                ],
                s,
            );
        }
        Icon::ChevronUp => {
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.65, cy + r * 0.25),
                    Pos2::new(cx, cy - r * 0.4),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx, cy - r * 0.4),
                    Pos2::new(cx + r * 0.65, cy + r * 0.25),
                ],
                s,
            );
        }
        Icon::ChevronDown => {
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.65, cy - r * 0.25),
                    Pos2::new(cx, cy + r * 0.4),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx, cy + r * 0.4),
                    Pos2::new(cx + r * 0.65, cy - r * 0.25),
                ],
                s,
            );
        }
        Icon::Lock => {
            let body =
                Rect::from_center_size(Pos2::new(cx, cy + r * 0.28), Vec2::new(r * 1.4, r * 1.05));
            painter.rect_stroke(body, 2.0, s, egui::StrokeKind::Middle);
            painter.circle_stroke(Pos2::new(cx, cy - r * 0.38), r * 0.42, s);
        }
        Icon::ExternalLink => {
            let box_r = Rect::from_center_size(
                Pos2::new(cx - r * 0.1, cy + r * 0.1),
                Vec2::new(r * 1.35, r * 1.35),
            );
            painter.rect_stroke(box_r, 2.0, s, egui::StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(cx, cy), Pos2::new(cx + r * 0.8, cy - r * 0.8)],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.3, cy - r * 0.8),
                    Pos2::new(cx + r * 0.8, cy - r * 0.8),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.8, cy - r * 0.3),
                    Pos2::new(cx + r * 0.8, cy - r * 0.8),
                ],
                s,
            );
        }
        Icon::Bolt => {
            let pts = vec![
                Pos2::new(cx + r * 0.15, cy - r * 0.95),
                Pos2::new(cx - r * 0.55, cy + r * 0.05),
                Pos2::new(cx + r * 0.05, cy + r * 0.05),
                Pos2::new(cx - r * 0.15, cy + r * 0.95),
                Pos2::new(cx + r * 0.55, cy - r * 0.05),
                Pos2::new(cx - r * 0.05, cy - r * 0.05),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Bell => {
            // Dome with straight shoulders flaring to a rim, then the clapper below.
            let mut pts = vec![
                Pos2::new(cx - r * 0.8, cy + r * 0.42),
                Pos2::new(cx - r * 0.56, cy + r * 0.16),
            ];
            let top = Pos2::new(cx, cy - r * 0.2);
            for i in 0..=12 {
                let a = std::f32::consts::PI * (1.0 + i as f32 / 12.0);
                pts.push(Pos2::new(
                    top.x + a.cos() * r * 0.56,
                    top.y + a.sin() * r * 0.6,
                ));
            }
            pts.push(Pos2::new(cx + r * 0.56, cy + r * 0.16));
            pts.push(Pos2::new(cx + r * 0.8, cy + r * 0.42));
            pts.push(Pos2::new(cx - r * 0.8, cy + r * 0.42));
            painter.add(egui::Shape::line(pts, s));
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.2, cy + r * 0.66),
                    Pos2::new(cx + r * 0.2, cy + r * 0.66),
                ],
                s,
            );
        }
        Icon::Clock => {
            painter.circle_stroke(center, r * 0.82, s);
            painter.line_segment([center, Pos2::new(cx, cy - r * 0.48)], s);
            painter.line_segment([center, Pos2::new(cx + r * 0.42, cy + r * 0.18)], s);
        }
        Icon::CheckCircle => {
            painter.circle_stroke(center, r * 0.84, s);
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.4, cy + r * 0.05),
                    Pos2::new(cx - r * 0.08, cy + r * 0.38),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.08, cy + r * 0.38),
                    Pos2::new(cx + r * 0.45, cy - r * 0.3),
                ],
                s,
            );
        }
        Icon::FullscreenEnter => {
            let arm = r * 0.45;
            // Top-left
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.85, cy - r * 0.85 + arm),
                    Pos2::new(cx - r * 0.85, cy - r * 0.85),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.85, cy - r * 0.85),
                    Pos2::new(cx - r * 0.85 + arm, cy - r * 0.85),
                ],
                s,
            );
            // Top-right
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.85 - arm, cy - r * 0.85),
                    Pos2::new(cx + r * 0.85, cy - r * 0.85),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.85, cy - r * 0.85),
                    Pos2::new(cx + r * 0.85, cy - r * 0.85 + arm),
                ],
                s,
            );
            // Bottom-left
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.85, cy + r * 0.85 - arm),
                    Pos2::new(cx - r * 0.85, cy + r * 0.85),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.85, cy + r * 0.85),
                    Pos2::new(cx - r * 0.85 + arm, cy + r * 0.85),
                ],
                s,
            );
            // Bottom-right
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.85 - arm, cy + r * 0.85),
                    Pos2::new(cx + r * 0.85, cy + r * 0.85),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.85, cy + r * 0.85),
                    Pos2::new(cx + r * 0.85, cy + r * 0.85 - arm),
                ],
                s,
            );
        }
        Icon::FullscreenExit => {
            let corner = r * 0.34;
            let outer = r * 0.85;
            // Top-left pointing inward
            painter.line_segment(
                [
                    Pos2::new(cx - outer, cy - corner),
                    Pos2::new(cx - corner, cy - corner),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - corner, cy - outer),
                    Pos2::new(cx - corner, cy - corner),
                ],
                s,
            );
            // Top-right pointing inward
            painter.line_segment(
                [
                    Pos2::new(cx + outer, cy - corner),
                    Pos2::new(cx + corner, cy - corner),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + corner, cy - outer),
                    Pos2::new(cx + corner, cy - corner),
                ],
                s,
            );
            // Bottom-left pointing inward
            painter.line_segment(
                [
                    Pos2::new(cx - outer, cy + corner),
                    Pos2::new(cx - corner, cy + corner),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - corner, cy + outer),
                    Pos2::new(cx - corner, cy + corner),
                ],
                s,
            );
            // Bottom-right pointing inward
            painter.line_segment(
                [
                    Pos2::new(cx + outer, cy + corner),
                    Pos2::new(cx + corner, cy + corner),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + corner, cy + outer),
                    Pos2::new(cx + corner, cy + corner),
                ],
                s,
            );
        }
        Icon::AspectFit => {
            let frame = Rect::from_center_size(center, Vec2::new(r * 1.85, r * 1.35));
            painter.rect_stroke(frame, 2.5, s, egui::StrokeKind::Middle);
            let inner = Rect::from_center_size(center, Vec2::new(r * 1.0, r * 0.72));
            painter.rect_filled(
                inner,
                1.5,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150),
            );
        }
        Icon::AspectFill => {
            let frame = Rect::from_center_size(center, Vec2::new(r * 1.85, r * 1.35));
            painter.rect_stroke(frame, 2.5, s, egui::StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(cx - r * 0.55, cy), Pos2::new(cx + r * 0.55, cy)],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.55, cy),
                    Pos2::new(cx - r * 0.3, cy - r * 0.25),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - r * 0.55, cy),
                    Pos2::new(cx - r * 0.3, cy + r * 0.25),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.55, cy),
                    Pos2::new(cx + r * 0.3, cy - r * 0.25),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + r * 0.55, cy),
                    Pos2::new(cx + r * 0.3, cy + r * 0.25),
                ],
                s,
            );
        }
        Icon::AudioTrack => {
            let heights = [0.42_f32, 0.85, 0.62, 0.78];
            let xs = [-0.62_f32, -0.21, 0.21, 0.62];
            for (dx, h) in xs.into_iter().zip(heights) {
                let x = cx + r * dx;
                painter.line_segment([Pos2::new(x, cy - r * h), Pos2::new(x, cy + r * h)], s);
            }
        }
        Icon::List => {
            for dy in [-0.7_f32, 0.0, 0.7] {
                let y = cy + r * dy;
                painter.circle_filled(Pos2::new(cx - r * 0.85, y), 1.4, color);
                painter.line_segment([Pos2::new(cx - r * 0.45, y), Pos2::new(cx + r, y)], s);
            }
        }
        Icon::Grid => {
            let h = r * 0.78;
            for (dx, dy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let c = Pos2::new(cx + dx * r * 0.52, cy + dy * r * 0.52);
                painter.rect_stroke(
                    Rect::from_center_size(c, Vec2::splat(h)),
                    1.5,
                    Stroke::new(1.3_f32, color),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }
}

pub fn draw_brand_mark(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let p = ui.painter_at(rect);
    // The app icon (assets/icon, scripts/make-icon.ps1): dark glass tile, blue TV, live dot.
    let radius = size * 0.26;
    p.rect_filled(rect, radius, Color32::from_rgb(28, 29, 38));
    let lower = Rect::from_min_max(Pos2::new(rect.left(), rect.center().y), rect.max);
    p.rect_filled(
        lower,
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: radius as u8,
            se: radius as u8,
        },
        Color32::from_rgba_premultiplied(0, 0, 0, 70),
    );
    draw_icon_at(&p, rect.center(), size * 0.62, Icon::Tv, PRIMARY);
    let r = size * 0.62 * 0.42;
    p.circle_filled(
        Pos2::new(rect.center().x, rect.center().y + r * 0.15),
        (r * 0.2).max(1.6),
        LIVE_RED,
    );
}

/// Shared fixed-height (19px) custom-painted pill so badges never stretch vertically inside row layouts.
fn alloc_micro_pill(
    ui: &mut Ui,
    text: &str,
    bg: Color32,
    fg: Color32,
    leading_w: f32,
    pad_x: f32,
) -> (Rect, f32) {
    let galley = egui::WidgetText::from(
        RichText::new(text)
            .size(10.0)
            .strong()
            .family(semibold())
            .color(fg),
    )
    .into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::FontSelection::Default,
    );
    let w = (pad_x * 2.0 + leading_w + galley.size().x).ceil();
    let h = 19.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
    ui.painter().rect_filled(rect, 999.0, bg);
    let text_x = rect.left() + pad_x + leading_w;
    let text_y = rect.center().y - galley.size().y * 0.5;
    ui.painter().galley(Pos2::new(text_x, text_y), galley, fg);
    (rect, pad_x)
}

pub fn draw_live_badge(ui: &mut Ui) {
    let (rect, pad_x) = alloc_micro_pill(ui, "LIVE", LIVE_RED, Color32::WHITE, 9.0, 7.0);
    ui.painter().circle_filled(
        Pos2::new(rect.left() + pad_x + 2.5, rect.center().y),
        2.3,
        Color32::WHITE,
    );
}

pub fn draw_hd_badge(ui: &mut Ui) {
    let bg = Color32::from_rgba_unmultiplied(12, 42, 34, 218);
    alloc_micro_pill(ui, "HD", bg, GREEN, 0.0, 7.0);
}

pub fn draw_shadcn_badge(ui: &mut Ui, text: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(
        ((color.r() as u16 + 22) / 5) as u8,
        ((color.g() as u16 + 24) / 5) as u8,
        ((color.b() as u16 + 32) / 5) as u8,
        215,
    );
    alloc_micro_pill(ui, text, bg, color, 0.0, 7.0);
}

pub fn draw_progress_bar(ui: &mut Ui, width: f32, height: f32, progress: f32, fill: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let p = ui.painter();
    let r = height * 0.5;
    p.rect_filled(rect, r, SECONDARY);
    let clamped = progress.clamp(0.0, 1.0);
    if clamped > 0.0 {
        let filled = Rect::from_min_size(rect.min, Vec2::new(rect.width() * clamped, height));
        p.rect_filled(filled, r, fill);
    }
}

/// Shared section header: title, optional dim subtitle (e.g. a count) and an optional
/// right-aligned text action ("See all"). Returns true when the action is clicked.
pub fn section_header(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    action: Option<&str>,
) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = SP_S + 2.0;
        ui.label(
            RichText::new(title)
                .size(FS_TITLE)
                .strong()
                .family(bold())
                .color(TEXT),
        );
        if let Some(sub) = subtitle {
            ui.label(RichText::new(sub).size(FS_SMALL).color(DIM));
        }
        if let Some(label) = action {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let resp = ui
                    .add(
                        egui::Label::new(
                            RichText::new(format!("{label}  ›"))
                                .size(FS_SMALL)
                                .strong()
                                .family(semibold())
                                .color(TEXT2),
                        )
                        .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.hovered() {
                    let r = resp.rect;
                    ui.painter().line_segment(
                        [
                            Pos2::new(r.left(), r.bottom() + 1.0),
                            Pos2::new(r.right(), r.bottom() + 1.0),
                        ],
                        Stroke::new(1.0_f32, TEXT2),
                    );
                }
                clicked = resp.clicked();
            });
        }
    });
    ui.add_space(SP_M);
    clicked
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        255,
    )
}

pub fn ambient_backdrop_shape(rect: Rect, seed_str: &str, corner: f32) -> egui::Shape {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return egui::Shape::Noop;
    }
    let mut h: u64 = 0xcbf29ce484222325;
    for b in seed_str.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    // (primary glow, secondary glow): calm cinematic hues over a near-black base.
    let palettes: [(Color32, Color32); 5] = [
        (
            Color32::from_rgb(30, 78, 150),
            Color32::from_rgb(20, 96, 86),
        ),
        (
            Color32::from_rgb(56, 62, 150),
            Color32::from_rgb(28, 80, 128),
        ),
        (
            Color32::from_rgb(20, 96, 124),
            Color32::from_rgb(26, 62, 104),
        ),
        (
            Color32::from_rgb(86, 54, 136),
            Color32::from_rgb(34, 66, 124),
        ),
        (
            Color32::from_rgb(36, 92, 140),
            Color32::from_rgb(24, 100, 72),
        ),
    ];
    let (glow_a, glow_b) = palettes[(h as usize) % palettes.len()];
    let base_l = Color32::from_rgb(13, 15, 21);
    let base_r = Color32::from_rgb(17, 20, 29);

    let grad_at = |p: Pos2| -> Color32 {
        let u = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let v = ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let base = lerp_color(base_l, base_r, u);
        // Main soft glow, upper right.
        let (dx, dy) = ((u - 0.84) / 0.62, (v - 0.28) / 1.05);
        let ia = (1.0 - (dx * dx + dy * dy).sqrt()).max(0.0);
        let c = lerp_color(base, glow_a, ia * ia * 0.82);
        // Faint secondary glow, bottom right.
        let (dx, dy) = ((u - 0.98) / 0.42, (v - 1.0) / 0.8);
        let ib = (1.0 - (dx * dx + dy * dy).sqrt()).max(0.0);
        lerp_color(c, glow_b, ib * ib * 0.45)
    };

    let r = corner
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
        .max(0.0);
    let center = rect.center();

    // Rounded-rect perimeter, with straight edges subdivided so the radial glow is sampled evenly.
    let segs = 6usize;
    let edge_segs = 10usize;
    let corners_arc = [
        (
            Pos2::new(rect.right() - r, rect.top() + r),
            -std::f32::consts::FRAC_PI_2,
            0.0_f32,
        ),
        (
            Pos2::new(rect.right() - r, rect.bottom() - r),
            0.0_f32,
            std::f32::consts::FRAC_PI_2,
        ),
        (
            Pos2::new(rect.left() + r, rect.bottom() - r),
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
        (
            Pos2::new(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
        ),
    ];
    let mut perim: Vec<Pos2> = Vec::new();
    for (i, (cc, a0, a1)) in corners_arc.iter().enumerate() {
        for s in 0..=segs {
            let t = (s as f32) / (segs as f32);
            let ang = a0 + (a1 - a0) * t;
            perim.push(Pos2::new(cc.x + r * ang.cos(), cc.y + r * ang.sin()));
        }
        let end = *perim.last().unwrap();
        let (ncc, na0, _) = corners_arc[(i + 1) % 4];
        let next = Pos2::new(ncc.x + r * na0.cos(), ncc.y + r * na0.sin());
        for s in 1..edge_segs {
            let t = (s as f32) / (edge_segs as f32);
            perim.push(end + (next - end) * t);
        }
    }

    // Concentric rings from the perimeter toward the center give the gradient radial resolution.
    let rings = 6usize;
    let n = perim.len() as u32;
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(center, grad_at(center));
    for k in 0..rings {
        let scale = 1.0 - (k as f32) / (rings as f32);
        for p in &perim {
            let q = center + (*p - center) * scale;
            mesh.colored_vertex(q, grad_at(q));
        }
    }
    // Quads between consecutive rings.
    for k in 0..(rings as u32 - 1) {
        let outer = 1 + k * n;
        let inner = 1 + (k + 1) * n;
        for i in 0..n {
            let j = (i + 1) % n;
            mesh.add_triangle(outer + i, outer + j, inner + i);
            mesh.add_triangle(inner + i, outer + j, inner + j);
        }
    }
    // Fan from the innermost ring to the center.
    let innermost = 1 + (rings as u32 - 1) * n;
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.add_triangle(0, innermost + i, innermost + j);
    }
    egui::Shape::mesh(mesh)
}

// ---------------------------------------------------------------------------------------------
// Glass, focus and backdrop helpers
// ---------------------------------------------------------------------------------------------

/// Ease-out cubic: fast start, gentle landing (Apple-style motion).
/// Size-specific letter spacing in points, from Inter's published dynamic-metrics formula
/// (`-0.0223 + 0.185·e^(-0.1745·size)` em): large text tightens (about -0.7 pt at 32 pt), small
/// text opens up slightly, body text stays near zero. Apple tracks SF the same way.
pub fn tracking(size: f32) -> f32 {
    size * (-0.0223 + 0.185 * (-0.1745 * size).exp())
}

pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Animated 0..1 focus amount for a widget id: rises over 0.22 s when `focused`, eased.
pub fn focus_amount(ctx: &egui::Context, id: egui::Id, focused: bool) -> f32 {
    let secs = if system_prefs().reduce_motion {
        0.0
    } else {
        0.22
    };
    let _ = secs; // reduced motion is handled inside `spring`
    spring(
        ctx,
        id.with("focus_lift"),
        if focused { 1.0 } else { 0.0 },
        0.3,
    )
    .clamp(0.0, 1.0)
}

/// A critically damped spring (Apple's damping ratio 1.0), tuned by `response`: roughly the
/// seconds it takes to arrive. Every frame continues from the current value *and velocity*, so
/// re-targeting mid-flight (hover off half-way, reversing the sidebar) never jumps and never hits
/// a velocity "brick wall". Settles without overshoot from rest. Instant under reduced motion.
/// Steps once per frame per `id`, however many times it's called.
pub fn spring(ctx: &egui::Context, id: egui::Id, target: f32, response: f32) -> f32 {
    let key = id.with("spring");
    let pass = ctx.cumulative_pass_nr();
    let state: Option<(f32, f32, u64)> = ctx.data(|d| d.get_temp(key));
    let (mut x, mut v) = match state {
        Some((x, _, p)) if p == pass => return x,
        Some((x, v, _)) => (x, v),
        None => (target, 0.0),
    };
    if system_prefs().reduce_motion || response <= 0.0 {
        x = target;
        v = 0.0;
    } else {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.05);
        let w = std::f32::consts::TAU / response;
        let d = x - target;
        let c = v + w * d;
        let e = (-w * dt).exp();
        // Exact solution of x'' = -w²(x - target) - 2w x' over dt.
        x = target + (d + c * dt) * e;
        v = (v - w * c * dt) * e;
        if (x - target).abs() < 1e-3 && v.abs() < 1e-2 {
            x = target;
            v = 0.0;
        } else {
            ctx.request_repaint();
        }
    }
    ctx.data_mut(|dm| dm.insert_temp(key, (x, v, pass)));
    x
}

/// Press feedback that starts on pointer-down: 0 at rest → 1 while held. Snaps in quickly and
/// springs back gently on release.
pub fn press_amount(ctx: &egui::Context, resp: &egui::Response) -> f32 {
    let down = resp.is_pointer_button_down_on();
    spring(
        ctx,
        resp.id.with("press"),
        if down { 1.0 } else { 0.0 },
        if down { 0.1 } else { 0.32 },
    )
    .clamp(0.0, 1.0)
}

/// `rect` shrunk a touch (to 96.5 %) while it is pressed, about its centre.
pub fn press_rect(ctx: &egui::Context, resp: &egui::Response, rect: Rect) -> Rect {
    let p = press_amount(ctx, resp);
    if p <= 0.001 {
        rect
    } else {
        Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.035 * p))
    }
}

/// Windows accessibility preferences the glass look must honour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SystemPrefs {
    /// Settings › Accessibility › Visual effects › Animation effects is off.
    pub reduce_motion: bool,
    /// Settings › Personalization › Colors › Transparency effects is on.
    pub transparency: bool,
}

/// Current system preferences, re-read at most every two seconds so a change applies live.
pub fn system_prefs() -> SystemPrefs {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static CACHE: Mutex<Option<(Instant, SystemPrefs)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, prefs)) = *cache {
        if at.elapsed() < Duration::from_secs(2) {
            return prefs;
        }
    }
    let prefs = read_system_prefs();
    *cache = Some((Instant::now(), prefs));
    prefs
}

#[cfg(windows)]
fn read_system_prefs() -> SystemPrefs {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };

    let mut animate: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL into `animate`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            &mut animate as *mut i32 as *mut _,
            0,
        )
    };
    let reduce_motion = ok != 0 && animate == 0;

    let wide = |s: &str| {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>()
    };
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("EnableTransparency");
    let mut value: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: valid NUL-terminated strings; `value` holds `size` bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut value as *mut u32 as *mut _,
            &mut size,
        )
    };
    let transparency = status != 0 || value != 0;
    SystemPrefs {
        reduce_motion,
        transparency,
    }
}

#[cfg(not(windows))]
fn read_system_prefs() -> SystemPrefs {
    SystemPrefs {
        reduce_motion: false,
        transparency: true,
    }
}

/// Frosted glass panel: translucent tint, a soft top sheen, a light-catching hairline and a
/// diffuse shadow. `fill` is usually [`CARD`]; pass [`POPOVER`] for floating surfaces.
pub fn paint_glass(painter: &egui::Painter, rect: Rect, radius: f32, fill: Color32, shadow: bool) {
    if shadow {
        let sh = egui::epaint::Shadow {
            offset: [0, 10],
            blur: 30,
            spread: 0,
            color: Color32::from_black_alpha(70),
        };
        painter.add(sh.as_shape(rect, CornerRadius::same(radius.round() as u8)));
    }
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
}

/// The Apple TV "focus" treatment for an artwork card: a lifted shadow under it and a white
/// edge glow around it. `t` is the eased focus amount (0..1).
pub fn paint_focus_lift(painter: &egui::Painter, rect: Rect, radius: f32, t: f32) {
    if t <= 0.01 {
        return;
    }
    let sh = egui::epaint::Shadow {
        offset: [0, (6.0 + 12.0 * t) as i8],
        blur: (18.0 + 26.0 * t) as u8,
        spread: 0,
        color: Color32::from_black_alpha((150.0 * t) as u8),
    };
    painter.add(sh.as_shape(rect, CornerRadius::same(radius.round() as u8)));
}

/// Diagonal specular sheen across a focused card (drawn on top of the artwork).
pub fn paint_specular(painter: &egui::Painter, rect: Rect, t: f32) {
    paint_specular_rounded(painter, rect, R_L, t);
}

/// Diagonal highlight from the top-left corner, drawn as a fan over the card's rounded outline
/// so it never shows a square corner.
pub fn paint_specular_rounded(painter: &egui::Painter, rect: Rect, radius: f32, t: f32) {
    if t <= 0.01 || rect.width() < 4.0 {
        return;
    }
    let peak = 34.0 * t;
    let shade = |p: Pos2| -> Color32 {
        let u = (p.x - rect.left()) / rect.width();
        let v = (p.y - rect.top()) / rect.height();
        let f = (1.0 - (u / 0.75 + v / 0.65)).max(0.0);
        Color32::from_white_alpha((peak * f) as u8)
    };
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let mut outline = Vec::new();
    let corners = [
        (
            Pos2::new(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
        ),
        (
            Pos2::new(rect.right() - r, rect.top() + r),
            1.5 * std::f32::consts::PI,
        ),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (
            Pos2::new(rect.left() + r, rect.bottom() - r),
            0.5 * std::f32::consts::PI,
        ),
    ];
    for (c, a0) in corners {
        for i in 0..=8 {
            let ang = a0 + std::f32::consts::FRAC_PI_2 * (i as f32 / 8.0);
            outline.push(c + Vec2::new(ang.cos(), ang.sin()) * r);
        }
    }
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(rect.center(), shade(rect.center()));
    for p in &outline {
        mesh.colored_vertex(*p, shade(*p));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Soft, blurred colour field behind the whole window, tinted by the focused channel's
/// artwork (`colors`), like the Apple TV home screen. `alpha` fades it in and out.
/// Soft radial glows evaluated on a grid over `rect`, with every row trimmed to the rounded
/// corners (radius `r`) of `outer`, so the colour never spills past a rounded panel edge.
/// Each glow is (centre, radii, colour, strength); strength fades as (1 - d)^2.
pub fn paint_glow_field(
    painter: &egui::Painter,
    rect: Rect,
    outer: Rect,
    r: f32,
    glows: &[(Pos2, Vec2, Color32, f32)],
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let inset_at = |y: f32| -> f32 {
        let d = (y - outer.top()).min(outer.bottom() - y);
        if d >= r {
            0.0
        } else {
            let k = r - d.max(0.0);
            r - (r * r - k * k).max(0.0).sqrt()
        }
    };
    let shade = |p: Pos2| -> Color32 {
        let (mut cr, mut cg, mut cb, mut ca) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for (c, rad, col, strength) in glows {
            let dx = (p.x - c.x) / rad.x.max(1.0);
            let dy = (p.y - c.y) / rad.y.max(1.0);
            let f = (1.0 - (dx * dx + dy * dy).sqrt()).max(0.0);
            let a = strength * f * f;
            cr += col.r() as f32 * a;
            cg += col.g() as f32 * a;
            cb += col.b() as f32 * a;
            ca += 255.0 * a;
        }
        let ca = ca.min(255.0);
        Color32::from_rgba_premultiplied(
            cr.min(ca) as u8,
            cg.min(ca) as u8,
            cb.min(ca) as u8,
            ca as u8,
        )
    };
    let (cols, mut ys) = (24u32, Vec::new());
    let mut y = rect.top();
    while y < rect.bottom() {
        ys.push(y);
        y += if inset_at(y) > 0.0 { 2.0 } else { 10.0 };
    }
    ys.push(rect.bottom());
    let mut mesh = egui::epaint::Mesh::default();
    for (j, &y) in ys.iter().enumerate() {
        let ins = inset_at(y);
        let (x0, x1) = (
            rect.left().max(outer.left() + ins),
            rect.right().min(outer.right() - ins),
        );
        for i in 0..=cols {
            let p = Pos2::new(x0 + (x1 - x0) * i as f32 / cols as f32, y);
            mesh.colored_vertex(p, shade(p));
        }
        if j > 0 {
            let (a, b) = ((j as u32 - 1) * (cols + 1), j as u32 * (cols + 1));
            for i in 0..cols {
                mesh.add_triangle(a + i, a + i + 1, b + i);
                mesh.add_triangle(b + i, a + i + 1, b + i + 1);
            }
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// One soft radial glow: a triangle fan fading to transparent at `radius`, which reads as a
/// heavy gaussian blur.
fn paint_glow_alpha(
    painter: &egui::Painter,
    center: Pos2,
    radius: Vec2,
    c: Color32,
    strength: f32,
    alpha: f32,
) {
    {
        let mut mesh = egui::epaint::Mesh::default();
        let core =
            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (255.0 * strength * alpha) as u8);
        mesh.colored_vertex(center, core);
        let rings = 5;
        let segs = 48;
        for k in 1..=rings {
            let f = k as f32 / rings as f32;
            // Smooth falloff: alpha follows (1 - f)^2.
            let fa = (1.0 - f).powi(2);
            let col = Color32::from_rgba_unmultiplied(
                c.r(),
                c.g(),
                c.b(),
                (255.0 * strength * alpha * fa) as u8,
            );
            for i in 0..segs {
                let ang = i as f32 / segs as f32 * std::f32::consts::TAU;
                mesh.colored_vertex(
                    center + Vec2::new(ang.cos() * radius.x * f, ang.sin() * radius.y * f),
                    col,
                );
            }
        }
        for i in 0..segs as u32 {
            let j = (i + 1) % segs as u32;
            mesh.add_triangle(0, 1 + i, 1 + j);
        }
        for k in 0..(rings - 1) as u32 {
            let o = 1 + k * segs as u32;
            let n = o + segs as u32;
            for i in 0..segs as u32 {
                let j = (i + 1) % segs as u32;
                mesh.add_triangle(o + i, o + j, n + i);
                mesh.add_triangle(n + i, o + j, n + j);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }
}

pub fn paint_artwork_wash(painter: &egui::Painter, rect: Rect, colors: [Color32; 2], alpha: f32) {
    if alpha <= 0.01 || rect.width() < 2.0 {
        return;
    }
    let glow = |center: Pos2, radius: Vec2, c: Color32, strength: f32| {
        paint_glow_alpha(painter, center, radius, c, strength, alpha);
    };
    let w = rect.width();
    let h = rect.height();
    glow(
        Pos2::new(rect.right() - w * 0.18, rect.top() + h * 0.12),
        Vec2::new(w * 0.62, h * 0.78),
        colors[0],
        0.42,
    );
    glow(
        Pos2::new(rect.left() + w * 0.22, rect.bottom() - h * 0.05),
        Vec2::new(w * 0.55, h * 0.7),
        colors[1],
        0.28,
    );
}

/// Calm default wash colours for when nothing is focused.
pub const DEFAULT_WASH: [Color32; 2] = [
    Color32::from_rgb(40, 70, 140),
    Color32::from_rgb(70, 40, 110),
];

pub fn paint_ambient_backdrop(painter: &egui::Painter, rect: Rect, seed_str: &str, corner: f32) {
    let shape = ambient_backdrop_shape(rect, seed_str, corner);
    if !matches!(shape, egui::Shape::Noop) {
        painter.add(shape);
    }
}

fn fit_rect_aspect(bounds: Rect, tex: &TextureHandle) -> Rect {
    let sz = tex.size_vec2();
    let bw = bounds.width().max(1.0);
    let bh = bounds.height().max(1.0);
    if sz.x <= 0.0 || sz.y <= 0.0 {
        return bounds;
    }
    let scale = (bw / sz.x).min(bh / sz.y);
    Rect::from_center_size(bounds.center(), Vec2::new(sz.x * scale, sz.y * scale))
}

/// Computes UV crop for filling a square `target_ratio` container cleanly with a zoom inset on hover.
pub fn square_cover_uv(tex_w: f32, tex_h: f32, hovered: bool) -> Rect {
    let mut u0 = 0.0_f32;
    let mut v0 = 0.0_f32;
    let mut u1 = 1.0_f32;
    let mut v1 = 1.0_f32;
    if tex_w > 0.0 && tex_h > 0.0 {
        let ratio = tex_w / tex_h;
        if ratio > 1.05 {
            let keep = (1.0 / ratio).clamp(0.1, 1.0);
            let pad = (1.0 - keep) * 0.5;
            u0 = pad;
            u1 = 1.0 - pad;
        } else if ratio < 0.95 {
            let keep = ratio.clamp(0.1, 1.0);
            let pad = (1.0 - keep) * 0.5;
            v0 = pad;
            v1 = 1.0 - pad;
        }
    }
    if hovered {
        let du = (u1 - u0) * 0.03;
        let dv = (v1 - v0) * 0.03;
        u0 += du;
        u1 -= du;
        v0 += dv;
        v1 -= dv;
    }
    Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u1, v1))
}

fn channel_initials(name: &str) -> String {
    let initials: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    if initials.is_empty() {
        "TV".to_string()
    } else {
        initials
    }
}

/// Renders a 1:1 square artwork/logo stage with GPU-rounded clipping.
/// Samsung TV+ provides full-bleed square cover art, so square artwork fills the rounded tile;
/// broadcast marks (JioTV) sit centered with generous padding over a studio dark gradient stage.
pub fn paint_square_artwork_tile(
    painter: &egui::Painter,
    rect: Rect,
    ch: &Channel,
    tex: Option<&TextureHandle>,
    corner: f32,
    hovered: bool,
) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    if let Some(t) = tex {
        let sz = t.size_vec2();
        let aspect = if sz.y > 0.0 { sz.x / sz.y } else { 1.0 };
        let full_bleed = ch.provider == Provider::SamsungTvPlus && (aspect - 1.0).abs() <= 0.16;
        if full_bleed {
            let uv = square_cover_uv(sz.x, sz.y, hovered);
            let shape = egui::epaint::RectShape::filled(rect, corner, Color32::WHITE)
                .with_texture(t.id(), uv);
            painter.add(egui::Shape::Rect(shape));
            return;
        }

        // Crisp dark studio stage for transparent/padded broadcast marks
        paint_ambient_backdrop(painter, rect, &ch.id, corner);
        painter.rect_filled(
            rect,
            corner,
            Color32::from_rgba_unmultiplied(8, 10, 15, 138),
        );
        let zoom = if hovered { 1.05 } else { 1.0 };
        let inner_side = rect.width().min(rect.height()) * 0.72 * zoom;
        let bounds = Rect::from_center_size(rect.center(), Vec2::splat(inner_side));
        let img_rect = fit_rect_aspect(bounds, t);
        let shape =
            egui::epaint::RectShape::filled(img_rect, (corner * 0.45).min(6.0), Color32::WHITE)
                .with_texture(t.id(), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
        painter.add(egui::Shape::Rect(shape));
    } else {
        paint_ambient_backdrop(painter, rect, &ch.id, corner);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            channel_initials(&ch.name),
            FontId::proportional((rect.height() * 0.28).clamp(13.0, 34.0)),
            Color32::from_rgba_unmultiplied(PRIMARY.r(), PRIMARY.g(), PRIMARY.b(), 220),
        );
    }
}

pub fn country_full_name(region: &str) -> Option<&'static str> {
    match region.trim().to_ascii_uppercase().as_str() {
        "IN" => Some("India"),
        "US" => Some("United States"),
        "GB" | "UK" => Some("United Kingdom"),
        "CA" => Some("Canada"),
        "DE" => Some("Germany"),
        "FR" => Some("France"),
        "IT" => Some("Italy"),
        "IE" => Some("Ireland"),
        "ES" => Some("Spain"),
        "AT" => Some("Austria"),
        "CH" => Some("Switzerland"),
        "NL" => Some("Netherlands"),
        "LU" => Some("Luxembourg"),
        "BE" => Some("Belgium"),
        "SE" => Some("Sweden"),
        "FI" => Some("Finland"),
        "DK" => Some("Denmark"),
        "NO" => Some("Norway"),
        "AU" => Some("Australia"),
        "NZ" => Some("New Zealand"),
        "BR" => Some("Brazil"),
        "MX" => Some("Mexico"),
        "JP" => Some("Japan"),
        "KR" => Some("South Korea"),
        "PT" => Some("Portugal"),
        "PL" => Some("Poland"),
        "AR" => Some("Argentina"),
        _ => None,
    }
}

/// Paints a miniature flag for `region` into `fr` and returns `true` when drawn.
pub fn draw_country_flag_icon(p: &egui::Painter, fr: Rect, region: &str) -> bool {
    let code = region.trim().to_ascii_uppercase();
    if code.is_empty() || code == "OTHER" {
        return false;
    }

    let c_red = Color32::from_rgb(220, 53, 69);
    let c_blue = Color32::from_rgb(29, 78, 216);
    let c_navy = Color32::from_rgb(15, 39, 102);
    let c_white = Color32::from_rgb(241, 245, 249);
    let c_gold = Color32::from_rgb(245, 194, 46);
    let c_green = Color32::from_rgb(22, 163, 74);
    let c_saffron = Color32::from_rgb(249, 115, 22);
    let c_black = Color32::from_rgb(18, 20, 26);

    let stripe_h = |y0: f32, y1: f32, col: Color32| {
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(fr.left(), fr.top() + fr.height() * y0),
                Pos2::new(fr.right(), fr.top() + fr.height() * y1),
            ),
            0.0,
            col,
        );
    };
    let stripe_v = |x0: f32, x1: f32, col: Color32| {
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(fr.left() + fr.width() * x0, fr.top()),
                Pos2::new(fr.left() + fr.width() * x1, fr.bottom()),
            ),
            0.0,
            col,
        );
    };

    match code.as_str() {
        "US" => {
            p.rect_filled(fr, 2.0, c_red);
            stripe_h(0.2, 0.4, c_white);
            stripe_h(0.6, 0.8, c_white);
            p.rect_filled(
                Rect::from_min_size(fr.min, Vec2::new(fr.width() * 0.45, fr.height() * 0.55)),
                0.0,
                c_navy,
            );
        }
        "GB" | "UK" => {
            p.rect_filled(fr, 2.0, c_navy);
            stripe_h(0.38, 0.62, c_white);
            stripe_v(0.40, 0.60, c_white);
            stripe_h(0.44, 0.56, c_red);
            stripe_v(0.45, 0.55, c_red);
        }
        "IN" => {
            p.rect_filled(fr, 2.0, c_white);
            stripe_h(0.0, 0.34, c_saffron);
            stripe_h(0.66, 1.0, c_green);
            p.circle_filled(fr.center(), (fr.height() * 0.14).max(1.5), c_navy);
        }
        "CA" => {
            p.rect_filled(fr, 2.0, c_white);
            stripe_v(0.0, 0.28, c_red);
            stripe_v(0.72, 1.0, c_red);
            p.circle_filled(fr.center(), (fr.height() * 0.2).max(2.2), c_red);
        }
        "DE" => {
            p.rect_filled(fr, 2.0, c_red);
            stripe_h(0.0, 0.34, c_black);
            stripe_h(0.66, 1.0, c_gold);
        }
        "FR" => {
            p.rect_filled(fr, 2.0, c_white);
            stripe_v(0.0, 0.34, c_blue);
            stripe_v(0.66, 1.0, c_red);
        }
        "IT" => {
            p.rect_filled(fr, 2.0, c_white);
            stripe_v(0.0, 0.34, c_green);
            stripe_v(0.66, 1.0, c_red);
        }
        "IE" => {
            p.rect_filled(fr, 2.0, c_white);
            stripe_v(0.0, 0.34, c_green);
            stripe_v(0.66, 1.0, c_saffron);
        }
        "ES" => {
            p.rect_filled(fr, 2.0, c_gold);
            stripe_h(0.0, 0.26, c_red);
            stripe_h(0.74, 1.0, c_red);
        }
        "AT" => {
            p.rect_filled(fr, 2.0, c_white);
            stripe_h(0.0, 0.34, c_red);
            stripe_h(0.66, 1.0, c_red);
        }
        "CH" => {
            p.rect_filled(fr, 2.0, c_red);
            p.rect_filled(
                Rect::from_center_size(
                    fr.center(),
                    Vec2::new(fr.width() * 0.48, fr.height() * 0.22),
                ),
                0.0,
                c_white,
            );
            p.rect_filled(
                Rect::from_center_size(
                    fr.center(),
                    Vec2::new(fr.width() * 0.16, fr.height() * 0.62),
                ),
                0.0,
                c_white,
            );
        }
        "NL" | "LU" => {
            p.rect_filled(fr, 2.0, c_white);
            stripe_h(0.0, 0.34, c_red);
            stripe_h(
                0.66,
                1.0,
                if code == "NL" {
                    c_navy
                } else {
                    Color32::from_rgb(56, 189, 248)
                },
            );
        }
        "BE" => {
            p.rect_filled(fr, 2.0, c_gold);
            stripe_v(0.0, 0.34, c_black);
            stripe_v(0.66, 1.0, c_red);
        }
        "SE" | "FI" | "DK" | "NO" => {
            let (bg, fg) = match code.as_str() {
                "SE" => (c_blue, c_gold),
                "FI" => (c_white, c_blue),
                "DK" => (c_red, c_white),
                _ => (c_red, c_navy),
            };
            p.rect_filled(fr, 2.0, bg);
            stripe_h(0.38, 0.62, fg);
            stripe_v(0.28, 0.44, fg);
        }
        "AU" | "NZ" => {
            p.rect_filled(fr, 2.0, c_navy);
            p.rect_filled(
                Rect::from_min_size(fr.min, Vec2::new(fr.width() * 0.45, fr.height() * 0.52)),
                0.0,
                c_blue,
            );
            p.circle_filled(
                Pos2::new(fr.right() - fr.width() * 0.25, fr.center().y),
                (fr.height() * 0.15).max(1.5),
                if code == "NZ" { c_red } else { c_white },
            );
        }
        "BR" => {
            p.rect_filled(fr, 2.0, c_green);
            p.circle_filled(fr.center(), (fr.height() * 0.32).max(2.6), c_gold);
            p.circle_filled(fr.center(), (fr.height() * 0.18).max(1.6), c_navy);
        }
        "MX" => {
            p.rect_filled(fr, 2.0, c_white);
            stripe_v(0.0, 0.34, c_green);
            stripe_v(0.66, 1.0, c_red);
        }
        "JP" => {
            p.rect_filled(fr, 2.0, c_white);
            p.circle_filled(fr.center(), (fr.height() * 0.28).max(2.4), c_red);
        }
        "KR" => {
            p.rect_filled(fr, 2.0, c_white);
            p.circle_filled(fr.center(), (fr.height() * 0.28).max(2.4), c_red);
            p.circle_filled(
                Pos2::new(fr.center().x, fr.center().y + fr.height() * 0.1),
                (fr.height() * 0.16).max(1.5),
                c_blue,
            );
        }
        "PT" => {
            p.rect_filled(fr, 2.0, c_red);
            stripe_v(0.0, 0.40, c_green);
            p.circle_filled(
                Pos2::new(fr.left() + fr.width() * 0.40, fr.center().y),
                (fr.height() * 0.2).max(1.8),
                c_gold,
            );
        }
        "PL" => {
            p.rect_filled(fr, 2.0, c_white);
            stripe_h(0.50, 1.0, c_red);
        }
        "AR" => {
            p.rect_filled(fr, 2.0, Color32::from_rgb(96, 165, 250));
            stripe_h(0.33, 0.67, c_white);
            p.circle_filled(fr.center(), (fr.height() * 0.15).max(1.5), c_gold);
        }
        _ => {
            p.rect_filled(fr, 2.0, ACCENT);
        }
    }
    p.rect_stroke(
        fr,
        2.0,
        Stroke::new(0.75_f32, Color32::from_black_alpha(65)),
        egui::StrokeKind::Inside,
    );
    true
}

pub fn draw_country_flag_badge(ui: &mut Ui, region: &str) {
    let code = region.trim().to_ascii_uppercase();
    if code.is_empty() || code == "OTHER" {
        return;
    }

    let bg = Color32::from_rgba_unmultiplied(16, 20, 30, 218);
    let (rect, pad_x) = alloc_micro_pill(ui, &code, bg, TEXT, 19.0, 6.0);
    let fr = Rect::from_min_size(
        Pos2::new(rect.left() + pad_x, rect.center().y - 5.0),
        Vec2::new(15.0, 10.0),
    );
    draw_country_flag_icon(ui.painter(), fr, &code);
}

pub fn draw_channel_logo_tile(
    ui: &mut Ui,
    ch: &Channel,
    tex: Option<&TextureHandle>,
    size: f32,
    tile_bg: Color32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let p = ui.painter();
    let corner = (size * 0.22).clamp(6.0, 12.0);
    p.rect_filled(rect, corner, tile_bg);

    if let Some(t) = tex {
        let sz = t.size_vec2();
        let aspect = if sz.y > 0.0 { sz.x / sz.y } else { 1.0 };
        if ch.provider == Provider::SamsungTvPlus && (aspect - 1.0).abs() <= 0.16 {
            let uv = square_cover_uv(sz.x, sz.y, false);
            let shape = egui::epaint::RectShape::filled(rect, corner, Color32::WHITE)
                .with_texture(t.id(), uv);
            p.add(egui::Shape::Rect(shape));
        } else {
            let pad = (size * 0.12).max(3.0);
            let img_rect = fit_rect_aspect(rect.shrink(pad), t);
            let shape =
                egui::epaint::RectShape::filled(img_rect, (corner * 0.4).min(4.0), Color32::WHITE)
                    .with_texture(t.id(), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
            p.add(egui::Shape::Rect(shape));
        }
    } else {
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            channel_initials(&ch.name),
            FontId::proportional((size * 0.34).max(11.0)),
            PRIMARY,
        );
    }
}

/// tvOS-style loader: the channel's artwork on a softly breathing tile, the 12-spoke activity
/// indicator under it, then the channel name and "Connecting…". Without artwork (list loads)
/// it is just the indicator and the label. The DRM player page draws the same thing in CSS.
pub fn draw_animated_tv_loader(
    painter: &egui::Painter,
    center: Pos2,
    ctx: &egui::Context,
    channel_name: &str,
    logo: Option<&TextureHandle>,
) {
    let reduce = system_prefs().reduce_motion;
    ctx.request_repaint();
    let t = ctx.input(|i| i.time) as f32;
    // Fade the whole loader in over 0.35 s the first time it shows (per position).
    let id = egui::Id::new(("tv_loader", (center.x as i32) / 8, (center.y as i32) / 8));
    let appear = ease_out(ctx.animate_bool_with_time(id, true, if reduce { 0.0 } else { 0.35 }));

    if let Some(tex) = logo {
        let breathe = if reduce {
            1.0
        } else {
            1.0 + 0.018 * (t * std::f32::consts::TAU / 2.8).sin()
        };
        let side = 112.0 * breathe;
        // Same geometry as the CSS loader in the DRM player page (column centred on `center`).
        let tile_c = Pos2::new(center.x, center.y - 57.0);
        // Soft light behind the artwork.
        paint_glow_alpha(
            painter,
            tile_c,
            Vec2::splat(150.0),
            Color32::WHITE,
            0.07,
            appear,
        );
        let tile = Rect::from_center_size(tile_c, Vec2::splat(side));
        painter.add(
            egui::epaint::Shadow {
                offset: [0, 16],
                blur: 40,
                spread: 0,
                color: Color32::from_black_alpha((120.0 * appear) as u8),
            }
            .as_shape(tile, CornerRadius::same(24)),
        );
        let a = (255.0 * appear) as u8;
        let k = appear;
        painter.rect_filled(
            tile,
            24.0,
            Color32::from_rgba_premultiplied(
                (26.0 * k) as u8,
                (26.0 * k) as u8,
                (30.0 * k) as u8,
                a,
            ),
        );
        let art = fit_rect_aspect(tile.shrink(side * 0.15), tex);
        painter.image(
            tex.id(),
            art,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::from_white_alpha(a),
        );
        let spin_c = Pos2::new(center.x, tile_c.y + 99.0);
        draw_activity_indicator(painter, spin_c, 13.0, t, appear, reduce);
        if !channel_name.trim().is_empty() {
            painter.text(
                Pos2::new(center.x, spin_c.y + 42.0),
                egui::Align2::CENTER_CENTER,
                channel_name,
                FontId::new(15.0, semibold()),
                with_alpha(TEXT, appear),
            );
            painter.text(
                Pos2::new(center.x, spin_c.y + 63.0),
                egui::Align2::CENTER_CENTER,
                "Connecting…",
                FontId::proportional(12.0),
                with_alpha(TEXT2, appear),
            );
        }
    } else {
        draw_activity_indicator(
            painter,
            Pos2::new(center.x, center.y - 12.0),
            13.0,
            t,
            appear,
            reduce,
        );
        if !channel_name.trim().is_empty() {
            painter.text(
                Pos2::new(center.x, center.y + 22.0),
                egui::Align2::CENTER_CENTER,
                channel_name,
                FontId::proportional(13.0),
                with_alpha(TEXT2, appear),
            );
        }
    }
}

/// Apple's 12-spoke activity indicator. The bright spoke sweeps round once a second, each
/// spoke fading smoothly behind it. Under reduced motion it holds a static, evenly dimmed ring.
pub fn draw_activity_indicator(
    painter: &egui::Painter,
    c: Pos2,
    r: f32,
    t: f32,
    alpha: f32,
    reduce: bool,
) {
    let n = 12;
    let head = if reduce {
        0.0
    } else {
        (t * n as f32).rem_euclid(n as f32)
    };
    let w = r * 0.19;
    for k in 0..n {
        let ang = k as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let dir = Vec2::new(ang.cos(), ang.sin());
        let behind = (head - k as f32).rem_euclid(n as f32) / n as f32; // 0 = brightest
        let lum = if reduce { 0.55 } else { 1.0 - behind * 0.82 };
        let col = Color32::from_white_alpha((255.0 * lum * alpha) as u8);
        let (p0, p1) = (c + dir * (r * 0.48), c + dir * r);
        painter.line_segment([p0, p1], Stroke::new(w, col));
        painter.circle_filled(p0, w * 0.5, col);
        painter.circle_filled(p1, w * 0.5, col);
    }
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

pub fn provider_subtitle(ch: &Channel) -> String {
    let mut parts = Vec::new();
    if !ch.group.is_empty() && ch.group != "Other" {
        parts.push(ch.group.clone());
    } else {
        parts.push(ch.provider.label().to_string());
    }
    if !ch.region_or_lang.is_empty() && ch.region_or_lang != "Other" {
        parts.push(ch.region_or_lang.clone());
    }
    if ch.is_hd {
        parts.push("HD".to_string());
    }
    parts.join(" · ")
}

/// Truncates `s` to at most `max_chars` Unicode scalar values, appending `"..."` if shortened.
pub fn truncate_text(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let prefix: String = trimmed.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{}...", prefix.trim_end())
}

#[cfg(test)]
mod tests {
    /// Run `frames` egui passes at 60 fps, sampling `spring` toward `target` each frame.
    fn run_spring(ctx: &egui::Context, target: f32, frames: usize) -> Vec<f32> {
        let mut out = Vec::new();
        for _ in 0..frames {
            let input = egui::RawInput {
                predicted_dt: 1.0 / 60.0,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                out.push(spring(ctx, egui::Id::new("t"), target, 0.3));
            });
        }
        out
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn fc_match_output_is_only_used_for_its_language() {
        let out = "/fonts/Noto Sans CJK.ttc\n65538\nen|ja|ko|zh-cn";
        assert_eq!(
            parse_fc_match(out, "ko"),
            Some(("/fonts/Noto Sans CJK.ttc".into(), 2))
        );
        assert_eq!(parse_fc_match(out, "hi"), None);
        assert_eq!(parse_fc_match("", "ko"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn korean_and_hindi_have_glyphs_when_the_system_has_fonts() {
        let covers = |lang: &str| {
            std::process::Command::new("fc-match")
                .args(["-f", "%{file}\n%{index}\n%{lang}"])
                .arg(format!("sans-serif:lang={lang}"))
                .output()
                .is_ok_and(|o| parse_fc_match(&String::from_utf8_lossy(&o.stdout), lang).is_some())
        };
        let fonts = egui::epaint::text::Fonts::new(1.0, 1024, build_font_definitions());
        for (lang, c) in [("ko", '조'), ("hi", 'ह')] {
            for family in [egui::FontFamily::Proportional, semibold(), bold()] {
                assert!(!covers(lang) || fonts.has_glyph(&egui::FontId::new(14.0, family), c));
            }
        }
    }

    #[test]
    fn spring_settles_without_overshoot_and_reverses_without_jumping() {
        if system_prefs().reduce_motion {
            return; // springs snap by design when Windows animations are off
        }
        let ctx = egui::Context::default();
        run_spring(&ctx, 0.0, 1); // starts at rest at 0
        let up = run_spring(&ctx, 1.0, 60);
        assert!(
            up.windows(2).all(|w| w[1] >= w[0] - 1e-6),
            "monotonic from rest"
        );
        assert!(up.iter().all(|&x| x <= 1.0 + 1e-4), "no overshoot");
        assert!((up.last().unwrap() - 1.0).abs() < 1e-3, "settles in ~1 s");

        // Interrupt half-way: the value must continue from where it was, not restart.
        let ctx = egui::Context::default();
        run_spring(&ctx, 0.0, 1);
        let mid = *run_spring(&ctx, 1.0, 6).last().unwrap();
        assert!(mid > 0.2 && mid < 0.95, "mid-flight: {mid}");
        let back = run_spring(&ctx, 0.0, 2);
        assert!(
            (back[0] - mid).abs() < 0.12,
            "no jump on reversal: {mid} -> {}",
            back[0]
        );
        let settled = *run_spring(&ctx, 0.0, 90).last().unwrap();
        assert!(settled.abs() < 1e-3);
    }

    #[test]
    fn tracking_tightens_large_text_and_opens_small_text() {
        assert!(tracking(32.0) < -0.6 && tracking(32.0) > -0.8);
        assert!(tracking(13.5).abs() < 0.1);
        assert!(tracking(10.0) > 0.0);
    }

    use super::*;

    #[test]
    fn unicode_cjk_korean_fonts_load_into_ctx() {
        let ctx = egui::Context::default();
        ctx.set_fonts(build_font_definitions());
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            ctx.fonts(|f| {
                let fid = FontId::proportional(14.0);
                let kr = f.layout_no_wrap("한국어".to_string(), fid.clone(), TEXT);
                let zh = f.layout_no_wrap("中文".to_string(), fid.clone(), TEXT);
                let jp = f.layout_no_wrap("日本語".to_string(), fid.clone(), TEXT);
                let hi = f.layout_no_wrap("हिन्दी".to_string(), fid, TEXT);
                assert!(kr.size().x > 10.0);
                assert!(zh.size().x > 10.0);
                assert!(jp.size().x > 10.0);
                assert!(hi.size().x > 10.0);
            });
        });
    }

    #[test]
    fn fluid_clamps_and_interpolates() {
        assert_eq!(fluid(500.0, 600.0, 1600.0, 140.0, 190.0), 140.0);
        assert_eq!(fluid(2000.0, 600.0, 1600.0, 140.0, 190.0), 190.0);
        assert_eq!(fluid(1100.0, 600.0, 1600.0, 140.0, 190.0), 165.0);
        assert_eq!(fluid(900.0, 900.0, 900.0, 1.0, 2.0), 2.0);
    }

    #[test]
    fn ambient_backdrop_mesh_indices_are_valid() {
        for corner in [0.0_f32, 18.0] {
            let rect = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(900.0, 284.0));
            let egui::Shape::Mesh(mesh) = ambient_backdrop_shape(rect, "jio-123", corner) else {
                panic!("expected a mesh");
            };
            assert!(mesh.is_valid());
            assert!(mesh.indices.len() >= 3 * 100);
            assert!(mesh
                .vertices
                .iter()
                .all(|v| rect.expand(0.5).contains(v.pos)));
        }
        let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::new(0.5, 10.0));
        assert!(matches!(
            ambient_backdrop_shape(tiny, "x", 4.0),
            egui::Shape::Noop
        ));
    }

    #[test]
    fn theme_disables_selectable_labels_for_clickable_buttons() {
        let ctx = egui::Context::default();
        apply_shadcn_theme(&ctx);
        let style = ctx.style();
        assert!(!style.interaction.selectable_labels);
        assert!(!style.spacing.scroll.floating);
        assert!(style.spacing.scroll.bar_width >= 6.0);
        assert_eq!(country_full_name("IN"), Some("India"));
        assert_eq!(country_full_name("gb"), Some("United Kingdom"));
        assert_eq!(country_full_name("kr"), Some("South Korea"));
        let uv_idle = square_cover_uv(512.0, 512.0, false);
        let uv_hover = square_cover_uv(512.0, 512.0, true);
        assert_eq!(uv_idle, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
        assert!(uv_hover.left() > 0.0 && uv_hover.right() < 1.0);
    }
}
