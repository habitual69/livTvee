// Release builds are a GUI app: no console window (logs go to a file instead, see below).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// UI draw helpers take many layout parameters by design; splitting them into structs would
// only move the same arguments around.
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::large_enum_variant
)]

mod iptv;
mod jiotv;
#[cfg(target_os = "linux")]
mod linux_drm;
mod logos;
mod models;
mod player;
mod proxy;
mod samsung;
mod shaka_html;
mod store;
mod streaming;
mod theme;
mod ui;
mod ui_guide;
mod ui_settings;
// On Linux `linux_drm` replaces its embedded player; the page and window helpers are shared.
#[cfg_attr(target_os = "linux", allow(dead_code))]
mod webview_drm;
mod xmltv;

use crate::jiotv::JioTvClient;
use crate::models::Channel;
use crate::store::AppStore;
use crate::ui::LivTveeApp;
use reqwest::Client;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::runtime::Runtime;
use tokio::sync::RwLock;

fn main() {
    init_logging();

    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--drm-player") {
        let url = args
            .get(2)
            .cloned()
            .unwrap_or_else(|| "about:blank".to_string());
        let title = args
            .get(3)
            .cloned()
            .unwrap_or_else(|| "Live TV".to_string());
        if let Err(e) = webview_drm::run_drm_webview(&url, &title) {
            eprintln!("WebView2 DRM player error: {e}");
        }
        return;
    }

    let rt = Arc::new(Runtime::new().expect("Failed to create Tokio runtime"));
    let http = Client::builder()
        .timeout(std::time::Duration::from_secs(35))
        .connect_timeout(std::time::Duration::from_secs(8))
        .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .expect("Failed to build HTTP client");

    let store = Arc::new(AppStore::new());
    let settings = store.load_settings();
    let jiotv = Arc::new(JioTvClient::new(http.clone(), store.clone()));
    let shared_channels: Arc<RwLock<HashMap<String, Channel>>> =
        Arc::new(RwLock::new(HashMap::new()));

    let proxy = rt
        .block_on(proxy::start_proxy_server(
            settings.proxy_port,
            http.clone(),
            jiotv.clone(),
            shared_channels.clone(),
        ))
        .expect("Failed to start local proxy server");

    #[allow(unused_mut)]
    let mut native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([840.0, 560.0])
            .with_decorations(false)
            // Transparent so the app can draw its own rounded window corners.
            .with_transparent(true)
            .with_title("livTvee — Live TV (JioTV & Samsung TV+)")
            // Taskbar and Alt+Tab icon (the exe's own icon comes from build.rs).
            .with_icon(std::sync::Arc::new(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/livtvee-256.png"))
                    .unwrap_or_default(),
            )),
        ..Default::default()
    };
    // Protected channels are hosted inside the window through X11, which Wayland windows can't do.
    #[cfg(target_os = "linux")]
    if linux_drm::can_embed() {
        use winit::platform::x11::EventLoopBuilderExtX11;
        native_options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_x11();
        }));
    }

    eframe::run_native(
        "livTvee",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(LivTveeApp::new(
                cc,
                rt,
                http,
                store,
                jiotv,
                proxy,
                shared_channels,
            )))
        }),
    )
    .expect("Failed to launch eframe app");
}

/// Logs go to stderr in debug builds. Release builds have no console, so they write to
/// `<data dir>/logs/livtvee.log` (replaced each launch). `RUST_LOG` overrides the level.
fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    if cfg!(debug_assertions) {
        tracing_subscriber::fmt().with_env_filter(filter).init();
        return;
    }
    let log_file = directories::ProjectDirs::from("dev", "livtvee", "livTvee").and_then(|d| {
        let dir = d.data_local_dir().join("logs");
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::File::create(dir.join("livtvee.log")).ok()
    });
    match log_file {
        Some(file) => tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(file))
            .init(),
        None => tracing_subscriber::fmt().with_env_filter(filter).init(),
    }
}
