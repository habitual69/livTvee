pub const SHAKA_JS: &str = include_str!("../assets/shaka-player.ui.js");
pub const SHAKA_CSS: &str = include_str!("../assets/shaka-player-controls.css");
pub const HLS_JS: &str = include_str!("../assets/hls.min.js");

const AUDIO_LANG_JS: &str = r#"
const LIV_LANG_NAMES = {
  hi: "Hindi", hin: "Hindi",
  en: "English", eng: "English",
  ta: "Tamil", tam: "Tamil",
  te: "Telugu", tel: "Telugu",
  ml: "Malayalam", mal: "Malayalam",
  kn: "Kannada", kan: "Kannada",
  bn: "Bengali", ben: "Bengali",
  mr: "Marathi", mar: "Marathi",
  gu: "Gujarati", guj: "Gujarati",
  pa: "Punjabi", pan: "Punjabi",
  or: "Odia", ori: "Odia", ory: "Odia",
  as: "Assamese", asm: "Assamese",
  ur: "Urdu", urd: "Urdu",
  sa: "Sanskrit", san: "Sanskrit",
  ks: "Kashmiri", kas: "Kashmiri",
  ne: "Nepali", nep: "Nepali",
  bho: "Bhojpuri", kok: "Konkani", mai: "Maithili", mni: "Manipuri",
  ko: "Korean", kor: "Korean",
  ja: "Japanese", jpn: "Japanese",
  es: "Spanish", spa: "Spanish",
  fr: "French", fre: "French", fra: "French",
  de: "German", ger: "German", deu: "German",
  ar: "Arabic", ara: "Arabic",
  ru: "Russian", rus: "Russian",
  pt: "Portuguese", por: "Portuguese",
  zh: "Chinese", chi: "Chinese", zho: "Chinese",
  mul: "Multi", qaa: "Original"
};
function formatAudioName(lang, role, rawLabel) {
  const code = (lang || "").trim().toLowerCase().split(/[-_]/)[0];
  const mapped = LIV_LANG_NAMES[code] || (code && code !== "und" ? code.toUpperCase() : "Audio");
  const cleanRaw = (rawLabel || "").trim();
  const base = (cleanRaw && cleanRaw.toLowerCase() !== code && !LIV_LANG_NAMES[cleanRaw.toLowerCase()])
    ? cleanRaw
    : mapped;
  const r = (role || "").trim();
  if (r && r.toLowerCase() !== "main" && r.toLowerCase() !== "alternate") {
    return base + " (" + r + ")";
  }
  return base;
}
"#;

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct DrmOverlayMeta {
    pub channel_name: String,
    pub logo_url: String,
    pub subtitle: String,
    pub quality_label: String,
    /// Channel key ("jio:123", "sam:…") used for the per-channel quality report.
    pub channel_key: String,
    pub is_favorite: bool,
    pub show_title: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub next_title: String,
    /// Replaying a past programme, so the page must not say "LIVE".
    pub is_catchup: bool,
}

/// Starts a player page at the volume last used in one, or the default. It is kept in a cookie
/// because the app's port, and with it the page's local storage, changes at every launch.
fn volume_js() -> String {
    format!(
        r#"function savedVolume() {{
      const m = document.cookie.match(/(?:^|; )livtvee_volume=([0-9.]+)/);
      const v = m ? parseFloat(m[1]) : NaN;
      return v >= 0 && v <= 1 ? v : {default};
    }}
    video.volume = savedVolume();
    video.addEventListener("volumechange", () => {{
      document.cookie = "livtvee_volume=" + video.volume.toFixed(2) + "; path=/; max-age=31536000; SameSite=Strict";
    }});"#,
        default = crate::models::DEFAULT_VOLUME
    )
}

pub fn render_hls_player_html(title: &str, hls_url: &str) -> String {
    let esc_title = html_escape(title);
    let url_js = js_escape(hls_url);
    let volume_js = volume_js();
    let audio_js = AUDIO_LANG_JS;
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>{esc_title} - livTvee Player</title>
  <style>
    * {{ box-sizing: border-box; }}
    html, body {{
      margin: 0;
      padding: 0;
      width: 100%;
      height: 100%;
      background: #0c0e13;
      color: #e2e2e9;
      font-family: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
      overflow: hidden;
    }}
    .wrap {{ position: relative; width: 100%; height: 100%; background: #0c0e13; }}
    video {{
      width: 100%;
      height: 100%;
      background: #000;
      object-fit: contain;
      display: block;
    }}
    .hud-top {{
      position: absolute;
      top: 0; left: 0; right: 0;
      padding: 14px 18px 26px;
      background: linear-gradient(180deg, rgba(0, 0, 0, 0.76) 0%, rgba(0, 0, 0, 0.34) 56%, rgba(0, 0, 0, 0) 100%);
      z-index: 30;
      display: flex; align-items: center; justify-content: space-between;
      pointer-events: none;
      transition: opacity 0.2s ease;
    }}
    .hud-top > * {{ pointer-events: auto; }}
    .wrap.hud-hidden .hud-top {{ opacity: 0; pointer-events: none; }}
    .wrap.hud-hidden {{ cursor: none; }}
    .btn {{
      appearance: none;
      border: none;
      background: transparent;
      color: #f4f6fb;
      border-radius: 999px;
      height: 32px;
      padding: 0 11px;
      font-size: 12px;
      font-weight: 600;
      cursor: pointer;
      transition: background 0.14s ease;
    }}
    .btn:hover {{
      background: rgba(255, 255, 255, 0.15);
    }}
    .pill {{
      background: transparent;
      border: none;
      padding: 0 4px;
      font-size: 13px;
      font-weight: 600;
      color: #ffffff;
      text-shadow: 0 1px 3px rgba(0, 0, 0, 0.7);
    }}
    .err {{
      position: absolute;
      top: 50%; left: 50%; transform: translate(-50%, -50%);
      z-index: 40;
      background: rgba(147, 0, 10, 0.92);
      border: 1px solid rgba(255, 84, 81, 0.5);
      padding: 12px 18px;
      border-radius: 12px;
      font-size: 13px;
      display: none;
    }}
  </style>
  <script src="/static/hls.min.js"></script>
</head>
<body>
  <div id="wrap" class="wrap">
    <div class="hud-top">
      <div style="display:flex;gap:8px;align-items:center">
        <button class="btn" data-cmd="back">&#8249; Back</button>
        <div class="pill">{esc_title}</div>
      </div>
      <div style="display:flex;gap:8px;align-items:center">
        <select id="audio-select" class="btn" style="display:none;max-width:175px;background:rgba(14,17,24,0.9)" title="Audio Language"></select>
        <button class="btn" data-cmd="fullscreen">Fullscreen</button>
      </div>
    </div>
    <div id="err" class="err"></div>
    <video id="video" controls autoplay playsinline></video>
  </div>
  <script>
    (() => {{
    {audio_js}
    const wrap = document.getElementById("wrap");
    const audioSel = document.getElementById("audio-select");
    let hideTimer = null;
    function sendCmd(cmd) {{
      if (window.ipc && typeof window.ipc.postMessage === "function") {{
        window.ipc.postMessage(cmd);
      }} else {{
        fetch("/drm/cmd/" + encodeURIComponent(cmd), {{ method: "POST" }}).catch(() => {{}});
      }}
    }}
    document.addEventListener("click", (e) => {{
      const btn = e.target && e.target.closest ? e.target.closest("[data-cmd]") : null;
      if (btn) sendCmd(btn.getAttribute("data-cmd"));
    }});
    function showHud() {{
      wrap.classList.remove("hud-hidden");
      clearTimeout(hideTimer);
      hideTimer = setTimeout(() => wrap.classList.add("hud-hidden"), 2500);
    }}
    wrap.addEventListener("mousemove", showHud);
    window.addEventListener("keydown", (e) => {{
      if (e.key === "ArrowUp" || e.key === "PageUp") {{ e.preventDefault(); sendCmd("prev"); }}
      else if (e.key === "ArrowDown" || e.key === "PageDown") {{ e.preventDefault(); sendCmd("next"); }}
      else if (e.key === "Backspace") {{ e.preventDefault(); sendCmd("last"); }}
      else if (e.key.length === 1 && e.key >= "0" && e.key <= "9") {{ sendCmd("digit:" + e.key); }}
      else if (e.key === "Escape") sendCmd("escape");
      else if (e.key === "f" || e.key === "F" || e.key === "F11") {{ e.preventDefault(); sendCmd("fullscreen"); }}
    }});
    const video = document.getElementById("video");
    {volume_js}
    if (video) {{
      video.addEventListener("click", (e) => {{
        if (window.innerWidth <= 520 && e.clientY < window.innerHeight - 48) {{
          e.preventDefault();
          sendCmd("expand");
        }}
      }});
    }}
    const errEl = document.getElementById("err");
    const src = "{url_js}";
    function refreshHlsAudio(hls) {{
      if (!audioSel || !hls) return;
      const tracks = hls.audioTracks || [];
      if (tracks.length <= 1) {{
        audioSel.style.display = "none";
        return;
      }}
      audioSel.innerHTML = "";
      const seenCounts = {{}};
      tracks.forEach((t, idx) => {{
        let lbl = formatAudioName(t.lang, "", t.name);
        const key = lbl.toLowerCase();
        seenCounts[key] = (seenCounts[key] || 0) + 1;
        if (seenCounts[key] > 1) lbl = lbl + " (" + seenCounts[key] + ")";
        const opt = document.createElement("option");
        opt.value = String(idx);
        opt.textContent = "Audio: " + lbl;
        audioSel.appendChild(opt);
      }});
      if (hls.audioTrack >= 0) audioSel.value = String(hls.audioTrack);
      audioSel.style.display = "inline-block";
    }}
    if (window.Hls && Hls.isSupported()) {{
      const hls = new Hls({{ capLevelToPlayerSize: false, startLevel: -1 }});
      if (audioSel) {{
        audioSel.addEventListener("focus", showHud);
        audioSel.addEventListener("change", () => {{
          const idx = parseInt(audioSel.value, 10);
          if (!Number.isNaN(idx)) hls.audioTrack = idx;
          showHud();
        }});
      }}
      hls.on(Hls.Events.AUDIO_TRACKS_UPDATED, () => refreshHlsAudio(hls));
      hls.on(Hls.Events.AUDIO_TRACK_SWITCHED, () => {{
        if (audioSel && hls.audioTrack >= 0) audioSel.value = String(hls.audioTrack);
      }});
      hls.on(Hls.Events.ERROR, (_e, d) => {{
        if (d && d.fatal) {{
          errEl.textContent = "HLS Error: " + d.details + (d.response ? " (HTTP " + d.response.code + ")" : "");
          errEl.style.display = "block";
        }}
      }});
      hls.loadSource(src);
      hls.attachMedia(video);
    }} else {{
      video.src = src;
    }}
    video.play().catch(() => {{
      video.muted = true;
      video.play().catch(() => {{}});
    }});
    showHud();
    }})();
  </script>
</body>
</html>
"#
    )
}

pub fn render_drm_player_html(
    meta: &DrmOverlayMeta,
    play_url: &str,
    license_url: Option<&str>,
    dashtime_url: &str,
    fallback_hls_player_url: Option<&str>,
) -> String {
    let esc_ch_name = html_escape(&meta.channel_name);
    let volume_js = volume_js();
    let show_heading = if meta.show_title.is_empty() {
        &meta.channel_name
    } else {
        &meta.show_title
    };
    let esc_show_title = html_escape(show_heading);
    let esc_logo = html_escape(&meta.logo_url);
    let fav_class = if meta.is_favorite { " on" } else { "" };
    let js_next_title = js_escape(&meta.next_title);
    let js_ch_name = js_escape(&meta.channel_name);
    let js_show_title = js_escape(show_heading);
    let js_quality = js_escape(&meta.quality_label);
    let js_ch_key = js_escape(&meta.channel_key);
    let play_url_js = js_escape(play_url);
    let dashtime_js = js_escape(dashtime_url);
    let lic_js = license_url
        .filter(|s| !s.is_empty())
        .map(|s| format!("\"{}\"", js_escape(s)))
        .unwrap_or_else(|| "null".to_string());
    let fallback_js = fallback_hls_player_url
        .filter(|s| !s.is_empty())
        .map(|s| format!("\"{}\"", js_escape(s)))
        .unwrap_or_else(|| "null".to_string());
    let audio_js = AUDIO_LANG_JS;
    let on_air_badge = if meta.is_catchup {
        r#"<span class="live-word">CATCH-UP</span>"#
    } else {
        r#"<span class="live-dot"></span><span class="live-word">LIVE</span>"#
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>{esc_ch_name} - livTvee Player</title>
  <style>
    @font-face {{ font-family: "Inter"; font-weight: 400; src: url("/static/fonts/inter-regular.ttf"); }}
    @font-face {{ font-family: "Inter"; font-weight: 500 600; src: url("/static/fonts/inter-semibold.ttf"); }}
    @font-face {{ font-family: "Inter"; font-weight: 700 900; src: url("/static/fonts/inter-bold.ttf"); }}
    * {{ box-sizing: border-box; }}
    html, body {{
      margin: 0;
      padding: 0;
      width: 100%;
      height: 100%;
      background: #0c0e13;
      color: #e2e2e9;
      font-family: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
      overflow: hidden;
      user-select: none;
    }}
    .player-wrap {{
      position: relative;
      width: 100%;
      height: 100%;
      background: #0c0e13;
    }}
    .player-wrap.hud-hidden {{
      cursor: none;
    }}
    /* Embedded in the app's player page. The app clips this window to its 18px rounded video
       frame; the page rounds 1px tighter so its corner fill always falls outside that clip.
       The app adds/removes the class (square corners in fullscreen). */
    html.rounded, html.rounded body {{ background: #06080c; }}
    html.rounded .player-wrap {{
      border-radius: 17px;
      overflow: hidden;
      background: #06080c;
      isolation: isolate;
    }}
    html.rounded video {{ background: #06080c; }}
    video {{
      width: 100%;
      height: 100%;
      background: #000;
      object-fit: contain;
      display: block;
    }}

    /* Flat Borderless Gradient Top & Bottom Overlays */
    .hud-top, .hud-bottom {{
      position: absolute;
      left: 0;
      right: 0;
      z-index: 40;
      transition: opacity 0.32s cubic-bezier(0.2, 0.8, 0.2, 1);
    }}
    .hud-top {{
      top: 0;
      padding: 14px 20px 40px;
      background: linear-gradient(180deg, rgba(0, 0, 0, 0.82) 0%, rgba(0, 0, 0, 0.5) 52%, rgba(0, 0, 0, 0) 100%);
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      pointer-events: none;
    }}
    .hud-top > * {{ pointer-events: auto; }}
    .hud-top-left {{
      display: flex;
      align-items: center;
      gap: 10px;
      min-width: 0;
    }}
    .hud-bottom {{
      bottom: 0;
      background: linear-gradient(0deg, rgba(0, 0, 0, 0.47) 0%, rgba(0, 0, 0, 0.16) 60%, rgba(0, 0, 0, 0) 100%);
      padding: 40px 0 14px;
      display: flex;
      justify-content: center;
      pointer-events: none;
    }}
    /* Frosted glass: the video itself, blurred and dimmed ~50% so white labels stay readable. */
    .hud-panel {{
      pointer-events: auto;
      width: 70%;
      min-width: min(620px, calc(100% - 24px));
      max-width: calc(100% - 24px);
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 10px 16px;
      border-radius: 20px;
      background: rgba(255, 255, 255, 0.03);
      backdrop-filter: blur(30px) saturate(1.35) brightness(0.5);
      -webkit-backdrop-filter: blur(30px) saturate(1.35) brightness(0.5);
      box-shadow: 0 8px 28px rgba(0, 0, 0, 0.35);
    }}
    .player-wrap.hud-hidden .hud-top,
    .player-wrap.hud-hidden .hud-bottom {{
      opacity: 0;
      pointer-events: none;
    }}
    /* Spatial consistency: the top bar leaves and returns upward, the control panel downward,
       along the same path. Same timing and curve as the native player's spring. */
    .hud-top, .hud-bottom {{
      transition: opacity 0.32s cubic-bezier(0.2, 0.8, 0.2, 1),
                  transform 0.38s cubic-bezier(0.2, 0.8, 0.2, 1);
    }}
    .player-wrap.hud-hidden .hud-top {{ transform: translateY(-10px); }}
    .player-wrap.hud-hidden .hud-bottom {{ transform: translateY(12px); }}
    /* Feedback starts on press, not on release. */
    .btn, .q-btn {{ transition: transform 0.32s cubic-bezier(0.2, 0.8, 0.2, 1), background 0.2s ease; }}
    .btn:active, .q-btn:active {{ transform: scale(0.94); transition-duration: 0.08s; }}
    @media (prefers-reduced-motion: reduce) {{
      .hud-top, .hud-bottom {{ transition: opacity 0.2s ease; }}
      .player-wrap.hud-hidden .hud-top, .player-wrap.hud-hidden .hud-bottom {{ transform: none; }}
      .btn:active, .q-btn:active {{ transform: none; }}
    }}
    /* Reduced transparency: frosted glass becomes a solid dark panel. */
    @media (prefers-reduced-transparency: reduce) {{
      .hud-panel {{
        background: rgba(22, 22, 26, 0.97);
        backdrop-filter: none;
        -webkit-backdrop-filter: none;
      }}
    }}
    /* Increased contrast: a defined edge and brighter secondary text. */
    @media (prefers-contrast: more) {{
      .hud-panel {{ background: rgba(14, 14, 18, 0.96); box-shadow: 0 0 0 1px rgba(255, 255, 255, 0.55); }}
      .hud-sub, .hud-clock .d {{ color: #fff; opacity: 1; }}
    }}

    .live-pill {{
      display: inline-flex;
      align-items: center;
      gap: 6px;
      padding: 0;
      font-size: 11px;
      font-weight: 700;
      letter-spacing: 0.05em;
      color: #ffffff;
      flex-shrink: 0;
      text-shadow: 0 1px 3px rgba(0, 0, 0, 0.7);
    }}
    .live-dot {{
      width: 6px;
      height: 6px;
      border-radius: 999px;
      background: #ff5451;
      animation: pulse 1.6s infinite;
    }}
    @keyframes pulse {{
      0%, 100% {{ opacity: 1; }}
      50% {{ opacity: 0.4; }}
    }}
    /* Quiet clock in the top-right corner; fades with the rest of the HUD. */
    .hud-right {{ display: flex; gap: 14px; align-items: center; }}
    .hud-clock {{
      display: flex; flex-direction: column; align-items: flex-end;
      padding-left: 14px; border-left: 1px solid rgba(255, 255, 255, 0.14);
      color: rgba(255, 255, 255, 0.9); line-height: 1.05;
      text-shadow: 0 1px 6px rgba(0, 0, 0, 0.55);
      font-variant-numeric: tabular-nums; user-select: none; pointer-events: none;
    }}
    .hud-clock .t {{ font-size: 20px; font-weight: 300; letter-spacing: 0.5px; }}
    .hud-clock .ap {{ font-size: 10px; font-weight: 500; letter-spacing: 1.2px; margin-left: 3px; opacity: 0.7; }}
    .hud-clock .d {{ font-size: 10.5px; letter-spacing: 0.4px; opacity: 0.55; margin-top: 2px; }}
    @media (max-width: 520px) {{ .hud-clock {{ display: none; }} }}
    /* Title block, top-left: logo, then LIVE · CHANNEL / programme / time · up next. */
    .hud-logo {{
      width: 46px; height: 46px; border-radius: 12px; object-fit: contain; flex-shrink: 0;
      padding: 6px; box-sizing: border-box;
      background: rgba(255, 255, 255, 0.08); border: 1px solid rgba(255, 255, 255, 0.12);
      box-shadow: 0 4px 14px rgba(0, 0, 0, 0.35);
      backdrop-filter: blur(8px);
    }}
    .hud-titles {{ display: flex; flex-direction: column; gap: 2px; min-width: 0; }}
    .hud-eyebrow {{
      display: flex; align-items: center; gap: 7px; min-width: 0;
      font-size: 10.5px; font-weight: 600; letter-spacing: 0.12em; text-transform: uppercase;
      color: rgba(255, 255, 255, 0.72); text-shadow: 0 1px 3px rgba(0, 0, 0, 0.6);
    }}
    .hud-eyebrow .live-word {{ color: #ff7a77; }}
    .hud-sep {{ width: 3px; height: 3px; border-radius: 50%; background: rgba(255, 255, 255, 0.45); flex-shrink: 0; }}
    .hud-ch {{ white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }}
    .hud-title-row {{ display: flex; align-items: center; gap: 10px; min-width: 0; }}
    .hud-sub {{
      font-size: 11.5px; color: rgba(255, 255, 255, 0.6); white-space: nowrap; overflow: hidden;
      text-overflow: ellipsis; max-width: 56vw; text-shadow: 0 1px 3px rgba(0, 0, 0, 0.6);
    }}
    .hud-sub:empty {{ display: none; }}
    .title-pill {{
      padding: 0;
      font-size: 18px;
      letter-spacing: 0.005em;
      font-weight: 500;
      color: #ffffff;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      max-width: 62vw;
      text-shadow: 0 1px 3px rgba(0, 0, 0, 0.7);
    }}
    .res-pill {{
      padding: 3px 8px;
      border-radius: 999px;
      font-size: 10.5px;
      font-weight: 600;
      background: rgba(0, 165, 114, 0.22);
      color: #4edea3;
      flex-shrink: 0;
    }}
    .prog-row {{
      display: none;
      align-items: center;
      gap: 10px;
      font-size: 11px;
      font-weight: 600;
      color: rgba(255, 255, 255, 0.85);
      font-variant-numeric: tabular-nums;
    }}
    .prog-track {{
      flex: 1;
      height: 3px;
      border-radius: 999px;
      background: rgba(255, 255, 255, 0.23);
    }}
    .prog-fill {{
      position: relative;
      height: 100%;
      width: 0%;
      background: #ffffff;
      border-radius: 999px;
    }}
    .prog-fill::after {{
      content: "";
      position: absolute;
      right: -4px;
      top: 50%;
      width: 10px;
      height: 10px;
      margin-top: -5px;
      border-radius: 50%;
      background: #ffffff;
    }}
    .controls-row {{
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      flex-wrap: wrap;
    }}
    .controls-left, .controls-right {{
      display: flex;
      align-items: center;
      gap: 6px;
    }}
    .controls-right {{ gap: 10px; }}
    .fav-btn.on svg {{ fill: #ff5451; stroke: #ff5451; }}
    .btn {{
      appearance: none;
      border: none;
      background: transparent;
      color: #f4f6fb;
      border-radius: 999px;
      height: 34px;
      padding: 0 10px;
      font-size: 12px;
      font-weight: 600;
      cursor: pointer;
      display: inline-flex;
      align-items: center;
      gap: 6px;
      transition: background 0.14s ease, color 0.14s ease;
    }}
    .btn.icon-only {{
      width: 34px;
      padding: 0;
      justify-content: center;
    }}
    .btn:hover {{
      background: rgba(255, 255, 255, 0.14);
      color: #ffffff;
    }}
    #btn-play.icon-only {{
      width: 38px;
      height: 38px;
      color: #ffffff;
    }}
    #btn-play svg {{
      width: 19px;
      height: 19px;
    }}
    .btn.primary {{
      background: #4d8eff;
      color: #00285d;
    }}
    .btn.primary:hover {{
      background: #adc6ff;
    }}
    .status-banner .btn {{
      background: rgba(255, 255, 255, 0.12);
    }}
    .status-banner .btn:hover {{
      background: rgba(255, 255, 255, 0.22);
    }}
    .status-banner .btn.primary {{
      background: #4d8eff;
      color: #00285d;
    }}
    .btn svg {{
      width: 15px;
      height: 15px;
      stroke: currentColor;
      fill: none;
      stroke-width: 1.9;
      stroke-linecap: round;
      stroke-linejoin: round;
      flex-shrink: 0;
    }}
    .vol-wrap {{
      display: inline-flex;
      align-items: center;
      gap: 6px;
      height: 32px;
    }}
    input[type="range"] {{
      width: 78px;
      height: 4px;
      accent-color: #ffffff;
      cursor: pointer;
    }}
    .live-badge-sm {{
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 0 4px;
      font-size: 10.5px;
      font-weight: 700;
      color: #ffffff;
    }}
    .live-badge-sm .dot {{
      width: 6px;
      height: 6px;
      border-radius: 999px;
      background: #ff5451;
    }}
    .quality-pill {{
      display: inline-flex;
      align-items: center;
      padding: 0;
      background: transparent;
      border: none;
      gap: 2px;
    }}
    .q-btn {{
      appearance: none;
      border: none;
      border-bottom: 2px solid transparent;
      background: transparent;
      color: rgba(255, 255, 255, 0.72);
      border-radius: 4px 4px 0 0;
      padding: 5px 7px;
      font-size: 11.5px;
      font-weight: 500;
      cursor: pointer;
      transition: background 0.14s ease, color 0.14s ease, border-color 0.14s ease;
    }}
    .q-btn:hover {{
      color: #ffffff;
      background: rgba(255, 255, 255, 0.12);
    }}
    .q-btn.active {{
      background: transparent;
      color: #ffffff;
      font-weight: 600;
      border-bottom-color: #ffffff;
    }}
    .audio-select {{
      appearance: auto;
      border: none;
      background: transparent;
      color: #f4f6fb;
      border-radius: 6px;
      height: 30px;
      padding: 0 8px;
      font-size: 11.5px;
      font-weight: 600;
      max-width: 168px;
      cursor: pointer;
      outline: none;
    }}
    .audio-select:hover {{
      background: rgba(255, 255, 255, 0.14);
    }}
    .audio-select option {{
      background: #1a1b21;
      color: #e2e2e9;
    }}

    .mini-overlay {{
      display: none;
      position: absolute;
      inset: 0;
      z-index: 45;
      pointer-events: none;
    }}
    .mini-bar {{
      position: absolute;
      left: 8px;
      right: 8px;
      bottom: 8px;
      display: flex;
      justify-content: space-between;
      align-items: center;
      padding: 6px 8px;
      border-radius: 10px;
      background: rgba(14, 17, 24, 0.82);
      backdrop-filter: blur(12px);
      opacity: 0;
      transition: opacity 0.18s ease;
      pointer-events: auto;
    }}
    .player-wrap:hover .mini-bar {{ opacity: 1; }}

    @media (max-width: 520px) {{
      .hud-top, .hud-bottom {{ display: none !important; }}
      .mini-overlay {{ display: block; }}
      video {{ cursor: pointer; }}
    }}

    /* tvOS-style loader (same design as the app's native player). */
    .loading-pill {{
      position: absolute; inset: 0; z-index: 35; pointer-events: none;
      display: flex; flex-direction: column; align-items: center; justify-content: center;
      background: radial-gradient(circle at 50% 44%, rgba(255, 255, 255, 0.07), rgba(255, 255, 255, 0) 32%);
      opacity: 0; visibility: hidden;
      transition: opacity 0.35s cubic-bezier(0.2, 0.8, 0.2, 1), visibility 0s linear 0.35s;
    }}
    /* Shown: fades in once; status text changes don't restart it. */
    .loading-pill.show {{
      opacity: 1; visibility: visible;
      transition: opacity 0.35s cubic-bezier(0.2, 0.8, 0.2, 1), visibility 0s;
    }}
    .loader-art {{
      width: 112px; height: 112px; border-radius: 24px; padding: 17px; box-sizing: border-box;
      object-fit: contain; background: #1a1a1e; box-shadow: 0 16px 40px rgba(0, 0, 0, 0.48);
      animation: breathe 2.8s ease-in-out infinite;
    }}
    @keyframes breathe {{ 0%, 100% {{ transform: scale(1); }} 50% {{ transform: scale(1.018); }} }}
    .spinner {{ position: relative; width: 26px; height: 26px; margin-top: 30px; }}
    .spinner i {{
      position: absolute; left: 11.75px; top: 0; width: 2.5px; height: 7px; border-radius: 2px;
      background: #fff; transform-origin: 1.25px 13px; opacity: 0.18;
      animation: spoke 1s linear infinite;
    }}
    @keyframes spoke {{ from {{ opacity: 1; }} to {{ opacity: 0.18; }} }}
    .spinner i:nth-child(1) {{ transform: rotate(0deg); animation-delay: -1.000s; }}
    .spinner i:nth-child(2) {{ transform: rotate(30deg); animation-delay: -0.917s; }}
    .spinner i:nth-child(3) {{ transform: rotate(60deg); animation-delay: -0.833s; }}
    .spinner i:nth-child(4) {{ transform: rotate(90deg); animation-delay: -0.750s; }}
    .spinner i:nth-child(5) {{ transform: rotate(120deg); animation-delay: -0.667s; }}
    .spinner i:nth-child(6) {{ transform: rotate(150deg); animation-delay: -0.583s; }}
    .spinner i:nth-child(7) {{ transform: rotate(180deg); animation-delay: -0.500s; }}
    .spinner i:nth-child(8) {{ transform: rotate(210deg); animation-delay: -0.417s; }}
    .spinner i:nth-child(9) {{ transform: rotate(240deg); animation-delay: -0.333s; }}
    .spinner i:nth-child(10) {{ transform: rotate(270deg); animation-delay: -0.250s; }}
    .spinner i:nth-child(11) {{ transform: rotate(300deg); animation-delay: -0.167s; }}
    .spinner i:nth-child(12) {{ transform: rotate(330deg); animation-delay: -0.083s; }}
    .loader-title {{ margin-top: 20px; font-size: 15px; font-weight: 600; color: #f5f5f7; }}
    .loader-msg {{ margin-top: 5px; font-size: 12px; color: rgba(235, 235, 245, 0.62); }}
    @media (prefers-reduced-motion: reduce) {{
      .loader-art {{ animation: none; }}
      .loading-pill, .loading-pill.show {{ transition: none; }}
      .spinner i {{ animation: none; opacity: 0.55; }}
    }}
    .status-banner {{
      position: absolute;
      top: 50%;
      left: 50%;
      transform: translate(-50%, -50%);
      z-index: 50;
      background: rgba(26, 27, 33, 0.96);
      color: #e2e2e9;
      padding: 16px 20px;
      border-radius: 14px;
      font-size: 13px;
      display: none;
      max-width: 82%;
      text-align: center;
      word-break: break-word;
      box-shadow: 0 12px 32px rgba(0, 0, 0, 0.6);
    }}
    .status-actions {{
      margin-top: 12px;
      display: flex;
      justify-content: center;
      gap: 8px;
      flex-wrap: wrap;
    }}
  </style>
  <script src="/static/shaka-player.ui.js"></script>
</head>
<body>
  <div id="wrap" class="player-wrap">
    <div id="hud-top" class="hud-top">
      <div class="hud-top-left">
        <img class="hud-logo" src="{esc_logo}" alt="" onerror="this.style.display='none'" />
        <div class="hud-titles">
          <div class="hud-eyebrow">
            {on_air_badge}
            <span class="hud-sep"></span><span class="hud-ch">{esc_ch_name}</span>
          </div>
          <div class="hud-title-row">
            <span id="overlay-title" class="title-pill">{esc_show_title}</span>
            <span id="track-info" class="res-pill" style="display:none"></span>
          </div>
          <div id="hud-sub" class="hud-sub"></div>
        </div>
      </div>
      <div class="hud-right">
        <button class="btn icon-only fav-btn{fav_class}" id="fav-btn" data-cmd="fav" title="Favourite">
          <svg viewBox="0 0 24 24"><path d="M20.8 4.6a5.5 5.5 0 0 0-7.8 0L12 5.7l-1-1.1a5.5 5.5 0 0 0-7.8 7.8l1 1.1L12 21l7.8-7.5 1-1.1a5.5 5.5 0 0 0 0-7.8z"/></svg>
        </button>
        <button class="btn" id="fs-exit" data-cmd="fullscreen" title="Exit fullscreen (Esc)" style="display:none">
          <svg viewBox="0 0 24 24"><path d="M8 3v3a2 2 0 0 1-2 2H3m18 0h-3a2 2 0 0 1-2-2V3m0 18v-3a2 2 0 0 1 2-2h3M3 16h3a2 2 0 0 1 2 2v3"/></svg>
          <span>Exit</span>
        </button>
        <div class="hud-clock" aria-hidden="true">
          <div><span class="t" id="clk-t"></span><span class="ap" id="clk-ap"></span></div>
          <div class="d" id="clk-d"></div>
        </div>
      </div>
    </div>

    <div class="mini-overlay">
      <div class="mini-bar">
        <div style="display:flex;gap:6px">
          <button class="btn" data-act="play" id="mini-play">Pause</button>
          <button class="btn" data-act="mute" id="mini-mute">Mute</button>
        </div>
        <button class="btn primary" data-cmd="expand">Watch</button>
      </div>
    </div>

    <div id="loading-pill" class="loading-pill">
      <img class="loader-art" src="{esc_logo}" alt="" onerror="this.style.visibility='hidden'" />
      <div class="spinner"><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i></div>
      <div class="loader-title">{esc_ch_name}</div>
      <div id="loader-msg" class="loader-msg">Connecting…</div>
    </div>
    <div id="status-banner" class="status-banner">
      <div id="status-msg"></div>
      <div class="status-actions">
        <button class="btn primary" id="retry-drm-btn" type="button">Retry DRM</button>
        <button class="btn" data-cmd="try_hls" id="try-hls-btn" type="button">Try HLS</button>
        <button class="btn" data-cmd="open_browser" type="button">Open Browser</button>
      </div>
    </div>
    <video autoplay playsinline id="player"></video>

    <div id="hud-bottom" class="hud-bottom">
     <div class="hud-panel">
      <div id="prog-row" class="prog-row">
        <span id="prog-start"></span>
        <div class="prog-track"><div id="prog-fill" class="prog-fill"></div></div>
        <span id="prog-end"></span>
      </div>

      <div class="controls-row">
        <div class="controls-left">
          <button class="btn icon-only" data-cmd="prev" title="Previous channel">
            <svg viewBox="0 0 24 24"><path d="M6 15l6-6 6 6"/></svg>
          </button>
          <button class="btn icon-only" data-cmd="next" title="Next channel">
            <svg viewBox="0 0 24 24"><path d="M6 9l6 6 6-6"/></svg>
          </button>
          <button class="btn icon-only" data-act="play" id="btn-play" title="Play / Pause">
            <svg id="play-icon" viewBox="0 0 24 24"><rect x="6" y="4" width="4" height="16" fill="currentColor" stroke="none"/><rect x="14" y="4" width="4" height="16" fill="currentColor" stroke="none"/></svg>
          </button>
          <div class="vol-wrap">
            <button class="btn icon-only" data-act="mute" id="btn-mute" title="Mute">
              <svg id="mute-icon" viewBox="0 0 24 24"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/></svg>
            </button>
            <input id="vol-slider" type="range" min="0" max="1" step="0.02" />
          </div>
        </div>

        <div class="controls-right">
          <select id="audio-select" class="audio-select" style="display:none" title="Audio Language"></select>
          <div class="quality-pill" id="quality-pill">
            <button class="q-btn" data-q="Low" type="button">Low</button>
            <button class="q-btn" data-q="Medium" type="button">Med</button>
            <button class="q-btn" data-q="High" type="button">High</button>
            <button class="q-btn" data-q="Auto" type="button">Auto</button>
          </div>
          <button class="btn" data-cmd="sleep" title="Sleep timer">
            <svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>
            <span>Sleep</span>
          </button>
          <button id="fit-btn" class="btn" data-act="fit" title="Fit / Fill">
            <svg id="fit-icon" viewBox="0 0 24 24"><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/></svg>
            <span id="fit-label">Fit</span>
          </button>
          <button class="btn icon-only" id="fs-btn" data-cmd="fullscreen" title="Fullscreen (F)">
            <svg viewBox="0 0 24 24"><path id="fs-path" d="M8 3H5a2 2 0 0 0-2 2v3m18 0V5a2 2 0 0 0-2-2h-3m0 18h3a2 2 0 0 0 2-2v-3M3 16v3a2 2 0 0 0 2 2h3"/></svg>
          </button>
        </div>
      </div>
     </div>
    </div>
  </div>
  <script>
    if (new URLSearchParams(location.search).get("frame") === "rounded") {{
      document.documentElement.classList.add("rounded");
    }}
    // Tell the app the page has painted, so it can swap its native loader for this one.
    requestAnimationFrame(() => requestAnimationFrame(() => {{
      if (window.ipc && typeof window.ipc.postMessage === "function") window.ipc.postMessage("page-ready");
      else fetch("/drm/cmd/page-ready", {{ method: "POST" }}).catch(() => {{}});
    }}));
    (() => {{
      const fav = document.getElementById("fav-btn");
      const setFavTitle = () => {{ fav.title = fav.classList.contains("on") ? "Remove favourite" : "Add favourite"; }};
      setFavTitle();
      fav.addEventListener("click", () => {{ fav.classList.toggle("on"); setFavTitle(); }});
      const FS_ENTER = "M8 3H5a2 2 0 0 0-2 2v3m18 0V5a2 2 0 0 0-2-2h-3m0 18h3a2 2 0 0 0 2-2v-3M3 16v3a2 2 0 0 0 2 2h3";
      const FS_EXIT = "M8 3v3a2 2 0 0 1-2 2H3m18 0h-3a2 2 0 0 1-2-2V3m0 18v-3a2 2 0 0 1 2-2h3M3 16h3a2 2 0 0 1 2 2v3";
      function syncFs() {{
        const fs = window.innerWidth >= screen.width - 2 && window.innerHeight >= screen.height - 2;
        document.getElementById("fs-path").setAttribute("d", fs ? FS_EXIT : FS_ENTER);
        document.getElementById("fs-btn").title = fs ? "Exit fullscreen (Esc)" : "Fullscreen (F)";
        document.getElementById("fs-exit").style.display = fs ? "inline-flex" : "none";
        if (new URLSearchParams(location.search).get("frame") === "rounded") {{
          document.documentElement.classList.toggle("rounded", !fs);
        }}
      }}
      window.addEventListener("resize", syncFs);
      syncFs();
    }})();
    (() => {{
      const pad = (n) => String(n).padStart(2, "0");
      const days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
      const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
      function tick() {{
        const d = new Date();
        const h = d.getHours();
        document.getElementById("clk-t").textContent = ((h % 12) || 12) + ":" + pad(d.getMinutes());
        document.getElementById("clk-ap").textContent = h < 12 ? "AM" : "PM";
        document.getElementById("clk-d").textContent = days[d.getDay()] + ", " + d.getDate() + " " + months[d.getMonth()];
        setTimeout(tick, (60 - d.getSeconds()) * 1000 + 50);
      }}
      tick();
    }})();
  </script>
  <script>
    (() => {{
    {audio_js}
    const wrap = document.getElementById("wrap");
    const hudTop = document.getElementById("hud-top");
    const hudBottom = document.getElementById("hud-bottom");
    const audioSel = document.getElementById("audio-select");
    const video = document.getElementById("player");
    let activeShakaPlayer = null;
    let hideTimer = null;
    let hoveringHud = false;

    (function renderHeaderMeta() {{
      const chName = "{js_ch_name}";
      const showTitle = "{js_show_title}";
      const overlayEl = document.getElementById("overlay-title");
      if (overlayEl) {{
        overlayEl.textContent = showTitle || chName;
      }}
      const startMs = {start_ms};
      const endMs = {end_ms};
      const fmt = (ms) => new Date(ms).toLocaleTimeString([], {{ hour: "numeric", minute: "2-digit" }}).toLowerCase();
      const nextTitle = "{js_next_title}";
      const subParts = [];
      if (endMs > startMs && endMs > 0) subParts.push(`${{fmt(startMs)}} – ${{fmt(endMs)}}`);
      if (nextTitle) subParts.push(`Up next: ${{nextTitle}}`);
      const subEl = document.getElementById("hud-sub");
      if (subEl) subEl.textContent = subParts.join("  ·  ");
      if (endMs > startMs && endMs > 0) {{
        document.getElementById("prog-row").style.display = "flex";
        document.getElementById("prog-start").textContent = fmt(startMs);
        document.getElementById("prog-end").textContent = fmt(endMs);
        const tickProg = () => {{
          const pct = Math.max(0, Math.min(100, ((Date.now() - startMs) / (endMs - startMs)) * 100));
          document.getElementById("prog-fill").style.width = pct.toFixed(1) + "%";
        }};
        tickProg();
        setInterval(tickProg, 15000);
      }}
      const activeQ = "{js_quality}";
      document.querySelectorAll(".q-btn").forEach((b) => {{
        if (b.getAttribute("data-q") === activeQ) b.classList.add("active");
        b.addEventListener("click", () => {{
          const q = b.getAttribute("data-q");
          sendCmd("quality:" + q.toLowerCase());
        }});
      }});
    }})();

    function sendCmd(cmd) {{
      if (window.ipc && typeof window.ipc.postMessage === "function") {{
        window.ipc.postMessage(cmd);
      }} else {{
        fetch("/drm/cmd/" + encodeURIComponent(cmd), {{ method: "POST" }}).catch(() => {{}});
      }}
    }}

    document.addEventListener("click", (e) => {{
      const cmdBtn = e.target && e.target.closest ? e.target.closest("[data-cmd]") : null;
      if (cmdBtn) {{ sendCmd(cmdBtn.getAttribute("data-cmd")); return; }}
      const actBtn = e.target && e.target.closest ? e.target.closest("[data-act]") : null;
      if (!actBtn) return;
      const act = actBtn.getAttribute("data-act");
      if (act === "play") togglePlay();
      else if (act === "mute") toggleMute();
      else if (act === "fit") toggleFit();
    }});
    const volSlider = document.getElementById("vol-slider");
    {volume_js}
    if (volSlider) {{
      volSlider.value = video.volume;
      volSlider.addEventListener("input", (e) => setVol(e.target.value));
    }}
    const retryBtn = document.getElementById("retry-drm-btn");
    if (retryBtn) retryBtn.addEventListener("click", () => window.location.reload());

    function inControlZone(e) {{
      const t = e && e.target;
      return !!(t && (hudTop.contains(t) || hudBottom.contains(t)));
    }}

    function scheduleHide() {{
      clearTimeout(hideTimer);
      if (hoveringHud || video.paused) return;
      hideTimer = setTimeout(() => {{
        if (!hoveringHud && !video.paused) {{
          wrap.classList.add("hud-hidden");
        }}
      }}, 2500);
    }}

    function showHud(e) {{
      wrap.classList.remove("hud-hidden");
      if (e && inControlZone(e)) {{
        hoveringHud = true;
      }}
      scheduleHide();
    }}

    [hudTop, hudBottom].forEach(el => {{
      el.addEventListener("mouseenter", () => {{ hoveringHud = true; clearTimeout(hideTimer); wrap.classList.remove("hud-hidden"); }});
      el.addEventListener("mouseleave", () => {{ hoveringHud = false; scheduleHide(); }});
    }});
    if (audioSel) {{
      audioSel.addEventListener("focus", () => {{ hoveringHud = true; clearTimeout(hideTimer); wrap.classList.remove("hud-hidden"); }});
      audioSel.addEventListener("blur", () => {{ hoveringHud = false; scheduleHide(); }});
      audioSel.addEventListener("change", () => {{
        const entries = audioSel._entries || [];
        const picked = entries[parseInt(audioSel.value, 10)];
        if (picked && activeShakaPlayer && typeof activeShakaPlayer.selectAudioLanguage === "function") {{
          activeShakaPlayer.selectAudioLanguage(picked.language, picked.role || "");
          refreshShakaAudio(activeShakaPlayer);
        }}
        showHud();
      }});
    }}

    function refreshShakaAudio(player) {{
      if (!audioSel || !player) return;
      const variants = typeof player.getVariantTracks === "function" ? player.getVariantTracks() : [];
      const rawList = typeof player.getAudioLanguagesAndRoles === "function"
        ? player.getAudioLanguagesAndRoles()
        : [];
      const seen = new Map();
      const labelFor = (lang, role) => {{
        const hit = variants.find((v) => v.language === lang && (((v.roles && v.roles[0]) || "") === (role || "")));
        return hit ? hit.label : "";
      }};
      rawList.forEach((item) => {{
        const lang = (item && item.language) || "";
        const role = (item && item.role) || "";
        const key = lang + "\0" + role;
        if (!seen.has(key)) {{
          seen.set(key, {{
            language: lang,
            role,
            label: (item && item.label) || labelFor(lang, role) || "",
          }});
        }}
      }});
      if (seen.size === 0) {{
        variants.forEach((v) => {{
          const lang = v.language || "";
          const role = (v.roles && v.roles[0]) || "";
          const key = lang + "\0" + role;
          if ((lang || v.label) && !seen.has(key)) {{
            seen.set(key, {{ language: lang, role, label: v.label || "" }});
          }}
        }});
      }}
      const entries = Array.from(seen.values());
      if (entries.length <= 1) {{
        audioSel._entries = [];
        audioSel.style.display = "none";
        return;
      }}
      audioSel.innerHTML = "";
      audioSel._entries = entries;
      const counts = {{}};
      entries.forEach((entry, idx) => {{
        let lbl = formatAudioName(entry.language, entry.role, entry.label);
        const k = lbl.toLowerCase();
        counts[k] = (counts[k] || 0) + 1;
        if (counts[k] > 1) lbl = lbl + " (" + counts[k] + ")";
        const opt = document.createElement("option");
        opt.value = String(idx);
        opt.textContent = "Audio: " + lbl;
        audioSel.appendChild(opt);
      }});
      const activeVar = variants.find((v) => v.active);
      if (activeVar) {{
        const activeRole = (activeVar.roles && activeVar.roles[0]) || "";
        let matchIdx = entries.findIndex((e) => e.language === activeVar.language && e.role === activeRole);
        if (matchIdx < 0) {{
          matchIdx = entries.findIndex((e) => e.language === activeVar.language);
        }}
        if (matchIdx >= 0) audioSel.value = String(matchIdx);
      }}
      audioSel.style.display = "inline-block";
    }}

    wrap.addEventListener("mousemove", (e) => {{
      hoveringHud = inControlZone(e);
      showHud(e);
    }});
    wrap.addEventListener("mousedown", (e) => showHud(e));
    let videoClickTimer = null;
    video.addEventListener("click", (e) => {{
      if (window.innerWidth <= 520) {{
        e.preventDefault();
        sendCmd("expand");
        return;
      }}
      clearTimeout(videoClickTimer);
      videoClickTimer = setTimeout(() => togglePlay(), 220);
    }});
    video.addEventListener("dblclick", () => {{
      clearTimeout(videoClickTimer);
      sendCmd("fullscreen");
    }});

    window.addEventListener("keydown", (e) => {{
      if (e.key === "Escape") {{
        sendCmd("escape");
      }} else if (e.key === "f" || e.key === "F" || e.key === "F11") {{
        e.preventDefault();
        sendCmd("fullscreen");
      }} else if (e.key === " ") {{
        e.preventDefault();
        togglePlay();
      }} else if (e.key === "m" || e.key === "M") {{
        toggleMute();
      }} else if (e.key === "+" || e.key === "=" || e.key === "-") {{
        setVol(Math.min(1, Math.max(0, video.volume + (e.key === "-" ? -0.05 : 0.05))));
        updateButtons();
        showHud();
      }} else {{
        if (e.key === "ArrowUp" || e.key === "PageUp") {{ e.preventDefault(); sendCmd("prev"); }}
        else if (e.key === "ArrowDown" || e.key === "PageDown") {{ e.preventDefault(); sendCmd("next"); }}
        else if (e.key === "Backspace") {{ e.preventDefault(); sendCmd("last"); }}
        else if (e.key.length === 1 && e.key >= "0" && e.key <= "9") {{ sendCmd("digit:" + e.key); }}
        else {{}}
      }}
    }});

    function togglePlay() {{
      if (video.paused) {{
        video.play().catch(() => {{}});
      }} else {{
        video.pause();
      }}
      updateButtons();
      showHud();
    }}

    function toggleMute() {{
      video.muted = !video.muted;
      updateButtons();
    }}

    function setVol(v) {{
      video.volume = parseFloat(v);
      if (video.volume > 0 && video.muted) video.muted = false;
      updateButtons();
    }}

    let fillMode = false;
    function toggleFit() {{
      fillMode = !fillMode;
      video.style.objectFit = fillMode ? "cover" : "contain";
      setElText("fit-label", fillMode ? "Fill" : "Fit");
      const fitIcon = document.getElementById("fit-icon");
      if (fitIcon) {{
        fitIcon.innerHTML = fillMode
          ? '<path d="M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7"/>'
          : '<rect x="3" y="5" width="18" height="14" rx="2"/><rect x="7" y="8.5" width="10" height="7" rx="1" fill="currentColor" stroke="none" opacity="0.35"/>';
      }}
    }}

    function setElText(id, text) {{
      const el = document.getElementById(id);
      if (el) el.textContent = text;
    }}

    function updateButtons() {{
      const pTxt = video.paused ? "Resume" : "Pause";
      const isMuted = video.muted || video.volume === 0;
      const mTxt = isMuted ? "Unmute" : "Mute";
      const playIcon = document.getElementById("play-icon");
      if (playIcon) {{
        playIcon.innerHTML = video.paused
          ? '<polygon points="6 4 20 12 6 20 6 4" fill="currentColor" stroke="none"/>'
          : '<rect x="6" y="4" width="4" height="16" fill="currentColor" stroke="none"/><rect x="14" y="4" width="4" height="16" fill="currentColor" stroke="none"/>';
      }}
      const muteIcon = document.getElementById("mute-icon");
      if (muteIcon) {{
        muteIcon.innerHTML = isMuted
          ? '<polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><line x1="23" y1="9" x2="17" y2="15"/><line x1="17" y1="9" x2="23" y2="15"/>'
          : '<polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/>';
      }}
      setElText("mini-play", pTxt);
      setElText("mini-mute", mTxt);
      const vs = document.getElementById("vol-slider");
      if (vs) vs.value = video.muted ? 0 : video.volume;
    }}

    function dbgPost(msg) {{
      new Image().src = "/drm/ping/" + encodeURIComponent(msg);
    }}

    function setLoading(msg) {{
      dbgPost("load:" + msg);
      const lp = document.getElementById("loading-pill");
      if (!lp) return;
      const m = document.getElementById("loader-msg");
      if (m) m.textContent = String(msg).replace(/\.\.\.$/, "…");
      lp.classList.add("show");
    }}

    function hideLoading() {{
      dbgPost("hideLoading");
      const lp = document.getElementById("loading-pill");
      if (lp) lp.classList.remove("show");
    }}

    video.addEventListener("play", () => {{
      dbgPost("ev:play");
      hideLoading();
      updateButtons();
      scheduleHide();
    }});
    video.addEventListener("playing", () => {{
      dbgPost("ev:playing:" + video.videoWidth + "x" + video.videoHeight + ":muted=" + video.muted);
      hideLoading();
    }});
    video.addEventListener("canplay", hideLoading);
    video.addEventListener("loadeddata", () => {{
      dbgPost("ev:loadeddata:" + video.videoWidth + "x" + video.videoHeight);
      hideLoading();
    }});
    video.addEventListener("error", () => {{
      const ve = video.error;
      dbgPost("ev:video_err:" + (ve ? (ve.code + ":" + ve.message) : "unknown"));
    }});
    video.addEventListener("pause", () => {{
      updateButtons();
      wrap.classList.remove("hud-hidden");
      clearTimeout(hideTimer);
    }});

    function showStatus(msg) {{
      dbgPost("status:" + msg);
      hideLoading();
      const el = document.getElementById("status-banner");
      const msgEl = document.getElementById("status-msg");
      const tryHls = document.getElementById("try-hls-btn");
      if (tryHls && !{fallback_js}) {{
        tryHls.style.display = "none";
      }}
      if (msgEl) msgEl.textContent = msg;
      if (el) el.style.display = "block";
    }}

    window.addEventListener("error", (ev) => {{
      if (ev && ev.message) {{
        showStatus("Player error: " + ev.message);
      }}
    }});
    window.addEventListener("unhandledrejection", (ev) => {{
      if (ev && ev.reason) {{
        showStatus("Playback error: " + describeErr(ev.reason));
      }}
    }});

    function describeErr(err) {{
      if (!err) return "unknown error";
      if (typeof err === "string") return err;
      const parts = [];
      if (err.code !== undefined) parts.push("Code " + err.code);
      if (Array.isArray(err.data)) {{
        if (err.data[0]) parts.push(String(err.data[0]));
        if (err.data[1]) parts.push("HTTP " + err.data[1]);
      }}
      if (err.message) parts.push(err.message);
      return parts.length ? parts.join(" | ") : String(err);
    }}

    async function tryStartPlayback() {{
      try {{
        video.muted = false;
        await Promise.race([
          video.play(),
          new Promise((_, rej) => setTimeout(() => rej(new Error("play timeout")), 2500)),
        ]);
      }} catch (_) {{
        try {{
          video.muted = true;
          await Promise.race([
            video.play(),
            new Promise((res) => setTimeout(res, 2000)),
          ]);
        }} catch (_2) {{}}
      }}
      updateButtons();
      scheduleHide();
    }}

    async function initDrmPlayer() {{
      let loadWatchdog = null;
      const clearWatchdog = () => {{
        if (loadWatchdog) {{
          clearTimeout(loadWatchdog);
          loadWatchdog = null;
        }}
      }};
      try {{
        if (!window.shaka || !shaka.Player) {{
          showStatus("Shaka Player failed to initialize.");
          return;
        }}
        if (shaka.polyfill && typeof shaka.polyfill.installAll === "function") {{
          shaka.polyfill.installAll();
        }}

        setLoading("Initializing player...");
        const player = new shaka.Player();
        await player.attach(video);

        const licenseUrl = {lic_js};
        const playUrl = "{play_url_js}";

        if (licenseUrl) {{
          setLoading("Checking Widevine DRM...");
          if (!navigator.requestMediaKeySystemAccess) {{
            showStatus("Widevine DRM EME is unavailable in this WebView. Use Open Browser below.");
            return;
          }}
          player.configure({{
            drm: {{
              servers: {{
                "com.widevine.alpha": licenseUrl,
              }},
              retryParameters: {{
                maxAttempts: 2,
                backoffFactor: 1.5,
                timeout: 12000,
              }},
              advanced: {{
                "com.widevine.alpha": {{
                  videoRobustness: "SW_SECURE_CRYPTO",
                  audioRobustness: "SW_SECURE_CRYPTO",
                }},
              }},
            }},
          }});
        }}

        player.configure({{
          manifest: {{
            retryParameters: {{
              maxAttempts: 2,
              backoffFactor: 1.5,
              timeout: 12000,
            }},
            dash: {{
              clockSyncUri: "{dashtime_js}",
            }},
          }},
          streaming: {{
            retryParameters: {{
              maxAttempts: 2,
              backoffFactor: 1.5,
              timeout: 12000,
            }},
            bufferBehind: 4,
            bufferingGoal: 8,
            rebufferingGoal: 2,
          }},
        }});

        player.addEventListener("buffering", (ev) => {{
          if (ev && ev.buffering) {{
            setLoading("Buffering stream...");
          }} else {{
            hideLoading();
          }}
        }});

        player.addEventListener("trackschanged", () => refreshShakaAudio(player));
        player.addEventListener("variantchanged", () => refreshShakaAudio(player));

        // Resolution label: from the picture actually decoded, so it can't go stale when the
        // app pins a track (that fires "variantchanged", not "adaptation").
        const showRes = () => {{
          const ti = document.getElementById("track-info");
          const h = video.videoHeight;
          if (ti && h) {{
            ti.textContent = h + "p";
            ti.style.display = "inline-block";
          }}
        }};
        video.addEventListener("resize", () => {{ showRes(); reportQuality(player); }});
        player.addEventListener("adaptation", () => {{ refreshShakaAudio(player); showRes(); }});
        player.addEventListener("variantchanged", showRes);

        player.addEventListener("error", (event) => {{
          const d = event && event.detail;
          console.error("Shaka error:", d);
          dbgPost("shaka_err:" + describeErr(d));
          if (d && (d.code === 6001 || d.code === 6007)) {{
            clearWatchdog();
            showStatus("Widevine DRM license error (" + describeErr(d) + ")");
          }} else if (d && d.severity === 2) {{
            clearWatchdog();
            showStatus("Shaka Error: " + describeErr(d));
          }}
        }});

        setLoading("Connecting stream...");
        loadWatchdog = setTimeout(() => {{
          const sb = document.getElementById("status-banner");
          if (!sb || sb.style.display !== "block") {{
            showStatus("Stream connection timed out. Retry DRM, Try HLS, or Open Browser.");
          }}
        }}, 18000);

        // Quality: start Auto at HD instead of Shaka's low default guess; High/Medium/Low pin a track.
        const wantQ = "{js_quality}".toLowerCase();
        player.configure({{ abr: {{ defaultBandwidthEstimate: 6000000 }} }});

        activeShakaPlayer = player;
        await player.load(playUrl);
        dbgPost("shaka:loaded");
        applyQuality(player, wantQ);
        reportQuality(player);
        // Key-system restrictions arrive after the licence: they show up as track changes.
        player.addEventListener("trackschanged", () => setTimeout(() => reportQuality(player), 300));
        player.addEventListener("variantchanged", () => reportQuality(player));
        player.addEventListener("adaptation", () => reportQuality(player));
        refreshShakaAudio(player);
        clearWatchdog();
        hideLoading();
        await tryStartPlayback();
      }} catch (err) {{
        clearWatchdog();
        console.error("Load failed:", err);
        dbgPost("catch_err:" + describeErr(err));
        const gone = err && Array.isArray(err.data) && err.data[1] === 404;
        showStatus({is_catchup} && gone
          ? "JioTV has no recording of this programme. Try another one."
          : "Failed to load DRM stream: " + describeErr(err));
      }}
    }}

    function reportQuality(player) {{
      try {{
        const uniq = (a) => [...new Set(a.filter(Boolean))];
        const tracks = player.getVariantTracks();
        const playable = uniq(tracks.map(t => t.height));
        const manifest = typeof player.getManifest === "function" ? player.getManifest() : null;
        const variants = (manifest && manifest.variants) || [];
        const hOf = (v) => v && v.video ? v.video.height : 0;
        const offered = variants.length ? uniq(variants.map(hOf)) : playable;
        // Blocked: listed, but never allowed by Widevine on this PC.
        const blocked = uniq(
          variants.filter(v => v.allowedByKeySystem === false).map(hOf)
        ).filter(h => !playable.includes(h));
        const active = tracks.find(t => t.active);
        // Prefer the decoded picture size; the active track can lead it during a switch.
        const shown = video.videoHeight || (active && active.height) || null;
        fetch("/drm/quality", {{
          method: "POST",
          headers: {{ "Content-Type": "application/json" }},
          body: JSON.stringify({{
            ch: "{js_ch_key}",
            offered: offered,
            blocked: blocked,
            playing: shown,
          }}),
        }}).catch(() => {{}});
      }} catch (e) {{
        dbgPost("quality_report_err:" + e);
      }}
    }}

    function applyQuality(player, q) {{
      try {{
        const all = player.getVariantTracks();
        const heights = [...new Set(all.map(t => t.height).filter(Boolean))].sort((a, b) => b - a);
        dbgPost("variants:" + heights.join(",") + " want=" + q);
        if (q === "auto") return;
        const cap = q === "medium" ? 720 : q === "low" ? 480 : 100000;
        const active = all.find(t => t.active);
        const lang = active ? active.language : null;
        const same = all.filter(t => t.height && (!lang || t.language === lang));
        const pool = same.length ? same : all.filter(t => t.height);
        if (!pool.length) return;
        const fit = pool.filter(t => t.height <= cap);
        const pick = (fit.length ? fit : pool).sort((a, b) => (b.height - a.height) || (b.bandwidth - a.bandwidth))[0];
        player.configure({{ abr: {{ enabled: false }} }});
        player.selectVariantTrack(pick, true);
        dbgPost("quality:" + q + " -> " + pick.height + "p");
      }} catch (e) {{
        dbgPost("quality_err:" + e);
      }}
    }}

    if (document.readyState === "loading") {{
      document.addEventListener("DOMContentLoaded", initDrmPlayer);
    }} else {{
      initDrmPlayer();
    }}
    }})();
  </script>
</body>
</html>
"#,
        start_ms = meta.start_ms,
        end_ms = meta.end_ms,
        is_catchup = meta.is_catchup,
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn js_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drm_and_hls_templates_include_audio_language_controls() {
        let hls_html = render_hls_player_html("Test", "http://127.0.0.1:8080/a.m3u8");
        assert!(hls_html.contains("id=\"audio-select\""));
        assert!(hls_html.contains("AUDIO_TRACKS_UPDATED"));
        assert!(hls_html.contains("formatAudioName"));
        assert!(hls_html.contains("video.volume = savedVolume();"));
        assert!(hls_html.contains("v <= 1 ? v : 0.5;"));

        let drm_html = render_drm_player_html(
            &DrmOverlayMeta {
                channel_name: "History TV18 HD".to_string(),
                quality_label: "Auto".to_string(),
                channel_key: "jio:1".to_string(),
                ..Default::default()
            },
            "http://127.0.0.1:8080/mpd",
            Some("http://127.0.0.1:8080/lic"),
            "http://127.0.0.1:8080/dashtime",
            None,
        );
        assert!(drm_html.contains("video.volume = savedVolume();"));
        assert!(drm_html.contains(">LIVE<"));
        let replay_html = render_drm_player_html(
            &DrmOverlayMeta {
                is_catchup: true,
                ..Default::default()
            },
            "http://127.0.0.1:8080/mpd",
            None,
            "http://127.0.0.1:8080/dashtime",
            None,
        );
        assert!(replay_html.contains(">CATCH-UP<") && !replay_html.contains(">LIVE<"));
        assert!(drm_html.contains("id=\"audio-select\""));
        assert!(drm_html.contains("selectAudioLanguage"));
        assert!(drm_html.contains("getAudioLanguagesAndRoles"));
        assert!(drm_html.contains("formatAudioName"));
    }
}
