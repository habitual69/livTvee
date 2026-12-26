use crate::models::{Channel, EpgProgram, JioCredentials, Provider, Quality};
use crate::store::AppStore;
use base64::Engine as _;
use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;
use uuid::Uuid;

pub const USER_AGENT_OKHTTP: &str = "okhttp/4.12.0";
pub const USER_AGENT_PLAYTV: &str = "plaYtv/7.1.8 (Linux;Android 8.1.0) ExoPlayerLib/2.11.7";
pub const APP_KEY: &str = "NzNiMDhlYzQyNjJm";
pub const APP_NAME: &str = "RJIL_JioTV";
pub const USER_GROUP: &str = "tvYR7NSNn7rymo3F";
pub const VERSION_CODE: &str = "424";

const SEND_OTP_URL: &str = "https://jiotvapi.media.jio.com/userservice/apis/v1/loginotp/send";
const VERIFY_OTP_V1_URL: &str =
    "https://jiotvapi.media.jio.com/userservice/apis/v1/loginotp/verify";
const EXPIRE_ALL_USERS_URL: &str = "https://auth.media.jio.com/tokenservice/apis/v2/expireallusers";
const REFRESH_ACCESS_TOKEN_URL: &str =
    "https://auth.media.jio.com/tokenservice/apis/v1/refreshtoken?langId=6";
const REFRESH_SSO_TOKEN_URL: &str = "https://tv.media.jio.com/apis/v2.0/loginotp/refresh?langId=6";
const LOGOUT_URL: &str = "https://auth.media.jio.com/tokenservice/apis/v1/logout?langId=6";
const BEGIN_SESSION_URL: &str = "https://tv.media.jio.com/apis/v3.0/beginsession/begin?langId=6";

const CHANNELS_AUTH_URL: &str = "https://jiotv.data.cdn.jio.com/apis/v3.1/getMobileChannelList/get/?os=android&devicetype=phone&usertype=tvYR7NSNn7rymo3F";
const CHANNELS_DEFAULT_URL: &str = "https://jiotvapi.cdn.jio.com/apis/v3.1/getMobileChannelList/get/?langId=6&os=android&devicetype=phone&usertype=JIO&version=404";
const PLAYBACK_URL: &str = "https://jiotvapi.media.jio.com/playback/apis/v1.1/geturl?langId=6";
const EPG_URL_PRIMARY: &str =
    "https://jiotvapi.cdn.jio.com/apis/v1.3/getepg/get?offset={offset}&channel_id={channel_id}&langId=6";
const EPG_URL_FALLBACK: &str =
    "https://jiotv.data.cdn.jio.com/apis/v1.3/getepg/get?offset={offset}&channel_id={channel_id}&langId=6";
const LOGO_BASE_URL: &str = "https://jiotv.catchup.cdn.jio.com/dare_images/images/";

pub fn category_name(id: i32) -> &'static str {
    match id {
        5 => "Entertainment",
        6 => "Movies",
        7 => "Kids",
        8 => "Sports",
        9 => "Lifestyle",
        10 => "Infotainment",
        12 => "News",
        13 => "Music",
        15 => "Devotional",
        16 => "Business",
        17 => "Educational",
        18 => "Shopping",
        19 => "JioDarshan",
        _ => "Other",
    }
}

pub fn language_name(id: i32) -> &'static str {
    match id {
        1 => "Hindi",
        2 => "Marathi",
        3 => "Punjabi",
        4 => "Urdu",
        5 => "Bengali",
        6 => "English",
        7 => "Malayalam",
        8 => "Tamil",
        9 => "Gujarati",
        10 => "Odia",
        11 => "Telugu",
        12 => "Bhojpuri",
        13 => "Kannada",
        14 => "Assamese",
        15 => "Nepali",
        16 => "French",
        _ => "Other",
    }
}

#[derive(Debug, Clone)]
pub struct PendingDeviceLimit {
    pub temp_token: String,
    pub lb_cookie: String,
    pub unique_id: String,
    pub subscriber_id: String,
    pub uid: String,
}

#[derive(Debug, Clone)]
pub enum VerifyOtpOutcome {
    Success(JioCredentials),
    DeviceLimit,
}

#[derive(Debug, Clone, Default)]
pub struct Bitrates {
    pub auto: String,
    pub high: String,
    pub medium: String,
    pub low: String,
}

impl Bitrates {
    pub fn select(&self, quality: Quality) -> String {
        let primary = match quality {
            Quality::Auto => &self.auto,
            Quality::High => &self.high,
            Quality::Medium => &self.medium,
            Quality::Low => &self.low,
        };
        if !primary.is_empty() {
            return primary.clone();
        }
        for candidate in [&self.high, &self.auto, &self.medium, &self.low] {
            if !candidate.is_empty() {
                return candidate.clone();
            }
        }
        String::new()
    }
}

#[derive(Debug, Clone)]
pub struct JioLiveResult {
    pub hls_bitrates: Bitrates,
    pub result_url: String,
    pub mpd_bitrates: Bitrates,
    pub mpd_result: String,
    pub license_url: String,
    pub is_drm: bool,
    pub algo_name: String,
    pub hdnea: String,
}

impl JioLiveResult {
    pub fn select_best_hls(&self, quality: Quality) -> String {
        let chosen = self.hls_bitrates.select(quality);
        if !chosen.is_empty() {
            return chosen;
        }
        if self.result_url.to_ascii_lowercase().contains(".m3u8") {
            return self.result_url.clone();
        }
        if self.mpd_result.to_ascii_lowercase().contains(".m3u8") {
            return self.mpd_result.clone();
        }
        String::new()
    }

    pub fn select_best_mpd(&self, quality: Quality) -> String {
        let chosen = self.mpd_bitrates.select(quality);
        if !chosen.is_empty() {
            return chosen;
        }
        if !self.mpd_result.is_empty() {
            return self.mpd_result.clone();
        }
        if self.result_url.to_ascii_lowercase().contains(".mpd") {
            return self.result_url.clone();
        }
        String::new()
    }

    /// The CDN token for the DASH stream. JioTV signs the HLS and DASH folders of a catch-up
    /// programme separately, so the DASH URL's own token wins over the general one.
    pub fn mpd_token(&self, quality: Quality) -> Option<String> {
        extract_hdnea(&self.select_best_mpd(quality))
            .or_else(|| Some(self.hdnea.clone()).filter(|t| !t.is_empty()))
    }

    /// True when this stream has to play in the Widevine page: it is protected, or it only comes
    /// as DASH, which the native player isn't used for.
    pub fn needs_drm_player(&self, quality: Quality) -> bool {
        self.should_prefer_dash()
            || (self.select_best_hls(quality).is_empty()
                && !self.select_best_mpd(quality).is_empty())
    }

    /// Mirrors Vistaar's `parsePlay` check: Star/Sony/timesplay DRM streams and
    /// `/Fallback/` or non-`/bpk-tv/` HLS paths when a DASH/Widevine MPD exists.
    pub fn should_prefer_dash(&self) -> bool {
        let mpd_url = self.select_best_mpd(Quality::Auto);
        if mpd_url.is_empty() {
            return false;
        }
        if self.is_drm {
            return true;
        }
        if !self.license_url.is_empty() {
            let hls = self.select_best_hls(Quality::Auto);
            if hls.is_empty() {
                return true;
            }
            let hls_path = hls.split('?').next().unwrap_or("");
            if hls_path.contains("/Fallback/") || !hls_path.contains("/bpk-tv/") {
                return true;
            }
        }
        false
    }
}

pub struct JioTvClient {
    http: Client,
    store: Arc<AppStore>,
    creds: Arc<Mutex<JioCredentials>>,
    pending_limit: Arc<Mutex<Option<PendingDeviceLimit>>>,
    drm_known_ids: HashSet<String>,
    /// Set when JioTV rejects this device's tokens (typically because the account signed in on
    /// another device, and JioTV allows one at a time). The UI picks it up with `take_session_revoked`.
    session_revoked: Arc<AtomicBool>,
    /// One token refresh at a time: two parallel refreshes with the same refresh token could make
    /// JioTV reject the second one, which would look like a revoked session.
    refresh_lock: Arc<Mutex<()>>,
}

/// Result of asking JioTV whether this device's session is still valid.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionCheck {
    /// Tokens accepted.
    Active,
    /// Nothing to check: not signed in.
    SignedOut,
    /// JioTV rejected the session; local tokens have been cleared.
    Revoked,
    /// Couldn't tell (offline, timeout, JioTV error). The session is kept.
    Unreachable(String),
}

/// True when a failed token call means the session is gone, rather than a network or server
/// problem. Only client errors count, so being offline or a JioTV outage never signs anyone out.
pub fn is_session_rejection(status: u16, body: &str) -> bool {
    match status {
        401 | 403 | 419 | 440 => true,
        400 | 404 | 410 | 422 => {
            let b = body.to_ascii_lowercase();
            [
                "token",
                "expired",
                "invalid",
                "session",
                "logged",
                "unauthori",
                "device",
            ]
            .iter()
            .any(|k| b.contains(k))
        }
        _ => false,
    }
}

impl JioTvClient {
    pub fn new(http: Client, store: Arc<AppStore>) -> Self {
        let creds = store.load_credentials();
        Self {
            http,
            store,
            creds: Arc::new(Mutex::new(creds)),
            pending_limit: Arc::new(Mutex::new(None)),
            drm_known_ids: known_drm_channel_ids(),
            session_revoked: Arc::new(AtomicBool::new(false)),
            refresh_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Returns true once after JioTV has rejected the session.
    pub fn take_session_revoked(&self) -> bool {
        self.session_revoked.swap(false, Ordering::AcqRel)
    }

    /// Forget the rejected tokens locally (keeping the device ID) and flag it for the UI.
    /// No logout call: the server has already ended this session.
    async fn mark_session_revoked(&self, reason: &str) {
        tracing::warn!("JioTV session ended by the server: {reason}");
        {
            let mut guard = self.creds.lock().await;
            if !guard.is_logged_in() {
                return;
            }
            let device_id = std::mem::take(&mut guard.device_id);
            *guard = JioCredentials {
                device_id,
                ..Default::default()
            };
        }
        let _ = self.store.clear_credentials();
        self.session_revoked.store(true, Ordering::Release);
    }

    /// Ask JioTV whether this device is still signed in, by refreshing the access token
    /// (the refresh token is what JioTV revokes when another device signs in).
    pub async fn check_session(&self) -> SessionCheck {
        let creds = self.creds.lock().await.clone();
        if !creds.is_logged_in() {
            return SessionCheck::SignedOut;
        }
        if creds.refresh_token.is_empty() {
            return SessionCheck::Unreachable("No refresh token to verify with".to_string());
        }
        match self.refresh_access_token().await {
            Ok(()) => SessionCheck::Active,
            Err(e) => {
                if self.creds.lock().await.is_logged_in() {
                    SessionCheck::Unreachable(e)
                } else {
                    SessionCheck::Revoked
                }
            }
        }
    }

    pub async fn credentials(&self) -> JioCredentials {
        self.creds.lock().await.clone()
    }

    fn format_phone_b64(phone: &str) -> String {
        let trimmed = phone.trim();
        let normalized = if trimmed.starts_with('+') {
            trimmed.to_string()
        } else if trimmed.len() == 10 && trimmed.chars().all(|c| c.is_ascii_digit()) {
            format!("+91{trimmed}")
        } else {
            trimmed.to_string()
        };
        base64::engine::general_purpose::STANDARD.encode(normalized.as_bytes())
    }

    fn login_headers(device_id: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        let pairs = [
            ("content-type", "application/json"),
            ("os", "android"),
            ("devicetype", "phone"),
            ("appname", APP_NAME),
            ("appkey", APP_KEY),
            ("deviceid", device_id),
            ("versioncode", VERSION_CODE),
            ("x-platform", "androidmobile"),
            ("osversion", "13"),
            ("user-agent", USER_AGENT_OKHTTP),
        ];
        for (k, v) in pairs {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                h.insert(name, val);
            }
        }
        h
    }

    pub async fn send_otp(&self, phone: &str) -> Result<(), String> {
        let device_id = self.creds.lock().await.device_id.clone();
        let encoded = Self::format_phone_b64(phone);
        let resp = self
            .http
            .post(SEND_OTP_URL)
            .headers(Self::login_headers(&device_id))
            .json(&json!({ "number": encoded }))
            .send()
            .await
            .map_err(|e| format!("Send OTP network error: {e}"))?;

        if resp.status().is_success() {
            Ok(())
        } else {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            Err(format!(
                "Send OTP failed ({status}){}",
                short_error_body(&text)
            ))
        }
    }

    pub async fn verify_otp(&self, phone: &str, otp: &str) -> Result<VerifyOtpOutcome, String> {
        let device_id = self.creds.lock().await.device_id.clone();
        let encoded = Self::format_phone_b64(phone);
        let payload = json!({
            "number": encoded,
            "otp": otp.trim(),
            "deviceInfo": {
                "consumptionDeviceName": "SM-G930F",
                "info": {
                    "type": "android",
                    "platform": {
                        "name": "SM-G930F"
                    },
                    "androidId": device_id
                }
            }
        });

        let resp = self
            .http
            .post(VERIFY_OTP_V1_URL)
            .headers(Self::login_headers(&device_id))
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Verify OTP network error: {e}"))?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "Verify OTP failed ({status}){}",
                short_error_body(&text)
            ));
        }

        let root: Value =
            serde_json::from_str(&text).map_err(|e| format!("Invalid OTP JSON: {e}"))?;
        let d = root.get("data").unwrap_or(&root);

        if let Some(temp_token) = d.get("tempToken").and_then(|v| v.as_str()) {
            if !temp_token.is_empty() {
                let user = d.get("sessionAttributes").and_then(|s| s.get("user"));
                let pending = PendingDeviceLimit {
                    temp_token: temp_token.to_string(),
                    lb_cookie: d
                        .get("lbCookie")
                        .and_then(|v| v.as_str())
                        .unwrap_or("1")
                        .to_string(),
                    unique_id: user
                        .and_then(|u| u.get("unique"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    subscriber_id: user
                        .and_then(|u| u.get("subscriberId"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    uid: user
                        .and_then(|u| u.get("uid"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                };
                *self.pending_limit.lock().await = Some(pending);
                return Ok(VerifyOtpOutcome::DeviceLimit);
            }
        }

        let auth_token = d
            .get("authToken")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let refresh_token = d
            .get("refreshToken")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let sso_token = d
            .get("ssoToken")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let lb_cookie = d
            .get("lbCookie")
            .and_then(|v| v.as_str())
            .unwrap_or("1")
            .to_string();
        let user = d.get("sessionAttributes").and_then(|s| s.get("user"));
        let crm = user
            .and_then(|u| u.get("subscriberId"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let unique_id = user
            .and_then(|u| u.get("unique"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let uid = user
            .and_then(|u| u.get("uid"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        if auth_token.is_empty() || sso_token.is_empty() {
            return Err("Invalid OTP or missing session tokens in Jio response".to_string());
        }

        let now = Utc::now().timestamp();
        let creds = JioCredentials {
            sso_token,
            unique_id,
            crm,
            uid,
            access_token: auth_token,
            refresh_token,
            lb_cookie,
            device_id,
            last_token_refresh_ts: now,
            last_sso_refresh_ts: now,
        };
        self.store.save_credentials(&creds)?;
        *self.creds.lock().await = creds.clone();
        let _ = self.begin_session().await;
        Ok(VerifyOtpOutcome::Success(creds))
    }

    pub async fn expire_other_devices_and_finish(&self) -> Result<JioCredentials, String> {
        let pending = self
            .pending_limit
            .lock()
            .await
            .clone()
            .ok_or_else(|| "No pending device-limit sign-in found.".to_string())?;
        let device_id = self.creds.lock().await.device_id.clone();

        let resp = self
            .http
            .post(EXPIRE_ALL_USERS_URL)
            .header("Content-Type", "application/json")
            .header("x-platform", "androidmobile")
            .header("temptoken", &pending.temp_token)
            .header("User-Agent", USER_AGENT_OKHTTP)
            .json(&json!({
                "appName": APP_NAME,
                "deviceId": device_id
            }))
            .send()
            .await
            .map_err(|e| format!("Expire devices error: {e}"))?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let root: Value = serde_json::from_str(&text)
            .map_err(|_| format!("Unexpected reply from Jio ({status})"))?;
        let d = root.get("data").unwrap_or(&root);
        let sso_token = d
            .get("ssoToken")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let access_token = d
            .get("authToken")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let refresh_token = d
            .get("refreshToken")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        if !status.is_success() || sso_token.is_empty() || access_token.is_empty() {
            let msg = root
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Could not log out other devices");
            return Err(format!("{msg} ({status})"));
        }

        *self.pending_limit.lock().await = None;
        if pending.unique_id.is_empty() || pending.subscriber_id.is_empty() {
            return Err(
                "Other devices were logged out. Request a fresh OTP to finish signing in."
                    .to_string(),
            );
        }

        let now = Utc::now().timestamp();
        let creds = JioCredentials {
            sso_token,
            unique_id: pending.unique_id,
            crm: pending.subscriber_id,
            uid: pending.uid,
            access_token,
            refresh_token,
            lb_cookie: pending.lb_cookie,
            device_id,
            last_token_refresh_ts: now,
            last_sso_refresh_ts: now,
        };
        self.store.save_credentials(&creds)?;
        *self.creds.lock().await = creds.clone();
        let _ = self.begin_session().await;
        Ok(creds)
    }

    pub async fn logout(&self) -> Result<(), String> {
        let creds = self.creds.lock().await.clone();
        if !creds.refresh_token.is_empty() {
            let _ = self
                .http
                .post(LOGOUT_URL)
                .header("Content-Type", "application/json; charset=utf-8")
                .header("devicetype", "phone")
                .header("versioncode", VERSION_CODE)
                .header("os", "android")
                .header("accessToken", &creds.access_token)
                .header("uniqueid", &creds.unique_id)
                .header("User-Agent", USER_AGENT_OKHTTP)
                .json(&json!({
                    "appName": APP_NAME,
                    "deviceId": creds.device_id,
                    "refreshToken": creds.refresh_token
                }))
                .send()
                .await;
        }
        self.store.clear_credentials()?;
        let device_id = creds.device_id;
        *self.creds.lock().await = JioCredentials {
            device_id,
            ..Default::default()
        };
        Ok(())
    }

    fn jwt_exp(token: &str) -> Option<i64> {
        let payload = token.split('.').nth(1)?;
        let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(payload)
            .ok()?;
        let val: Value = serde_json::from_slice(&decoded).ok()?;
        val.get("exp")?.as_i64()
    }

    pub async fn ensure_fresh_tokens(&self) -> Result<(), String> {
        let creds = self.creds.lock().await.clone();
        if !creds.is_logged_in() {
            return Ok(());
        }
        let now = Utc::now().timestamp();

        let need_access = !creds.refresh_token.is_empty()
            && match Self::jwt_exp(&creds.access_token) {
                Some(exp) => exp <= now + 60,
                None => now - creds.last_token_refresh_ts >= 6000,
            };

        if need_access {
            let _ = self.refresh_access_token().await;
        }

        let need_sso = !creds.unique_id.is_empty()
            && match Self::jwt_exp(&creds.sso_token) {
                Some(exp) => exp <= now + 120,
                None => now - creds.last_sso_refresh_ts >= 20 * 3600,
            };

        if need_sso {
            let _ = self.refresh_sso_token().await;
        }

        Ok(())
    }

    pub async fn refresh_access_token(&self) -> Result<(), String> {
        let started = Utc::now().timestamp();
        let _serial = self.refresh_lock.lock().await;
        let mut creds = self.creds.lock().await.clone();
        if creds.refresh_token.is_empty() {
            return Err("Missing refreshToken".to_string());
        }
        // Another call refreshed while this one waited: that already proved the session works.
        if creds.last_token_refresh_ts >= started {
            return Ok(());
        }

        let resp = self
            .http
            .post(REFRESH_ACCESS_TOKEN_URL)
            .header("devicetype", "phone")
            .header("versionCode", VERSION_CODE)
            .header("os", "android")
            .header("Content-Type", "application/json; charset=utf-8")
            .header("User-Agent", USER_AGENT_OKHTTP)
            .header("accessToken", &creds.access_token)
            .json(&json!({
                "appName": APP_NAME,
                "deviceId": creds.device_id,
                "refreshToken": creds.refresh_token
            }))
            .send()
            .await
            .map_err(|e| format!("Refresh accessToken error: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            // Only if the token JioTV refused is still ours (not replaced by a parallel refresh).
            let still_current = self.creds.lock().await.refresh_token == creds.refresh_token;
            if still_current && is_session_rejection(status.as_u16(), &body) {
                self.mark_session_revoked(&format!("access token refresh HTTP {status}"))
                    .await;
            }
            return Err(format!("Refresh accessToken HTTP {status}"));
        }

        let v: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid refresh JSON: {e}"))?;
        let d = v.get("data").unwrap_or(&v);
        if let Some(new_at) = d.get("authToken").and_then(|x| x.as_str()) {
            if !new_at.is_empty() {
                creds.access_token = new_at.to_string();
                if let Some(rt) = d.get("refreshToken").and_then(|x| x.as_str()) {
                    if !rt.is_empty() {
                        creds.refresh_token = rt.to_string();
                    }
                }
                creds.last_token_refresh_ts = Utc::now().timestamp();
                self.store.save_credentials(&creds)?;
                *self.creds.lock().await = creds;
                return Ok(());
            }
        }
        Err("authToken missing in refresh response".to_string())
    }

    pub async fn refresh_sso_token(&self) -> Result<(), String> {
        let mut creds = self.creds.lock().await.clone();
        if creds.sso_token.is_empty() || creds.unique_id.is_empty() {
            return Err("Missing ssoToken or uniqueId".to_string());
        }

        let resp = self
            .http
            .get(REFRESH_SSO_TOKEN_URL)
            .header("devicetype", "phone")
            .header("versionCode", VERSION_CODE)
            .header("os", "android")
            .header("User-Agent", USER_AGENT_OKHTTP)
            .header("ssoToken", &creds.sso_token)
            .header("uniqueid", &creds.unique_id)
            .header("deviceid", &creds.device_id)
            .send()
            .await
            .map_err(|e| format!("Refresh ssoToken error: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            let still_current = self.creds.lock().await.sso_token == creds.sso_token;
            if still_current && is_session_rejection(status.as_u16(), &body) {
                self.mark_session_revoked(&format!("SSO token refresh HTTP {status}"))
                    .await;
            }
            return Err(format!("Refresh ssoToken HTTP {status}"));
        }

        let v: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid sso refresh JSON: {e}"))?;
        if let Some(new_sso) = v.get("ssoToken").and_then(|x| x.as_str()) {
            if !new_sso.is_empty() {
                creds.sso_token = new_sso.to_string();
                creds.last_sso_refresh_ts = Utc::now().timestamp();
                self.store.save_credentials(&creds)?;
                *self.creds.lock().await = creds;
                return Ok(());
            }
        }
        Err("ssoToken missing in refresh response".to_string())
    }

    pub async fn begin_session(&self) -> Result<(), String> {
        let creds = self.creds.lock().await.clone();
        if !creds.is_logged_in() {
            return Ok(());
        }
        let resp = self
            .http
            .get(BEGIN_SESSION_URL)
            .headers(self.build_auth_headers(&creds, "", ""))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if resp.status().as_u16() == 419 && self.refresh_access_token().await.is_ok() {
            let fresh = self.creds.lock().await.clone();
            let _ = self
                .http
                .get(BEGIN_SESSION_URL)
                .headers(self.build_auth_headers(&fresh, "", ""))
                .send()
                .await;
        }
        Ok(())
    }

    pub fn build_auth_headers(
        &self,
        creds: &JioCredentials,
        channel_id: &str,
        srno: &str,
    ) -> HeaderMap {
        let mut h = HeaderMap::new();
        let lb = if creds.lb_cookie.is_empty() {
            "1"
        } else {
            &creds.lb_cookie
        };
        let uid = if creds.uid.is_empty() {
            &creds.crm
        } else {
            &creds.uid
        };

        let pairs = [
            ("user-agent", USER_AGENT_OKHTTP),
            ("accept", "application/json"),
            ("devicetype", "phone"),
            ("os", "android"),
            ("osversion", "13"),
            ("versioncode", VERSION_CODE),
            ("appkey", APP_KEY),
            ("appname", APP_NAME),
            ("lbcookie", lb),
            ("usertype", "JIO"),
            ("usergroup", USER_GROUP),
            ("languageid", "6"),
            ("isott", "false"),
            ("x-platform", "android"),
            ("accesstoken", creds.access_token.as_str()),
            ("ssotoken", creds.sso_token.as_str()),
            ("crmid", creds.crm.as_str()),
            ("subscriberid", creds.crm.as_str()),
            ("userid", uid),
            ("uniqueid", creds.unique_id.as_str()),
            ("deviceid", creds.device_id.as_str()),
        ];

        for (k, v) in pairs {
            if !v.is_empty() {
                if let (Ok(name), Ok(val)) = (
                    HeaderName::from_bytes(k.as_bytes()),
                    HeaderValue::from_str(v),
                ) {
                    h.insert(name, val);
                }
            }
        }
        if !channel_id.is_empty() {
            if let Ok(val) = HeaderValue::from_str(channel_id) {
                h.insert(HeaderName::from_static("channel_id"), val.clone());
                h.insert(HeaderName::from_static("channelid"), val);
            }
        }
        if !srno.is_empty() {
            if let Ok(val) = HeaderValue::from_str(srno) {
                h.insert(HeaderName::from_static("srno"), val);
            }
        }
        h
    }

    pub async fn fetch_channels(&self) -> Result<Vec<Channel>, String> {
        let _ = self.ensure_fresh_tokens().await;
        let creds = self.creds.lock().await.clone();

        #[derive(Deserialize)]
        struct RawApiResp {
            result: Option<Vec<RawJioChannel>>,
        }
        #[derive(Deserialize)]
        struct RawJioChannel {
            channel_id: Option<Value>,
            channel_name: Option<String>,
            #[serde(rename = "channel_desc")]
            channel_desc: Option<String>,
            description: Option<String>,
            #[serde(rename = "logoUrl")]
            logo_url: Option<String>,
            #[serde(rename = "channelCategoryId")]
            category_id: Option<Value>,
            #[serde(rename = "channelLanguageId")]
            language_id: Option<Value>,
            #[serde(rename = "isHD")]
            is_hd: Option<Value>,
            #[serde(rename = "isCatchupAvailable")]
            is_catchup: Option<Value>,
            #[serde(rename = "isHidden")]
            is_hidden: Option<Value>,
            channel_order: Option<Value>,
            business_type: Option<String>,
        }

        let mut merged: Vec<RawJioChannel> = Vec::new();
        let mut seen = HashSet::new();
        let mut last_err: Option<String> = None;

        if creds.is_logged_in() {
            let mut auth_resp_opt = self
                .http
                .get(CHANNELS_AUTH_URL)
                .headers(self.build_auth_headers(&creds, "", ""))
                .send()
                .await;
            if let Ok(ref resp) = auth_resp_opt {
                if (resp.status().as_u16() == 419 || resp.status().as_u16() == 401)
                    && self.refresh_access_token().await.is_ok()
                {
                    let fresh = self.creds.lock().await.clone();
                    auth_resp_opt = self
                        .http
                        .get(CHANNELS_AUTH_URL)
                        .headers(self.build_auth_headers(&fresh, "", ""))
                        .send()
                        .await;
                }
            }
            match auth_resp_opt {
                Ok(resp) => {
                    let status = resp.status();
                    let body_txt = resp.text().await.unwrap_or_default();
                    if status.is_success() {
                        match serde_json::from_str::<RawApiResp>(&body_txt) {
                            Ok(parsed) => {
                                if let Some(list) = parsed.result {
                                    for item in list {
                                        let id = value_to_id(item.channel_id.as_ref());
                                        if !id.is_empty() && seen.insert(id) {
                                            merged.push(item);
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                tracing::warn!("JioTV auth channels JSON parse error: {e}");
                                last_err = Some(format!("JioTV auth channels JSON error: {e}"));
                            }
                        }
                    } else {
                        tracing::warn!("JioTV auth channels HTTP {status}");
                        last_err = Some(format!("JioTV auth channels HTTP {status}"));
                    }
                }
                Err(e) => {
                    tracing::warn!("JioTV auth channels network error: {e}");
                    last_err = Some(format!("JioTV auth channels network error: {e}"));
                }
            }
        }

        let default_resp = self
            .http
            .get(CHANNELS_DEFAULT_URL)
            .header("User-Agent", USER_AGENT_OKHTTP)
            .header("Accept", "application/json")
            .header("devicetype", "phone")
            .header("os", "android")
            .header("appkey", APP_KEY)
            .header("lbcookie", "1")
            .header("usertype", "JIO")
            .send()
            .await
            .map_err(|e| format!("JioTV channels network error: {e}"))?;

        let def_status = default_resp.status();
        let def_body = default_resp.text().await.unwrap_or_default();
        if def_status.is_success() {
            match serde_json::from_str::<RawApiResp>(&def_body) {
                Ok(parsed) => {
                    if let Some(list) = parsed.result {
                        for item in list {
                            let id = value_to_id(item.channel_id.as_ref());
                            if !id.is_empty() && seen.insert(id) {
                                merged.push(item);
                            }
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!("JioTV default channels JSON parse error: {e}");
                    if last_err.is_none() {
                        last_err = Some(format!("JioTV default channels JSON error: {e}"));
                    }
                }
            }
        } else {
            tracing::warn!("JioTV default channels HTTP {def_status}");
            if last_err.is_none() {
                last_err = Some(format!("JioTV default channels HTTP {def_status}"));
            }
        }

        if merged.is_empty() {
            return Err(last_err.unwrap_or_else(|| "JioTV returned no channels".to_string()));
        }

        let mut channels = Vec::with_capacity(merged.len());
        for raw in merged {
            if value_to_bool(raw.is_hidden.as_ref()) {
                continue;
            }
            let raw_id = value_to_id(raw.channel_id.as_ref());
            if raw_id.is_empty() || raw_id == "0" {
                continue;
            }
            let cat_id = value_to_i32(raw.category_id.as_ref()).unwrap_or(0);
            let lang_id = value_to_i32(raw.language_id.as_ref()).unwrap_or(0);
            let logo_rel = raw.logo_url.unwrap_or_default();
            let logo_url = if logo_rel.starts_with("http://") || logo_rel.starts_with("https://") {
                logo_rel
            } else if !logo_rel.is_empty() {
                format!("{LOGO_BASE_URL}{logo_rel}")
            } else {
                String::new()
            };

            let req_sub = raw
                .business_type
                .as_deref()
                .map(|s| s.trim().eq_ignore_ascii_case("premium"))
                .unwrap_or(false);

            let ch_desc = raw
                .channel_desc
                .or(raw.description)
                .unwrap_or_default()
                .trim()
                .to_string();
            channels.push(Channel {
                id: format!("jio:{raw_id}"),
                raw_id: raw_id.clone(),
                provider: Provider::JioTv,
                name: raw.channel_name.unwrap_or_else(|| format!("Jio {raw_id}")),
                description: ch_desc,
                logo_url,
                group: category_name(cat_id).to_string(),
                region_or_lang: language_name(lang_id).to_string(),
                category_id: cat_id,
                language_id: lang_id,
                channel_no: value_to_i32(raw.channel_order.as_ref()),
                is_hd: value_to_bool(raw.is_hd.as_ref()),
                is_drm: self.drm_known_ids.contains(&raw_id),
                stream_url: String::new(),
                license_url: None,
                requires_subscription: req_sub,
                is_catchup_available: value_to_bool(raw.is_catchup.as_ref()),
                http_headers: Vec::new(),
            });
        }

        channels.sort_by(|a, b| {
            a.channel_no
                .unwrap_or(i32::MAX)
                .cmp(&b.channel_no.unwrap_or(i32::MAX))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        Ok(channels)
    }

    async fn fetch_epg_single_offset(
        &self,
        raw_channel_id: &str,
        offset: i32,
    ) -> Result<Vec<EpgProgram>, String> {
        let mut last_err = None;
        for tpl in [EPG_URL_PRIMARY, EPG_URL_FALLBACK] {
            let url = tpl
                .replace("{offset}", &offset.to_string())
                .replace("{channel_id}", raw_channel_id);

            let resp = self
                .http
                .get(&url)
                .header("User-Agent", USER_AGENT_OKHTTP)
                .header("Accept", "application/json")
                .header("devicetype", "phone")
                .header("os", "android")
                .header("appkey", APP_KEY)
                .header("lbcookie", "1")
                .header("usertype", USER_GROUP)
                .send()
                .await;

            match resp {
                Ok(r) if r.status().is_success() => {
                    let v: Value = r.json().await.unwrap_or(Value::Null);
                    let parsed = parse_epg_json(&v, raw_channel_id);
                    if !parsed.is_empty() {
                        return Ok(parsed);
                    }
                }
                Ok(r) => {
                    last_err = Some(format!("JioTV EPG HTTP {}", r.status()));
                }
                Err(e) => {
                    last_err = Some(format!("EPG network error: {e}"));
                }
            }
        }
        if let Some(err) = last_err {
            tracing::debug!("JioTV EPG offset={offset} ch={raw_channel_id}: {err}");
        }
        Ok(Vec::new())
    }

    pub async fn fetch_epg(
        &self,
        raw_channel_id: &str,
        offset: i32,
    ) -> Result<Vec<EpgProgram>, String> {
        let mut list = self.fetch_epg_single_offset(raw_channel_id, offset).await?;
        let target_ms = Utc::now().timestamp_millis() + (offset as i64) * 86_400_000;
        let max_end = list.iter().map(|p| p.end_ms).max().unwrap_or(0);

        // JioTV day index rotates after 00:00 IST (~03:00-06:00), so past midnight `offset=0`
        // can still return yesterday's schedule (`max_end < target_ms`). Merge `offset + 1` so
        // live & upcoming shows are always present.
        if list.is_empty() || max_end < target_ms + 3_600_000 {
            if let Ok(next_list) = self
                .fetch_epg_single_offset(raw_channel_id, offset + 1)
                .await
            {
                for p in next_list {
                    if !list.iter().any(|existing| {
                        existing.start_ms == p.start_ms && existing.end_ms == p.end_ms
                    }) {
                        list.push(p);
                    }
                }
            }
        }

        list.sort_by_key(|p| p.start_ms);
        Ok(list)
    }

    pub async fn get_live_url(&self, raw_channel_id: &str) -> Result<JioLiveResult, String> {
        let now = Utc::now();
        let begin = now.format("%Y%m%dT%H%M%S").to_string();
        let srno = now.format("%Y%m%d").to_string();
        let form = [
            ("channel_id", raw_channel_id.to_string()),
            ("stream_type", "Seek".to_string()),
            ("begin", begin),
            ("srno", srno.clone()),
        ];
        self.call_playback_api(raw_channel_id, &srno, &form).await
    }

    pub async fn get_catchup_url(
        &self,
        raw_channel_id: &str,
        srno: i64,
        begin_ms: i64,
        end_ms: i64,
    ) -> Result<JioLiveResult, String> {
        let srno_s = srno.to_string();
        let form = [
            ("stream_type", "Catchup".to_string()),
            ("channel_id", raw_channel_id.to_string()),
            ("programId", srno_s.clone()),
            ("showtime", "000000".to_string()),
            ("srno", srno_s.clone()),
            ("begin", begin_ms.to_string()),
            ("end", end_ms.to_string()),
        ];
        self.call_playback_api(raw_channel_id, &srno_s, &form).await
    }

    async fn call_playback_api(
        &self,
        raw_channel_id: &str,
        srno: &str,
        form: &[(&str, String)],
    ) -> Result<JioLiveResult, String> {
        let _ = self.ensure_fresh_tokens().await;
        let creds = self.creds.lock().await.clone();
        if !creds.is_logged_in() {
            return Err("Please sign in to JioTV first.".to_string());
        }

        let mut resp = self.send_geturl(&creds, raw_channel_id, srno, form).await?;
        if resp.status().as_u16() == 419 || resp.status().as_u16() == 401 {
            if self.refresh_access_token().await.is_ok() {
                let fresh = self.creds.lock().await.clone();
                resp = self.send_geturl(&fresh, raw_channel_id, srno, form).await?;
            } else if !self.creds.lock().await.is_logged_in() {
                return Err(SESSION_ENDED_MSG.to_string());
            }
        }

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format_playback_api_error(status, &text));
        }

        let v: Value =
            serde_json::from_str(&text).map_err(|e| format!("Invalid playback JSON: {e}"))?;
        let mut parsed = parse_live_url_output(&v);

        if parsed.hdnea.is_empty() {
            parsed.hdnea = extract_hdnea(&parsed.hls_bitrates.auto)
                .or_else(|| extract_hdnea(&parsed.mpd_result))
                .or_else(|| extract_hdnea(&parsed.result_url))
                .unwrap_or_default();
        }

        if !parsed.hdnea.is_empty() {
            let tok = parsed.hdnea.clone();
            append_hdnea_inplace(&mut parsed.hls_bitrates.auto, &tok);
            append_hdnea_inplace(&mut parsed.hls_bitrates.high, &tok);
            append_hdnea_inplace(&mut parsed.hls_bitrates.medium, &tok);
            append_hdnea_inplace(&mut parsed.hls_bitrates.low, &tok);
            append_hdnea_inplace(&mut parsed.result_url, &tok);
            append_hdnea_inplace(&mut parsed.mpd_result, &tok);
            append_hdnea_inplace(&mut parsed.mpd_bitrates.auto, &tok);
            append_hdnea_inplace(&mut parsed.mpd_bitrates.high, &tok);
            append_hdnea_inplace(&mut parsed.mpd_bitrates.medium, &tok);
            append_hdnea_inplace(&mut parsed.mpd_bitrates.low, &tok);
            append_hdnea_inplace(&mut parsed.license_url, &tok);
        }

        Ok(parsed)
    }

    async fn send_geturl(
        &self,
        creds: &JioCredentials,
        raw_channel_id: &str,
        srno: &str,
        form: &[(&str, String)],
    ) -> Result<reqwest::Response, String> {
        let mut headers = self.build_auth_headers(creds, raw_channel_id, srno);
        headers.insert(
            HeaderName::from_static("x-platform"),
            HeaderValue::from_static("android_mobile"),
        );
        headers.insert(
            HeaderName::from_static("sid"),
            HeaderValue::from_str(&Uuid::new_v4().to_string()).unwrap(),
        );

        self.http
            .post(PLAYBACK_URL)
            .headers(headers)
            .form(form)
            .send()
            .await
            .map_err(|e| format!("JioTV geturl network error: {e}"))
    }
}

pub const SESSION_ENDED_MSG: &str =
    "You were signed out of JioTV because your account was used on another device. Sign in again to keep watching.";

/// ": <text>" for a short plain-text response body; nothing for HTML/XML pages or empty bodies.
fn short_error_body(body: &str) -> String {
    let text = body.trim();
    if text.is_empty()
        || text.starts_with('<')
        || text.contains("<html")
        || text.contains("<!DOCTYPE")
    {
        return String::new();
    }
    let short: String = text.chars().take(140).collect();
    format!(": {short}")
}

fn format_playback_api_error(status: reqwest::StatusCode, body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        let code = v.get("code").and_then(|c| c.as_i64());
        let msg = v.get("message").and_then(|m| m.as_str()).unwrap_or("");
        if code == Some(3012) || msg.to_ascii_lowercase().contains("no eligible plans") {
            return "Subscription required: This JioTV channel is not included in your active Jio plan."
                .to_string();
        }
        if !msg.is_empty() {
            return format!("JioTV playback unavailable ({status}): {msg}");
        }
    }
    // Never show a raw response body (servers and CDNs often answer with an HTML page).
    let code = status.as_u16();
    match code {
        500..=599 => format!(
            "JioTV's servers aren't responding right now (error {code}). Try again in a minute."
        ),
        401 | 403 => {
            format!("JioTV turned down this request (error {code}). Try signing in to JioTV again.")
        }
        404 => "This channel isn't available on JioTV right now.".to_string(),
        429 => "JioTV is limiting requests right now. Wait a moment and try again.".to_string(),
        _ => format!(
            "JioTV couldn't start this channel (error {code}){}",
            short_error_body(body)
        ),
    }
}

#[cfg(test)]
mod playback_error_tests {
    use super::format_playback_api_error;

    #[test]
    fn html_error_pages_are_never_shown() {
        let body = "<?xml version=\"1.0\"?><!DOCTYPE html><html><head><title>503 backend read error</title></head></html>";
        let msg = format_playback_api_error(reqwest::StatusCode::SERVICE_UNAVAILABLE, body);
        assert!(!msg.contains('<'), "{msg}");
        assert!(msg.contains("503"));
        let msg = format_playback_api_error(reqwest::StatusCode::IM_A_TEAPOT, body);
        assert!(!msg.contains('<'), "{msg}");
    }
}

fn value_to_id(val: Option<&Value>) -> String {
    match val {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => s.trim().to_string(),
        _ => String::new(),
    }
}

fn value_to_i32(val: Option<&Value>) -> Option<i32> {
    match val? {
        Value::Number(n) => n.as_i64().map(|x| x as i32),
        Value::String(s) => s.trim().parse::<i32>().ok(),
        Value::Bool(b) => Some(i32::from(*b)),
        _ => None,
    }
}

fn value_to_bool(val: Option<&Value>) -> bool {
    match val {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(Value::String(s)) => {
            let t = s.trim();
            t.eq_ignore_ascii_case("true") || t == "1" || t.eq_ignore_ascii_case("yes")
        }
        _ => false,
    }
}

fn parse_bitrates(val: Option<&Value>) -> Bitrates {
    let Some(obj) = val else {
        return Bitrates::default();
    };
    Bitrates {
        auto: obj
            .get("auto")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        high: obj
            .get("high")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        medium: obj
            .get("medium")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        low: obj
            .get("low")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    }
}

fn parse_live_url_output(v: &Value) -> JioLiveResult {
    let hls_bitrates = parse_bitrates(v.get("bitrates"));
    let mpd_obj = v.get("mpd");
    let mut mpd_bitrates = parse_bitrates(mpd_obj.and_then(|m| m.get("bitrates")));
    if mpd_bitrates.auto.is_empty() {
        let top = parse_bitrates(mpd_obj);
        if !top.auto.is_empty() {
            mpd_bitrates.auto = top.auto;
        }
        if mpd_bitrates.high.is_empty() {
            mpd_bitrates.high = top.high;
        }
        if mpd_bitrates.medium.is_empty() {
            mpd_bitrates.medium = top.medium;
        }
        if mpd_bitrates.low.is_empty() {
            mpd_bitrates.low = top.low;
        }
    }
    let mpd_result = mpd_obj
        .and_then(|m| m.get("result"))
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let mpd_key = mpd_obj
        .and_then(|m| m.get("key"))
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let key_url = v
        .get("keyUrl")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let license_url = if !key_url.trim().is_empty() {
        key_url.trim().to_string()
    } else {
        mpd_key.trim().to_string()
    };

    JioLiveResult {
        hls_bitrates,
        result_url: v
            .get("result")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string(),
        mpd_bitrates,
        mpd_result,
        license_url,
        is_drm: v.get("isDRM").and_then(|b| b.as_bool()).unwrap_or(false),
        algo_name: v
            .get("algoName")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string(),
        hdnea: String::new(),
    }
}

pub fn extract_hdnea(url: &str) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    for key in ["__hdnea__=", "hdnea="] {
        if let Some(idx) = url.find(key) {
            let rest = &url[idx + key.len()..];
            let end = rest.find('&').unwrap_or(rest.len());
            let tok = &rest[..end];
            if !tok.is_empty() {
                return Some(
                    urlencoding::decode(tok)
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| tok.to_string()),
                );
            }
        }
    }
    None
}

pub fn strip_hdnea(url: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(url) else {
        return url.to_string();
    };
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| k != "hdnea" && k != "__hdnea__")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if pairs.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in pairs {
            ser.append_pair(&k, &v);
        }
        parsed.set_query(Some(&ser.finish()));
    }
    parsed.to_string()
}

fn append_hdnea_inplace(url: &mut String, tok: &str) {
    if url.is_empty() || tok.is_empty() || extract_hdnea(url).is_some() {
        return;
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    url.push(sep);
    url.push_str("hdnea=");
    url.push_str(tok);
}

pub fn extract_hdnea_from_headers(headers: &HeaderMap) -> Option<String> {
    for val in headers.get_all(reqwest::header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            for part in s.split(';') {
                let trimmed = part.trim();
                if let Some(tok) = trimmed.strip_prefix("__hdnea__=") {
                    if !tok.is_empty() {
                        return Some(tok.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Known DRM-protected JioTV channel IDs (from jiotv_go/internal/handlers/drm_channels.go).
fn known_drm_channel_ids() -> HashSet<String> {
    const IDS: &[&str] = &[
        "143", "144", "146", "151", "154", "155", "156", "162", "164", "166", "173", "175", "177",
        "180", "190", "193", "196", "202", "203", "204", "212", "231", "232", "235", "242", "248",
        "250", "252", "255", "258", "259", "279", "286", "288", "289", "290", "291", "317", "336",
        "368", "370", "383", "400", "401", "402", "403", "404", "405", "406", "407", "408", "409",
        "410", "411", "412", "417", "418", "419", "420", "429", "442", "443", "457", "459", "463",
        "464", "465", "466", "471", "474", "476", "477", "479", "482", "483", "489", "490", "491",
        "492", "493", "494", "495", "496", "498", "499", "501", "502", "503", "504", "510", "511",
        "512", "513", "514", "515", "516", "517", "518", "519", "520", "522", "524", "525", "527",
        "528", "529", "530", "531", "533", "536", "538", "539", "540", "541", "542", "543", "544",
        "545", "546", "548", "550", "554", "555", "556", "557", "558", "559", "560", "561", "562",
        "563", "565", "566", "567", "568", "569", "570", "571", "572", "573", "574", "575", "576",
        "577", "578", "579", "580", "583", "591", "592", "593", "594", "595", "596", "597", "598",
        "599", "601", "602", "603", "605", "606", "607", "608", "609", "611", "612", "613", "614",
        "615", "616", "617", "618", "619", "620", "623", "624", "626", "627", "629", "630", "631",
        "632", "633", "634", "636", "637", "639", "641", "642", "643", "646", "647", "648", "650",
        "651", "652", "653", "654", "655", "656", "657", "658", "659", "661", "662", "664", "665",
        "666", "667", "668", "670", "671", "672", "673", "675", "676", "677", "678", "682", "683",
        "684", "686", "687", "690", "692", "693", "694", "695", "696", "697", "698", "699", "702",
        "703", "704", "705", "706", "707", "708", "709", "710", "712", "713", "714", "715", "716",
        "717", "718", "719", "723", "724", "725", "726", "727", "728", "729", "731", "733", "734",
        "735", "737", "739", "740", "741", "742", "743", "744", "747", "748", "751", "755", "756",
        "757", "760", "762", "764", "765", "767", "768", "769", "770", "772", "773", "774", "775",
        "776", "777", "778", "779", "780", "781", "782", "783", "784", "785", "786", "787", "788",
        "789", "790", "791", "792", "794", "796", "801", "803", "804", "807", "808", "809", "810",
        "814", "815", "816", "817", "823", "824", "826", "828", "829", "830", "831", "832", "835",
        "837", "838", "842", "843", "844", "846", "850", "851", "852", "855", "856", "857", "858",
        "866", "871", "872", "873", "874", "875", "876", "877", "879", "880", "882", "883", "885",
        "891", "892", "894", "895", "896", "897", "898", "899", "900", "901", "903", "904", "906",
        "907", "908", "910", "915", "916", "918", "919", "921", "923", "924", "927", "929", "931",
        "933", "934", "936", "937", "939", "944", "946", "950", "953", "955", "956", "957", "958",
        "959", "960", "961", "963", "965", "970", "971", "972", "975", "977", "978", "980", "981",
        "982", "983", "984", "985", "986", "987", "988", "989", "990", "991", "992", "993", "994",
        "995", "996", "997", "998", "999", "1059", "1069", "1070", "1071", "1075", "1077", "1078",
        "1079", "1080", "1081", "1082", "1083", "1084", "1085", "1086", "1087", "1088", "1089",
        "1090", "1091", "1092", "1093", "1094", "1104", "1110", "1112", "1113", "1129", "1132",
        "1136", "1137", "1139", "1140", "1143", "1145", "1146", "1158", "1163", "1170", "1171",
        "1172", "1174", "1179", "1185", "1187", "1189", "1190", "1191", "1192", "1193", "1205",
        "1209", "1210", "1212", "1219", "1223", "1226", "1227", "1230", "1232", "1240", "1241",
        "1242", "1243", "1244", "1250", "1251", "1252", "1254", "1255", "1256", "1257", "1260",
        "1261", "1263", "1264", "1273", "1274", "1278", "1286", "1287", "1291", "1293", "1294",
        "1296", "1315", "1324", "1325", "1326", "1328", "1329", "1332", "1335", "1338", "1340",
        "1341", "1342", "1344", "1345", "1346", "1368", "1369", "1370", "1371", "1373", "1374",
        "1375", "1388", "1391", "1392", "1393", "1394", "1396", "1401", "1403", "1405", "1407",
        "1408", "1410", "1411", "1417", "1426", "1427", "1429", "1431", "1433", "1450", "1451",
        "1452", "1453", "1457", "1458", "1471", "1477", "1481", "1515", "1516", "1518", "1521",
        "1525", "1528", "1531", "1532", "1537", "1538", "1543", "1545", "1549", "1551", "1555",
        "1598", "1605", "1607", "1618", "1632", "1633", "1634", "1635", "1643", "1644", "1647",
        "1655", "1657", "1662", "1665", "1666", "1667", "1669", "1692", "1697", "1698", "1728",
        "1733", "1735", "1736", "1741", "1743", "1747", "1754", "1757", "1759", "1761", "1763",
        "1772", "1773", "1774", "1775", "1780", "1790", "1793", "1795", "1797", "1798", "1799",
        "1817", "1834", "1847", "1850", "1853", "1854", "1855", "1858", "1859", "1868", "1871",
        "1883", "1885", "1886", "1891", "1895", "1896", "1897", "1900", "1906", "1907", "1925",
        "1954", "1955", "1956", "1957", "1958", "1959", "1961", "1965", "1967", "1973", "1974",
        "1975", "1999", "2002", "2003", "2004", "2007", "2014", "2017", "2021", "2022", "2031",
        "2064", "2078", "2079", "2081", "2082", "2176", "2184", "2187", "2188", "2224", "2225",
        "2229", "2230", "2252", "2254", "2255", "2258", "2322", "2323", "2325", "2326", "2327",
        "2352", "2353", "2424", "2433", "2434", "2435", "2436", "2437", "2732", "2741", "2742",
        "2743", "2750", "2751", "2752", "2753", "2759", "2764", "2765", "2766", "2767", "2768",
        "2770", "2771", "2772", "2774", "2775", "2777", "2778", "2779", "2780", "2782", "2783",
        "2784", "2851", "2854", "2862", "2916", "2917", "2918", "2932", "2933", "2934", "2935",
        "2936", "2937", "2945", "2946", "2947", "2956", "2957", "2958", "3004", "3005", "3006",
        "3007", "3008", "3011", "3014", "3016", "3017", "3018", "3019", "3022", "3023", "3024",
        "3025", "3026", "3028", "3031", "3032", "3033", "3034", "3035", "3036", "3038", "3039",
        "3042", "3043", "3045", "3048", "3049", "3053", "3058", "3059", "3060", "3063", "3064",
        "3065", "3066", "3068", "3069", "3070", "3083", "3084", "3086", "3087", "3088", "3095",
        "3096", "3097", "3098", "3100", "3104", "3105", "3108", "3110", "3111", "3113", "3115",
        "3117", "3118", "3119", "3120", "3121", "3122", "3123", "3124", "3125", "3126", "3127",
        "3128", "3129", "3130", "3131", "3132", "3133", "3134", "3135", "3136", "3137", "3138",
        "3139", "3140", "3141", "3142", "3143", "3145", "3146", "3152", "3154", "3155", "3162",
        "3163", "3164", "3166", "3167", "3168", "3170", "3171", "3172", "3174", "3175", "3176",
        "3177", "3178", "3181", "3182", "3183", "3184", "3186", "3187", "3188", "3189", "3190",
        "3191", "3192", "3194", "3197", "3203", "3204", "3213", "3214", "3217", "3218", "3219",
        "3220", "3221", "3226", "3227", "3230", "3231", "3232", "3234", "3235", "3236", "3239",
        "3240", "3242", "3243", "3244", "3258", "3260", "3261", "3265", "3266", "3267", "3268",
        "3269", "3279", "3284", "3291", "3292", "3295", "3299", "3312", "3313", "3314", "3330",
        "3333", "3334", "3354", "3361", "3365", "3367", "3368", "3369", "3379", "3380", "3381",
        "3382", "3383", "3384", "3385", "3402", "3405", "3425", "3427", "3428", "3429", "3430",
        "3431", "3432", "3433", "3434", "3435", "3436", "3444", "3445", "3446", "3447", "3448",
        "3450", "3451", "3452", "3453", "3454", "3455", "3456", "3457", "3458", "3460", "3462",
        "3463", "3464", "3470", "3471", "3483", "3484", "3485", "3486", "3490", "3493", "3498",
        "3502", "3508", "3519", "3530", "3532", "3537", "3538", "3546", "3548", "3549", "3551",
        "3552", "3553", "3555", "3556", "3563", "3564", "3565", "3566", "3567", "3570", "3571",
        "3572", "3573", "3574",
    ];
    IDS.iter().map(|s| (*s).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdnea_extract_and_strip() {
        let url = "https://cdn.jio.com/bpk-tv/stream.m3u8?__hdnea__=st=1~exp=2~acl=/*&foo=bar";
        assert_eq!(extract_hdnea(url).as_deref(), Some("st=1~exp=2~acl=/*"));
        assert_eq!(
            strip_hdnea(url),
            "https://cdn.jio.com/bpk-tv/stream.m3u8?foo=bar"
        );
    }

    #[test]
    fn prefer_dash_when_fallback_hls_and_mpd_present() {
        let res = JioLiveResult {
            hls_bitrates: Bitrates {
                auto: "https://cdn.jio.com/Fallback/stream.m3u8".into(),
                ..Default::default()
            },
            result_url: String::new(),
            mpd_bitrates: Bitrates::default(),
            mpd_result: "https://cdn.jio.com/bpk-tv/stream.mpd".into(),
            license_url: "https://tv.media.jio.com/drm/license".into(),
            is_drm: true,
            algo_name: String::new(),
            hdnea: String::new(),
        };
        assert!(res.should_prefer_dash());
    }

    #[test]
    fn dash_uses_its_own_token() {
        let mut mpd = "https://cdn.jio.com/WDVCatchup/index.mpd?__hdnea__=dash".to_string();
        append_hdnea_inplace(&mut mpd, "hls");
        assert!(
            !mpd.contains("hls"),
            "a signed URL keeps only its own token"
        );
        let mut res = JioLiveResult {
            hls_bitrates: Bitrates::default(),
            result_url: String::new(),
            mpd_bitrates: Bitrates::default(),
            mpd_result: mpd,
            license_url: String::new(),
            is_drm: false,
            algo_name: String::new(),
            hdnea: "hls".into(),
        };
        assert_eq!(res.mpd_token(Quality::Auto).as_deref(), Some("dash"));
        res.mpd_result = "https://cdn.jio.com/live/index.mpd".into();
        assert_eq!(res.mpd_token(Quality::Auto).as_deref(), Some("hls"));
    }

    #[test]
    fn dash_only_streams_need_the_drm_player() {
        let mut res = JioLiveResult {
            hls_bitrates: Bitrates::default(),
            result_url: String::new(),
            mpd_bitrates: Bitrates::default(),
            mpd_result: "https://cdn.jio.com/bpk-tv/catchup.mpd".into(),
            license_url: String::new(),
            is_drm: false,
            algo_name: String::new(),
            hdnea: String::new(),
        };
        assert!(res.needs_drm_player(Quality::Auto));
        res.hls_bitrates.auto = "https://cdn.jio.com/bpk-tv/catchup.m3u8".into();
        assert!(!res.needs_drm_player(Quality::Auto));
    }

    #[test]
    fn prefer_dash_whenever_is_drm_and_mpd_present() {
        let res = JioLiveResult {
            hls_bitrates: Bitrates {
                auto: "https://cdn.jio.com/bpk-tv/Channel/index.m3u8".into(),
                ..Default::default()
            },
            result_url: String::new(),
            mpd_bitrates: Bitrates::default(),
            mpd_result: "https://cdn.jio.com/bpk-tv/Channel/index.mpd".into(),
            license_url: String::new(),
            is_drm: true,
            algo_name: "timesplay".into(),
            hdnea: String::new(),
        };
        assert!(res.should_prefer_dash());
    }

    #[test]
    fn channel_helpers_handle_jio_mixed_json_types() {
        let sample = json!({
            "channel_id": 143,
            "channel_order": "0",
            "isHidden": 0,
            "isHD": true,
            "isCatchupAvailable": 1
        });
        assert_eq!(value_to_id(sample.get("channel_id")), "143");
        assert_eq!(value_to_i32(sample.get("channel_order")), Some(0));
        assert!(!value_to_bool(sample.get("isHidden")));
        assert!(value_to_bool(sample.get("isHD")));
        assert!(value_to_bool(sample.get("isCatchupAvailable")));
    }

    #[test]
    fn playback_error_3012_is_user_friendly() {
        let msg = format_playback_api_error(
            reqwest::StatusCode::FORBIDDEN,
            r#"{"code":3012,"message":"No eligible plans found"}"#,
        );
        assert!(msg.contains("Subscription required"));
        assert!(!msg.contains("3012"));
    }

    #[test]
    fn session_rejection_only_counts_client_errors() {
        assert!(is_session_rejection(401, ""));
        assert!(is_session_rejection(419, "{}"));
        assert!(is_session_rejection(
            400,
            r#"{"message":"Invalid refresh token"}"#
        ));
        assert!(!is_session_rejection(400, r#"{"message":"bad request"}"#));
        assert!(!is_session_rejection(500, "token expired"));
        assert!(!is_session_rejection(503, ""));
        assert!(!is_session_rejection(429, "too many requests"));
    }

    #[test]
    fn epg_parser_handles_mixed_epoch_and_desc() {
        let sample = json!({
            "epg": [{
                "srno": "261218144000",
                "showname": "Test Show",
                "showtime": "23:00:00",
                "description": "",
                "episode_desc": "Episode summary",
                "startEpoch": 1797614580000_i64,
                "endEpoch": "1797618599000",
                "isCatchupAvailable": true
            }]
        });
        let list = parse_epg_json(&sample, "144");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].srno, Some(261218144000));
        assert_eq!(list[0].title, "Test Show");
        assert_eq!(list[0].description, "Episode summary");
        assert_eq!(list[0].start_ms, 1797614580000);
        assert_eq!(list[0].end_ms, 1797618599000);
        assert!(list[0].is_catchup_available);
    }
}

fn value_to_i64(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn parse_epg_json(v: &Value, raw_channel_id: &str) -> Vec<EpgProgram> {
    let Some(arr) = v.get("epg").and_then(|e| e.as_array()) else {
        return Vec::new();
    };
    let normalize_ms = |val: i64| {
        if val < 100_000_000_000 {
            val * 1000
        } else {
            val
        }
    };
    let full_id = format!("jio:{raw_channel_id}");
    let mut list = Vec::with_capacity(arr.len());
    for item in arr {
        let srno = value_to_i64(item.get("srno"));
        let title = item
            .get("showname")
            .and_then(|x| x.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Show")
            .to_string();
        let showtime = item
            .get("showtime")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let description = item
            .get("description")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                item.get("episode_desc")
                    .and_then(|x| x.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or("")
            .to_string();
        let start_ms = value_to_i64(item.get("startEpoch"))
            .map(normalize_ms)
            .unwrap_or(0);
        let end_ms = value_to_i64(item.get("endEpoch"))
            .map(normalize_ms)
            .unwrap_or(0);
        if start_ms <= 0 || end_ms <= start_ms {
            continue;
        }
        let is_catchup = value_to_bool(item.get("isCatchupAvailable"))
            || value_to_bool(item.get("stbCatchupAvailable"));

        list.push(EpgProgram {
            srno,
            channel_id: full_id.clone(),
            title,
            description,
            showtime,
            start_ms,
            end_ms,
            is_catchup_available: is_catchup,
        });
    }
    list.sort_by_key(|p| p.start_ms);
    list
}
