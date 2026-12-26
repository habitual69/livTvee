use crate::iptv::{self, GuideRequest, IptvCatalog, IptvGuide, IptvRequest};
use crate::jiotv::{JioTvClient, SessionCheck, VerifyOtpOutcome};
#[cfg(target_os = "linux")]
use crate::linux_drm::EmbeddedDrmWebView;
use crate::logos::LogoCache;
use crate::models::{
    AppSettings, Channel, EpgProgram, JioCredentials, PlaybackTarget, Provider, Quality, Reminder,
};
use crate::player::{NativePlayer, PlayerStatus, VIDEO_ASPECT};
use crate::proxy::{Catchup, ProxyState, QualityReport};
use crate::samsung;
use crate::store::AppStore;
use crate::streaming::{StreamingSite, SITES};
use crate::theme::{
    ambient_backdrop_shape, apply_shadcn_theme, bold, country_full_name, draw_animated_tv_loader,
    draw_brand_mark, draw_channel_logo_tile, draw_country_flag_badge, draw_country_flag_icon,
    draw_hd_badge, draw_icon_at, draw_live_badge, draw_progress_bar, draw_shadcn_badge, ease_out,
    fluid, focus_amount, paint_artwork_wash, paint_focus_lift, paint_glass, paint_glow_field,
    paint_specular, paint_square_artwork_tile, press_amount, press_rect, provider_subtitle,
    section_header, semibold, spring, system_prefs, tracking, truncate_text, Icon, ACCENT, AMBER,
    BG, BG_OVER_ACRYLIC, BORDER_SUBTLE, CARD, CONTENT_MAX_W, DEFAULT_WASH, DIM, DIVIDER, FS_BODY,
    FS_DISPLAY, FS_MICRO, FS_SMALL, FS_TITLE, GREEN, INK, LIVE_RED, MUTED, POPOVER, PRIMARY, R_L,
    R_M, SECONDARY, SP_2XL, SP_L, SP_M, SP_S, SP_XL, SP_XS, SURFACE, SURFACE2, SURFACE_BRIGHT,
    SURFACE_LOW, SURFACE_LOWEST, TEXT, TEXT2,
};
use crate::ui_guide::{
    collect_upcoming_programs, epg_cache_key, fit_galley, format_time_range, render_guide_screen,
    GuideAction, GuideState,
};
use crate::ui_settings::{
    render_settings_screen, render_sign_in_screen, IptvView, QualityRow, SessionView,
    SettingsAction, SettingsSection, SignInAction,
};
#[cfg(not(target_os = "linux"))]
use crate::webview_drm::EmbeddedDrmWebView;
use chrono::{Local, TimeZone, Utc};
use eframe::egui::{self, Color32, RichText};
use reqwest::Client;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::RwLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Home,
    JioTv,
    Samsung,
    Iptv,
    Hd,
    Guide,
    Streaming,
    Favourites,
    Settings,
    SignIn,
}

enum UiMsg {
    SamsungLoaded {
        channels: Vec<Channel>,
        regions: Vec<(String, String)>,
        inline_epg: HashMap<String, Vec<EpgProgram>>,
        headers: HashMap<String, String>,
    },
    SamsungError(String),
    IptvLoaded(IptvCatalog),
    IptvGuideLoaded(IptvGuide),
    JioLoaded(Vec<Channel>),
    JioError(String),
    EpgLoaded {
        channel_id: String,
        programs: Vec<EpgProgram>,
    },
    SamsungEpgLoaded(HashMap<String, Vec<EpgProgram>>),
    OtpSent(Result<(), String>),
    OtpVerified(Result<VerifyOtpOutcome, String>),
    ExpireDevicesDone(Result<JioCredentials, String>),
    LoggedOut,
    SessionChecked(SessionCheck),
    PlaybackReady {
        seq: u64,
        ch: Channel,
        open_player_view: bool,
        was_deferring: bool,
        result: Result<PlaybackTarget, String>,
    },
}

/// Below this window width the sidebar collapses to icons automatically.
/// Corner radius of the floating app window.
const WINDOW_RADIUS: u8 = 16;

const SIDEBAR_AUTO_COLLAPSE_W: f32 = 1180.0;
const PIP_W: f32 = 344.0;
const PIP_HEADER_H: f32 = 32.0;
const PIP_VID_H: f32 = 194.0;
const PIP_TOTAL_H: f32 = PIP_HEADER_H + PIP_VID_H;
const TOAST_AUTO_DISMISS_SECS: f32 = 6.5;

#[derive(Clone, Debug, PartialEq)]
struct ToastNotice {
    title: String,
    message: String,
    is_lock: bool,
    created_at: Instant,
    /// Optional button shown under the message.
    action: Option<(String, ToastAction)>,
    /// Seconds before the notice dismisses itself.
    ttl_secs: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum ToastAction {
    /// Play the channel with this id.
    WatchChannel(String),
    /// Cancel the pending sleep timer.
    KeepWatching,
}

/// Choices offered by the sleep-timer button, in the order it cycles through them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SleepChoice {
    Off,
    Minutes(u64),
    EndOfProgramme,
}

const SLEEP_CYCLE: [SleepChoice; 6] = [
    SleepChoice::Off,
    SleepChoice::Minutes(15),
    SleepChoice::Minutes(30),
    SleepChoice::Minutes(60),
    SleepChoice::Minutes(90),
    SleepChoice::EndOfProgramme,
];
/// Typed channel digits play after this long without another key.
const CHANNEL_DIGITS_IDLE_SECS: f32 = 1.5;
/// Settings changed by sliders are written to disk after this long without another change.
const SETTINGS_SAVE_DEBOUNCE_SECS: f32 = 1.0;

impl ToastNotice {
    fn from_message(raw: &str) -> Self {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("Subscription required:") {
            return Self {
                title: "Subscription required".to_string(),
                message: rest.trim().to_string(),
                is_lock: true,
                created_at: Instant::now(),
                action: None,
                ttl_secs: TOAST_AUTO_DISMISS_SECS,
            };
        }
        if trimmed
            .to_ascii_lowercase()
            .contains("sign in with your jio")
        {
            return Self {
                title: "Sign in required".to_string(),
                message: trimmed.to_string(),
                is_lock: true,
                created_at: Instant::now(),
                action: None,
                ttl_secs: TOAST_AUTO_DISMISS_SECS,
            };
        }
        Self {
            title: "Notification".to_string(),
            message: trimmed.to_string(),
            is_lock: false,
            created_at: Instant::now(),
            action: None,
            ttl_secs: TOAST_AUTO_DISMISS_SECS,
        }
    }

    fn with_action(
        title: &str,
        message: &str,
        label: &str,
        action: ToastAction,
        ttl_secs: f32,
    ) -> Self {
        Self {
            title: title.to_string(),
            message: message.to_string(),
            is_lock: false,
            created_at: Instant::now(),
            action: Some((label.to_string(), action)),
            ttl_secs,
        }
    }
}

fn clamp_pip_pos(pos: egui::Pos2, screen: egui::Rect) -> egui::Pos2 {
    let min_x = screen.left() + 12.0;
    let max_x = (screen.right() - PIP_W - 12.0).max(min_x);
    let min_y = screen.top() + 42.0;
    let max_y = (screen.bottom() - PIP_TOTAL_H - 12.0).max(min_y);
    egui::pos2(pos.x.clamp(min_x, max_x), pos.y.clamp(min_y, max_y))
}

fn default_pip_pos(screen: egui::Rect) -> egui::Pos2 {
    clamp_pip_pos(
        egui::pos2(
            screen.right() - PIP_W - 20.0,
            screen.bottom() - PIP_TOTAL_H - 20.0,
        ),
        screen,
    )
}

pub struct LivTveeApp {
    rt: Arc<Runtime>,
    http: Client,
    store: Arc<AppStore>,
    jiotv: Arc<JioTvClient>,
    proxy: ProxyState,
    shared_channels: Arc<RwLock<HashMap<String, Channel>>>,

    tx: UnboundedSender<UiMsg>,
    rx: UnboundedReceiver<UiMsg>,

    settings: AppSettings,
    creds: JioCredentials,
    active_tab: Tab,
    sidebar_collapsed: bool,
    /// Set when the user expands the sidebar on a narrow window (overrides auto-collapse).
    sidebar_force_open: bool,

    samsung_channels: Vec<Channel>,
    samsung_regions: Vec<(String, String)>,
    jio_channels: Vec<Channel>,
    /// Free IPTV: iptv-org plus custom playlists.
    iptv_channels: Vec<Channel>,
    /// iptv-org countries with streams, for the Settings country picker: (code, name).
    iptv_countries: Vec<(String, String)>,
    loading_iptv: bool,
    /// Settings changed while a load was running: load again when it finishes.
    iptv_refresh_pending: bool,
    loading_iptv_guide: bool,
    /// Free IPTV channels that have a schedule from the guides (None = not loaded yet).
    iptv_guide_matched: Option<usize>,
    /// Free IPTV channels that failed to play this session; hidden unless `show_offline`.
    dead_streams: HashSet<String>,
    show_offline: bool,
    epg_cache: HashMap<String, Vec<EpgProgram>>,
    epg_inflight: HashSet<String>,

    loading_samsung: bool,
    loading_jio: bool,
    samsung_epg_loaded: bool,

    // Filters & Search
    /// Channel-list filters; they combine ("All" = no filter).
    selected_region: String,
    selected_category: String,
    inline_filter: String,
    search_open: bool,
    search_query: String,

    // Guide & Settings
    guide: GuideState,
    settings_section: SettingsSection,

    // Auth
    phone_input: String,
    otp_input: String,
    otp_sent: bool,
    device_limit_pending: bool,
    auth_busy: bool,
    auth_message: Option<(bool, String)>,

    // Player & Selection
    logos: LogoCache,
    player: NativePlayer,
    embedded_drm: EmbeddedDrmWebView,
    /// The streaming service open on the Streaming page, in the same web view.
    streaming_site: Option<&'static StreamingSite>,
    /// The past programme being replayed; `None` while watching live.
    catchup: Option<EpgProgram>,
    drm_target_rect: Option<egui::Rect>,
    /// Whether the embedded DRM page should draw the app's rounded video frame
    /// (player page) or square edges (fullscreen, mini player).
    drm_target_rounded: bool,
    selected_channel: Option<Channel>,
    player_open: bool,
    player_rail_tab: u8,
    window_fullscreen: bool,
    hud_last_active: Instant,
    fit_fill: bool,
    play_seq: u64,
    pending_channel: Option<(u64, String)>,
    /// JioTV allows one device at a time: the session is re-verified periodically.
    session_check_inflight: bool,
    session_last_check: Option<Instant>,
    session_verified_at: Option<Instant>,
    session_unreachable: Option<String>,
    /// Show the "signed out because of another device" banner.
    session_ended_notice: bool,
    window_was_focused: bool,
    /// LIVTVEE_AUTOPLAY=<channel id>: play that channel once the lists have loaded (diagnostics).
    autoplay_id: Option<String>,
    window_corners_applied: bool,
    /// Window style last applied (acrylic requested) and whether Windows granted acrylic.
    applied_acrylic_setting: Option<bool>,
    acrylic: bool,
    /// Backdrop wash colours: cross-fades from `wash_from` to `wash_to` starting `wash_at`.
    wash_from: [Color32; 2],
    wash_to: [Color32; 2],
    wash_at: Instant,
    /// When the visible page last changed, for the fade/slide-in transition.
    page_changed_at: Instant,
    /// Where the native video frame was drawn this frame, and its corner radius (for glass
    /// that samples the blurred video beneath it).
    video_rect: Option<egui::Rect>,
    video_corner: f32,
    /// Channel clicked in the grid this frame (read back by `render_channels_split`).
    grid_hit: Option<Channel>,
    pip_pos: Option<egui::Pos2>,
    toast: Option<ToastNotice>,
    /// Channel that was playing before the current one (Backspace returns to it).
    prev_channel_id: Option<String>,
    /// Channel number being typed with the digit keys, and when the last digit came in.
    channel_digits: String,
    channel_digits_at: Instant,
    /// Sleep timer: playback stops at this time.
    sleep_choice: SleepChoice,
    sleep_deadline: Option<Instant>,
    sleep_warned: bool,
    /// Pending debounced settings write.
    settings_save_at: Option<Instant>,
    show_shortcuts: bool,
}

impl LivTveeApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        rt: Arc<Runtime>,
        http: Client,
        store: Arc<AppStore>,
        jiotv: Arc<JioTvClient>,
        proxy: ProxyState,
        shared_channels: Arc<RwLock<HashMap<String, Channel>>>,
    ) -> Self {
        apply_shadcn_theme(&cc.egui_ctx);

        let settings = store.load_settings();
        let creds = rt.block_on(jiotv.credentials());
        let (tx, rx) = unbounded_channel();
        let logos = LogoCache::new(rt.clone());

        let mut app = Self {
            rt,
            http,
            store,
            jiotv,
            proxy,
            shared_channels,
            tx,
            rx,
            settings,
            creds,
            // LIVTVEE_START_TAB=guide|jio|samsung|hd|favourites|settings|signin opens that page first.
            active_tab: match std::env::var("LIVTVEE_START_TAB")
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "guide" => Tab::Guide,
                "jio" => Tab::JioTv,
                "samsung" => Tab::Samsung,
                "iptv" => Tab::Iptv,
                "hd" => Tab::Hd,
                "streaming" => Tab::Streaming,
                "favourites" => Tab::Favourites,
                "settings" => Tab::Settings,
                "signin" => Tab::SignIn,
                _ => Tab::Home,
            },
            sidebar_collapsed: false,
            sidebar_force_open: false,
            samsung_channels: Vec::new(),
            samsung_regions: Vec::new(),
            jio_channels: Vec::new(),
            iptv_channels: Vec::new(),
            iptv_countries: Vec::new(),
            loading_iptv: false,
            iptv_refresh_pending: false,
            loading_iptv_guide: false,
            iptv_guide_matched: None,
            dead_streams: HashSet::new(),
            show_offline: false,
            epg_cache: HashMap::new(),
            epg_inflight: HashSet::new(),
            loading_samsung: false,
            loading_jio: false,
            samsung_epg_loaded: false,
            selected_region: "All".to_string(),
            selected_category: "All".to_string(),
            inline_filter: String::new(),
            search_open: false,
            search_query: String::new(),
            guide: GuideState::default(),
            settings_section: SettingsSection::Account,
            phone_input: String::new(),
            otp_input: String::new(),
            otp_sent: false,
            device_limit_pending: false,
            auth_busy: false,
            auth_message: None,
            logos,
            player: NativePlayer::new(),
            embedded_drm: EmbeddedDrmWebView::new(),
            streaming_site: None,
            catchup: None,
            drm_target_rect: None,
            drm_target_rounded: false,
            selected_channel: None,
            player_open: false,
            player_rail_tab: 0,
            window_fullscreen: false,
            hud_last_active: Instant::now(),
            fit_fill: false,
            play_seq: 0,
            pending_channel: None,
            session_check_inflight: false,
            session_last_check: None,
            session_verified_at: None,
            session_unreachable: None,
            session_ended_notice: false,
            window_was_focused: true,
            window_corners_applied: false,
            applied_acrylic_setting: None,
            acrylic: false,
            wash_from: DEFAULT_WASH,
            wash_to: DEFAULT_WASH,
            wash_at: Instant::now(),
            page_changed_at: Instant::now(),
            video_rect: None,
            video_corner: 0.0,
            grid_hit: None,
            autoplay_id: std::env::var("LIVTVEE_AUTOPLAY")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            pip_pos: None,
            toast: None,
            prev_channel_id: None,
            channel_digits: String::new(),
            channel_digits_at: Instant::now(),
            sleep_choice: SleepChoice::Off,
            sleep_deadline: None,
            sleep_warned: false,
            settings_save_at: None,
            show_shortcuts: false,
        };

        let stale_before = Utc::now().timestamp_millis() - 10 * 60_000;
        app.settings
            .reminders
            .retain(|r| r.start_ms >= stale_before);
        app.player.set_volume(app.settings.volume);
        app.player.set_muted(app.settings.muted);
        if app.autoplay_id.is_none() && app.settings.resume_last_on_launch {
            app.autoplay_id = app.settings.last_channel_id.clone();
        }

        let init_favs = app.settings.favorites.clone();
        let proxy_fav = app.proxy.clone();
        app.rt.spawn(async move {
            proxy_fav.set_favorites(init_favs).await;
        });

        app.refresh_samsung(&cc.egui_ctx);
        app.refresh_jio(&cc.egui_ctx);
        app.refresh_iptv(&cc.egui_ctx);
        if app.creds.is_logged_in() {
            let jio = app.jiotv.clone();
            app.rt.spawn(async move {
                let _ = jio.begin_session().await;
            });
        }
        app
    }

    fn switch_tab(&mut self, tab: Tab) {
        if self.active_tab != tab || self.player_open {
            self.page_changed_at = Instant::now();
        }
        self.active_tab = tab;
        self.player_open = false;
        self.selected_region = "All".to_string();
        self.selected_category = "All".to_string();
        self.inline_filter.clear();
    }

    fn refresh_samsung(&mut self, ctx: &egui::Context) {
        if self.loading_samsung {
            return;
        }
        self.loading_samsung = true;
        let http = self.http.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            match samsung::fetch_channels(&http).await {
                Ok(cat) => {
                    let _ = tx.send(UiMsg::SamsungLoaded {
                        channels: cat.channels,
                        regions: cat.regions,
                        inline_epg: cat.inline_epg,
                        headers: cat.headers,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::SamsungError(e));
                }
            }
            ctx.request_repaint();
        });
    }

    fn refresh_samsung_epg(&mut self, region: &str, ctx: &egui::Context) {
        let http = self.http.clone();
        let tx = self.tx.clone();
        let region = region.to_string();
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            if let Ok(map) = samsung::fetch_epg(&http, &region).await {
                let _ = tx.send(UiMsg::SamsungEpgLoaded(map));
                ctx.request_repaint();
            }
        });
    }

    fn refresh_jio(&mut self, ctx: &egui::Context) {
        if self.loading_jio {
            return;
        }
        self.loading_jio = true;
        let jio = self.jiotv.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            match jio.fetch_channels().await {
                Ok(list) => {
                    let _ = tx.send(UiMsg::JioLoaded(list));
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::JioError(e));
                }
            }
            ctx.request_repaint();
        });
    }

    fn refresh_iptv(&mut self, ctx: &egui::Context) {
        let wanted =
            self.settings.iptv_enabled || self.settings.custom_playlists.iter().any(|p| p.enabled);
        if self.loading_iptv {
            self.iptv_refresh_pending = true;
            return;
        }
        if !wanted {
            self.iptv_channels.clear();
            self.sync_shared_channels();
            return;
        }
        self.loading_iptv = true;
        let req = IptvRequest {
            org_enabled: self.settings.iptv_enabled,
            countries: self.settings.iptv_countries.clone(),
            hide_nsfw: self.settings.iptv_hide_nsfw,
            playlists: self.settings.custom_playlists.clone(),
            cache_dir: self.store.data_dir().clone(),
        };
        let guide_req = GuideRequest {
            auto: self.settings.iptv_guide_auto,
            countries: self.settings.iptv_countries.clone(),
            extra_urls: self.settings.iptv_guide_urls.clone(),
            cache_dir: self.store.data_dir().clone(),
        };
        let want_guide = self.settings.iptv_enabled
            && ((guide_req.auto && !guide_req.countries.is_empty())
                || !guide_req.extra_urls.is_empty());
        self.loading_iptv_guide = want_guide;
        let http = self.http.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            let cat = iptv::fetch_catalog(&http, &req).await;
            let index = cat.guide_index.clone();
            let _ = tx.send(UiMsg::IptvLoaded(cat));
            ctx.request_repaint();
            // The guide is a separate, slower download: show the channels first.
            if want_guide {
                let guide = iptv::fetch_org_guide(&http, &guide_req, &index).await;
                let _ = tx.send(UiMsg::IptvGuideLoaded(guide));
                ctx.request_repaint();
            }
        });
    }

    fn sync_shared_channels(&self) {
        let mut map = HashMap::with_capacity(
            self.samsung_channels.len() + self.jio_channels.len() + self.iptv_channels.len(),
        );
        for ch in &self.iptv_channels {
            map.insert(ch.id.clone(), ch.clone());
        }
        for ch in &self.samsung_channels {
            map.insert(ch.id.clone(), ch.clone());
        }
        for ch in &self.jio_channels {
            map.insert(ch.id.clone(), ch.clone());
        }
        let shared = self.shared_channels.clone();
        self.rt.spawn(async move {
            *shared.write().await = map;
        });
    }

    fn load_channel_epg(&mut self, ch: &Channel, offset: i32, ctx: &egui::Context) {
        if ch.provider == Provider::JioTv {
            let cache_key = epg_cache_key(&ch.id, offset);
            if self.epg_cache.contains_key(&cache_key) || self.epg_inflight.contains(&cache_key) {
                return;
            }
            self.epg_inflight.insert(cache_key.clone());
            let jio = self.jiotv.clone();
            let raw_id = ch.raw_id.clone();
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            self.rt.spawn(async move {
                let programs = jio.fetch_epg(&raw_id, offset).await.unwrap_or_default();
                let _ = tx.send(UiMsg::EpgLoaded {
                    channel_id: cache_key,
                    programs,
                });
                ctx.request_repaint();
            });
        } else if !self.samsung_epg_loaded {
            self.samsung_epg_loaded = true;
            self.refresh_samsung_epg("all", ctx);
        }
    }

    fn select_channel(&mut self, ch: &Channel, ctx: &egui::Context) {
        self.selected_channel = Some(ch.clone());
        self.load_channel_epg(ch, 0, ctx);
    }

    fn set_toast(&mut self, msg: impl AsRef<str>) {
        self.toast = Some(ToastNotice::from_message(msg.as_ref()));
    }

    /// Re-verify the JioTV session: at startup, every 10 minutes, and when the window regains focus.
    /// Also reacts at once when any JioTV call found the session revoked.
    fn poll_jio_session(&mut self, ctx: &egui::Context) {
        if self.jiotv.take_session_revoked() {
            self.on_jio_session_revoked(ctx);
        }
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let regained = focused && !self.window_was_focused;
        self.window_was_focused = focused;
        if !self.creds.is_logged_in() || self.session_check_inflight {
            return;
        }
        let due = match self.session_last_check.map(|t| t.elapsed().as_secs()) {
            None => true,
            Some(s) => s >= 600 || (regained && s >= 60),
        };
        if due {
            self.start_session_check(ctx);
        }
        // Keep the timer ticking while the app is idle.
        ctx.request_repaint_after(std::time::Duration::from_secs(60));
    }

    fn start_session_check(&mut self, ctx: &egui::Context) {
        if self.session_check_inflight || !self.creds.is_logged_in() {
            return;
        }
        self.session_check_inflight = true;
        self.session_last_check = Some(Instant::now());
        let jio = self.jiotv.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            let res = jio.check_session().await;
            let _ = tx.send(UiMsg::SessionChecked(res));
            ctx.request_repaint();
        });
    }

    /// JioTV ended this device's session (usually: the account signed in on another device).
    fn on_jio_session_revoked(&mut self, ctx: &egui::Context) {
        let _ = self.jiotv.take_session_revoked();
        if !self.creds.is_logged_in() && self.session_ended_notice {
            return;
        }
        self.creds = JioCredentials::default();
        self.session_ended_notice = true;
        self.session_verified_at = None;
        self.session_unreachable = None;
        self.otp_sent = false;
        self.device_limit_pending = false;
        self.auth_message = Some((
            false,
            "Your JioTV session ended because this account signed in on another device. Sign in again to continue here."
                .to_string(),
        ));
        self.pending_channel = None;
        // Check both the selected channel and the stream actually loaded in the player.
        let playing_jio = self
            .selected_channel
            .as_ref()
            .map(|c| c.provider == Provider::JioTv)
            .unwrap_or(false)
            || self.player.current_url.contains("provider=jio");
        if playing_jio {
            self.stop_playback();
            self.player_open = false;
        }
        // Reload the channel list as a guest.
        self.refresh_jio(ctx);
    }

    fn render_session_banner(&mut self, ui: &mut egui::Ui) {
        if !self.session_ended_notice || self.creds.is_logged_in() || self.active_tab == Tab::SignIn
        {
            return;
        }
        let w = ui.available_width();
        egui::Frame::NONE
            .fill(with_alpha(AMBER, 0.10))
            .stroke(egui::Stroke::new(1.0_f32, with_alpha(AMBER, 0.40)))
            .corner_radius(R_L)
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(w - 34.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = SP_M;
                    let (ir, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                    draw_icon_at(ui.painter(), ir.center(), 16.0, Icon::Lock, AMBER);
                    let text_w = (w - 34.0 - 20.0 - 230.0).max(160.0);
                    ui.vertical(|ui| {
                        ui.set_width(text_w);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new("Signed out of JioTV").size(FS_BODY).strong().family(semibold()).color(TEXT));
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "Your account signed in on another device, and JioTV allows one device at a time. Samsung TV+ still works.",
                                )
                                .size(FS_SMALL)
                                .color(TEXT2),
                            )
                            .wrap(),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if draw_icon_only_btn(ui, Icon::Close, 32.0) {
                            self.session_ended_notice = false;
                        }
                        if draw_icon_button(ui, "Sign in again", Icon::ChevronRight, true, 0.0, 32.0) {
                            self.session_ended_notice = false;
                            self.switch_tab(Tab::SignIn);
                        }
                    });
                });
            });
        ui.add_space(SP_M);
    }

    /// Opens a streaming service in the page, or in the default browser where that can't work.
    fn open_streaming_site(&mut self, site: &'static StreamingSite, ctx: &egui::Context) {
        #[cfg(target_os = "linux")]
        let can_embed = crate::linux_drm::can_embed();
        #[cfg(not(target_os = "linux"))]
        let can_embed = cfg!(windows);
        self.stop_playback();
        if can_embed {
            self.streaming_site = Some(site);
            self.page_changed_at = Instant::now();
        } else if open::that(site.url).is_ok() {
            self.set_toast(format!("{} opened in your browser.", site.name));
        } else {
            self.set_toast(format!("Couldn't open {}. Go to {}", site.name, site.url));
        }
        ctx.request_repaint();
    }

    fn close_streaming_site(&mut self, ctx: &egui::Context) {
        if self.streaming_site.take().is_some() {
            self.embedded_drm.stop();
            self.set_fullscreen(ctx, false);
        }
    }

    fn stop_playback(&mut self) {
        self.embedded_drm.stop();
        self.player.stop();
        self.player.stop_drm_window();
        self.player.current_url.clear();
        self.player.current_title.clear();
    }

    fn open_full_player(&mut self) {
        self.player_open = true;
        self.hud_last_active = Instant::now();
    }

    fn has_active_playback(&self) -> bool {
        if self.selected_channel.is_none() {
            return false;
        }
        if self.player.is_drm_external {
            self.settings.prefer_webview_for_drm
                && !self.player.current_url.is_empty()
                && self.embedded_drm.last_error().is_none()
        } else {
            !matches!(self.player.status(), PlayerStatus::Idle)
        }
    }

    fn play_channel(
        &mut self,
        ch: Channel,
        force_drm_player: bool,
        force_hls: bool,
        open_player_view: bool,
        ctx: &egui::Context,
    ) {
        if ch.provider == Provider::JioTv && !self.creds.is_logged_in() {
            self.set_toast("Sign in with your Jio number to play JioTV channels.");
            self.switch_tab(Tab::SignIn);
            return;
        }

        self.catchup = None;
        self.play_seq = self.play_seq.wrapping_add(1);
        let seq = self.play_seq;
        let same_channel =
            self.selected_channel.as_ref().map(|c| c.id.as_str()) == Some(ch.id.as_str());
        // Defer tearing down active playback or opening the player view until JioTV entitlement succeeds,
        // so subscription-locked channels display a light notification popup instead of flashing full-screen.
        let defer_open =
            ch.provider == Provider::JioTv && !same_channel && !force_hls && !force_drm_player;

        self.pending_channel = Some((seq, ch.name.clone()));
        if !defer_open {
            self.selected_channel = Some(ch.clone());
            self.load_channel_epg(&ch, 0, ctx);
            self.record_recent(&ch.id);
            if open_player_view {
                self.open_full_player();
            }
            self.stop_playback();
            self.player.set_buffering(&ch.name);
        }

        let proxy = self.proxy.clone();
        let jio = self.jiotv.clone();
        let quality = self.settings.preferred_quality;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let ch_async = ch.clone();

        self.rt.spawn(async move {
            let result = match ch_async.provider {
                Provider::Iptv => {
                    let path = ch_async
                        .stream_url
                        .split('?')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let is_http = ch_async.stream_url.starts_with("http://")
                        || ch_async.stream_url.starts_with("https://");
                    if force_drm_player {
                        let player_url = proxy.drm_player_url_for_channel(&ch_async, quality).await;
                        Ok(PlaybackTarget::WidevineShaka {
                            title: ch_async.name.clone(),
                            player_url,
                        })
                    } else if is_http && {
                        let last = path.rsplit('/').next().unwrap_or("");
                        last.ends_with(".m3u8") || last.ends_with(".m3u") || !last.contains('.')
                    } {
                        // HLS (or an extension-less URL, which is nearly always HLS): proxy it.
                        let local_url = proxy.hls_url_for_channel(&ch_async, quality).await;
                        Ok(PlaybackTarget::NativeHls {
                            title: ch_async.name.clone(),
                            local_url,
                        })
                    } else {
                        Ok(PlaybackTarget::NativeDirect {
                            url: ch_async.stream_url.clone(),
                            title: ch_async.name.clone(),
                            headers: ch_async.http_headers.clone(),
                        })
                    }
                }
                Provider::SamsungTvPlus => {
                    if !force_hls && (force_drm_player || ch_async.is_drm) {
                        let player_url = proxy.drm_player_url_for_channel(&ch_async, quality).await;
                        Ok(PlaybackTarget::WidevineShaka {
                            title: ch_async.name.clone(),
                            player_url,
                        })
                    } else {
                        let local_url = proxy.hls_url_for_channel(&ch_async, quality).await;
                        Ok(PlaybackTarget::NativeHls {
                            title: ch_async.name.clone(),
                            local_url,
                        })
                    }
                }
                Provider::JioTv => {
                    if force_hls {
                        let local_url = proxy.hls_url_for_channel(&ch_async, quality).await;
                        Ok(PlaybackTarget::NativeHls {
                            title: ch_async.name.clone(),
                            local_url,
                        })
                    } else if force_drm_player {
                        let player_url = proxy.drm_player_url_for_channel(&ch_async, quality).await;
                        Ok(PlaybackTarget::WidevineShaka {
                            title: ch_async.name.clone(),
                            player_url,
                        })
                    } else {
                        match jio.get_live_url(&ch_async.raw_id).await {
                            Ok(live) => {
                                if live.needs_drm_player(quality) {
                                    let player_url =
                                        proxy.drm_player_url_for_channel(&ch_async, quality).await;
                                    Ok(PlaybackTarget::WidevineShaka {
                                        title: ch_async.name.clone(),
                                        player_url,
                                    })
                                } else {
                                    let local_url =
                                        proxy.hls_url_for_channel(&ch_async, quality).await;
                                    Ok(PlaybackTarget::NativeHls {
                                        title: ch_async.name.clone(),
                                        local_url,
                                    })
                                }
                            }
                            Err(e) => Err(e),
                        }
                    }
                }
            };
            let _ = tx.send(UiMsg::PlaybackReady {
                seq,
                ch: ch_async,
                open_player_view,
                was_deferring: defer_open,
                result,
            });
            ctx.request_repaint();
        });
    }

    /// Restarts what is playing (after a quality change or a retry): the same past programme in
    /// catch-up, otherwise the live channel.
    fn replay(&mut self, ch: Channel, force_hls: bool, open_player: bool, ctx: &egui::Context) {
        match self.catchup.clone() {
            Some(prog) => self.play_jio_catchup(ch, &prog, force_hls, ctx),
            None => self.play_channel(ch, false, force_hls, open_player, ctx),
        }
    }

    fn play_jio_catchup(
        &mut self,
        ch: Channel,
        prog: &EpgProgram,
        force_hls: bool,
        ctx: &egui::Context,
    ) {
        let Some(srno) = prog.srno else {
            self.play_channel(ch, false, false, true, ctx);
            return;
        };
        if !self.creds.is_logged_in() {
            self.set_toast("Sign in with your Jio number to play catch-up.");
            self.switch_tab(Tab::SignIn);
            return;
        }
        self.catchup = Some(prog.clone());
        self.play_seq = self.play_seq.wrapping_add(1);
        let seq = self.play_seq;
        self.pending_channel = Some((seq, ch.name.clone()));
        self.selected_channel = Some(ch.clone());
        self.open_full_player();
        self.stop_playback();
        self.player
            .set_buffering(&format!("{} ({})", ch.name, prog.title));

        let proxy = self.proxy.clone();
        let quality = self.settings.preferred_quality;
        let jio = self.jiotv.clone();
        let raw_id = ch.raw_id.clone();
        let catchup = Catchup {
            srno,
            begin_ms: prog.start_ms,
            end_ms: prog.end_ms,
        };
        let show_title = prog.title.clone();
        let title = format!("{} - {}", ch.name, prog.title);
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        self.rt.spawn(async move {
            // Protected programmes need the Widevine player, like protected live channels.
            let result = jio
                .get_catchup_url(&raw_id, srno, catchup.begin_ms, catchup.end_ms)
                .await
                .map(|stream| {
                    if !force_hls && stream.needs_drm_player(quality) {
                        PlaybackTarget::WidevineShaka {
                            title,
                            player_url: proxy.drm_player_url_for_jio_catchup(
                                &raw_id,
                                catchup,
                                &show_title,
                                quality,
                            ),
                        }
                    } else {
                        PlaybackTarget::NativeHls {
                            title,
                            local_url: proxy.hls_url_for_jio_catchup(&raw_id, catchup, quality),
                        }
                    }
                });
            let _ = tx.send(UiMsg::PlaybackReady {
                seq,
                ch,
                open_player_view: true,
                was_deferring: false,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn toggle_favorite(&mut self, ch_id: &str) {
        if let Some(pos) = self.settings.favorites.iter().position(|x| x == ch_id) {
            self.settings.favorites.remove(pos);
        } else {
            self.settings.favorites.push(ch_id.to_string());
        }
        let _ = self.store.save_settings(&self.settings);
        let favs = self.settings.favorites.clone();
        let proxy = self.proxy.clone();
        self.rt.spawn(async move {
            proxy.set_favorites(favs).await;
        });
    }

    fn is_favorite(&self, ch_id: &str) -> bool {
        self.settings.favorites.iter().any(|x| x == ch_id)
    }

    fn record_recent(&mut self, ch_id: &str) {
        if self.settings.last_channel_id.as_deref() != Some(ch_id) {
            self.prev_channel_id = self.settings.last_channel_id.take();
            self.settings.last_channel_id = Some(ch_id.to_string());
        }
        self.settings.recent.retain(|x| x != ch_id);
        self.settings.recent.insert(0, ch_id.to_string());
        self.settings.recent.truncate(24);
        let _ = self.store.save_settings(&self.settings);
    }

    fn handle_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                UiMsg::SamsungLoaded {
                    channels,
                    regions,
                    inline_epg,
                    headers,
                } => {
                    self.loading_samsung = false;
                    self.samsung_channels = channels;
                    self.samsung_regions = regions;
                    for (k, v) in inline_epg {
                        self.epg_cache.insert(k, v);
                    }
                    let epg_copy = self.epg_cache.clone();
                    let proxy = self.proxy.clone();
                    self.rt.spawn(async move {
                        proxy.set_samsung_headers(headers).await;
                        proxy.merge_epg(epg_copy).await;
                    });
                    self.sync_shared_channels();
                }
                UiMsg::SamsungError(e) => {
                    self.loading_samsung = false;
                    self.set_toast(format!("Samsung TV+: {e}"));
                }
                UiMsg::IptvLoaded(cat) => {
                    self.loading_iptv = false;
                    if std::mem::take(&mut self.iptv_refresh_pending) {
                        // Settings changed mid-load; this result is stale.
                        self.refresh_iptv(ctx);
                        continue;
                    }
                    self.iptv_channels = cat.channels;
                    if !cat.countries.is_empty() {
                        self.iptv_countries = cat.countries;
                    }
                    if !cat.epg.is_empty() {
                        let map_proxy = cat.epg.clone();
                        let proxy = self.proxy.clone();
                        self.rt.spawn(async move {
                            proxy.merge_epg(map_proxy).await;
                        });
                        self.epg_cache.extend(cat.epg);
                    }
                    self.sync_shared_channels();
                    if !cat.warnings.is_empty() {
                        self.set_toast(format!("Free IPTV: {}", cat.warnings.join("; ")));
                    }
                }
                UiMsg::IptvGuideLoaded(guide) => {
                    self.loading_iptv_guide = false;
                    self.iptv_guide_matched = Some(guide.epg.len());
                    if !guide.epg.is_empty() {
                        let map_proxy = guide.epg.clone();
                        let proxy = self.proxy.clone();
                        self.rt.spawn(async move {
                            proxy.merge_epg(map_proxy).await;
                        });
                        self.epg_cache.extend(guide.epg);
                    }
                    if !guide.warnings.is_empty() {
                        tracing::warn!("Free IPTV guide: {}", guide.warnings.join("; "));
                    }
                }
                UiMsg::JioLoaded(list) => {
                    self.loading_jio = false;
                    self.jio_channels = list;
                    self.sync_shared_channels();
                    let top_ids: Vec<Channel> =
                        self.jio_channels.iter().take(14).cloned().collect();
                    for ch in top_ids {
                        self.load_channel_epg(&ch, 0, ctx);
                    }
                }
                UiMsg::JioError(e) => {
                    self.loading_jio = false;
                    self.set_toast(format!("JioTV: {e}"));
                }
                UiMsg::EpgLoaded {
                    channel_id,
                    programs,
                } => {
                    self.epg_inflight.remove(&channel_id);
                    let proxy = self.proxy.clone();
                    let ch_id_proxy = channel_id.clone();
                    let progs_proxy = programs.clone();
                    self.rt.spawn(async move {
                        proxy.set_epg_entry(ch_id_proxy, progs_proxy).await;
                    });
                    self.epg_cache.insert(channel_id, programs);
                }
                UiMsg::SamsungEpgLoaded(map) => {
                    let proxy = self.proxy.clone();
                    let map_proxy = map.clone();
                    self.rt.spawn(async move {
                        proxy.merge_epg(map_proxy).await;
                    });
                    for (k, v) in map {
                        self.epg_cache.insert(k, v);
                    }
                }
                UiMsg::OtpSent(res) => {
                    self.auth_busy = false;
                    match res {
                        Ok(()) => {
                            self.otp_sent = true;
                            self.device_limit_pending = false;
                            self.auth_message = Some((true, "OTP sent via SMS.".to_string()));
                        }
                        Err(e) => {
                            self.auth_message = Some((false, e));
                        }
                    }
                }
                UiMsg::OtpVerified(res) => {
                    self.auth_busy = false;
                    match res {
                        Ok(VerifyOtpOutcome::Success(creds)) => {
                            self.creds = creds;
                            self.session_ended_notice = false;
                            self.session_unreachable = None;
                            self.session_verified_at = Some(Instant::now());
                            self.session_last_check = Some(Instant::now());
                            self.otp_sent = false;
                            self.device_limit_pending = false;
                            self.otp_input.clear();
                            self.auth_message = Some((true, "Signed in to JioTV!".to_string()));
                            self.refresh_jio(ctx);
                            self.switch_tab(Tab::JioTv);
                        }
                        Ok(VerifyOtpOutcome::DeviceLimit) => {
                            self.device_limit_pending = true;
                            self.auth_message = Some((
                                false,
                                "Device limit reached. Click 'Log out other devices' to sign in here."
                                    .to_string(),
                            ));
                        }
                        Err(e) => {
                            self.auth_message = Some((false, e));
                        }
                    }
                }
                UiMsg::ExpireDevicesDone(res) => {
                    self.auth_busy = false;
                    match res {
                        Ok(creds) => {
                            self.creds = creds;
                            self.session_ended_notice = false;
                            self.session_unreachable = None;
                            self.session_verified_at = Some(Instant::now());
                            self.session_last_check = Some(Instant::now());
                            self.otp_sent = false;
                            self.device_limit_pending = false;
                            self.otp_input.clear();
                            self.auth_message = Some((true, "Signed in to JioTV!".to_string()));
                            self.refresh_jio(ctx);
                            self.switch_tab(Tab::JioTv);
                        }
                        Err(e) => {
                            self.auth_message = Some((false, e));
                        }
                    }
                }
                UiMsg::SessionChecked(result) => {
                    self.session_check_inflight = false;
                    match result {
                        SessionCheck::Active => {
                            self.session_verified_at = Some(Instant::now());
                            self.session_unreachable = None;
                        }
                        SessionCheck::Revoked => self.on_jio_session_revoked(ctx),
                        SessionCheck::SignedOut => {}
                        SessionCheck::Unreachable(e) => self.session_unreachable = Some(e),
                    }
                }
                UiMsg::LoggedOut => {
                    self.auth_busy = false;
                    self.creds = JioCredentials::default();
                    self.otp_sent = false;
                    self.device_limit_pending = false;
                    self.pending_channel = None;
                    self.stop_playback();
                    self.player_open = false;
                    self.refresh_jio(ctx);
                }
                UiMsg::PlaybackReady {
                    seq,
                    ch,
                    open_player_view,
                    was_deferring,
                    result,
                } => {
                    if seq != self.play_seq {
                        continue;
                    }
                    self.pending_channel = None;
                    match result {
                        Ok(PlaybackTarget::NativeHls { local_url, title }) => {
                            if was_deferring {
                                self.stop_playback();
                                self.selected_channel = Some(ch.clone());
                                self.record_recent(&ch.id);
                                self.load_channel_epg(&ch, 0, ctx);
                            } else {
                                self.embedded_drm.stop();
                            }
                            if open_player_view {
                                self.open_full_player();
                            }
                            self.player
                                .set_output_quality(self.settings.preferred_quality);
                            self.player.play_hls(&local_url, &title, ctx);
                        }
                        Ok(PlaybackTarget::WidevineShaka { player_url, title }) => {
                            self.stop_playback();
                            if was_deferring {
                                self.selected_channel = Some(ch.clone());
                                self.record_recent(&ch.id);
                                self.load_channel_epg(&ch, 0, ctx);
                            }
                            self.player.current_title = title;
                            self.player.current_url = player_url.clone();
                            self.player.is_drm_external = true;
                            if open_player_view {
                                self.open_full_player();
                            }
                            if !self.settings.prefer_webview_for_drm {
                                let _ = open::that(&player_url);
                            }
                        }
                        Ok(PlaybackTarget::NativeDirect {
                            url,
                            title,
                            headers,
                        }) => {
                            self.embedded_drm.stop();
                            if open_player_view {
                                self.open_full_player();
                            }
                            self.player
                                .set_output_quality(self.settings.preferred_quality);
                            self.player.play_direct(&url, &title, &headers, ctx);
                        }
                        Err(e) => {
                            if !was_deferring {
                                self.stop_playback();
                                self.player_open = false;
                                self.set_fullscreen(ctx, false);
                            }
                            if ch.provider == Provider::Iptv {
                                self.mark_stream_dead(&ch);
                            } else {
                                self.set_toast(e);
                            }
                        }
                    }
                }
            }
        }
    }

    fn all_channels(&self) -> Vec<Channel> {
        let mut all = Vec::with_capacity(
            self.jio_channels.len() + self.samsung_channels.len() + self.iptv_channels.len(),
        );
        all.extend(self.jio_channels.iter().cloned());
        all.extend(self.samsung_channels.iter().cloned());
        all.extend(self.iptv_channels.iter().cloned());
        all
    }

    /// A Free IPTV stream failed: hide it for the rest of the session and say so.
    fn mark_stream_dead(&mut self, ch: &Channel) {
        if self.dead_streams.insert(ch.id.clone()) {
            self.set_toast(format!(
                "{} is offline right now, so it's hidden from the list. Try another channel.",
                ch.name
            ));
        }
    }

    fn all_channels_map(&self) -> HashMap<String, Channel> {
        let mut map = HashMap::with_capacity(self.jio_channels.len() + self.samsung_channels.len());
        for ch in &self.jio_channels {
            map.insert(ch.id.clone(), ch.clone());
        }
        for ch in &self.samsung_channels {
            map.insert(ch.id.clone(), ch.clone());
        }
        for ch in &self.iptv_channels {
            map.insert(ch.id.clone(), ch.clone());
        }
        map
    }

    fn step_channel(&mut self, delta: isize, ctx: &egui::Context) {
        let list = self.all_channels();
        if list.is_empty() {
            return;
        }
        let cur_idx = self
            .selected_channel
            .as_ref()
            .and_then(|c| list.iter().position(|x| x.id == c.id))
            .unwrap_or(0);
        let next_idx = ((cur_idx as isize + delta).rem_euclid(list.len() as isize)) as usize;
        let next_ch = list[next_idx].clone();
        self.play_channel(next_ch, false, false, self.player_open, ctx);
    }

    // ---- Floating Rounded SideNavBar ----
    /// Collapsed when the user chose it, or automatically on narrow windows
    /// (unless the user explicitly expanded it there).
    fn sidebar_is_collapsed(&self, window_w: f32) -> bool {
        self.sidebar_collapsed || (window_w < SIDEBAR_AUTO_COLLAPSE_W && !self.sidebar_force_open)
    }

    /// `p` runs 0 (icon rail) → 1 (full sidebar). Every element is placed by interpolating
    /// between its two resting positions, so the sidebar glides open and closed instead of
    /// swapping layouts; labels fade in late and out early so they never squash.
    fn render_sidebar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: f32,
        target_collapsed: bool,
    ) {
        let card_rect = ui.max_rect();
        let collapsed = p < 0.5;
        let lerp = |a: f32, b: f32| a + (b - a) * p;
        let fade = {
            let t = ((p - 0.45) / 0.55).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        // Count chips and the account card need the most room, so they arrive last.
        let fade_late = {
            let t = ((p - 0.78) / 0.22).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let mx = lerp(8.0, 14.0).round() as i8;

        egui::Frame::NONE
            .fill(CARD)
            .stroke(egui::Stroke::new(1.0_f32, BORDER_SUBTLE))
            .shadow(egui::Shadow {
                offset: [0, 10],
                blur: 30,
                spread: 0,
                color: Color32::from_black_alpha(60),
            })
            .corner_radius(lerp(28.0, 24.0))
            .inner_margin(egui::Margin {
                left: mx,
                right: mx,
                top: 14,
                bottom: 14,
            })
            .show(ui, |ui| {
                ui.set_min_height((card_rect.height() - 28.0).max(200.0));
                let inner_w = ui.available_width();

                // ---- Brand header + collapse toggle ----
                // Collapsed: mark centred, toggle stacked under it. Open: mark left, name beside
                // it, toggle at the right. The toggle's chevron turns as it travels.
                let (h_row, _) = ui.allocate_exact_size(
                    egui::vec2(inner_w, lerp(34.0 + 6.0 + 28.0, 34.0)),
                    egui::Sense::hover(),
                );
                let mark = egui::Rect::from_min_size(
                    egui::pos2(lerp(h_row.center().x - 17.0, h_row.left()), h_row.top()),
                    egui::vec2(34.0, 34.0),
                );
                let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(mark));
                draw_brand_mark(&mut bui, 34.0);
                let chev_c = egui::pos2(
                    lerp(h_row.center().x, h_row.right() - 13.0),
                    lerp(h_row.top() + 34.0 + 6.0 + 14.0, h_row.top() + 17.0),
                );
                let chev_rad = lerp(14.0, 13.0);
                if fade > 0.0 {
                    // Name stops short of the moving toggle so the two never overlap.
                    let mut clip = h_row.expand(2.0).intersect(ui.clip_rect());
                    clip.max.x = clip.max.x.min(chev_c.x - chev_rad - 4.0);
                    let tp = ui.painter().with_clip_rect(clip);
                    let tx = mark.right() + 10.0;
                    tp.text(
                        egui::pos2(tx, mark.center().y + 4.0),
                        egui::Align2::LEFT_BOTTOM,
                        "livTvee",
                        egui::FontId::new(FS_TITLE, bold()),
                        TEXT.gamma_multiply(fade),
                    );
                    tp.text(
                        egui::pos2(tx, mark.center().y + 5.0),
                        egui::Align2::LEFT_TOP,
                        "Live TV Studio",
                        egui::FontId::proportional(11.5),
                        MUTED.gamma_multiply(fade),
                    );
                }
                let c_rect =
                    egui::Rect::from_center_size(chev_c, egui::Vec2::splat(chev_rad * 2.0));
                let cresp = ui
                    .interact(c_rect, ui.id().with("sidebar_toggle"), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if target_collapsed {
                        "Expand sidebar"
                    } else {
                        "Collapse sidebar"
                    });
                let c_fill = if cresp.hovered() {
                    if collapsed {
                        SURFACE_BRIGHT
                    } else {
                        SURFACE
                    }
                } else {
                    SURFACE.gamma_multiply(1.0 - p)
                };
                ui.painter().circle_filled(chev_c, chev_rad, c_fill);
                {
                    // Chevron pointing right (expand) at 0, rotating to point left (collapse) at 1.
                    let ang = std::f32::consts::PI * p;
                    let (sn, cs) = ang.sin_cos();
                    let rot =
                        |x: f32, y: f32| chev_c + egui::vec2(x * cs - y * sn, x * sn + y * cs);
                    ui.painter().add(egui::Shape::line(
                        vec![rot(-2.0, -4.0), rot(2.2, 0.0), rot(-2.0, 4.0)],
                        egui::Stroke::new(1.6_f32, MUTED),
                    ));
                }
                if cresp.clicked() {
                    if target_collapsed {
                        self.sidebar_collapsed = false;
                        self.sidebar_force_open = true;
                    } else {
                        self.sidebar_collapsed = true;
                        self.sidebar_force_open = false;
                    }
                }

                ui.add_space(12.0);

                // A row whose pill morphs from a centred 38×38 circle into a full-width capsule.
                let morph_row = |ui: &mut egui::Ui, id: egui::Id, tip: &str| {
                    let h = 38.0 + (36.0 - 38.0) * p;
                    let (row, _) =
                        ui.allocate_exact_size(egui::vec2(inner_w, h), egui::Sense::hover());
                    let w = 38.0 + (inner_w - 38.0) * p;
                    let r = egui::Rect::from_min_size(
                        egui::pos2(row.left() + (inner_w - w) * 0.5, row.top()),
                        egui::vec2(w, h),
                    );
                    let mut resp = ui
                        .interact(r, id, egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if collapsed {
                        resp = resp.on_hover_text(tip);
                    }
                    let r = press_rect(ui.ctx(), &resp, r);
                    (r, resp)
                };
                let icon_x =
                    |r: egui::Rect, pad: f32| r.center().x + (r.left() + pad - r.center().x) * p;

                // ---- Search ----
                let (s_rect, s_resp) =
                    morph_row(ui, ui.id().with("sidebar_search"), "Search (Ctrl+K)");
                ui.painter().rect_filled(
                    s_rect,
                    10.0,
                    if s_resp.hovered() {
                        SURFACE
                    } else {
                        SURFACE_LOWEST
                    },
                );
                let six = icon_x(s_rect, 17.5);
                draw_icon_at(
                    ui.painter(),
                    egui::pos2(six, s_rect.center().y),
                    lerp(15.0, 14.0),
                    Icon::Search,
                    MUTED,
                );
                if fade > 0.0 {
                    let sp = ui
                        .painter()
                        .with_clip_rect(s_rect.intersect(ui.clip_rect()));
                    sp.text(
                        egui::pos2(six + 15.5, s_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        "Search",
                        egui::FontId::proportional(12.5),
                        MUTED.gamma_multiply(fade),
                    );
                    let g = sp.layout_no_wrap(
                        "Ctrl K".into(),
                        egui::FontId::monospace(10.0),
                        MUTED.gamma_multiply(fade),
                    );
                    let chip = egui::Rect::from_min_size(
                        egui::pos2(
                            s_rect.right() - 10.0 - g.size().x - 10.0,
                            s_rect.center().y - g.size().y * 0.5 - 1.0,
                        ),
                        g.size() + egui::vec2(10.0, 2.0),
                    );
                    sp.rect_filled(chip, 5.0, SURFACE.gamma_multiply(fade));
                    sp.galley(chip.min + egui::vec2(5.0, 1.0), g, MUTED);
                }
                if s_resp.clicked() {
                    self.search_open = true;
                }

                ui.add_space(12.0);

                let hd_count = self
                    .jio_channels
                    .iter()
                    .chain(self.samsung_channels.iter())
                    .filter(|c| c.is_hd)
                    .count();

                let nav_items = [
                    (Tab::Home, "Discover", Icon::Home, None),
                    (Tab::JioTv, "JioTV", Icon::Tv, Some(self.jio_channels.len())),
                    (
                        Tab::Samsung,
                        "Samsung TV+",
                        Icon::Radio,
                        Some(self.samsung_channels.len()),
                    ),
                    (
                        Tab::Iptv,
                        "Free IPTV",
                        Icon::Bolt,
                        Some(self.iptv_channels.len()),
                    ),
                    (Tab::Hd, "HD Channels", Icon::Sparkles, Some(hd_count)),
                    (Tab::Guide, "TV Guide", Icon::Calendar, None),
                    (Tab::Streaming, "Streaming", Icon::Grid, None),
                    (
                        Tab::Favourites,
                        "Favourites",
                        Icon::Heart,
                        Some(self.settings.favorites.len()),
                    ),
                ];

                for (tab, label, icon, count_opt) in nav_items {
                    let active = !self.player_open && self.active_tab == tab;
                    let playing_source = self.player_open
                        && self
                            .selected_channel
                            .as_ref()
                            .map(|c| {
                                (tab == Tab::JioTv && c.provider == Provider::JioTv)
                                    || (tab == Tab::Samsung
                                        && c.provider == Provider::SamsungTvPlus)
                                    || (tab == Tab::Iptv && c.provider == Provider::Iptv)
                            })
                            .unwrap_or(false);

                    let (rect, resp) = morph_row(ui, ui.id().with(("nav", label)), label);
                    // Apple TV style: the current page is a solid white pill; hover fades in glass.
                    let on = active || playing_source;
                    let hover_t = focus_amount(ui.ctx(), resp.id, resp.hovered() && !on);
                    let sel_t = focus_amount(ui.ctx(), resp.id.with("sel"), on);
                    if hover_t > 0.0 {
                        ui.painter().rect_filled(
                            rect,
                            999.0,
                            Color32::from_white_alpha((22.0 * hover_t) as u8),
                        );
                    }
                    if sel_t > 0.0 {
                        ui.painter().rect_filled(
                            rect.shrink(2.0 * (1.0 - sel_t)),
                            999.0,
                            Color32::from_rgba_unmultiplied(
                                ACCENT.r(),
                                ACCENT.g(),
                                ACCENT.b(),
                                (255.0 * sel_t) as u8,
                            ),
                        );
                    }
                    let fg = if on {
                        INK
                    } else if resp.hovered() {
                        TEXT
                    } else {
                        TEXT2
                    };

                    let ix = icon_x(rect, 21.0);
                    draw_icon_at(
                        ui.painter(),
                        egui::pos2(ix, rect.center().y),
                        lerp(16.0, 15.0),
                        icon,
                        fg,
                    );
                    let rp = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                    // Count chip first, so the label can be clipped short of it.
                    let mut label_clip = rect.intersect(ui.clip_rect());
                    if playing_source {
                        // Live dot: rail corner badge → end of the row.
                        let dot = egui::pos2(
                            lerp(rect.right() - 7.0, rect.right() - 16.0),
                            lerp(rect.top() + 8.0, rect.center().y),
                        );
                        ui.painter().circle_filled(dot, lerp(3.0, 4.0), LIVE_RED);
                        label_clip.max.x = label_clip.max.x.min(dot.x - 10.0);
                    } else if let (Some(cnt), true) = (count_opt, fade_late > 0.0) {
                        let tc = (if on { INK } else { MUTED }).gamma_multiply(fade_late);
                        let g = rp.layout_no_wrap(
                            cnt.to_string(),
                            egui::FontId::proportional(FS_MICRO),
                            tc,
                        );
                        let size = g.size() + egui::vec2(14.0, 2.0);
                        let chip = egui::Rect::from_min_size(
                            egui::pos2(
                                rect.right() - 12.0 - size.x,
                                rect.center().y - size.y * 0.5,
                            ),
                            size,
                        );
                        let cf = if on {
                            Color32::from_black_alpha(26)
                        } else {
                            SURFACE
                        };
                        rp.rect_filled(chip, 999.0, cf.gamma_multiply(fade_late));
                        rp.galley(chip.min + egui::vec2(7.0, 1.0), g, tc);
                        if fade_late < 1.0 {
                            // Only while moving; at rest the label keeps its full width.
                            label_clip.max.x = label_clip.max.x.min(chip.left() - 6.0);
                        }
                    }
                    if fade > 0.0 {
                        ui.painter().with_clip_rect(label_clip).text(
                            egui::pos2(ix + 17.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            label,
                            egui::FontId::new(13.0, semibold()),
                            fg.gamma_multiply(fade),
                        );
                    }
                    if resp.clicked() {
                        self.switch_tab(tab);
                    }
                    ui.add_space(3.0);
                }

                // Bottom Pinned Status + Settings
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    let set_active = !self.player_open && self.active_tab == Tab::Settings;
                    let (set_rect, set_resp) =
                        morph_row(ui, ui.id().with("nav_settings"), "Settings");
                    if set_active {
                        ui.painter().rect_filled(set_rect, 999.0, ACCENT);
                    } else if set_resp.hovered() {
                        ui.painter().rect_filled(set_rect, 999.0, SURFACE);
                    }
                    let set_fg = if set_active {
                        INK
                    } else if set_resp.hovered() {
                        TEXT
                    } else {
                        TEXT2
                    };
                    let six = icon_x(set_rect, 21.0);
                    draw_icon_at(
                        ui.painter(),
                        egui::pos2(six, set_rect.center().y),
                        lerp(16.0, 15.0),
                        Icon::Settings,
                        set_fg,
                    );
                    if fade > 0.0 {
                        ui.painter()
                            .with_clip_rect(set_rect.intersect(ui.clip_rect()))
                            .text(
                                egui::pos2(six + 17.0, set_rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                "Settings",
                                egui::FontId::new(13.0, semibold()),
                                set_fg.gamma_multiply(fade),
                            );
                    }
                    if set_resp.clicked() {
                        self.switch_tab(Tab::Settings);
                    }

                    ui.add_space(6.0);

                    // The account card only appears once there is room for it, fading in last.
                    let card_a = fade_late;
                    if card_a > 0.0 {
                        ui.set_opacity(card_a);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        let logged_in = self.creds.is_logged_in();
                        let unreachable = logged_in && self.session_unreachable.is_some();
                        let ended = !logged_in && self.session_ended_notice;
                        egui::Frame::NONE
                            .fill(SURFACE_LOW)
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(12.0)
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.set_width(inner_w - 22.0);
                                ui.horizontal(|ui| {
                                    let (dot_r, _) = ui.allocate_exact_size(
                                        egui::vec2(10.0, 10.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(
                                        dot_r.center(),
                                        4.0,
                                        if logged_in && !unreachable {
                                            GREEN
                                        } else {
                                            AMBER
                                        },
                                    );
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        ui.label(
                                            RichText::new(if logged_in {
                                                "JioTV"
                                            } else {
                                                "Guest Mode"
                                            })
                                            .size(12.0)
                                            .strong()
                                            .family(semibold())
                                            .color(TEXT),
                                        );
                                        ui.label(
                                            RichText::new(if unreachable {
                                                "Can't reach JioTV"
                                            } else if logged_in {
                                                "Connected"
                                            } else if ended {
                                                "Signed out on this device"
                                            } else {
                                                "Free channels only"
                                            })
                                            .size(11.0)
                                            .color(
                                                if logged_in && !unreachable {
                                                    GREEN
                                                } else {
                                                    AMBER
                                                },
                                            ),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if logged_in && !unreachable {
                                                let (cr, _) = ui.allocate_exact_size(
                                                    egui::vec2(16.0, 16.0),
                                                    egui::Sense::hover(),
                                                );
                                                draw_icon_at(
                                                    ui.painter(),
                                                    cr.center(),
                                                    14.0,
                                                    Icon::CheckCircle,
                                                    GREEN,
                                                );
                                            }
                                        },
                                    );
                                });
                                if !logged_in {
                                    ui.add_space(6.0);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Sign in with OTP")
                                                    .size(12.0)
                                                    .strong()
                                                    .family(semibold())
                                                    .color(INK),
                                            )
                                            .fill(ACCENT)
                                            .corner_radius(8.0)
                                            .min_size(egui::vec2(inner_w - 24.0, 28.0)),
                                        )
                                        .clicked()
                                    {
                                        self.switch_tab(Tab::SignIn);
                                    }
                                }
                            });
                        ui.add_space(4.0);
                    }
                    let _ = ctx;
                });
            });
    }

    // ---- TopNavBar ----
    fn render_topbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.player_open {
            let ch_name = self
                .selected_channel
                .as_ref()
                .map(|c| c.name.clone())
                .unwrap_or_else(|| "Live Player".to_string());
            let section_name = self
                .selected_channel
                .as_ref()
                .map(|c| c.provider.label().to_string())
                .unwrap_or_else(|| "Live TV".to_string());

            ui.horizontal(|ui| {
                if draw_icon_button(ui, "Back", Icon::ChevronLeft, false, 78.0, 32.0) {
                    self.player_open = false;
                }
                ui.add_space(6.0);
                let (ir, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                draw_icon_at(ui.painter(), ir.center(), 14.0, Icon::Tv, PRIMARY);
                ui.label(RichText::new(&section_name).size(12.5).color(MUTED));
                ui.label(RichText::new("/").size(12.5).color(DIM));
                ui.label(
                    RichText::new(&ch_name)
                        .size(13.0)
                        .strong()
                        .family(semibold())
                        .color(TEXT),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Refresh
                    let (ref_r, ref_resp) =
                        ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::click());
                    let ref_resp = ref_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Reload stream");
                    ui.painter().rect_filled(
                        ref_r,
                        8.0,
                        if ref_resp.hovered() {
                            SURFACE_BRIGHT
                        } else {
                            CARD
                        },
                    );
                    draw_icon_at(ui.painter(), ref_r.center(), 14.0, Icon::Refresh, TEXT2);
                    if ref_resp.clicked() {
                        if let Some(ch) = self.selected_channel.clone() {
                            self.play_channel(ch, false, false, true, ctx);
                        }
                    }
                });
            });
            return;
        }

        if let Some(site) = self.streaming_site {
            ui.horizontal(|ui| {
                if draw_icon_button(ui, "Back", Icon::ChevronLeft, false, 78.0, 32.0) {
                    self.close_streaming_site(ctx);
                }
                ui.add_space(6.0);
                ui.label(RichText::new("Streaming").size(12.5).color(MUTED));
                ui.label(RichText::new("/").size(12.5).color(DIM));
                ui.label(
                    RichText::new(site.name)
                        .size(13.0)
                        .strong()
                        .family(semibold())
                        .color(TEXT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if draw_icon_button(
                        ui,
                        "Open in browser",
                        Icon::ExternalLink,
                        false,
                        144.0,
                        32.0,
                    ) {
                        let _ = open::that(site.url);
                    }
                    if draw_icon_button(ui, "Restart", Icon::Refresh, false, 92.0, 32.0) {
                        self.embedded_drm.stop();
                    }
                });
            });
            return;
        }

        let (title, subtitle) = match self.active_tab {
            Tab::Home => (
                "Discover",
                "Featured live streams and recently watched channels",
            ),
            Tab::JioTv => (
                "JioTV",
                "Live Indian TV channels with AES-128 & Widevine DRM",
            ),
            Tab::Samsung => (
                "Samsung TV+",
                "Free ad-supported live channels across regions",
            ),
            Tab::Iptv => (
                "Free IPTV",
                "Public channels from iptv-org and your own M3U playlists",
            ),
            Tab::Hd => (
                "HD Channels",
                "High-definition streams across all providers",
            ),
            Tab::Guide => ("TV Guide", "Live & upcoming program schedule"),
            Tab::Streaming => (
                "Streaming",
                "Services you subscribe to, on their own websites",
            ),
            Tab::Favourites => ("Favourites", "Your pinned and starred channels"),
            Tab::Settings => ("Settings", "Account, playback and library"),
            Tab::SignIn => ("Sign in", "JioTV account"),
        };

        let top_w = ui.available_width();
        // Drop secondary items as the bar narrows instead of letting them overlap the title.
        let show_quality = top_w >= 720.0;
        let show_clock = top_w >= 900.0;
        let show_subtitle = top_w >= 640.0;
        let right_w = 40.0
            + if show_quality { 236.0 } else { 0.0 }
            + if show_clock { 100.0 } else { 0.0 }
            + if self.pending_channel.is_some() {
                170.0
            } else {
                0.0
            };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width((top_w - right_w - SP_L).max(120.0));
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .size(fluid(top_w, 500.0, 1200.0, 18.0, 22.0))
                            .extra_letter_spacing(tracking(fluid(top_w, 500.0, 1200.0, 18.0, 22.0)))
                            .strong()
                            .family(semibold())
                            .color(TEXT),
                    )
                    .truncate(),
                );
                if show_subtitle {
                    ui.add(
                        egui::Label::new(RichText::new(subtitle).size(FS_SMALL).color(MUTED))
                            .truncate(),
                    );
                }
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Current Time Pill
                if show_clock {
                    let clock_str = Local::now().format("%-I:%M %P").to_string();
                    ui.allocate_ui_with_layout(
                        egui::vec2(92.0, 30.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            egui::Frame::NONE
                                .fill(CARD)
                                .stroke(egui::Stroke::NONE)
                                .corner_radius(8.0)
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        ui.label(
                                            RichText::new(clock_str)
                                                .size(12.0)
                                                .strong()
                                                .family(semibold())
                                                .color(TEXT),
                                        );
                                        let (cr, _) = ui.allocate_exact_size(
                                            egui::vec2(13.0, 13.0),
                                            egui::Sense::hover(),
                                        );
                                        draw_icon_at(
                                            ui.painter(),
                                            cr.center(),
                                            12.5,
                                            Icon::Clock,
                                            MUTED,
                                        );
                                    });
                                });
                        },
                    );

                    ui.add_space(4.0);
                }

                // Refresh button
                let (ref_r, ref_resp) =
                    ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::click());
                let ref_resp = ref_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Refresh channels");
                ui.painter().rect_filled(
                    ref_r,
                    8.0,
                    if ref_resp.hovered() {
                        SURFACE_BRIGHT
                    } else {
                        CARD
                    },
                );
                draw_icon_at(
                    ui.painter(),
                    ref_r.center(),
                    14.0,
                    Icon::Refresh,
                    if self.loading_jio || self.loading_samsung {
                        PRIMARY
                    } else {
                        TEXT2
                    },
                );
                if ref_resp.clicked() {
                    self.refresh_samsung(ctx);
                    self.refresh_jio(ctx);
                }

                if let Some((_, pending_name)) = &self.pending_channel {
                    ui.add_space(6.0);
                    egui::Frame::NONE
                        .fill(CARD)
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(999.0)
                        .inner_margin(egui::Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Connecting {}…",
                                    truncate_text(pending_name, 18)
                                ))
                                .size(11.5)
                                .color(PRIMARY),
                            );
                        });
                }

                ui.add_space(6.0);

                // Quality Selector Pill (Low | Medium | High | Auto); also in the player controls
                if show_quality {
                    ui.allocate_ui_with_layout(
                        egui::vec2(226.0, 32.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            egui::Frame::NONE
                                .fill(CARD)
                                .stroke(egui::Stroke::NONE)
                                .corner_radius(999.0)
                                .inner_margin(3.0)
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        for q in [
                                            Quality::Low,
                                            Quality::Medium,
                                            Quality::High,
                                            Quality::Auto,
                                        ] {
                                            let active = self.settings.preferred_quality == q;
                                            let btn = egui::Button::new(
                                                RichText::new(q.label())
                                                    .size(11.5)
                                                    .strong()
                                                    .family(semibold())
                                                    .color(if active { INK } else { MUTED }),
                                            )
                                            .fill(if active {
                                                ACCENT
                                            } else {
                                                Color32::TRANSPARENT
                                            })
                                            .stroke(egui::Stroke::NONE)
                                            .corner_radius(999.0)
                                            .min_size(egui::vec2(46.0, 24.0));
                                            if ui.add(btn).clicked() {
                                                self.set_preferred_quality(q, ctx);
                                            }
                                        }
                                    });
                                });
                        },
                    );
                }
            });
        });
    }

    fn set_preferred_quality(&mut self, q: Quality, ctx: &egui::Context) {
        if self.settings.preferred_quality != q {
            self.settings.preferred_quality = q;
            let _ = self.store.save_settings(&self.settings);
            if let Some(ch) = self.selected_channel.clone() {
                if !self.player.current_title.is_empty() {
                    self.replay(ch, false, self.player_open, ctx);
                }
            }
        }
    }

    // ---- Discover (Home) ----
    fn render_home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let now_ms = Utc::now().timestamp_millis();
        let map = self.all_channels_map();

        let hero_ch = self
            .selected_channel
            .clone()
            .or_else(|| {
                self.settings
                    .recent
                    .first()
                    .and_then(|id| map.get(id).cloned())
            })
            .or_else(|| self.jio_channels.first().cloned())
            .or_else(|| self.samsung_channels.first().cloned());

        let mut clicked_play: Option<Channel> = None;
        let mut clicked_fav: Option<String> = None;
        let mut go_tab: Option<Tab> = None;

        egui::ScrollArea::vertical()
            .id_salt("home_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                centered_column(ui, CONTENT_MAX_W, |ui| {
                    ui.add_space(SP_XS);

                    // Empty / loading state
                    let Some(hero) = hero_ch.as_ref() else {
                        let (r, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 260.0),
                            egui::Sense::hover(),
                        );
                        draw_animated_tv_loader(
                            ui.painter(),
                            r.center(),
                            ctx,
                            "Loading channels…",
                            None,
                        );
                        return;
                    };

                    // 1) Hero
                    let (play, fav, guide) = self.render_home_hero(ui, ctx, hero, now_ms);
                    if play {
                        clicked_play = Some(hero.clone());
                    }
                    if fav {
                        clicked_fav = Some(hero.id.clone());
                    }
                    if guide {
                        go_tab = Some(Tab::Guide);
                    }
                    ui.add_space(SP_2XL);

                    // 2) Continue watching
                    let recent_list: Vec<Channel> = self
                        .settings
                        .recent
                        .iter()
                        .filter_map(|id| map.get(id).cloned())
                        .take(12)
                        .collect();
                    if !recent_list.is_empty() {
                        if let Some(ch) = self.render_recent_row(ui, ctx, &recent_list, now_ms) {
                            clicked_play = Some(ch);
                        }
                        ui.add_space(SP_2XL);
                    }

                    // 3) Provider rows
                    let rows: [(Provider, &str, Tab); 3] = [
                        (Provider::JioTv, "JioTV", Tab::JioTv),
                        (Provider::SamsungTvPlus, "Samsung TV+", Tab::Samsung),
                        (Provider::Iptv, "Free IPTV", Tab::Iptv),
                    ];
                    for (prov, title, tab) in rows {
                        let list = match prov {
                            Provider::JioTv => &self.jio_channels,
                            Provider::SamsungTvPlus => &self.samsung_channels,
                            Provider::Iptv => &self.iptv_channels,
                        };
                        if list.is_empty() {
                            continue;
                        }
                        let total = list.len();
                        let top: Vec<Channel> = list.iter().take(16).cloned().collect();
                        let (ch_opt, fav_opt, explore) =
                            self.render_provider_row(ui, ctx, title, total, &top, now_ms);
                        if let Some(id) = fav_opt {
                            clicked_fav = Some(id);
                        }
                        if let Some(ch) = ch_opt {
                            clicked_play = Some(ch);
                        }
                        if explore {
                            go_tab = Some(tab);
                        }
                        ui.add_space(SP_2XL);
                    }
                });
            });

        if let Some(tab) = go_tab {
            self.switch_tab(tab);
        }
        if let Some(id) = clicked_fav {
            self.toggle_favorite(&id);
        }
        if let Some(ch) = clicked_play {
            self.play_channel(ch, false, false, true, ctx);
        }
    }

    /// Cinematic hero panel. Returns (play clicked, favourite clicked, guide clicked).
    fn render_home_hero(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        hero: &Channel,
        now_ms: i64,
    ) -> (bool, bool, bool) {
        if hero.provider == Provider::JioTv
            && !self.epg_cache.contains_key(&hero.id)
            && !self.epg_inflight.contains(&hero.id)
        {
            self.load_channel_epg(hero, 0, ctx);
        }
        let progs = self.epg_cache.get(&hero.id).cloned().unwrap_or_default();
        let cur = progs.iter().find(|p| p.is_live_at(now_ms)).cloned();
        let nxt = cur
            .as_ref()
            .and_then(|c| progs.iter().find(|p| p.start_ms >= c.end_ms).cloned());
        let fmt_t = |ms: i64| {
            Local
                .timestamp_millis_opt(ms)
                .single()
                .map(|dt| dt.format("%-I:%M %P").to_string())
                .unwrap_or_default()
        };

        let w = ui.available_width();
        let narrow = w < 720.0;
        // Height follows the visible page height too, so the rows below stay in view.
        let view_h = ui.clip_rect().height();
        let hero_h = (view_h * 0.42)
            .clamp(if narrow { 280.0 } else { 250.0 }, 340.0)
            .round();
        let corner = R_L + 4.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, hero_h), egui::Sense::hover());
        ui.painter()
            .add(ambient_backdrop_shape(rect, &hero.id, corner));
        ui.painter().rect_stroke(
            rect,
            corner,
            egui::Stroke::new(1.0_f32, BORDER_SUBTLE),
            egui::StrokeKind::Inside,
        );

        let pad_x = fluid(w, 480.0, 1400.0, SP_L + 4.0, SP_2XL + 4.0);
        let content = rect.shrink2(egui::vec2(pad_x, SP_XL + 4.0));
        let art_side = fluid(w, 720.0, 1440.0, 150.0, 212.0).min(content.height());
        let text_rect = if narrow {
            content
        } else {
            egui::Rect::from_min_max(
                content.min,
                egui::pos2(content.right() - art_side - SP_2XL * 1.5, content.bottom()),
            )
        };

        let mut play = false;
        let mut fav = false;
        let mut guide = false;

        // Right: artwork tile
        if !narrow {
            let art_rect = egui::Rect::from_center_size(
                egui::pos2(content.right() - art_side * 0.5, rect.center().y),
                egui::vec2(art_side, art_side),
            );
            let art_resp = ui
                .interact(
                    art_rect,
                    ui.id().with(("hero_art", &hero.id)),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let hovered = art_resp.hovered();
            // Soft layered shadow
            for (i, a) in [(14.0_f32, 18u8), (8.0, 30), (3.0, 46)] {
                ui.painter().rect_filled(
                    art_rect.translate(egui::vec2(0.0, i * 0.6)).expand(i * 0.5),
                    R_L + i * 0.5,
                    Color32::from_black_alpha(a),
                );
            }
            let tex = self.logos.get_or_fetch(&hero.logo_url, ctx);
            paint_square_artwork_tile(ui.painter(), art_rect, hero, tex, R_L, hovered);
            ui.painter()
                .rect_stroke(art_rect, R_L, egui::Stroke::NONE, egui::StrokeKind::Inside);
            if art_resp.clicked() {
                play = true;
            }
        }

        // Left: actions pinned to the bottom of the text column
        let btn_h = 38.0;
        let actions_rect = egui::Rect::from_min_max(
            egui::pos2(text_rect.left(), text_rect.bottom() - btn_h),
            text_rect.max,
        );
        let mut aui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(actions_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        aui.spacing_mut().item_spacing.x = SP_S + 2.0;
        if draw_icon_button(&mut aui, "Watch live", Icon::Play, true, 128.0, btn_h) {
            play = true;
        }
        if draw_icon_button(&mut aui, "Guide", Icon::Calendar, false, 92.0, btn_h) {
            guide = true;
        }
        let is_fav = self.is_favorite(&hero.id);
        let (fr, fresp) = aui.allocate_exact_size(egui::vec2(btn_h, btn_h), egui::Sense::click());
        let fresp = fresp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if is_fav {
                "Remove favourite"
            } else {
                "Add favourite"
            });
        aui.painter().rect_filled(
            fr,
            R_M,
            if fresp.hovered() {
                SURFACE_BRIGHT
            } else {
                SURFACE
            },
        );
        draw_icon_at(
            aui.painter(),
            fr.center(),
            15.0,
            if is_fav {
                Icon::HeartFilled
            } else {
                Icon::Heart
            },
            if is_fav { LIVE_RED } else { TEXT },
        );
        if fresp.clicked() {
            fav = true;
        }

        // Left: info block, clipped above the actions
        let info_rect = egui::Rect::from_min_max(
            text_rect.min,
            egui::pos2(text_rect.right(), actions_rect.top() - SP_L),
        );
        let mut iui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(info_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        iui.set_clip_rect(info_rect.intersect(ui.clip_rect()));
        iui.spacing_mut().item_spacing.y = 0.0;

        iui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SP_S;
            draw_live_badge(ui);
            ui.add(
                egui::Label::new(RichText::new(&hero.name).size(FS_BODY).color(TEXT)).truncate(),
            );
            if let Some(no) = hero.channel_no.filter(|n| *n > 0) {
                ui.label(RichText::new(format!("#{no}")).size(FS_SMALL).color(DIM));
            }
            if hero.provider == Provider::SamsungTvPlus {
                draw_country_flag_badge(ui, &hero.region_or_lang);
            }
            if hero.is_hd {
                draw_hd_badge(ui);
            }
            if hero.is_drm {
                draw_shadcn_badge(ui, "DRM", AMBER);
            }
        });

        iui.add_space(SP_M);
        let big_title = cur.as_ref().map(|p| p.title.as_str()).unwrap_or(&hero.name);
        clamped_label(
            &mut iui,
            big_title,
            fluid(w, 480.0, 1400.0, 22.0, FS_DISPLAY + 2.0),
            Color32::WHITE,
            2,
        );

        iui.add_space(SP_S);
        if let Some(c) = &cur {
            let rem_m = (c.end_ms - now_ms).max(0) / 60_000;
            iui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = SP_S + 2.0;
                ui.label(
                    RichText::new(format!("{} – {}", fmt_t(c.start_ms), fmt_t(c.end_ms)))
                        .size(FS_SMALL)
                        .color(TEXT2),
                );
                draw_progress_bar(ui, 120.0, 4.0, c.progress_at(now_ms), ACCENT);
                ui.label(
                    RichText::new(format!("{rem_m} min left"))
                        .size(FS_SMALL)
                        .color(MUTED),
                );
            });
        } else {
            iui.label(
                RichText::new(provider_subtitle(hero))
                    .size(FS_SMALL)
                    .color(TEXT2),
            );
        }

        if let Some(n) = &nxt {
            iui.add_space(SP_XS + 2.0);
            iui.add(
                egui::Label::new(
                    RichText::new(format!("Up next · {} at {}", n.title, fmt_t(n.start_ms)))
                        .size(FS_SMALL)
                        .color(DIM),
                )
                .truncate(),
            );
        }

        let desc_txt = cur
            .as_ref()
            .map(|p| p.description.trim())
            .filter(|s| !s.is_empty())
            .or_else(|| Some(hero.description.trim()).filter(|s| !s.is_empty()));
        if let Some(desc) = desc_txt {
            iui.add_space(SP_S + 2.0);
            // Only use the lines that actually fit, so text is never cut mid-line.
            let line_h = 18.0;
            let rows = ((iui.available_height() / line_h).floor() as usize).min(2);
            if rows > 0 {
                clamped_label(&mut iui, desc, FS_BODY, TEXT2, rows);
            }
        }

        (play, fav, guide)
    }

    fn render_recent_row(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        items: &[Channel],
        now_ms: i64,
    ) -> Option<Channel> {
        let mut clicked = None;
        section_header(ui, "Continue watching", None, None);

        let card_w = fluid(ui.available_width(), 600.0, 1600.0, 256.0, 320.0);
        let card_h = 84.0;
        let gap = SP_M + 2.0;
        let content_w = items.len() as f32 * (card_w + gap) - gap;

        h_scroll_row(ui, "home_recent_row", content_w, |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for ch in items {
                let cur = self
                    .epg_cache
                    .get(&ch.id)
                    .and_then(|list| list.iter().find(|p| p.is_live_at(now_ms)))
                    .cloned();

                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(card_w, card_h), egui::Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let hovered = resp.hovered();
                let t = focus_amount(ui.ctx(), resp.id, hovered);
                paint_focus_lift(ui.painter(), rect, R_L, t * 0.7);
                ui.painter().rect_filled(rect, R_L, CARD);
                ui.painter()
                    .rect_filled(rect, R_L, Color32::from_white_alpha((22.0 * t) as u8));

                let art_side = card_h - 20.0;
                let art_rect = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 10.0, rect.top() + 10.0),
                    egui::vec2(art_side, art_side),
                );
                let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                paint_square_artwork_tile(ui.painter(), art_rect, ch, tex, R_M, hovered);
                if hovered {
                    ui.painter().circle_filled(
                        art_rect.center(),
                        15.0,
                        Color32::from_rgba_unmultiplied(10, 12, 18, 200),
                    );
                    draw_icon_at(
                        ui.painter(),
                        art_rect.center(),
                        13.0,
                        Icon::Play,
                        Color32::WHITE,
                    );
                }

                let body_rect = egui::Rect::from_min_max(
                    egui::pos2(art_rect.right() + SP_M, rect.top() + 13.0),
                    egui::pos2(rect.right() - SP_M - 2.0, rect.bottom() - 12.0),
                );
                let mut bui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(body_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                bui.set_clip_rect(body_rect.intersect(ui.clip_rect()));
                bui.spacing_mut().item_spacing.y = 5.0;
                bui.horizontal(|ui| {
                    ui.set_max_width(body_rect.width());
                    if let Some(c) = &cur {
                        let rem = (c.end_ms - now_ms).max(0) / 60_000;
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("{rem}m left")).size(11.0).color(DIM));
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&ch.name).size(FS_SMALL).color(TEXT2),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        });
                    } else {
                        ui.add(
                            egui::Label::new(RichText::new(&ch.name).size(FS_SMALL).color(TEXT2))
                                .truncate(),
                        );
                    }
                });
                let show_txt = cur.as_ref().map(|p| p.title.as_str()).unwrap_or(&ch.name);
                bui.add(
                    egui::Label::new(
                        RichText::new(show_txt)
                            .size(FS_BODY + 0.5)
                            .strong()
                            .family(semibold())
                            .color(TEXT),
                    )
                    .truncate(),
                );
                if let Some(c) = &cur {
                    bui.add_space(2.0);
                    draw_progress_bar(
                        &mut bui,
                        body_rect.width(),
                        3.0,
                        c.progress_at(now_ms),
                        ACCENT,
                    );
                } else {
                    bui.add(
                        egui::Label::new(
                            RichText::new(provider_subtitle(ch)).size(11.5).color(DIM),
                        )
                        .truncate(),
                    );
                }

                if resp.clicked() {
                    clicked = Some(ch.clone());
                }
            }
        });
        clicked
    }

    /// One provider section: header with "See all" + a horizontally scrolling row of cards.
    /// Returns (play, favourite toggle, see-all clicked).
    fn render_provider_row(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        title: &str,
        total_count: usize,
        items: &[Channel],
        now_ms: i64,
    ) -> (Option<Channel>, Option<String>, bool) {
        let mut clicked_play = None;
        let mut clicked_fav = None;

        let explore = section_header(
            ui,
            title,
            Some(&format!("{total_count} channels")),
            Some("See all"),
        );

        let card_w = fluid(ui.available_width(), 600.0, 1600.0, 138.0, 188.0);
        let gap = fluid(ui.available_width(), 600.0, 1600.0, SP_M, SP_L + 2.0);
        let content_w = items.len() as f32 * (card_w + gap) - gap;
        h_scroll_row(ui, &format!("home_row_{title}"), content_w, |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for ch in items {
                let is_fav = self.is_favorite(&ch.id);
                let cur_title = self
                    .epg_cache
                    .get(&ch.id)
                    .and_then(|list| list.iter().find(|p| p.is_live_at(now_ms)))
                    .map(|p| p.title.as_str());
                let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                let (play, fav) =
                    draw_square_channel_card(ui, ch, tex, card_w, is_fav, cur_title, false, false);
                if play {
                    clicked_play = Some(ch.clone());
                }
                if fav {
                    clicked_fav = Some(ch.id.clone());
                }
            }
        });
        (clicked_play, clicked_fav, explore)
    }

    /// Free IPTV tab with nothing loaded: say why and point at Settings → Sources.
    fn render_iptv_empty(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        let enabled =
            self.settings.iptv_enabled || self.settings.custom_playlists.iter().any(|p| p.enabled);
        ui.add_space(SP_2XL * 2.0);
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = SP_S;
            let (r, _) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 28.0, with_alpha(ACCENT, 0.16));
            draw_icon_at(ui.painter(), r.center(), 22.0, Icon::Bolt, PRIMARY);
            let (title, hint) = if self.loading_iptv {
                ("Loading free channels…", "The first load downloads the iptv-org catalogue (about 20 MB). After that it's cached for a day.")
            } else if enabled {
                ("No channels found", "Check the countries and playlists in Settings → Sources, or refresh the list.")
            } else {
                ("Free IPTV is off", "Turn on the iptv-org catalogue or add your own M3U playlist in Settings → Sources.")
            };
            ui.label(
                RichText::new(title)
                    .size(FS_TITLE)
                    .extra_letter_spacing(tracking(FS_TITLE))
                    .strong()
                    .family(bold())
                    .color(TEXT),
            );
            ui.add(egui::Label::new(RichText::new(hint).size(FS_BODY).color(DIM)).wrap());
            ui.add_space(SP_S);
            if !self.loading_iptv {
                let btn = egui::Button::new(RichText::new("Open Settings → Sources").strong().family(semibold()).color(INK))
                    .fill(ACCENT)
                    .corner_radius(R_M)
                    .min_size(egui::vec2(0.0, 36.0));
                if ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.switch_tab(Tab::Settings);
                    self.settings_section = SettingsSection::Sources;
                }
            } else {
                ui.spinner();
            }
        });
    }

    // ---- Channels Directory (Split View + Preview Details Card) ----
    fn render_channels_split(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.active_tab == Tab::JioTv && !self.creds.is_logged_in() {
            if render_sign_in_banner(ui) {
                self.switch_tab(Tab::SignIn);
            }
            ui.add_space(SP_M);
        }

        let pool: Vec<Channel> = match self.active_tab {
            Tab::JioTv => self.jio_channels.clone(),
            Tab::Samsung => self.samsung_channels.clone(),
            Tab::Iptv => self
                .iptv_channels
                .iter()
                .filter(|c| self.show_offline || !self.dead_streams.contains(&c.id))
                .cloned()
                .collect(),
            Tab::Hd => self
                .all_channels()
                .into_iter()
                .filter(|c| c.is_hd)
                .collect(),
            _ => Vec::new(),
        };

        // Two independent filters that combine: region/language AND category/genre.
        let (cat_word, reg_word) = match self.active_tab {
            Tab::Samsung => ("category", "region"),
            Tab::Iptv => ("category", "country / playlist"),
            Tab::Hd => ("category", "region / language"),
            _ => ("genre", "language"),
        };
        let norm = |s: &str| {
            let t = s.trim();
            if t.is_empty() {
                "Other".to_string()
            } else {
                t.to_string()
            }
        };

        // Regions over the whole pool
        let mut region_counts: BTreeMap<String, usize> = BTreeMap::new();
        for ch in &pool {
            *region_counts.entry(norm(&ch.region_or_lang)).or_insert(0) += 1;
        }
        let mut region_items: Vec<(String, usize)> = region_counts.into_iter().collect();
        region_items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        if self.selected_region != "All"
            && !region_items.iter().any(|(r, _)| *r == self.selected_region)
        {
            self.selected_region = "All".to_string();
        }

        // Categories within the selected region (so counts match what you'll see)
        let in_region: Vec<&Channel> = pool
            .iter()
            .filter(|ch| {
                self.selected_region == "All" || norm(&ch.region_or_lang) == self.selected_region
            })
            .collect();
        let mut cat_counts: BTreeMap<String, usize> = BTreeMap::new();
        for ch in &in_region {
            *cat_counts.entry(norm(&ch.group)).or_insert(0) += 1;
        }
        let mut cat_items: Vec<(String, usize)> = cat_counts.into_iter().collect();
        cat_items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        if self.selected_category != "All"
            && !cat_items.iter().any(|(c, _)| *c == self.selected_category)
        {
            self.selected_category = "All".to_string();
        }

        let q = self.inline_filter.trim().to_ascii_lowercase();
        let filtered: Vec<Channel> = in_region
            .iter()
            .filter(|ch| {
                if self.selected_category != "All" && norm(&ch.group) != self.selected_category {
                    return false;
                }
                if !q.is_empty()
                    && !ch.name.to_ascii_lowercase().contains(&q)
                    && !ch.group.to_ascii_lowercase().contains(&q)
                    && !ch.region_or_lang.to_ascii_lowercase().contains(&q)
                    && !region_display_name(&self.samsung_regions, &ch.region_or_lang)
                        .to_ascii_lowercase()
                        .contains(&q)
                {
                    return false;
                }
                true
            })
            .map(|c| (*c).clone())
            .collect();

        // With "All" categories, group the list under category headings (largest first).
        let grouped = self.selected_category == "All" && cat_items.len() > 1;
        let mut entries: Vec<ListEntry> = Vec::new();
        if grouped {
            for (cat, _) in &cat_items {
                let idxs: Vec<usize> = filtered
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| norm(&c.group) == *cat)
                    .map(|(i, _)| i)
                    .collect();
                if idxs.is_empty() {
                    continue;
                }
                entries.push(ListEntry::Header(cat.clone(), idxs.len()));
                entries.extend(idxs.into_iter().map(ListEntry::Channel));
            }
        } else {
            entries.extend((0..filtered.len()).map(ListEntry::Channel));
        }

        let now_ms = Utc::now().timestamp_millis();
        let total_w = ui.available_width();
        let avail_h = ui.available_height();
        // The details panel only appears when there is room for both columns.
        let show_preview = total_w >= 820.0;
        let col_gap = SP_XL - 4.0;
        let right_w = if show_preview {
            fluid(total_w, 820.0, 1600.0, 300.0, 440.0)
        } else {
            0.0
        };
        let left_w = if show_preview {
            total_w - right_w - col_gap
        } else {
            total_w
        };

        let mut next_selected: Option<Channel> = None;
        let mut next_play: Option<(Channel, bool, bool)> = None;
        let mut next_fav: Option<String> = None;
        let mut list_epg_reqs: Vec<Channel> = Vec::new();

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;

            // ---- Left: toolbar, category chips, channel list ----
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(SP_S, SP_S);
                ui.set_width(left_w);

                // Toolbar: region/language dropdown, result count, search
                let flags = matches!(self.active_tab, Tab::Samsung | Tab::Hd | Tab::Iptv);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = SP_M;
                    if let Some(r) =
                        self.draw_region_dropdown(ui, reg_word, &region_items, pool.len(), flags)
                    {
                        self.selected_region = r;
                    }
                    if left_w >= 640.0 {
                        ui.label(
                            RichText::new(format!("{} of {} channels", filtered.len(), pool.len()))
                                .size(FS_SMALL)
                                .color(DIM),
                        );
                    }
                    if self.active_tab == Tab::Iptv && !self.dead_streams.is_empty() {
                        let label = if self.show_offline {
                            "Hide offline".to_string()
                        } else {
                            format!("Show {} offline", self.dead_streams.len())
                        };
                        let resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(label)
                                        .size(FS_SMALL)
                                        .strong()
                                        .family(semibold())
                                        .color(PRIMARY),
                                )
                                .sense(egui::Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Streams that failed to play this session");
                        if resp.clicked() {
                            self.show_offline = !self.show_offline;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(grid) = draw_view_toggle(ui, self.settings.channel_grid) {
                            self.settings.channel_grid = grid;
                            let _ = self.store.save_settings(&self.settings);
                        }
                        let search_w = ui.available_width().clamp(150.0, 300.0);
                        draw_search_field(ui, &mut self.inline_filter, "Filter channels", search_w);
                    });
                });

                ui.add_space(SP_XS);

                // Category chips (counts within the selected region)
                h_scroll_row(ui, "cat_chips_scroll", 0.0, |ui| {
                    ui.spacing_mut().item_spacing.x = SP_S;
                    let all_label = format!("All {cat_word}s");
                    if draw_filter_chip(
                        ui,
                        &all_label,
                        Some(in_region.len()),
                        None,
                        self.selected_category == "All",
                    ) {
                        self.selected_category = "All".to_string();
                    }
                    for (name, cnt) in &cat_items {
                        if draw_filter_chip(
                            ui,
                            name,
                            Some(*cnt),
                            None,
                            self.selected_category == *name,
                        ) {
                            self.selected_category = name.clone();
                        }
                    }
                });

                let list_h = (ui.available_height() - 4.0).max(240.0);
                if filtered.is_empty() {
                    let loading = self.loading_jio || self.loading_samsung;
                    let (r, _) = ui.allocate_exact_size(
                        egui::vec2(left_w, list_h.min(320.0)),
                        egui::Sense::hover(),
                    );
                    if loading {
                        draw_animated_tv_loader(
                            ui.painter(),
                            r.center(),
                            ctx,
                            "Loading channels…",
                            None,
                        );
                    } else {
                        draw_empty_state(
                            ui.painter(),
                            r.center(),
                            Icon::Search,
                            "No channels match",
                            "Try another filter or clear the search.",
                        );
                    }
                } else if self.settings.channel_grid {
                    let act = self.render_channel_grid(
                        ui,
                        ctx,
                        &filtered,
                        &entries,
                        list_h,
                        now_ms,
                        show_preview,
                        &mut list_epg_reqs,
                    );
                    match act {
                        RowAction::None => {}
                        RowAction::Select => next_selected = self.grid_hit.take(),
                        RowAction::Play => {
                            next_play = self.grid_hit.take().map(|c| (c, false, false))
                        }
                        RowAction::ToggleFav => next_fav = self.grid_hit.take().map(|c| c.id),
                    }
                } else {
                    let row_h = if left_w < 520.0 { 60.0 } else { 68.0 };
                    let header_h = 40.0;
                    let gap = SP_S;
                    // Pre-compute each entry's offset so only visible ones are drawn.
                    let mut offsets: Vec<f32> = Vec::with_capacity(entries.len());
                    let mut y = 0.0_f32;
                    for e in &entries {
                        offsets.push(y);
                        y += match e {
                            ListEntry::Header(..) => header_h,
                            ListEntry::Channel(_) => row_h + gap,
                        };
                    }
                    let total_h = y;
                    egui::ScrollArea::vertical()
                        .id_salt(("shadcn_channel_rows", self.active_tab as u8))
                        .max_height(list_h)
                        .auto_shrink([false, false])
                        .show_viewport(ui, |ui, viewport| {
                            ui.set_height(total_h);
                            // Measured inside the scroll area so rows never run under the scrollbar.
                            let row_w = ui.available_width() - 2.0;
                            let origin = ui.min_rect().min;
                            let first =
                                offsets.partition_point(|o| *o + row_h + gap < viewport.top());
                            for i in first..entries.len() {
                                let top = offsets[i];
                                if top > viewport.bottom() {
                                    break;
                                }
                                match &entries[i] {
                                    ListEntry::Header(name, count) => {
                                        let r = egui::Rect::from_min_size(
                                            origin + egui::vec2(0.0, top),
                                            egui::vec2(row_w, header_h),
                                        );
                                        paint_list_header(ui.painter(), r, name, *count);
                                    }
                                    ListEntry::Channel(idx) => {
                                        let ch = &filtered[*idx];
                                        if ch.provider == Provider::JioTv
                                            && !self.epg_cache.contains_key(&ch.id)
                                            && !self.epg_inflight.contains(&ch.id)
                                            && list_epg_reqs.len() < 6
                                        {
                                            list_epg_reqs.push(ch.clone());
                                        }
                                        let r = egui::Rect::from_min_size(
                                            origin + egui::vec2(0.0, top),
                                            egui::vec2(row_w, row_h),
                                        );
                                        let mut rui = ui.new_child(
                                            egui::UiBuilder::new()
                                                .id_salt(("ch_row", &ch.id))
                                                .max_rect(r)
                                                .layout(egui::Layout::top_down(egui::Align::Min)),
                                        );
                                        let is_sel = self
                                            .selected_channel
                                            .as_ref()
                                            .map(|s| s.id == ch.id)
                                            .unwrap_or(false);
                                        let cur = self
                                            .epg_cache
                                            .get(&ch.id)
                                            .and_then(|l| l.iter().find(|p| p.is_live_at(now_ms)))
                                            .cloned();
                                        let is_fav = self.is_favorite(&ch.id);
                                        let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                                        let act = draw_channel_row(
                                            &mut rui,
                                            ch,
                                            tex,
                                            egui::vec2(row_w, row_h),
                                            is_sel,
                                            is_fav,
                                            cur.as_ref(),
                                            now_ms,
                                            !grouped,
                                        );
                                        match act {
                                            RowAction::None => {}
                                            RowAction::Select => next_selected = Some(ch.clone()),
                                            RowAction::Play => {
                                                next_play = Some((ch.clone(), false, false))
                                            }
                                            RowAction::ToggleFav => next_fav = Some(ch.id.clone()),
                                        }
                                    }
                                }
                            }

                            // Pin the current section's heading to the top while scrolling through it.
                            if grouped && viewport.top() > 0.0 {
                                let cur_hdr = (0..entries.len())
                                    .take_while(|i| offsets[*i] <= viewport.top())
                                    .filter(|i| matches!(entries[*i], ListEntry::Header(..)))
                                    .last();
                                if let Some(hi) = cur_hdr {
                                    if let ListEntry::Header(name, count) = &entries[hi] {
                                        let next_hdr_top = (hi + 1..entries.len())
                                            .find(|i| matches!(entries[*i], ListEntry::Header(..)))
                                            .map(|i| offsets[i])
                                            .unwrap_or(f32::INFINITY);
                                        let pin_top = viewport.top().min(next_hdr_top - header_h);
                                        let r = egui::Rect::from_min_size(
                                            origin + egui::vec2(0.0, pin_top),
                                            egui::vec2(row_w, header_h),
                                        );
                                        // Registered last, so it sits on top and rows underneath don't get its clicks.
                                        let _ = ui.interact(
                                            r,
                                            ui.id().with("pinned_cat_header"),
                                            egui::Sense::click(),
                                        );
                                        ui.painter().rect_filled(r, 0.0, BG);
                                        paint_list_header(ui.painter(), r, name, *count);
                                    }
                                }
                            }
                        });
                }
            });

            if !show_preview {
                return;
            }
            ui.add_space(col_gap);

            // ---- Right: details panel ----
            let preview_ch = self
                .selected_channel
                .clone()
                .or_else(|| filtered.first().cloned());
            let (panel_rect, _) = ui.allocate_exact_size(
                egui::vec2(right_w, avail_h.max(320.0)),
                egui::Sense::hover(),
            );
            let panel_r = R_L + 2.0;
            paint_glass(ui.painter(), panel_rect, panel_r, CARD, false);
            let mut pui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(panel_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            pui.set_clip_rect(panel_rect.intersect(ui.clip_rect()));

            let Some(ch) = preview_ch else {
                draw_empty_state(
                    pui.painter(),
                    panel_rect.center(),
                    Icon::Tv,
                    "Select a channel",
                    "Details and the schedule appear here.",
                );
                return;
            };
            let act = self.render_channel_details(
                &mut pui,
                ctx,
                &ch,
                right_w,
                panel_rect.height(),
                now_ms,
            );
            match act {
                DetailAction::None => {}
                DetailAction::Play => next_play = Some((ch.clone(), false, false)),
                DetailAction::PlayDrm => next_play = Some((ch.clone(), true, false)),
                DetailAction::Guide => self.switch_tab(Tab::Guide),
                DetailAction::ToggleFav => next_fav = Some(ch.id.clone()),
                DetailAction::ToggleReminder(prog) => self.toggle_reminder(&ch, &prog),
            }
        });

        for ch in list_epg_reqs {
            self.load_channel_epg(&ch, 0, ctx);
        }
        if let Some(id) = next_fav {
            self.toggle_favorite(&id);
        }
        if let Some(ch) = next_selected {
            self.select_channel(&ch, ctx);
        }
        if let Some((ch, force_drm, force_hls)) = next_play {
            self.play_channel(ch, force_drm, force_hls, true, ctx);
        }
    }

    /// Channel cards in a grid, grouped under category headings like the list. Only visible rows
    /// are drawn. The channel acted on is left in `self.grid_hit`.
    #[allow(clippy::too_many_arguments)]
    fn render_channel_grid(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        filtered: &[Channel],
        entries: &[ListEntry],
        list_h: f32,
        now_ms: i64,
        click_selects: bool,
        epg_reqs: &mut Vec<Channel>,
    ) -> RowAction {
        enum GridRow {
            Header(String, usize),
            Cards(Vec<usize>),
        }
        let header_h = 40.0;
        let gap = SP_M;
        let mut action = RowAction::None;
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("channel_grid", self.active_tab as u8))
            .max_height(list_h)
            .auto_shrink([false, false]);
        // Width inside the scroll area (minus the scrollbar) decides the columns.
        let inner_w = ui.available_width() - ui.spacing().scroll.allocated_width() - 2.0;
        let target = if inner_w < 560.0 { 140.0 } else { 168.0 };
        let cols = (((inner_w + gap) / (target + gap)).floor() as usize).max(2);
        let card_w = ((inner_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
        let card_h = card_w.max(96.0) + SP_S + 2.0 + 44.0;

        let mut rows: Vec<GridRow> = Vec::new();
        let mut pending: Vec<usize> = Vec::new();
        for e in entries {
            match e {
                ListEntry::Header(name, n) => {
                    if !pending.is_empty() {
                        rows.push(GridRow::Cards(std::mem::take(&mut pending)));
                    }
                    rows.push(GridRow::Header(name.clone(), *n));
                }
                ListEntry::Channel(i) => {
                    pending.push(*i);
                    if pending.len() == cols {
                        rows.push(GridRow::Cards(std::mem::take(&mut pending)));
                    }
                }
            }
        }
        if !pending.is_empty() {
            rows.push(GridRow::Cards(pending));
        }
        let mut offsets = Vec::with_capacity(rows.len());
        let mut y = 0.0_f32;
        for r in &rows {
            offsets.push(y);
            y += match r {
                GridRow::Header(..) => header_h,
                GridRow::Cards(_) => card_h + gap,
            };
        }
        let total_h = y;

        scroll.show_viewport(ui, |ui, viewport| {
            ui.set_height(total_h);
            let row_w = ui.available_width() - 2.0;
            let origin = ui.min_rect().min;
            let first = offsets.partition_point(|o| *o + card_h + gap < viewport.top());
            for ri in first..rows.len() {
                let top = offsets[ri];
                if top > viewport.bottom() {
                    break;
                }
                match &rows[ri] {
                    GridRow::Header(name, count) => {
                        let r = egui::Rect::from_min_size(
                            origin + egui::vec2(0.0, top),
                            egui::vec2(row_w, header_h),
                        );
                        paint_list_header(ui.painter(), r, name, *count);
                    }
                    GridRow::Cards(idxs) => {
                        for (col, idx) in idxs.iter().enumerate() {
                            let ch = &filtered[*idx];
                            if ch.provider == Provider::JioTv
                                && !self.epg_cache.contains_key(&ch.id)
                                && !self.epg_inflight.contains(&ch.id)
                                && epg_reqs.len() < 6
                            {
                                epg_reqs.push(ch.clone());
                            }
                            let r = egui::Rect::from_min_size(
                                origin + egui::vec2(col as f32 * (card_w + gap), top),
                                egui::vec2(card_w, card_h),
                            );
                            let mut cui = ui.new_child(
                                egui::UiBuilder::new()
                                    .id_salt(("ch_card", &ch.id))
                                    .max_rect(r)
                                    .layout(egui::Layout::top_down(egui::Align::Min)),
                            );
                            let show = self
                                .epg_cache
                                .get(&ch.id)
                                .and_then(|l| l.iter().find(|p| p.is_live_at(now_ms)))
                                .map(|p| p.title.clone());
                            let is_fav = self.is_favorite(&ch.id);
                            let is_sel = self
                                .selected_channel
                                .as_ref()
                                .is_some_and(|s| s.id == ch.id);
                            let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                            let (clicked, fav) = draw_square_channel_card(
                                &mut cui,
                                ch,
                                tex,
                                card_w,
                                is_fav,
                                show.as_deref(),
                                false,
                                is_sel && click_selects,
                            );
                            let art = egui::Rect::from_min_size(
                                r.min,
                                egui::vec2(card_w.max(96.0), card_w.max(96.0)),
                            );
                            if fav {
                                action = RowAction::ToggleFav;
                                self.grid_hit = Some(ch.clone());
                            } else if clicked {
                                // The play orb (bottom-right) always plays; elsewhere a click selects
                                // when the details panel is showing, and plays when it isn't.
                                let orb = egui::pos2(art.right() - 22.0, art.bottom() - 22.0);
                                let on_orb = ui
                                    .input(|i| i.pointer.interact_pos())
                                    .is_some_and(|p| p.distance(orb) <= 17.0);
                                let double = ui.input(|i| {
                                    i.pointer
                                        .button_double_clicked(egui::PointerButton::Primary)
                                });
                                action = if on_orb || double || !click_selects {
                                    RowAction::Play
                                } else {
                                    RowAction::Select
                                };
                                self.grid_hit = Some(ch.clone());
                            }
                        }
                    }
                }
            }
        });
        action
    }

    /// Region / language picker shown as a dropdown button. Returns the newly picked key.
    fn draw_region_dropdown(
        &self,
        ui: &mut egui::Ui,
        word: &str,
        items: &[(String, usize)],
        total: usize,
        flags: bool,
    ) -> Option<String> {
        let all_label = match word {
            "region" => "All regions",
            "language" => "All languages",
            _ => "All regions & languages",
        };
        let sel = self.selected_region.clone();
        let name_of = |code: &str| {
            if flags {
                region_display_name(&self.samsung_regions, code)
            } else {
                code.to_string()
            }
        };
        let display = if sel == "All" {
            all_label.to_string()
        } else {
            name_of(&sel)
        };
        let show_flag = flags && sel != "All";

        let h = 34.0;
        let w = fluid(ui.available_width(), 360.0, 900.0, 150.0, 230.0);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("Filter by {word}"));
        let open_id = ui.make_persistent_id(("region_dd", word));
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
        p.rect_stroke(rect, R_M, egui::Stroke::NONE, egui::StrokeKind::Inside);
        let mut x = rect.left() + SP_M;
        if show_flag {
            let fr = egui::Rect::from_min_size(
                egui::pos2(x, rect.center().y - 7.0),
                egui::vec2(20.0, 14.0),
            );
            draw_country_flag_icon(p, fr, &sel);
            x += 28.0;
        }
        let text_w = rect.right() - 30.0 - x;
        let g = fit_galley(p, &display, FS_SMALL + 0.5, TEXT, text_w);
        p.galley(egui::pos2(x, rect.center().y - g.size().y * 0.5), g, TEXT);
        draw_icon_at(
            p,
            egui::pos2(rect.right() - 16.0, rect.center().y),
            12.0,
            Icon::ChevronDown,
            TEXT2,
        );

        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(open_id));
        }
        let mut picked: Option<String> = None;
        egui::popup_below_widget(
            ui,
            open_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(rect.width().max(250.0));
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        if dropdown_item(ui, None, all_label, total, sel == "All") {
                            picked = Some("All".to_string());
                        }
                        for (code, cnt) in items {
                            let flag = flags.then_some(code.as_str());
                            if dropdown_item(ui, flag, &name_of(code), *cnt, sel == *code) {
                                picked = Some(code.clone());
                            }
                        }
                    });
            },
        );
        picked
    }

    /// Right-hand details panel of the channel directory.
    fn render_channel_details(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        ch: &Channel,
        panel_w: f32,
        panel_h: f32,
        now_ms: i64,
    ) -> DetailAction {
        if ch.provider == Provider::JioTv
            && !self.epg_cache.contains_key(&ch.id)
            && !self.epg_inflight.contains(&ch.id)
        {
            self.load_channel_epg(ch, 0, ctx);
        }
        let progs = self.epg_cache.get(&ch.id).cloned().unwrap_or_default();
        let cur = progs.iter().find(|p| p.is_live_at(now_ms)).cloned();
        let upcoming = collect_upcoming_programs(&self.epg_cache, &ch.id, now_ms, 5);
        if ch.provider == Provider::JioTv && upcoming.len() < 3 {
            self.load_channel_epg(ch, 1, ctx);
        }
        let mut action = DetailAction::None;

        // Header: backdrop, artwork, badges, name
        let pad = SP_XL - 4.0;
        let art_side = 104.0_f32;
        let hdr_h = art_side + pad * 2.0;
        let (hdr_rect, hdr_resp) =
            ui.allocate_exact_size(egui::vec2(panel_w, hdr_h), egui::Sense::click());
        let hdr_resp = hdr_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Play channel");
        let hovered = hdr_resp.hovered();
        // The channel's own colours glow softly behind its artwork, inside the panel (no inner
        // card, no edges): the glow fades out well before the panel's rounded corners.
        let palette = self.logos.palette(&ch.logo_url).unwrap_or(DEFAULT_WASH);
        let stage = hdr_rect;
        // Trimmed to the panel's rounded corners (the panel's own rect is the clip rect here).
        let panel_outer = ui.clip_rect();
        paint_glow_field(
            ui.painter(),
            egui::Rect::from_min_max(
                hdr_rect.min,
                egui::pos2(hdr_rect.right(), hdr_rect.bottom() + hdr_h * 0.4),
            ),
            panel_outer,
            R_L + 2.0,
            &[
                (
                    egui::pos2(hdr_rect.left() + pad + art_side * 0.9, hdr_rect.center().y),
                    egui::vec2(panel_w * 0.62, hdr_h * 0.85),
                    palette[0],
                    0.34,
                ),
                (
                    egui::pos2(
                        hdr_rect.right() - panel_w * 0.3,
                        hdr_rect.top() + hdr_h * 0.45,
                    ),
                    egui::vec2(panel_w * 0.4, hdr_h * 0.6),
                    palette[1],
                    0.18,
                ),
            ],
        );

        let art_rect = egui::Rect::from_min_size(
            egui::pos2(stage.left() + pad, stage.top() + pad),
            egui::vec2(art_side, art_side),
        );
        for (i, a) in [(10.0_f32, 24u8), (4.0, 44)] {
            ui.painter().rect_filled(
                art_rect.translate(egui::vec2(0.0, i * 0.6)).expand(i * 0.5),
                R_L + i * 0.5,
                Color32::from_black_alpha(a),
            );
        }
        let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
        paint_square_artwork_tile(ui.painter(), art_rect, ch, tex, R_L, hovered);
        ui.painter()
            .rect_stroke(art_rect, R_L, egui::Stroke::NONE, egui::StrokeKind::Inside);
        if hovered {
            ui.painter().circle_filled(art_rect.center(), 20.0, ACCENT);
            draw_icon_at(ui.painter(), art_rect.center(), 17.0, Icon::Play, INK);
        }

        let meta_rect = egui::Rect::from_min_max(
            egui::pos2(art_rect.right() + SP_L, art_rect.top() + 4.0),
            egui::pos2(stage.right() - pad, art_rect.bottom()),
        );
        let mut mui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(meta_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        mui.spacing_mut().item_spacing.y = SP_S - 2.0;
        mui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            draw_live_badge(ui);
            if ch.provider == Provider::SamsungTvPlus {
                draw_country_flag_badge(ui, &ch.region_or_lang);
            }
            if ch.is_hd {
                draw_hd_badge(ui);
            }
            if ch.is_drm {
                draw_shadcn_badge(ui, "DRM", AMBER);
            }
        });
        clamped_label_family(&mut mui, &ch.name, 20.0, TEXT, 2, bold());
        mui.add(
            egui::Label::new(
                RichText::new(provider_subtitle(ch))
                    .size(FS_SMALL)
                    .color(TEXT2),
            )
            .truncate(),
        );
        if hdr_resp.clicked() {
            action = DetailAction::Play;
        }

        // Body (leave room for the scrollbar so right-aligned text isn't clipped)
        let scrollbar_w =
            ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_outer_margin + 4.0;
        let inner_w = (panel_w - pad * 2.0 - scrollbar_w).max(180.0);
        egui::ScrollArea::vertical()
            .id_salt("preview_details_scroll")
            .max_height((panel_h - hdr_h).max(120.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: pad as i8,
                        right: pad as i8,
                        top: 2,
                        bottom: pad as i8,
                    })
                    .show(ui, |ui| {
                        ui.set_width(inner_w);
                        ui.spacing_mut().item_spacing.y = SP_S;

                        // Actions
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = SP_S;
                            let extra = if ch.is_drm { 2.0 } else { 1.0 };
                            let watch_w =
                                (inner_w - 92.0 - SP_S * (extra + 1.0) - 38.0 * extra).max(96.0);
                            if draw_icon_button(ui, "Watch live", Icon::Play, true, watch_w, 38.0) {
                                action = DetailAction::Play;
                            }
                            if draw_icon_button(ui, "Guide", Icon::Calendar, false, 92.0, 38.0) {
                                action = DetailAction::Guide;
                            }
                            let is_fav = self.is_favorite(&ch.id);
                            if draw_icon_only_btn_tip(
                                ui,
                                if is_fav {
                                    Icon::HeartFilled
                                } else {
                                    Icon::Heart
                                },
                                38.0,
                                if is_fav {
                                    "Remove from Favourites"
                                } else {
                                    "Add to Favourites"
                                },
                            ) {
                                action = DetailAction::ToggleFav;
                            }
                            if ch.is_drm
                                && draw_icon_only_btn_tip(
                                    ui,
                                    Icon::Lock,
                                    38.0,
                                    "Play in protected player",
                                )
                            {
                                action = DetailAction::PlayDrm;
                            }
                        });

                        ui.add_space(SP_M);

                        // On now
                        overline(ui, "On Now");
                        if let Some(p) = &cur {
                            clamped_label_family(ui, &p.title, FS_TITLE - 1.0, TEXT, 2, semibold());
                            let rem = (p.end_ms - now_ms).max(0) / 60_000;
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format_time_range(p.start_ms, p.end_ms))
                                        .size(FS_SMALL)
                                        .color(TEXT2),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!("{rem} min left"))
                                                .size(FS_SMALL)
                                                .color(DIM),
                                        );
                                    },
                                );
                            });
                            draw_progress_bar(ui, inner_w, 4.0, p.progress_at(now_ms), ACCENT);
                        } else {
                            ui.label(
                                RichText::new("No schedule information for this channel.")
                                    .size(FS_BODY)
                                    .color(DIM),
                            );
                        }

                        // About
                        let prog_desc = cur
                            .as_ref()
                            .map(|p| p.description.trim())
                            .filter(|s| !s.is_empty());
                        let ch_desc = Some(ch.description.trim()).filter(|s| !s.is_empty());
                        if prog_desc.is_some() || ch_desc.is_some() {
                            ui.add_space(SP_M);
                            overline(
                                ui,
                                if prog_desc.is_some() {
                                    "About This Program"
                                } else {
                                    "About the Channel"
                                },
                            );
                            if let Some(pd) = prog_desc {
                                ui.add(
                                    egui::Label::new(RichText::new(pd).size(FS_BODY).color(TEXT2))
                                        .wrap(),
                                );
                            }
                            if let Some(cd) = ch_desc {
                                if prog_desc != Some(cd) {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(cd).size(FS_SMALL).color(DIM),
                                        )
                                        .wrap(),
                                    );
                                }
                            }
                        }

                        // Up next: compact timeline
                        let next: Vec<_> =
                            upcoming.iter().filter(|p| !p.is_live_at(now_ms)).collect();
                        if !next.is_empty() {
                            ui.add_space(SP_M);
                            overline(ui, "Up Next");
                            for (i, gp) in next.iter().enumerate() {
                                if i > 0 {
                                    let (r, _) = ui.allocate_exact_size(
                                        egui::vec2(inner_w, 1.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(r, 0.0, DIVIDER);
                                }
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = SP_M;
                                    let start = Local
                                        .timestamp_millis_opt(gp.start_ms)
                                        .single()
                                        .map(|dt| dt.format("%-I:%M %P").to_string())
                                        .unwrap_or_default();
                                    let (tr, _) = ui.allocate_exact_size(
                                        egui::vec2(64.0, 18.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().text(
                                        tr.left_center(),
                                        egui::Align2::LEFT_CENTER,
                                        start,
                                        egui::FontId::proportional(FS_SMALL),
                                        DIM,
                                    );
                                    let set = self.has_reminder(&ch.id, gp.start_ms);
                                    let text_w = (inner_w - 64.0 - 24.0 - SP_M * 2.0).max(80.0);
                                    ui.vertical(|ui| {
                                        ui.set_width(text_w);
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        clamped_label(ui, &gp.title, FS_BODY, TEXT, 2);
                                        if !gp.description.trim().is_empty() {
                                            clamped_label(
                                                ui,
                                                gp.description.trim(),
                                                FS_SMALL,
                                                DIM,
                                                2,
                                            );
                                        }
                                    });
                                    if draw_bell_toggle(ui, set) {
                                        action = DetailAction::ToggleReminder((*gp).clone());
                                    }
                                });
                            }
                        }
                    });
            });
        action
    }

    // ---- Favourites Grid ----
    /// The list of streaming services, or the open one's website.
    fn render_streaming(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(site) = self.streaming_site {
            let area = ui.available_rect_before_wrap();
            if !self.search_open {
                self.drm_target_rect = Some(area);
            }
            draw_animated_tv_loader(ui.painter(), area.center(), ctx, site.name, None);
            return;
        }

        ui.label(
            RichText::new(
                "Watch with your own subscription. You sign in on the service's own page, \
                 and livTvee doesn't read your password.",
            )
            .size(FS_BODY)
            .color(MUTED),
        );
        ui.add_space(SP_L);
        for site in SITES {
            let (rect, resp) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().min(720.0), 76.0),
                egui::Sense::click(),
            );
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, site.name)
            });
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let rect = press_rect(ctx, &resp, rect);
            let lit = resp.hovered() || resp.has_focus();
            let p = ui.painter();
            p.rect_filled(rect, R_L, if lit { SURFACE_BRIGHT } else { SURFACE });
            let badge = egui::pos2(rect.left() + 38.0, rect.center().y);
            p.circle_filled(badge, 20.0, with_alpha(ACCENT, 0.16));
            draw_icon_at(p, badge, 16.0, Icon::Play, TEXT);
            let x = badge.x + 20.0 + SP_L;
            p.text(
                egui::pos2(x, rect.center().y - 1.0),
                egui::Align2::LEFT_BOTTOM,
                site.name,
                egui::FontId::new(FS_BODY + 1.5, semibold()),
                TEXT,
            );
            p.text(
                egui::pos2(x, rect.center().y + 3.0),
                egui::Align2::LEFT_TOP,
                site.about,
                egui::FontId::proportional(FS_SMALL),
                MUTED,
            );
            draw_icon_at(
                p,
                egui::pos2(rect.right() - 26.0, rect.center().y),
                14.0,
                Icon::ChevronRight,
                MUTED,
            );
            if resp.clicked() {
                self.open_streaming_site(site, ctx);
            }
            ui.add_space(SP_S);
        }
    }

    fn render_favourites(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let map = self.all_channels_map();
        let favs: Vec<Channel> = self
            .settings
            .favorites
            .iter()
            .filter_map(|id| map.get(id).cloned())
            .collect();

        if favs.is_empty() {
            let area = ui.available_rect_before_wrap();
            let center = egui::pos2(
                area.center().x,
                area.top() + (area.height() * 0.4).max(140.0),
            );
            draw_empty_state(
                ui.painter(),
                center,
                Icon::Heart,
                "No favourites yet",
                "Tap the heart on any channel to keep it here.",
            );
            let btn_w = 150.0;
            let btn_rect = egui::Rect::from_center_size(
                egui::pos2(center.x, center.y + 82.0),
                egui::vec2(btn_w, 36.0),
            );
            let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(btn_rect));
            if draw_icon_button(&mut bui, "Browse channels", Icon::Tv, true, btn_w, 36.0) {
                self.switch_tab(if self.jio_channels.is_empty() {
                    Tab::Samsung
                } else {
                    Tab::JioTv
                });
            }
            return;
        }

        let mut clicked_play: Option<Channel> = None;
        let mut clicked_unstar: Option<String> = None;
        let now_ms = Utc::now().timestamp_millis();

        egui::ScrollArea::vertical()
            .id_salt("fav_grid_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                centered_column(ui, CONTENT_MAX_W, |ui| {
                    section_header(
                        ui,
                        "Favourites",
                        Some(&format!("{} channels", favs.len())),
                        None,
                    );
                    // Measured inside the scroll area so the scrollbar never clips the last column.
                    let avail = ui.available_width();
                    let gap = SP_L;
                    let target = fluid(avail, 500.0, 1600.0, 140.0, 190.0);
                    let cols = (((avail + gap) / (target + gap)).floor() as usize).max(2);
                    let card_w = ((avail - gap * ((cols - 1) as f32)) / (cols as f32)).floor();
                    for row in favs.chunks(cols) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for ch in row {
                                let cur_title = self
                                    .epg_cache
                                    .get(&ch.id)
                                    .and_then(|list| list.iter().find(|p| p.is_live_at(now_ms)))
                                    .map(|p| p.title.as_str());
                                let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                                let (play, toggle_fav) = draw_square_channel_card(
                                    ui, ch, tex, card_w, true, cur_title, true, false,
                                );
                                if play {
                                    clicked_play = Some(ch.clone());
                                }
                                if toggle_fav {
                                    clicked_unstar = Some(ch.id.clone());
                                }
                            }
                        });
                        ui.add_space(SP_XL);
                    }
                });
            });

        if let Some(id) = clicked_unstar {
            self.toggle_favorite(&id);
        }
        if let Some(ch) = clicked_play {
            self.play_channel(ch, false, false, true, ctx);
        }
    }

    // ---- Live Player page: video, info bar, and the Schedule / Channels panel ----
    fn render_live_player(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(ch) = self.selected_channel.clone() else {
            self.player_open = false;
            return;
        };

        let now_ms = Utc::now().timestamp_millis();
        let upcoming = collect_upcoming_programs(&self.epg_cache, &ch.id, now_ms, 16);
        if ch.provider == Provider::JioTv && upcoming.len() < 3 {
            self.load_channel_epg(&ch, 1, ctx);
        }
        let progs = self.epg_cache.get(&ch.id).cloned().unwrap_or_default();
        let cur = progs
            .iter()
            .find(|p| p.is_live_at(now_ms))
            .cloned()
            .or_else(|| upcoming.iter().find(|p| p.is_live_at(now_ms)).cloned());
        let nxt = upcoming.iter().find(|p| !p.is_live_at(now_ms)).cloned();

        // The player page never scrolls: everything is sized to the visible area, so the video
        // (and the native DRM window that tracks it) always stays inside the page.
        let area = ui.available_rect_before_wrap();
        let pad_x = fluid(area.width(), 600.0, 1600.0, SP_M, SP_XL);
        let pad_y = fluid(area.height(), 500.0, 1000.0, SP_M, SP_L);
        let gap = fluid(area.width(), 600.0, 1600.0, SP_M, SP_L);
        let content = area.shrink2(egui::vec2(pad_x, pad_y));
        let total_w = content.width().max(240.0);
        let total_h = content.height().max(240.0);
        // Tall enough for badges + title + one meta line, with breathing room.
        let info_h = 88.0;

        // Wide windows: video + side panel. Otherwise: video, info bar, then the same panel
        // below, filling whatever height is left (or hidden when there isn't room).
        let rail_w = fluid(total_w, 1080.0, 1800.0, 300.0, 400.0);
        let with_rail = total_w >= 1080.0;
        let col_w = if with_rail {
            total_w - rail_w - gap
        } else {
            total_w
        };
        let vid_h = (col_w * 9.0 / 16.0)
            .min(total_h - info_h - gap)
            .max(160.0)
            .floor();
        let below_h = total_h - vid_h - info_h - gap * 2.0;
        let with_below = !with_rail && below_h >= 150.0;

        let col_rect = egui::Rect::from_min_size(content.min, egui::vec2(col_w, total_h));
        let mut cui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(col_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        cui.set_clip_rect(area.intersect(ui.clip_rect()));
        cui.spacing_mut().item_spacing.y = gap;

        // Ambient light: the blurred picture glows softly around the player, so the glass
        // panels on this page frost real, moving colour instead of a flat tint.
        if let Some(bt) = self.player.blur_texture() {
            paint_textured_vignette(ui.painter(), bt.id(), area, 0.55);
        }

        let (vid_rect, _) = cui.allocate_exact_size(egui::vec2(col_w, vid_h), egui::Sense::hover());
        self.video_corner = R_L;
        cui.painter()
            .rect_filled(vid_rect, R_L, Color32::from_rgb(6, 8, 12));
        self.render_video_area(
            &mut cui,
            ctx,
            &ch,
            vid_rect,
            cur.as_ref(),
            nxt.as_ref(),
            now_ms,
        );

        self.render_player_info_bar(
            &mut cui,
            ctx,
            &ch,
            cur.as_ref(),
            nxt.as_ref(),
            now_ms,
            col_w,
            info_h,
        );

        if with_below {
            self.render_player_rail(&mut cui, ctx, &ch, &upcoming, now_ms, col_w, below_h);
        }
        if with_rail {
            let rail_rect = egui::Rect::from_min_size(
                egui::pos2(col_rect.right() + gap, content.top()),
                egui::vec2(rail_w, vid_h + gap + info_h),
            );
            let mut rui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rail_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            self.render_player_rail(
                &mut rui,
                ctx,
                &ch,
                &upcoming,
                now_ms,
                rail_w,
                rail_rect.height(),
            );
        }
        // Claim the whole page area.
        ui.allocate_rect(area, egui::Sense::hover());
    }

    /// The video rectangle: embedded DRM web view, external-DRM card, or native video + HUD.
    #[allow(clippy::too_many_arguments)]
    fn render_video_area(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        ch: &Channel,
        vid_rect: egui::Rect,
        cur: Option<&EpgProgram>,
        nxt: Option<&EpgProgram>,
        now_ms: i64,
    ) {
        if self.player.is_drm_external
            && self.settings.prefer_webview_for_drm
            && !self.search_open
            && self.embedded_drm.last_error().is_none()
        {
            // The native web view ignores egui clipping, so only hand it the visible part.
            let visible = vid_rect.intersect(ui.clip_rect());
            self.drm_target_rect =
                (visible.width() >= 64.0 && visible.height() >= 36.0).then_some(visible);
            self.drm_target_rounded = true;
            let logo_tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
            draw_animated_tv_loader(ui.painter(), vid_rect.center(), ctx, &ch.name, logo_tex);
        } else if self.player.is_drm_external {
            let c = vid_rect.center();
            draw_empty_state(
                ui.painter(),
                c - egui::vec2(0.0, 24.0),
                Icon::Lock,
                &format!("{} is a protected channel", ch.name),
                if cfg!(windows) || !self.settings.prefer_webview_for_drm {
                    "It is playing in a separate DRM player window."
                } else {
                    self.embedded_drm
                        .last_error()
                        .unwrap_or("It can't play inside livTvee right now.")
                },
            );
            let btns =
                egui::Rect::from_center_size(c + egui::vec2(0.0, 58.0), egui::vec2(312.0, 36.0));
            let mut bui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(btns)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            bui.spacing_mut().item_spacing.x = SP_S;
            if draw_icon_button(
                &mut bui,
                "Watch in browser",
                Icon::ExternalLink,
                true,
                160.0,
                36.0,
            ) {
                let _ = open::that(&self.player.current_url);
            }
            if draw_icon_button(&mut bui, "Reload", Icon::Refresh, false, 144.0, 36.0) {
                self.replay(ch.clone(), false, true, ctx);
            }
        } else {
            self.render_native_video_surface(ui, ctx, ch, vid_rect, 13.0);
            self.render_player_hud_overlay(ui, ctx, ch, vid_rect, cur, nxt, now_ms, false);
        }
    }

    /// Bar under the video: logo, what's on, and actions.
    #[allow(clippy::too_many_arguments)]
    fn render_player_info_bar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        ch: &Channel,
        cur: Option<&EpgProgram>,
        nxt: Option<&EpgProgram>,
        now_ms: i64,
        w: f32,
        h: f32,
    ) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
        paint_glass(ui.painter(), rect, R_L, CARD, false);
        let inner = rect.shrink2(egui::vec2(SP_L, SP_M));

        let logo_side = (h - SP_M * 2.0).min(60.0);
        let logo = egui::Rect::from_min_size(
            egui::pos2(inner.left(), rect.center().y - logo_side * 0.5),
            egui::vec2(logo_side, logo_side),
        );
        let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
        paint_square_artwork_tile(ui.painter(), logo, ch, tex, R_M, false);
        ui.painter().rect_stroke(
            logo,
            R_M,
            egui::Stroke::new(1.0_f32, BORDER_SUBTLE),
            egui::StrokeKind::Inside,
        );

        // Actions, right-aligned. Narrow bars use icon-only buttons.
        let compact = w < 680.0;
        let btn_h = 36.0;
        let mut aui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        aui.spacing_mut().item_spacing.x = SP_S;
        let stop = if compact {
            draw_icon_only_btn(&mut aui, Icon::Close, btn_h)
        } else {
            draw_icon_button(&mut aui, "Stop", Icon::Close, false, 80.0, btn_h)
        };
        if stop {
            self.stop_playback();
            self.player_open = false;
        }
        let guide = if compact {
            draw_icon_only_btn(&mut aui, Icon::Calendar, btn_h)
        } else {
            draw_icon_button(&mut aui, "Guide", Icon::Calendar, false, 88.0, btn_h)
        };
        if guide {
            self.switch_tab(Tab::Guide);
        }
        let is_fav = self.is_favorite(&ch.id);
        if draw_icon_only_btn(
            &mut aui,
            if is_fav {
                Icon::HeartFilled
            } else {
                Icon::Heart
            },
            btn_h,
        ) {
            self.toggle_favorite(&ch.id);
        }
        if self.player.is_drm_external && draw_icon_only_btn(&mut aui, Icon::Maximize, btn_h) {
            self.toggle_fullscreen(ctx);
        }
        let actions_left = aui.min_rect().left();

        // What's on: a fixed-height block (badge row 19 + title 22 + meta 16 + gaps),
        // vertically centred so nothing is cut off.
        let block_h = 19.0 + 22.0 + 16.0 + 4.0 * 2.0;
        let text_rect = egui::Rect::from_min_max(
            egui::pos2(logo.right() + SP_M + 2.0, rect.center().y - block_h * 0.5),
            egui::pos2(
                (actions_left - SP_L).max(logo.right() + 80.0),
                rect.center().y + block_h * 0.5 + 2.0,
            ),
        );
        let mut tui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        tui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
        tui.spacing_mut().item_spacing.y = 4.0;
        tui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            draw_live_badge(ui);
            if ch.provider == Provider::SamsungTvPlus {
                draw_country_flag_badge(ui, &ch.region_or_lang);
            }
            if ch.is_hd {
                draw_hd_badge(ui);
            }
            if ch.is_drm {
                draw_shadcn_badge(ui, "DRM", AMBER);
            }
            if let Some(rep) = self.proxy.quality_report(&ch.id) {
                let (badge, color, tip, _) = quality_summary(&rep);
                let r = ui
                    .scope(|ui| draw_shadcn_badge(ui, &badge, color))
                    .response
                    .rect;
                ui.interact(r, ui.id().with("quality_badge"), egui::Sense::hover())
                    .on_hover_text(tip);
            }
            ui.add_space(3.0);
            let mut who = ch.name.clone();
            if let Some(no) = ch.channel_no.filter(|n| *n > 0) {
                who = format!("{who} · {no}");
            }
            ui.add(egui::Label::new(RichText::new(who).size(FS_SMALL).color(TEXT2)).truncate());
        });
        let title = cur.map(|p| p.title.as_str()).unwrap_or(&ch.name);
        tui.add(
            egui::Label::new(
                RichText::new(title)
                    .size(FS_TITLE - 1.0)
                    .extra_letter_spacing(tracking(FS_TITLE - 1.0))
                    .strong()
                    .family(semibold())
                    .color(TEXT),
            )
            .truncate(),
        );
        let meta = match (cur, nxt) {
            (Some(c), Some(n)) => format!(
                "{} · {} min left · Up next: {}",
                format_time_range(c.start_ms, c.end_ms),
                (c.end_ms - now_ms).max(0) / 60_000,
                n.title
            ),
            (Some(c), None) => format!(
                "{} · {} min left",
                format_time_range(c.start_ms, c.end_ms),
                (c.end_ms - now_ms).max(0) / 60_000
            ),
            _ => provider_subtitle(ch),
        };
        tui.add(egui::Label::new(RichText::new(meta).size(FS_SMALL).color(DIM)).truncate());
    }

    /// Side panel next to the video: today's schedule, or a channel switcher.
    #[allow(clippy::too_many_arguments)]
    fn render_player_rail(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        ch: &Channel,
        upcoming: &[EpgProgram],
        now_ms: i64,
        w: f32,
        h: f32,
    ) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
        paint_glass(ui.painter(), rect, R_L, CARD, false);
        let inner = rect.shrink(SP_M + 2.0);
        let mut rui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        rui.set_clip_rect(rect.intersect(ui.clip_rect()));

        if let Some(t) = draw_segmented(
            &mut rui,
            &[(0u8, "Schedule"), (1u8, "Channels")],
            self.player_rail_tab,
        ) {
            self.player_rail_tab = t;
        }
        rui.add_space(SP_M);
        let list_h = rui.available_height().max(80.0);
        let list_w = inner.width();

        if self.player_rail_tab == 0 {
            if upcoming.is_empty() {
                let c = egui::pos2(inner.center().x, rui.cursor().top() + list_h * 0.4);
                draw_empty_state(
                    rui.painter(),
                    c,
                    Icon::Calendar,
                    "No schedule yet",
                    "This channel hasn't published its listings.",
                );
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("player_rail_schedule")
                .max_height(list_h)
                .auto_shrink([false, false])
                .show(&mut rui, |ui| {
                    ui.spacing_mut().item_spacing.y = SP_XS;
                    let row_w = ui.available_width() - 2.0;
                    for p in upcoming {
                        let live = p.is_live_at(now_ms);
                        egui::Frame::NONE
                            .fill(if live {
                                with_alpha(ACCENT, 0.12)
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(if live {
                                egui::Stroke::new(1.0_f32, with_alpha(ACCENT, 0.45))
                            } else {
                                egui::Stroke::NONE
                            })
                            .corner_radius(R_M)
                            .inner_margin(egui::Margin::symmetric(10, 9))
                            .show(ui, |ui| {
                                ui.set_width(row_w - 20.0);
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = SP_M;
                                    let start = Local
                                        .timestamp_millis_opt(p.start_ms)
                                        .single()
                                        .map(|dt| dt.format("%-I:%M %P").to_string())
                                        .unwrap_or_default();
                                    let (tr, _) = ui.allocate_exact_size(
                                        egui::vec2(58.0, 18.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().text(
                                        tr.left_center(),
                                        egui::Align2::LEFT_CENTER,
                                        if live { "NOW".to_string() } else { start },
                                        egui::FontId::proportional(if live {
                                            FS_MICRO + 0.5
                                        } else {
                                            FS_SMALL
                                        }),
                                        if live { LIVE_RED } else { DIM },
                                    );
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 3.0;
                                        clamped_label(
                                            ui,
                                            &p.title,
                                            FS_BODY,
                                            if live { Color32::WHITE } else { TEXT },
                                            2,
                                        );
                                        ui.label(
                                            RichText::new(format_time_range(p.start_ms, p.end_ms))
                                                .size(11.0)
                                                .color(DIM),
                                        );
                                        if live {
                                            ui.add_space(2.0);
                                            let bar_w = ui.available_width();
                                            draw_progress_bar(
                                                ui,
                                                bar_w,
                                                3.0,
                                                p.progress_at(now_ms),
                                                ACCENT,
                                            );
                                        }
                                    });
                                });
                            });
                    }
                });
        } else {
            let is_jio = ch.provider == Provider::JioTv;
            let count = if is_jio {
                self.jio_channels.len()
            } else {
                self.samsung_channels.len()
            };
            let mut to_play: Option<Channel> = None;
            let mut to_fav: Option<String> = None;
            let row_h = 60.0;
            egui::ScrollArea::vertical()
                .id_salt("player_rail_channels")
                .max_height(list_h)
                .auto_shrink([false, false])
                .show_rows(&mut rui, row_h, count, |ui, range| {
                    ui.spacing_mut().item_spacing.y = SP_S;
                    let row_w = list_w - 12.0;
                    for idx in range {
                        let c = if is_jio {
                            self.jio_channels[idx].clone()
                        } else {
                            self.samsung_channels[idx].clone()
                        };
                        let cur = self
                            .epg_cache
                            .get(&c.id)
                            .and_then(|l| l.iter().find(|p| p.is_live_at(now_ms)))
                            .cloned();
                        let is_fav = self.is_favorite(&c.id);
                        let tex = self.logos.get_or_fetch(&c.logo_url, ctx);
                        match draw_channel_row(
                            ui,
                            &c,
                            tex,
                            egui::vec2(row_w, row_h),
                            c.id == ch.id,
                            is_fav,
                            cur.as_ref(),
                            now_ms,
                            true,
                        ) {
                            RowAction::Select | RowAction::Play => to_play = Some(c),
                            RowAction::ToggleFav => to_fav = Some(c.id.clone()),
                            RowAction::None => {}
                        }
                    }
                });
            if let Some(id) = to_fav {
                self.toggle_favorite(&id);
            }
            if let Some(c) = to_play {
                if c.id != ch.id {
                    self.play_channel(c, false, false, true, ctx);
                }
            }
        }
    }

    fn render_native_video_surface(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        ch: &Channel,
        rect: egui::Rect,
        err_font_size: f32,
    ) {
        let status = self.player.status();
        let rebuffering = self.player.is_rebuffering() && !self.player.is_paused();
        let has_tex = if let Some(tex) = self.player.texture(ctx) {
            let target_rect = if self.fit_fill {
                rect
            } else {
                let aspect = VIDEO_ASPECT;
                let avail_aspect = rect.width() / rect.height().max(1.0);
                let size = if avail_aspect > aspect {
                    egui::vec2(rect.height() * aspect, rect.height())
                } else {
                    egui::vec2(rect.width(), rect.width() / aspect)
                };
                egui::Rect::from_center_size(rect.center(), size)
            };
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0));
            ui.painter().add(
                egui::epaint::RectShape::filled(target_rect, self.video_corner, Color32::WHITE)
                    .with_texture(tex.id(), uv),
            );
            self.video_rect = Some(target_rect);
            true
        } else {
            false
        };

        match status {
            PlayerStatus::Error(err) => {
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    Color32::from_rgba_unmultiplied(6, 8, 12, if has_tex { 205 } else { 255 }),
                );
                let c = rect.center();
                let icon_c = c - egui::vec2(0.0, 66.0);
                ui.painter()
                    .circle_filled(icon_c, 26.0, with_alpha(LIVE_RED, 0.16));
                draw_icon_at(ui.painter(), icon_c, 20.0, Icon::Bolt, LIVE_RED);
                ui.painter().text(
                    c - egui::vec2(0.0, 24.0),
                    egui::Align2::CENTER_CENTER,
                    "This stream couldn't be played",
                    egui::FontId::proportional(FS_TITLE - 1.0),
                    TEXT,
                );
                let msg_w = (rect.width() - 64.0).clamp(220.0, 480.0);
                let msg_rect = egui::Rect::from_min_size(
                    egui::pos2(c.x - msg_w * 0.5, c.y - 8.0),
                    egui::vec2(msg_w, 44.0),
                );
                let mut mui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(msg_rect)
                        .layout(egui::Layout::top_down(egui::Align::Center)),
                );
                mui.set_clip_rect(msg_rect.intersect(ui.clip_rect()));
                mui.add(
                    egui::Label::new(RichText::new(err).size(err_font_size).color(TEXT2)).wrap(),
                );
                let btns = egui::Rect::from_center_size(
                    c + egui::vec2(0.0, 62.0),
                    egui::vec2(276.0, 36.0),
                );
                let mut bui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(btns)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                bui.spacing_mut().item_spacing.x = SP_S;
                if draw_icon_button(&mut bui, "Retry", Icon::Refresh, true, 110.0, 36.0) {
                    self.play_channel(ch.clone(), false, false, true, ctx);
                }
                if draw_icon_button(&mut bui, "Use DRM player", Icon::Lock, false, 158.0, 36.0) {
                    self.play_channel(ch.clone(), true, false, true, ctx);
                }
            }
            PlayerStatus::Buffering(_) if !has_tex => {
                let logo_tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                draw_animated_tv_loader(ui.painter(), rect.center(), ctx, &ch.name, logo_tex);
            }
            _ if rebuffering => {
                let pill = egui::Rect::from_center_size(rect.center(), egui::vec2(132.0, 38.0));
                ui.painter().rect_filled(
                    pill,
                    19.0,
                    Color32::from_rgba_unmultiplied(10, 12, 18, 215),
                );
                let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(pill));
                sui.put(
                    egui::Rect::from_center_size(
                        egui::pos2(pill.left() + 24.0, pill.center().y),
                        egui::vec2(16.0, 16.0),
                    ),
                    egui::Spinner::new().size(16.0).color(TEXT),
                );
                ui.painter().text(
                    egui::pos2(pill.left() + 42.0, pill.center().y),
                    egui::Align2::LEFT_CENTER,
                    "Buffering",
                    egui::FontId::proportional(FS_BODY),
                    TEXT,
                );
            }
            _ if !has_tex => {
                let c = rect.center();
                ui.painter()
                    .circle_filled(c, 30.0, Color32::from_white_alpha(18));
                draw_icon_at(ui.painter(), c, 22.0, Icon::Play, TEXT);
                ui.painter().text(
                    c + egui::vec2(0.0, 50.0),
                    egui::Align2::CENTER_CENTER,
                    "Paused",
                    egui::FontId::proportional(FS_SMALL),
                    MUTED,
                );
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_player_hud_overlay(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        ch: &Channel,
        container_rect: egui::Rect,
        cur: Option<&EpgProgram>,
        nxt: Option<&EpgProgram>,
        now_ms: i64,
        fullscreen: bool,
    ) {
        let pad_x = if fullscreen { 26.0 } else { 20.0 };
        let top_scrim_h = 112.0;
        let top_scrim_rect = egui::Rect::from_min_size(
            container_rect.min,
            egui::vec2(container_rect.width(), top_scrim_h),
        );
        let top_row_rect = egui::Rect::from_min_size(
            egui::pos2(container_rect.left() + pad_x, container_rect.top() + 14.0),
            egui::vec2((container_rect.width() - pad_x * 2.0).max(180.0), 56.0),
        );

        let bot_scrim_h = if cur.is_some() { 142.0 } else { 112.0 };
        let bot_scrim_rect = egui::Rect::from_min_size(
            egui::pos2(container_rect.left(), container_rect.bottom() - bot_scrim_h),
            egui::vec2(container_rect.width(), bot_scrim_h),
        );
        let bot_content_h = if cur.is_some() { 64.0 } else { 40.0 };
        let bot_bottom_pad = if fullscreen { 16.0 } else { 12.0 };
        // The controls float in a centred glass panel 70% of the player's width (never narrower
        // than its controls need, never wider than the player).
        let full_w = (container_rect.width() - pad_x * 2.0).max(200.0);
        let bot_w = (container_rect.width() * 0.7)
            .max(600.0_f32.min(full_w))
            .min(full_w);
        let bot_content_rect = egui::Rect::from_min_size(
            egui::pos2(
                container_rect.center().x - bot_w * 0.5,
                container_rect.bottom() - bot_content_h - bot_bottom_pad - 6.0,
            ),
            egui::vec2(bot_w, bot_content_h),
        );

        let hover_pos = ctx.input(|i| i.pointer.hover_pos());
        let pointer_in_container = hover_pos
            .map(|p| container_rect.contains(p))
            .unwrap_or(false);
        let hover_hud = hover_pos
            .map(|p| {
                bot_content_rect
                    .expand2(egui::vec2(pad_x, 12.0))
                    .contains(p)
                    || top_row_rect.expand2(egui::vec2(pad_x, 10.0)).contains(p)
            })
            .unwrap_or(false);
        let moved_or_clicked = ctx.input(|i| {
            (i.pointer.delta() != egui::Vec2::ZERO && (fullscreen || pointer_in_container))
                || ((i.pointer.any_pressed() || i.pointer.any_released()) && pointer_in_container)
        });
        if moved_or_clicked || hover_hud {
            self.hud_last_active = Instant::now();
        }

        let is_playing = matches!(self.player.status(), PlayerStatus::Playing);
        let popup_open = ui.memory(|m| m.any_popup_open());
        if popup_open {
            self.hud_last_active = Instant::now();
        }

        let show_hud = !is_playing
            || self.player.is_paused()
            || hover_hud
            || popup_open
            || self.hud_last_active.elapsed().as_secs_f32() < 2.5;

        // Critically damped spring: fades from wherever it is, so a quick mouse wiggle
        // reverses smoothly instead of restarting the fade.
        let hud_alpha = spring(
            ctx,
            egui::Id::new(if fullscreen {
                "hud_alpha_fs"
            } else {
                "hud_alpha_live"
            }),
            if show_hud { 1.0 } else { 0.0 },
            0.3,
        )
        .clamp(0.0, 1.0);
        // Enter and leave along the same path: the title row rises out of view, the control
        // panel sinks, each moving with the fade (no movement under reduced motion).
        let slide = if system_prefs().reduce_motion {
            0.0
        } else {
            (1.0 - hud_alpha) * 12.0
        };
        let top_row_rect = top_row_rect.translate(egui::vec2(0.0, -slide * 0.8));
        let bot_content_rect = bot_content_rect.translate(egui::vec2(0.0, slide));

        if show_hud && is_playing && !self.player.is_paused() && !hover_hud && !popup_open {
            ctx.request_repaint_after(Duration::from_millis(120));
        }

        if fullscreen && hud_alpha <= 0.02 {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }

        // Video click toggles Pause/Play cleanly; double-click toggles Fullscreen
        if is_playing {
            let click_rect = if hud_alpha > 0.05 {
                let top_end = top_row_rect.bottom() + 8.0;
                let bot_start = bot_content_rect.top() - 10.0;
                if bot_start > top_end {
                    Some(egui::Rect::from_min_max(
                        egui::pos2(container_rect.left(), top_end),
                        egui::pos2(container_rect.right(), bot_start),
                    ))
                } else {
                    None
                }
            } else {
                Some(container_rect)
            };
            if let Some(cr) = click_rect {
                let vresp = ui.interact(
                    cr,
                    ui.id().with(("video_surface_click", fullscreen)),
                    egui::Sense::click(),
                );
                if vresp.double_clicked() {
                    self.toggle_fullscreen(ctx);
                } else if vresp.clicked() {
                    self.player.toggle_pause();
                    self.hud_last_active = Instant::now();
                }
            }
        }

        if hud_alpha <= 0.02 {
            return;
        }

        // Borderless top & bottom gradient scrims (YouTube / Netflix style fade, zero outlines)
        let corner = if fullscreen { 0.0 } else { self.video_corner };
        paint_vertical_scrim(
            ui.painter(),
            top_scrim_rect,
            &[(0.0, 170), (0.36, 110), (0.72, 36), (1.0, 0)],
            hud_alpha,
            container_rect,
            corner,
        );
        paint_vertical_scrim(
            ui.painter(),
            bot_scrim_rect,
            &[(0.0, 0), (0.4, 40), (1.0, 120)],
            hud_alpha,
            container_rect,
            corner,
        );
        // Frosted glass under the bottom controls: the blurred video itself, dimmed ~35%
        // (Apple's dimming layer for glass over bright media).
        if let (Some(bt), Some(vr)) = (self.player.blur_texture(), self.video_rect) {
            let panel =
                bot_content_rect.expand2(egui::vec2(if fullscreen { 16.0 } else { 10.0 }, 10.0));
            let uv = egui::Rect::from_min_max(
                egui::pos2(
                    (panel.left() - vr.left()) / vr.width(),
                    (panel.top() - vr.top()) / vr.height(),
                ),
                egui::pos2(
                    (panel.right() - vr.left()) / vr.width(),
                    (panel.bottom() - vr.top()) / vr.height(),
                ),
            );
            let a = hud_alpha.clamp(0.0, 1.0);
            // 46% of the picture's brightness: white labels stay above 4.5:1 even over a
            // near-white scene (a 240 grey becomes 110 → 5.9:1 against white text).
            let lum = (118.0 * a) as u8;
            ui.painter().add(
                egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_black_alpha((90.0 * a) as u8),
                }
                .as_shape(panel, egui::CornerRadius::same(20)),
            );
            ui.painter().add(
                egui::epaint::RectShape::filled(
                    panel,
                    20.0,
                    Color32::from_rgba_premultiplied(lum, lum, lum, (255.0 * a) as u8),
                )
                .with_texture(bt.id(), uv),
            );
            // A faint white film lifts it off the picture like frosted glass.
            ui.painter()
                .rect_filled(panel, 20.0, Color32::from_white_alpha((8.0 * a) as u8));
        }

        // Big centre indicator while paused
        if is_playing && self.player.is_paused() {
            let c = container_rect.center();
            ui.painter().circle_filled(
                c,
                34.0,
                Color32::from_black_alpha((150.0 * hud_alpha) as u8),
            );
            draw_icon_at(
                ui.painter(),
                c + egui::vec2(2.0, 0.0),
                24.0,
                Icon::Play,
                with_alpha(Color32::WHITE, hud_alpha),
            );
        }

        // Top Borderless Overlay Header
        let mut top_ui = ui.new_child(egui::UiBuilder::new().max_rect(top_row_rect));
        top_ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;

            ui.spacing_mut().item_spacing.x = 12.0;
            let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
            draw_channel_logo_tile(ui, ch, tex, 48.0, SURFACE2);

            let title_max_w =
                (top_row_rect.width() - if fullscreen { 320.0 } else { 220.0 }).max(120.0);
            draw_hud_title_block(ui, ch, cur, nxt, title_max_w, hud_alpha);

            // Top-right pure borderless action icons
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // Clock in the corner, then a hairline, then the actions.
                if top_row_rect.width() >= 420.0 {
                    draw_hud_clock(ui, hud_alpha);
                    let (dr, _) =
                        ui.allocate_exact_size(egui::vec2(9.0, 28.0), egui::Sense::hover());
                    ui.painter().line_segment(
                        [
                            egui::pos2(dr.left() + 1.0, dr.top()),
                            egui::pos2(dr.left() + 1.0, dr.bottom()),
                        ],
                        egui::Stroke::new(
                            1.0_f32,
                            Color32::from_white_alpha((36.0 * hud_alpha) as u8),
                        ),
                    );
                }
                if fullscreen
                    && draw_flat_pill_btn(
                        ui,
                        Some(Icon::FullscreenExit),
                        "Exit",
                        false,
                        hud_alpha,
                        "Exit fullscreen (Esc)",
                    )
                {
                    self.set_fullscreen(ctx, false);
                }

                let is_fav = self.is_favorite(&ch.id);
                if draw_flat_icon_btn(
                    ui,
                    if is_fav {
                        Icon::HeartFilled
                    } else {
                        Icon::Heart
                    },
                    34.0,
                    16.0,
                    if is_fav { LIVE_RED } else { Color32::WHITE },
                    hud_alpha,
                    if is_fav {
                        "Remove favourite"
                    } else {
                        "Add favourite"
                    },
                ) {
                    self.toggle_favorite(&ch.id);
                }
            });
        });

        // Bottom Flat Borderless Controls directly on the gradient scrim
        let mut bot_ui = ui.new_child(egui::UiBuilder::new().max_rect(bot_content_rect));
        bot_ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            if let Some(c) = cur {
                draw_flat_progress_row(ui, c, now_ms, bot_content_rect.width(), hud_alpha);
            }

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                if draw_flat_icon_btn(
                    ui,
                    Icon::ChevronUp,
                    34.0,
                    16.0,
                    Color32::WHITE,
                    hud_alpha,
                    "Previous channel",
                ) {
                    self.step_channel(-1, ctx);
                }
                if draw_flat_icon_btn(
                    ui,
                    Icon::ChevronDown,
                    34.0,
                    16.0,
                    Color32::WHITE,
                    hud_alpha,
                    "Next channel",
                ) {
                    self.step_channel(1, ctx);
                }

                let paused_now = self.player.is_paused();
                if draw_flat_icon_btn(
                    ui,
                    if paused_now { Icon::Play } else { Icon::Pause },
                    38.0,
                    20.0,
                    Color32::WHITE,
                    hud_alpha,
                    if paused_now { "Resume" } else { "Pause" },
                ) {
                    self.player.toggle_pause();
                    self.hud_last_active = Instant::now();
                }

                let muted_now = self.player.is_muted();
                if draw_flat_icon_btn(
                    ui,
                    if muted_now {
                        Icon::VolumeMute
                    } else {
                        Icon::Volume
                    },
                    34.0,
                    16.0,
                    if muted_now { LIVE_RED } else { Color32::WHITE },
                    hud_alpha,
                    if muted_now { "Unmute" } else { "Mute" },
                ) {
                    self.player.set_muted(!muted_now);
                }

                let mut vol = self.player.volume();
                if draw_flat_volume_slider(ui, &mut vol, muted_now, hud_alpha) {
                    if muted_now && vol > 0.0 {
                        self.player.set_muted(false);
                    }
                    self.player.set_volume(vol);
                }

                // Right Utility Controls (Pure flat borderless layout)
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    let fs_ic = if fullscreen {
                        Icon::FullscreenExit
                    } else {
                        Icon::FullscreenEnter
                    };
                    if draw_flat_icon_btn(
                        ui,
                        fs_ic,
                        34.0,
                        16.0,
                        Color32::WHITE,
                        hud_alpha,
                        if fullscreen {
                            "Exit fullscreen (Esc)"
                        } else {
                            "Fullscreen (F)"
                        },
                    ) {
                        self.toggle_fullscreen(ctx);
                    }

                    if draw_flat_pill_btn(
                        ui,
                        Some(if self.fit_fill {
                            Icon::AspectFill
                        } else {
                            Icon::AspectFit
                        }),
                        if self.fit_fill { "Fill" } else { "Fit" },
                        self.fit_fill,
                        hud_alpha,
                        "Toggle Fit / Fill aspect ratio",
                    ) {
                        self.fit_fill = !self.fit_fill;
                    }

                    let sleep_label = self.sleep_label();
                    if draw_flat_pill_btn(
                        ui,
                        Some(Icon::Clock),
                        &sleep_label,
                        self.sleep_deadline.is_some(),
                        hud_alpha,
                        match self.sleep_choice {
                            SleepChoice::Off => "Sleep timer: click for 15 min",
                            SleepChoice::Minutes(15) => "Sleep in 15 min · click for 30",
                            SleepChoice::Minutes(30) => "Sleep in 30 min · click for 60",
                            SleepChoice::Minutes(60) => "Sleep in 60 min · click for 90",
                            SleepChoice::Minutes(_) => {
                                "Sleep in 90 min · click for end of programme"
                            }
                            SleepChoice::EndOfProgramme => {
                                "Sleep at end of programme · click to turn off"
                            }
                        },
                    ) {
                        self.cycle_sleep_timer();
                    }

                    // Flat borderless Quality switcher (clean typography + active underline, zero box/outline)
                    if bot_content_rect.width() >= 540.0 {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            // Inside a right-to-left layout, so listed in reverse to read Low · Med · High · Auto.
                            for q in [Quality::Auto, Quality::High, Quality::Medium, Quality::Low] {
                                let active = self.settings.preferred_quality == q;
                                let lbl = match q {
                                    Quality::Medium => "Med",
                                    _ => q.label(),
                                };
                                let fg = if active {
                                    with_alpha(Color32::WHITE, hud_alpha)
                                } else {
                                    Color32::from_white_alpha((172.0 * hud_alpha) as u8)
                                };
                                let galley = egui::WidgetText::from(
                                    RichText::new(lbl)
                                        .size(11.5)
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
                                let w = galley.size().x + 14.0;
                                let (rect, resp) = ui
                                    .allocate_exact_size(egui::vec2(w, 28.0), egui::Sense::click());
                                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if resp.hovered() && !active {
                                    ui.painter().rect_filled(
                                        rect,
                                        6.0,
                                        Color32::from_white_alpha((26.0 * hud_alpha) as u8),
                                    );
                                }
                                let draw_fg = if resp.hovered() {
                                    with_alpha(Color32::WHITE, hud_alpha)
                                } else {
                                    fg
                                };
                                ui.painter().galley(
                                    egui::pos2(
                                        rect.center().x - galley.size().x * 0.5,
                                        rect.center().y - galley.size().y * 0.5,
                                    ),
                                    galley,
                                    draw_fg,
                                );
                                if active {
                                    let ind_w = (w - 10.0).max(12.0);
                                    ui.painter().rect_filled(
                                        egui::Rect::from_center_size(
                                            egui::pos2(rect.center().x, rect.bottom() - 2.0),
                                            egui::vec2(ind_w, 2.0),
                                        ),
                                        999.0,
                                        with_alpha(ACCENT, hud_alpha),
                                    );
                                }
                                if resp.clicked() {
                                    self.set_preferred_quality(q, ctx);
                                }
                            }
                        });
                    }

                    self.render_audio_track_selector(
                        ui,
                        ctx,
                        hud_alpha,
                        if fullscreen {
                            "fs_audio_sel"
                        } else {
                            "live_audio_sel"
                        },
                    );
                });
            });
        });
    }

    fn render_audio_track_selector(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        alpha: f32,
        id_salt: &str,
    ) {
        if self.player.is_drm_external {
            return;
        }
        let tracks = self.player.audio_tracks();
        if tracks.len() <= 1 {
            return;
        }
        let selected_idx = self.player.selected_audio_index();
        let active_label = tracks
            .iter()
            .find(|t| t.audio_index == selected_idx)
            .or_else(|| tracks.first())
            .map(|t| t.label.as_str())
            .unwrap_or("Audio");

        let mut picked: Option<usize> = None;
        ui.scope(|ui| {
            let visuals = ui.visuals_mut();
            visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
            visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
            visuals.widgets.hovered.bg_fill = Color32::from_white_alpha((28.0 * alpha) as u8);
            visuals.widgets.hovered.weak_bg_fill = Color32::from_white_alpha((28.0 * alpha) as u8);
            visuals.widgets.hovered.bg_stroke = egui::Stroke::NONE;
            visuals.widgets.active.bg_fill = Color32::from_white_alpha((38.0 * alpha) as u8);
            visuals.widgets.active.weak_bg_fill = Color32::from_white_alpha((38.0 * alpha) as u8);
            visuals.widgets.active.bg_stroke = egui::Stroke::NONE;
            visuals.widgets.open.bg_fill = Color32::from_white_alpha((34.0 * alpha) as u8);
            visuals.widgets.open.weak_bg_fill = Color32::from_white_alpha((34.0 * alpha) as u8);
            visuals.widgets.open.bg_stroke = egui::Stroke::NONE;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::vec2(18.0, 24.0), egui::Sense::hover());
                draw_icon_at(
                    ui.painter(),
                    icon_rect.center(),
                    15.0,
                    Icon::AudioTrack,
                    Color32::from_white_alpha((215.0 * alpha) as u8),
                );
                let combo = egui::ComboBox::from_id_salt(id_salt)
                    .width(96.0)
                    .selected_text(
                        RichText::new(active_label)
                            .size(11.5)
                            .strong()
                            .family(semibold())
                            .color(with_alpha(Color32::WHITE, alpha)),
                    )
                    .show_ui(ui, |ui| {
                        for track in &tracks {
                            let is_sel = track.audio_index == selected_idx;
                            let item = ui
                                .selectable_label(is_sel, RichText::new(&track.label).size(12.0))
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if item.clicked() && !is_sel {
                                picked = Some(track.audio_index);
                            }
                        }
                    });
                combo
                    .response
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
            });
        });
        if let Some(idx) = picked {
            self.player.select_audio_track(idx, ctx);
        }
    }

    // ---- Edge-to-Edge Fullscreen Player ----
    fn render_fullscreen_player(&mut self, ctx: &egui::Context) {
        self.video_corner = 0.0;
        if self.streaming_site.is_some() {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::BLACK))
                .show(ctx, |ui| {
                    if !self.search_open {
                        self.drm_target_rect = Some(ui.max_rect());
                    }
                });
            return;
        }
        let Some(ch) = self.selected_channel.clone() else {
            self.set_fullscreen(ctx, false);
            return;
        };

        let now_ms = Utc::now().timestamp_millis();
        let progs = self.epg_cache.get(&ch.id).cloned().unwrap_or_default();
        let cur = progs.iter().find(|p| p.is_live_at(now_ms)).cloned();
        let nxt = cur
            .as_ref()
            .and_then(|c| progs.iter().find(|p| p.start_ms >= c.end_ms).cloned());

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::BLACK))
            .show(ctx, |ui| {
                let full_rect = ui.max_rect();

                if self.player.is_drm_external
                    && self.settings.prefer_webview_for_drm
                    && !self.search_open
                    && self.embedded_drm.last_error().is_none()
                {
                    self.drm_target_rect = Some(full_rect);
                    let logo_tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                    draw_animated_tv_loader(
                        ui.painter(),
                        full_rect.center(),
                        ctx,
                        &ch.name,
                        logo_tex,
                    );
                    return;
                }

                if self.player.is_drm_external {
                    let mut center_ui = ui.new_child(egui::UiBuilder::new().max_rect(full_rect));
                    center_ui.centered_and_justified(|ui| {
                        egui::Frame::NONE
                            .fill(CARD)
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(14.0)
                            .inner_margin(24.0)
                            .show(ui, |ui| {
                                ui.set_width(420.0);
                                ui.vertical_centered(|ui| {
                                    draw_shadcn_badge(ui, "Protected Broadcast", AMBER);
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(&ch.name)
                                            .size(20.0)
                                            .strong()
                                            .family(semibold())
                                            .color(TEXT),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(
                                            if cfg!(windows)
                                                || !self.settings.prefer_webview_for_drm
                                            {
                                                "Playing in external DRM window."
                                            } else {
                                                self.embedded_drm
                                                    .last_error()
                                                    .unwrap_or("It can't play here right now.")
                                            },
                                        )
                                        .size(13.0)
                                        .color(MUTED),
                                    );
                                    ui.add_space(16.0);
                                    ui.horizontal(|ui| {
                                        if draw_icon_button(
                                            ui,
                                            "Watch in Browser",
                                            Icon::ExternalLink,
                                            true,
                                            138.0,
                                            36.0,
                                        ) {
                                            let _ = open::that(&self.player.current_url);
                                        }
                                        if draw_icon_button(
                                            ui,
                                            "Reload Stream",
                                            Icon::Play,
                                            false,
                                            118.0,
                                            36.0,
                                        ) {
                                            self.replay(ch.clone(), false, true, ctx);
                                        }
                                    });
                                });
                            });
                    });
                } else {
                    self.render_native_video_surface(ui, ctx, &ch, full_rect, 15.0);
                    self.render_player_hud_overlay(
                        ui,
                        ctx,
                        &ch,
                        full_rect,
                        cur.as_ref(),
                        nxt.as_ref(),
                        now_ms,
                        true,
                    );
                }
            });
    }

    // ---- Command Palette Search Modal (Ctrl+K) ----
    fn render_search_modal(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::K)) {
            self.search_open = !self.search_open;
        }
        if !self.search_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.search_open = false;
            return;
        }

        let mut open_flag = self.search_open;
        let mut clicked_play: Option<Channel> = None;

        egui::Window::new("Search")
            .title_bar(false)
            .open(&mut open_flag)
            .collapsible(false)
            .resizable(false)
            .default_width(540.0)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 84.0))
            .frame(
                egui::Frame::NONE
                    .fill(POPOVER)
                    .stroke(egui::Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .shadow(egui::Shadow {
                        offset: [0, 16],
                        blur: 44,
                        spread: 0,
                        color: Color32::from_black_alpha(150),
                    })
                    .corner_radius(20.0)
                    .inner_margin(16.0),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (ir, _) =
                        ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                    draw_icon_at(ui.painter(), ir.center(), 15.0, Icon::Search, PRIMARY);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .frame(false)
                            .hint_text("Search channels, categories, or languages...")
                            .desired_width(450.0)
                            .font(egui::FontId::proportional(15.0)),
                    );
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Esc").monospace().size(11.0).color(MUTED),
                            )
                            .fill(SURFACE)
                            .corner_radius(6.0),
                        )
                        .clicked()
                    {
                        self.search_open = false;
                    }
                });
                ui.separator();

                let q = self.search_query.trim().to_ascii_lowercase();
                let mut seen = HashSet::new();
                let matches: Vec<Channel> = self
                    .all_channels()
                    .into_iter()
                    .filter(|c| seen.insert(c.id.clone()))
                    .filter(|c| {
                        q.is_empty()
                            || c.name.to_ascii_lowercase().contains(&q)
                            || c.group.to_ascii_lowercase().contains(&q)
                            || c.region_or_lang.to_ascii_lowercase().contains(&q)
                    })
                    .take(50)
                    .collect();

                egui::ScrollArea::vertical()
                    .id_salt("search_modal_scroll")
                    .max_height(340.0)
                    .show(ui, |ui| {
                        for ch in matches {
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 52.0),
                                egui::Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, 10.0, SURFACE);
                            }
                            let mut rui =
                                ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(6.0)));
                            rui.horizontal_centered(|ui| {
                                let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                                draw_channel_logo_tile(ui, &ch, tex, 36.0, SURFACE2);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&ch.name)
                                            .size(13.5)
                                            .strong()
                                            .family(semibold())
                                            .color(TEXT),
                                    );
                                    ui.label(
                                        RichText::new(provider_subtitle(&ch))
                                            .size(11.5)
                                            .color(MUTED),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        draw_live_badge(ui);
                                    },
                                );
                            });
                            if resp.clicked() {
                                clicked_play = Some(ch);
                            }
                        }
                    });
            });

        self.search_open = open_flag;
        if let Some(ch) = clicked_play {
            self.search_open = false;
            self.play_channel(ch, false, false, true, ctx);
        }
    }

    fn set_fullscreen(&mut self, ctx: &egui::Context, fs: bool) {
        if self.window_fullscreen != fs {
            self.window_fullscreen = fs;
            self.hud_last_active = Instant::now();
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fs));
            let label = if fs { "Exit Fullscreen" } else { "Fullscreen" };
            self.embedded_drm.evaluate_script(&format!(
                "var e=document.getElementById('fs-top-lbl');if(e)e.textContent='{label}';"
            ));
        }
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        let next = !self.window_fullscreen;
        self.set_fullscreen(ctx, next);
    }

    fn handle_drm_ipc(&mut self, ctx: &egui::Context) {
        let mut cmds = self.embedded_drm.take_actions();
        cmds.extend(self.proxy.take_commands());
        for cmd in cmds {
            match cmd.as_str() {
                #[cfg(target_os = "linux")]
                "page-ready" => self.embedded_drm.mark_page_ready(),
                "back" => {
                    self.set_fullscreen(ctx, false);
                    self.player_open = false;
                }
                "escape" => {
                    if self.window_fullscreen {
                        self.set_fullscreen(ctx, false);
                    } else {
                        self.player_open = false;
                    }
                }
                "fullscreen" => {
                    self.toggle_fullscreen(ctx);
                }
                "fullscreen-on" if self.streaming_site.is_some() => {
                    self.set_fullscreen(ctx, true);
                }
                "unfullscreen" => {
                    self.set_fullscreen(ctx, false);
                }
                "expand" => {
                    self.open_full_player();
                }
                "stop" => {
                    self.stop_playback();
                    self.set_fullscreen(ctx, false);
                    self.player_open = false;
                }
                "prev" => self.step_channel(-1, ctx),
                "next" => self.step_channel(1, ctx),
                "sleep" => self.cycle_sleep_timer(),
                "last" => self.play_previous_channel(ctx),
                d if d.starts_with("digit:") => {
                    if let Some(c) = d[6..].chars().next().filter(|c| c.is_ascii_digit()) {
                        if self.channel_digits.len() < 4 {
                            self.channel_digits.push(c);
                            self.channel_digits_at = Instant::now();
                        }
                    }
                }
                "fav" => {
                    if let Some(ch) = self.selected_channel.clone() {
                        self.toggle_favorite(&ch.id);
                    }
                }
                "quality" => {
                    let next_q = match self.settings.preferred_quality {
                        Quality::Auto => Quality::High,
                        Quality::High => Quality::Medium,
                        Quality::Medium => Quality::Low,
                        Quality::Low => Quality::Auto,
                    };
                    self.set_preferred_quality(next_q, ctx);
                }
                "quality:low" => self.set_preferred_quality(Quality::Low, ctx),
                "quality:medium" => self.set_preferred_quality(Quality::Medium, ctx),
                "quality:high" => self.set_preferred_quality(Quality::High, ctx),
                "quality:auto" => self.set_preferred_quality(Quality::Auto, ctx),
                "try_hls" => {
                    if let Some(ch) = self.selected_channel.clone() {
                        self.replay(ch, true, true, ctx);
                    }
                }
                "guide" => {
                    self.set_fullscreen(ctx, false);
                    self.switch_tab(Tab::Guide);
                }
                "open_browser" => {
                    let _ = open::that(&self.player.current_url);
                }
                _ => {}
            }
        }
    }

    fn sync_embedded_drm(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let target = if let Some(site) = self.streaming_site {
            self.drm_target_rect.map(|r| (r, site.url))
        } else if self.player.is_drm_external && self.settings.prefer_webview_for_drm {
            self.drm_target_rect
                .map(|r| (r, self.player.current_url.as_str()))
        } else {
            None
        };
        if let Err(e) = self
            .embedded_drm
            .sync(frame, target, self.drm_target_rounded, ctx)
        {
            // Only WebView2 has Widevine: a separate window elsewhere couldn't play it either.
            if self.streaming_site.is_some() {
                self.close_streaming_site(ctx);
                self.set_toast(e);
            } else if cfg!(windows) {
                let url = self.player.current_url.clone();
                let title = self.player.current_title.clone();
                if self.player.launch_drm_webview(&url, &title).is_err() {
                    let _ = open::that(&url);
                }
                self.set_toast(format!("{e} — opened external DRM window."));
            } else {
                self.set_toast(e);
            }
        }
    }

    fn render_toast_popup(&mut self, ctx: &egui::Context) {
        let Some(mut notice) = self.toast.clone() else {
            return;
        };
        if notice.created_at.elapsed().as_secs_f32() >= notice.ttl_secs {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));

        let mut dismiss = false;
        let mut hovered_card = false;
        let mut run_action: Option<ToastAction> = None;
        egui::Area::new(egui::Id::new("livtvee_toast_popup"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-18.0, 52.0))
            .show(ctx, |ui| {
                let card_resp = egui::Frame::NONE
                    .fill(POPOVER)
                    .stroke(egui::Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(16.0)
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 22,
                        spread: 0,
                        color: Color32::from_black_alpha(150),
                    })
                    .show(ui, |ui| {
                        ui.set_max_width(360.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (badge_r, _) = ui
                                .allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                            ui.painter()
                                .rect_filled(badge_r, 8.0, AMBER.gamma_multiply(0.18));
                            draw_icon_at(
                                ui.painter(),
                                badge_r.center(),
                                14.0,
                                if notice.is_lock {
                                    Icon::Lock
                                } else {
                                    Icon::Bell
                                },
                                AMBER,
                            );

                            ui.vertical(|ui| {
                                ui.set_max_width(272.0);
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(
                                    RichText::new(&notice.title)
                                        .size(13.0)
                                        .strong()
                                        .family(semibold())
                                        .color(AMBER),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&notice.message).size(12.0).color(TEXT2),
                                    )
                                    .wrap(),
                                );
                                if let Some((label, act)) = &notice.action {
                                    ui.add_space(6.0);
                                    let btn = egui::Button::new(
                                        RichText::new(label.as_str())
                                            .size(12.0)
                                            .strong()
                                            .family(semibold())
                                            .color(INK),
                                    )
                                    .fill(AMBER)
                                    .corner_radius(8.0)
                                    .min_size(egui::vec2(0.0, 26.0));
                                    if ui
                                        .add(btn)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        run_action = Some(act.clone());
                                    }
                                }
                            });

                            let (close_r, close_resp) = ui
                                .allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
                            let close_resp = close_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Dismiss notification");
                            ui.painter().rect_filled(
                                close_r,
                                6.0,
                                if close_resp.hovered() {
                                    SURFACE_BRIGHT
                                } else {
                                    Color32::TRANSPARENT
                                },
                            );
                            draw_icon_at(
                                ui.painter(),
                                close_r.center(),
                                11.5,
                                Icon::Close,
                                if close_resp.hovered() { TEXT } else { MUTED },
                            );
                            if close_resp.clicked() {
                                dismiss = true;
                            }
                        });
                    });
                hovered_card = card_resp.response.hovered();
            });

        if let Some(act) = run_action {
            self.toast = None;
            self.run_toast_action(act, ctx);
        } else if dismiss {
            self.toast = None;
        } else if hovered_card {
            notice.created_at = Instant::now();
            self.toast = Some(notice);
        }
    }

    fn render_pip_mini_player(&mut self, ctx: &egui::Context) {
        if self.player_open || self.window_fullscreen || !self.has_active_playback() {
            return;
        }
        let Some(ch) = self.selected_channel.clone() else {
            return;
        };

        let screen = ctx.screen_rect();
        let base_pos = clamp_pip_pos(
            self.pip_pos.unwrap_or_else(|| default_pip_pos(screen)),
            screen,
        );

        let mut expand_clicked = false;
        let mut close_clicked = false;

        egui::Area::new(egui::Id::new("livtvee_pip_mini"))
            .order(egui::Order::Middle)
            .fixed_pos(base_pos)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(SURFACE_LOWEST)
                    .stroke(egui::Stroke::new(1.0_f32, SURFACE_BRIGHT))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::ZERO)
                    .shadow(egui::Shadow {
                        offset: [0, 10],
                        blur: 28,
                        spread: 0,
                        color: Color32::from_black_alpha(165),
                    })
                    .show(ui, |ui| {
                        ui.set_width(PIP_W);
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;

                        // Header bar: drag anywhere on left/title; Expand & Close buttons on right
                        let (_, hdr_rect) = ui.allocate_space(egui::vec2(PIP_W, PIP_HEADER_H));
                        ui.painter().rect_filled(
                            hdr_rect,
                            egui::CornerRadius {
                                nw: 12,
                                ne: 12,
                                sw: 0,
                                se: 0,
                            },
                            SURFACE_LOW,
                        );

                        let close_r = egui::Rect::from_min_size(
                            egui::pos2(hdr_rect.right() - 28.0, hdr_rect.top() + 4.0),
                            egui::vec2(24.0, 24.0),
                        );
                        let exp_r = egui::Rect::from_min_size(
                            egui::pos2(close_r.left() - 26.0, hdr_rect.top() + 4.0),
                            egui::vec2(24.0, 24.0),
                        );
                        let drag_r = egui::Rect::from_min_max(
                            hdr_rect.left_top(),
                            egui::pos2(exp_r.left() - 4.0, hdr_rect.bottom()),
                        );

                        let drag_resp = ui.interact(
                            drag_r,
                            ui.id().with("pip_hdr_drag"),
                            egui::Sense::click_and_drag(),
                        );
                        let is_dragged = drag_resp.dragged();
                        let drag_resp = drag_resp.on_hover_cursor(if is_dragged {
                            egui::CursorIcon::Grabbing
                        } else {
                            egui::CursorIcon::Grab
                        });
                        if is_dragged {
                            self.pip_pos =
                                Some(clamp_pip_pos(base_pos + drag_resp.drag_delta(), screen));
                        } else if drag_resp.double_clicked() {
                            expand_clicked = true;
                        }

                        let mut h_ui = ui.new_child(
                            egui::UiBuilder::new().max_rect(drag_r.shrink2(egui::vec2(8.0, 4.0))),
                        );
                        h_ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                            draw_channel_logo_tile(ui, &ch, tex, 20.0, SURFACE2);
                            let (dot_r, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot_r.center(), 3.2, LIVE_RED);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&ch.name)
                                        .size(11.5)
                                        .strong()
                                        .family(semibold())
                                        .color(TEXT),
                                )
                                .truncate(),
                            );
                        });

                        let exp_resp = ui
                            .interact(exp_r, ui.id().with("pip_hdr_expand"), egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Expand player");
                        ui.painter().rect_filled(
                            exp_r,
                            6.0,
                            if exp_resp.hovered() {
                                SURFACE_BRIGHT
                            } else {
                                Color32::TRANSPARENT
                            },
                        );
                        draw_icon_at(
                            ui.painter(),
                            exp_r.center(),
                            12.0,
                            Icon::Maximize,
                            if exp_resp.hovered() { TEXT } else { MUTED },
                        );
                        if exp_resp.clicked() {
                            expand_clicked = true;
                        }

                        let close_resp = ui
                            .interact(close_r, ui.id().with("pip_hdr_close"), egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Stop & close mini player");
                        ui.painter().rect_filled(
                            close_r,
                            6.0,
                            if close_resp.hovered() {
                                LIVE_RED.gamma_multiply(0.25)
                            } else {
                                Color32::TRANSPARENT
                            },
                        );
                        draw_icon_at(
                            ui.painter(),
                            close_r.center(),
                            12.0,
                            Icon::Close,
                            if close_resp.hovered() {
                                LIVE_RED
                            } else {
                                MUTED
                            },
                        );
                        if close_resp.clicked() {
                            close_clicked = true;
                        }

                        // Video preview area
                        let (_, vid_rect) = ui.allocate_space(egui::vec2(PIP_W, PIP_VID_H));
                        ui.painter().rect_filled(
                            vid_rect,
                            egui::CornerRadius {
                                nw: 0,
                                ne: 0,
                                sw: 12,
                                se: 12,
                            },
                            Color32::from_rgb(7, 9, 13),
                        );

                        if self.player.is_drm_external {
                            if !self.search_open {
                                self.drm_target_rect = Some(vid_rect);
                            }
                            let logo_tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                            draw_animated_tv_loader(
                                ui.painter(),
                                vid_rect.center(),
                                ctx,
                                &ch.name,
                                logo_tex,
                            );
                        } else {
                            self.render_native_video_surface(ui, ctx, &ch, vid_rect, 11.0);

                            let pip_hovered = ui.rect_contains_pointer(vid_rect);
                            if pip_hovered {
                                let bar_h = 34.0;
                                let upper_rect = egui::Rect::from_min_max(
                                    vid_rect.left_top(),
                                    egui::pos2(vid_rect.right(), vid_rect.bottom() - bar_h),
                                );
                                let upper_resp = ui
                                    .interact(
                                        upper_rect,
                                        ui.id().with("pip_vid_expand_upper"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Click to expand");
                                if upper_resp.clicked() {
                                    expand_clicked = true;
                                }

                                let bar_rect = egui::Rect::from_min_max(
                                    egui::pos2(vid_rect.left(), vid_rect.bottom() - bar_h),
                                    vid_rect.right_bottom(),
                                );
                                ui.painter().rect_filled(
                                    bar_rect,
                                    egui::CornerRadius {
                                        nw: 0,
                                        ne: 0,
                                        sw: 12,
                                        se: 12,
                                    },
                                    Color32::from_rgba_unmultiplied(10, 12, 18, 205),
                                );

                                let pause_r = egui::Rect::from_min_size(
                                    egui::pos2(bar_rect.left() + 8.0, bar_rect.top() + 5.0),
                                    egui::vec2(24.0, 24.0),
                                );
                                let mute_r = egui::Rect::from_min_size(
                                    egui::pos2(pause_r.right() + 6.0, bar_rect.top() + 5.0),
                                    egui::vec2(24.0, 24.0),
                                );
                                let exp_bar_r = egui::Rect::from_min_max(
                                    egui::pos2(mute_r.right() + 8.0, bar_rect.top()),
                                    bar_rect.right_bottom(),
                                );

                                let pause_resp = ui
                                    .interact(
                                        pause_r,
                                        ui.id().with("pip_pause_btn"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(
                                    pause_r,
                                    6.0,
                                    if pause_resp.hovered() {
                                        SURFACE_BRIGHT
                                    } else {
                                        SURFACE
                                    },
                                );
                                draw_icon_at(
                                    ui.painter(),
                                    pause_r.center(),
                                    12.0,
                                    if self.player.is_paused() {
                                        Icon::Play
                                    } else {
                                        Icon::Pause
                                    },
                                    TEXT,
                                );
                                if pause_resp.clicked() {
                                    self.player.toggle_pause();
                                }

                                let mute_resp = ui
                                    .interact(
                                        mute_r,
                                        ui.id().with("pip_mute_btn"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(
                                    mute_r,
                                    6.0,
                                    if mute_resp.hovered() {
                                        SURFACE_BRIGHT
                                    } else {
                                        SURFACE
                                    },
                                );
                                draw_icon_at(
                                    ui.painter(),
                                    mute_r.center(),
                                    12.0,
                                    if self.player.is_muted() {
                                        Icon::VolumeMute
                                    } else {
                                        Icon::Volume
                                    },
                                    TEXT,
                                );
                                if mute_resp.clicked() {
                                    let m = self.player.is_muted();
                                    self.player.set_muted(!m);
                                }

                                let exp_bar_resp = ui
                                    .interact(
                                        exp_bar_r,
                                        ui.id().with("pip_vid_expand_bar"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().text(
                                    egui::pos2(exp_bar_r.right() - 10.0, exp_bar_r.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    "Click to expand",
                                    egui::FontId::proportional(11.0),
                                    if exp_bar_resp.hovered() { TEXT } else { MUTED },
                                );
                                if exp_bar_resp.clicked() {
                                    expand_clicked = true;
                                }
                            } else {
                                let idle_resp = ui
                                    .interact(
                                        vid_rect,
                                        ui.id().with("pip_vid_expand_idle"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if idle_resp.clicked() {
                                    expand_clicked = true;
                                }
                            }
                        }
                    });
            });

        if close_clicked {
            self.stop_playback();
        } else if expand_clicked {
            self.open_full_player();
        }
    }
}

impl eframe::App for LivTveeApp {
    /// Transparent: the window's rounded shape is painted in `paint_window_background`.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Glass only when the user wants it and Windows' "Transparency effects" is on.
        let want_acrylic =
            self.settings.window_acrylic && system_prefs().transparency && !self.window_fullscreen;
        if self.applied_acrylic_setting != Some(want_acrylic) {
            self.applied_acrylic_setting = Some(want_acrylic);
            self.window_corners_applied = true;
            self.acrylic = crate::webview_drm::apply_window_frame_style(frame, want_acrylic);
        }
        self.update_wash_target();
        self.paint_window_background(ctx);
        self.drm_target_rect = None;
        self.video_rect = None;
        self.drm_target_rounded = false;
        self.handle_drm_ipc(ctx);

        if ctx.input(|i| i.key_pressed(egui::Key::F11))
            || (!ctx.wants_keyboard_input()
                && self.player_open
                && ctx.input(|i| i.key_pressed(egui::Key::F)))
        {
            self.toggle_fullscreen(ctx);
        }
        if !self.search_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.window_fullscreen {
                self.set_fullscreen(ctx, false);
            } else if self.player_open && !ctx.wants_keyboard_input() {
                self.player_open = false;
            }
        }
        self.handle_messages(ctx);
        self.poll_jio_session(ctx);
        // A site would keep playing out of sight, so leaving its page closes it.
        if self.active_tab != Tab::Streaming || self.player_open {
            self.close_streaming_site(ctx);
        }
        // Typing meant for a site must never change the channel.
        if self.streaming_site.is_none() {
            self.handle_global_shortcuts(ctx);
        }
        self.tick_channel_digits(ctx);
        if let (Some(ch), PlayerStatus::Error(_)) =
            (self.selected_channel.clone(), self.player.status())
        {
            if ch.provider == Provider::Iptv && !self.player.is_drm_external {
                self.mark_stream_dead(&ch);
            }
        }
        self.tick_sleep_timer(ctx);
        self.tick_reminders(ctx);
        self.persist_player_audio(ctx);
        if let Some(id) = self.autoplay_id.clone() {
            let found = self
                .jio_channels
                .iter()
                .chain(self.samsung_channels.iter())
                .chain(self.iptv_channels.iter())
                .find(|c| c.id == id)
                .cloned();
            if let Some(ch) = found {
                self.autoplay_id = None;
                if ch.provider != Provider::JioTv || self.creds.is_logged_in() {
                    self.play_channel(ch, false, false, true, ctx);
                }
            } else if !self.loading_samsung
                && !self.loading_jio
                && !self.loading_iptv
                && !(self.samsung_channels.is_empty() && self.jio_channels.is_empty())
            {
                // Lists are in and the channel is gone: stop looking for it.
                self.autoplay_id = None;
            }
        }
        self.logos.poll(ctx);

        if self.window_fullscreen {
            self.render_fullscreen_player(ctx);
            self.render_search_modal(ctx);
            self.render_toast_popup(ctx);
            self.render_channel_digits_overlay(ctx);
            self.render_shortcuts_overlay(ctx);
            self.sync_embedded_drm(ctx, frame);
            return;
        }

        // Custom Borderless Title Bar + Window Resize Handles
        self.render_window_resize_handles(ctx);
        self.render_custom_titlebar(ctx);

        // Floating Rounded Left SideNavBar
        let window_w = ctx.screen_rect().width();
        let collapsed = self.sidebar_is_collapsed(window_w);
        // Glide between the icon rail and the full sidebar: decelerate into the resting
        // state in both directions (reversing mid-way continues from where it is).
        // Spring (damping 1.0, response 0.38 s): a reversal mid-flight carries its velocity
        // through instead of stopping dead and restarting.
        let open_p = spring(
            ctx,
            egui::Id::new("sidebar_open_p"),
            if collapsed { 0.0 } else { 1.0 },
            0.38,
        )
        .clamp(0.0, 1.0);
        let side_w = egui::lerp(88.0..=fluid(window_w, 1180.0, 1920.0, 232.0, 260.0), open_p);
        egui::SidePanel::left("livtvee_sidebar")
            .resizable(false)
            .exact_width(side_w)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::symmetric(12, 12)),
            )
            .show(ctx, |ui| {
                self.render_sidebar(ui, ctx, open_p, collapsed);
            });

        // Page padding grows with the window: tight on small screens, roomy on large ones.
        let page_pad_x = fluid(window_w, 840.0, 1920.0, 14.0, 32.0) as i8;

        // TopNavBar
        egui::TopBottomPanel::top("livtvee_topbar")
            .frame(
                egui::Frame::NONE
                    .fill(Color32::TRANSPARENT)
                    .stroke(egui::Stroke::NONE)
                    .inner_margin(egui::Margin::symmetric(page_pad_x, 12)),
            )
            .show(ctx, |ui| {
                self.render_topbar(ui, ctx);
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(if self.player_open {
                        egui::Margin::ZERO
                    } else {
                        egui::Margin::symmetric(page_pad_x, 12)
                    }),
            )
            .show(ctx, |ui| {
                if self.player_open {
                    self.render_live_player(ui, ctx);
                    return;
                }

                // Page transition: fade in while rising a few pixels.
                let t = if system_prefs().reduce_motion {
                    1.0
                } else {
                    ease_out(self.page_changed_at.elapsed().as_secs_f32() / 0.32)
                };
                if t < 1.0 {
                    ui.multiply_opacity(t);
                    ui.add_space((1.0 - t) * 18.0);
                    ctx.request_repaint();
                }

                self.render_session_banner(ui);
                match self.active_tab {
                    Tab::Home => self.render_home(ui, ctx),
                    Tab::Iptv if self.iptv_channels.is_empty() => self.render_iptv_empty(ui, ctx),
                    Tab::JioTv | Tab::Samsung | Tab::Hd | Tab::Iptv => {
                        self.render_channels_split(ui, ctx)
                    }
                    Tab::Streaming => self.render_streaming(ui, ctx),
                    Tab::Favourites => self.render_favourites(ui, ctx),
                    Tab::Guide => {
                        self.guide.reminders = self
                            .settings
                            .reminders
                            .iter()
                            .map(|r| (r.channel_id.clone(), r.start_ms))
                            .collect();
                        let pool = self.all_channels();
                        let act = render_guide_screen(
                            ui,
                            ctx,
                            &mut self.guide,
                            &pool,
                            &self.settings.favorites,
                            self.selected_channel.as_ref(),
                            &self.epg_cache,
                            &self.epg_inflight,
                            &mut self.logos,
                        );
                        match act {
                            GuideAction::None => {}
                            GuideAction::WatchLive(ch) => {
                                self.play_channel(ch, false, false, true, ctx);
                            }
                            GuideAction::WatchCatchup(ch, prog) => {
                                self.play_jio_catchup(ch, &prog, false, ctx);
                            }
                            GuideAction::ToggleReminder(ch, prog) => {
                                self.toggle_reminder(&ch, &prog)
                            }
                            GuideAction::RequestEpgBatch(reqs) => {
                                for (ch, off) in reqs {
                                    self.load_channel_epg(&ch, off, ctx);
                                }
                            }
                        }
                    }
                    Tab::Settings => {
                        let session_view = if self.session_check_inflight {
                            SessionView::Checking
                        } else if self.session_unreachable.is_some() {
                            SessionView::Unreachable
                        } else if let Some(t) = self.session_verified_at {
                            SessionView::Verified(t.elapsed().as_secs())
                        } else {
                            SessionView::NotChecked
                        };
                        let quality_rows: Vec<QualityRow> = self
                            .proxy
                            .quality_reports_snapshot()
                            .into_iter()
                            .map(|(key, rep)| {
                                let name = self
                                    .jio_channels
                                    .iter()
                                    .chain(self.samsung_channels.iter())
                                    .find(|c| c.id == key)
                                    .map(|c| c.name.clone())
                                    .unwrap_or(key);
                                let (status, color, _, detail) = quality_summary(&rep);
                                QualityRow {
                                    channel: name,
                                    detail,
                                    status,
                                    good: color == GREEN,
                                }
                            })
                            .collect();
                        let act = render_settings_screen(
                            ui,
                            &mut self.settings_section,
                            &mut self.settings,
                            &self.creds,
                            &self.proxy.base_url(),
                            &self.store.data_dir().display().to_string(),
                            self.jio_channels.len(),
                            self.samsung_channels.len(),
                            session_view,
                            &quality_rows,
                            &IptvView {
                                countries: &self.iptv_countries,
                                channel_count: self.iptv_channels.len(),
                                loading: self.loading_iptv,
                                offline_count: self.dead_streams.len(),
                                guide_loading: self.loading_iptv_guide,
                                guide_matched: self.iptv_guide_matched,
                            },
                        );
                        match act {
                            SettingsAction::None => {}
                            SettingsAction::RefreshChannels => {
                                self.refresh_samsung(ctx);
                                self.refresh_jio(ctx);
                            }
                            SettingsAction::ClearFavourites => {
                                self.settings.favorites.clear();
                                let _ = self.store.save_settings(&self.settings);
                                let proxy = self.proxy.clone();
                                self.rt.spawn(async move {
                                    proxy.set_favorites(Vec::new()).await;
                                });
                            }
                            SettingsAction::ClearRecent => {
                                self.settings.recent.clear();
                                let _ = self.store.save_settings(&self.settings);
                            }
                            SettingsAction::SaveSettings => {
                                let _ = self.store.save_settings(&self.settings);
                            }
                            SettingsAction::OpenSignIn => self.switch_tab(Tab::SignIn),
                            SettingsAction::SaveAndRefreshIptv => {
                                let _ = self.store.save_settings(&self.settings);
                                self.dead_streams.clear();
                                self.refresh_iptv(ctx);
                            }
                            SettingsAction::RemoveReminder(i) => {
                                if i < self.settings.reminders.len() {
                                    self.settings.reminders.remove(i);
                                    let _ = self.store.save_settings(&self.settings);
                                }
                            }
                            SettingsAction::CheckSession => self.start_session_check(ctx),
                            SettingsAction::OpenDataDir => {
                                let _ = open::that(self.store.data_dir());
                            }
                            SettingsAction::Logout => {
                                self.auth_busy = true;
                                let jio = self.jiotv.clone();
                                let tx = self.tx.clone();
                                let ctx = ctx.clone();
                                self.rt.spawn(async move {
                                    let _ = jio.logout().await;
                                    let _ = tx.send(UiMsg::LoggedOut);
                                    ctx.request_repaint();
                                });
                            }
                        }
                    }
                    Tab::SignIn => {
                        let act = render_sign_in_screen(
                            ui,
                            &mut self.phone_input,
                            &mut self.otp_input,
                            self.otp_sent,
                            self.device_limit_pending,
                            self.auth_busy,
                            self.auth_message.as_ref(),
                        );
                        match act {
                            SignInAction::None => {}
                            SignInAction::SendOtp(phone) => {
                                self.auth_busy = true;
                                self.auth_message = None;
                                let jio = self.jiotv.clone();
                                let tx = self.tx.clone();
                                let ctx = ctx.clone();
                                self.rt.spawn(async move {
                                    let res = jio.send_otp(&phone).await;
                                    let _ = tx.send(UiMsg::OtpSent(res));
                                    ctx.request_repaint();
                                });
                            }
                            SignInAction::VerifyOtp(phone, otp) => {
                                self.auth_busy = true;
                                self.auth_message = None;
                                let jio = self.jiotv.clone();
                                let tx = self.tx.clone();
                                let ctx = ctx.clone();
                                self.rt.spawn(async move {
                                    let res = jio.verify_otp(&phone, &otp).await;
                                    let _ = tx.send(UiMsg::OtpVerified(res));
                                    ctx.request_repaint();
                                });
                            }
                            SignInAction::ExpireOtherDevices => {
                                self.auth_busy = true;
                                let jio = self.jiotv.clone();
                                let tx = self.tx.clone();
                                let ctx = ctx.clone();
                                self.rt.spawn(async move {
                                    let res = jio.expire_other_devices_and_finish().await;
                                    let _ = tx.send(UiMsg::ExpireDevicesDone(res));
                                    ctx.request_repaint();
                                });
                            }
                            SignInAction::ContinueFree => {
                                self.switch_tab(Tab::Samsung);
                            }
                            SignInAction::ChangeNumber => {
                                self.otp_sent = false;
                                self.device_limit_pending = false;
                                self.otp_input.clear();
                                self.auth_message = None;
                            }
                        }
                    }
                }
            });

        self.render_pip_mini_player(ctx);
        self.render_toast_popup(ctx);
        self.render_search_modal(ctx);
        self.render_channel_digits_overlay(ctx);
        self.render_shortcuts_overlay(ctx);
        self.sync_embedded_drm(ctx, frame);
    }
}

impl LivTveeApp {
    /// Corner radius of the app window: rounded when floating, square when maximized/fullscreen.
    fn window_radius(&self, ctx: &egui::Context) -> u8 {
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        if maximized || fullscreen || self.window_fullscreen {
            0
        } else if self.acrylic {
            // Windows rounds an acrylic window itself (8 px); match it.
            8
        } else {
            WINDOW_RADIUS
        }
    }

    /// The window itself: one rounded rectangle behind every panel, with a hairline edge.
    fn paint_window_background(&self, ctx: &egui::Context) {
        let r = self.window_radius(ctx) as f32;
        let rect = ctx.screen_rect();
        let p = ctx.layer_painter(egui::LayerId::background());
        p.rect_filled(rect, r, if self.acrylic { BG_OVER_ACRYLIC } else { BG });

        // Artwork-tinted wash, cross-fading to the newly focused channel's colours.
        let k = ease_out(self.wash_at.elapsed().as_secs_f32() / 0.9);
        let mix = |a: Color32, b: Color32| {
            Color32::from_rgb(
                (a.r() as f32 + (b.r() as f32 - a.r() as f32) * k) as u8,
                (a.g() as f32 + (b.g() as f32 - a.g() as f32) * k) as u8,
                (a.b() as f32 + (b.b() as f32 - a.b() as f32) * k) as u8,
            )
        };
        let colors = [
            mix(self.wash_from[0], self.wash_to[0]),
            mix(self.wash_from[1], self.wash_to[1]),
        ];
        let clip = p.with_clip_rect(rect.shrink(r * 0.3));
        paint_artwork_wash(
            &clip,
            rect,
            colors,
            if self.player_open { 0.5 } else { 1.0 },
        );
        if k < 1.0 {
            ctx.request_repaint();
        }
        if r > 0.0 && !self.acrylic {
            p.rect_stroke(
                rect,
                r,
                egui::Stroke::new(1.0_f32, BORDER_SUBTLE),
                egui::StrokeKind::Inside,
            );
        }
    }

    /// Point the backdrop wash at the selected channel's artwork colours.
    fn update_wash_target(&mut self) {
        let target = self
            .selected_channel
            .as_ref()
            .and_then(|c| self.logos.palette(&c.logo_url))
            .unwrap_or(DEFAULT_WASH);
        if target != self.wash_to {
            // Start from wherever the current fade has got to.
            let k = ease_out(self.wash_at.elapsed().as_secs_f32() / 0.9);
            let mix = |a: Color32, b: Color32| {
                Color32::from_rgb(
                    (a.r() as f32 + (b.r() as f32 - a.r() as f32) * k) as u8,
                    (a.g() as f32 + (b.g() as f32 - a.g() as f32) * k) as u8,
                    (a.b() as f32 + (b.b() as f32 - a.b() as f32) * k) as u8,
                )
            };
            self.wash_from = [
                mix(self.wash_from[0], self.wash_to[0]),
                mix(self.wash_from[1], self.wash_to[1]),
            ];
            self.wash_to = target;
            self.wash_at = Instant::now();
        }
    }

    fn render_custom_titlebar(&mut self, ctx: &egui::Context) {
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let now_ms = Utc::now().timestamp_millis();
        let playing = if self.player_open {
            self.selected_channel.clone()
        } else {
            None
        };
        let programme = playing.as_ref().and_then(|c| {
            self.epg_cache
                .get(&c.id)
                .and_then(|l| l.iter().find(|p| p.is_live_at(now_ms)))
                .map(|p| p.title.clone())
        });
        let page_title = match self.active_tab {
            Tab::Home => "Discover",
            Tab::JioTv => "JioTV",
            Tab::Samsung => "Samsung TV+",
            Tab::Iptv => "Free IPTV",
            Tab::Hd => "HD Channels",
            Tab::Guide => "TV Guide",
            Tab::Streaming => self.streaming_site.map_or("Streaming", |s| s.name),
            Tab::Favourites => "Favourites",
            Tab::Settings => "Settings",
            Tab::SignIn => "Sign In",
        };

        // See-through bar: the window glass runs to the top edge. The sidebar carries the
        // brand, so the bar holds only where you are and the window controls.
        egui::TopBottomPanel::top("livtvee_titlebar")
            .frame(
                egui::Frame::NONE
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 10,
                        top: 8,
                        bottom: 4,
                    }),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                let bar_h = 30.0;
                let (bar, drag_resp) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), bar_h),
                    egui::Sense::click_and_drag(),
                );
                if drag_resp.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                // Window controls: one dark-glass capsule, right.
                let btn = 26.0;
                let cap_w = btn * 3.0 + 4.0 * 2.0 + 6.0;
                let cap = egui::Rect::from_min_size(
                    egui::pos2(bar.right() - cap_w, bar.center().y - (btn + 6.0) * 0.5),
                    egui::vec2(cap_w, btn + 6.0),
                );
                ui.painter().rect_filled(
                    cap,
                    999.0,
                    Color32::from_rgba_premultiplied(12, 12, 16, 150),
                );
                let mut cui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(cap.shrink(3.0))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                cui.spacing_mut().item_spacing.x = 4.0;
                if draw_window_button(&mut cui, WindowButton::Minimize, btn, "Minimise") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                let (kind, tip) = if is_maximized {
                    (WindowButton::Restore, "Restore")
                } else {
                    (WindowButton::Maximize, "Maximise")
                };
                if draw_window_button(&mut cui, kind, btn, tip) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                }
                if draw_window_button(&mut cui, WindowButton::Close, btn, "Close") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }

                // Centre: now-playing capsule, or the page name.
                let p = ui.painter();
                if let Some(ch) = &playing {
                    let name_g = p.layout_no_wrap(
                        ch.name.clone(),
                        egui::FontId::new(12.5, semibold()),
                        TEXT,
                    );
                    let prog_g = programme.as_ref().map(|t| {
                        // One line; long titles end in "…".
                        let max_chars = ((bar.width() * 0.32) / 6.5).max(16.0) as usize;
                        let short = if t.chars().count() > max_chars {
                            format!(
                                "{}…",
                                t.chars()
                                    .take(max_chars.saturating_sub(1))
                                    .collect::<String>()
                                    .trim_end()
                            )
                        } else {
                            t.clone()
                        };
                        p.layout_no_wrap(short, egui::FontId::proportional(12.0), TEXT2)
                    });
                    let logo_w = 18.0;
                    let mut w = 10.0 + logo_w + 8.0 + 6.0 + 8.0 + name_g.size().x + 12.0;
                    if let Some(g) = &prog_g {
                        w += 14.0 + g.size().x.min((bar.width() * 0.32).max(120.0));
                    }
                    let max_w = (bar.width() - cap_w * 2.0 - 40.0).max(160.0);
                    let w = w.min(max_w);
                    let pill = egui::Rect::from_center_size(bar.center(), egui::vec2(w, 26.0));
                    p.rect_filled(
                        pill,
                        999.0,
                        Color32::from_rgba_premultiplied(12, 12, 16, 150),
                    );
                    let clip = p.with_clip_rect(pill.shrink(1.0));
                    let mut x = pill.left() + 10.0;
                    let logo_r = egui::Rect::from_min_size(
                        egui::pos2(x, pill.center().y - 9.0),
                        egui::vec2(18.0, 18.0),
                    );
                    let tex = self.logos.get_or_fetch(&ch.logo_url, ctx);
                    paint_square_artwork_tile(&clip, logo_r, ch, tex, 5.0, false);
                    x += logo_w + 8.0;
                    clip.circle_filled(egui::pos2(x + 3.0, pill.center().y), 3.0, LIVE_RED);
                    x += 6.0 + 8.0;
                    clip.galley(
                        egui::pos2(x, pill.center().y - name_g.size().y * 0.5),
                        name_g.clone(),
                        TEXT,
                    );
                    x += name_g.size().x;
                    if let Some(g) = prog_g {
                        clip.circle_filled(egui::pos2(x + 7.0, pill.center().y), 1.5, DIM);
                        x += 14.0;
                        clip.galley(egui::pos2(x, pill.center().y - g.size().y * 0.5), g, TEXT2);
                    }
                } else {
                    p.text(
                        bar.center(),
                        egui::Align2::CENTER_CENTER,
                        page_title,
                        egui::FontId::new(13.0, semibold()),
                        TEXT2,
                    );
                }
            });
    }

    fn render_window_resize_handles(&self, ctx: &egui::Context) {
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if is_maximized || self.window_fullscreen {
            return;
        }
        let screen = ctx.screen_rect();
        let edge = 5.0_f32;
        let corner = 12.0_f32;

        let (hover_pos, primary_pressed) =
            ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_pressed()));
        let Some(pos) = hover_pos else {
            return;
        };

        let left = (pos.x - screen.left()).abs() <= edge;
        let right = (screen.right() - pos.x).abs() <= edge;
        let top = (pos.y - screen.top()).abs() <= edge;
        let bottom = (screen.bottom() - pos.y).abs() <= edge;

        let c_left = (pos.x - screen.left()).abs() <= corner;
        let c_right = (screen.right() - pos.x).abs() <= corner;
        let c_top = (pos.y - screen.top()).abs() <= corner;
        let c_bottom = (screen.bottom() - pos.y).abs() <= corner;

        let dir_and_cursor = if (left || c_left) && (top || c_top) && (left || top) {
            Some((
                egui::ResizeDirection::NorthWest,
                egui::CursorIcon::ResizeNwSe,
            ))
        } else if (right || c_right) && (top || c_top) && (right || top) {
            Some((
                egui::ResizeDirection::NorthEast,
                egui::CursorIcon::ResizeNeSw,
            ))
        } else if (left || c_left) && (bottom || c_bottom) && (left || bottom) {
            Some((
                egui::ResizeDirection::SouthWest,
                egui::CursorIcon::ResizeNeSw,
            ))
        } else if (right || c_right) && (bottom || c_bottom) && (right || bottom) {
            Some((
                egui::ResizeDirection::SouthEast,
                egui::CursorIcon::ResizeNwSe,
            ))
        } else if left {
            Some((
                egui::ResizeDirection::West,
                egui::CursorIcon::ResizeHorizontal,
            ))
        } else if right {
            Some((
                egui::ResizeDirection::East,
                egui::CursorIcon::ResizeHorizontal,
            ))
        } else if top {
            Some((
                egui::ResizeDirection::North,
                egui::CursorIcon::ResizeVertical,
            ))
        } else if bottom {
            Some((
                egui::ResizeDirection::South,
                egui::CursorIcon::ResizeVertical,
            ))
        } else {
            None
        };

        if let Some((dir, icon)) = dir_and_cursor {
            ctx.set_cursor_icon(icon);
            if primary_pressed {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    }
}

// ---- Playback quality-of-life: shortcuts, channel numbers, sleep timer, saved volume ----
impl LivTveeApp {
    /// Keyboard shortcuts that work anywhere in the app (not while typing in a text field).
    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        if self.search_open || ctx.wants_keyboard_input() {
            return;
        }
        let watching = self.player_open || self.window_fullscreen;
        let playing = self.has_active_playback();
        let (up, down, space, mute, vol_up, vol_down, back, typed) = ctx.input(|i| {
            let typed: String = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect();
            (
                i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::PageUp),
                i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::PageDown),
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::M),
                i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals),
                i.key_pressed(egui::Key::Minus),
                i.key_pressed(egui::Key::Backspace),
                typed,
            )
        });

        if watching && up {
            self.step_channel(-1, ctx);
        }
        if watching && down {
            self.step_channel(1, ctx);
        }
        if playing && space && !self.player.is_drm_external {
            self.player.toggle_pause();
            self.hud_last_active = Instant::now();
        }
        if playing && mute {
            self.player.set_muted(!self.player.is_muted());
            self.hud_last_active = Instant::now();
        }
        if playing && (vol_up || vol_down) {
            let step = if vol_up { 0.05 } else { -0.05 };
            self.player.set_volume(self.player.volume() + step);
            if vol_up {
                self.player.set_muted(false);
            }
            self.hud_last_active = Instant::now();
        }
        if back {
            if !self.channel_digits.is_empty() {
                self.channel_digits.pop();
                self.channel_digits_at = Instant::now();
            } else {
                self.play_previous_channel(ctx);
            }
        }
        for c in typed.chars() {
            if c.is_ascii_digit() && self.channel_digits.len() < 4 {
                self.channel_digits.push(c);
                self.channel_digits_at = Instant::now();
            } else if c == '?' {
                self.show_shortcuts = !self.show_shortcuts;
            }
        }
    }

    /// Play the typed channel number once no digit has come in for a moment.
    fn tick_channel_digits(&mut self, ctx: &egui::Context) {
        if !self.channel_digits.is_empty() {
            if self.channel_digits_at.elapsed().as_secs_f32() >= CHANNEL_DIGITS_IDLE_SECS {
                let digits = std::mem::take(&mut self.channel_digits);
                if let Ok(n) = digits.parse::<i32>() {
                    self.play_channel_number(n, ctx);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
    }

    fn play_previous_channel(&mut self, ctx: &egui::Context) {
        let Some(id) = self.prev_channel_id.clone() else {
            return;
        };
        if let Some(ch) = self.all_channels_map().remove(&id) {
            self.play_channel(ch, false, false, self.player_open, ctx);
        }
    }

    /// Play the channel with this number, preferring the provider currently in view.
    fn play_channel_number(&mut self, n: i32, ctx: &egui::Context) {
        let prefer = self
            .selected_channel
            .as_ref()
            .map(|c| c.provider)
            .unwrap_or(match self.active_tab {
                Tab::Samsung => Provider::SamsungTvPlus,
                Tab::Iptv => Provider::Iptv,
                _ => Provider::JioTv,
            });
        let all = self.all_channels();
        let found = all
            .iter()
            .find(|c| c.provider == prefer && c.channel_no == Some(n))
            .or_else(|| all.iter().find(|c| c.channel_no == Some(n)))
            .cloned();
        match found {
            Some(ch) => self.play_channel(ch, false, false, self.player_open, ctx),
            None => self.set_toast(format!("No channel {n}.")),
        }
    }

    fn render_channel_digits_overlay(&self, ctx: &egui::Context) {
        if self.channel_digits.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::new("livtvee_channel_digits"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-28.0, 64.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(Color32::from_black_alpha(200))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::symmetric(18, 10))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("CH {}", self.channel_digits))
                                .size(34.0)
                                .strong()
                                .family(semibold())
                                .monospace()
                                .color(Color32::WHITE),
                        );
                    });
            });
    }

    fn render_shortcuts_overlay(&mut self, ctx: &egui::Context) {
        if !self.show_shortcuts {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_shortcuts = false;
            return;
        }
        const ROWS: &[(&str, &str)] = &[
            (
                "↑ / ↓  ·  PgUp / PgDn",
                "Previous / next channel (in the player)",
            ),
            ("0 – 9", "Type a channel number"),
            ("Backspace", "Back to the previous channel"),
            ("Space", "Pause / resume"),
            ("M", "Mute"),
            ("+ / −", "Volume up / down"),
            ("F  ·  F11", "Fullscreen"),
            ("Ctrl + K", "Search channels"),
            ("Esc", "Close the player or this panel"),
            ("?", "Show / hide these shortcuts"),
        ];
        let mut open = true;
        egui::Window::new("Keyboard shortcuts")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut open)
            .frame(
                egui::Frame::NONE
                    .fill(POPOVER)
                    .stroke(egui::Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(18.0)
                    .inner_margin(egui::Margin::symmetric(22, 18)),
            )
            .show(ctx, |ui| {
                egui::Grid::new("shortcut_grid")
                    .num_columns(2)
                    .spacing(egui::vec2(28.0, 10.0))
                    .show(ui, |ui| {
                        for (keys, what) in ROWS {
                            ui.label(
                                RichText::new(*keys)
                                    .monospace()
                                    .size(13.0)
                                    .strong()
                                    .family(semibold())
                                    .color(TEXT),
                            );
                            ui.label(RichText::new(*what).size(13.0).color(TEXT2));
                            ui.end_row();
                        }
                    });
            });
        if !open {
            self.show_shortcuts = false;
        }
    }

    /// Apply a sleep-timer choice: a fixed number of minutes, or the end of the programme on now.
    fn set_sleep_choice(&mut self, choice: SleepChoice) {
        self.sleep_choice = choice;
        self.sleep_warned = false;
        self.sleep_deadline = match choice {
            SleepChoice::Off => None,
            SleepChoice::Minutes(m) => Some(Instant::now() + Duration::from_secs(m * 60)),
            SleepChoice::EndOfProgramme => {
                let now_ms = chrono::Utc::now().timestamp_millis();
                let end_ms = self.selected_channel.as_ref().and_then(|ch| {
                    self.epg_cache
                        .get(&ch.id)
                        .and_then(|progs| progs.iter().find(|p| p.is_live_at(now_ms)))
                        .map(|p| p.end_ms)
                });
                match end_ms {
                    Some(end) if end > now_ms => {
                        Some(Instant::now() + Duration::from_millis((end - now_ms) as u64))
                    }
                    _ => {
                        self.set_toast(
                            "No guide info for this programme, so the sleep timer is off.",
                        );
                        self.sleep_choice = SleepChoice::Off;
                        None
                    }
                }
            }
        };
    }

    fn cycle_sleep_timer(&mut self) {
        let idx = SLEEP_CYCLE
            .iter()
            .position(|c| *c == self.sleep_choice)
            .unwrap_or(0);
        self.set_sleep_choice(SLEEP_CYCLE[(idx + 1) % SLEEP_CYCLE.len()]);
    }

    /// Short label for the sleep button: "Sleep", or the time left ("23m").
    fn sleep_label(&self) -> String {
        match self.sleep_deadline {
            None => "Sleep".to_string(),
            Some(d) => {
                let left = d.saturating_duration_since(Instant::now()).as_secs();
                if left >= 60 {
                    format!("{}m", left.div_ceil(60))
                } else {
                    format!("{left}s")
                }
            }
        }
    }

    fn tick_sleep_timer(&mut self, ctx: &egui::Context) {
        let Some(deadline) = self.sleep_deadline else {
            return;
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.sleep_deadline = None;
            self.sleep_choice = SleepChoice::Off;
            self.sleep_warned = false;
            if self.has_active_playback() {
                self.stop_playback();
                self.set_fullscreen(ctx, false);
                self.player_open = false;
                self.set_toast("Sleep timer: playback stopped.");
            }
            return;
        }
        if !self.sleep_warned && left <= Duration::from_secs(60) {
            self.sleep_warned = true;
            self.toast = Some(ToastNotice::with_action(
                "Sleep timer",
                "Playback stops in one minute.",
                "Keep watching",
                ToastAction::KeepWatching,
                60.0,
            ));
        }
        ctx.request_repaint_after(left.min(Duration::from_secs(1)));
    }

    /// Keep the saved volume and mute in step with the player, writing settings once changes settle.
    fn persist_player_audio(&mut self, ctx: &egui::Context) {
        let vol = self.player.volume();
        let muted = self.player.is_muted();
        if (vol - self.settings.volume).abs() > f32::EPSILON || muted != self.settings.muted {
            self.settings.volume = vol;
            self.settings.muted = muted;
            self.settings_save_at = Some(Instant::now());
        }
        if let Some(t) = self.settings_save_at {
            if t.elapsed().as_secs_f32() >= SETTINGS_SAVE_DEBOUNCE_SECS {
                self.settings_save_at = None;
                let _ = self.store.save_settings(&self.settings);
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
    }

    fn has_reminder(&self, channel_id: &str, start_ms: i64) -> bool {
        self.settings
            .reminders
            .iter()
            .any(|r| r.channel_id == channel_id && r.start_ms == start_ms)
    }

    fn toggle_reminder(&mut self, ch: &Channel, prog: &EpgProgram) {
        let before = self.settings.reminders.len();
        self.settings
            .reminders
            .retain(|r| !(r.channel_id == ch.id && r.start_ms == prog.start_ms));
        if self.settings.reminders.len() == before {
            if prog.start_ms <= Utc::now().timestamp_millis() {
                return;
            }
            self.settings.reminders.push(Reminder {
                channel_id: ch.id.clone(),
                channel_name: ch.name.clone(),
                title: prog.title.clone(),
                start_ms: prog.start_ms,
            });
            self.settings.reminders.sort_by_key(|r| r.start_ms);
            let when = Local
                .timestamp_millis_opt(prog.start_ms)
                .single()
                .map(|t| t.format("%a %H:%M").to_string())
                .unwrap_or_default();
            self.set_toast(format!(
                "Reminder set: {} on {} ({when}).",
                prog.title, ch.name
            ));
        }
        let _ = self.store.save_settings(&self.settings);
    }

    /// Raise reminders whose programme starts within the next minute (or started while we were
    /// busy, up to 10 minutes ago), then forget them.
    fn tick_reminders(&mut self, ctx: &egui::Context) {
        if self.settings.reminders.is_empty() {
            return;
        }
        let now_ms = Utc::now().timestamp_millis();
        let due_at = now_ms + 60_000;
        let Some(idx) = self
            .settings
            .reminders
            .iter()
            .position(|r| r.start_ms <= due_at)
        else {
            let next = self
                .settings
                .reminders
                .iter()
                .map(|r| r.start_ms)
                .min()
                .unwrap_or(due_at);
            ctx.request_repaint_after(Duration::from_millis(
                ((next - due_at).max(0) as u64).min(30_000),
            ));
            return;
        };
        let r = self.settings.reminders.remove(idx);
        let _ = self.store.save_settings(&self.settings);
        if r.start_ms < now_ms - 10 * 60_000 {
            return; // Long gone (the app was closed): drop it quietly.
        }
        let starts = if r.start_ms > now_ms {
            "starts in a minute"
        } else {
            "has started"
        };
        self.toast = Some(ToastNotice::with_action(
            "Reminder",
            &format!("{} {starts} on {}.", r.title, r.channel_name),
            "Watch now",
            ToastAction::WatchChannel(r.channel_id.clone()),
            120.0,
        ));
        if !ctx.input(|i| i.focused) {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        ctx.request_repaint();
    }

    fn run_toast_action(&mut self, action: ToastAction, ctx: &egui::Context) {
        match action {
            ToastAction::KeepWatching => self.set_sleep_choice(SleepChoice::Off),
            ToastAction::WatchChannel(id) => {
                if let Some(ch) = self.all_channels_map().remove(&id) {
                    self.play_channel(ch, false, false, true, ctx);
                }
            }
        }
    }
}

fn with_alpha(c: Color32, alpha_scale: f32) -> Color32 {
    let a = ((c.a() as f32) * alpha_scale.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Builds a multi-stop vertical black scrim gradient mesh for borderless video HUD fades.
fn build_vertical_scrim_mesh(
    rect: egui::Rect,
    stops: &[(f32, u8)],
    alpha_scale: f32,
) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let a = alpha_scale.clamp(0.0, 1.0);
    for (idx, &(t, alpha)) in stops.iter().enumerate() {
        let y = egui::lerp(rect.top()..=rect.bottom(), t.clamp(0.0, 1.0));
        let c = Color32::from_black_alpha(((alpha as f32) * a).round() as u8);
        mesh.colored_vertex(egui::pos2(rect.left(), y), c);
        mesh.colored_vertex(egui::pos2(rect.right(), y), c);
        if idx > 0 {
            let base = (idx as u32 - 1) * 2;
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 3, base + 2);
        }
    }
    mesh
}

/// Draws `tex` stretched over `rect`, fading to nothing toward the edges (an ambient glow).
fn paint_textured_vignette(
    painter: &egui::Painter,
    tex: egui::TextureId,
    rect: egui::Rect,
    strength: f32,
) {
    let n = 12u32;
    let mut mesh = egui::Mesh::with_texture(tex);
    for j in 0..=n {
        for i in 0..=n {
            let u = i as f32 / n as f32;
            let v = j as f32 / n as f32;
            // 1 in the middle, easing to 0 at every edge.
            let edge = (u.min(1.0 - u) * 2.0)
                .min(v.min(1.0 - v) * 2.0)
                .clamp(0.0, 1.0);
            let e = edge * edge * (3.0 - 2.0 * edge);
            let k = (255.0 * strength * e) as u8;
            mesh.vertices.push(egui::epaint::Vertex {
                pos: egui::pos2(
                    egui::lerp(rect.left()..=rect.right(), u),
                    egui::lerp(rect.top()..=rect.bottom(), v),
                ),
                uv: egui::pos2(u, v),
                color: Color32::from_rgba_premultiplied(k, k, k, k),
            });
        }
    }
    for j in 0..n {
        for i in 0..n {
            let a = j * (n + 1) + i;
            mesh.add_triangle(a, a + 1, a + n + 2);
            mesh.add_triangle(a, a + n + 2, a + n + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Vertical gradient over `rect`, trimmed to the rounded corners (radius `r`) of `outer` so it
/// never spills past a rounded video frame.
fn paint_vertical_scrim(
    painter: &egui::Painter,
    rect: egui::Rect,
    stops: &[(f32, u8)],
    alpha_scale: f32,
    outer: egui::Rect,
    r: f32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 || stops.len() < 2 {
        return;
    }
    if r <= 0.5 {
        painter.add(egui::Shape::mesh(build_vertical_scrim_mesh(
            rect,
            stops,
            alpha_scale,
        )));
        return;
    }
    let alpha_at = |t: f32| -> f32 {
        for w in stops.windows(2) {
            let ((t0, a0), (t1, a1)) = (w[0], w[1]);
            if t <= t1 {
                let f = if t1 > t0 {
                    ((t - t0) / (t1 - t0)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                return a0 as f32 + (a1 as f32 - a0 as f32) * f;
            }
        }
        stops.last().map(|s| s.1 as f32).unwrap_or(0.0)
    };
    let inset_at = |y: f32| -> f32 {
        let d = (y - outer.top()).min(outer.bottom() - y);
        if d >= r {
            0.0
        } else {
            let k = r - d.max(0.0);
            r - (r * r - k * k).max(0.0).sqrt()
        }
    };
    let mut ys: Vec<f32> = stops
        .iter()
        .map(|s| egui::lerp(rect.top()..=rect.bottom(), s.0))
        .collect();
    let mut y = rect.top();
    while y <= rect.bottom() {
        if inset_at(y) > 0.0 {
            ys.push(y);
        }
        y += 1.5;
    }
    ys.push(rect.bottom());
    ys.sort_by(|a, b| a.total_cmp(b));
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.25);
    let a = alpha_scale.clamp(0.0, 1.0);
    let mut mesh = egui::Mesh::default();
    for (i, &y) in ys.iter().enumerate() {
        let t = (y - rect.top()) / rect.height();
        let c = Color32::from_black_alpha((alpha_at(t) * a).round() as u8);
        let ins = inset_at(y);
        mesh.colored_vertex(egui::pos2(rect.left() + ins, y), c);
        mesh.colored_vertex(egui::pos2(rect.right() - ins, y), c);
        if i > 0 {
            let b = (i as u32 - 1) * 2;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn draw_flat_icon_btn(
    ui: &mut egui::Ui,
    icon: Icon,
    hit_size: f32,
    icon_size: f32,
    icon_color: Color32,
    alpha_scale: f32,
    tooltip: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(hit_size, hit_size), egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    let rect = press_rect(ui.ctx(), &resp, rect);
    let a = alpha_scale.clamp(0.0, 1.0);
    if resp.hovered() || resp.is_pointer_button_down_on() {
        let wash = if resp.is_pointer_button_down_on() {
            46.0
        } else {
            28.0
        };
        ui.painter().rect_filled(
            rect,
            hit_size * 0.5,
            Color32::from_white_alpha((wash * a) as u8),
        );
    }
    draw_icon_at(
        ui.painter(),
        rect.center(),
        icon_size,
        icon,
        with_alpha(icon_color, a),
    );
    resp.clicked()
}

fn draw_flat_pill_btn(
    ui: &mut egui::Ui,
    icon: Option<Icon>,
    label: &str,
    active: bool,
    alpha_scale: f32,
    tooltip: &str,
) -> bool {
    let a = alpha_scale.clamp(0.0, 1.0);
    let base_fg = if active { ACCENT } else { Color32::WHITE };
    let fg = with_alpha(base_fg, a);
    let galley = egui::WidgetText::from(
        RichText::new(label)
            .size(11.5)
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
    let ic_w = if icon.is_some() { 18.0 } else { 0.0 };
    let w = (18.0 + ic_w + galley.size().x).max(48.0);
    let h = 30.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    let rect = press_rect(ui.ctx(), &resp, rect);

    if resp.hovered() || resp.is_pointer_button_down_on() {
        let wash = if resp.is_pointer_button_down_on() {
            44.0
        } else {
            26.0
        };
        ui.painter()
            .rect_filled(rect, 8.0, Color32::from_white_alpha((wash * a) as u8));
    }

    let mut cx = rect.left() + 9.0;
    if let Some(ic) = icon {
        draw_icon_at(
            ui.painter(),
            egui::pos2(cx + 6.5, rect.center().y),
            13.5,
            ic,
            fg,
        );
        cx += 18.0;
    }
    ui.painter().galley(
        egui::pos2(cx, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    resp.clicked()
}

fn draw_flat_volume_slider(
    ui: &mut egui::Ui,
    volume: &mut f32,
    muted: bool,
    alpha_scale: f32,
) -> bool {
    let w = 82.0;
    let h = 28.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click_and_drag());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Volume");
    let a = alpha_scale.clamp(0.0, 1.0);
    let track_pad = 6.0;
    let track_w = (rect.width() - track_pad * 2.0).max(20.0);
    let track_r = egui::Rect::from_min_size(
        egui::pos2(rect.left() + track_pad, rect.center().y - 1.5),
        egui::vec2(track_w, 3.0),
    );
    ui.painter()
        .rect_filled(track_r, 999.0, Color32::from_white_alpha((64.0 * a) as u8));

    let shown_v = if muted { 0.0 } else { volume.clamp(0.0, 1.0) };
    let fill_col = with_alpha(if muted { MUTED } else { Color32::WHITE }, a);
    if shown_v > 0.0 {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(track_r.min, egui::vec2(track_w * shown_v, 3.0)),
            999.0,
            fill_col,
        );
    }
    let thumb_x = track_r.left() + track_w * shown_v;
    let thumb_r = if resp.hovered() || resp.dragged() {
        6.0
    } else {
        4.5
    };
    ui.painter().circle_filled(
        egui::pos2(thumb_x, track_r.center().y),
        thumb_r,
        with_alpha(Color32::WHITE, a),
    );

    if (resp.clicked() || resp.dragged()) && resp.interact_pointer_pos().is_some() {
        if let Some(pos) = resp.interact_pointer_pos() {
            *volume = ((pos.x - track_r.left()) / track_w).clamp(0.0, 1.0);
            return true;
        }
    }
    false
}

fn draw_flat_progress_row(
    ui: &mut egui::Ui,
    cur: &EpgProgram,
    now_ms: i64,
    avail_w: f32,
    alpha_scale: f32,
) {
    let a = alpha_scale.clamp(0.0, 1.0);
    let fmt = |ms: i64| {
        Local
            .timestamp_millis_opt(ms)
            .single()
            .map(|dt| dt.format("%-I:%M %P").to_string())
            .unwrap_or_default()
    };
    let s = fmt(cur.start_ms);
    let e = fmt(cur.end_ms);
    let pct = cur.progress_at(now_ms).clamp(0.0, 1.0);
    let ts_col = Color32::from_white_alpha((205.0 * a) as u8);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.label(RichText::new(s).size(11.0).color(ts_col));
        let bar_w = (avail_w - 130.0).max(120.0);
        let (bar_r, _) = ui.allocate_exact_size(egui::vec2(bar_w, 12.0), egui::Sense::hover());
        let track = egui::Rect::from_min_size(
            egui::pos2(bar_r.left(), bar_r.center().y - 1.5),
            egui::vec2(bar_w, 3.0),
        );
        ui.painter()
            .rect_filled(track, 999.0, Color32::from_white_alpha((58.0 * a) as u8));
        if pct > 0.0 {
            ui.painter().rect_filled(
                egui::Rect::from_min_size(track.min, egui::vec2(bar_w * pct, 3.0)),
                999.0,
                with_alpha(ACCENT, a),
            );
            ui.painter().circle_filled(
                egui::pos2(track.left() + bar_w * pct, track.center().y),
                4.2,
                with_alpha(Color32::WHITE, a),
            );
        }
        ui.label(RichText::new(e).size(11.0).color(ts_col));
    });
}

/// Renders a polished 1:1 square artwork channel card (shared across Home & Favourites).
/// Lays out `add` in a column of at most `max_w`, centered horizontally in the available width.
fn centered_column<R>(ui: &mut egui::Ui, max_w: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let full_w = ui.available_width();
    let col_w = full_w.min(max_w);
    let side = ((full_w - col_w) * 0.5).floor().max(0.0);
    let item_spacing = ui.spacing().item_spacing;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if side > 0.0 {
            ui.add_space(side);
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = item_spacing;
            ui.set_width(col_w);
            add(ui)
        })
        .inner
    })
    .inner
}

/// Horizontally scrolling row with a thin floating scrollbar. A plain mouse wheel scrolls the
/// row sideways while it can move, and falls through to the page once the row hits either end.
fn h_scroll_row(ui: &mut egui::Ui, id_salt: &str, content_w: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.scope(|ui| {
        ui.style_mut().always_scroll_the_only_direction = true;
        ui.style_mut().spacing.scroll = egui::style::ScrollStyle::floating();
        egui::ScrollArea::horizontal()
            .id_salt(id_salt)
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                ui.set_min_width(content_w);
                ui.horizontal_top(add);
                // Leave room for the floating scrollbar so it never covers card captions.
                ui.add_space(SP_S + 2.0);
            });
    });
}

/// A wrapping label limited to `max_rows` lines, ending in "…" when cut.
pub(crate) fn clamped_label(
    ui: &mut egui::Ui,
    text: &str,
    size: f32,
    color: Color32,
    max_rows: usize,
) {
    clamped_label_family(
        ui,
        text,
        size,
        color,
        max_rows,
        egui::FontFamily::Proportional,
    );
}

/// `clamped_label` in a given font family (e.g. Inter SemiBold).
pub(crate) fn clamped_label_family(
    ui: &mut egui::Ui,
    text: &str,
    size: f32,
    color: Color32,
    max_rows: usize,
    family: egui::FontFamily,
) {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_string(),
        egui::TextFormat {
            extra_letter_spacing: tracking(size),
            ..egui::TextFormat::simple(egui::FontId::new(size, family), color)
        },
    );
    job.wrap.max_width = ui.available_width();
    job.wrap.max_rows = max_rows;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    ui.label(job);
}

fn draw_square_channel_card(
    ui: &mut egui::Ui,
    ch: &Channel,
    tex: Option<&egui::TextureHandle>,
    card_w: f32,
    is_fav: bool,
    live_show: Option<&str>,
    always_show_heart: bool,
    selected: bool,
) -> (bool, bool) {
    // A focused card grows and casts a shadow; widen the clip sideways so a card at the edge of
    // a scrolling row or grid isn't cut off (vertical clipping is left alone, so it never paints
    // over headers above or below the scroll area).
    let old_clip = ui.clip_rect();
    ui.set_clip_rect(old_clip.expand2(egui::vec2(card_w.max(96.0) * 0.045 + 22.0, 0.0)));
    let out = draw_square_channel_card_inner(
        ui,
        ch,
        tex,
        card_w,
        is_fav,
        live_show,
        always_show_heart,
        selected,
    );
    ui.set_clip_rect(old_clip);
    out
}

fn draw_square_channel_card_inner(
    ui: &mut egui::Ui,
    ch: &Channel,
    tex: Option<&egui::TextureHandle>,
    card_w: f32,
    is_fav: bool,
    live_show: Option<&str>,
    always_show_heart: bool,
    selected: bool,
) -> (bool, bool) {
    let art_side = card_w.max(96.0);
    let caption_h = 44.0;
    let total_h = art_side + SP_S + 2.0 + caption_h;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(art_side, total_h), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = resp.hovered() || ui.rect_contains_pointer(rect);

    // Artwork tile is the card. Focus (hover) lifts it like Apple TV: it grows a little,
    // casts a deeper shadow and catches a diagonal highlight.
    // The selected card (detail pane open) stays partly lifted, so selection reads without a ring.
    let t = focus_amount(ui.ctx(), resp.id, hovered)
        .max(0.6 * focus_amount(ui.ctx(), resp.id.with("selected"), selected));
    let grow = if system_prefs().reduce_motion {
        0.0
    } else {
        art_side * 0.045 * t
    } - art_side * 0.03 * press_amount(ui.ctx(), &resp);
    let base_art = egui::Rect::from_min_size(rect.min, egui::vec2(art_side, art_side));
    let art_rect = base_art.expand(grow);
    paint_focus_lift(ui.painter(), art_rect, R_L, t);
    paint_square_artwork_tile(ui.painter(), art_rect, ch, tex, R_L, hovered);
    ui.painter().rect_stroke(
        art_rect,
        R_L,
        egui::Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    paint_specular(ui.painter(), art_rect, t);

    // Bottom-left micro-chips
    let chip_rect = egui::Rect::from_min_max(
        egui::pos2(art_rect.left() + 8.0, art_rect.bottom() - 27.0),
        egui::pos2(art_rect.right() - 44.0, art_rect.bottom() - 8.0),
    );
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(chip_rect));
    cui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if ch.provider == Provider::SamsungTvPlus {
            draw_country_flag_badge(ui, &ch.region_or_lang);
        }
        if ch.is_hd {
            draw_hd_badge(ui);
        } else if ch.is_drm {
            draw_shadcn_badge(ui, "DRM", AMBER);
        }
    });

    // Hover play orb, bottom-right
    if hovered {
        let play_c = egui::pos2(art_rect.right() - 22.0, art_rect.bottom() - 22.0);
        ui.painter().circle_filled(play_c, 15.0, ACCENT);
        draw_icon_at(ui.painter(), play_c, 13.0, Icon::Play, INK);
    }

    // Favourite toggle, top-right (on hover, or always when starred / on Favourites)
    let mut fav_clicked = false;
    if always_show_heart || is_fav || hovered {
        let heart_rect = egui::Rect::from_min_size(
            egui::pos2(art_rect.right() - 34.0, art_rect.top() + 8.0),
            egui::vec2(26.0, 26.0),
        );
        let h_resp = ui
            .interact(
                heart_rect,
                ui.id().with(("sq_card_fav", &ch.id, always_show_heart)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if is_fav {
                "Remove favourite"
            } else {
                "Add favourite"
            });
        ui.painter().circle_filled(
            heart_rect.center(),
            13.0,
            Color32::from_black_alpha(if h_resp.hovered() { 190 } else { 140 }),
        );
        draw_icon_at(
            ui.painter(),
            heart_rect.center(),
            12.5,
            if is_fav {
                Icon::HeartFilled
            } else {
                Icon::Heart
            },
            if is_fav { LIVE_RED } else { Color32::WHITE },
        );
        fav_clicked = h_resp.clicked();
    }

    // Caption: channel name + live show / category
    let foot_rect = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 2.0, base_art.bottom() + SP_S + 2.0 + grow),
        egui::pos2(rect.right() - 2.0, rect.bottom() + grow),
    );
    let mut fui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(foot_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    fui.spacing_mut().item_spacing.y = 3.0;
    fui.add(
        egui::Label::new(
            RichText::new(&ch.name)
                .size(FS_BODY)
                .strong()
                .family(semibold())
                .color(if hovered { Color32::WHITE } else { TEXT }),
        )
        .truncate(),
    );
    let subtitle = live_show
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| provider_subtitle(ch));
    fui.add(egui::Label::new(RichText::new(subtitle).size(FS_SMALL).color(TEXT2)).truncate());

    (resp.clicked() && !fav_clicked, fav_clicked)
}

fn region_display_name(samsung_regions: &[(String, String)], raw_code: &str) -> String {
    let trimmed = raw_code.trim();
    if trimmed.is_empty() {
        return raw_code.to_string();
    }
    if let Some((_, full)) = samsung_regions
        .iter()
        .find(|(code, _)| code.eq_ignore_ascii_case(trimmed))
    {
        let full_t = full.trim();
        if !full_t.is_empty() && !full_t.eq_ignore_ascii_case(trimmed) {
            return full_t.to_string();
        }
    }
    country_full_name(trimmed)
        .map(|s| s.to_string())
        .unwrap_or_else(|| trimmed.to_string())
}

/// One entry of the grouped channel list.
enum ListEntry {
    Header(String, usize),
    Channel(usize),
}

/// Category heading in the channel list: name, count, and a hairline to the right edge.
fn paint_list_header(painter: &egui::Painter, r: egui::Rect, name: &str, count: usize) {
    let y = r.bottom() - 14.0;
    let ng = painter.layout_no_wrap(
        name.to_string(),
        egui::FontId::proportional(FS_BODY + 1.0),
        TEXT,
    );
    let nw = ng.size().x;
    painter.galley(egui::pos2(r.left() + 2.0, y - ng.size().y * 0.5), ng, TEXT);
    let cg = painter.layout_no_wrap(count.to_string(), egui::FontId::proportional(FS_SMALL), DIM);
    let cx = r.left() + 2.0 + nw + SP_S;
    let cw = cg.size().x;
    painter.galley(egui::pos2(cx, y - cg.size().y * 0.5), cg, DIM);
    let lx = cx + cw + SP_M;
    if lx < r.right() {
        painter.line_segment(
            [egui::pos2(lx, y), egui::pos2(r.right(), y)],
            egui::Stroke::new(1.0_f32, BORDER_SUBTLE),
        );
    }
}

/// One selectable line in a dropdown popup: optional flag, label, count, selected state.
/// Badge text, colour, hover text and a one-line detail for a channel's quality report.
fn quality_summary(r: &QualityReport) -> (String, Color32, String, String) {
    let list = |v: &[u32]| {
        v.iter()
            .map(|h| format!("{h}p"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let best_blocked = r.blocked.first().copied();
    let playing = r
        .playing
        .or_else(|| r.offered.iter().copied().find(|h| !r.blocked.contains(h)));
    let badge = match (playing, best_blocked) {
        (Some(p), Some(b)) if b > p => format!("{p}p · HD blocked"),
        (Some(p), _) => format!("{p}p"),
        (None, Some(_)) => "HD blocked".to_string(),
        (None, None) => "Quality unknown".to_string(),
    };
    let good = playing.map(|p| p >= 720).unwrap_or(false)
        && best_blocked.map(|b| Some(b) <= playing).unwrap_or(true);
    let mut tip = format!(
        "Playing: {}",
        playing
            .map(|p| format!("{p}p"))
            .unwrap_or_else(|| "unknown".into())
    );
    tip.push_str(&format!(
        "\nOffered by the channel: {}",
        if r.offered.is_empty() {
            "unknown".into()
        } else {
            list(&r.offered)
        }
    ));
    if !r.blocked.is_empty() {
        tip.push_str(&format!(
            "\nBlocked on this PC: {}\nJioTV only allows these on devices with hardware-protected playback.",
            list(&r.blocked)
        ));
    } else if playing.map(|p| p < 720).unwrap_or(false) && r.offered.iter().all(|h| *h < 720) {
        tip.push_str("\nThis channel doesn't stream in HD.");
    }
    tip.push_str(&format!("\nPlayer: {}", r.engine));
    let mut detail = format!(
        "Offered {}",
        if r.offered.is_empty() {
            "unknown".into()
        } else {
            list(&r.offered)
        }
    );
    if !r.blocked.is_empty() {
        detail.push_str(&format!(" · blocked on this PC: {}", list(&r.blocked)));
    }
    detail.push_str(&format!(" · {}", r.engine));
    (badge, if good { GREEN } else { AMBER }, tip, detail)
}

pub(crate) fn dropdown_item(
    ui: &mut egui::Ui,
    flag: Option<&str>,
    label: &str,
    count: usize,
    selected: bool,
) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 32.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, R_M - 3.0, with_alpha(ACCENT, 0.16));
    } else if resp.hovered() {
        p.rect_filled(rect, R_M - 3.0, SURFACE);
    }
    let mut x = rect.left() + 10.0;
    if let Some(code) = flag {
        let fr =
            egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 7.0), egui::vec2(20.0, 14.0));
        if draw_country_flag_icon(p, fr, code) {
            x += 28.0;
        }
    }
    let cg = p.layout_no_wrap(count.to_string(), egui::FontId::proportional(FS_SMALL), DIM);
    let cw = cg.size().x;
    p.galley(
        egui::pos2(
            rect.right() - 10.0 - cw,
            rect.center().y - cg.size().y * 0.5,
        ),
        cg,
        DIM,
    );
    let fg = if selected { PRIMARY } else { TEXT };
    let g = fit_galley(p, label, FS_SMALL + 0.5, fg, rect.right() - 20.0 - cw - x);
    p.galley(egui::pos2(x, rect.center().y - g.size().y * 0.5), g, fg);
    resp.clicked()
}

enum RowAction {
    None,
    Select,
    Play,
    ToggleFav,
}

enum DetailAction {
    None,
    Play,
    PlayDrm,
    Guide,
    ToggleFav,
    ToggleReminder(EpgProgram),
}

/// Small round bell button for "remind me"; filled when a reminder is set.
fn draw_bell_toggle(ui: &mut egui::Ui, set: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if set {
            "Reminder set · click to remove"
        } else {
            "Remind me"
        });
    let fill = if resp.hovered() {
        SURFACE_BRIGHT
    } else if set {
        with_alpha(ACCENT, 0.25)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().circle_filled(r.center(), 12.0, fill);
    draw_icon_at(
        ui.painter(),
        r.center(),
        11.0,
        Icon::Bell,
        if set { PRIMARY } else { MUTED },
    );
    resp.clicked()
}

/// Small upper-case section label ("ON NOW", "UP NEXT").
fn overline(ui: &mut egui::Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(text)
            .size(FS_BODY)
            .family(semibold())
            .color(TEXT2),
    );
}

/// Centered icon + title + hint, painted around `center`.
pub(crate) fn draw_empty_state(
    painter: &egui::Painter,
    center: egui::Pos2,
    icon: Icon,
    title: &str,
    hint: &str,
) {
    let icon_c = center - egui::vec2(0.0, 30.0);
    painter.circle_filled(icon_c, 28.0, SURFACE);
    draw_icon_at(painter, icon_c, 22.0, icon, TEXT2);
    painter.text(
        center + egui::vec2(0.0, 16.0),
        egui::Align2::CENTER_CENTER,
        title,
        egui::FontId::proportional(FS_BODY + 1.5),
        TEXT,
    );
    painter.text(
        center + egui::vec2(0.0, 38.0),
        egui::Align2::CENTER_CENTER,
        hint,
        egui::FontId::proportional(FS_SMALL),
        DIM,
    );
}

/// JioTV sign-in prompt shown above the JioTV list. Returns true when "Sign in" is clicked.
fn render_sign_in_banner(ui: &mut egui::Ui) -> bool {
    let mut clicked = false;
    egui::Frame::NONE
        .fill(CARD)
        .stroke(egui::Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(R_L)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = SP_M;
                let (ir, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(ir.center(), 18.0, with_alpha(ACCENT, 0.18));
                draw_icon_at(ui.painter(), ir.center(), 15.0, Icon::Lock, PRIMARY);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new("Sign in to watch JioTV")
                            .size(FS_BODY)
                            .strong()
                            .family(semibold())
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new("Use your Jio mobile number and a one-time SMS code.")
                            .size(FS_SMALL)
                            .color(TEXT2),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if draw_icon_button(ui, "Sign in", Icon::ChevronRight, true, 104.0, 34.0) {
                        clicked = true;
                    }
                });
            });
        });
    clicked
}

/// Two-or-more option segmented control. Returns the clicked option.
pub(crate) fn draw_segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    items: &[(T, &str)],
    current: T,
) -> Option<T> {
    let seg_h = 28.0;
    let inset = 3.0;
    let font = egui::FontId::proportional(FS_SMALL + 0.5);
    let galleys: Vec<_> = items
        .iter()
        .map(|(_, l)| {
            ui.painter()
                .layout_no_wrap(l.to_string(), font.clone(), TEXT)
        })
        .collect();
    let seg_ws: Vec<f32> = galleys
        .iter()
        .map(|g| (g.size().x + 28.0).max(72.0))
        .collect();
    let total_w = seg_ws.iter().sum::<f32>() + inset * 2.0;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(total_w, seg_h + inset * 2.0),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(rect, R_M, SURFACE_LOW);
    ui.painter().rect_stroke(
        rect,
        R_M,
        egui::Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    let mut x = rect.left() + inset;
    let mut picked = None;
    for (i, (val, label)) in items.iter().enumerate() {
        let seg = egui::Rect::from_min_size(
            egui::pos2(x, rect.top() + inset),
            egui::vec2(seg_ws[i], seg_h),
        );
        x += seg_ws[i];
        let resp = ui
            .interact(seg, ui.id().with(("seg", i, *label)), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = *val == current;
        if on {
            ui.painter().rect_filled(seg, R_M - 3.0, SURFACE_BRIGHT);
        } else if resp.hovered() {
            ui.painter().rect_filled(seg, R_M - 3.0, SURFACE);
        }
        let fg = if on || resp.hovered() { TEXT } else { TEXT2 };
        ui.painter().text(
            seg.center(),
            egui::Align2::CENTER_CENTER,
            *label,
            font.clone(),
            fg,
        );
        if resp.clicked() {
            picked = Some(*val);
        }
    }
    picked
}

/// Player HUD title block: "● LIVE · CHANNEL" eyebrow, programme title, then time and up next.
fn draw_hud_title_block(
    ui: &mut egui::Ui,
    ch: &Channel,
    cur: Option<&EpgProgram>,
    nxt: Option<&EpgProgram>,
    max_w: f32,
    alpha: f32,
) {
    let white = |a: f32| Color32::from_white_alpha((a * alpha) as u8);
    let fmt = |ms: i64| {
        Local
            .timestamp_millis_opt(ms)
            .single()
            .map(|dt| dt.format("%-I:%M %P").to_string())
            .unwrap_or_default()
    };
    let title = cur
        .map(|p| p.title.trim())
        .filter(|t| !t.is_empty())
        .unwrap_or(&ch.name);
    let mut sub: Vec<String> = Vec::new();
    if let Some(p) = cur {
        sub.push(format!("{} – {}", fmt(p.start_ms), fmt(p.end_ms)));
    }
    if let Some(n) = nxt {
        sub.push(format!("Up next: {}", n.title.trim()));
    }
    if sub.is_empty() {
        sub.push(provider_subtitle(ch));
    }

    ui.vertical(|ui| {
        ui.set_max_width(max_w);
        ui.spacing_mut().item_spacing.y = 1.0;

        // Eyebrow: pulsing dot, LIVE, a dot separator, channel name in spaced capitals.
        let mut job = egui::text::LayoutJob::default();
        let fmt_eyebrow = |color: Color32| egui::TextFormat {
            font_id: egui::FontId::proportional(10.5),
            color,
            extra_letter_spacing: 1.2,
            ..Default::default()
        };
        job.append(
            "LIVE",
            0.0,
            fmt_eyebrow(with_alpha(Color32::from_rgb(255, 122, 119), alpha)),
        );
        job.append("  ·  ", 0.0, fmt_eyebrow(white(120.0)));
        job.append(&ch.name.to_uppercase(), 0.0, fmt_eyebrow(white(185.0)));
        job.wrap.max_width = max_w - 12.0;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = ui.fonts(|f| f.layout_job(job));
        let (row, _) = ui.allocate_exact_size(
            egui::vec2(galley.size().x + 12.0, 15.0),
            egui::Sense::hover(),
        );
        let pulse = 0.55 + 0.45 * ((ui.input(|i| i.time) * 2.4).sin() as f32 * 0.5 + 0.5);
        ui.painter().circle_filled(
            egui::pos2(row.left() + 3.0, row.center().y),
            3.0,
            with_alpha(LIVE_RED, alpha * pulse),
        );
        ui.painter().galley(
            egui::pos2(row.left() + 12.0, row.center().y - galley.size().y / 2.0),
            galley,
            Color32::WHITE,
        );

        ui.add(
            egui::Label::new(
                RichText::new(title)
                    .size(18.0)
                    .strong()
                    .family(semibold())
                    .color(white(255.0)),
            )
            .truncate(),
        );
        ui.add(
            egui::Label::new(
                RichText::new(sub.join("  ·  "))
                    .size(11.5)
                    .color(white(150.0)),
            )
            .truncate(),
        );
    });
}

/// Small digital clock for the player HUD: time over a muted date, right-aligned.
fn draw_hud_clock(ui: &mut egui::Ui, alpha: f32) {
    let now = Local::now();
    let time = now.format("%-I:%M").to_string();
    let ampm = now.format("%p").to_string();
    let date = now.format("%a, %-d %b").to_string();
    let p = ui.painter().clone();
    let fg = |a: f32| Color32::from_white_alpha((a * alpha) as u8);
    let t_g = p.layout_no_wrap(time, egui::FontId::proportional(20.0), fg(232.0));
    let ap_g = p.layout_no_wrap(ampm, egui::FontId::proportional(9.5), fg(170.0));
    let d_g = p.layout_no_wrap(date, egui::FontId::proportional(10.5), fg(140.0));
    let top_w = t_g.size().x + 3.0 + ap_g.size().x;
    let w = top_w.max(d_g.size().x);
    let h = t_g.size().y + d_g.size().y - 4.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h.max(30.0)), egui::Sense::hover());
    let y0 = rect.center().y - h / 2.0;
    let x_t = rect.right() - top_w;
    let shadow = Color32::from_black_alpha((90.0 * alpha) as u8);
    p.galley_with_override_text_color(egui::pos2(x_t, y0 + 1.0), t_g.clone(), shadow);
    p.galley(egui::pos2(x_t, y0), t_g.clone(), Color32::WHITE);
    let ap_y = y0 + t_g.size().y - ap_g.size().y - 3.0;
    p.galley(
        egui::pos2(rect.right() - ap_g.size().x, ap_y),
        ap_g,
        Color32::WHITE,
    );
    p.galley(
        egui::pos2(rect.right() - d_g.size().x, y0 + t_g.size().y - 4.0),
        d_g,
        Color32::WHITE,
    );
}

/// List / grid switch: two icon segments. Returns `Some(grid)` when the other one is clicked.
fn draw_view_toggle(ui: &mut egui::Ui, grid: bool) -> Option<bool> {
    let seg = egui::vec2(32.0, 28.0);
    let inset = 3.0;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(seg.x * 2.0 + inset * 2.0, seg.y + inset * 2.0),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(rect, R_M, SURFACE_LOW);
    ui.painter().rect_stroke(
        rect,
        R_M,
        egui::Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    let mut picked = None;
    for (i, (is_grid, icon, tip)) in [
        (false, Icon::List, "List view"),
        (true, Icon::Grid, "Grid view"),
    ]
    .into_iter()
    .enumerate()
    {
        let r =
            egui::Rect::from_min_size(rect.min + egui::vec2(inset + seg.x * i as f32, inset), seg);
        let resp = ui
            .interact(r, ui.id().with(("view_toggle", i)), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip);
        let on = is_grid == grid;
        if on {
            ui.painter().rect_filled(r, R_M - 3.0, SURFACE_BRIGHT);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, R_M - 3.0, SURFACE);
        }
        draw_icon_at(
            ui.painter(),
            r.center(),
            15.0,
            icon,
            if on || resp.hovered() { TEXT } else { TEXT2 },
        );
        if resp.clicked() && !on {
            picked = Some(is_grid);
        }
    }
    picked
}

/// Rounded search box with a leading icon and a clear button.
pub(crate) fn draw_search_field(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) {
    let h = 34.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, h), egui::Sense::hover());
    ui.painter().rect_filled(rect, R_M, SURFACE_LOW);
    draw_icon_at(
        ui.painter(),
        egui::pos2(rect.left() + 16.0, rect.center().y),
        13.0,
        Icon::Search,
        DIM,
    );
    let has_text = !text.is_empty();
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 28.0, rect.top()),
        egui::pos2(
            rect.right() - if has_text { 30.0 } else { 10.0 },
            rect.bottom(),
        ),
    );
    let mut cui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let te = cui.add(
        egui::TextEdit::singleline(text)
            .frame(false)
            .hint_text(RichText::new(hint).color(DIM))
            .font(egui::FontId::proportional(FS_BODY))
            .desired_width(text_rect.width()),
    );
    if has_text {
        let cr = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 16.0, rect.center().y),
            egui::vec2(22.0, 22.0),
        );
        let cresp = ui
            .interact(cr, ui.id().with("search_clear"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Clear");
        if cresp.hovered() {
            ui.painter().circle_filled(cr.center(), 11.0, SURFACE);
        }
        draw_icon_at(ui.painter(), cr.center(), 10.0, Icon::Close, TEXT2);
        if cresp.clicked() {
            text.clear();
        }
    }
    ui.painter().rect_stroke(
        rect,
        R_M,
        egui::Stroke::new(
            1.0_f32,
            if te.has_focus() {
                with_alpha(ACCENT, 0.8)
            } else {
                BORDER_SUBTLE
            },
        ),
        egui::StrokeKind::Inside,
    );
}

/// One row of the channel directory list.
#[allow(clippy::too_many_arguments)]
fn draw_channel_row(
    ui: &mut egui::Ui,
    ch: &Channel,
    tex: Option<&egui::TextureHandle>,
    size: egui::Vec2,
    is_sel: bool,
    is_fav: bool,
    cur: Option<&EpgProgram>,
    now_ms: i64,
    category_tag: bool,
) -> RowAction {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = ui.rect_contains_pointer(rect);
    let rect = press_rect(ui.ctx(), &resp, rect);
    let radius = R_M + 2.0;
    // Glass row; focus brightens it smoothly (and selection keeps it lit).
    let t = focus_amount(ui.ctx(), resp.id, hovered || is_sel);
    let painter = ui.painter().clone();
    paint_focus_lift(&painter, rect, radius, t * 0.6);
    painter.rect_filled(rect, radius, CARD);
    painter.rect_filled(
        rect,
        radius,
        Color32::from_white_alpha((if is_sel { 30.0 } else { 20.0 } * t) as u8),
    );

    // Artwork; clicking it plays straight away
    let art_side = size.y - 20.0;
    let art = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 10.0, rect.center().y - art_side * 0.5),
        egui::vec2(art_side, art_side),
    );
    paint_square_artwork_tile(&painter, art, ch, tex, R_M, hovered);
    let art_resp = ui
        .interact(art, ui.id().with(("row_art", &ch.id)), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Play");
    if hovered {
        painter.circle_filled(
            art.center(),
            14.0,
            if art_resp.hovered() {
                ACCENT
            } else {
                Color32::from_rgba_unmultiplied(10, 12, 18, 200)
            },
        );
        draw_icon_at(
            &painter,
            art.center(),
            12.0,
            Icon::Play,
            if art_resp.hovered() {
                INK
            } else {
                Color32::WHITE
            },
        );
    }

    // Favourite toggle on the far right
    let heart = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 26.0, rect.center().y),
        egui::vec2(30.0, 30.0),
    );
    let mut fav_clicked = false;
    if hovered || is_fav {
        let hresp = ui
            .interact(
                heart,
                ui.id().with(("row_fav", &ch.id)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if is_fav {
                "Remove favourite"
            } else {
                "Add favourite"
            });
        if hresp.hovered() {
            painter.circle_filled(heart.center(), 15.0, SURFACE_BRIGHT);
        }
        draw_icon_at(
            &painter,
            heart.center(),
            14.0,
            if is_fav {
                Icon::HeartFilled
            } else {
                Icon::Heart
            },
            if is_fav { LIVE_RED } else { TEXT2 },
        );
        fav_clicked = hresp.clicked();
    }

    // Time + progress of the live programme (only when schedule data exists)
    let wide = size.x >= 520.0;
    let mut text_right = heart.left() - SP_S;
    if wide {
        let time_rect = egui::Rect::from_min_max(
            egui::pos2(heart.left() - SP_M - 104.0, rect.top()),
            egui::pos2(heart.left() - SP_M, rect.bottom()),
        );
        if let Some(p) = cur {
            painter.text(
                egui::pos2(time_rect.right(), rect.center().y - 8.0),
                egui::Align2::RIGHT_CENTER,
                format_time_range(p.start_ms, p.end_ms),
                egui::FontId::proportional(11.0),
                DIM,
            );
            let bar = egui::Rect::from_min_size(
                egui::pos2(time_rect.left() + 8.0, rect.center().y + 7.0),
                egui::vec2(time_rect.width() - 8.0, 3.0),
            );
            painter.rect_filled(bar, 1.5, SECONDARY);
            let pct = p.progress_at(now_ms).clamp(0.0, 1.0);
            if pct > 0.0 {
                painter.rect_filled(
                    egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * pct, bar.height())),
                    1.5,
                    ACCENT,
                );
            }
        }
        text_right = time_rect.left() - SP_M;
    }

    // Name, badges and what's on
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(art.right() + SP_M, rect.top() + 12.0),
        egui::pos2(text_right.max(art.right() + 60.0), rect.bottom() - 10.0),
    );
    let mut tui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    tui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    tui.spacing_mut().item_spacing.y = 5.0;
    tui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = SP_S;
        if let Some(no) = ch.channel_no.filter(|n| *n > 0) {
            ui.label(RichText::new(no.to_string()).size(FS_SMALL).color(DIM));
        }
        ui.add(
            egui::Label::new(
                RichText::new(&ch.name)
                    .size(FS_BODY + 0.5)
                    .strong()
                    .family(semibold())
                    .color(TEXT),
            )
            .truncate(),
        );
    });
    tui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if ch.provider == Provider::SamsungTvPlus {
            draw_country_flag_badge(ui, &ch.region_or_lang);
        }
        if ch.is_hd {
            draw_hd_badge(ui);
        }
        if ch.is_drm {
            draw_shadcn_badge(ui, "DRM", AMBER);
        }
        // Category tag, unless the list is already grouped under category headings
        let group = ch.group.trim();
        let tagged = category_tag && !group.is_empty() && group != "Other";
        if tagged {
            draw_shadcn_badge(ui, group, TEXT2);
        }
        ui.add_space(2.0);
        match cur {
            Some(p) => ui.add(
                egui::Label::new(RichText::new(&p.title).size(FS_SMALL).color(TEXT2)).truncate(),
            ),
            None => {
                // provider_subtitle starts with the category; skip it when the tag already shows it
                let sub = if tagged {
                    let region = ch.region_or_lang.trim();
                    if region.is_empty() || region == "Other" {
                        ch.provider.label().to_string()
                    } else {
                        region.to_string()
                    }
                } else {
                    provider_subtitle(ch)
                };
                ui.add(egui::Label::new(RichText::new(sub).size(FS_SMALL).color(DIM)).truncate())
            }
        };
    });

    if fav_clicked {
        RowAction::ToggleFav
    } else if art_resp.clicked() || resp.double_clicked() {
        RowAction::Play
    } else if resp.clicked() {
        RowAction::Select
    } else {
        RowAction::None
    }
}

pub(crate) fn draw_filter_chip(
    ui: &mut egui::Ui,
    label: &str,
    count: Option<usize>,
    flag_region: Option<&str>,
    active: bool,
) -> bool {
    const PILL_H: f32 = 32.0;
    const PAD_X: f32 = 14.0;
    const FLAG_W: f32 = 20.0;
    const FLAG_H: f32 = 14.0;
    const GAP: f32 = 7.0;

    let font = egui::FontId::proportional(FS_SMALL + 0.5);
    let label_g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), TEXT);
    let count_g = count.map(|c| {
        ui.painter()
            .layout_no_wrap(c.to_string(), egui::FontId::proportional(11.0), DIM)
    });

    let has_flag = flag_region
        .map(|r| !r.trim().is_empty() && !r.trim().eq_ignore_ascii_case("OTHER"))
        .unwrap_or(false);
    let flag_block = if has_flag { FLAG_W + GAP } else { 0.0 };
    let count_block = count_g
        .as_ref()
        .map(|g| g.size().x + GAP - 1.0)
        .unwrap_or(0.0);
    let total_w = (PAD_X * 2.0 + flag_block + label_g.size().x + count_block)
        .max(52.0)
        .ceil();

    let (rect, resp) = ui.allocate_exact_size(egui::vec2(total_w, PILL_H), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let rect = press_rect(ui.ctx(), &resp, rect);
    let hovered = resp.hovered();
    // Active chips invert to a light pill; inactive ones sit quietly on the canvas.
    let (bg, fg, count_fg) = if active {
        (
            Color32::from_rgb(232, 236, 244),
            Color32::from_rgb(14, 17, 24),
            Color32::from_rgb(84, 92, 110),
        )
    } else if hovered {
        (SURFACE, TEXT, MUTED)
    } else {
        (CARD, TEXT2, DIM)
    };
    ui.painter().rect_filled(rect, PILL_H * 0.5, bg);
    if !active {
        ui.painter().rect_stroke(
            rect,
            PILL_H * 0.5,
            egui::Stroke::NONE,
            egui::StrokeKind::Inside,
        );
    }

    let mut x = rect.left() + PAD_X;
    if has_flag {
        if let Some(region) = flag_region {
            let flag_rect = egui::Rect::from_min_size(
                egui::pos2(x, rect.center().y - FLAG_H * 0.5),
                egui::vec2(FLAG_W, FLAG_H),
            );
            draw_country_flag_icon(ui.painter(), flag_rect, region);
            x += FLAG_W + GAP;
        }
    }
    let lw = label_g.size();
    ui.painter().galley_with_override_text_color(
        egui::pos2(x, rect.center().y - lw.y * 0.5),
        label_g,
        fg,
    );
    x += lw.x + GAP - 1.0;
    if let Some(g) = count_g {
        let gs = g.size();
        ui.painter().galley_with_override_text_color(
            egui::pos2(x, rect.center().y - gs.y * 0.5 + 0.5),
            g,
            count_fg,
        );
    }
    resp.clicked()
}

pub(crate) fn draw_icon_button(
    ui: &mut egui::Ui,
    label: &str,
    icon: Icon,
    primary: bool,
    width: f32,
    height: f32,
) -> bool {
    let fg = if primary { INK } else { TEXT };
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), egui::FontId::proportional(12.5), fg);
    let icon_w = 14.0;
    let icon_gap = 7.0;
    let content_w = icon_w + icon_gap + galley.size().x;
    // Grow past the requested width when the label needs it, so text never overflows.
    let width = width.max((content_w + 2.0 * (SP_M + 2.0)).ceil());
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let rect = press_rect(ui.ctx(), &resp, rect);
    let bg = if primary {
        if resp.hovered() {
            PRIMARY
        } else {
            ACCENT
        }
    } else if resp.hovered() {
        SURFACE_BRIGHT
    } else {
        SURFACE
    };
    ui.painter().rect_filled(rect, R_M, bg);
    let start_x = rect.center().x - content_w * 0.5;
    draw_icon_at(
        ui.painter(),
        egui::pos2(start_x + icon_w * 0.5, rect.center().y),
        13.0,
        icon,
        fg,
    );
    let text_pos = egui::pos2(
        start_x + icon_w + icon_gap,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, fg);
    resp.clicked()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowButton {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Round glass window button with a thin hand-drawn glyph. Hover fades in a brighter glass
/// (Close turns red); a press sinks it slightly.
fn draw_window_button(ui: &mut egui::Ui, kind: WindowButton, size: f32, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let label = tip.to_string();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    let resp = resp.on_hover_text(tip);
    let t = focus_amount(ui.ctx(), resp.id, resp.hovered());
    let c = rect.center();
    let radius = size * 0.5 * (1.0 - 0.07 * press_amount(ui.ctx(), &resp));
    let p = ui.painter();
    // Transparent at rest (the capsule behind provides the dark glass); hover fills the circle.
    let base = Color32::TRANSPARENT;
    let (fill, ink) = if kind == WindowButton::Close {
        (
            lerp_color32(base, Color32::from_rgb(255, 69, 58), t),
            lerp_color32(TEXT2, Color32::WHITE, t),
        )
    } else {
        (
            lerp_color32(base, Color32::from_rgba_premultiplied(62, 62, 68, 200), t),
            lerp_color32(TEXT2, TEXT, t),
        )
    };
    p.circle_filled(c, radius, fill);
    let s = egui::Stroke::new(1.4_f32, ink);
    let k = size * 0.18; // glyph half-size
    match kind {
        WindowButton::Minimize => {
            p.line_segment([c + egui::vec2(-k, 0.0), c + egui::vec2(k, 0.0)], s);
        }
        WindowButton::Maximize => {
            p.rect_stroke(
                egui::Rect::from_center_size(c, egui::vec2(k * 2.0, k * 2.0)),
                2.0,
                s,
                egui::StrokeKind::Middle,
            );
        }
        WindowButton::Restore => {
            let back = egui::Rect::from_center_size(
                c + egui::vec2(1.5, -1.5),
                egui::vec2(k * 1.7, k * 1.7),
            );
            let front = egui::Rect::from_center_size(
                c + egui::vec2(-1.5, 1.5),
                egui::vec2(k * 1.7, k * 1.7),
            );
            p.line_segment(
                [
                    back.left_top() + egui::vec2(0.0, 2.0),
                    back.left_top() + egui::vec2(0.0, 0.0),
                ],
                s,
            );
            p.line_segment([back.left_top(), back.right_top()], s);
            p.line_segment([back.right_top(), back.right_bottom()], s);
            p.line_segment(
                [
                    back.right_bottom(),
                    back.right_bottom() - egui::vec2(2.0, 0.0),
                ],
                s,
            );
            p.rect_stroke(front, 1.5, s, egui::StrokeKind::Middle);
        }
        WindowButton::Close => {
            let k = k * 0.9;
            p.line_segment([c + egui::vec2(-k, -k), c + egui::vec2(k, k)], s);
            p.line_segment([c + egui::vec2(-k, k), c + egui::vec2(k, -k)], s);
        }
    }
    resp.clicked()
}

fn lerp_color32(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        m(a.a(), b.a()),
    )
}

pub(crate) fn draw_icon_only_btn(ui: &mut egui::Ui, icon: Icon, size: f32) -> bool {
    draw_icon_only_btn_tip(ui, icon, size, "")
}

/// Icon-only button with a hover label (also its accessible name).
pub(crate) fn draw_icon_only_btn_tip(ui: &mut egui::Ui, icon: Icon, size: f32, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let mut resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if !tip.is_empty() {
        let label = tip.to_string();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
        resp = resp.on_hover_text(tip);
    }
    let rect = press_rect(ui.ctx(), &resp, rect);
    ui.painter().rect_filled(
        rect,
        R_M,
        if resp.hovered() {
            SURFACE_BRIGHT
        } else {
            SURFACE
        },
    );
    let icon_col = match icon {
        Icon::StarFilled => AMBER,
        Icon::HeartFilled => LIVE_RED,
        _ => TEXT,
    };
    draw_icon_at(ui.painter(), rect.center(), 14.0, icon, icon_col);
    resp.clicked()
}

#[cfg(test)]
mod tests {

    fn report(
        offered: &[u32],
        blocked: &[u32],
        playing: Option<u32>,
    ) -> crate::proxy::QualityReport {
        crate::proxy::QualityReport {
            engine: "Protected (Widevine)",
            offered: offered.to_vec(),
            blocked: blocked.to_vec(),
            playing,
            updated: None,
        }
    }

    #[test]
    fn quality_summary_explains_hd_blocked_vs_not_offered() {
        let (badge, color, tip, _) =
            quality_summary(&report(&[1080, 720, 576], &[1080, 720], Some(576)));
        assert_eq!(badge, "576p · HD blocked");
        assert_eq!(color, AMBER);
        assert!(tip.contains("Blocked on this PC: 1080p, 720p"));

        let (badge, color, tip, _) = quality_summary(&report(&[576], &[], Some(576)));
        assert_eq!(badge, "576p");
        assert_eq!(color, AMBER);
        assert!(tip.contains("doesn't stream in HD"));

        let (badge, color, _, _) = quality_summary(&report(&[1080, 720], &[], Some(1080)));
        assert_eq!(badge, "1080p");
        assert_eq!(color, GREEN);
    }

    use super::*;

    #[test]
    fn subscription_error_becomes_structured_notification_popup() {
        let notice = ToastNotice::from_message(
            "Subscription required: This JioTV channel is not included in your active Jio plan.",
        );
        assert_eq!(notice.title, "Subscription required");
        assert_eq!(
            notice.message,
            "This JioTV channel is not included in your active Jio plan."
        );
        assert!(notice.is_lock);
    }

    #[test]
    fn pip_position_clamps_within_workspace_bounds() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let def = default_pip_pos(screen);
        assert!((def.x - (1280.0 - PIP_W - 20.0)).abs() < 0.01);
        assert!((def.y - (800.0 - PIP_TOTAL_H - 20.0)).abs() < 0.01);

        let too_far_left_top = clamp_pip_pos(egui::pos2(-100.0, -50.0), screen);
        assert_eq!(too_far_left_top, egui::pos2(12.0, 42.0));

        let too_far_right_bot = clamp_pip_pos(egui::pos2(5000.0, 5000.0), screen);
        assert!((too_far_right_bot.x - (1280.0 - PIP_W - 12.0)).abs() < 0.01);
        assert!((too_far_right_bot.y - (800.0 - PIP_TOTAL_H - 12.0)).abs() < 0.01);
    }

    #[test]
    fn region_display_name_uses_catalog_or_fallback_full_names() {
        let catalog = vec![
            ("in".to_string(), "India".to_string()),
            ("us".to_string(), "United States".to_string()),
        ];
        assert_eq!(region_display_name(&catalog, "IN"), "India");
        assert_eq!(region_display_name(&catalog, "US"), "United States");
        assert_eq!(region_display_name(&catalog, "GB"), "United Kingdom");
        assert_eq!(region_display_name(&catalog, "KR"), "South Korea");
    }

    #[test]
    fn vertical_scrim_builds_smooth_gradient_mesh() {
        let r = egui::Rect::from_min_size(egui::pos2(0.0, 100.0), egui::vec2(1280.0, 120.0));
        let mesh = build_vertical_scrim_mesh(r, &[(0.0, 0), (0.5, 100), (1.0, 200)], 0.5);
        assert_eq!(mesh.vertices.len(), 6);
        assert_eq!(mesh.indices.len(), 12);
        assert_eq!(mesh.vertices[0].color.a(), 0);
        assert_eq!(mesh.vertices[4].color.a(), 100);
    }
}
