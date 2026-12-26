use crate::jiotv::{
    extract_hdnea, extract_hdnea_from_headers, strip_hdnea, JioLiveResult, JioTvClient,
    USER_AGENT_PLAYTV,
};
use crate::models::{Channel, EpgProgram, Provider, Quality};
use crate::shaka_html::{
    render_drm_player_html, render_hls_player_html, DrmOverlayMeta, HLS_JS, SHAKA_CSS, SHAKA_JS,
};
use crate::theme::provider_subtitle;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap as AxumHeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use tower_http::cors::CorsLayer;
use url::Url;
use uuid::Uuid;

/// Request headers a plain-HLS stream needs (Referer / User-Agent from an M3U or iptv-org).
/// `None` on a Samsung entry means "use the Samsung catalogue headers".
type CustomHeaders = Arc<Vec<(String, String)>>;

/// A past JioTV programme being replayed. Everything registered for its stream carries this, so
/// refreshing an expired token asks JioTV for the same programme again, never the live channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Catchup {
    pub srno: i64,
    pub begin_ms: i64,
    pub end_ms: i64,
}

impl Catchup {
    fn from_query(srno: Option<i64>, begin: Option<i64>, end: Option<i64>) -> Option<Self> {
        Some(Self {
            srno: srno?,
            begin_ms: begin?,
            end_ms: end?,
        })
    }

    /// The query parameters that carry this through the local player and playlist URLs.
    fn query_suffix(&self) -> String {
        format!(
            "&catchup_srno={}&begin={}&end={}",
            self.srno, self.begin_ms, self.end_ms
        )
    }
}

fn catchup_suffix(catchup: Option<Catchup>) -> String {
    catchup.map(|c| c.query_suffix()).unwrap_or_default()
}

#[derive(Debug, Clone)]
enum UpstreamKind {
    JioManifest {
        url: String,
        channel_id: String,
        quality: Quality,
        catchup: Option<Catchup>,
    },
    JioKey {
        url: String,
        channel_id: String,
        catchup: Option<Catchup>,
    },
    JioSegment {
        url: String,
        channel_id: String,
        catchup: Option<Catchup>,
    },
    SamsungManifest {
        url: String,
        quality: Option<Quality>,
        hdrs: Option<CustomHeaders>,
    },
    SamsungKey {
        url: String,
        hdrs: Option<CustomHeaders>,
    },
    SamsungSegment {
        url: String,
        hdrs: Option<CustomHeaders>,
    },
    DrmMpd {
        url: String,
        channel_id: String,
        provider: Provider,
        quality: Quality,
        catchup: Option<Catchup>,
    },
    DrmLicense {
        license_url: String,
        mpd_url: String,
        channel_id: String,
        provider: Provider,
    },
}

#[derive(Debug, Clone)]
struct DrmDashBase {
    base_url: String,
    extra_query: String,
    channel_id: String,
    provider: Provider,
    quality: Quality,
    catchup: Option<Catchup>,
}

struct EntryStore {
    map: HashMap<String, UpstreamKind>,
    order: VecDeque<String>,
}

impl EntryStore {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn insert(&mut self, entry: UpstreamKind) -> String {
        const MAX_ENTRIES: usize = 16_000;
        let id = Uuid::new_v4().simple().to_string();
        while self.map.len() >= MAX_ENTRIES {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            } else {
                break;
            }
        }
        self.order.push_back(id.clone());
        self.map.insert(id.clone(), entry);
        id
    }

    fn get(&self, id: &str) -> Option<UpstreamKind> {
        self.map.get(id).cloned()
    }
}

/// What a channel's stream offered and what actually played, for the quality report.
#[derive(Debug, Clone, Default)]
pub struct QualityReport {
    /// "Protected (Widevine)" or "Standard (HLS)".
    pub engine: &'static str,
    /// Every resolution (height) the stream lists, highest first.
    pub offered: Vec<u32>,
    /// Resolutions listed but not allowed on this PC (Widevine key-system restriction).
    pub blocked: Vec<u32>,
    /// Resolution being played, when known.
    pub playing: Option<u32>,
    pub updated: Option<std::time::SystemTime>,
}

pub type QualityReports = Arc<std::sync::Mutex<HashMap<String, QualityReport>>>;

#[derive(Deserialize)]
struct QualityPing {
    ch: String,
    #[serde(default)]
    offered: Vec<u32>,
    #[serde(default)]
    blocked: Vec<u32>,
    #[serde(default)]
    playing: Option<u32>,
}

fn sorted_heights(mut v: Vec<u32>) -> Vec<u32> {
    v.retain(|h| *h > 0);
    v.sort_unstable_by(|a, b| b.cmp(a));
    v.dedup();
    v
}

/// Heights listed in an HLS master playlist (empty for media playlists).
fn master_variant_heights(body: &str) -> Vec<u32> {
    sorted_heights(
        body.lines()
            .filter(|l| l.trim_start().starts_with("#EXT-X-STREAM-INF:"))
            .map(parse_height_attr)
            .collect(),
    )
}

#[derive(Clone)]
pub struct ProxyState {
    pub port: u16,
    pub http: Client,
    pub jiotv: Arc<JioTvClient>,
    pub channels: Arc<RwLock<HashMap<String, Channel>>>,
    pub epg: Arc<RwLock<HashMap<String, Vec<EpgProgram>>>>,
    pub favorites: Arc<RwLock<Vec<String>>>,
    entries: Arc<Mutex<EntryStore>>,
    dash_bases: Arc<RwLock<HashMap<String, DrmDashBase>>>,
    hdnea_cache: Arc<RwLock<HashMap<String, String>>>,
    cdn_clock: Arc<RwLock<Option<(DateTime<Utc>, Instant)>>>,
    samsung_headers: Arc<RwLock<HashMap<String, String>>>,
    samsung_resolved: Arc<RwLock<HashMap<String, (String, Instant)>>>,
    no_redirect_http: Client,
    cmd_queue: Arc<Mutex<Vec<String>>>,
    pub quality_reports: QualityReports,
}

fn build_no_redirect_client() -> Client {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(40))
        .connect_timeout(std::time::Duration::from_secs(8))
        .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
        .build()
        .unwrap_or_else(|_| Client::new())
}

impl ProxyState {
    pub fn quality_report(&self, channel_key: &str) -> Option<QualityReport> {
        self.quality_reports.lock().ok()?.get(channel_key).cloned()
    }

    /// All reports from this session, most recent first.
    pub fn quality_reports_snapshot(&self) -> Vec<(String, QualityReport)> {
        let mut v: Vec<(String, QualityReport)> = self
            .quality_reports
            .lock()
            .map(|m| m.iter().map(|(k, r)| (k.clone(), r.clone())).collect())
            .unwrap_or_default();
        v.sort_by_key(|e| std::cmp::Reverse(e.1.updated));
        v
    }

    fn store_quality_report(&self, channel_key: &str, report: QualityReport) {
        tracing::info!(
            "quality {channel_key}: offered={:?} blocked={:?} playing={:?} via {}",
            report.offered,
            report.blocked,
            report.playing,
            report.engine
        );
        if let Ok(mut m) = self.quality_reports.lock() {
            m.insert(channel_key.to_string(), report);
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    async fn register_entry(&self, entry: UpstreamKind) -> String {
        self.entries
            .lock()
            .map(|mut store| store.insert(entry))
            .unwrap_or_else(|_| Uuid::new_v4().simple().to_string())
    }

    async fn get_entry(&self, id: &str) -> Option<UpstreamKind> {
        self.entries.lock().ok().and_then(|store| store.get(id))
    }

    async fn set_hdnea(&self, channel_id: &str, token: String) {
        if channel_id.is_empty() || token.is_empty() {
            return;
        }
        self.hdnea_cache
            .write()
            .await
            .insert(channel_id.to_string(), token);
    }

    async fn get_hdnea(&self, channel_id: &str) -> Option<String> {
        self.hdnea_cache.read().await.get(channel_id).cloned()
    }

    pub async fn set_samsung_headers(&self, headers: HashMap<String, String>) {
        *self.samsung_headers.write().await = headers;
    }

    pub async fn set_epg_entry(&self, ch_id: String, progs: Vec<EpgProgram>) {
        self.epg.write().await.insert(ch_id, progs);
    }

    pub async fn merge_epg(&self, map: HashMap<String, Vec<EpgProgram>>) {
        let mut g = self.epg.write().await;
        for (k, v) in map {
            g.insert(k, v);
        }
    }

    pub async fn set_favorites(&self, favs: Vec<String>) {
        *self.favorites.write().await = favs;
    }

    pub fn take_commands(&self) -> Vec<String> {
        if let Ok(mut q) = self.cmd_queue.lock() {
            std::mem::take(&mut *q)
        } else {
            Vec::new()
        }
    }

    async fn build_drm_meta(
        &self,
        ch_opt: Option<&Channel>,
        fallback_name: &str,
        ch_key: &str,
        quality: Quality,
    ) -> DrmOverlayMeta {
        let now_ms = Utc::now().timestamp_millis();
        let epg_guard = self.epg.read().await;
        let progs = epg_guard.get(ch_key);
        let cur = progs.and_then(|l| l.iter().find(|p| p.is_live_at(now_ms)));
        let nxt = cur.and_then(|c| progs.and_then(|l| l.iter().find(|p| p.start_ms >= c.end_ms)));
        let is_fav = self.favorites.read().await.iter().any(|f| f == ch_key);
        DrmOverlayMeta {
            channel_name: ch_opt
                .map(|c| c.name.clone())
                .unwrap_or_else(|| fallback_name.to_string()),
            logo_url: ch_opt.map(|c| c.logo_url.clone()).unwrap_or_default(),
            subtitle: ch_opt.map(provider_subtitle).unwrap_or_default(),
            quality_label: quality.label().to_string(),
            channel_key: ch_key.to_string(),
            is_favorite: is_fav,
            show_title: cur.map(|p| p.title.clone()).unwrap_or_default(),
            start_ms: cur.map(|p| p.start_ms).unwrap_or(0),
            end_ms: cur.map(|p| p.end_ms).unwrap_or(0),
            next_title: nxt.map(|p| p.title.clone()).unwrap_or_default(),
            is_catchup: false,
        }
    }

    async fn samsung_request_headers(&self) -> reqwest::header::HeaderMap {
        let mut map = reqwest::header::HeaderMap::new();
        let stored = self.samsung_headers.read().await.clone();
        let mut has_ua = false;
        for (k, v) in stored {
            if k.eq_ignore_ascii_case("user-agent") {
                has_ua = true;
            }
            if let (Ok(name), Ok(val)) = (
                reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(&v),
            ) {
                map.insert(name, val);
            }
        }
        if !has_ua {
            map.insert(
                reqwest::header::USER_AGENT,
                HeaderValue::from_static("okhttp/4.12.0"),
            );
        }
        map
    }

    /// Headers for a plain (non-Jio) upstream: the stream's own headers when it has them,
    /// otherwise the Samsung catalogue headers.
    async fn plain_request_headers(
        &self,
        custom: &Option<CustomHeaders>,
    ) -> reqwest::header::HeaderMap {
        let Some(list) = custom else {
            return self.samsung_request_headers().await;
        };
        let mut map = reqwest::header::HeaderMap::new();
        for (k, v) in list.iter() {
            if let (Ok(name), Ok(val)) = (
                reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                map.insert(name, val);
            }
        }
        if !map.contains_key(reqwest::header::USER_AGENT) {
            map.insert(
                reqwest::header::USER_AGENT,
                HeaderValue::from_static(
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                ),
            );
        }
        map
    }

    pub async fn drm_player_url_for_channel(&self, ch: &Channel, quality: Quality) -> String {
        // Free IPTV has no DRM: its "browser player" is the plain HLS page.
        if ch.provider == Provider::Iptv {
            return format!(
                "{}/drm/hls-player?provider=iptv&id={}&q={}",
                self.base_url(),
                urlencoding::encode(&ch.id),
                quality.as_str()
            );
        }
        let provider = match ch.provider {
            Provider::Iptv => unreachable!("handled above"),
            Provider::JioTv => "jio",
            Provider::SamsungTvPlus => {
                let _ = self.resolve_samsung_upstream(&ch.stream_url).await;
                "samsung"
            }
        };
        format!(
            "{}/drm/player?provider={}&id={}&q={}",
            self.base_url(),
            provider,
            urlencoding::encode(&ch.raw_id),
            quality.as_str()
        )
    }

    pub async fn resolve_samsung_upstream(&self, raw_url: &str) -> String {
        const SAMSUNG_RESOLVE_TTL: Duration = Duration::from_secs(45);
        if let Some((cached, resolved_at)) =
            self.samsung_resolved.read().await.get(raw_url).cloned()
        {
            if resolved_at.elapsed() < SAMSUNG_RESOLVE_TTL {
                return cached;
            }
        }
        if !raw_url.contains("jmp2.uk") {
            return raw_url.to_string();
        }
        let hdrs = self.samsung_request_headers().await;
        for attempt in 0..2 {
            let mut req_headers = hdrs.clone();
            if attempt == 1 {
                req_headers.insert(
                    reqwest::header::CONNECTION,
                    HeaderValue::from_static("close"),
                );
                req_headers.insert(
                    reqwest::header::USER_AGENT,
                    HeaderValue::from_static(
                        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                    ),
                );
            }
            let t0 = Instant::now();
            match self
                .no_redirect_http
                .get(raw_url)
                .headers(req_headers)
                .send()
                .await
            {
                Ok(resp) if resp.status().is_redirection() => {
                    if let Some(loc) = resp
                        .headers()
                        .get(reqwest::header::LOCATION)
                        .and_then(|v| v.to_str().ok())
                    {
                        let resolved = Url::parse(raw_url)
                            .and_then(|b| b.join(loc))
                            .map(|u| u.to_string())
                            .unwrap_or_else(|_| loc.to_string());
                        tracing::debug!(
                            "samsung_resolve attempt={attempt} cached redirect elapsed={:?} -> {resolved}",
                            t0.elapsed()
                        );
                        self.samsung_resolved
                            .write()
                            .await
                            .insert(raw_url.to_string(), (resolved.clone(), Instant::now()));
                        return resolved;
                    }
                }
                Ok(resp) if resp.status().is_success() => {
                    tracing::debug!(
                        "samsung_resolve attempt={attempt} direct {} elapsed={:?}",
                        resp.status(),
                        t0.elapsed()
                    );
                    return raw_url.to_string();
                }
                Ok(resp) => {
                    tracing::warn!(
                        "samsung_resolve attempt={attempt} http={} elapsed={:?} url={raw_url}",
                        resp.status(),
                        t0.elapsed()
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        "samsung_resolve attempt={attempt} err={e:?} elapsed={:?} url={raw_url}",
                        t0.elapsed()
                    );
                }
            }
        }
        raw_url.to_string()
    }

    pub async fn hls_url_for_channel(&self, ch: &Channel, quality: Quality) -> String {
        match ch.provider {
            Provider::JioTv => format!(
                "{}/hls/live/{}?q={}",
                self.base_url(),
                urlencoding::encode(&ch.raw_id),
                quality.as_str()
            ),
            Provider::SamsungTvPlus => {
                let resolved = self.resolve_samsung_upstream(&ch.stream_url).await;
                let id = self
                    .register_entry(UpstreamKind::SamsungManifest {
                        url: resolved,
                        quality: Some(quality),
                        hdrs: None,
                    })
                    .await;
                format!("{}/hls/manifest/{}.m3u8", self.base_url(), id)
            }
            Provider::Iptv => {
                let id = self
                    .register_entry(UpstreamKind::SamsungManifest {
                        url: ch.stream_url.clone(),
                        quality: Some(quality),
                        hdrs: Some(Arc::new(ch.http_headers.clone())),
                    })
                    .await;
                format!("{}/hls/manifest/{}.m3u8", self.base_url(), id)
            }
        }
    }

    pub fn hls_url_for_jio_catchup(
        &self,
        raw_channel_id: &str,
        catchup: Catchup,
        quality: Quality,
    ) -> String {
        format!(
            "{}/hls/live/{}?q={}{}",
            self.base_url(),
            urlencoding::encode(raw_channel_id),
            quality.as_str(),
            catchup.query_suffix()
        )
    }

    /// The protected (Widevine) player page for a past JioTV programme.
    pub fn drm_player_url_for_jio_catchup(
        &self,
        raw_channel_id: &str,
        catchup: Catchup,
        title: &str,
        quality: Quality,
    ) -> String {
        format!(
            "{}/drm/player?provider=jio&id={}&q={}{}&title={}",
            self.base_url(),
            urlencoding::encode(raw_channel_id),
            quality.as_str(),
            catchup.query_suffix(),
            urlencoding::encode(title)
        )
    }
}

pub async fn start_proxy_server(
    preferred_port: u16,
    http: Client,
    jiotv: Arc<JioTvClient>,
    channels: Arc<RwLock<HashMap<String, Channel>>>,
) -> Result<ProxyState, String> {
    let bind_addr = SocketAddr::from(([127, 0, 0, 1], preferred_port));
    let listener = match TcpListener::bind(bind_addr).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .map_err(|e| format!("Failed to bind local proxy: {e}"))?,
    };
    let port = listener
        .local_addr()
        .map_err(|e| format!("Local proxy addr error: {e}"))?
        .port();

    let state = ProxyState {
        port,
        http,
        jiotv,
        channels,
        epg: Arc::new(RwLock::new(HashMap::new())),
        favorites: Arc::new(RwLock::new(Vec::new())),
        entries: Arc::new(Mutex::new(EntryStore::new())),
        dash_bases: Arc::new(RwLock::new(HashMap::new())),
        hdnea_cache: Arc::new(RwLock::new(HashMap::new())),
        cdn_clock: Arc::new(RwLock::new(None)),
        samsung_headers: Arc::new(RwLock::new(HashMap::new())),
        samsung_resolved: Arc::new(RwLock::new(HashMap::new())),
        no_redirect_http: build_no_redirect_client(),
        cmd_queue: Arc::new(Mutex::new(Vec::new())),
        quality_reports: Arc::new(std::sync::Mutex::new(HashMap::new())),
    };

    let app = Router::new()
        .route("/static/shaka-player.ui.js", get(serve_shaka_js))
        .route("/static/shaka-player-controls.css", get(serve_shaka_css))
        .route("/static/hls.min.js", get(serve_hls_js))
        .route(
            "/static/fonts/inter-regular.ttf",
            get(|| async { serve_font(crate::theme::INTER_REGULAR) }),
        )
        .route(
            "/static/fonts/inter-semibold.ttf",
            get(|| async { serve_font(crate::theme::INTER_SEMIBOLD) }),
        )
        .route(
            "/static/fonts/inter-bold.ttf",
            get(|| async { serve_font(crate::theme::INTER_BOLD) }),
        )
        .route("/hls/live/{channel_id}", get(hls_live_handler))
        .route("/hls/manifest/{id}", get(hls_manifest_handler))
        .route("/hls/key/{id}", get(hls_key_handler))
        .route("/hls/seg/{id}", get(hls_seg_handler))
        .route("/drm/player", get(drm_player_handler))
        .route("/drm/hls-player", get(drm_hls_player_handler))
        .route("/drm/cmd/{action}", post(drm_cmd_handler))
        .route("/drm/ping/{tag}", get(drm_ping_handler))
        .route("/drm/quality", post(drm_quality_handler))
        .route("/drm/mpd/{id}", get(drm_mpd_handler))
        .route("/drm/dashtime", get(drm_dashtime_handler))
        .route("/drm/dash/{id}/{*rest}", get(drm_dash_segment_handler))
        .route("/drm/license/{id}", post(drm_license_handler))
        .layer(CorsLayer::permissive())
        .with_state(state.clone());

    tokio::spawn(async move {
        if let Err(err) = axum::serve(listener, app).await {
            tracing::error!("Local proxy server exited: {err}");
        }
    });

    Ok(state)
}

async fn serve_shaka_js() -> impl IntoResponse {
    tracing::info!("serving /static/shaka-player.ui.js");
    (
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        SHAKA_JS,
    )
}

fn serve_font(bytes: &'static [u8]) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "font/ttf"),
            (header::CACHE_CONTROL, "max-age=31536000"),
        ],
        bytes,
    )
}

async fn serve_shaka_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        SHAKA_CSS,
    )
}

async fn serve_hls_js() -> impl IntoResponse {
    (
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        HLS_JS,
    )
}

#[derive(Debug, Deserialize)]
struct LiveQuery {
    q: Option<String>,
    catchup_srno: Option<i64>,
    begin: Option<i64>,
    end: Option<i64>,
}

fn parse_quality(q: Option<&str>) -> Quality {
    match q.unwrap_or("auto").to_ascii_lowercase().as_str() {
        "high" => Quality::High,
        "medium" => Quality::Medium,
        "low" => Quality::Low,
        _ => Quality::Auto,
    }
}

async fn resolve_jio_playback(
    state: &ProxyState,
    channel_id: &str,
    catchup: Option<Catchup>,
) -> Result<JioLiveResult, String> {
    match catchup {
        Some(c) => {
            state
                .jiotv
                .get_catchup_url(channel_id, c.srno, c.begin_ms, c.end_ms)
                .await
        }
        None => state.jiotv.get_live_url(channel_id).await,
    }
}

async fn hls_live_handler(
    State(state): State<ProxyState>,
    Path(channel_id): Path<String>,
    Query(query): Query<LiveQuery>,
) -> Response {
    let quality = parse_quality(query.q.as_deref());
    let catchup = Catchup::from_query(query.catchup_srno, query.begin, query.end);
    let live = match resolve_jio_playback(&state, &channel_id, catchup).await {
        Ok(res) => res,
        Err(err) => return (StatusCode::BAD_GATEWAY, err).into_response(),
    };

    if !live.hdnea.is_empty() {
        state.set_hdnea(&channel_id, live.hdnea.clone()).await;
    }

    let hls_url = live.select_best_hls(quality);
    if hls_url.is_empty() {
        return (
            StatusCode::NOT_FOUND,
            format!("No HLS URL available for channel {channel_id}"),
        )
            .into_response();
    }

    let id = state
        .register_entry(UpstreamKind::JioManifest {
            url: hls_url,
            channel_id: channel_id.clone(),
            quality,
            catchup,
        })
        .await;
    let target = format!("{}/hls/manifest/{id}.m3u8", state.base_url());
    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, target)
        .body(Body::empty())
        .unwrap()
}

struct JioCdnResp {
    status: StatusCode,
    body: Vec<u8>,
    content_type: Option<String>,
    content_range: Option<String>,
}

/// Fetches JioTV HLS/MPD/Segment CDN URLs with player UA + __hdnea__ cookie (retries on transient errors).
async fn fetch_jio_cdn(
    state: &ProxyState,
    url: &str,
    channel_id: &str,
    range: Option<&str>,
    include_auth_headers: bool,
) -> Result<JioCdnResp, String> {
    let mut base_headers = if include_auth_headers {
        let creds = state.jiotv.credentials().await;
        state.jiotv.build_auth_headers(&creds, channel_id, "")
    } else {
        reqwest::header::HeaderMap::new()
    };
    base_headers.insert(
        reqwest::header::USER_AGENT,
        HeaderValue::from_static(USER_AGENT_PLAYTV),
    );
    if let Some(r) = range {
        if let Ok(hv) = HeaderValue::from_str(r) {
            base_headers.insert(reqwest::header::RANGE, hv);
        }
    }

    let cached_hdnea = state.get_hdnea(channel_id).await;
    let effective_hdnea = cached_hdnea.or_else(|| extract_hdnea(url));

    if let Some(tok) = &effective_hdnea {
        if let Ok(hv) = HeaderValue::from_str(&format!("__hdnea__={tok}")) {
            base_headers.insert(reqwest::header::COOKIE, hv);
        }
    }

    let mut last_err = String::new();
    for attempt in 0..3 {
        let mut req_headers = base_headers.clone();
        if attempt >= 1 {
            req_headers.insert(
                reqwest::header::CONNECTION,
                HeaderValue::from_static("close"),
            );
        }
        match state
            .http
            .get(url)
            .headers(req_headers)
            .timeout(Duration::from_secs(10))
            .send()
            .await
        {
            Ok(resp) => {
                let status =
                    StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
                if (status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS)
                    && attempt < 2
                {
                    last_err = format!("Upstream HTTP {status}");
                    tokio::time::sleep(Duration::from_millis(140 * (attempt as u64 + 1))).await;
                    continue;
                }
                let content_type = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.to_string());
                let content_range = resp
                    .headers()
                    .get(reqwest::header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.to_string());
                if let Some(tok) = extract_hdnea_from_headers(resp.headers()) {
                    state.set_hdnea(channel_id, tok).await;
                }
                match resp.bytes().await {
                    Ok(bytes) => {
                        return Ok(JioCdnResp {
                            status,
                            body: bytes.to_vec(),
                            content_type,
                            content_range,
                        });
                    }
                    Err(e) => {
                        last_err = format!("Upstream body error: {e}");
                    }
                }
            }
            Err(e) => {
                last_err = format!("Upstream fetch error: {e}");
            }
        }
        if attempt < 2 {
            tokio::time::sleep(Duration::from_millis(140 * (attempt as u64 + 1))).await;
        }
    }
    Err(last_err)
}

fn segment_extension(url: &str) -> &'static str {
    let path = url.split('?').next().unwrap_or("").to_ascii_lowercase();
    for ext in [
        ".m4s", ".mp4", ".m4a", ".m4v", ".aac", ".vtt", ".webvtt", ".ac3", ".ec3", ".cmfv",
        ".cmfa", ".cmft", ".ts",
    ] {
        if path.ends_with(ext) {
            return ext;
        }
    }
    ".ts"
}

fn segment_content_type(id: &str, upstream_ct: Option<&str>) -> String {
    if let Some(ct) = upstream_ct {
        if !ct.trim().is_empty() {
            return ct.to_string();
        }
    }
    let lower = id.to_ascii_lowercase();
    if lower.ends_with(".m4s")
        || lower.ends_with(".mp4")
        || lower.ends_with(".m4a")
        || lower.ends_with(".m4v")
        || lower.ends_with(".cmfv")
        || lower.ends_with(".cmfa")
        || lower.ends_with(".cmft")
    {
        "video/mp4".to_string()
    } else if lower.ends_with(".vtt") || lower.ends_with(".webvtt") {
        "text/vtt; charset=utf-8".to_string()
    } else if lower.ends_with(".aac") {
        "audio/aac".to_string()
    } else {
        "video/mp2t".to_string()
    }
}

async fn send_samsung_get(
    http: &Client,
    url: &str,
    headers: reqwest::header::HeaderMap,
    attempt_timeout: std::time::Duration,
) -> Result<reqwest::Response, String> {
    let mut last_err = String::new();
    let mut last_resp: Option<reqwest::Response> = None;
    for attempt in 0..3 {
        let t0 = std::time::Instant::now();
        let mut req_headers = headers.clone();
        if attempt >= 1 {
            req_headers.insert(
                reqwest::header::CONNECTION,
                HeaderValue::from_static("close"),
            );
        }
        if attempt >= 2 {
            req_headers.insert(
                reqwest::header::USER_AGENT,
                HeaderValue::from_static(
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                ),
            );
        }
        tracing::debug!("samsung_get attempt={attempt} url={url}");
        match http
            .get(url)
            .headers(req_headers)
            .timeout(attempt_timeout)
            .send()
            .await
        {
            Ok(r) if !r.status().is_server_error() && r.status().as_u16() != 429 => {
                tracing::debug!(
                    "samsung_get attempt={attempt} ok status={} elapsed={:?}",
                    r.status(),
                    t0.elapsed()
                );
                return Ok(r);
            }
            Ok(r) => {
                tracing::warn!(
                    "samsung_get attempt={attempt} http={} elapsed={:?} url={url}",
                    r.status(),
                    t0.elapsed()
                );
                last_err = format!("Upstream HTTP {}", r.status());
                last_resp = Some(r);
            }
            Err(e) => {
                tracing::warn!(
                    "samsung_get attempt={attempt} err={e:?} elapsed={:?} url={url}",
                    t0.elapsed()
                );
                last_err = e.to_string();
            }
        }
        if attempt < 2 {
            tokio::time::sleep(std::time::Duration::from_millis(160 * (attempt as u64 + 1))).await;
        }
    }
    if let Some(r) = last_resp {
        return Ok(r);
    }
    Err(last_err)
}

async fn hls_manifest_handler(State(state): State<ProxyState>, Path(id): Path<String>) -> Response {
    let clean_id = id.split('.').next().unwrap_or(&id);
    tracing::debug!("hls_manifest req id={clean_id}");
    let Some(entry) = state.get_entry(clean_id).await else {
        return (StatusCode::NOT_FOUND, "Unknown manifest token").into_response();
    };

    match entry {
        UpstreamKind::SamsungManifest { url, quality, hdrs } => {
            let req_hdrs = state.plain_request_headers(&hdrs).await;
            let resp = match send_samsung_get(
                &state.http,
                &url,
                req_hdrs,
                std::time::Duration::from_secs(8),
            )
            .await
            {
                Ok(r) => r,
                Err(e) => return (StatusCode::BAD_GATEWAY, e).into_response(),
            };
            let final_url = resp.url().to_string();
            let status =
                StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                tracing::warn!("Samsung manifest failed: {status} url={final_url}");
                return (status, text).into_response();
            }
            tracing::debug!(
                "hls_manifest samsung done status={status} bytes={} url={final_url}",
                text.len()
            );
            let rewritten = rewrite_m3u8(&state, &text, &final_url, None, quality, hdrs).await;
            (
                [
                    (header::CONTENT_TYPE, "application/vnd.apple.mpegurl"),
                    (header::CACHE_CONTROL, "no-store, no-cache, must-revalidate"),
                ],
                rewritten,
            )
                .into_response()
        }
        UpstreamKind::JioManifest {
            url,
            channel_id,
            quality,
            catchup,
        } => {
            let mut effective_url = url.clone();
            let (mut status, mut body, mut last_err) =
                match fetch_jio_cdn(&state, &url, &channel_id, None, true).await {
                    Ok(r) => (r.status, r.body, None),
                    Err(e) => (StatusCode::BAD_GATEWAY, Vec::new(), Some(e)),
                };

            if !status.is_success() {
                state.hdnea_cache.write().await.remove(&channel_id);
                if let Ok(fresh_live) = resolve_jio_playback(&state, &channel_id, catchup).await {
                    if !fresh_live.hdnea.is_empty() {
                        state.set_hdnea(&channel_id, fresh_live.hdnea.clone()).await;
                    }
                    let stripped = strip_hdnea(&url);
                    if let Ok(r2) = fetch_jio_cdn(&state, &stripped, &channel_id, None, true).await
                    {
                        status = r2.status;
                        body = r2.body;
                        effective_url = stripped;
                        last_err = None;
                    }
                    if !status.is_success() {
                        let mut seen = Vec::new();
                        for q_try in [
                            quality,
                            Quality::Auto,
                            Quality::High,
                            Quality::Medium,
                            Quality::Low,
                        ] {
                            let cand = fresh_live.select_best_hls(q_try);
                            if cand.is_empty() || seen.contains(&cand) {
                                continue;
                            }
                            seen.push(cand.clone());
                            if let Ok(r3) =
                                fetch_jio_cdn(&state, &cand, &channel_id, None, true).await
                            {
                                status = r3.status;
                                body = r3.body;
                                effective_url = cand;
                                last_err = None;
                                if status.is_success() {
                                    break;
                                }
                            }
                        }
                    }
                }
            }

            if !status.is_success() {
                tracing::warn!(
                    "JioTV manifest failed: {status} ch={channel_id} url={effective_url} err={last_err:?}"
                );
                let msg = if body.is_empty() {
                    last_err.unwrap_or_else(|| format!("HTTP {status}"))
                } else {
                    String::from_utf8_lossy(&body).to_string()
                };
                return (status, msg).into_response();
            }

            let text = String::from_utf8_lossy(&body);
            let rewritten = rewrite_m3u8(
                &state,
                &text,
                &effective_url,
                Some((&channel_id, catchup)),
                Some(quality),
                None,
            )
            .await;
            (
                [
                    (header::CONTENT_TYPE, "application/vnd.apple.mpegurl"),
                    (header::CACHE_CONTROL, "no-store, no-cache, must-revalidate"),
                ],
                rewritten,
            )
                .into_response()
        }
        _ => (StatusCode::BAD_REQUEST, "Invalid manifest token").into_response(),
    }
}

fn parse_u64_attr(line: &str, key: &str) -> u64 {
    let pat = format!("{key}=");
    if let Some(pos) = line.find(&pat) {
        let rest = &line[pos + pat.len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        return digits.parse::<u64>().unwrap_or(0);
    }
    0
}

fn parse_height_attr(line: &str) -> u32 {
    if let Some(pos) = line.find("RESOLUTION=") {
        let rest = &line[pos + "RESOLUTION=".len()..];
        let tok: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == 'x' || *c == 'X')
            .collect();
        if let Some((_, h)) = tok.split_once(['x', 'X']) {
            return h.parse::<u32>().unwrap_or(0);
        }
    }
    0
}

fn parse_quoted_attr(line: &str, key: &str) -> Option<String> {
    let pat = format!("{key}=\"");
    let pos = line.find(&pat)?;
    let rest = &line[pos + pat.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// For native FFmpeg playback, filters a multi-variant HLS master playlist down to
/// the single stream matching `quality` (`Auto`/`High` -> highest bitrate/resolution).
fn select_master_variant_lines(body: &str, quality: Quality) -> String {
    if !body.contains("#EXT-X-STREAM-INF:") {
        return body.to_string();
    }

    struct Variant {
        height: u32,
        bandwidth: u64,
        inf_line: String,
        uri_line: String,
        audio_group: Option<String>,
    }

    let lines: Vec<&str> = body.lines().collect();
    let mut header_lines: Vec<&str> = Vec::new();
    let mut media_lines: Vec<&str> = Vec::new();
    let mut variants: Vec<Variant> = Vec::new();

    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.starts_with("#EXT-X-STREAM-INF:") {
            let bw = parse_u64_attr(trimmed, "BANDWIDTH")
                .max(parse_u64_attr(trimmed, "AVERAGE-BANDWIDTH"));
            let h = parse_height_attr(trimmed);
            let audio_group = parse_quoted_attr(trimmed, "AUDIO");
            let mut j = i + 1;
            while j < lines.len()
                && (lines[j].trim().is_empty() || lines[j].trim().starts_with('#'))
            {
                j += 1;
            }
            if j < lines.len() {
                variants.push(Variant {
                    height: h,
                    bandwidth: bw,
                    inf_line: lines[i].to_string(),
                    uri_line: lines[j].to_string(),
                    audio_group,
                });
                i = j + 1;
                continue;
            }
        } else if trimmed.starts_with("#EXT-X-I-FRAME-STREAM-INF:") {
            i += 1;
            continue;
        } else if trimmed.starts_with("#EXT-X-MEDIA:") {
            if !trimmed.contains("TYPE=SUBTITLES") {
                media_lines.push(lines[i]);
            }
        } else if !trimmed.is_empty() {
            header_lines.push(lines[i]);
        }
        i += 1;
    }

    if variants.is_empty() {
        return body.to_string();
    }

    variants.sort_by(|a, b| {
        a.height
            .cmp(&b.height)
            .then_with(|| a.bandwidth.cmp(&b.bandwidth))
    });

    let chosen_idx = match quality {
        Quality::High | Quality::Auto => variants.len() - 1,
        Quality::Medium => variants.len() / 2,
        Quality::Low => 0,
    };
    let chosen = &variants[chosen_idx];

    let mut out = String::with_capacity(body.len());
    for h in header_lines {
        out.push_str(h);
        out.push('\n');
    }
    for m in media_lines {
        if let Some(grp) = &chosen.audio_group {
            if m.contains("TYPE=AUDIO") {
                if let Some(mgrp) = parse_quoted_attr(m, "GROUP-ID") {
                    if &mgrp != grp {
                        continue;
                    }
                }
            }
        }
        out.push_str(m);
        out.push('\n');
    }
    out.push_str(&chosen.inf_line);
    out.push('\n');
    out.push_str(&chosen.uri_line);
    out.push('\n');
    out
}

async fn rewrite_m3u8(
    state: &ProxyState,
    body: &str,
    base_url: &str,
    jio: Option<(&str, Option<Catchup>)>,
    preferred_quality: Option<Quality>,
    custom: Option<CustomHeaders>,
) -> String {
    let jio_channel_id = jio.map(|(id, _)| id);
    let catchup = jio.and_then(|(_, c)| c);
    // Standard JioTV streams: record what the master playlist offers and what we picked.
    if let (Some(q), Some(ch_id)) = (preferred_quality, jio_channel_id) {
        let offered = master_variant_heights(body);
        if !offered.is_empty() {
            let playing = match q {
                Quality::High | Quality::Auto => offered.first().copied(),
                Quality::Medium => offered.get(offered.len() / 2).copied(),
                Quality::Low => offered.last().copied(),
            };
            let key = format!("jio:{ch_id}");
            let changed = state
                .quality_report(&key)
                .map(|p| p.offered != offered || p.playing != playing)
                .unwrap_or(true);
            if changed {
                state.store_quality_report(
                    &key,
                    QualityReport {
                        engine: "Standard (HLS)",
                        offered,
                        blocked: Vec::new(),
                        playing,
                        updated: Some(std::time::SystemTime::now()),
                    },
                );
            }
        }
    }
    let filtered_body = match preferred_quality {
        Some(q) => select_master_variant_lines(body, q),
        None => body.to_string(),
    };
    let body = filtered_body.as_str();
    let base = Url::parse(base_url).ok();
    let base_query = base
        .as_ref()
        .and_then(|u| u.query())
        .map(|q| {
            q.split('&')
                .filter(|p| !p.starts_with("hdnea=") && !p.starts_with("__hdnea__="))
                .collect::<Vec<_>>()
                .join("&")
        })
        .unwrap_or_default();

    let hdnea = if let Some(ch) = jio_channel_id {
        state
            .get_hdnea(ch)
            .await
            .or_else(|| extract_hdnea(base_url))
    } else {
        None
    };

    let resolve_url = |raw: &str| -> String {
        let trimmed = raw.trim();
        if trimmed.starts_with("data:") || trimmed.starts_with("skd:") {
            return trimmed.to_string();
        }
        let mut resolved = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else if let Some(b) = &base {
            b.join(trimmed)
                .map(|u| u.to_string())
                .unwrap_or_else(|_| trimmed.to_string())
        } else {
            trimmed.to_string()
        };
        if !base_query.is_empty() && !resolved.contains('?') {
            resolved.push('?');
            resolved.push_str(&base_query);
        }
        if let Some(tok) = &hdnea {
            if !resolved.contains("hdnea=") {
                let sep = if resolved.contains('?') { '&' } else { '?' };
                resolved.push(sep);
                resolved.push_str("__hdnea__=");
                resolved.push_str(tok);
            }
        }
        resolved
    };

    let uri_re = Regex::new(r#"URI="([^"]+)""#).unwrap();
    let mut out = String::with_capacity(body.len() * 2);

    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }

        if trimmed.starts_with("#EXT-X-KEY") {
            if let Some(caps) = uri_re.captures(trimmed) {
                let orig = &caps[1];
                let resolved = resolve_url(orig);
                let proxy_url = if resolved.starts_with("data:") || resolved.starts_with("skd:") {
                    resolved
                } else if let Some(ch) = jio_channel_id {
                    let key_id = state
                        .register_entry(UpstreamKind::JioKey {
                            url: resolved,
                            channel_id: ch.to_string(),
                            catchup,
                        })
                        .await;
                    format!("{}/hls/key/{key_id}.key", state.base_url())
                } else {
                    let key_id = state
                        .register_entry(UpstreamKind::SamsungKey {
                            url: resolved,
                            hdrs: custom.clone(),
                        })
                        .await;
                    format!("{}/hls/key/{key_id}.key", state.base_url())
                };
                let replaced = uri_re.replace(trimmed, format!(r#"URI="{proxy_url}""#));
                out.push_str(&replaced);
                out.push('\n');
                continue;
            }
        }

        if trimmed.starts_with("#EXT-X-MAP") || trimmed.starts_with("#EXT-X-MEDIA") {
            if let Some(caps) = uri_re.captures(trimmed) {
                let orig = &caps[1];
                let resolved = resolve_url(orig);
                let is_manifest = resolved
                    .split('?')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .ends_with(".m3u8");
                let ext = segment_extension(&resolved);
                let proxy_url = match (jio_channel_id, is_manifest) {
                    (Some(ch), true) => {
                        let id = state
                            .register_entry(UpstreamKind::JioManifest {
                                url: resolved,
                                channel_id: ch.to_string(),
                                quality: Quality::Auto,
                                catchup,
                            })
                            .await;
                        format!("{}/hls/manifest/{id}.m3u8", state.base_url())
                    }
                    (Some(ch), false) => {
                        let id = state
                            .register_entry(UpstreamKind::JioSegment {
                                url: resolved,
                                channel_id: ch.to_string(),
                                catchup,
                            })
                            .await;
                        format!("{}/hls/seg/{id}{ext}", state.base_url())
                    }
                    (None, true) => {
                        let id = state
                            .register_entry(UpstreamKind::SamsungManifest {
                                url: resolved,
                                quality: preferred_quality,
                                hdrs: custom.clone(),
                            })
                            .await;
                        format!("{}/hls/manifest/{id}.m3u8", state.base_url())
                    }
                    (None, false) => {
                        let id = state
                            .register_entry(UpstreamKind::SamsungSegment {
                                url: resolved,
                                hdrs: custom.clone(),
                            })
                            .await;
                        format!("{}/hls/seg/{id}{ext}", state.base_url())
                    }
                };
                let replaced = uri_re.replace(trimmed, format!(r#"URI="{proxy_url}""#));
                out.push_str(&replaced);
                out.push('\n');
                continue;
            }
        }

        if trimmed.starts_with('#') {
            out.push_str(line);
            out.push('\n');
            continue;
        }

        let resolved = resolve_url(trimmed);
        let path_part = resolved
            .split('?')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if path_part.ends_with(".m3u8") {
            let id = match jio_channel_id {
                Some(ch) => {
                    state
                        .register_entry(UpstreamKind::JioManifest {
                            url: resolved,
                            channel_id: ch.to_string(),
                            quality: Quality::Auto,
                            catchup,
                        })
                        .await
                }
                None => {
                    state
                        .register_entry(UpstreamKind::SamsungManifest {
                            url: resolved,
                            quality: preferred_quality,
                            hdrs: custom.clone(),
                        })
                        .await
                }
            };
            out.push_str(&format!("{}/hls/manifest/{id}.m3u8\n", state.base_url()));
        } else {
            let ext = segment_extension(&resolved);
            let id = match jio_channel_id {
                Some(ch) => {
                    state
                        .register_entry(UpstreamKind::JioSegment {
                            url: resolved,
                            channel_id: ch.to_string(),
                            catchup,
                        })
                        .await
                }
                None => {
                    state
                        .register_entry(UpstreamKind::SamsungSegment {
                            url: resolved,
                            hdrs: custom.clone(),
                        })
                        .await
                }
            };
            out.push_str(&format!("{}/hls/seg/{id}{ext}\n", state.base_url()));
        }
    }

    out
}

async fn hls_key_handler(State(state): State<ProxyState>, Path(id): Path<String>) -> Response {
    let clean_id = id.split('.').next().unwrap_or(&id);
    let Some(entry) = state.get_entry(clean_id).await else {
        return (StatusCode::NOT_FOUND, "Unknown key token").into_response();
    };

    match entry {
        UpstreamKind::SamsungKey { url, hdrs } => {
            let hdrs = state.plain_request_headers(&hdrs).await;
            let resp =
                match send_samsung_get(&state.http, &url, hdrs, std::time::Duration::from_secs(8))
                    .await
                {
                    Ok(r) => r,
                    Err(e) => return (StatusCode::BAD_GATEWAY, e).into_response(),
                };
            let status =
                StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let bytes = resp.bytes().await.unwrap_or_default();
            (
                status,
                [(header::CONTENT_TYPE, "application/octet-stream")],
                bytes,
            )
                .into_response()
        }
        UpstreamKind::JioKey {
            url,
            channel_id,
            catchup,
        } => {
            let fetch_key = |target_url: &str| {
                let state = &state;
                let channel_id = &channel_id;
                let target_url = target_url.to_string();
                async move {
                    let mut last_err = String::new();
                    for attempt in 0..3 {
                        let creds = state.jiotv.credentials().await;
                        let mut headers =
                            state
                                .jiotv
                                .build_auth_headers(&creds, channel_id, "230203144000");
                        headers.insert(
                            reqwest::header::USER_AGENT,
                            HeaderValue::from_static(USER_AGENT_PLAYTV),
                        );
                        if let Some(tok) = state
                            .get_hdnea(channel_id)
                            .await
                            .or_else(|| extract_hdnea(&target_url))
                        {
                            if let Ok(hv) = HeaderValue::from_str(&format!("__hdnea__={tok}")) {
                                headers.insert(reqwest::header::COOKIE, hv);
                            }
                        }
                        if attempt >= 1 {
                            headers.insert(
                                reqwest::header::CONNECTION,
                                HeaderValue::from_static("close"),
                            );
                        }
                        match state
                            .http
                            .get(&target_url)
                            .headers(headers)
                            .timeout(Duration::from_secs(8))
                            .send()
                            .await
                        {
                            Ok(r) => {
                                let status = StatusCode::from_u16(r.status().as_u16())
                                    .unwrap_or(StatusCode::BAD_GATEWAY);
                                if (status.is_server_error()
                                    || status == StatusCode::TOO_MANY_REQUESTS)
                                    && attempt < 2
                                {
                                    last_err = format!("Upstream HTTP {status}");
                                    tokio::time::sleep(Duration::from_millis(
                                        120 * (attempt as u64 + 1),
                                    ))
                                    .await;
                                    continue;
                                }
                                if let Some(tok) = extract_hdnea_from_headers(r.headers()) {
                                    state.set_hdnea(channel_id, tok).await;
                                }
                                let bytes = r.bytes().await.unwrap_or_default().to_vec();
                                return Ok((status, bytes));
                            }
                            Err(e) => {
                                last_err = e.to_string();
                            }
                        }
                        if attempt < 2 {
                            tokio::time::sleep(Duration::from_millis(120 * (attempt as u64 + 1)))
                                .await;
                        }
                    }
                    Err(last_err)
                }
            };

            let (mut status, mut bytes) = match fetch_key(&url).await {
                Ok(v) => v,
                Err(e) => return (StatusCode::BAD_GATEWAY, e).into_response(),
            };

            if status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED {
                let _ = state.jiotv.refresh_access_token().await;
                state.hdnea_cache.write().await.remove(&channel_id);
                if let Ok(fresh_live) = resolve_jio_playback(&state, &channel_id, catchup).await {
                    if !fresh_live.hdnea.is_empty() {
                        state.set_hdnea(&channel_id, fresh_live.hdnea.clone()).await;
                    }
                }
                let stripped = strip_hdnea(&url);
                if let Ok((s2, b2)) = fetch_key(&stripped).await {
                    status = s2;
                    bytes = b2;
                }
            }

            (
                status,
                [(header::CONTENT_TYPE, "application/octet-stream")],
                bytes,
            )
                .into_response()
        }
        _ => (StatusCode::BAD_REQUEST, "Invalid key token").into_response(),
    }
}

async fn hls_seg_handler(
    State(state): State<ProxyState>,
    Path(id): Path<String>,
    req_headers: AxumHeaderMap,
) -> Response {
    let clean_id = id.split('.').next().unwrap_or(&id);
    let Some(entry) = state.get_entry(clean_id).await else {
        return (StatusCode::NOT_FOUND, "Unknown segment token").into_response();
    };
    let range_hdr = req_headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    match entry {
        UpstreamKind::SamsungSegment { url, hdrs: custom } => {
            tracing::debug!("hls_seg samsung req id={clean_id}");
            let mut hdrs = state.plain_request_headers(&custom).await;
            if let Some(r) = &range_hdr {
                if let Ok(hv) = HeaderValue::from_str(r) {
                    hdrs.insert(reqwest::header::RANGE, hv);
                }
            }
            // Free IPTV hosts are often far away and slow: give their segments longer.
            let attempt_timeout = if custom.is_some() {
                std::time::Duration::from_secs(30)
            } else {
                std::time::Duration::from_secs(9)
            };
            let resp = match send_samsung_get(&state.http, &url, hdrs, attempt_timeout).await {
                Ok(r) => r,
                Err(e) => return (StatusCode::BAD_GATEWAY, e).into_response(),
            };
            let status =
                StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let final_url = resp.url().to_string();
            let upstream_ct = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let content_range = resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let ct = segment_content_type(&id, upstream_ct.as_deref());
            // A body that fails mid-read (timeout, reset) must not reach the player as a good,
            // empty segment: report it so the player retries.
            let bytes = match resp.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    tracing::warn!("hls_seg body read failed id={clean_id}: {e}");
                    return (StatusCode::BAD_GATEWAY, e.to_string()).into_response();
                }
            };
            // Some playlists have no .m3u8 extension (e.g. "variant.php?…"), so they were
            // registered as segments. Serve them rewritten, like any other playlist.
            let looks_like_playlist = upstream_ct
                .as_deref()
                .is_some_and(|c| c.to_ascii_lowercase().contains("mpegurl"))
                || bytes.starts_with(b"#EXTM3U");
            if status.is_success() && looks_like_playlist {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let rewritten = rewrite_m3u8(&state, &text, &final_url, None, None, custom).await;
                return (
                    [
                        (header::CONTENT_TYPE, "application/vnd.apple.mpegurl"),
                        (header::CACHE_CONTROL, "no-store, no-cache, must-revalidate"),
                    ],
                    rewritten,
                )
                    .into_response();
            }
            tracing::debug!(
                "hls_seg samsung done id={clean_id} status={status} len={}",
                bytes.len()
            );
            let mut builder = Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, ct);
            if let Some(cr) = content_range {
                builder = builder.header(header::CONTENT_RANGE, cr);
            }
            builder
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        UpstreamKind::JioSegment {
            url,
            channel_id,
            catchup,
        } => {
            let mut res =
                match fetch_jio_cdn(&state, &url, &channel_id, range_hdr.as_deref(), true).await {
                    Ok(v) => v,
                    Err(e) => return (StatusCode::BAD_GATEWAY, e).into_response(),
                };
            if res.status == StatusCode::FORBIDDEN || res.status == StatusCode::UNAUTHORIZED {
                state.hdnea_cache.write().await.remove(&channel_id);
                if let Ok(fresh_live) = resolve_jio_playback(&state, &channel_id, catchup).await {
                    if !fresh_live.hdnea.is_empty() {
                        state.set_hdnea(&channel_id, fresh_live.hdnea.clone()).await;
                    }
                    let stripped = strip_hdnea(&url);
                    if let Ok(r2) =
                        fetch_jio_cdn(&state, &stripped, &channel_id, range_hdr.as_deref(), true)
                            .await
                    {
                        res = r2;
                    }
                }
            }
            let ct = segment_content_type(&id, res.content_type.as_deref());
            let mut builder = Response::builder()
                .status(res.status)
                .header(header::CONTENT_TYPE, ct);
            if let Some(cr) = res.content_range {
                builder = builder.header(header::CONTENT_RANGE, cr);
            }
            builder
                .body(Body::from(res.body))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        _ => (StatusCode::BAD_REQUEST, "Invalid segment token").into_response(),
    }
}

async fn drm_cmd_handler(
    State(state): State<ProxyState>,
    Path(action): Path<String>,
) -> impl IntoResponse {
    tracing::info!("drm_cmd: {action}");
    if !action.starts_with("dbg:") {
        if let Ok(mut q) = state.cmd_queue.lock() {
            q.push(action);
        }
    }
    StatusCode::NO_CONTENT
}

async fn drm_quality_handler(
    State(state): State<ProxyState>,
    axum::Json(ping): axum::Json<QualityPing>,
) -> impl IntoResponse {
    if ping.ch.is_empty() {
        return StatusCode::BAD_REQUEST;
    }
    let previous = state.quality_report(&ping.ch);
    let report = QualityReport {
        engine: "Protected (Widevine)",
        offered: sorted_heights(ping.offered),
        blocked: sorted_heights(ping.blocked),
        playing: ping.playing.filter(|h| *h > 0),
        updated: Some(std::time::SystemTime::now()),
    };
    // Adaptation events repeat the same numbers: only log real changes.
    let changed = previous
        .map(|p| {
            p.offered != report.offered
                || p.blocked != report.blocked
                || p.playing != report.playing
        })
        .unwrap_or(true);
    if changed {
        state.store_quality_report(&ping.ch, report);
    }
    StatusCode::NO_CONTENT
}

async fn drm_ping_handler(Path(tag): Path<String>) -> impl IntoResponse {
    tracing::info!("drm_ping: {tag}");
    ([(header::CONTENT_TYPE, "application/javascript")], "// ok")
}

#[derive(Debug, Deserialize)]
struct DrmPlayerQuery {
    provider: String,
    id: String,
    q: Option<String>,
    catchup_srno: Option<i64>,
    begin: Option<i64>,
    end: Option<i64>,
    /// Programme title, for catch-up.
    title: Option<String>,
}

async fn drm_hls_player_handler(
    State(state): State<ProxyState>,
    Query(query): Query<DrmPlayerQuery>,
) -> Response {
    let quality = parse_quality(query.q.as_deref());
    if query.provider == "iptv" {
        let ch_opt = state.channels.read().await.get(&query.id).cloned();
        let Some(ch) = ch_opt else {
            return (StatusCode::NOT_FOUND, "Channel not found").into_response();
        };
        let hls_url = state.hls_url_for_channel(&ch, quality).await;
        return Html(render_hls_player_html(&ch.name, &hls_url)).into_response();
    }
    if query.provider == "samsung" {
        let ch_key = format!("sam:{}", query.id);
        let ch_opt = state.channels.read().await.get(&ch_key).cloned();
        let Some(ch) = ch_opt else {
            return (StatusCode::NOT_FOUND, "Samsung channel not found").into_response();
        };
        let hls_url = state.hls_url_for_channel(&ch, quality).await;
        return Html(render_hls_player_html(&ch.name, &hls_url)).into_response();
    }

    let ch_key = format!("jio:{}", query.id);
    let ch_name = state
        .channels
        .read()
        .await
        .get(&ch_key)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| format!("JioTV {}", query.id));
    let catchup = Catchup::from_query(query.catchup_srno, query.begin, query.end);
    let hls_url = format!(
        "{}/hls/live/{}?q={}{}",
        state.base_url(),
        urlencoding::encode(&query.id),
        quality.as_str(),
        catchup_suffix(catchup)
    );
    Html(render_hls_player_html(&ch_name, &hls_url)).into_response()
}

async fn drm_player_handler(
    State(state): State<ProxyState>,
    Query(query): Query<DrmPlayerQuery>,
) -> Response {
    let quality = parse_quality(query.q.as_deref());
    let dashtime_url = format!("{}/drm/dashtime", state.base_url());

    if query.provider == "samsung" {
        let ch_key = format!("sam:{}", query.id);
        let ch_opt = state.channels.read().await.get(&ch_key).cloned();
        let Some(ch) = ch_opt else {
            return (StatusCode::NOT_FOUND, "Samsung channel not found").into_response();
        };

        // Resolve redirects (e.g. jmp2.uk/stvp-...) so we know the real final URL & type
        let mut resolved_url = state.resolve_samsung_upstream(&ch.stream_url).await;
        let hdrs = state.samsung_request_headers().await;
        if let Ok(resp) = state.http.get(&resolved_url).headers(hdrs).send().await {
            resolved_url = resp.url().to_string();
        }

        let is_mpd = resolved_url
            .split('?')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .ends_with(".mpd");

        if !is_mpd && ch.license_url.is_none() {
            let id = state
                .register_entry(UpstreamKind::SamsungManifest {
                    url: resolved_url,
                    quality: None,
                    hdrs: None,
                })
                .await;
            let hls_proxy = format!("{}/hls/manifest/{id}.m3u8", state.base_url());
            return Html(render_hls_player_html(&ch.name, &hls_proxy)).into_response();
        }

        let play_url = if is_mpd {
            let mpd_id = state
                .register_entry(UpstreamKind::DrmMpd {
                    url: resolved_url.clone(),
                    channel_id: ch.raw_id.clone(),
                    provider: Provider::SamsungTvPlus,
                    quality,
                    catchup: None,
                })
                .await;
            format!("{}/drm/mpd/{mpd_id}", state.base_url())
        } else {
            let id = state
                .register_entry(UpstreamKind::SamsungManifest {
                    url: resolved_url.clone(),
                    quality: None,
                    hdrs: None,
                })
                .await;
            format!("{}/hls/manifest/{id}.m3u8", state.base_url())
        };

        let license_proxy_url = if let Some(lic) = &ch.license_url {
            let lic_id = state
                .register_entry(UpstreamKind::DrmLicense {
                    license_url: lic.clone(),
                    mpd_url: resolved_url,
                    channel_id: ch.raw_id.clone(),
                    provider: Provider::SamsungTvPlus,
                })
                .await;
            Some(format!("{}/drm/license/{lic_id}", state.base_url()))
        } else {
            None
        };

        let hls_fallback = format!(
            "{}/drm/hls-player?provider=samsung&id={}&q={}",
            state.base_url(),
            urlencoding::encode(&ch.raw_id),
            quality.as_str()
        );

        let meta = state
            .build_drm_meta(Some(&ch), &ch.name, &ch_key, quality)
            .await;
        let html = render_drm_player_html(
            &meta,
            &play_url,
            license_proxy_url.as_deref(),
            &dashtime_url,
            Some(&hls_fallback),
        );
        return Html(html).into_response();
    }

    // JioTV DRM player
    let ch_key = format!("jio:{}", query.id);
    let ch_opt = state.channels.read().await.get(&ch_key).cloned();
    let ch_name = ch_opt
        .as_ref()
        .map(|c| c.name.clone())
        .unwrap_or_else(|| format!("JioTV {}", query.id));

    let catchup = Catchup::from_query(query.catchup_srno, query.begin, query.end);
    let live = match resolve_jio_playback(&state, &query.id, catchup).await {
        Ok(res) => res,
        Err(e) => {
            tracing::warn!("drm_player playback lookup failed id={}: {e}", query.id);
            return (StatusCode::BAD_GATEWAY, e).into_response();
        }
    };
    if let Some(token) = live.mpd_token(quality) {
        state.set_hdnea(&query.id, token).await;
    }

    let mpd_url = live.select_best_mpd(quality);
    let hls_fallback_page = format!(
        "{}/drm/hls-player?provider=jio&id={}&q={}{}",
        state.base_url(),
        urlencoding::encode(&query.id),
        quality.as_str(),
        catchup_suffix(catchup)
    );

    if mpd_url.is_empty() {
        let hls_url = format!(
            "{}/hls/live/{}?q={}{}",
            state.base_url(),
            urlencoding::encode(&query.id),
            quality.as_str(),
            catchup_suffix(catchup)
        );
        return Html(render_hls_player_html(&ch_name, &hls_url)).into_response();
    }

    let play_url = if live.algo_name == "timesplay" {
        mpd_url.clone()
    } else {
        let mpd_id = state
            .register_entry(UpstreamKind::DrmMpd {
                url: mpd_url.clone(),
                channel_id: query.id.clone(),
                provider: Provider::JioTv,
                quality,
                catchup,
            })
            .await;
        format!("{}/drm/mpd/{mpd_id}", state.base_url())
    };

    let license_proxy_url = if !live.license_url.is_empty() {
        let lic_id = state
            .register_entry(UpstreamKind::DrmLicense {
                license_url: live.license_url.clone(),
                mpd_url,
                channel_id: query.id.clone(),
                provider: Provider::JioTv,
            })
            .await;
        Some(format!("{}/drm/license/{lic_id}", state.base_url()))
    } else {
        None
    };

    let mut meta = state
        .build_drm_meta(ch_opt.as_ref(), &ch_name, &ch_key, quality)
        .await;
    if catchup.is_some() {
        // The guide data above describes what is on air now, not the programme being replayed.
        meta.is_catchup = true;
        meta.show_title = query.title.clone().unwrap_or_default();
        meta.start_ms = 0;
        meta.end_ms = 0;
        meta.next_title = String::new();
    }
    let html = render_drm_player_html(
        &meta,
        &play_url,
        license_proxy_url.as_deref(),
        &dashtime_url,
        Some(&hls_fallback_page),
    );
    tracing::info!(
        "drm_player served id={} algo='{}' has_lic={}",
        query.id,
        live.algo_name,
        license_proxy_url.is_some()
    );
    Html(html).into_response()
}

async fn drm_mpd_handler(State(state): State<ProxyState>, Path(id): Path<String>) -> Response {
    let Some(UpstreamKind::DrmMpd {
        url,
        channel_id,
        provider,
        quality,
        catchup,
    }) = state.get_entry(&id).await
    else {
        return (StatusCode::NOT_FOUND, "Unknown MPD token").into_response();
    };

    let (final_url, status, body_bytes) = match provider {
        Provider::JioTv => {
            if !state.jiotv.credentials().await.is_logged_in() {
                return (StatusCode::UNAUTHORIZED, crate::jiotv::SESSION_ENDED_MSG).into_response();
            }
            let mut active_url = url.clone();
            let mut res = match fetch_jio_cdn(&state, &active_url, &channel_id, None, false).await {
                Ok(v) => v,
                Err(e) => return (StatusCode::BAD_GATEWAY, e).into_response(),
            };
            if res.status == StatusCode::FORBIDDEN || res.status == StatusCode::UNAUTHORIZED {
                state.hdnea_cache.write().await.remove(&channel_id);
                let stripped = strip_hdnea(&active_url);
                if let Ok(r2) = fetch_jio_cdn(&state, &stripped, &channel_id, None, false).await {
                    res = r2;
                    active_url = stripped;
                }
                if res.status == StatusCode::FORBIDDEN || res.status == StatusCode::UNAUTHORIZED {
                    if let Ok(live) = resolve_jio_playback(&state, &channel_id, catchup).await {
                        if let Some(token) = live.mpd_token(quality) {
                            state.set_hdnea(&channel_id, token).await;
                        }
                        let fresh = live.select_best_mpd(quality);
                        if !fresh.is_empty() {
                            if let Ok(r3) =
                                fetch_jio_cdn(&state, &fresh, &channel_id, None, false).await
                            {
                                res = r3;
                                active_url = fresh;
                            }
                        }
                    }
                }
            }
            (active_url, res.status, res.body)
        }
        Provider::SamsungTvPlus | Provider::Iptv => {
            let hdrs = state.samsung_request_headers().await;
            let resp = match state.http.get(&url).headers(hdrs).send().await {
                Ok(r) => r,
                Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
            };
            let resolved = resp.url().to_string();
            let s = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let b = resp.bytes().await.unwrap_or_default().to_vec();
            (resolved, s, b)
        }
    };

    if !status.is_success() {
        tracing::warn!("drm_mpd upstream failed id={} status={status}", channel_id);
        return (status, String::from_utf8_lossy(&body_bytes).to_string()).into_response();
    }
    tracing::info!(
        "drm_mpd served id={} status={status} len={}",
        channel_id,
        body_bytes.len()
    );

    let mut mpd_text = String::from_utf8_lossy(&body_bytes).to_string();

    // Record CDN publishTime for /drm/dashtime
    let pub_re = Regex::new(r#"publishTime="([^"]+)""#).unwrap();
    if let Some(caps) = pub_re.captures(&mpd_text) {
        if let Ok(dt) = DateTime::parse_from_rfc3339(&caps[1]) {
            *state.cdn_clock.write().await = Some((dt.with_timezone(&Utc), Instant::now()));
        }
    }

    if !mpd_text.contains("<UTCTiming") {
        let utc_el = format!(
            r#"<UTCTiming schemeIdUri="urn:mpeg:dash:utc:http-xsdate:2014" value="{}/drm/dashtime"/>"#,
            state.base_url()
        );
        let mpd_tag_re = Regex::new(r"<MPD[^>]*>").unwrap();
        mpd_text = mpd_tag_re
            .replace(&mpd_text, |caps: &regex::Captures| {
                format!("{}{}", &caps[0], utc_el)
            })
            .into_owned();
    }

    let (base_dir, extra_query) = if let Ok(parsed) = Url::parse(&final_url) {
        let extra = parsed
            .query()
            .map(|q| {
                q.split('&')
                    .filter(|p| !p.starts_with("hdnea=") && !p.starts_with("__hdnea__="))
                    .collect::<Vec<_>>()
                    .join("&")
            })
            .unwrap_or_default();
        let mut base = parsed.clone();
        base.set_query(None);
        let path = base.path().to_string();
        let dir_path = match path.rfind('/') {
            Some(idx) => &path[..=idx],
            None => "/",
        };
        base.set_path(dir_path);
        (base.to_string(), extra)
    } else {
        (final_url.clone(), String::new())
    };

    let base_url_re = Regex::new(r"<BaseURL[^>]*>([^<]*)</BaseURL>").unwrap();
    let effective_base_dir = if let Some(caps) = base_url_re.captures(&mpd_text) {
        let inner = caps[1].trim().replace("&amp;", "&");
        if inner.starts_with("http://") || inner.starts_with("https://") {
            inner
        } else if let Ok(u) = Url::parse(&base_dir).and_then(|b| b.join(&inner)) {
            u.to_string()
        } else {
            base_dir.clone()
        }
    } else {
        base_dir.clone()
    };

    let dash_id = Uuid::new_v4().simple().to_string();
    {
        let mut bases = state.dash_bases.write().await;
        if bases.len() > 2000 {
            bases.clear();
        }
        bases.insert(
            dash_id.clone(),
            DrmDashBase {
                base_url: effective_base_dir,
                extra_query,
                channel_id,
                provider,
                quality,
                catchup,
            },
        );
    }

    let local_base = format!("{}/drm/dash/{dash_id}/", state.base_url());
    if base_url_re.is_match(&mpd_text) {
        mpd_text = base_url_re
            .replace_all(&mpd_text, format!("<BaseURL>{local_base}</BaseURL>"))
            .into_owned();
    } else {
        let period_re = Regex::new(r"<Period(\s+[^>]*?)?\s*>").unwrap();
        mpd_text = period_re
            .replace(&mpd_text, |caps: &regex::Captures| {
                format!("{}\n<BaseURL>{local_base}</BaseURL>", &caps[0])
            })
            .into_owned();
    }

    ([(header::CONTENT_TYPE, "application/dash+xml")], mpd_text).into_response()
}

async fn drm_dashtime_handler(State(state): State<ProxyState>) -> impl IntoResponse {
    let now = if let Some((pt, fetched_at)) = *state.cdn_clock.read().await {
        let elapsed = ChronoDuration::from_std(fetched_at.elapsed()).unwrap_or_default();
        pt + elapsed
    } else {
        Utc::now()
    };
    (
        [
            (
                header::CONTENT_TYPE,
                "text/plain; charset=utf-8".to_string(),
            ),
            (header::DATE, now.to_rfc2822()),
        ],
        now.to_rfc3339(),
    )
}

async fn drm_dash_segment_handler(
    State(state): State<ProxyState>,
    Path((dash_id, rest)): Path<(String, String)>,
    req_headers: AxumHeaderMap,
    raw_query: axum::extract::RawQuery,
) -> Response {
    let Some(base_info) = state.dash_bases.read().await.get(&dash_id).cloned() else {
        return (StatusCode::NOT_FOUND, "Unknown DASH base").into_response();
    };

    let clean_rest = rest.trim_start_matches('/');
    let mut target = if let Ok(base) = Url::parse(&base_info.base_url) {
        base.join(clean_rest)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| format!("{}{}", base_info.base_url, clean_rest))
    } else {
        format!("{}{}", base_info.base_url, clean_rest)
    };
    if let Some(q) = &raw_query.0 {
        if !q.is_empty() {
            let sep = if target.contains('?') { '&' } else { '?' };
            target.push(sep);
            target.push_str(q);
        }
    }
    if !base_info.extra_query.is_empty() && !target.contains('?') {
        target.push('?');
        target.push_str(&base_info.extra_query);
    }

    let range_hdr = req_headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    match base_info.provider {
        Provider::SamsungTvPlus | Provider::Iptv => {
            let hdrs = state.samsung_request_headers().await;
            let mut req = state.http.get(&target).headers(hdrs);
            if let Some(r) = &range_hdr {
                req = req.header(reqwest::header::RANGE, r);
            }
            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
            };
            let s = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let ct = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("video/mp4")
                .to_string();
            let b = resp.bytes().await.unwrap_or_default();
            (s, [(header::CONTENT_TYPE, ct)], b).into_response()
        }
        Provider::JioTv => {
            let mut res = match fetch_jio_cdn(
                &state,
                &target,
                &base_info.channel_id,
                range_hdr.as_deref(),
                false,
            )
            .await
            {
                Ok(v) => v,
                Err(e) => return (StatusCode::BAD_GATEWAY, e).into_response(),
            };
            if res.status == StatusCode::FORBIDDEN || res.status == StatusCode::UNAUTHORIZED {
                state
                    .hdnea_cache
                    .write()
                    .await
                    .remove(&base_info.channel_id);
                let stripped = strip_hdnea(&target);
                if let Ok(r2) = fetch_jio_cdn(
                    &state,
                    &stripped,
                    &base_info.channel_id,
                    range_hdr.as_deref(),
                    false,
                )
                .await
                {
                    res = r2;
                }
                // Tokens last about two minutes, so one can expire while the player is paused.
                if res.status == StatusCode::FORBIDDEN || res.status == StatusCode::UNAUTHORIZED {
                    let channel_id = &base_info.channel_id;
                    let fresh = resolve_jio_playback(&state, channel_id, base_info.catchup).await;
                    if let Some(token) = fresh.ok().and_then(|f| f.mpd_token(base_info.quality)) {
                        state.set_hdnea(channel_id, token).await;
                        let range = range_hdr.as_deref();
                        if let Ok(r3) =
                            fetch_jio_cdn(&state, &stripped, channel_id, range, false).await
                        {
                            res = r3;
                        }
                    }
                }
            }
            tracing::info!(
                "drm_dash jio rest={} -> {} ({} bytes)",
                clean_rest,
                res.status,
                res.body.len()
            );
            let mut builder = Response::builder().status(res.status).header(
                header::CONTENT_TYPE,
                res.content_type.unwrap_or_else(|| "video/mp4".to_string()),
            );
            if let Some(cr) = res.content_range {
                builder = builder.header(header::CONTENT_RANGE, cr);
            }
            builder
                .body(Body::from(res.body))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
    }
}

async fn drm_license_handler(
    State(state): State<ProxyState>,
    Path(id): Path<String>,
    _req_headers: AxumHeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Some(UpstreamKind::DrmLicense {
        license_url,
        mpd_url,
        channel_id,
        provider,
    }) = state.get_entry(&id).await
    else {
        return (StatusCode::NOT_FOUND, "Unknown license token").into_response();
    };

    let resp = match provider {
        Provider::JioTv => {
            let mut cookie_pairs: Vec<String> = Vec::new();
            let cached_hdnea = state
                .get_hdnea(&channel_id)
                .await
                .or_else(|| extract_hdnea(&mpd_url));

            if !mpd_url.is_empty() {
                let mut head_req = state
                    .http
                    .head(&mpd_url)
                    .header(reqwest::header::USER_AGENT, USER_AGENT_PLAYTV);
                if let Some(tok) = &cached_hdnea {
                    head_req = head_req.header(reqwest::header::COOKIE, format!("__hdnea__={tok}"));
                }
                if let Ok(head_resp) = head_req.send().await {
                    for val in head_resp.headers().get_all(reqwest::header::SET_COOKIE) {
                        if let Ok(s) = val.to_str() {
                            if let Some(pair) = s.split(';').next() {
                                let trimmed = pair.trim();
                                if trimmed.contains('=') {
                                    cookie_pairs.push(trimmed.to_string());
                                }
                            }
                        }
                    }
                }
            }

            if let Some(tok) = &cached_hdnea {
                if !cookie_pairs.iter().any(|c| c.starts_with("__hdnea__=")) {
                    cookie_pairs.push(format!("__hdnea__={tok}"));
                }
            }

            let build_lic_headers = |creds: &crate::models::JioCredentials| {
                let srno = Utc::now().format("%y%m%d%H%M%S000").to_string();
                let mut headers = state.jiotv.build_auth_headers(creds, &channel_id, &srno);
                headers.insert(
                    reqwest::header::USER_AGENT,
                    HeaderValue::from_static(USER_AGENT_PLAYTV),
                );
                headers.insert(
                    reqwest::header::CONTENT_TYPE,
                    HeaderValue::from_static("application/octet-stream"),
                );
                if !cookie_pairs.is_empty() {
                    if let Ok(hv) = HeaderValue::from_str(&cookie_pairs.join("; ")) {
                        headers.insert(reqwest::header::COOKIE, hv);
                    }
                }
                headers
            };

            let creds = state.jiotv.credentials().await;
            let mut r = match state
                .http
                .post(&license_url)
                .headers(build_lic_headers(&creds))
                .body(body.to_vec())
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
            };
            if (r.status().as_u16() == 401 || r.status().as_u16() == 419)
                && state.jiotv.refresh_access_token().await.is_ok()
            {
                let fresh = state.jiotv.credentials().await;
                if let Ok(r2) = state
                    .http
                    .post(&license_url)
                    .headers(build_lic_headers(&fresh))
                    .body(body.to_vec())
                    .send()
                    .await
                {
                    r = r2;
                }
            }
            r
        }
        Provider::SamsungTvPlus | Provider::Iptv => {
            match state
                .http
                .post(&license_url)
                .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                .body(body.to_vec())
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
            }
        }
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let resp_bytes = resp.bytes().await.unwrap_or_default();
    tracing::info!(
        "drm_license id={} status={status} req_bytes={} resp_bytes={}",
        channel_id,
        body.len(),
        resp_bytes.len()
    );
    (
        status,
        [(header::CONTENT_TYPE, "application/octet-stream")],
        resp_bytes,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::AppStore;

    #[test]
    fn catchup_needs_every_part_and_survives_the_url() {
        assert_eq!(Catchup::from_query(Some(1), Some(2), None), None);
        let c = Catchup {
            srno: 251225001,
            begin_ms: 1_000,
            end_ms: 2_000,
        };
        let url = Url::parse(&format!("http://127.0.0.1/x?q=auto{}", c.query_suffix())).unwrap();
        let get = |k: &str| {
            url.query_pairs()
                .find(|(name, _)| name == k)
                .and_then(|(_, v)| v.parse::<i64>().ok())
        };
        let back = Catchup::from_query(get("catchup_srno"), get("begin"), get("end"));
        assert_eq!(back, Some(c));
        assert_eq!(catchup_suffix(None), "");
    }

    #[tokio::test]
    async fn m3u8_rewrites_aes_key_and_segments() {
        let http = Client::new();
        let store = Arc::new(AppStore::new());
        let jiotv = Arc::new(JioTvClient::new(http.clone(), store));
        let state = ProxyState {
            port: 55555,
            http,
            jiotv,
            channels: Arc::new(RwLock::new(HashMap::new())),
            epg: Arc::new(RwLock::new(HashMap::new())),
            favorites: Arc::new(RwLock::new(Vec::new())),
            entries: Arc::new(Mutex::new(EntryStore::new())),
            dash_bases: Arc::new(RwLock::new(HashMap::new())),
            hdnea_cache: Arc::new(RwLock::new(HashMap::new())),
            cdn_clock: Arc::new(RwLock::new(None)),
            samsung_headers: Arc::new(RwLock::new(HashMap::new())),
            samsung_resolved: Arc::new(RwLock::new(HashMap::new())),
            no_redirect_http: build_no_redirect_client(),
            cmd_queue: Arc::new(Mutex::new(Vec::new())),
            quality_reports: Arc::new(std::sync::Mutex::new(HashMap::new())),
        };

        let replay = Catchup {
            srno: 7,
            begin_ms: 1,
            end_ms: 2,
        };
        let m3u8 = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"https://tv.media.jio.com/keys/143.pkey\"\n#EXTINF:4.0,\nseg001.ts\n";
        let out = rewrite_m3u8(
            &state,
            m3u8,
            "https://cdn.jio.com/bpk-tv/live/index.m3u8?__hdnea__=tok123",
            Some(("143", Some(replay))),
            Some(Quality::High),
            None,
        )
        .await;

        // A refresh of any of these must ask for the same past programme, not live TV.
        let kept = state
            .entries
            .lock()
            .unwrap()
            .map
            .values()
            .filter(|e| {
                matches!(e,
                    UpstreamKind::JioKey { catchup, .. }
                    | UpstreamKind::JioSegment { catchup, .. } if *catchup == Some(replay))
            })
            .count();
        assert_eq!(kept, 2);

        assert!(out.contains("http://127.0.0.1:55555/hls/key/"));
        assert!(out.contains(".key\""));
        assert!(out.contains("http://127.0.0.1:55555/hls/seg/"));
        assert!(out.contains(".ts"));
        assert!(!out.contains("https://tv.media.jio.com/keys/143.pkey"));
    }

    #[tokio::test]
    async fn m3u8_preserves_data_and_skd_key_uris() {
        let http = Client::new();
        let store = Arc::new(AppStore::new());
        let jiotv = Arc::new(JioTvClient::new(http.clone(), store));
        let state = ProxyState {
            port: 55555,
            http,
            jiotv,
            channels: Arc::new(RwLock::new(HashMap::new())),
            epg: Arc::new(RwLock::new(HashMap::new())),
            favorites: Arc::new(RwLock::new(Vec::new())),
            entries: Arc::new(Mutex::new(EntryStore::new())),
            dash_bases: Arc::new(RwLock::new(HashMap::new())),
            hdnea_cache: Arc::new(RwLock::new(HashMap::new())),
            cdn_clock: Arc::new(RwLock::new(None)),
            samsung_headers: Arc::new(RwLock::new(HashMap::new())),
            samsung_resolved: Arc::new(RwLock::new(HashMap::new())),
            no_redirect_http: build_no_redirect_client(),
            cmd_queue: Arc::new(Mutex::new(Vec::new())),
            quality_reports: Arc::new(std::sync::Mutex::new(HashMap::new())),
        };

        let data_uri = "data:text/plain;base64,AAAABnBzc2g=";
        let m3u8 = format!(
            "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"{data_uri}\",KEYFORMAT=\"urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed\"\n#EXTINF:4.0,\nseg001.m4s?token=abc\n"
        );
        let out = rewrite_m3u8(
            &state,
            &m3u8,
            "https://cdn.example.com/HLS_CMAF_DRM/index.m3u8?hdnts=exp=123",
            None,
            None,
            None,
        )
        .await;

        assert!(out.contains(&format!("URI=\"{data_uri}\"")));
        assert!(!out.contains("base64,AAAABnBzc2g=?"));
        assert!(out.contains("http://127.0.0.1:55555/hls/seg/"));
        assert!(out.contains(".m4s"));
    }

    #[tokio::test]
    async fn m3u8_rewrites_samsung_https_key_through_proxy() {
        let http = Client::new();
        let store = Arc::new(AppStore::new());
        let jiotv = Arc::new(JioTvClient::new(http.clone(), store));
        let state = ProxyState {
            port: 55555,
            http,
            jiotv,
            channels: Arc::new(RwLock::new(HashMap::new())),
            epg: Arc::new(RwLock::new(HashMap::new())),
            favorites: Arc::new(RwLock::new(Vec::new())),
            entries: Arc::new(Mutex::new(EntryStore::new())),
            dash_bases: Arc::new(RwLock::new(HashMap::new())),
            hdnea_cache: Arc::new(RwLock::new(HashMap::new())),
            cdn_clock: Arc::new(RwLock::new(None)),
            samsung_headers: Arc::new(RwLock::new(HashMap::new())),
            samsung_resolved: Arc::new(RwLock::new(HashMap::new())),
            no_redirect_http: build_no_redirect_client(),
            cmd_queue: Arc::new(Mutex::new(Vec::new())),
            quality_reports: Arc::new(std::sync::Mutex::new(HashMap::new())),
        };

        let m3u8 = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"https://keys.example.com/k.key\"\n#EXTINF:4.0,\nseg1.ts\n";
        let out = rewrite_m3u8(
            &state,
            m3u8,
            "https://cdn.example.com/live/index.m3u8",
            None,
            None,
            None,
        )
        .await;

        assert!(out.contains("http://127.0.0.1:55555/hls/key/"));
        assert!(!out.contains("https://keys.example.com/k.key"));
    }

    #[test]
    fn entry_store_evicts_oldest_without_clearing_recent() {
        let mut store = EntryStore::new();
        let mut ids = Vec::new();
        for i in 0..16_010 {
            ids.push(store.insert(UpstreamKind::SamsungSegment {
                url: format!("https://example.com/{i}.ts"),
                hdrs: None,
            }));
        }
        assert!(store.get(&ids[0]).is_none());
        assert!(store.get(&ids[9]).is_none());
        assert!(store.get(&ids[10]).is_some());
        assert!(store.get(ids.last().unwrap()).is_some());
    }

    #[test]
    fn master_playlist_filters_by_quality() {
        let master = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=1600000,RESOLUTION=848x480\nmed.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=5500000,RESOLUTION=1920x1080\nhigh.m3u8\n";
        assert_eq!(master_variant_heights(master), vec![1080, 480, 360]);
        assert!(master_variant_heights("#EXTM3U\n#EXTINF:6,\nseg1.ts\n").is_empty());
        let hi = select_master_variant_lines(master, Quality::High);
        assert!(hi.contains("high.m3u8"));
        assert!(!hi.contains("low.m3u8"));
        assert!(!hi.contains("med.m3u8"));

        let auto_q = select_master_variant_lines(master, Quality::Auto);
        assert!(auto_q.contains("high.m3u8"));

        let med = select_master_variant_lines(master, Quality::Medium);
        assert!(med.contains("med.m3u8"));
        assert!(!med.contains("high.m3u8"));

        let lo = select_master_variant_lines(master, Quality::Low);
        assert!(lo.contains("low.m3u8"));
        assert!(!lo.contains("high.m3u8"));
    }

    #[tokio::test]
    #[ignore]
    async fn probe_live_jio_drm() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("livtvee=debug"))
            .with_test_writer()
            .try_init();
        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .unwrap();
        let store = Arc::new(AppStore::new());
        let jiotv = Arc::new(JioTvClient::new(http.clone(), store));
        let channels_map = Arc::new(RwLock::new(HashMap::new()));
        let state = start_proxy_server(0, http.clone(), jiotv.clone(), channels_map.clone())
            .await
            .unwrap();
        for raw_id in ["146"] {
            let player_url = format!(
                "{}/drm/player?provider=jio&id={raw_id}&q=high",
                state.base_url()
            );
            let html = http
                .get(&player_url)
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap();
            println!(
                "=== {raw_id} HTML len={}; Launching WebView2 ===",
                html.len()
            );
            // The test binary lives in target/<profile>/deps; the app sits one level up.
            let app_exe = std::env::current_exe()
                .unwrap()
                .parent()
                .and_then(|deps| deps.parent())
                .unwrap()
                .join(if cfg!(windows) {
                    "livtvee.exe"
                } else {
                    "livtvee"
                });
            let mut child = std::process::Command::new(app_exe)
                .args(["--drm-player", &player_url, &format!("Test {raw_id}")])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .expect("spawn livtvee --drm-player");
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            println!("  child try_wait={:?}", child.try_wait());
            let _ = child.kill();
            let out = child.wait_with_output().unwrap();
            println!("  child stderr={}", String::from_utf8_lossy(&out.stderr));
        }
    }

    /// Free IPTV through the proxy: `LIVTVEE_IPTV_DIR=<iptv-org api dir> cargo test -- --ignored probe_live_iptv --nocapture`.
    /// Fetches the proxied playlist and one segment for some iptv-org streams that need custom headers.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore]
    async fn probe_live_iptv_headers() {
        let dir = std::path::PathBuf::from(
            std::env::var("LIVTVEE_IPTV_DIR").expect("set LIVTVEE_IPTV_DIR"),
        );
        let read = |n: &str| std::fs::read(dir.join(format!("{n}.json"))).unwrap();
        let chs = crate::iptv::build_org_catalog(
            &read("channels"),
            &read("streams"),
            &read("logos"),
            &read("countries"),
            &read("categories"),
            &[],
            true,
        )
        .unwrap()
        .channels;
        let picks: Vec<Channel> = chs
            .into_iter()
            .filter(|c| {
                !c.http_headers.is_empty()
                    && c.stream_url.contains(".m3u8")
                    && !c.description.contains("Geo-blocked")
            })
            .take(12)
            .collect();
        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap();
        let store = Arc::new(AppStore::new());
        let jiotv = Arc::new(JioTvClient::new(http.clone(), store));
        let state = start_proxy_server(
            0,
            http.clone(),
            jiotv,
            Arc::new(RwLock::new(HashMap::new())),
        )
        .await
        .unwrap();
        let mut ok = 0;
        for ch in &picks {
            let mut url = state.hls_url_for_channel(ch, Quality::Auto).await;
            let mut result = String::new();
            // Follow master → media playlist → first segment, all through the proxy.
            for _ in 0..3 {
                let resp = match http.get(&url).send().await {
                    Ok(r) => r,
                    Err(e) => {
                        result = format!("error {e}");
                        break;
                    }
                };
                let status = resp.status();
                let body = resp.bytes().await.unwrap_or_default();
                let is_playlist = body.starts_with(b"#EXTM3U");
                if !status.is_success() {
                    result = format!(
                        "HTTP {status} on {}",
                        if is_playlist { "playlist" } else { "segment" }
                    );
                    break;
                }
                if !is_playlist {
                    result = format!("OK segment {} bytes", body.len());
                    ok += 1;
                    break;
                }
                let text = String::from_utf8_lossy(&body);
                match text.lines().find(|l| l.starts_with("http://127.0.0.1")) {
                    Some(next) => url = next.trim().to_string(),
                    None => {
                        result = "playlist has no entries".to_string();
                        break;
                    }
                }
            }
            println!(
                "{:<40} headers={:?} -> {result}",
                ch.name,
                ch.http_headers.iter().map(|h| &h.0).collect::<Vec<_>>()
            );
        }
        println!("{ok}/{} streams delivered a segment", picks.len());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore]
    async fn probe_live_samsung_hls() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("livtvee=debug"))
            .with_test_writer()
            .try_init();
        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(35))
            .connect_timeout(std::time::Duration::from_secs(8))
            .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .build()
            .unwrap();
        let store = Arc::new(AppStore::new());
        let jiotv = Arc::new(JioTvClient::new(http.clone(), store));
        let channels_map = Arc::new(RwLock::new(HashMap::new()));
        let state = start_proxy_server(0, http.clone(), jiotv.clone(), channels_map.clone())
            .await
            .unwrap();
        let mut h = HashMap::new();
        h.insert("user-agent".to_string(), "okhttp/4.12.0".to_string());
        state.set_samsung_headers(h).await;

        let ch = Channel {
            id: "sam:IN46000184H".to_string(),
            raw_id: "IN46000184H".to_string(),
            provider: Provider::SamsungTvPlus,
            name: "Kings Of Comedy".to_string(),
            description: String::new(),
            logo_url: String::new(),
            group: "Comedy".to_string(),
            region_or_lang: "IN".to_string(),
            category_id: 0,
            language_id: 0,
            channel_no: None,
            is_hd: true,
            is_drm: false,
            stream_url: "https://jmp2.uk/stvp-IN46000184H".to_string(),
            license_url: None,
            requires_subscription: false,
            is_catchup_available: false,
            http_headers: Vec::new(),
        };
        let local_url = state.hls_url_for_channel(&ch, Quality::High).await;
        println!("SPAWNING FFMPEG AT {:?}", std::time::Instant::now());
        let mut child = std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "verbose",
                "-err_detect",
                "ignore_err",
                "-probesize",
                "1500000",
                "-analyzeduration",
                "2000000",
                "-multiple_requests",
                "1",
                "-http_seekable",
                "0",
                "-live_start_index",
                "-3",
                "-seg_max_retry",
                "5",
                "-rw_timeout",
                "15000000",
                "-i",
                &local_url,
                "-an",
                "-frames:v",
                "3",
                "-f",
                "null",
                "-",
            ])
            .stdout(std::process::Stdio::inherit())
            .stderr(std::process::Stdio::inherit())
            .spawn()
            .unwrap();
        let status = tokio::task::spawn_blocking(move || child.wait())
            .await
            .unwrap()
            .unwrap();
        println!("FFMPEG FINISHED exit={:?}", status.code());
        assert!(status.success(), "ffmpeg failed with {:?}", status.code());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore]
    async fn probe_live_native_player_samsung() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("livtvee=debug"))
            .with_test_writer()
            .try_init();
        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(35))
            .connect_timeout(std::time::Duration::from_secs(8))
            .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .build()
            .unwrap();
        let store = Arc::new(AppStore::new());
        let jiotv = Arc::new(JioTvClient::new(http.clone(), store));
        let channels_map = Arc::new(RwLock::new(HashMap::new()));
        let state = start_proxy_server(0, http.clone(), jiotv.clone(), channels_map.clone())
            .await
            .unwrap();
        let mut h = HashMap::new();
        h.insert("user-agent".to_string(), "okhttp/4.12.0".to_string());
        state.set_samsung_headers(h).await;

        for (cid, name) in [
            ("IN46000184H", "Kings Of Comedy"),
            ("IN3900016WI", "B4U Movies"),
            ("IN38000072R", "The Movie Club"),
        ] {
            let ch = Channel {
                id: format!("sam:{cid}"),
                raw_id: cid.to_string(),
                provider: Provider::SamsungTvPlus,
                name: name.to_string(),
                description: String::new(),
                logo_url: String::new(),
                group: "Movies".to_string(),
                region_or_lang: "IN".to_string(),
                category_id: 0,
                language_id: 0,
                channel_no: None,
                is_hd: true,
                is_drm: false,
                stream_url: format!("https://jmp2.uk/stvp-{cid}"),
                license_url: None,
                requires_subscription: false,
                is_catchup_available: false,
                http_headers: Vec::new(),
            };
            let local_url = state.hls_url_for_channel(&ch, Quality::Auto).await;
            let ctx = egui::Context::default();
            let mut player = crate::player::NativePlayer::new();
            player.play_hls(&local_url, name, &ctx);
            let mut frames_seen = 0usize;
            for tick in 0..120 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                if let Some(f) = player.latest_frame_seq_for_test() {
                    if f > frames_seen as u64 {
                        frames_seen = f as usize;
                    }
                }
                let st = player.status();
                if matches!(st, crate::player::PlayerStatus::Error(_)) {
                    println!("[{cid}] tick={tick} ERROR={st:?}");
                    break;
                }
                if matches!(st, crate::player::PlayerStatus::Playing) && frames_seen >= 30 {
                    break;
                }
            }
            println!(
                "[{cid}] final status={:?} rebuf={} frames_seen={frames_seen} audio_tracks={:?}",
                player.status(),
                player.is_rebuffering(),
                player.audio_tracks()
            );
            assert!(
                frames_seen > 0,
                "[{cid}] expected decoded video frames, got status={:?}",
                player.status()
            );
            player.stop();
        }
    }
}
