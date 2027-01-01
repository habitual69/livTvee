use crate::models::{AppSettings, CustomPlaylist, JioCredentials, Quality};
use crate::theme::{
    ambient_backdrop_shape, bold, draw_brand_mark, draw_icon_at, fluid, semibold, Icon, ACCENT,
    AMBER, BORDER_SUBTLE, CARD, CONTENT_MAX_W, DIM, DIVIDER, FS_BODY, FS_MICRO, FS_SMALL, FS_TITLE,
    GREEN, INK, LIVE_RED, MUTED, PRIMARY, R_L, R_M, SP_2XL, SP_L, SP_M, SP_S, SP_XL, SP_XS,
    SURFACE, SURFACE_BRIGHT, SURFACE_LOW, SURFACE_LOWEST, TEXT, TEXT2,
};
use crate::ui::draw_segmented;
use crate::ui_guide::fit_galley;
use egui::{Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Library,
    Account,
    Playback,
    Sources,
    About,
}

pub enum SettingsAction {
    None,
    RefreshChannels,
    ClearFavourites,
    ClearRecent,
    SaveSettings,
    OpenSignIn,
    Logout,
    OpenDataDir,
    CheckSession,
    /// Free IPTV settings changed: save them and reload the catalogue.
    SaveAndRefreshIptv,
    /// Remove the reminder at this index.
    RemoveReminder(usize),
}

/// What the Sources section shows about the Free IPTV catalogue.
pub struct IptvView<'a> {
    /// iptv-org countries with streams: (code, name).
    pub countries: &'a [(String, String)],
    pub channel_count: usize,
    pub loading: bool,
    pub offline_count: usize,
    pub guide_loading: bool,
    /// Channels with a schedule after the guides loaded (None = not loaded).
    pub guide_matched: Option<usize>,
}

/// One line of the per-channel quality report (Settings → Playback).
pub struct QualityRow {
    pub channel: String,
    /// e.g. "Offered 1080p, 720p · Protected (Widevine)"
    pub detail: String,
    /// e.g. "Playing 1080p" or "576p · HD blocked"
    pub status: String,
    /// Playing at 720p or better with nothing blocked.
    pub good: bool,
}

/// What the app last learned about the JioTV session, for the Account section.
#[derive(Clone, Copy, PartialEq)]
pub enum SessionView {
    NotChecked,
    Checking,
    /// Confirmed with JioTV this many seconds ago.
    Verified(u64),
    Unreachable,
}

pub enum SignInAction {
    None,
    SendOtp(String),
    VerifyOtp(String, String),
    ExpireOtherDevices,
    ContinueFree,
    /// Go back from the code step to edit the mobile number.
    ChangeNumber,
}

const PHONE_LEN: usize = 10;
const OTP_LEN: usize = 6;

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (255.0 * a.clamp(0.0, 1.0)) as u8)
}

// ---------------------------------------------------------------------------------------------
// Shared bits
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum BtnKind {
    Primary,
    Secondary,
    Danger,
    Warning,
}

/// Full-featured button: optional icon, optional busy spinner, disabled styling.
/// `width` of 0 sizes to the label.
fn action_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    kind: BtnKind,
    enabled: bool,
    busy: bool,
    width: f32,
    height: f32,
) -> bool {
    let font = FontId::proportional(if height >= 44.0 {
        FS_BODY + 1.5
    } else {
        FS_SMALL + 1.0
    });
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, TEXT);
    let lead = if busy || icon.is_some() { 22.0 } else { 0.0 };
    let content_w = lead + galley.size().x;
    let w = width.max(content_w + SP_L * 2.0).ceil();
    let sense = if enabled && !busy {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), sense);
    let rect = crate::theme::press_rect(ui.ctx(), &resp, rect);
    let hovered = enabled && !busy && resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (bg, fg) = if !enabled {
        (SURFACE_LOW, DIM)
    } else {
        match kind {
            BtnKind::Primary => (if hovered { PRIMARY } else { ACCENT }, INK),
            BtnKind::Secondary => (if hovered { SURFACE_BRIGHT } else { SURFACE }, TEXT),
            BtnKind::Danger => (
                if hovered {
                    with_alpha(LIVE_RED, 0.30)
                } else {
                    with_alpha(LIVE_RED, 0.18)
                },
                Color32::from_rgb(255, 170, 168),
            ),
            BtnKind::Warning => (
                if hovered {
                    Color32::from_rgb(255, 214, 102)
                } else {
                    AMBER
                },
                Color32::from_rgb(28, 20, 0),
            ),
        }
    };
    let p = ui.painter();
    p.rect_filled(rect, R_M + 2.0, bg);
    let x0 = rect.center().x - content_w * 0.5;
    if busy {
        let c = Pos2::new(x0 + 8.0, rect.center().y);
        let t = ui.input(|i| i.time) as f32;
        let a0 = t * 6.0;
        let pts: Vec<Pos2> = (0..=20)
            .map(|i| {
                let a = a0 + i as f32 / 20.0 * std::f32::consts::PI * 1.5;
                c + Vec2::new(a.cos(), a.sin()) * 7.0
            })
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(2.0_f32, fg)));
        ui.ctx().request_repaint();
    } else if let Some(ic) = icon {
        draw_icon_at(p, Pos2::new(x0 + 8.0, rect.center().y), 14.0, ic, fg);
    }
    p.galley_with_override_text_color(
        Pos2::new(x0 + lead, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    enabled && !busy && resp.clicked()
}

/// Two-step destructive button: first click arms it ("Confirm …") for 3 seconds.
fn confirm_button(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    confirm_label: &str,
    enabled: bool,
) -> bool {
    let id = ui.id().with(("confirm_btn", id_salt));
    let now = ui.input(|i| i.time);
    let armed_until: Option<f64> = ui.data(|d| d.get_temp(id));
    let armed = armed_until.map(|t| now < t).unwrap_or(false);
    if armed {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }
    let clicked = action_button(
        ui,
        if armed { confirm_label } else { label },
        None,
        if armed {
            BtnKind::Danger
        } else {
            BtnKind::Secondary
        },
        enabled,
        false,
        0.0,
        34.0,
    );
    if clicked {
        if armed {
            ui.data_mut(|d| d.remove::<f64>(id));
            return true;
        }
        ui.data_mut(|d| d.insert_temp(id, now + 3.0));
    }
    false
}

/// Clickable text link. Returns true when clicked.
fn text_link(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let color = if enabled { PRIMARY } else { DIM };
    let resp = ui.add(
        egui::Label::new(
            RichText::new(label)
                .size(FS_SMALL + 0.5)
                .strong()
                .family(semibold())
                .color(color),
        )
        .sense(if enabled {
            Sense::click()
        } else {
            Sense::hover()
        }),
    );
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        let r = resp.rect;
        ui.painter().line_segment(
            [
                Pos2::new(r.left(), r.bottom() + 1.0),
                Pos2::new(r.right(), r.bottom() + 1.0),
            ],
            Stroke::new(1.0_f32, color),
        );
    }
    enabled && resp.clicked()
}

// ---------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn render_settings_screen(
    ui: &mut Ui,
    section: &mut SettingsSection,
    settings: &mut AppSettings,
    creds: &JioCredentials,
    proxy_url: &str,
    data_dir: &str,
    jio_count: usize,
    samsung_count: usize,
    session: SessionView,
    quality_rows: &[QualityRow],
    iptv: &IptvView,
) -> SettingsAction {
    let mut action = SettingsAction::None;
    let sections = [
        (SettingsSection::Account, "Account", Icon::Lock),
        (SettingsSection::Playback, "Playback", Icon::Play),
        (SettingsSection::Sources, "Sources", Icon::Bolt),
        (SettingsSection::Library, "Library", Icon::Tv),
        (SettingsSection::About, "About", Icon::Sparkles),
    ];

    egui::ScrollArea::vertical()
        .id_salt("settings_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let full_w = ui.available_width();
            let col_w = full_w.min(CONTENT_MAX_W.min(1080.0));
            let side = ((full_w - col_w) * 0.5).max(0.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    ui.spacing_mut().item_spacing = Vec2::new(SP_S, SP_S);
                    let two_col = col_w >= 820.0;
                    if two_col {
                        let nav_w = fluid(col_w, 820.0, 1080.0, 200.0, 232.0);
                        let gap = SP_2XL;
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.vertical(|ui| {
                                ui.set_width(nav_w);
                                ui.spacing_mut().item_spacing.y = SP_XS;
                                for (sec, label, icon) in sections {
                                    if nav_item(ui, label, icon, *section == sec, nav_w) {
                                        *section = sec;
                                    }
                                }
                                ui.add_space(SP_L);
                                account_status_hint(ui, creds, nav_w);
                            });
                            ui.add_space(gap);
                            ui.vertical(|ui| {
                                ui.set_width(col_w - nav_w - gap);
                                ui.spacing_mut().item_spacing = Vec2::new(SP_S, SP_S);
                                render_section(
                                    ui,
                                    section,
                                    settings,
                                    creds,
                                    proxy_url,
                                    data_dir,
                                    jio_count,
                                    samsung_count,
                                    session,
                                    quality_rows,
                                    iptv,
                                    &mut action,
                                );
                            });
                        });
                    } else {
                        let items: Vec<(SettingsSection, &str)> =
                            sections.iter().map(|(s, l, _)| (*s, *l)).collect();
                        if let Some(s) = draw_segmented(ui, &items, *section) {
                            *section = s;
                        }
                        ui.add_space(SP_M);
                        render_section(
                            ui,
                            section,
                            settings,
                            creds,
                            proxy_url,
                            data_dir,
                            jio_count,
                            samsung_count,
                            session,
                            quality_rows,
                            iptv,
                            &mut action,
                        );
                    }
                    ui.add_space(SP_XL);
                });
            });
        });

    action
}

fn nav_item(ui: &mut Ui, label: &str, icon: Icon, active: bool, w: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = ui.painter();
    if active {
        p.rect_filled(rect, R_M, SURFACE);
        p.rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left(), rect.center().y - 9.0),
                Vec2::new(3.0, 18.0),
            ),
            1.5,
            ACCENT,
        );
    } else if hovered {
        p.rect_filled(rect, R_M, SURFACE_LOW);
    }
    let fg = if active || hovered { TEXT } else { TEXT2 };
    draw_icon_at(
        p,
        Pos2::new(rect.left() + 22.0, rect.center().y),
        15.0,
        icon,
        if active { PRIMARY } else { fg },
    );
    p.text(
        Pos2::new(rect.left() + 42.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(FS_BODY),
        fg,
    );
    resp.clicked()
}

fn account_status_hint(ui: &mut Ui, creds: &JioCredentials, w: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 52.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, R_M, SURFACE_LOW);
    let on = creds.is_logged_in();
    let dot = Pos2::new(rect.left() + 18.0, rect.center().y - 8.0);
    p.circle_filled(dot, 4.0, if on { GREEN } else { DIM });
    p.text(
        Pos2::new(rect.left() + 30.0, rect.center().y - 8.0),
        egui::Align2::LEFT_CENTER,
        if on {
            "JioTV signed in"
        } else {
            "JioTV signed out"
        },
        FontId::proportional(FS_SMALL),
        TEXT,
    );
    p.text(
        Pos2::new(rect.left() + 30.0, rect.center().y + 9.0),
        egui::Align2::LEFT_CENTER,
        "Samsung TV+ is always free",
        FontId::proportional(11.0),
        DIM,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_section(
    ui: &mut Ui,
    section: &SettingsSection,
    settings: &mut AppSettings,
    creds: &JioCredentials,
    proxy_url: &str,
    data_dir: &str,
    jio_count: usize,
    samsung_count: usize,
    session: SessionView,
    quality_rows: &[QualityRow],
    iptv: &IptvView,
    action: &mut SettingsAction,
) {
    let (title, sub) = match section {
        SettingsSection::Account => ("Account", "Your JioTV sign-in and session."),
        SettingsSection::Playback => (
            "Playback",
            "Stream quality and how protected channels play.",
        ),
        SettingsSection::Sources => (
            "Sources",
            "Free IPTV channels from iptv-org and your own M3U playlists.",
        ),
        SettingsSection::Library => (
            "Library",
            "Channel lists, favourites, reminders and watch history.",
        ),
        SettingsSection::About => ("About", "Version and where livTvee keeps its data."),
    };
    ui.label(
        RichText::new(title)
            .size(FS_TITLE + 4.0)
            .extra_letter_spacing(crate::theme::tracking(FS_TITLE + 4.0))
            .strong()
            .family(bold())
            .color(TEXT),
    );
    ui.label(RichText::new(sub).size(FS_BODY).color(DIM));
    ui.add_space(SP_M);

    match section {
        SettingsSection::Account => {
            if creds.is_logged_in() {
                group(ui, |ui| {
                    let w = ui.available_width();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = SP_M;
                        let (ar, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                        ui.painter()
                            .circle_filled(ar.center(), 24.0, with_alpha(ACCENT, 0.18));
                        draw_icon_at(ui.painter(), ar.center(), 20.0, Icon::Tv, PRIMARY);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(
                                RichText::new("JioTV account")
                                    .size(FS_BODY + 1.5)
                                    .strong()
                                    .family(semibold())
                                    .color(TEXT),
                            );
                            let (status, dot) = match session {
                                SessionView::Verified(secs) if secs < 60 => {
                                    ("Signed in · verified just now".to_string(), GREEN)
                                }
                                SessionView::Verified(secs) => {
                                    (format!("Signed in · verified {} min ago", secs / 60), GREEN)
                                }
                                SessionView::Checking => {
                                    ("Checking with JioTV…".to_string(), PRIMARY)
                                }
                                SessionView::Unreachable => (
                                    "Signed in · couldn't reach JioTV, will retry".to_string(),
                                    AMBER,
                                ),
                                SessionView::NotChecked => ("Signed in".to_string(), GREEN),
                            };
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let (dr, _) =
                                    ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                ui.painter().circle_filled(dr.center(), 4.0, dot);
                                ui.label(RichText::new(status).size(FS_SMALL).color(TEXT2));
                            });
                        });
                        if w >= 460.0 {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if confirm_button(
                                        ui,
                                        "logout",
                                        "Sign out",
                                        "Confirm sign out",
                                        true,
                                    ) {
                                        *action = SettingsAction::Logout;
                                    }
                                },
                            );
                        }
                    });
                    if w < 460.0
                        && confirm_button(ui, "logout", "Sign out", "Confirm sign out", true)
                    {
                        *action = SettingsAction::Logout;
                    }
                    divider(ui);
                    control_row(
                        ui,
                        "Session check",
                        "JioTV allows one device at a time. livTvee checks every 10 minutes and signs out here if the account is used elsewhere.",
                        130.0,
                        |ui| {
                            let busy = session == SessionView::Checking;
                            if action_button(ui, "Check now", Some(Icon::Refresh), BtnKind::Secondary, true, busy, 0.0, 34.0) {
                                *action = SettingsAction::CheckSession;
                            }
                        },
                    );
                    divider(ui);
                    info_row(
                        ui,
                        "Subscriber ID",
                        "Your Jio CRM number.",
                        &creds.crm,
                        true,
                    );
                    divider(ui);
                    info_row(
                        ui,
                        "Device ID",
                        "Identifies this computer to JioTV.",
                        &creds.device_id,
                        true,
                    );
                });
            } else {
                group(ui, |ui| {
                    ui.add_space(SP_S);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = SP_M;
                        let (ar, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                        ui.painter().circle_filled(ar.center(), 24.0, with_alpha(ACCENT, 0.18));
                        draw_icon_at(ui.painter(), ar.center(), 18.0, Icon::Lock, PRIMARY);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(RichText::new("Sign in to JioTV").size(FS_BODY + 1.5).strong().family(semibold()).color(TEXT));
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Use your Jio mobile number and a one-time SMS code to unlock your subscribed channels.")
                                        .size(FS_SMALL)
                                        .color(TEXT2),
                                )
                                .wrap(),
                            );
                        });
                    });
                    ui.add_space(SP_M);
                    if action_button(
                        ui,
                        "Sign in with mobile number",
                        Some(Icon::ChevronRight),
                        BtnKind::Primary,
                        true,
                        false,
                        0.0,
                        40.0,
                    ) {
                        *action = SettingsAction::OpenSignIn;
                    }
                    ui.add_space(SP_S);
                    ui.label(
                        RichText::new("Samsung TV+ channels are free and don't need an account.")
                            .size(FS_SMALL)
                            .color(DIM),
                    );
                    ui.add_space(SP_XS);
                });
            }
        }
        SettingsSection::Playback => {
            group(ui, |ui| {
                control_row(
                    ui,
                    "Stream quality",
                    "Used when a channel starts. Auto adapts to your connection.",
                    300.0,
                    |ui| {
                        if let Some(q) = draw_segmented(
                            ui,
                            &[
                                (Quality::Auto, "Auto"),
                                (Quality::High, "High"),
                                (Quality::Medium, "Medium"),
                                (Quality::Low, "Low"),
                            ],
                            settings.preferred_quality,
                        ) {
                            if q != settings.preferred_quality {
                                settings.preferred_quality = q;
                                *action = SettingsAction::SaveSettings;
                            }
                        }
                    },
                );
                divider(ui);
                control_row(
                    ui,
                    "Protected channels",
                    "Widevine DRM channels play in livTvee's built-in player, or in Chrome / Edge.",
                    230.0,
                    |ui| {
                        if let Some(v) = draw_segmented(
                            ui,
                            &[(true, "Built-in"), (false, "Browser")],
                            settings.prefer_webview_for_drm,
                        ) {
                            if v != settings.prefer_webview_for_drm {
                                settings.prefer_webview_for_drm = v;
                                *action = SettingsAction::SaveSettings;
                            }
                        }
                    },
                );
                divider(ui);
                control_row(
                    ui,
                    "Window glass",
                    "Frosted see-through window on Windows 11. Solid is easier on older graphics cards.",
                    190.0,
                    |ui| {
                        if let Some(v) = draw_segmented(
                            ui,
                            &[(true, "Frosted"), (false, "Solid")],
                            settings.window_acrylic,
                        ) {
                            if v != settings.window_acrylic {
                                settings.window_acrylic = v;
                                *action = SettingsAction::SaveSettings;
                            }
                        }
                    },
                );
                divider(ui);
                control_row(
                    ui,
                    "Resume on launch",
                    "Start playing the last channel you watched when livTvee opens.",
                    160.0,
                    |ui| {
                        if let Some(v) = draw_segmented(
                            ui,
                            &[(false, "Off"), (true, "On")],
                            settings.resume_last_on_launch,
                        ) {
                            if v != settings.resume_last_on_launch {
                                settings.resume_last_on_launch = v;
                                *action = SettingsAction::SaveSettings;
                            }
                        }
                    },
                );
            });
            ui.add_space(SP_L);
            ui.label(
                RichText::new("Channel quality")
                    .size(FS_BODY + 1.5)
                    .strong()
                    .family(semibold())
                    .color(TEXT),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "What each channel you've watched this session offered, and what played. \
                         \"Blocked on this PC\" means JioTV lists HD for that channel but only allows it on devices with hardware-protected playback.",
                    )
                    .size(FS_SMALL)
                    .color(DIM),
                )
                .wrap(),
            );
            ui.add_space(SP_S);
            group(ui, |ui| {
                if quality_rows.is_empty() {
                    ui.add_space(SP_M);
                    ui.label(
                        RichText::new("Play a channel to see what quality it offers.")
                            .size(FS_SMALL)
                            .color(DIM),
                    );
                    ui.add_space(SP_M);
                }
                for (i, row) in quality_rows.iter().enumerate() {
                    if i > 0 {
                        divider(ui);
                    }
                    control_row(ui, &row.channel, &row.detail, 190.0, |ui| {
                        let c = if row.good { GREEN } else { AMBER };
                        egui::Frame::NONE
                            .fill(with_alpha(c, 0.12))
                            .corner_radius(999.0)
                            .inner_margin(egui::Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&row.status)
                                        .size(FS_SMALL)
                                        .strong()
                                        .family(semibold())
                                        .color(c),
                                );
                            });
                    });
                }
            });
            ui.add_space(SP_M);
            group(ui, |ui| {
                control_row(
                    ui,
                    "Local stream proxy",
                    "Handles keys, cookies and the licence relay for playback.",
                    260.0,
                    |ui| {
                        ui.spacing_mut().item_spacing.x = SP_S;
                        if action_button(
                            ui,
                            "Copy",
                            None,
                            BtnKind::Secondary,
                            true,
                            false,
                            0.0,
                            32.0,
                        ) {
                            ui.ctx().copy_text(proxy_url.to_string());
                        }
                        ui.label(
                            RichText::new(proxy_url)
                                .monospace()
                                .size(FS_SMALL)
                                .color(TEXT2),
                        );
                    },
                );
            });
        }
        SettingsSection::Sources => render_sources(ui, settings, iptv, action),
        SettingsSection::Library => {
            group(ui, |ui| {
                control_row(
                    ui,
                    "Channel lists",
                    &format!("{jio_count} JioTV · {samsung_count} Samsung TV+ channels"),
                    130.0,
                    |ui| {
                        if action_button(
                            ui,
                            "Refresh",
                            Some(Icon::Refresh),
                            BtnKind::Secondary,
                            true,
                            false,
                            0.0,
                            34.0,
                        ) {
                            *action = SettingsAction::RefreshChannels;
                        }
                    },
                );
                divider(ui);
                let favs = settings.favorites.len();
                control_row(
                    ui,
                    "Favourites",
                    &format!("{favs} saved channel{}", if favs == 1 { "" } else { "s" }),
                    170.0,
                    |ui| {
                        if confirm_button(ui, "clear_favs", "Clear", "Confirm clear", favs > 0) {
                            *action = SettingsAction::ClearFavourites;
                        }
                    },
                );
                divider(ui);
                let recent = settings.recent.len();
                control_row(
                    ui,
                    "Recently watched",
                    &format!(
                        "{recent} channel{} on the Discover page",
                        if recent == 1 { "" } else { "s" }
                    ),
                    170.0,
                    |ui| {
                        if confirm_button(ui, "clear_recent", "Clear", "Confirm clear", recent > 0)
                        {
                            *action = SettingsAction::ClearRecent;
                        }
                    },
                );
            });
            ui.add_space(SP_L);
            ui.label(
                RichText::new("Reminders")
                    .size(FS_BODY + 1.5)
                    .strong()
                    .family(semibold())
                    .color(TEXT),
            );
            ui.add(
                egui::Label::new(
                    RichText::new("Set one with the bell on an upcoming programme in the TV Guide or a channel's schedule.")
                        .size(FS_SMALL)
                        .color(DIM),
                )
                .wrap(),
            );
            ui.add_space(SP_S);
            group(ui, |ui| {
                if settings.reminders.is_empty() {
                    ui.add_space(SP_M);
                    ui.label(RichText::new("No reminders set.").size(FS_SMALL).color(DIM));
                    ui.add_space(SP_M);
                }
                for (i, r) in settings.reminders.iter().enumerate() {
                    if i > 0 {
                        divider(ui);
                    }
                    let when = chrono::TimeZone::timestamp_millis_opt(&chrono::Local, r.start_ms)
                        .single()
                        .map(|t| t.format("%a %d %b · %H:%M").to_string())
                        .unwrap_or_default();
                    control_row(
                        ui,
                        &r.title,
                        &format!("{} · {when}", r.channel_name),
                        110.0,
                        |ui| {
                            if action_button(
                                ui,
                                "Remove",
                                None,
                                BtnKind::Secondary,
                                true,
                                false,
                                0.0,
                                32.0,
                            ) {
                                *action = SettingsAction::RemoveReminder(i);
                            }
                        },
                    );
                }
            });
        }
        SettingsSection::About => {
            group(ui, |ui| {
                ui.add_space(SP_XS);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = SP_M;
                    draw_brand_mark(ui, 48.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(
                            RichText::new("livTvee")
                                .size(FS_TITLE)
                                .strong()
                                .family(bold())
                                .color(TEXT),
                        );
                        ui.label(RichText::new("Version 0.1.0").size(FS_SMALL).color(DIM));
                    });
                });
                ui.add_space(SP_S);
                ui.add(
                    egui::Label::new(
                        RichText::new("Live TV from Samsung TV+ and JioTV, with built-in playback for encrypted and DRM-protected channels.")
                            .size(FS_BODY)
                            .color(TEXT2),
                    )
                    .wrap(),
                );
                ui.add_space(SP_XS);
            });
            ui.add_space(SP_M);
            group(ui, |ui| {
                control_row(ui, "Data folder", data_dir, 140.0, |ui| {
                    if action_button(
                        ui,
                        "Open folder",
                        None,
                        BtnKind::Secondary,
                        true,
                        false,
                        0.0,
                        34.0,
                    ) {
                        *action = SettingsAction::OpenDataDir;
                    }
                });
                divider(ui);
                info_row(
                    ui,
                    "Playback engines",
                    "Used automatically depending on the channel.",
                    "FFmpeg HLS · Shaka (Widevine)",
                    false,
                );
            });
        }
    }
}

/// Settings → Sources: the iptv-org catalogue and custom M3U playlists.
fn render_sources(
    ui: &mut Ui,
    settings: &mut AppSettings,
    iptv: &IptvView,
    action: &mut SettingsAction,
) {
    let mut changed = false;
    group(ui, |ui| {
        control_row(
            ui,
            "iptv-org channels",
            "Thousands of free, publicly available streams collected by the iptv-org project. Many are \
             unreliable or blocked outside their country.",
            160.0,
            |ui| {
                if let Some(v) = draw_segmented(ui, &[(false, "Off"), (true, "On")], settings.iptv_enabled) {
                    if v != settings.iptv_enabled {
                        settings.iptv_enabled = v;
                        changed = true;
                    }
                }
            },
        );
        divider(ui);
        control_row(
            ui,
            "Adult channels",
            "Channels iptv-org marks as adult content.",
            160.0,
            |ui| {
                if let Some(hide) = draw_segmented(
                    ui,
                    &[(true, "Hide"), (false, "Show")],
                    settings.iptv_hide_nsfw,
                ) {
                    if hide != settings.iptv_hide_nsfw {
                        settings.iptv_hide_nsfw = hide;
                        changed = true;
                    }
                }
            },
        );
        divider(ui);
        let status = if iptv.loading {
            "Loading…".to_string()
        } else if iptv.offline_count > 0 {
            format!(
                "{} channels loaded · {} offline this session",
                iptv.channel_count, iptv.offline_count
            )
        } else {
            format!("{} channels loaded", iptv.channel_count)
        };
        control_row(ui, "Free IPTV list", &status, 130.0, |ui| {
            if action_button(
                ui,
                "Refresh",
                Some(Icon::Refresh),
                BtnKind::Secondary,
                true,
                iptv.loading,
                0.0,
                34.0,
            ) {
                *action = SettingsAction::SaveAndRefreshIptv;
            }
        });
    });

    if settings.iptv_enabled {
        ui.add_space(SP_L);
        ui.label(
            RichText::new("TV guide")
                .size(FS_BODY + 1.5)
                .strong()
                .family(semibold())
                .color(TEXT),
        );
        ui.add(
            egui::Label::new(
                RichText::new(
                    "iptv-org doesn't publish schedules, so livTvee matches free guides from epgshare01 to \
                     channels by name. Roughly half of the channels get a schedule.",
                )
                .size(FS_SMALL)
                .color(DIM),
            )
            .wrap(),
        );
        ui.add_space(SP_S);
        group(ui, |ui| {
            let status = if !settings.iptv_guide_auto && settings.iptv_guide_urls.is_empty() {
                "Off".to_string()
            } else if iptv.guide_loading {
                "Loading guides…".to_string()
            } else if settings.iptv_countries.is_empty() && settings.iptv_guide_urls.is_empty() {
                "Pick one or more countries below to load their guides.".to_string()
            } else {
                match iptv.guide_matched {
                    Some(n) => format!("{n} of {} channels have a schedule", iptv.channel_count),
                    None => "Loads with the channel list.".to_string(),
                }
            };
            control_row(ui, "Guides from epgshare01", &status, 160.0, |ui| {
                if let Some(v) = draw_segmented(
                    ui,
                    &[(false, "Off"), (true, "On")],
                    settings.iptv_guide_auto,
                ) {
                    if v != settings.iptv_guide_auto {
                        settings.iptv_guide_auto = v;
                        changed = true;
                    }
                }
            });
            let mut remove: Option<usize> = None;
            for (i, url) in settings.iptv_guide_urls.iter().enumerate() {
                divider(ui);
                control_row(ui, "Your guide", url, 110.0, |ui| {
                    if confirm_button(ui, &format!("rm_guide_{i}"), "Remove", "Confirm", true) {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                settings.iptv_guide_urls.remove(i);
                changed = true;
            }
            divider(ui);
            ui.add_space(SP_M);
            let draft_id = ui.id().with("new_guide_url");
            let mut draft: String = ui.data(|d| d.get_temp(draft_id)).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = SP_S;
                let w = (ui.available_width() - 130.0).clamp(160.0, 520.0);
                ui.add(
                    egui::TextEdit::singleline(&mut draft)
                        .hint_text("Add your own XMLTV guide URL (optional)")
                        .desired_width(w),
                );
                if action_button(
                    ui,
                    "Add guide",
                    None,
                    BtnKind::Secondary,
                    !draft.trim().is_empty(),
                    false,
                    0.0,
                    32.0,
                ) {
                    settings.iptv_guide_urls.push(draft.trim().to_string());
                    draft.clear();
                    changed = true;
                }
            });
            ui.data_mut(|d| d.insert_temp(draft_id, draft));
            ui.add_space(SP_M);
        });

        ui.add_space(SP_L);
        ui.label(
            RichText::new("Countries")
                .size(FS_BODY + 1.5)
                .strong()
                .family(semibold())
                .color(TEXT),
        );
        let picked = if settings.iptv_countries.is_empty() {
            "All countries are loaded. Pick some to keep the list short.".to_string()
        } else {
            format!("Loading: {}", settings.iptv_countries.join(", "))
        };
        ui.add(egui::Label::new(RichText::new(picked).size(FS_SMALL).color(DIM)).wrap());
        ui.add_space(SP_S);
        group(ui, |ui| {
            ui.add_space(SP_M);
            let filter_id = ui.id().with("iptv_country_filter");
            let mut filter: String = ui.data(|d| d.get_temp(filter_id)).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = SP_M;
                ui.add(
                    egui::TextEdit::singleline(&mut filter)
                        .hint_text("Find a country")
                        .desired_width(220.0),
                );
                if !settings.iptv_countries.is_empty()
                    && text_link(ui, "Clear selection (all countries)", true)
                {
                    settings.iptv_countries.clear();
                    changed = true;
                }
            });
            ui.data_mut(|d| d.insert_temp(filter_id, filter.clone()));
            ui.add_space(SP_S);
            if iptv.countries.is_empty() {
                ui.label(
                    RichText::new("The country list appears once the catalogue has loaded.")
                        .size(FS_SMALL)
                        .color(DIM),
                );
            } else {
                let f = filter.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .id_salt("iptv_country_scroll")
                    .max_height(220.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        // Selected countries first, then the rest alphabetically.
                        let mut list: Vec<&(String, String)> = iptv
                            .countries
                            .iter()
                            .filter(|(code, name)| {
                                f.is_empty()
                                    || name.to_lowercase().contains(&f)
                                    || code.to_lowercase() == f
                            })
                            .collect();
                        list.sort_by_key(|(code, _)| {
                            !settings.iptv_countries.iter().any(|c| c == code)
                        });
                        for (code, name) in list {
                            let mut on = settings.iptv_countries.iter().any(|c| c == code);
                            if ui
                                .checkbox(
                                    &mut on,
                                    RichText::new(format!("{name}  ({code})"))
                                        .size(FS_SMALL + 0.5)
                                        .color(TEXT2),
                                )
                                .changed()
                            {
                                if on {
                                    settings.iptv_countries.push(code.clone());
                                } else {
                                    settings.iptv_countries.retain(|c| c != code);
                                }
                                changed = true;
                            }
                        }
                    });
            }
            ui.add_space(SP_M);
        });
    }

    ui.add_space(SP_L);
    ui.label(
        RichText::new("Your playlists")
            .size(FS_BODY + 1.5)
            .strong()
            .family(semibold())
            .color(TEXT),
    );
    ui.add(
        egui::Label::new(
            RichText::new(
                "Add any M3U / M3U8 playlist by URL or file path. An XMLTV guide URL is optional; \
                 the playlist's own url-tvg is used when you leave it empty.",
            )
            .size(FS_SMALL)
            .color(DIM),
        )
        .wrap(),
    );
    ui.add_space(SP_S);
    group(ui, |ui| {
        let mut remove: Option<usize> = None;
        for (i, pl) in settings.custom_playlists.iter_mut().enumerate() {
            if i > 0 {
                divider(ui);
            }
            let desc = match &pl.epg_url {
                Some(e) if !e.is_empty() => format!("{}\nGuide: {e}", pl.m3u_url),
                _ => pl.m3u_url.clone(),
            };
            control_row(ui, &pl.name, &desc, 230.0, |ui| {
                ui.spacing_mut().item_spacing.x = SP_S;
                if confirm_button(ui, &format!("rm_pl_{i}"), "Remove", "Confirm", true) {
                    remove = Some(i);
                }
                if let Some(v) = draw_segmented(ui, &[(false, "Off"), (true, "On")], pl.enabled) {
                    if v != pl.enabled {
                        pl.enabled = v;
                        changed = true;
                    }
                }
            });
        }
        if let Some(i) = remove {
            settings.custom_playlists.remove(i);
            changed = true;
        }
        if !settings.custom_playlists.is_empty() {
            divider(ui);
        }

        // Add form; the draft lives in egui memory between frames.
        ui.add_space(SP_M);
        let draft_id = ui.id().with("new_playlist_draft");
        let (mut name, mut url, mut epg): (String, String, String) =
            ui.data(|d| d.get_temp(draft_id)).unwrap_or_default();
        let field_w = ui.available_width().min(520.0);
        ui.add(
            egui::TextEdit::singleline(&mut name)
                .hint_text("Name, e.g. My channels")
                .desired_width(field_w),
        );
        ui.add_space(SP_XS);
        ui.add(
            egui::TextEdit::singleline(&mut url)
                .hint_text("Playlist URL or file path (.m3u / .m3u8)")
                .desired_width(field_w),
        );
        ui.add_space(SP_XS);
        ui.add(
            egui::TextEdit::singleline(&mut epg)
                .hint_text("Guide URL (XMLTV, optional)")
                .desired_width(field_w),
        );
        ui.add_space(SP_S);
        let can_add = !url.trim().is_empty();
        if action_button(
            ui,
            "Add playlist",
            Some(Icon::ChevronRight),
            BtnKind::Primary,
            can_add,
            false,
            0.0,
            36.0,
        ) {
            let name_t = name.trim();
            settings.custom_playlists.push(CustomPlaylist {
                name: if name_t.is_empty() {
                    format!("Playlist {}", settings.custom_playlists.len() + 1)
                } else {
                    name_t.to_string()
                },
                m3u_url: url.trim().trim_matches('"').to_string(),
                epg_url: Some(epg.trim().to_string()).filter(|e| !e.is_empty()),
                enabled: true,
            });
            name.clear();
            url.clear();
            epg.clear();
            changed = true;
        }
        ui.data_mut(|d| d.insert_temp(draft_id, (name, url, epg)));
        ui.add_space(SP_M);
    });

    if changed {
        *action = SettingsAction::SaveAndRefreshIptv;
    }
}

/// A rounded card that groups related rows.
fn group(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .shadow(egui::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(50),
        })
        .corner_radius(R_L)
        .inner_margin(egui::Margin::symmetric(20, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui);
        });
}

fn divider(ui: &mut Ui) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, DIVIDER);
}

/// Title + description on the left, a control on the right. Stacks on narrow widths.
fn control_row(
    ui: &mut Ui,
    title: &str,
    desc: &str,
    control_w: f32,
    add_control: impl FnOnce(&mut Ui),
) {
    let w = ui.available_width();
    ui.add_space(SP_M + 2.0);
    if w - control_w < 220.0 {
        row_text(ui, title, desc, w);
        ui.add_space(SP_S);
        ui.horizontal(add_control);
    } else {
        ui.horizontal(|ui| {
            row_text(ui, title, desc, w - control_w - SP_L);
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                add_control,
            );
        });
    }
    ui.add_space(SP_M + 2.0);
}

fn row_text(ui: &mut Ui, title: &str, desc: &str, w: f32) {
    ui.vertical(|ui| {
        ui.set_width(w);
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(
            RichText::new(title)
                .size(FS_BODY + 0.5)
                .strong()
                .family(semibold())
                .color(TEXT),
        );
        ui.add(egui::Label::new(RichText::new(desc).size(FS_SMALL).color(DIM)).wrap());
    });
}

/// Read-only row: title/description and a value (monospace for IDs).
fn info_row(ui: &mut Ui, title: &str, desc: &str, value: &str, mono: bool) {
    let w = ui.available_width();
    let value_w = (w * 0.45).clamp(140.0, 360.0);
    control_row(ui, title, desc, value_w, |ui| {
        let rt = RichText::new(if value.is_empty() { "—" } else { value })
            .size(FS_SMALL)
            .color(TEXT2);
        ui.add(egui::Label::new(if mono { rt.monospace() } else { rt }).truncate());
    });
}

// ---------------------------------------------------------------------------------------------
// Sign in (mobile number → one-time code)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Digit(char),
    Back,
    Clear,
}

fn format_phone(d: &str) -> String {
    if d.len() > 5 {
        format!("{} {}", &d[..5], &d[5..])
    } else {
        d.to_string()
    }
}

pub fn render_sign_in_screen(
    ui: &mut Ui,
    phone_input: &mut String,
    otp_input: &mut String,
    otp_sent: bool,
    device_limit_pending: bool,
    auth_busy: bool,
    auth_message: Option<&(bool, String)>,
) -> SignInAction {
    let mut action = SignInAction::None;

    // Inputs only ever hold digits.
    phone_input.retain(|c| c.is_ascii_digit());
    phone_input.truncate(PHONE_LEN);
    otp_input.retain(|c| c.is_ascii_digit());
    otp_input.truncate(OTP_LEN);

    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let flash_id = egui::Id::new("signin_key_flash");

    // ---- Physical keyboard: digits, paste, Backspace, Enter, Esc ----
    let mut keys: Vec<Key> = Vec::new();
    let mut enter = false;
    let mut escape = false;
    if !ctx.wants_keyboard_input() {
        ctx.input(|i| {
            for ev in &i.events {
                match ev {
                    egui::Event::Text(t) | egui::Event::Paste(t) => {
                        let t = t.trim();
                        let t = t.strip_prefix("+91").unwrap_or(t);
                        keys.extend(t.chars().filter(|c| c.is_ascii_digit()).map(Key::Digit));
                    }
                    egui::Event::Key {
                        key, pressed: true, ..
                    } => match key {
                        egui::Key::Backspace => keys.push(Key::Back),
                        egui::Key::Delete => keys.push(Key::Clear),
                        egui::Key::Enter => enter = true,
                        egui::Key::Escape => escape = true,
                        _ => {}
                    },
                    _ => {}
                }
            }
        });
    }

    // ---- Layout ----
    let area = ui.available_rect_before_wrap();
    ui.painter()
        .add(ambient_backdrop_shape(area, "signin", R_L + 4.0));

    let mut keypad_keys: Vec<Key> = Vec::new();
    egui::ScrollArea::vertical()
        .id_salt("signin_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let w = ui.available_width();
            let two_col = w >= 860.0;
            let pad = fluid(w, 600.0, 1500.0, SP_XL, 72.0);
            let card_w = if two_col { fluid(w, 860.0, 1500.0, 420.0, 520.0) } else { (w - pad * 2.0).min(520.0) };
            let key_h = fluid(area.height(), 520.0, 900.0, 44.0, 58.0);
            // Vertically centre using last frame's card height.
            let card_h_id = egui::Id::new("signin_card_h");
            let last_card_h: f32 = ctx.data(|d| d.get_temp(card_h_id)).unwrap_or(600.0);
            let top = ((area.height() - last_card_h) * 0.5).max(SP_L);

            let intro = |ui: &mut Ui, max_w: f32, big: bool| {
                ui.vertical(|ui| {
                    ui.set_max_width(max_w);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(
                        RichText::new(if otp_sent { "STEP 2 OF 2" } else { "STEP 1 OF 2" })
                            .size(FS_SMALL)
                            .strong().family(semibold())
                            .extra_letter_spacing(1.2)
                            .color(TEXT2),
                    );
                    ui.add_space(SP_M);
                    let h1 = if otp_sent { "Enter your code" } else { "Sign in with your Jio number" };
                    ui.add(
                        egui::Label::new(
                            RichText::new(h1)
                                .size(if big { fluid(w, 860.0, 1500.0, 34.0, 46.0) } else { 28.0 })
                                .strong().family(semibold())
                                .color(Color32::WHITE),
                        )
                        .wrap(),
                    );
                    ui.add_space(SP_M);
                    let body = if otp_sent {
                        format!(
                            "We sent a 6-digit code by SMS to +91 {}. It can take a few seconds to arrive.",
                            format_phone(phone_input)
                        )
                    } else {
                        "Use the Jio mobile number your plan is on. JioFiber landline numbers don't work here."
                            .to_string()
                    };
                    ui.add(egui::Label::new(RichText::new(body).size(FS_BODY + 2.5).color(TEXT2)).wrap());
                    ui.add_space(SP_L + 4.0);
                    // Step indicator
                    let (r, _) = ui.allocate_exact_size(Vec2::new(100.0, 4.0), Sense::hover());
                    let a = Rect::from_min_size(r.min, Vec2::new(44.0, 4.0));
                    let b = Rect::from_min_size(Pos2::new(r.left() + 52.0, r.top()), Vec2::new(44.0, 4.0));
                    ui.painter().rect_filled(a, 2.0, if otp_sent { with_alpha(ACCENT, 0.45) } else { ACCENT });
                    ui.painter().rect_filled(b, 2.0, if otp_sent { ACCENT } else { SURFACE_BRIGHT });
                });
            };

            if two_col {
                let gap = fluid(w, 860.0, 1500.0, SP_2XL, 96.0);
                let left_w = (w - pad * 2.0 - card_w - gap).max(260.0);
                ui.add_space(top);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        ui.add_space((last_card_h * 0.5 - 120.0).max(0.0));
                        intro(ui, left_w.min(560.0), true);
                    });
                    ui.add_space(gap);
                    let resp = ui.vertical(|ui| {
                        sign_in_card(
                            ui, card_w, key_h, phone_input, otp_input, otp_sent, device_limit_pending,
                            auth_busy, auth_message, now, flash_id, &mut keypad_keys, &mut action,
                        );
                    });
                    ctx.data_mut(|d| d.insert_temp(card_h_id, resp.response.rect.height()));
                });
                // Keyboard hints, bottom-left
                let hints_y = (area.bottom() - SP_XL).max(ui.min_rect().bottom() + SP_L);
                keyboard_hints(ui.painter(), Pos2::new(area.left() + pad, hints_y), otp_sent);
            } else {
                ui.add_space(SP_L);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let side = ((w - card_w) * 0.5).max(0.0);
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(card_w);
                        intro(ui, card_w, false);
                        ui.add_space(SP_XL);
                        sign_in_card(
                            ui, card_w, key_h, phone_input, otp_input, otp_sent, device_limit_pending,
                            auth_busy, auth_message, now, flash_id, &mut keypad_keys, &mut action,
                        );
                    });
                });
                ui.add_space(SP_L);
            }
        });

    // ---- Apply key presses (keyboard first, then on-screen keypad) ----
    let typed_from_keyboard = !keys.is_empty();
    keys.extend(keypad_keys);
    let target = if otp_sent {
        &mut *otp_input
    } else {
        &mut *phone_input
    };
    let max = if otp_sent { OTP_LEN } else { PHONE_LEN };
    let mut last_digit = None;
    for k in &keys {
        match *k {
            Key::Digit(c) => {
                // The field shows +91; a leading 0 isn't part of the number.
                let leading_zero = !otp_sent && c == '0' && target.is_empty();
                if target.len() < max && !leading_zero {
                    target.push(c);
                }
                last_digit = Some(c);
            }
            Key::Back => {
                target.pop();
            }
            Key::Clear => target.clear(),
        }
    }
    // Light up the matching keypad key when typing on the keyboard.
    if typed_from_keyboard {
        if let Some(c) = last_digit {
            ctx.data_mut(|d| d.insert_temp(flash_id, (c, now)));
        }
    }

    if !auth_busy {
        if enter {
            if !otp_sent && phone_input.len() == PHONE_LEN {
                action = SignInAction::SendOtp(phone_input.clone());
            } else if otp_sent && otp_input.len() == OTP_LEN {
                action = SignInAction::VerifyOtp(phone_input.clone(), otp_input.clone());
            }
        }
        if escape && otp_sent {
            action = SignInAction::ChangeNumber;
        }
    }

    action
}

#[allow(clippy::too_many_arguments)]
fn sign_in_card(
    ui: &mut Ui,
    card_w: f32,
    key_h: f32,
    phone_input: &str,
    otp_input: &str,
    otp_sent: bool,
    device_limit_pending: bool,
    auth_busy: bool,
    auth_message: Option<&(bool, String)>,
    now: f64,
    flash_id: egui::Id,
    keypad_keys: &mut Vec<Key>,
    action: &mut SignInAction,
) {
    let pad = fluid(card_w, 380.0, 520.0, SP_L + 4.0, SP_2XL - 4.0);
    egui::Frame::NONE
        .fill(with_alpha(Color32::from_rgb(15, 17, 23), 0.94))
        .stroke(Stroke::NONE)
        .corner_radius(R_L + 8.0)
        .inner_margin(egui::Margin::same(pad as i8))
        .show(ui, |ui| {
            let inner_w = card_w - pad * 2.0;
            ui.set_width(inner_w);
            ui.spacing_mut().item_spacing.y = 0.0;

            if !otp_sent {
                ui.label(RichText::new("Jio mobile number").size(FS_BODY).strong().family(semibold()).color(TEXT2));
                ui.add_space(SP_S + 2.0);
                phone_field(ui, inner_w, phone_input, now);
                ui.add_space(SP_S);
                let left = PHONE_LEN - phone_input.len();
                if left == 0 {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        draw_icon_at(ui.painter(), r.center(), 13.0, Icon::CheckCircle, GREEN);
                        ui.label(RichText::new("Looks good").size(FS_SMALL).color(GREEN));
                    });
                } else {
                    ui.label(
                        RichText::new(format!("{left} digit{} to go", if left == 1 { "" } else { "s" }))
                            .size(FS_SMALL)
                            .color(DIM),
                    );
                }
            } else {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("One-time code").size(FS_BODY).strong().family(semibold()).color(TEXT2));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if text_link(ui, "Change number", !auth_busy) {
                            *action = SignInAction::ChangeNumber;
                        }
                    });
                });
                ui.add_space(SP_S + 2.0);
                otp_boxes(ui, inner_w, otp_input, now);
                ui.add_space(SP_S);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Sent to +91 {}", format_phone(phone_input)))
                            .size(FS_SMALL)
                            .color(DIM),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if text_link(ui, "Resend code", !auth_busy) {
                            *action = SignInAction::SendOtp(phone_input.to_string());
                        }
                    });
                });
            }

            ui.add_space(SP_L);
            keypad(ui, inner_w, key_h, now, flash_id, keypad_keys);
            ui.add_space(SP_L + 2.0);

            if let Some((ok, msg)) = auth_message {
                notice(ui, inner_w, msg, if *ok { GREEN } else { LIVE_RED });
                ui.add_space(SP_M);
            }
            if otp_sent && device_limit_pending {
                notice(
                    ui,
                    inner_w,
                    "Too many devices are signed in to this account. Sign out of the others to continue here.",
                    AMBER,
                );
                ui.add_space(SP_M);
                if action_button(ui, "Sign out other devices & continue", None, BtnKind::Warning, true, auth_busy, inner_w, 48.0) {
                    *action = SignInAction::ExpireOtherDevices;
                }
                ui.add_space(SP_M);
            }

            let (label, busy_label, ready) = if otp_sent {
                ("Verify & sign in", "Verifying…", otp_input.len() == OTP_LEN)
            } else {
                ("Send OTP", "Sending code…", phone_input.len() == PHONE_LEN)
            };
            if action_button(
                ui,
                if auth_busy { busy_label } else { label },
                None,
                BtnKind::Primary,
                ready || auth_busy,
                auth_busy,
                inner_w,
                50.0,
            ) {
                *action = if otp_sent {
                    SignInAction::VerifyOtp(phone_input.to_string(), otp_input.to_string())
                } else {
                    SignInAction::SendOtp(phone_input.to_string())
                };
            }
            ui.add_space(SP_M);
            if action_button(ui, "Continue with free channels", None, BtnKind::Secondary, true, false, inner_w, 46.0) {
                *action = SignInAction::ContinueFree;
            }
            ui.add_space(SP_L);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Standard SMS rates may apply. Your number is only sent to Jio.")
                        .size(FS_SMALL - 0.5)
                        .color(DIM),
                );
            });
        });
}

fn caret_visible(now: f64) -> bool {
    (now * 1.6).fract() < 0.6
}

fn phone_field(ui: &mut Ui, w: f32, digits: &str, now: f64) {
    let h = 68.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, R_L, SURFACE_LOWEST);
    p.rect_stroke(
        rect,
        R_L,
        Stroke::new(1.5_f32, with_alpha(ACCENT, 0.85)),
        egui::StrokeKind::Inside,
    );
    let chip = Rect::from_min_size(rect.min + Vec2::new(9.0, 9.0), Vec2::new(62.0, h - 18.0));
    p.rect_filled(chip, R_M, SURFACE);
    p.text(
        chip.center(),
        egui::Align2::CENTER_CENTER,
        "+91",
        FontId::proportional(FS_TITLE + 1.0),
        TEXT,
    );

    let font = FontId::monospace(26.0);
    let x = chip.right() + SP_L;
    let (shown, color) = if digits.is_empty() {
        ("98765 43210".to_string(), with_alpha(DIM, 0.55))
    } else {
        (format_phone(digits), TEXT)
    };
    let g = p.layout_no_wrap(shown, font.clone(), color);
    let gy = rect.center().y - g.size().y * 0.5;
    let typed_w = if digits.is_empty() { 0.0 } else { g.size().x };
    p.galley(Pos2::new(x, gy), g, color);
    if caret_visible(now) && digits.len() < PHONE_LEN {
        let cx = x + typed_w + 2.0;
        p.line_segment(
            [
                Pos2::new(cx, rect.center().y - 15.0),
                Pos2::new(cx, rect.center().y + 15.0),
            ],
            Stroke::new(2.0_f32, PRIMARY),
        );
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(300));
}

fn otp_boxes(ui: &mut Ui, w: f32, digits: &str, now: f64) {
    let gap = SP_S + 2.0;
    let box_w = ((w - gap * (OTP_LEN as f32 - 1.0)) / OTP_LEN as f32).floor();
    let h = 68.0_f32.min(box_w * 1.25);
    let (row, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    let chars: Vec<char> = digits.chars().collect();
    for i in 0..OTP_LEN {
        let r = Rect::from_min_size(
            Pos2::new(row.left() + i as f32 * (box_w + gap), row.top()),
            Vec2::new(box_w, h),
        );
        let current = i == chars.len();
        p.rect_filled(r, R_M + 2.0, SURFACE_LOWEST);
        p.rect_stroke(
            r,
            R_M + 2.0,
            Stroke::new(
                if current { 1.5_f32 } else { 1.0_f32 },
                if current {
                    with_alpha(ACCENT, 0.9)
                } else if i < chars.len() {
                    Color32::from_white_alpha(30)
                } else {
                    BORDER_SUBTLE
                },
            ),
            egui::StrokeKind::Inside,
        );
        if let Some(c) = chars.get(i) {
            p.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                c.to_string(),
                FontId::monospace(26.0),
                TEXT,
            );
        } else if current && caret_visible(now) {
            p.line_segment(
                [
                    Pos2::new(r.center().x, r.center().y - 13.0),
                    Pos2::new(r.center().x, r.center().y + 13.0),
                ],
                Stroke::new(2.0_f32, PRIMARY),
            );
        }
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(300));
}

/// 3×4 on-screen keypad. Pressed keys are pushed to `out`.
fn keypad(ui: &mut Ui, w: f32, key_h: f32, now: f64, flash_id: egui::Id, out: &mut Vec<Key>) {
    let gap = SP_S + 2.0;
    let key_w = (w - gap * 2.0) / 3.0;
    let flash: Option<(char, f64)> = ui.ctx().data(|d| d.get_temp(flash_id));
    let layout = [
        [Key::Digit('1'), Key::Digit('2'), Key::Digit('3')],
        [Key::Digit('4'), Key::Digit('5'), Key::Digit('6')],
        [Key::Digit('7'), Key::Digit('8'), Key::Digit('9')],
        [Key::Back, Key::Digit('0'), Key::Clear],
    ];
    let (grid, _) = ui.allocate_exact_size(Vec2::new(w, key_h * 4.0 + gap * 3.0), Sense::hover());
    for (ri, row) in layout.iter().enumerate() {
        for (ci, key) in row.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(
                    grid.left() + ci as f32 * (key_w + gap),
                    grid.top() + ri as f32 * (key_h + gap),
                ),
                Vec2::new(key_w, key_h),
            );
            let resp = ui
                .interact(r, ui.id().with(("keypad", ri, ci)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let flashing = match (key, flash) {
                (Key::Digit(c), Some((fc, t))) => *c == fc && now - t < 0.18,
                _ => false,
            } || resp.is_pointer_button_down_on();
            if flashing {
                ui.ctx().request_repaint();
            }
            let (bg, fg) = if flashing {
                (
                    Color32::from_rgb(240, 243, 248),
                    Color32::from_rgb(14, 17, 24),
                )
            } else if resp.hovered() {
                (SURFACE, TEXT)
            } else {
                match key {
                    Key::Digit(_) => (Color32::from_rgb(22, 25, 33), TEXT),
                    _ => (Color32::from_rgb(30, 34, 44), TEXT),
                }
            };
            let p = ui.painter();
            p.rect_filled(r, R_M, bg);
            match key {
                Key::Digit(c) => {
                    p.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        c.to_string(),
                        FontId::proportional(22.0),
                        fg,
                    );
                }
                Key::Clear => {
                    p.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        "Clear",
                        FontId::proportional(FS_BODY + 0.5),
                        fg,
                    );
                }
                Key::Back => paint_backspace(p, r.center(), fg),
            }
            if resp.clicked() {
                out.push(*key);
            }
        }
    }
}

/// Backspace glyph: a left-pointing tag with an × inside.
fn paint_backspace(p: &egui::Painter, c: Pos2, color: Color32) {
    let (w, h) = (24.0, 16.0);
    let l = c.x - w * 0.5;
    let pts = vec![
        Pos2::new(l, c.y),
        Pos2::new(l + 7.0, c.y - h * 0.5),
        Pos2::new(l + w, c.y - h * 0.5),
        Pos2::new(l + w, c.y + h * 0.5),
        Pos2::new(l + 7.0, c.y + h * 0.5),
    ];
    p.add(egui::Shape::closed_line(pts, Stroke::new(1.6_f32, color)));
    let xc = Pos2::new(l + 15.0, c.y);
    let d = 3.5;
    p.line_segment(
        [xc + Vec2::new(-d, -d), xc + Vec2::new(d, d)],
        Stroke::new(1.6_f32, color),
    );
    p.line_segment(
        [xc + Vec2::new(-d, d), xc + Vec2::new(d, -d)],
        Stroke::new(1.6_f32, color),
    );
}

fn notice(ui: &mut Ui, w: f32, msg: &str, color: Color32) {
    egui::Frame::NONE
        .fill(with_alpha(color, 0.12))
        .stroke(Stroke::new(1.0_f32, with_alpha(color, 0.35)))
        .corner_radius(R_M)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(w - 24.0);
            ui.add(egui::Label::new(RichText::new(msg).size(FS_SMALL + 0.5).color(color)).wrap());
        });
}

fn keyboard_hints(p: &egui::Painter, pos: Pos2, otp_sent: bool) {
    let items: [(&str, &str); 3] = [
        ("0–9", "Type digits"),
        ("Enter", if otp_sent { "Verify" } else { "Send code" }),
        ("Esc", if otp_sent { "Change number" } else { "—" }),
    ];
    let mut x = pos.x;
    for (k, label) in items {
        if label == "—" {
            continue;
        }
        let kg = p.layout_no_wrap(k.to_string(), FontId::proportional(FS_MICRO + 0.5), TEXT2);
        let kr = Rect::from_min_size(
            Pos2::new(x, pos.y - 10.0),
            Vec2::new(kg.size().x + 12.0, 20.0),
        );
        p.rect_filled(kr, 5.0, SURFACE);
        let ks = kg.size();
        p.galley(
            Pos2::new(kr.left() + 6.0, kr.center().y - ks.y * 0.5),
            kg,
            TEXT2,
        );
        let lg = fit_galley(p, label, FS_SMALL, MUTED, 200.0);
        let lw = lg.size().x;
        p.galley(
            Pos2::new(kr.right() + 6.0, pos.y - lg.size().y * 0.5),
            lg,
            MUTED,
        );
        x = kr.right() + 6.0 + lw + SP_L + 4.0;
    }
}

#[cfg(test)]
mod tests {
    use super::format_phone;

    #[test]
    fn phone_number_groups_as_five_and_five() {
        assert_eq!(format_phone("9876543210"), "98765 43210");
        assert_eq!(format_phone("98765"), "98765");
        assert_eq!(format_phone("987654"), "98765 4");
        assert_eq!(format_phone(""), "");
    }
}
