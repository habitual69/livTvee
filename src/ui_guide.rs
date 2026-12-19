use crate::logos::LogoCache;
use crate::models::{Channel, EpgProgram, Provider};
use crate::theme::{
    draw_icon_at, fluid, paint_glass, paint_square_artwork_tile, provider_subtitle, semibold,
    truncate_text, Icon, ACCENT, BORDER_SUBTLE, CARD, DIM, FS_BODY, FS_MICRO, FS_SMALL, FS_TITLE,
    INK, LIVE_RED, MUTED, PRIMARY, R_L, R_M, SP_L, SP_M, SP_S, SP_XS, SURFACE, SURFACE_BRIGHT,
    SURFACE_LOW, TEXT, TEXT2,
};
use crate::ui::{
    draw_empty_state, draw_filter_chip, draw_icon_button, draw_icon_only_btn, draw_search_field,
    draw_segmented, dropdown_item,
};
use chrono::{Local, TimeZone, Utc};
use egui::text::LayoutJob;
use egui::{Color32, FontId, Galley, Pos2, Rect, RichText, Sense, Stroke, TextFormat, Ui, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideProviderFilter {
    All,
    JioTv,
    Samsung,
    Iptv,
    HdOnly,
    Favourites,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideTimeJump {
    Now,
    Morning,
    Afternoon,
    Evening,
    Night,
    /// Scrolled with the arrows to some other time.
    Custom,
}

impl GuideTimeJump {
    /// Minutes after midnight the view starts at.
    fn start_min(self) -> Option<i64> {
        match self {
            GuideTimeJump::Morning => Some(6 * 60),
            GuideTimeJump::Afternoon => Some(12 * 60),
            GuideTimeJump::Evening => Some(18 * 60),
            GuideTimeJump::Night => Some(21 * 60),
            GuideTimeJump::Now | GuideTimeJump::Custom => None,
        }
    }
}

/// Days the guide can show, relative to today: yesterday (catch-up) to four days ahead.
const GUIDE_MIN_DAY: i32 = -1;
const GUIDE_MAX_DAY: i32 = 4;

pub struct GuideState {
    /// Day shown, relative to today.
    pub day_offset: i32,
    /// Where the view starts, in minutes after that day's midnight. `None` follows the clock.
    pub start_min: Option<i64>,
    pub selected: Option<(Channel, EpgProgram)>,
    pub provider_filter: GuideProviderFilter,
    pub category: String,
    pub search: String,
    /// (channel id, start ms) of saved reminders; the app refreshes it from the settings.
    pub reminders: HashSet<(String, i64)>,
}

impl Default for GuideState {
    fn default() -> Self {
        Self {
            day_offset: 0,
            start_min: None,
            selected: None,
            provider_filter: GuideProviderFilter::All,
            category: "All".to_string(),
            search: String::new(),
            reminders: HashSet::new(),
        }
    }
}

impl GuideState {
    fn time_jump(&self) -> GuideTimeJump {
        match self.start_min {
            None if self.day_offset == 0 => GuideTimeJump::Now,
            None => GuideTimeJump::Custom,
            Some(m) => [
                GuideTimeJump::Morning,
                GuideTimeJump::Afternoon,
                GuideTimeJump::Evening,
                GuideTimeJump::Night,
            ]
            .into_iter()
            .find(|j| j.start_min() == Some(m))
            .unwrap_or(GuideTimeJump::Custom),
        }
    }

    /// Move the view by `mins`, crossing into the previous/next day when needed.
    fn shift(&mut self, current_start_min: i64, mins: i64) {
        let mut m = current_start_min + mins;
        let mut day = self.day_offset;
        while m < 0 {
            m += 1440;
            day -= 1;
        }
        while m >= 1440 {
            m -= 1440;
            day += 1;
        }
        if day < GUIDE_MIN_DAY {
            day = GUIDE_MIN_DAY;
            m = 0;
        } else if day > GUIDE_MAX_DAY {
            day = GUIDE_MAX_DAY;
            m = 1440 - 120;
        }
        self.day_offset = day;
        self.start_min = Some(m);
    }
}

pub enum GuideAction {
    None,
    WatchLive(Channel),
    WatchCatchup(Channel, EpgProgram),
    RequestEpgBatch(Vec<(Channel, i32)>),
    /// Set or clear a reminder for an upcoming programme.
    ToggleReminder(Channel, EpgProgram),
}

pub fn epg_cache_key(channel_id: &str, day_offset: i32) -> String {
    if day_offset == 0 {
        channel_id.to_string()
    } else {
        format!("{channel_id}@{day_offset}")
    }
}

pub fn collect_upcoming_programs(
    epg_cache: &HashMap<String, Vec<EpgProgram>>,
    channel_id: &str,
    now_ms: i64,
    limit: usize,
) -> Vec<EpgProgram> {
    let mut items: Vec<EpgProgram> = Vec::new();
    for key in [channel_id.to_string(), epg_cache_key(channel_id, 1)] {
        if let Some(list) = epg_cache.get(&key) {
            items.extend(list.iter().filter(|p| p.end_ms > now_ms).cloned());
        }
    }
    items.sort_by_key(|p| p.start_ms);
    items.dedup_by(|a, b| a.start_ms == b.start_ms && a.title == b.title);
    items.truncate(limit);
    items
}

pub fn format_time_range(start_ms: i64, end_ms: i64) -> String {
    format!(
        "{} - {}",
        format_time_short(start_ms),
        format_time_short(end_ms)
    )
}

/// Renders a horizontal Up Next schedule strip for `ch` (showing only `ch`'s programs).
fn format_time_short(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%-I:%M %P").to_string())
        .unwrap_or_default()
}

fn format_tick(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%-I:%M %P").to_string())
        .unwrap_or_default()
}

fn format_now_short(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%-I:%M").to_string())
        .unwrap_or_default()
}

/// One-line text that ends in "…" when it doesn't fit `max_w`.
pub(crate) fn fit_galley(
    painter: &egui::Painter,
    text: &str,
    size: f32,
    color: Color32,
    max_w: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat::simple(FontId::proportional(size), color),
    );
    job.wrap.max_width = max_w.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    painter.layout_job(job)
}

/// Day picker label: "Yesterday", "Today", "Tomorrow", then "Mon 22".
fn day_chip_label(ms: i64, offset: i32) -> String {
    match offset {
        -1 => "Yesterday".to_string(),
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        _ => Local
            .timestamp_millis_opt(ms)
            .single()
            .map(|d| d.format("%a %-d").to_string())
            .unwrap_or_default(),
    }
}

/// Category picker for the guide. Returns the newly picked category ("All" for every category).
fn category_dropdown(
    ui: &mut Ui,
    current: &str,
    items: &[(String, usize)],
    total: usize,
) -> Option<String> {
    let w = fluid(ui.available_width(), 360.0, 900.0, 160.0, 210.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Filter by category");
    let open_id = ui.make_persistent_id("guide_category_dd");
    let is_open = ui.memory(|m| m.is_popup_open(open_id));
    let p = ui.painter();
    p.rect_filled(
        rect,
        R_M,
        if resp.hovered() || is_open {
            SURFACE
        } else {
            SURFACE_LOW
        },
    );
    p.rect_stroke(rect, R_M, Stroke::NONE, egui::StrokeKind::Inside);
    let display = if current == "All" {
        "All categories"
    } else {
        current
    };
    let g = fit_galley(p, display, FS_SMALL + 0.5, TEXT, rect.width() - SP_M - 30.0);
    p.galley(
        Pos2::new(rect.left() + SP_M, rect.center().y - g.size().y * 0.5),
        g,
        TEXT,
    );
    draw_icon_at(
        p,
        Pos2::new(rect.right() - 16.0, rect.center().y),
        12.0,
        Icon::ChevronDown,
        TEXT2,
    );
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(open_id));
    }
    let mut picked = None;
    egui::popup_below_widget(
        ui,
        open_id,
        &resp,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width(rect.width().max(240.0));
            egui::ScrollArea::vertical()
                .max_height(380.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if dropdown_item(ui, None, "All categories", total, current == "All") {
                        picked = Some("All".to_string());
                    }
                    for (name, n) in items {
                        if dropdown_item(ui, None, name, *n, current == name) {
                            picked = Some(name.clone());
                        }
                    }
                });
        },
    );
    picked
}

fn day_label(ms: i64) -> String {
    let Some(dt) = Local.timestamp_millis_opt(ms).single() else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let d = dt.date_naive();
    if d == today {
        "Today".to_string()
    } else if d == today + chrono::Duration::days(1) {
        "Tomorrow".to_string()
    } else if d + chrono::Duration::days(1) == today {
        "Yesterday".to_string()
    } else {
        dt.format("%a %-d %b").to_string()
    }
}

pub fn render_guide_screen(
    ui: &mut Ui,
    ctx: &egui::Context,
    guide: &mut GuideState,
    channels: &[Channel],
    favorites: &[String],
    selected_channel: Option<&Channel>,
    epg_cache: &HashMap<String, Vec<EpgProgram>>,
    epg_inflight: &HashSet<String>,
    logos: &mut LogoCache,
) -> GuideAction {
    let mut action = GuideAction::None;
    let mut epg_requests: Vec<(Channel, i32)> = Vec::new();
    let now_ms = Utc::now().timestamp_millis();

    let local_now = Local::now();
    let today_mid_ms = local_now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|d| Local.from_local_datetime(&d).earliest())
        .map(|d| d.timestamp_millis())
        .unwrap_or(now_ms - now_ms.rem_euclid(86_400_000));
    let area_w = ui.available_width();
    // Show more of the schedule on wider windows: 2h on small screens up to 4h on large ones.
    let span_mins = fluid(area_w, 700.0, 1800.0, 120.0, 240.0) as i64 / 30 * 30;
    let day0_ms = today_mid_ms + guide.day_offset as i64 * 86_400_000;
    // Following the clock: start half an hour before the current half-hour slot.
    let start_min = guide
        .start_min
        .unwrap_or_else(|| ((now_ms - today_mid_ms) / 60_000) / 30 * 30 - 30);
    let window_start_ms = day0_ms + start_min * 60_000;
    let window_span_ms: i64 = span_mins * 60_000;
    let window_end_ms = window_start_ms + window_span_ms;
    // JioTV schedules are fetched per day: use the day the middle of the view falls on.
    let view_day =
        (window_start_ms + window_span_ms / 2 - today_mid_ms).div_euclid(86_400_000) as i32;

    // ---- Filters: provider, category, search ----
    let fav_set: HashSet<&str> = favorites.iter().map(|s| s.as_str()).collect();
    let provider_pool: Vec<&Channel> = channels
        .iter()
        .filter(|ch| match guide.provider_filter {
            // Free IPTV channels only join "All" when they have guide data; there are thousands.
            GuideProviderFilter::All => {
                ch.provider != Provider::Iptv || epg_cache.contains_key(&ch.id)
            }
            GuideProviderFilter::JioTv => ch.provider == Provider::JioTv,
            GuideProviderFilter::Samsung => ch.provider == Provider::SamsungTvPlus,
            GuideProviderFilter::Iptv => ch.provider == Provider::Iptv,
            GuideProviderFilter::HdOnly => ch.is_hd,
            GuideProviderFilter::Favourites => fav_set.contains(ch.id.as_str()),
        })
        .collect();
    let group_of = |ch: &Channel| -> String {
        let g = ch.group.trim();
        if g.is_empty() {
            "Other".to_string()
        } else {
            g.to_string()
        }
    };
    let mut cat_counts: HashMap<String, usize> = HashMap::new();
    for ch in &provider_pool {
        *cat_counts.entry(group_of(ch)).or_default() += 1;
    }
    let mut categories: Vec<(String, usize)> = cat_counts.into_iter().collect();
    categories.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if guide.category != "All" && !categories.iter().any(|(c, _)| *c == guide.category) {
        guide.category = "All".to_string();
    }

    // ---- Toolbar ----
    // Row 1: day picker on the left, time of day on the right.
    // Row 2: providers on the left, category + search on the right. Stacks on narrow windows.
    let wide = area_w >= 1240.0;
    let days = |ui: &mut Ui, guide: &mut GuideState| {
        ui.spacing_mut().item_spacing = Vec2::new(SP_S, SP_S);
        for d in GUIDE_MIN_DAY..=GUIDE_MAX_DAY {
            let label = day_chip_label(today_mid_ms + d as i64 * 86_400_000 + 43_200_000, d);
            if draw_filter_chip(ui, &label, None, None, guide.day_offset == d) {
                guide.day_offset = d;
                if d == 0 && guide.time_jump() == GuideTimeJump::Custom {
                    guide.start_min = None;
                }
            }
        }
    };
    // `rtl`: drawn inside a right-to-left layout, so add the pieces in reverse.
    let time_controls = |ui: &mut Ui, guide: &mut GuideState, rtl: bool| {
        ui.spacing_mut().item_spacing.x = SP_S;
        let order: [u8; 3] = if rtl { [2, 1, 0] } else { [0, 1, 2] };
        for step in order {
            match step {
                0 => {
                    if draw_icon_only_btn(ui, Icon::ChevronLeft, 34.0) {
                        guide.shift(start_min, -60);
                    }
                }
                1 => {
                    if let Some(j) = draw_segmented(
                        ui,
                        &[
                            (GuideTimeJump::Now, "Now"),
                            (GuideTimeJump::Morning, "Morning"),
                            (GuideTimeJump::Afternoon, "Afternoon"),
                            (GuideTimeJump::Evening, "Evening"),
                            (GuideTimeJump::Night, "Night"),
                        ],
                        guide.time_jump(),
                    ) {
                        if j == GuideTimeJump::Now {
                            guide.day_offset = 0;
                            guide.start_min = None;
                        } else {
                            guide.start_min = j.start_min();
                        }
                    }
                }
                _ => {
                    if draw_icon_only_btn(ui, Icon::ChevronRight, 34.0) {
                        guide.shift(start_min, 60);
                    }
                }
            }
        }
    };
    let providers = |ui: &mut Ui, guide: &mut GuideState| {
        ui.spacing_mut().item_spacing = Vec2::new(SP_S, SP_S);
        for (filter, lbl) in [
            (GuideProviderFilter::All, "All channels"),
            (GuideProviderFilter::JioTv, "JioTV"),
            (GuideProviderFilter::Samsung, "Samsung TV+"),
            (GuideProviderFilter::Iptv, "Free IPTV"),
            (GuideProviderFilter::HdOnly, "HD"),
            (GuideProviderFilter::Favourites, "Favourites"),
        ] {
            if draw_filter_chip(ui, lbl, None, None, guide.provider_filter == filter) {
                guide.provider_filter = filter;
            }
        }
    };
    let pool_len = provider_pool.len();
    let find = |ui: &mut Ui, guide: &mut GuideState, search_w: f32, rtl: bool| {
        ui.spacing_mut().item_spacing.x = SP_S;
        let order: [u8; 2] = if rtl { [1, 0] } else { [0, 1] };
        for step in order {
            if step == 0 {
                if let Some(c) = category_dropdown(ui, &guide.category, &categories, pool_len) {
                    guide.category = c;
                }
            } else {
                draw_search_field(ui, &mut guide.search, "Find a channel", search_w);
            }
        }
    };

    if wide {
        ui.horizontal(|ui| {
            days(ui, guide);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                time_controls(ui, guide, true)
            });
        });
        ui.add_space(SP_S);
        ui.horizontal(|ui| {
            providers(ui, guide);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                find(ui, guide, fluid(area_w, 1240.0, 1800.0, 200.0, 280.0), true)
            });
        });
    } else {
        ui.horizontal_wrapped(|ui| days(ui, guide));
        ui.add_space(SP_XS);
        ui.horizontal_wrapped(|ui| time_controls(ui, guide, false));
        ui.add_space(SP_XS);
        ui.horizontal_wrapped(|ui| providers(ui, guide));
        ui.add_space(SP_XS);
        ui.horizontal(|ui| find(ui, guide, (area_w - 240.0).clamp(140.0, 320.0), false));
    }
    ui.add_space(SP_M);

    let query = guide.search.trim().to_lowercase();
    let filtered_channels: Vec<&Channel> = provider_pool
        .iter()
        .copied()
        .filter(|ch| guide.category == "All" || group_of(ch) == guide.category)
        .filter(|ch| query.is_empty() || ch.name.to_lowercase().contains(&query))
        .collect();

    // ---- Layout: grid fills the page, details bar below when there's height for it ----
    let details_h = 104.0;
    let avail_h = ui.available_height();
    let show_details = avail_h >= 420.0;
    let grid_h = (avail_h - if show_details { details_h + SP_M } else { 0.0 } - 2.0).max(200.0);
    let (grid_rect, _) = ui.allocate_exact_size(Vec2::new(area_w, grid_h), Sense::hover());
    let gp = ui.painter_at(grid_rect);
    gp.rect_filled(grid_rect, R_L, CARD);

    let logo_only = area_w < 640.0;
    let left_col_w = if logo_only {
        72.0
    } else {
        fluid(area_w, 640.0, 1600.0, 190.0, 260.0)
    };
    let hdr_h = 42.0;
    // Header and rows share exactly the same timeline geometry, so blocks line up with the times.
    let tl_left = grid_rect.left() + left_col_w;
    let tl_right = grid_rect.right() - SP_S;
    let tl_w = (tl_right - tl_left).max(1.0);
    let x_at = |t: i64| tl_left + ((t - window_start_ms) as f32 / window_span_ms as f32) * tl_w;
    let now_x = (now_ms >= window_start_ms && now_ms <= window_end_ms).then(|| x_at(now_ms));

    // Header
    let hdr = Rect::from_min_size(grid_rect.min, Vec2::new(grid_rect.width(), hdr_h));
    let hp = ui.painter_at(hdr);
    if !logo_only {
        let max_w = left_col_w - SP_L * 2.0;
        let day_g = fit_galley(
            &hp,
            &day_label(window_start_ms + window_span_ms / 2),
            FS_BODY,
            TEXT,
            max_w,
        );
        let n = filtered_channels.len();
        let cnt_g = fit_galley(
            &hp,
            &format!("{n} channel{}", if n == 1 { "" } else { "s" }),
            11.0,
            DIM,
            max_w,
        );
        let block = day_g.size().y + 1.0 + cnt_g.size().y;
        let y0 = hdr.center().y - block * 0.5;
        let dh = day_g.size().y;
        hp.galley(Pos2::new(hdr.left() + SP_L, y0), day_g, TEXT);
        hp.galley(Pos2::new(hdr.left() + SP_L, y0 + dh + 1.0), cnt_g, DIM);
    }
    let now_badge = now_x.map(|nx| {
        let lo = tl_left + 34.0;
        let hi = (tl_right - 34.0).max(lo);
        Rect::from_center_size(
            Pos2::new(nx.clamp(lo, hi), hdr.center().y),
            Vec2::new(68.0, 22.0),
        )
    });
    let mut t = window_start_ms;
    while t < window_end_ms {
        let x = x_at(t);
        hp.line_segment(
            [Pos2::new(x, hdr.top() + 10.0), Pos2::new(x, hdr.bottom())],
            Stroke::new(1.0_f32, BORDER_SUBTLE),
        );
        let label_span = Rect::from_min_max(
            Pos2::new(x + 4.0, hdr.top()),
            Pos2::new(x + 64.0, hdr.bottom()),
        );
        let hits_badge = now_badge
            .map(|b| b.expand(4.0).intersects(label_span))
            .unwrap_or(false);
        if x + 56.0 < tl_right && !hits_badge {
            let midnight = Local
                .timestamp_millis_opt(t)
                .single()
                .map(|d| d.format("%H%M").to_string() == "0000")
                .unwrap_or(false);
            hp.text(
                Pos2::new(x + 8.0, hdr.center().y),
                egui::Align2::LEFT_CENTER,
                if midnight {
                    day_label(t)
                } else {
                    format_tick(t)
                },
                FontId::proportional(FS_SMALL),
                if midnight { TEXT } else { MUTED },
            );
        }
        t += 30 * 60_000;
    }
    if let Some(badge) = now_badge {
        hp.rect_filled(badge, 11.0, LIVE_RED);
        hp.text(
            badge.center(),
            egui::Align2::CENTER_CENTER,
            format!("NOW {}", format_now_short(now_ms)),
            FontId::proportional(FS_MICRO),
            Color32::WHITE,
        );
    }
    gp.line_segment(
        [
            Pos2::new(grid_rect.left(), hdr.bottom()),
            Pos2::new(grid_rect.right(), hdr.bottom()),
        ],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );

    // Rows
    let rows_rect = Rect::from_min_max(
        Pos2::new(grid_rect.left(), hdr.bottom() + 1.0),
        grid_rect.max,
    );
    let mut rows_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rows_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    rows_ui.set_clip_rect(rows_rect.intersect(ui.clip_rect()));
    let row_h = fluid(area_w, 640.0, 1400.0, 58.0, 66.0);

    if filtered_channels.is_empty() {
        draw_empty_state(
            rows_ui.painter(),
            rows_rect.center() - Vec2::new(0.0, 20.0),
            Icon::Calendar,
            if !query.is_empty() {
                "No channels match your search"
            } else if guide.provider_filter == GuideProviderFilter::Favourites {
                "No favourite channels"
            } else {
                "No channels to show"
            },
            if !query.is_empty() {
                "Check the spelling, or pick All categories."
            } else {
                "Try another filter, or wait for the channel list to load."
            },
        );
    } else {
        rows_ui.style_mut().spacing.scroll = egui::style::ScrollStyle::floating();
        egui::ScrollArea::vertical()
            .id_salt("guide_grid_scroll")
            .max_height(rows_rect.height())
            .auto_shrink([false, false])
            .show_rows(
                &mut rows_ui,
                row_h,
                filtered_channels.len(),
                |ui, row_range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for idx in row_range {
                        let ch: &Channel = filtered_channels[idx];
                        let cache_key = epg_cache_key(&ch.id, view_day);
                        if ch.provider == Provider::JioTv
                            && !epg_cache.contains_key(&cache_key)
                            && !epg_inflight.contains(&cache_key)
                            && epg_requests.len() < 16
                        {
                            epg_requests.push((ch.clone(), view_day));
                        }
                        // Samsung TV+ schedules come in one file for every channel: ask once.
                        if ch.provider == Provider::SamsungTvPlus
                            && !epg_cache.contains_key(&ch.id)
                            && !epg_requests
                                .iter()
                                .any(|(c, _)| c.provider == Provider::SamsungTvPlus)
                        {
                            epg_requests.push((ch.clone(), 0));
                        }

                        let (row_rect, _) = ui.allocate_exact_size(
                            Vec2::new(grid_rect.width(), row_h),
                            Sense::hover(),
                        );
                        let p = ui.painter().clone();
                        p.line_segment(
                            [
                                Pos2::new(row_rect.left() + SP_M, row_rect.bottom()),
                                Pos2::new(row_rect.right() - SP_M, row_rect.bottom()),
                            ],
                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                        );

                        // Channel cell: click to watch live
                        let ch_rect = Rect::from_min_max(
                            row_rect.min,
                            Pos2::new(tl_left - SP_XS, row_rect.bottom()),
                        );
                        let ch_resp = ui
                            .interact(ch_rect, ui.id().with(("guide_ch", &ch.id)), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!("Watch {} live", ch.name));
                        let is_ch_sel = selected_channel.map(|s| s.id == ch.id).unwrap_or(false);
                        if is_ch_sel || ch_resp.hovered() {
                            p.rect_filled(
                                ch_rect.shrink2(Vec2::new(SP_XS + 2.0, 4.0)),
                                R_M,
                                if is_ch_sel {
                                    with_alpha_g(ACCENT, 0.14)
                                } else {
                                    SURFACE
                                },
                            );
                        }
                        let logo_side = (row_h - 20.0).min(44.0);
                        let logo = Rect::from_min_size(
                            Pos2::new(ch_rect.left() + SP_M, row_rect.center().y - logo_side * 0.5),
                            Vec2::splat(logo_side),
                        );
                        let tex = logos.get_or_fetch(&ch.logo_url, ctx);
                        paint_square_artwork_tile(&p, logo, ch, tex, R_M - 2.0, ch_resp.hovered());
                        if !logo_only {
                            let tx = logo.right() + SP_M - 2.0;
                            let max_w = ch_rect.right() - tx - SP_S;
                            let name = fit_galley(&p, &ch.name, FS_BODY, TEXT, max_w);
                            let sub = fit_galley(&p, &provider_subtitle(ch), 11.0, DIM, max_w);
                            let block = name.size().y + 3.0 + sub.size().y;
                            let y0 = row_rect.center().y - block * 0.5;
                            p.galley(Pos2::new(tx, y0), name.clone(), TEXT);
                            p.galley(Pos2::new(tx, y0 + name.size().y + 3.0), sub, DIM);
                        }
                        if ch_resp.clicked() {
                            action = GuideAction::WatchLive(ch.clone());
                        }

                        // NOW line, behind the programme blocks so it never crosses their text
                        if let Some(nx) = now_x {
                            p.line_segment(
                                [
                                    Pos2::new(nx, row_rect.top()),
                                    Pos2::new(nx, row_rect.bottom()),
                                ],
                                Stroke::new(2.0_f32, with_alpha_g(LIVE_RED, 0.85)),
                            );
                        }

                        // Programme blocks
                        let lane = Rect::from_min_max(
                            Pos2::new(tl_left, row_rect.top() + 6.0),
                            Pos2::new(tl_right, row_rect.bottom() - 6.0),
                        );
                        let progs = epg_cache.get(&cache_key).or_else(|| epg_cache.get(&ch.id));
                        let visible: Vec<&EpgProgram> = progs
                            .map(|list| {
                                list.iter()
                                    .filter(|p| {
                                        p.end_ms > window_start_ms && p.start_ms < window_end_ms
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();

                        if visible.is_empty() {
                            let blk = lane.shrink2(Vec2::new(2.0, 0.0));
                            let resp = ui
                                .interact(
                                    blk,
                                    ui.id().with(("guide_empty", &ch.id)),
                                    Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            p.rect_filled(
                                blk,
                                R_M - 2.0,
                                if resp.hovered() { SURFACE } else { SURFACE_LOW },
                            );
                            let loading = epg_inflight.contains(&cache_key);
                            let msg = if loading {
                                "Loading schedule…"
                            } else {
                                "No listings · watch live"
                            };
                            let g = fit_galley(&p, msg, FS_SMALL, DIM, blk.width() - 60.0);
                            p.galley(
                                Pos2::new(blk.left() + SP_M, blk.center().y - g.size().y * 0.5),
                                g,
                                DIM,
                            );
                            if blk.width() > 80.0 {
                                let c = Pos2::new(blk.right() - 20.0, blk.center().y);
                                p.circle_filled(
                                    c,
                                    13.0,
                                    if resp.hovered() { ACCENT } else { SURFACE },
                                );
                                draw_icon_at(
                                    &p,
                                    c,
                                    11.0,
                                    Icon::Play,
                                    if resp.hovered() { INK } else { TEXT2 },
                                );
                            }
                            if resp.clicked() {
                                action = GuideAction::WatchLive(ch.clone());
                            }
                        } else {
                            for prog in visible {
                                let x0 = x_at(prog.start_ms.max(window_start_ms));
                                let x1 = x_at(prog.end_ms.min(window_end_ms));
                                let blk = Rect::from_min_max(
                                    Pos2::new(x0 + 2.0, lane.top()),
                                    Pos2::new((x1 - 2.0).min(tl_right), lane.bottom()),
                                );
                                if blk.width() < 4.0 {
                                    continue;
                                }
                                let is_air = prog.is_live_at(now_ms);
                                let is_past = prog.end_ms <= now_ms;
                                let catchup = is_past
                                    && prog.is_catchup_available
                                    && ch.provider == Provider::JioTv;
                                let is_sel = guide
                                    .selected
                                    .as_ref()
                                    .map(|(c, sp)| c.id == ch.id && sp.start_ms == prog.start_ms)
                                    .unwrap_or(false);
                                let resp = ui
                                    .interact(
                                        blk,
                                        ui.id().with((&ch.id, prog.start_ms)),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_ui(|ui| {
                                        ui.set_max_width(320.0);
                                        ui.label(
                                            RichText::new(&prog.title)
                                                .size(FS_BODY)
                                                .strong()
                                                .family(semibold())
                                                .color(TEXT),
                                        );
                                        ui.label(
                                            RichText::new(format_time_range(
                                                prog.start_ms,
                                                prog.end_ms,
                                            ))
                                            .size(FS_SMALL)
                                            .color(DIM),
                                        );
                                        if !prog.description.trim().is_empty() {
                                            ui.label(
                                                RichText::new(truncate_text(
                                                    prog.description.trim(),
                                                    200,
                                                ))
                                                .size(FS_SMALL)
                                                .color(TEXT2),
                                            );
                                        }
                                    });
                                let hovered = resp.hovered();
                                let c_btn = Pos2::new(blk.right() - 20.0, blk.center().y);
                                let br = Rect::from_center_size(c_btn, Vec2::splat(26.0));
                                let block_hot = hovered || ui.rect_contains_pointer(br);
                                let bg = if is_air {
                                    if block_hot {
                                        Color32::from_rgb(33, 44, 70)
                                    } else {
                                        Color32::from_rgb(26, 35, 56)
                                    }
                                } else if block_hot {
                                    SURFACE_BRIGHT
                                } else if is_past {
                                    Color32::from_rgb(20, 23, 31)
                                } else {
                                    SURFACE_LOW
                                };
                                let bp = ui.painter_at(blk);
                                bp.rect_filled(blk, R_M - 2.0, bg);
                                if is_air {
                                    // Progress through the live programme along the bottom edge.
                                    let prog_f = prog.progress_at(now_ms).clamp(0.0, 1.0);
                                    let track = Rect::from_min_max(
                                        Pos2::new(blk.left(), blk.bottom() - 3.0),
                                        blk.max,
                                    );
                                    bp.rect_filled(track, 0.0, with_alpha_g(ACCENT, 0.18));
                                    bp.rect_filled(
                                        Rect::from_min_size(
                                            track.min,
                                            Vec2::new(track.width() * prog_f, 3.0),
                                        ),
                                        0.0,
                                        ACCENT,
                                    );
                                }
                                // Selection brightens the block; the airing one is marked by its progress track.
                                if is_sel {
                                    bp.rect_filled(blk, R_M - 2.0, Color32::from_white_alpha(34));
                                }

                                // Action button, shown on hover (a set reminder keeps a small bell)
                                let mut btn_handled = false;
                                let has_reminder_mark = !is_air
                                    && !is_past
                                    && guide.reminders.contains(&(ch.id.clone(), prog.start_ms));
                                let has_btn = blk.width() >= 110.0
                                    && (is_air || catchup || !is_past)
                                    && block_hot;
                                if has_reminder_mark && !has_btn && blk.width() >= 60.0 {
                                    draw_icon_at(&bp, c_btn, 11.0, Icon::Bell, PRIMARY);
                                }
                                if has_btn {
                                    let c = c_btn;
                                    let bresp = ui
                                        .interact(
                                            br,
                                            ui.id().with(("guide_btn", &ch.id, prog.start_ms)),
                                            Sense::click(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    let has_reminder =
                                        guide.reminders.contains(&(ch.id.clone(), prog.start_ms));
                                    let (icon, fill, fg, tip) = if is_air {
                                        (Icon::Play, ACCENT, INK, "Watch live")
                                    } else if catchup {
                                        (
                                            Icon::Play,
                                            SURFACE_BRIGHT,
                                            PRIMARY,
                                            "Watch from the start",
                                        )
                                    } else {
                                        (
                                            Icon::Bell,
                                            if has_reminder {
                                                with_alpha_g(ACCENT, 0.3)
                                            } else {
                                                SURFACE_BRIGHT
                                            },
                                            if has_reminder { PRIMARY } else { TEXT2 },
                                            if has_reminder {
                                                "Reminder set"
                                            } else {
                                                "Remind me"
                                            },
                                        )
                                    };
                                    let bresp = bresp.on_hover_text(tip);
                                    bp.circle_filled(
                                        c,
                                        13.0,
                                        if bresp.hovered() { PRIMARY } else { fill },
                                    );
                                    draw_icon_at(
                                        &bp,
                                        c,
                                        11.0,
                                        icon,
                                        if bresp.hovered() { INK } else { fg },
                                    );
                                    if bresp.clicked() {
                                        btn_handled = true;
                                        if is_air {
                                            action = GuideAction::WatchLive(ch.clone());
                                        } else if catchup {
                                            action =
                                                GuideAction::WatchCatchup(ch.clone(), prog.clone());
                                        } else {
                                            action = GuideAction::ToggleReminder(
                                                ch.clone(),
                                                prog.clone(),
                                            );
                                        }
                                    }
                                }

                                // Title + time, truncated to the block
                                let pad_l = 10.0;
                                let reserve = if has_btn || has_reminder_mark {
                                    34.0
                                } else {
                                    0.0
                                };
                                let text_w = blk.width() - pad_l - 8.0 - reserve;
                                if text_w >= 18.0 {
                                    let title_c = if is_past { MUTED } else { TEXT };
                                    let title = fit_galley(
                                        &bp,
                                        &prog.title,
                                        FS_SMALL + 0.5,
                                        title_c,
                                        text_w,
                                    );
                                    let show_time = blk.height() >= 40.0 && text_w >= 56.0;
                                    let time_g = show_time.then(|| {
                                        let txt = if is_air {
                                            let left = (prog.end_ms - now_ms).max(0) / 60_000;
                                            if left < 1 {
                                                "Ending now".to_string()
                                            } else {
                                                format!("{left} min left")
                                            }
                                        } else {
                                            format_time_range(prog.start_ms, prog.end_ms)
                                        };
                                        fit_galley(
                                            &bp,
                                            &txt,
                                            11.0,
                                            if is_air { PRIMARY } else { DIM },
                                            text_w,
                                        )
                                    });
                                    let time_c = if is_air { PRIMARY } else { DIM };
                                    let block = title.size().y
                                        + time_g.as_ref().map(|g| g.size().y + 2.0).unwrap_or(0.0);
                                    let y0 = blk.center().y - block * 0.5;
                                    let tx = blk.left() + pad_l;
                                    let th = title.size().y;
                                    bp.galley(Pos2::new(tx, y0), title, title_c);
                                    if let Some(g) = time_g {
                                        bp.galley(Pos2::new(tx, y0 + th + 2.0), g, time_c);
                                    }
                                }

                                if !btn_handled && resp.clicked() {
                                    guide.selected = Some((ch.clone(), prog.clone()));
                                }
                                if !btn_handled && resp.double_clicked() {
                                    if is_air {
                                        action = GuideAction::WatchLive(ch.clone());
                                    } else if catchup {
                                        action =
                                            GuideAction::WatchCatchup(ch.clone(), prog.clone());
                                    }
                                }
                            }
                        }
                    }
                },
            );
    }
    // Card border on top of the rows
    ui.painter().rect_stroke(
        grid_rect,
        R_L,
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    // ---- Details bar: selected programme, else what's on the focused channel ----
    if show_details {
        ui.add_space(SP_M);
        let focus_ch = guide
            .selected
            .as_ref()
            .map(|(c, _)| c.clone())
            .or_else(|| selected_channel.cloned())
            .or_else(|| filtered_channels.first().map(|c| (*c).clone()));
        if let Some(ch) = focus_ch {
            if ch.provider == Provider::JioTv
                && !epg_cache.contains_key(&ch.id)
                && !epg_inflight.contains(&ch.id)
            {
                epg_requests.push((ch.clone(), 0));
            }
            let prog = guide
                .selected
                .as_ref()
                .filter(|(c, _)| c.id == ch.id)
                .map(|(_, p)| p.clone())
                .or_else(|| {
                    epg_cache
                        .get(&ch.id)
                        .and_then(|l| l.iter().find(|p| p.is_live_at(now_ms)).cloned())
                });
            if let Some(a) = render_guide_details(
                ui,
                ctx,
                guide,
                &ch,
                prog.as_ref(),
                now_ms,
                area_w,
                details_h,
                logos,
            ) {
                action = a;
            }
        }
    }

    if matches!(action, GuideAction::None) && !epg_requests.is_empty() {
        action = GuideAction::RequestEpgBatch(epg_requests);
    }

    action
}

#[allow(clippy::too_many_arguments)]
fn render_guide_details(
    ui: &mut Ui,
    ctx: &egui::Context,
    guide: &mut GuideState,
    ch: &Channel,
    prog: Option<&EpgProgram>,
    now_ms: i64,
    w: f32,
    h: f32,
    logos: &mut LogoCache,
) -> Option<GuideAction> {
    let mut out = None;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter_at(rect);
    paint_glass(&p, rect, R_L, CARD, false);
    let inner = rect.shrink2(Vec2::new(SP_L, SP_M + 2.0));

    let logo_side = inner.height().min(64.0);
    let logo = Rect::from_min_size(
        Pos2::new(inner.left(), rect.center().y - logo_side * 0.5),
        Vec2::splat(logo_side),
    );
    let tex = logos.get_or_fetch(&ch.logo_url, ctx);
    paint_square_artwork_tile(&p, logo, ch, tex, R_M, false);

    // Actions (right-to-left)
    let compact = w < 760.0;
    let mut aui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    aui.spacing_mut().item_spacing.x = SP_S;
    let is_air = prog.map(|p| p.is_live_at(now_ms)).unwrap_or(true);
    let is_past = prog.map(|p| p.end_ms <= now_ms).unwrap_or(false);
    let catchup = prog
        .map(|p| is_past && p.is_catchup_available && ch.provider == Provider::JioTv)
        .unwrap_or(false);
    if let Some(pr) = prog.filter(|_| !is_air && !is_past) {
        let key = (ch.id.clone(), pr.start_ms);
        let set = guide.reminders.contains(&key);
        let label = if set { "Reminder set" } else { "Remind me" };
        let clicked = if compact {
            draw_icon_only_btn(&mut aui, Icon::Bell, 36.0)
        } else {
            draw_icon_button(&mut aui, label, Icon::Bell, false, 120.0, 36.0)
        };
        if clicked {
            out = Some(GuideAction::ToggleReminder(ch.clone(), pr.clone()));
        }
    }
    if catchup {
        if let Some(pr) = prog {
            if draw_icon_button(
                &mut aui,
                if compact {
                    "Catch up"
                } else {
                    "Watch from start"
                },
                Icon::Play,
                true,
                0.0,
                36.0,
            ) {
                out = Some(GuideAction::WatchCatchup(ch.clone(), pr.clone()));
            }
        }
    }
    if draw_icon_button(
        &mut aui,
        if is_air {
            "Watch live"
        } else {
            "Watch channel"
        },
        Icon::Play,
        is_air,
        0.0,
        36.0,
    ) {
        out = Some(GuideAction::WatchLive(ch.clone()));
    }
    let actions_left = aui.min_rect().left();

    // Text
    let tx = logo.right() + SP_M + 2.0;
    let max_w = (actions_left - SP_L - tx).max(60.0);
    let (status, status_c) = match prog {
        Some(_) if is_air => ("ON NOW", LIVE_RED),
        Some(_) if is_past => ("ENDED", DIM),
        Some(_) => ("UPCOMING", PRIMARY),
        None => ("LIVE", LIVE_RED),
    };
    let head = format!("{status}  ·  {}", ch.name);
    let head_g = fit_galley(&p, &head, FS_MICRO + 0.5, status_c, max_w);
    let title_txt = prog.map(|p| p.title.as_str()).unwrap_or(ch.name.as_str());
    let title_g = fit_galley(&p, title_txt, FS_TITLE - 1.0, TEXT, max_w);
    let meta = match prog {
        Some(pr) => {
            let mins = ((pr.end_ms - pr.start_ms) / 60_000).max(1);
            let mut m = format!(
                "{} {} · {mins} min",
                day_label(pr.start_ms),
                format_time_range(pr.start_ms, pr.end_ms)
            );
            let d = pr.description.trim();
            if !d.is_empty() {
                m = format!("{m} · {d}");
            }
            m
        }
        None => "No schedule information for this channel.".to_string(),
    };
    let meta_g = fit_galley(&p, &meta, FS_SMALL, TEXT2, max_w);
    let block = head_g.size().y + 4.0 + title_g.size().y + 4.0 + meta_g.size().y;
    let mut y = rect.center().y - block * 0.5;
    let (hh, th) = (head_g.size().y, title_g.size().y);
    p.galley(Pos2::new(tx, y), head_g, status_c);
    y += hh + 4.0;
    p.galley(Pos2::new(tx, y), title_g, TEXT);
    y += th + 4.0;
    p.galley(Pos2::new(tx, y), meta_g, TEXT2);

    // Progress along the bottom edge for the live programme
    if let Some(pr) = prog.filter(|_| is_air) {
        let bar = Rect::from_min_size(
            Pos2::new(tx, rect.bottom() - 8.0),
            Vec2::new(max_w.min(320.0), 3.0),
        );
        p.rect_filled(bar, 1.5, SURFACE_BRIGHT);
        p.rect_filled(
            Rect::from_min_size(
                bar.min,
                Vec2::new(bar.width() * pr.progress_at(now_ms).clamp(0.0, 1.0), 3.0),
            ),
            1.5,
            ACCENT,
        );
    }
    out
}

fn with_alpha_g(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (255.0 * a.clamp(0.0, 1.0)) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_upcoming_programs_filters_sorts_and_merges_tomorrow() {
        let mut cache: HashMap<String, Vec<EpgProgram>> = HashMap::new();
        let ch_id = "jio:146";
        let mk_prog = |title: &str, desc: &str, start_ms: i64, end_ms: i64| EpgProgram {
            srno: None,
            channel_id: ch_id.to_string(),
            title: title.into(),
            description: desc.into(),
            showtime: String::new(),
            start_ms,
            end_ms,
            is_catchup_available: false,
        };
        cache.insert(
            ch_id.to_string(),
            vec![
                mk_prog("Ended Show", "", 100, 500),
                mk_prog("Live Show", "Now airing", 500, 1500),
            ],
        );
        cache.insert(
            epg_cache_key(ch_id, 1),
            vec![mk_prog("Tomorrow Show", "Next day", 1500, 2500)],
        );
        let upcoming = collect_upcoming_programs(&cache, ch_id, 1000, 10);
        assert_eq!(upcoming.len(), 2);
        assert_eq!(upcoming[0].title, "Live Show");
        assert_eq!(upcoming[1].title, "Tomorrow Show");
    }
}
