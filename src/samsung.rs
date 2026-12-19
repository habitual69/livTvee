use crate::models::{Channel, EpgProgram, Provider};
use flate2::read::GzDecoder;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::Read;

const SAMSUNG_CHANNELS_URLS: &[&str] = &[
    "https://i.mjh.nz/SamsungTVPlus/.channels.json.gz",
    "https://raw.githubusercontent.com/matthuisman/i.mjh.nz/master/SamsungTVPlus/.channels.json.gz",
];
const SAMSUNG_EPG_URLS: &[&str] = &[
    "https://i.mjh.nz/SamsungTVPlus/{region}.xml.gz",
    "https://raw.githubusercontent.com/matthuisman/i.mjh.nz/master/SamsungTVPlus/{region}.xml.gz",
];
const DEFAULT_SLUG: &str = "stvp-{id}";

async fn fetch_gz_with_fallback(
    client: &Client,
    urls: &[String],
    label: &str,
) -> Result<Vec<u8>, String> {
    let mut last_err = String::from("No Samsung TV+ catalog URLs configured");
    for url in urls {
        let res = client
            .get(url)
            .header("Accept", "application/gzip, application/octet-stream, */*")
            .send()
            .await;
        match res {
            Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                Ok(compressed) => match gunzip_to_bytes(&compressed) {
                    Ok(raw) => return Ok(raw),
                    Err(e) => {
                        tracing::warn!("{label} gunzip failed from {url}: {e}");
                        last_err = e;
                    }
                },
                Err(e) => {
                    let msg = format!("Failed reading {label} response: {e}");
                    tracing::warn!("{msg} ({url})");
                    last_err = msg;
                }
            },
            Ok(resp) => {
                let msg = format!("{label} HTTP {}", resp.status());
                tracing::warn!("{msg} from {url}, trying fallback mirror");
                last_err = msg;
            }
            Err(e) => {
                let msg = format!("{label} network error: {e}");
                tracing::warn!("{msg} from {url}, trying fallback mirror");
                last_err = msg;
            }
        }
    }
    Err(last_err)
}

#[derive(Debug, Deserialize)]
struct RawRoot {
    slug: Option<String>,
    headers: Option<HashMap<String, String>>,
    regions: Option<HashMap<String, RawRegion>>,
}

#[derive(Debug, Deserialize)]
struct RawRegion {
    name: Option<String>,
    channels: Option<HashMap<String, RawChannel>>,
}

#[derive(Debug, Deserialize)]
struct RawChannel {
    name: Option<String>,
    description: Option<String>,
    logo: Option<String>,
    group: Option<String>,
    chno: Option<serde_json::Value>,
    license_url: Option<String>,
    url: Option<String>,
    programs: Option<Vec<(i64, String)>>,
}

#[derive(Debug, Clone)]
pub struct SamsungCatalog {
    pub channels: Vec<Channel>,
    pub regions: Vec<(String, String)>,
    pub inline_epg: HashMap<String, Vec<EpgProgram>>,
    pub headers: HashMap<String, String>,
}

fn gunzip_to_bytes(compressed: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = GzDecoder::new(compressed);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("Failed to gunzip Samsung TV Plus payload: {e}"))?;
    Ok(out)
}

fn parse_chno(v: Option<&serde_json::Value>) -> Option<i32> {
    match v? {
        serde_json::Value::Number(n) => n.as_i64().map(|x| x as i32),
        serde_json::Value::String(s) => s.trim().parse::<i32>().ok(),
        _ => None,
    }
}

pub async fn fetch_channels(client: &Client) -> Result<SamsungCatalog, String> {
    let urls: Vec<String> = SAMSUNG_CHANNELS_URLS
        .iter()
        .map(|s| s.to_string())
        .collect();
    let raw = fetch_gz_with_fallback(client, &urls, "Samsung TV+").await?;

    let (slug, headers, regions_map): (
        String,
        HashMap<String, String>,
        HashMap<String, RawRegion>,
    ) = if let Ok(root) = serde_json::from_slice::<RawRoot>(&raw) {
        let slug = root
            .slug
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SLUG.to_string());
        let headers = root.headers.unwrap_or_default();
        if let Some(regions) = root.regions {
            (slug, headers, regions)
        } else {
            let map = serde_json::from_slice::<HashMap<String, RawRegion>>(&raw)
                .map_err(|e| format!("Samsung TV+ JSON parse error: {e}"))?;
            (slug, headers, map)
        }
    } else {
        let map = serde_json::from_slice::<HashMap<String, RawRegion>>(&raw)
            .map_err(|e| format!("Samsung TV+ JSON parse error: {e}"))?;
        (DEFAULT_SLUG.to_string(), HashMap::new(), map)
    };

    let mut regions: Vec<(String, String)> = Vec::new();
    let mut channels: Vec<Channel> = Vec::new();
    let mut inline_epg: HashMap<String, Vec<EpgProgram>> = HashMap::new();

    for (region_code, region_data) in regions_map {
        let region_name = region_data
            .name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| region_code.to_uppercase());
        regions.push((region_code.clone(), region_name));

        if let Some(ch_map) = region_data.channels {
            for (key, ch) in ch_map {
                let name = ch.name.unwrap_or_else(|| key.clone());
                let description = ch.description.unwrap_or_default().trim().to_string();
                let logo_url = ch.logo.unwrap_or_default();
                let group = ch.group.unwrap_or_else(|| "General".to_string());
                let chno = parse_chno(ch.chno.as_ref());
                let license_url = ch.license_url.filter(|s| !s.trim().is_empty());
                let is_drm = license_url.is_some();
                let stream_url = ch
                    .url
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| format!("https://jmp2.uk/{}", slug.replace("{id}", &key)));

                let full_id = format!("sam:{key}");
                let is_hd = name.to_ascii_uppercase().contains("HD");

                if let Some(progs) = ch.programs {
                    if !progs.is_empty() {
                        let mut list = Vec::with_capacity(progs.len());
                        for (idx, (start_sec, title)) in progs.iter().enumerate() {
                            let start_ms = if *start_sec < 100_000_000_000 {
                                start_sec * 1000
                            } else {
                                *start_sec
                            };
                            let end_ms = progs
                                .get(idx + 1)
                                .map(|(next_s, _)| {
                                    if *next_s < 100_000_000_000 {
                                        next_s * 1000
                                    } else {
                                        *next_s
                                    }
                                })
                                .unwrap_or(start_ms + 3_600_000);
                            list.push(EpgProgram {
                                srno: None,
                                channel_id: full_id.clone(),
                                title: title.clone(),
                                description: String::new(),
                                showtime: String::new(),
                                start_ms,
                                end_ms,
                                is_catchup_available: false,
                            });
                        }
                        inline_epg.insert(full_id.clone(), list);
                    }
                }

                channels.push(Channel {
                    id: full_id,
                    raw_id: key,
                    provider: Provider::SamsungTvPlus,
                    name,
                    description,
                    logo_url,
                    group,
                    region_or_lang: region_code.to_ascii_uppercase(),
                    category_id: 0,
                    language_id: 0,
                    channel_no: chno,
                    is_hd,
                    is_drm,
                    stream_url,
                    license_url,
                    requires_subscription: false,
                    is_catchup_available: false,
                    http_headers: Vec::new(),
                });
            }
        }
    }

    regions.sort_by(|a, b| a.1.cmp(&b.1));
    channels.sort_by(|a, b| {
        a.channel_no
            .unwrap_or(i32::MAX)
            .cmp(&b.channel_no.unwrap_or(i32::MAX))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(SamsungCatalog {
        channels,
        regions,
        inline_epg,
        headers,
    })
}

pub async fn fetch_epg(
    client: &Client,
    region: &str,
) -> Result<HashMap<String, Vec<EpgProgram>>, String> {
    let clean_region = if region.trim().is_empty() {
        "all"
    } else {
        region.trim()
    };
    let region_lower = clean_region.to_ascii_lowercase();
    let urls: Vec<String> = SAMSUNG_EPG_URLS
        .iter()
        .map(|tpl| tpl.replace("{region}", &region_lower))
        .collect();
    let raw = fetch_gz_with_fallback(client, &urls, "Samsung EPG").await?;
    let xml = String::from_utf8_lossy(&raw);

    crate::xmltv::parse_programmes(&xml, |ch_raw| vec![format!("sam:{ch_raw}")])
        .map_err(|e| format!("Samsung EPG: {e}"))
}
