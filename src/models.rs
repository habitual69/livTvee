use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Provider {
    SamsungTvPlus,
    JioTv,
    /// Free channels from iptv-org and the user's own M3U playlists.
    Iptv,
}

impl Provider {
    pub fn label(&self) -> &'static str {
        match self {
            Provider::SamsungTvPlus => "Samsung TV+",
            Provider::JioTv => "JioTV",
            Provider::Iptv => "Free IPTV",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Quality {
    #[default]
    Auto,
    High,
    Medium,
    Low,
}

impl Quality {
    pub fn as_str(&self) -> &'static str {
        match self {
            Quality::Auto => "auto",
            Quality::High => "high",
            Quality::Medium => "medium",
            Quality::Low => "low",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Quality::Auto => "Auto",
            Quality::High => "High",
            Quality::Medium => "Medium",
            Quality::Low => "Low",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub raw_id: String,
    pub provider: Provider,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub logo_url: String,
    pub group: String,
    pub region_or_lang: String,
    pub category_id: i32,
    pub language_id: i32,
    pub channel_no: Option<i32>,
    pub is_hd: bool,
    pub is_drm: bool,
    pub stream_url: String,
    pub license_url: Option<String>,
    pub requires_subscription: bool,
    pub is_catchup_available: bool,
    /// Extra request headers the stream needs (Referer, User-Agent). Free IPTV only.
    #[serde(default)]
    pub http_headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpgProgram {
    pub srno: Option<i64>,
    pub channel_id: String,
    pub title: String,
    pub description: String,
    pub showtime: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub is_catchup_available: bool,
}

impl EpgProgram {
    pub fn is_live_at(&self, now_ms: i64) -> bool {
        now_ms >= self.start_ms && now_ms <= self.end_ms
    }

    pub fn progress_at(&self, now_ms: i64) -> f32 {
        let total = (self.end_ms - self.start_ms).max(1) as f64;
        let elapsed = (now_ms - self.start_ms).clamp(0, self.end_ms - self.start_ms) as f64;
        (elapsed / total) as f32
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JioCredentials {
    pub sso_token: String,
    pub unique_id: String,
    pub crm: String,
    pub uid: String,
    pub access_token: String,
    pub refresh_token: String,
    pub lb_cookie: String,
    pub device_id: String,
    pub last_token_refresh_ts: i64,
    pub last_sso_refresh_ts: i64,
    /// Which JioTV sign-in gave these tokens: 2 is the JioTV app's own, less is the older one.
    #[serde(default)]
    pub sign_in_v: u8,
}

impl JioCredentials {
    pub fn is_logged_in(&self) -> bool {
        !self.access_token.is_empty() && !self.sso_token.is_empty() && !self.crm.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub favorites: Vec<String>,
    pub recent: Vec<String>,
    pub samsung_regions: Vec<String>,
    pub preferred_quality: Quality,
    pub prefer_webview_for_drm: bool,
    pub proxy_port: u16,
    /// Channel pages show cards in a grid instead of rows.
    #[serde(default)]
    pub channel_grid: bool,
    /// Player volume (0.0–1.0) and mute, restored at launch.
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub muted: bool,
    /// Last channel that started playing; resumed at launch when enabled.
    #[serde(default)]
    pub last_channel_id: Option<String>,
    #[serde(default)]
    pub resume_last_on_launch: bool,
    /// Windows 11 acrylic (frosted desktop blur) behind the window.
    #[serde(default = "default_true")]
    pub window_acrylic: bool,
    /// Load the free iptv-org channel catalogue.
    #[serde(default)]
    pub iptv_enabled: bool,
    /// iptv-org country codes to load (ISO 3166-1 alpha-2, upper case). Empty = every country.
    #[serde(default = "default_iptv_countries")]
    pub iptv_countries: Vec<String>,
    #[serde(default = "default_true")]
    pub iptv_hide_nsfw: bool,
    /// Load TV guides for iptv-org channels from epgshare01 (matched by channel name).
    #[serde(default = "default_true")]
    pub iptv_guide_auto: bool,
    /// Extra XMLTV guide URLs for iptv-org channels.
    #[serde(default)]
    pub iptv_guide_urls: Vec<String>,
    #[serde(default)]
    pub custom_playlists: Vec<CustomPlaylist>,
    #[serde(default)]
    pub reminders: Vec<Reminder>,
}

/// A user-supplied M3U playlist (URL or local file), with an optional XMLTV guide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomPlaylist {
    pub name: String,
    pub m3u_url: String,
    #[serde(default)]
    pub epg_url: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// A programme the user asked to be reminded about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    pub channel_id: String,
    pub channel_name: String,
    pub title: String,
    pub start_ms: i64,
}

fn default_volume() -> f32 {
    0.85
}

fn default_true() -> bool {
    true
}

/// The system locale's country (e.g. "IN" from "en-IN"); empty (= every country) when unknown.
pub fn default_iptv_countries() -> Vec<String> {
    let mut out = Vec::new();
    for var in ["LANG", "LC_ALL"] {
        if let Ok(v) = std::env::var(var) {
            if let Some(cc) = v.split(['_', '-', '.']).nth(1).filter(|c| c.len() == 2) {
                out.push(cc.to_ascii_uppercase());
                break;
            }
        }
    }
    #[cfg(windows)]
    if out.is_empty() {
        if let Some(cc) = windows_locale_country() {
            out.push(cc);
        }
    }
    out
}

#[cfg(windows)]
fn windows_locale_country() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    // SAFETY: the buffer is valid for its full length, which is what we pass.
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 1 {
        return None;
    }
    let name = String::from_utf16_lossy(&buf[..(len as usize - 1)]); // e.g. "en-IN"
    name.split('-')
        .nth(1)
        .filter(|c| c.len() == 2)
        .map(|c| c.to_ascii_uppercase())
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            favorites: Vec::new(),
            recent: Vec::new(),
            samsung_regions: vec!["all".to_string()],
            preferred_quality: Quality::Auto,
            prefer_webview_for_drm: true,
            proxy_port: 0,
            channel_grid: false,
            volume: default_volume(),
            muted: false,
            last_channel_id: None,
            resume_last_on_launch: false,
            window_acrylic: true,
            iptv_enabled: false,
            iptv_countries: default_iptv_countries(),
            iptv_hide_nsfw: true,
            iptv_guide_auto: true,
            iptv_guide_urls: Vec::new(),
            custom_playlists: Vec::new(),
            reminders: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum PlaybackTarget {
    NativeHls {
        local_url: String,
        title: String,
    },
    WidevineShaka {
        player_url: String,
        title: String,
    },
    /// A non-HLS stream (MPEG-TS / MP4 over HTTP, RTMP…) that ffmpeg opens directly.
    NativeDirect {
        url: String,
        title: String,
        headers: Vec<(String, String)>,
    },
}
