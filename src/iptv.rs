//! Free IPTV: the iptv-org public catalogue (https://github.com/iptv-org/iptv) and the
//! user's own M3U playlists. Both become `Provider::Iptv` channels played as plain HLS.

use crate::models::{Channel, CustomPlaylist, EpgProgram, Provider};
use flate2::read::GzDecoder;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const IPTV_ORG_API: &str = "https://iptv-org.github.io/api";
/// The catalogue files are several MB, so they are kept on disk for a day.
const CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// What to load, captured from the settings when a refresh starts.
#[derive(Debug, Clone)]
pub struct IptvRequest {
    pub org_enabled: bool,
    /// Upper-case ISO country codes; empty = every country.
    pub countries: Vec<String>,
    pub hide_nsfw: bool,
    pub playlists: Vec<CustomPlaylist>,
    pub cache_dir: PathBuf,
}

#[derive(Debug, Default)]
pub struct IptvCatalog {
    pub channels: Vec<Channel>,
    /// Every iptv-org country that has at least one stream: (code, name), sorted by name.
    pub countries: Vec<(String, String)>,
    /// Guide data from the playlists' XMLTV feeds, keyed by app channel id.
    pub epg: HashMap<String, Vec<EpgProgram>>,
    /// Sources that failed; the rest still load.
    pub warnings: Vec<String>,
    /// iptv-org channels and their names, for matching third-party guides.
    pub guide_index: Vec<GuideIndexEntry>,
}

/// One iptv-org channel as the guide matcher sees it.
#[derive(Debug, Clone)]
pub struct GuideIndexEntry {
    /// App channel id ("iptv:<iptv-org id>").
    pub app_id: String,
    /// iptv-org id, which iptv-org/epg-built guides use as the XMLTV channel id.
    pub org_id: String,
    pub country: String,
    /// Name plus alternative names.
    pub names: Vec<String>,
}

pub async fn fetch_catalog(client: &Client, req: &IptvRequest) -> IptvCatalog {
    let mut cat = IptvCatalog::default();

    if req.org_enabled {
        match fetch_iptv_org(client, req).await {
            Ok(org) => {
                cat.channels.extend(org.channels);
                cat.countries = org.countries;
                cat.guide_index = org.guide_index;
            }
            Err(e) => cat.warnings.push(format!("iptv-org: {e}")),
        }
    }

    for (idx, pl) in req.playlists.iter().enumerate().filter(|(_, p)| p.enabled) {
        let slug = playlist_slug(&pl.name, idx);
        let text = match load_text(client, &pl.m3u_url).await {
            Ok(t) => t,
            Err(e) => {
                cat.warnings.push(format!("{}: {e}", pl.name));
                continue;
            }
        };
        let parsed = parse_m3u(&text, &slug, &pl.name);
        if parsed.channels.is_empty() {
            cat.warnings
                .push(format!("{}: no channels found in the playlist", pl.name));
            continue;
        }
        let epg_url = pl
            .epg_url
            .clone()
            .filter(|u| !u.trim().is_empty())
            .or(parsed.tvg_url.clone());
        if let Some(url) = epg_url {
            match fetch_playlist_epg(client, &url, &parsed.channels).await {
                Ok(epg) => cat.epg.extend(epg),
                Err(e) => cat.warnings.push(format!("{} guide: {e}", pl.name)),
            }
        }
        cat.channels.extend(parsed.channels);
    }

    cat
}

// ---------------------------------------------------------------------------------------------
// iptv-org
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct OrgChannel {
    id: String,
    name: String,
    #[serde(default)]
    country: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    is_nsfw: bool,
    #[serde(default)]
    closed: Option<String>,
    #[serde(default)]
    network: Option<String>,
    #[serde(default)]
    alt_names: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct OrgStream {
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    title: Option<String>,
    url: String,
    #[serde(default)]
    quality: Option<String>,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    user_agent: Option<String>,
    #[serde(default)]
    referrer: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OrgLogo {
    channel: String,
    #[serde(default)]
    feed: Option<String>,
    #[serde(default = "yes")]
    in_use: bool,
    url: String,
}

#[derive(Debug, Deserialize)]
struct OrgNamed {
    #[serde(alias = "code")]
    id: String,
    name: String,
}

fn yes() -> bool {
    true
}

pub(crate) struct OrgCatalog {
    pub channels: Vec<Channel>,
    pub countries: Vec<(String, String)>,
    pub guide_index: Vec<GuideIndexEntry>,
}

async fn fetch_iptv_org(client: &Client, req: &IptvRequest) -> Result<OrgCatalog, String> {
    let dir = req.cache_dir.join("iptv-org");
    let channels = cached_json(client, &dir, "channels").await?;
    let streams = cached_json(client, &dir, "streams").await?;
    // Logos, countries and categories only decorate the list: carry on without them.
    let logos = cached_json(client, &dir, "logos")
        .await
        .unwrap_or_else(|_| b"[]".to_vec());
    let countries = cached_json(client, &dir, "countries")
        .await
        .unwrap_or_else(|_| b"[]".to_vec());
    let categories = cached_json(client, &dir, "categories")
        .await
        .unwrap_or_else(|_| b"[]".to_vec());

    let countries_filter = req.countries.clone();
    let hide_nsfw = req.hide_nsfw;
    tokio::task::spawn_blocking(move || {
        build_org_catalog(
            &channels,
            &streams,
            &logos,
            &countries,
            &categories,
            &countries_filter,
            hide_nsfw,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Read `<name>.json` from the cache when fresh; otherwise download it, falling back to a stale
/// copy when the network fails.
async fn cached_json(client: &Client, dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    let url = format!("{IPTV_ORG_API}/{name}.json");
    cached_download(client, &dir.join(format!("{name}.json")), &url, CACHE_TTL).await
}

/// Read `path` when it is younger than `ttl`; otherwise download `url` into it, falling back to
/// the stale copy when the download fails.
async fn cached_download(
    client: &Client,
    path: &Path,
    url: &str,
    ttl: Duration,
) -> Result<Vec<u8>, String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let fresh = tokio::fs::metadata(path)
        .await
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < ttl);
    if fresh {
        if let Ok(bytes) = tokio::fs::read(path).await {
            return Ok(bytes);
        }
    }
    let downloaded = async {
        let resp = client
            .get(url)
            .timeout(Duration::from_secs(120))
            .send()
            .await
            .map_err(|e| format!("network error: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {} for {name}", resp.status()));
        }
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| e.to_string())
    }
    .await;
    match downloaded {
        Ok(bytes) => {
            if let Some(dir) = path.parent() {
                let _ = tokio::fs::create_dir_all(dir).await;
            }
            let _ = tokio::fs::write(path, &bytes).await;
            Ok(bytes)
        }
        Err(e) => match tokio::fs::read(path).await {
            Ok(stale) => {
                tracing::warn!("iptv-org {name}: {e}; using cached copy");
                Ok(stale)
            }
            Err(_) => Err(e),
        },
    }
}

/// Vertical resolution from a quality label such as "1080p" or "576i".
fn quality_height(q: Option<&str>) -> u32 {
    q.map(|s| s.trim_end_matches(|c: char| c.is_ascii_alphabetic()))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Rank streams for one channel: HLS first, then not geo-blocked, then higher resolution.
fn stream_rank(s: &OrgStream) -> (bool, bool, u32) {
    let hls = s
        .url
        .split('?')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .ends_with(".m3u8");
    let geo = s
        .labels
        .iter()
        .any(|l| l.eq_ignore_ascii_case("Geo-blocked"));
    (hls, !geo, quality_height(s.quality.as_deref()))
}

fn stream_headers(s: &OrgStream) -> Vec<(String, String)> {
    let mut h = Vec::new();
    if let Some(r) = s.referrer.as_deref().filter(|r| !r.trim().is_empty()) {
        h.push(("Referer".to_string(), r.trim().to_string()));
    }
    if let Some(ua) = s.user_agent.as_deref().filter(|u| !u.trim().is_empty()) {
        h.push(("User-Agent".to_string(), ua.trim().to_string()));
    }
    h
}

pub(crate) fn build_org_catalog(
    channels_json: &[u8],
    streams_json: &[u8],
    logos_json: &[u8],
    countries_json: &[u8],
    categories_json: &[u8],
    countries_filter: &[String],
    hide_nsfw: bool,
) -> Result<OrgCatalog, String> {
    let channels: Vec<OrgChannel> =
        serde_json::from_slice(channels_json).map_err(|e| format!("channels.json: {e}"))?;
    let streams: Vec<OrgStream> =
        serde_json::from_slice(streams_json).map_err(|e| format!("streams.json: {e}"))?;
    let logos: Vec<OrgLogo> = serde_json::from_slice(logos_json).unwrap_or_default();
    let country_names: HashMap<String, String> =
        serde_json::from_slice::<Vec<OrgNamed>>(countries_json)
            .unwrap_or_default()
            .into_iter()
            .map(|c| (c.id.to_ascii_uppercase(), c.name))
            .collect();
    let category_names: HashMap<String, String> =
        serde_json::from_slice::<Vec<OrgNamed>>(categories_json)
            .unwrap_or_default()
            .into_iter()
            .map(|c| (c.id, c.name))
            .collect();

    // Best stream per channel id; streams that aren't linked to a channel are kept by title.
    let mut best: HashMap<&str, &OrgStream> = HashMap::new();
    let mut unlinked: Vec<&OrgStream> = Vec::new();
    for s in &streams {
        match s.channel.as_deref().filter(|c| !c.is_empty()) {
            Some(id) => {
                let replace = best
                    .get(id)
                    .is_none_or(|cur| stream_rank(s) > stream_rank(cur));
                if replace {
                    best.insert(id, s);
                }
            }
            None if s.title.as_deref().is_some_and(|t| !t.trim().is_empty()) => unlinked.push(s),
            None => {}
        }
    }

    // Prefer a logo that is in use, then the channel-wide one (no feed).
    let mut logo_for: HashMap<&str, (u8, &str)> = HashMap::new();
    for l in &logos {
        let score = (l.in_use as u8) * 2 + l.feed.is_none() as u8;
        if logo_for
            .get(l.channel.as_str())
            .is_none_or(|(cur, _)| score > *cur)
        {
            logo_for.insert(l.channel.as_str(), (score, l.url.as_str()));
        }
    }

    let wanted = |cc: &str| {
        countries_filter.is_empty() || countries_filter.iter().any(|f| f.eq_ignore_ascii_case(cc))
    };

    let mut available: HashMap<String, String> = HashMap::new();
    let mut out = Vec::new();
    let mut guide_index = Vec::new();
    for ch in &channels {
        if ch.closed.is_some() || (hide_nsfw && ch.is_nsfw) {
            continue;
        }
        let Some(stream) = best.get(ch.id.as_str()) else {
            continue;
        };
        let cc = ch.country.clone().unwrap_or_default().to_ascii_uppercase();
        if !cc.is_empty() {
            let name = country_names
                .get(&cc)
                .cloned()
                .unwrap_or_else(|| cc.clone());
            available.insert(cc.clone(), name);
        }
        if !wanted(&cc) {
            continue;
        }
        let group = ch
            .categories
            .first()
            .map(|c| {
                category_names
                    .get(c)
                    .cloned()
                    .unwrap_or_else(|| title_case(c))
            })
            .unwrap_or_else(|| "General".to_string());
        let mut notes: Vec<String> = Vec::new();
        if let Some(n) = ch.network.as_deref().filter(|n| !n.is_empty()) {
            notes.push(n.to_string());
        }
        notes.extend(stream.labels.iter().cloned());
        let mut names = vec![ch.name.clone()];
        names.extend(ch.alt_names.iter().cloned());
        guide_index.push(GuideIndexEntry {
            app_id: format!("iptv:{}", ch.id),
            org_id: ch.id.clone(),
            country: cc.clone(),
            names,
        });
        out.push(Channel {
            id: format!("iptv:{}", ch.id),
            raw_id: ch.id.clone(),
            provider: Provider::Iptv,
            name: ch.name.clone(),
            description: notes.join(" · "),
            logo_url: logo_for
                .get(ch.id.as_str())
                .map(|(_, u)| u.to_string())
                .unwrap_or_default(),
            group,
            region_or_lang: cc,
            category_id: 0,
            language_id: 0,
            channel_no: None,
            is_hd: quality_height(stream.quality.as_deref()) >= 720,
            is_drm: false,
            stream_url: stream.url.clone(),
            license_url: None,
            requires_subscription: false,
            is_catchup_available: false,
            http_headers: stream_headers(stream),
        });
    }

    // Streams without a channel record have no country, so they only show when every country is on.
    if countries_filter.is_empty() {
        for s in unlinked {
            let title = s.title.clone().unwrap_or_default();
            out.push(Channel {
                id: format!("iptv:url-{}", fnv_hex(&s.url)),
                raw_id: String::new(),
                provider: Provider::Iptv,
                name: title,
                description: s.labels.join(" · "),
                logo_url: String::new(),
                group: "General".to_string(),
                region_or_lang: String::new(),
                category_id: 0,
                language_id: 0,
                channel_no: None,
                is_hd: quality_height(s.quality.as_deref()) >= 720,
                is_drm: false,
                stream_url: s.url.clone(),
                license_url: None,
                requires_subscription: false,
                is_catchup_available: false,
                http_headers: stream_headers(s),
            });
        }
    }

    out.sort_by_key(|a| a.name.to_lowercase());
    let mut countries: Vec<(String, String)> = available.into_iter().collect();
    countries.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(OrgCatalog {
        channels: out,
        countries,
        guide_index,
    })
}

// ---------------------------------------------------------------------------------------------
// TV guide for iptv-org channels
// ---------------------------------------------------------------------------------------------

/// iptv-org no longer publishes guides, so schedules come from epgshare01's free per-country
/// XMLTV files, matched to channels by id and name.
const EPGSHARE_BASE: &str = "https://epgshare01.online/epgshare01/";
/// Guides change through the day; refresh the cached copy twice a day.
const GUIDE_TTL: Duration = Duration::from_secs(12 * 60 * 60);
const MAX_GUIDE_FILES_PER_COUNTRY: usize = 3;
/// Some epgshare01 files are huge (US_LOCALS1 is ~60 MB compressed); skip those.
const MAX_GUIDE_DOWNLOAD_BYTES: u64 = 25 * 1024 * 1024;

/// Compressed size the server reports for `url`, if it says.
async fn remote_size(client: &Client, url: &str) -> Option<u64> {
    let resp = client
        .head(url)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .ok()?;
    resp.headers()
        .get(reqwest::header::CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

#[derive(Debug, Clone)]
pub struct GuideRequest {
    /// Load epgshare01's guides for `countries`.
    pub auto: bool,
    pub countries: Vec<String>,
    /// The user's own XMLTV URLs, matched against every iptv-org channel.
    pub extra_urls: Vec<String>,
    pub cache_dir: PathBuf,
}

#[derive(Debug, Default)]
pub struct IptvGuide {
    pub epg: HashMap<String, Vec<EpgProgram>>,
    pub warnings: Vec<String>,
}

/// Normalise a channel name for matching: lower-case words without "HD", "TV", the country
/// code and similar noise ("Zee News HD" and "ZEE NEWS" both become "zeenews").
pub fn match_key(name: &str, country: &str) -> String {
    const NOISE: &[&str] = &["hd", "sd", "uhd", "fhd", "4k", "tv", "channel", "ch"];
    let cc = country.to_ascii_lowercase();
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !NOISE.contains(w) && *w != cc)
        .collect::<Vec<_>>()
        .join("")
}

/// epgshare01 file names for a country, e.g. IN → [IN1, IN2, IN4]. GB is published as "UK".
fn epgshare_files_for(listing: &str, country: &str) -> Vec<String> {
    let code = if country.eq_ignore_ascii_case("GB") {
        "UK".to_string()
    } else {
        country.to_ascii_uppercase()
    };
    let prefix = format!("epg_ripper_{code}");
    let mut files: Vec<String> = Vec::new();
    for (i, _) in listing.match_indices(&prefix) {
        // "IN1", or a themed file like "US_LOCALS1" (underscore, capitals, then digits).
        let rest = &listing[i + prefix.len()..];
        let theme: String = if rest.starts_with('_') {
            rest.chars()
                .take_while(|c| *c == '_' || c.is_ascii_uppercase())
                .collect()
        } else {
            String::new()
        };
        let after = &rest[theme.len()..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() || !after[digits.len()..].starts_with(".xml.gz") {
            continue;
        }
        let f = format!("{prefix}{theme}{digits}.xml.gz");
        if !files.contains(&f) {
            files.push(f);
        }
    }
    // Plain country files first, then themed ones.
    files.sort_by_key(|f| (f.contains(&format!("{prefix}_")), f.clone()));
    files.truncate(MAX_GUIDE_FILES_PER_COUNTRY);
    files
}

pub async fn fetch_org_guide(
    client: &Client,
    req: &GuideRequest,
    index: &[GuideIndexEntry],
) -> IptvGuide {
    let mut guide = IptvGuide::default();
    if index.is_empty() {
        return guide;
    }
    let dir = req.cache_dir.join("iptv-org").join("guide");

    // (url, cache file name, country to match within; "" = any country)
    let mut sources: Vec<(String, String, String)> = Vec::new();
    if req.auto && !req.countries.is_empty() {
        let listing = cached_download(
            client,
            &dir.join("epgshare01-index.html"),
            EPGSHARE_BASE,
            CACHE_TTL,
        )
        .await
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
        for cc in &req.countries {
            let mut files = epgshare_files_for(&listing, cc);
            if files.is_empty() && listing.is_empty() {
                files.push(format!("epg_ripper_{}1.xml.gz", cc.to_ascii_uppercase()));
            }
            for f in files {
                sources.push((format!("{EPGSHARE_BASE}{f}"), f, cc.to_ascii_uppercase()));
            }
        }
    }
    for (i, url) in req.extra_urls.iter().enumerate() {
        let url = url.trim();
        if !url.is_empty() {
            sources.push((
                url.to_string(),
                format!("custom-{i}-{}.xml", fnv_hex(url)),
                String::new(),
            ));
        }
    }

    let now = chrono::Utc::now().timestamp_millis();
    let (keep_from, keep_to) = (now - 6 * 3_600_000, now + 3 * 86_400_000);
    for (url, file, country) in sources {
        let is_auto = !country.is_empty();
        if is_auto && !dir.join(&file).exists() {
            if let Some(size) = remote_size(client, &url)
                .await
                .filter(|n| *n > MAX_GUIDE_DOWNLOAD_BYTES)
            {
                tracing::info!(
                    "skipping guide {file}: {} MB is too large",
                    size / (1024 * 1024)
                );
                continue;
            }
        }
        let bytes = if url.starts_with("http://") || url.starts_with("https://") {
            cached_download(client, &dir.join(&file), &url, GUIDE_TTL).await
        } else {
            load_bytes(client, &url).await
        };
        let bytes = match bytes {
            Ok(b) => b,
            Err(e) => {
                guide.warnings.push(format!("guide {file}: {e}"));
                continue;
            }
        };
        // Match within the guide's country (or everywhere for the user's own guides).
        let entries: Vec<GuideIndexEntry> = index
            .iter()
            .filter(|e| country.is_empty() || e.country == country)
            .cloned()
            .collect();
        let parsed = tokio::task::spawn_blocking(
            move || -> Result<HashMap<String, Vec<EpgProgram>>, String> {
                let xml = if bytes.starts_with(&[0x1f, 0x8b]) {
                    let mut out = Vec::new();
                    GzDecoder::new(bytes.as_slice())
                        .read_to_end(&mut out)
                        .map_err(|e| format!("gunzip: {e}"))?;
                    String::from_utf8_lossy(&out).into_owned()
                } else {
                    String::from_utf8_lossy(&bytes).into_owned()
                };
                let by_org_id: HashMap<String, String> = entries
                    .iter()
                    .map(|e| (e.org_id.to_ascii_lowercase(), e.app_id.clone()))
                    .collect();
                let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
                for e in &entries {
                    for n in &e.names {
                        let k = match_key(n, &e.country);
                        if !k.is_empty() {
                            let v = by_name.entry(k).or_default();
                            if !v.contains(&e.app_id) {
                                v.push(e.app_id.clone());
                            }
                        }
                    }
                }
                crate::xmltv::parse_programmes_matching(
                    &xml,
                    |id, names| {
                        if let Some(a) = by_org_id.get(&id.to_ascii_lowercase()) {
                            return vec![a.clone()];
                        }
                        let cc = if country.is_empty() {
                            id.rsplit('.').next().unwrap_or("")
                        } else {
                            country.as_str()
                        };
                        for n in names {
                            if let Some(v) = by_name.get(&match_key(n, cc)) {
                                return v.clone();
                            }
                        }
                        // Guide ids are often "Name.HD.in"-style: try the id's words as a name too.
                        by_name
                            .get(&match_key(&id.replace('.', " "), cc))
                            .cloned()
                            .unwrap_or_default()
                    },
                    keep_from,
                    keep_to,
                )
            },
        )
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
        match parsed {
            Ok(map) => {
                for (k, v) in map {
                    // The first guide that has a channel wins.
                    guide.epg.entry(k).or_insert(v);
                }
            }
            Err(e) => guide.warnings.push(format!("guide {file}: {e}")),
        }
    }
    guide
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// M3U playlists
// ---------------------------------------------------------------------------------------------

pub struct ParsedM3u {
    pub channels: Vec<Channel>,
    /// Guide URL from the `#EXTM3U url-tvg="…"` header, if any.
    pub tvg_url: Option<String>,
}

/// A short id for a playlist, used in its channels' ids.
pub fn playlist_slug(name: &str, idx: usize) -> String {
    let s: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .take(24)
        .collect();
    if s.is_empty() {
        format!("pl{idx}")
    } else {
        s
    }
}

fn fnv_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// `key="value"` pairs from an `#EXTINF` / `#EXTM3U` line (keys lower-cased).
fn parse_attrs(s: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // key: run of [A-Za-z0-9_-] followed by ="
        let start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
        {
            i += 1;
        }
        if i > start && i + 1 < bytes.len() && bytes[i] == b'=' && bytes[i + 1] == b'"' {
            let key = s[start..i].to_ascii_lowercase();
            let vstart = i + 2;
            let vend = s[vstart..].find('"').map(|p| vstart + p).unwrap_or(s.len());
            out.insert(key, s[vstart..vend].to_string());
            i = vend + 1;
        } else {
            i = i.max(start + 1);
        }
    }
    out
}

/// Split an `#EXTINF:` body into its attribute part and the display title: the title follows the
/// first comma that is not inside quotes.
fn split_extinf(body: &str) -> (&str, &str) {
    let mut in_quotes = false;
    for (i, c) in body.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => return (&body[..i], body[i + 1..].trim()),
            _ => {}
        }
    }
    (body, "")
}

pub fn parse_m3u(text: &str, slug: &str, playlist_name: &str) -> ParsedM3u {
    let mut channels = Vec::new();
    let mut tvg_url = None;
    let mut seen: HashMap<String, usize> = HashMap::new();

    let mut attrs: HashMap<String, String> = HashMap::new();
    let mut title = String::new();
    let mut ext_group: Option<String> = None;
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut in_entry = false;

    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTM3U") {
            let a = parse_attrs(rest);
            tvg_url = a
                .get("url-tvg")
                .or_else(|| a.get("x-tvg-url"))
                .and_then(|u| u.split(',').next())
                .map(|u| u.trim().to_string())
                .filter(|u| !u.is_empty());
        } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (attr_part, t) = split_extinf(rest);
            attrs = parse_attrs(attr_part);
            title = t.to_string();
            ext_group = None;
            headers.clear();
            in_entry = true;
        } else if let Some(g) = line.strip_prefix("#EXTGRP:") {
            ext_group = Some(g.trim().to_string());
        } else if let Some(opt) = line.strip_prefix("#EXTVLCOPT:") {
            if let Some((k, v)) = opt.split_once('=') {
                match k.trim().to_ascii_lowercase().as_str() {
                    "http-referrer" | "http-referer" => {
                        headers.push(("Referer".into(), v.trim().into()))
                    }
                    "http-user-agent" => headers.push(("User-Agent".into(), v.trim().into())),
                    _ => {}
                }
            }
        } else if line.starts_with('#') {
            continue;
        } else if in_entry {
            in_entry = false;
            // Kodi style: url|Referer=…&User-Agent=…
            let (url, pipe) = match line.split_once('|') {
                Some((u, h)) => (u.trim(), Some(h)),
                None => (line, None),
            };
            if let Some(h) = pipe {
                for pair in h.split('&') {
                    if let Some((k, v)) = pair.split_once('=') {
                        let v = urlencoding::decode(v)
                            .map(|c| c.into_owned())
                            .unwrap_or_else(|_| v.to_string());
                        match k.trim().to_ascii_lowercase().as_str() {
                            "referer" | "referrer" => headers.push(("Referer".into(), v)),
                            "user-agent" => headers.push(("User-Agent".into(), v)),
                            _ => {}
                        }
                    }
                }
            }

            let tvg_id = attrs
                .get("tvg-id")
                .cloned()
                .filter(|s| !s.trim().is_empty());
            let name = if !title.is_empty() {
                title.clone()
            } else {
                attrs
                    .get("tvg-name")
                    .cloned()
                    .unwrap_or_else(|| url.to_string())
            };
            let base_key = tvg_id.clone().unwrap_or_else(|| fnv_hex(url));
            let n = seen.entry(base_key.clone()).or_insert(0);
            *n += 1;
            let key = if *n == 1 {
                base_key
            } else {
                format!("{base_key}#{n}")
            };
            let group = attrs
                .get("group-title")
                .cloned()
                .filter(|g| !g.trim().is_empty())
                .or(ext_group.take())
                .unwrap_or_else(|| playlist_name.to_string());
            let upper = name.to_ascii_uppercase();
            channels.push(Channel {
                id: format!("m3u:{slug}:{key}"),
                raw_id: tvg_id.unwrap_or_default(),
                provider: Provider::Iptv,
                name,
                description: format!("From your playlist \"{playlist_name}\""),
                logo_url: attrs.get("tvg-logo").cloned().unwrap_or_default(),
                group,
                // Country when the playlist gives one, else the playlist name, so the
                // region dropdown doubles as a playlist filter.
                region_or_lang: attrs
                    .get("tvg-country")
                    .and_then(|c| c.split([',', ';']).next())
                    .map(|c| c.trim().to_ascii_uppercase())
                    .filter(|c| c.len() == 2)
                    .unwrap_or_else(|| playlist_name.to_string()),
                category_id: 0,
                language_id: 0,
                channel_no: attrs.get("tvg-chno").and_then(|c| c.trim().parse().ok()),
                is_hd: upper.contains(" HD") || upper.ends_with("HD") || upper.contains("1080"),
                is_drm: false,
                stream_url: url.to_string(),
                license_url: None,
                requires_subscription: false,
                is_catchup_available: false,
                http_headers: std::mem::take(&mut headers),
            });
        }
    }

    ParsedM3u { channels, tvg_url }
}

/// Fetch a URL (or read a local file) as text, un-gzipping when needed.
async fn load_bytes(client: &Client, src: &str) -> Result<Vec<u8>, String> {
    let src = src.trim();
    let bytes = if src.starts_with("http://") || src.starts_with("https://") {
        let resp = client
            .get(src)
            .timeout(Duration::from_secs(60))
            .send()
            .await
            .map_err(|e| format!("network error: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status()));
        }
        resp.bytes().await.map_err(|e| e.to_string())?.to_vec()
    } else {
        let path = src
            .strip_prefix("file:///")
            .or_else(|| src.strip_prefix("file://"))
            .unwrap_or(src);
        tokio::fs::read(path)
            .await
            .map_err(|e| format!("can't read {path}: {e}"))?
    };
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        GzDecoder::new(bytes.as_slice())
            .read_to_end(&mut out)
            .map_err(|e| format!("gunzip failed: {e}"))?;
        Ok(out)
    } else {
        Ok(bytes)
    }
}

async fn load_text(client: &Client, src: &str) -> Result<String, String> {
    load_bytes(client, src)
        .await
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Load an XMLTV guide and attach it to the playlist channels whose `tvg-id` it lists.
async fn fetch_playlist_epg(
    client: &Client,
    url: &str,
    channels: &[Channel],
) -> Result<HashMap<String, Vec<EpgProgram>>, String> {
    let mut by_tvg: HashMap<String, Vec<String>> = HashMap::new();
    for ch in channels.iter().filter(|c| !c.raw_id.is_empty()) {
        by_tvg
            .entry(ch.raw_id.to_ascii_lowercase())
            .or_default()
            .push(ch.id.clone());
    }
    if by_tvg.is_empty() {
        return Ok(HashMap::new());
    }
    let xml = load_text(client, url).await?;
    tokio::task::spawn_blocking(move || {
        crate::xmltv::parse_programmes(&xml, |c| {
            by_tvg
                .get(&c.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default()
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3u_parses_attributes_titles_and_headers() {
        let text = "\u{feff}#EXTM3U url-tvg=\"https://epg.example/guide.xml.gz\"\n\
#EXTINF:-1 tvg-id=\"news.in\" tvg-logo=\"https://l/n.png\" group-title=\"News\" tvg-chno=\"101\",News, Live HD\n\
#EXTVLCOPT:http-referrer=https://ref.example/\n\
#EXTVLCOPT:http-user-agent=TestUA/1.0\n\
https://cdn.example/news.m3u8\n\
#EXTINF:-1 tvg-name=\"Movies\",\n\
#EXTGRP:Films\n\
https://cdn.example/movies.m3u8|Referer=https%3A%2F%2Fm.example%2F&User-Agent=Kodi\n\
#EXTINF:-1 tvg-id=\"news.in\",News backup\n\
https://cdn.example/news2.m3u8\n";
        let p = parse_m3u(text, "my", "My list");
        assert_eq!(
            p.tvg_url.as_deref(),
            Some("https://epg.example/guide.xml.gz")
        );
        assert_eq!(p.channels.len(), 3);

        let a = &p.channels[0];
        assert_eq!(a.name, "News, Live HD");
        assert_eq!(a.id, "m3u:my:news.in");
        assert_eq!(a.raw_id, "news.in");
        assert_eq!(a.group, "News");
        assert_eq!(a.channel_no, Some(101));
        assert_eq!(a.logo_url, "https://l/n.png");
        assert!(a.is_hd);
        assert_eq!(
            a.http_headers,
            vec![
                ("Referer".to_string(), "https://ref.example/".to_string()),
                ("User-Agent".to_string(), "TestUA/1.0".to_string())
            ]
        );

        let b = &p.channels[1];
        assert_eq!(b.name, "Movies");
        assert_eq!(b.group, "Films");
        assert_eq!(b.stream_url, "https://cdn.example/movies.m3u8");
        assert_eq!(
            b.http_headers[0],
            ("Referer".to_string(), "https://m.example/".to_string())
        );
        assert_eq!(
            b.http_headers[1],
            ("User-Agent".to_string(), "Kodi".to_string())
        );
        assert!(b.id.starts_with("m3u:my:"));

        // Duplicate tvg-id gets a distinct app id.
        assert_eq!(p.channels[2].id, "m3u:my:news.in#2");
        assert!(p.channels[2].http_headers.is_empty());
    }

    #[test]
    fn org_catalog_joins_filters_and_picks_best_stream() {
        let channels = br#"[
          {"id":"A.in","name":"Alpha","country":"IN","categories":["news"],"is_nsfw":false,"closed":null},
          {"id":"B.us","name":"Bravo","country":"US","categories":[],"is_nsfw":false,"closed":null},
          {"id":"C.in","name":"Closed","country":"IN","categories":[],"is_nsfw":false,"closed":"2020-01-01"},
          {"id":"D.in","name":"Adult","country":"IN","categories":["xxx"],"is_nsfw":true,"closed":null},
          {"id":"E.in","name":"NoStream","country":"IN","categories":[],"is_nsfw":false,"closed":null}
        ]"#;
        let streams = br#"[
          {"channel":"A.in","feed":null,"url":"https://a/low.m3u8","quality":"480p","labels":[],"user_agent":null,"referrer":null},
          {"channel":"A.in","feed":null,"url":"https://a/hd.m3u8","quality":"1080p","labels":[],"user_agent":"UA","referrer":"https://r/"},
          {"channel":"A.in","feed":null,"url":"https://a/geo.m3u8","quality":"2160p","labels":["Geo-blocked"],"user_agent":null,"referrer":null},
          {"channel":"B.us","feed":null,"url":"https://b/x.m3u8","quality":null,"labels":[],"user_agent":null,"referrer":null},
          {"channel":"C.in","feed":null,"url":"https://c/x.m3u8","quality":null,"labels":[],"user_agent":null,"referrer":null},
          {"channel":"D.in","feed":null,"url":"https://d/x.m3u8","quality":null,"labels":[],"user_agent":null,"referrer":null},
          {"channel":null,"feed":null,"title":"Loose","url":"https://l/x.m3u8","quality":null,"labels":[],"user_agent":null,"referrer":null}
        ]"#;
        let logos = br#"[{"channel":"A.in","feed":null,"in_use":true,"url":"https://logo/a.png"}]"#;
        let countries = br#"[{"name":"India","code":"IN"},{"name":"United States","code":"US"}]"#;
        let categories = br#"[{"id":"news","name":"News"}]"#;

        let org = build_org_catalog(
            channels,
            streams,
            logos,
            countries,
            categories,
            &["IN".to_string()],
            true,
        )
        .unwrap();
        let (chs, cc) = (org.channels, org.countries);
        assert_eq!(org.guide_index.len(), 1);
        assert_eq!(org.guide_index[0].app_id, "iptv:A.in");
        assert_eq!(chs.len(), 1);
        let a = &chs[0];
        assert_eq!(a.id, "iptv:A.in");
        assert_eq!(a.stream_url, "https://a/hd.m3u8");
        assert!(a.is_hd);
        assert_eq!(a.group, "News");
        assert_eq!(a.logo_url, "https://logo/a.png");
        assert_eq!(a.region_or_lang, "IN");
        assert_eq!(a.http_headers.len(), 2);
        assert_eq!(
            cc,
            vec![
                ("IN".to_string(), "India".to_string()),
                ("US".to_string(), "United States".to_string())
            ]
        );

        // No country filter: every country, plus streams without a channel record; NSFW shown when allowed.
        let all = build_org_catalog(channels, streams, logos, countries, categories, &[], false)
            .unwrap()
            .channels;
        let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Adult", "Alpha", "Bravo", "Loose"]);
    }

    /// Parse real iptv-org API files: `LIVTVEE_IPTV_DIR=<dir with channels.json…> cargo test -- --ignored iptv_org_real`.
    #[test]
    #[ignore]
    fn iptv_org_real_files_parse() {
        let dir = std::path::PathBuf::from(
            std::env::var("LIVTVEE_IPTV_DIR").expect("set LIVTVEE_IPTV_DIR"),
        );
        let read = |n: &str| std::fs::read(dir.join(format!("{n}.json"))).unwrap();
        let t = std::time::Instant::now();
        let org = build_org_catalog(
            &read("channels"),
            &read("streams"),
            &read("logos"),
            &read("countries"),
            &read("categories"),
            &["IN".to_string(), "US".to_string()],
            true,
        )
        .unwrap();
        let (chs, cc) = (org.channels, org.countries);
        let all = build_org_catalog(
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
        println!(
            "IN+US: {} channels, {} with logos, {} countries; all: {}; {:?}",
            chs.len(),
            chs.iter().filter(|c| !c.logo_url.is_empty()).count(),
            cc.len(),
            all.len(),
            t.elapsed()
        );
        assert!(chs.len() > 100);
    }

    /// Real guide download + matching: `LIVTVEE_IPTV_DIR=<api dir> cargo test -- --ignored iptv_guide_real --nocapture`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn iptv_guide_real_matches() {
        let dir = std::path::PathBuf::from(
            std::env::var("LIVTVEE_IPTV_DIR").expect("set LIVTVEE_IPTV_DIR"),
        );
        let read = |n: &str| std::fs::read(dir.join(format!("{n}.json"))).unwrap();
        for cc in ["IN", "US", "UK"] {
            let org = build_org_catalog(
                &read("channels"),
                &read("streams"),
                &read("logos"),
                &read("countries"),
                &read("categories"),
                &[cc.to_string()],
                true,
            )
            .unwrap();
            let req = GuideRequest {
                auto: true,
                countries: vec![cc.to_string()],
                extra_urls: vec![],
                cache_dir: dir.clone(),
            };
            let t = std::time::Instant::now();
            let g = fetch_org_guide(&Client::new(), &req, &org.guide_index).await;
            let now = chrono::Utc::now().timestamp_millis();
            let on_now = g
                .epg
                .values()
                .filter(|v| v.iter().any(|p| p.is_live_at(now)))
                .count();
            println!("{cc}: {} of {} channels matched, {on_now} with a programme on now, {:?}, warnings {:?}",
                g.epg.len(), org.channels.len(), t.elapsed(), g.warnings);
        }
    }

    #[test]
    fn match_key_ignores_noise_words_and_country() {
        assert_eq!(match_key("Zee News HD", "IN"), "zeenews");
        assert_eq!(match_key("ZEE NEWS", "IN"), "zeenews");
        assert_eq!(match_key("Colors TV India", "IN"), "colorsindia");
        assert_eq!(match_key("Colors.HD.in", "IN"), "colors");
        assert_eq!(match_key("Colors", "IN"), "colors");
    }

    #[test]
    fn epgshare_listing_picks_country_files() {
        let listing = r#"<a href="epg_ripper_IN1.xml.gz">x</a> <a href="epg_ripper_IN2.xml.gz">
            epg_ripper_IN4.xml.gz epg_ripper_IN9.xml.gz epg_ripper_INDIA_X1.xml.gz epg_ripper_UK1.xml.gz
            epg_ripper_US_LOCALS1.xml.gz epg_ripper_US2.xml.gz"#;
        assert_eq!(
            epgshare_files_for(listing, "in"),
            vec![
                "epg_ripper_IN1.xml.gz",
                "epg_ripper_IN2.xml.gz",
                "epg_ripper_IN4.xml.gz"
            ]
        );
        assert_eq!(
            epgshare_files_for(listing, "GB"),
            vec!["epg_ripper_UK1.xml.gz"]
        );
        assert_eq!(
            epgshare_files_for(listing, "US"),
            vec!["epg_ripper_US2.xml.gz", "epg_ripper_US_LOCALS1.xml.gz"]
        );
        assert!(epgshare_files_for(listing, "FR").is_empty());
    }

    #[test]
    fn quality_height_reads_labels() {
        assert_eq!(quality_height(Some("1080p")), 1080);
        assert_eq!(quality_height(Some("576i")), 576);
        assert_eq!(quality_height(None), 0);
    }
}
