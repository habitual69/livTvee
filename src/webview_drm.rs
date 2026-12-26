use directories::ProjectDirs;
use egui::{Context, Rect};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::dpi::{LogicalPosition as WryLogicalPos, LogicalSize as WryLogicalSize, Position, Size};
use wry::{Rect as WryRect, WebContext, WebView, WebViewBuilder};

pub struct EmbeddedDrmWebView {
    web_context: Option<WebContext>,
    webview: Option<WebView>,
    loaded_url: String,
    last_bounds: Option<Rect>,
    visible: bool,
    failed: Option<String>,
    ipc_queue: Arc<Mutex<Vec<String>>>,
    /// Set by the page ("page-ready") once it has painted; until then the window stays hidden
    /// so the app's own (identical) loader shows instead of a blank browser surface.
    page_ready: Arc<std::sync::atomic::AtomicBool>,
    loading_since: Option<std::time::Instant>,
    clip_children_applied: bool,
    /// Rounded-frame mode last pushed to the page, and when (re-sent periodically in case a
    /// push landed while the page was still loading).
    rounded_applied: Option<bool>,
    /// (width px, height px, radius px) of the rounded clip last applied to the WebView window.
    region_key: Option<(i32, i32, i32)>,
    rounded_pushed_at: Option<std::time::Instant>,
}

/// The URL actually loaded: the page starts in rounded-frame mode when embedded in the player page.
pub(crate) fn page_url(url: &str, rounded: bool) -> String {
    if !rounded {
        return url.to_string();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}frame=rounded")
}

/// True for the app's own player page, false for a streaming site.
pub(crate) fn is_player_page(url: &str) -> bool {
    url.starts_with("http://127.0.0.1:")
}

/// Runs in every page. A streaming site's fullscreen button only fills the web view, so tell the
/// app to fill the screen too. The player page has its own fullscreen command.
const SITE_FULLSCREEN_JS: &str = "if(location.hostname!=='127.0.0.1')\
document.addEventListener('fullscreenchange',function(){\
window.ipc.postMessage(document.fullscreenElement?'fullscreen-on':'unfullscreen');});";

/// Whether a page may send the app this command: the player page any, a site only fullscreen.
fn ipc_allowed(page: &str, command: &str) -> bool {
    is_player_page(page) || matches!(command, "fullscreen-on" | "unfullscreen")
}

impl Default for EmbeddedDrmWebView {
    fn default() -> Self {
        Self::new()
    }
}

fn webview_data_dir() -> PathBuf {
    let dir = ProjectDirs::from("dev", "livtvee", "livTvee")
        .map(|d| d.data_local_dir().join("webview2"))
        .unwrap_or_else(|| PathBuf::from(".livtvee/webview2"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(windows)]
fn ensure_parent_clip_children(frame: &eframe::Frame) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_CLIPCHILDREN,
    };

    let Ok(wh) = frame.window_handle() else {
        return;
    };
    if let RawWindowHandle::Win32(h) = wh.as_raw() {
        let hwnd = h.hwnd.get() as HWND;
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            if style != 0 && (style & WS_CLIPCHILDREN as i32) == 0 {
                SetWindowLongW(hwnd, GWL_STYLE, style | WS_CLIPCHILDREN as i32);
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

#[cfg(not(windows))]
fn ensure_parent_clip_children(_frame: &eframe::Frame) {}

/// Window frame setup. With `acrylic`, ask Windows 11 (22H2+) for the frosted "acrylic"
/// backdrop behind the transparent window and let Windows round the corners (the backdrop is
/// clipped to the system rounding). Returns whether acrylic is active; when it isn't, the app
/// draws its own rounded corners on an opaque canvas and Windows' rounding and border are off.
#[cfg(windows)]
pub fn apply_window_frame_style(frame: &eframe::Frame, acrylic: bool) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DWMWCP_ROUND,
    };

    let Ok(wh) = frame.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(h) = wh.as_raw() else {
        return false;
    };
    let hwnd = h.hwnd.get() as HWND;
    let set = |attr: i32, value: u32| unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attr as u32,
            &value as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        )
    };

    // Dark title-bar/backdrop tint.
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
    // DWMWA_COLOR_NONE: no system border.
    set(DWMWA_BORDER_COLOR, 0xFFFF_FFFE);

    let mut acrylic_on = false;
    if acrylic {
        // DWMSBT_TRANSIENTWINDOW (3) = acrylic. Fails (non-zero HRESULT) before Windows 11 22H2.
        // The transparent window shows it without extending the frame (extending it made
        // Windows draw its own caption buttons over the app's title bar).
        if set(DWMWA_SYSTEMBACKDROP_TYPE, 3) == 0 {
            acrylic_on = true;
        }
    } else {
        // DWMSBT_NONE: no system backdrop (the app paints an opaque canvas).
        set(DWMWA_SYSTEMBACKDROP_TYPE, 1);
    }
    set(
        DWMWA_WINDOW_CORNER_PREFERENCE,
        if acrylic_on {
            DWMWCP_ROUND as u32
        } else {
            DWMWCP_DONOTROUND as u32
        },
    );
    acrylic_on
}

#[cfg(not(windows))]
pub fn apply_window_frame_style(_frame: &eframe::Frame, _acrylic: bool) -> bool {
    false
}

/// Clip the embedded WebView's window to a rounded rectangle (`radius_px` 0 = square), so the
/// player keeps rounded corners over the app's translucent glass background.
#[cfg(windows)]
fn apply_round_region(frame: &eframe::Frame, width_px: i32, height_px: i32, radius_px: i32) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowExW;

    let Ok(wh) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(h) = wh.as_raw() else {
        return;
    };
    let parent = h.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    let class: Vec<u16> = "WRY_WEBVIEW"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: parent is this app's live window; class is NUL-terminated. The region handle is
    // owned by the system after a successful SetWindowRgn.
    unsafe {
        let child = FindWindowExW(
            parent,
            std::ptr::null_mut(),
            class.as_ptr(),
            std::ptr::null(),
        );
        if child.is_null() {
            return;
        }
        if radius_px <= 0 {
            SetWindowRgn(child, std::ptr::null_mut(), 1);
        } else {
            let d = radius_px * 2;
            let rgn = CreateRoundRectRgn(0, 0, width_px + 1, height_px + 1, d, d);
            if !rgn.is_null() {
                SetWindowRgn(child, rgn, 1);
            }
        }
    }
}

#[cfg(not(windows))]
fn apply_round_region(_frame: &eframe::Frame, _w: i32, _h: i32, _r: i32) {}

fn to_wry_rect(r: Rect) -> WryRect {
    WryRect {
        position: Position::Logical(WryLogicalPos::new(
            r.left().max(0.0).round() as f64,
            r.top().max(0.0).round() as f64,
        )),
        size: Size::Logical(WryLogicalSize::new(
            r.width().max(1.0).round() as f64,
            r.height().max(1.0).round() as f64,
        )),
    }
}

impl EmbeddedDrmWebView {
    pub fn new() -> Self {
        Self {
            web_context: None,
            webview: None,
            loaded_url: String::new(),
            last_bounds: None,
            visible: false,
            failed: None,
            ipc_queue: Arc::new(Mutex::new(Vec::new())),
            clip_children_applied: false,
            rounded_applied: None,
            region_key: None,
            page_ready: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            loading_since: None,
            rounded_pushed_at: None,
        }
    }

    pub fn last_error(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    pub fn take_actions(&self) -> Vec<String> {
        if let Ok(mut q) = self.ipc_queue.lock() {
            std::mem::take(&mut *q)
        } else {
            Vec::new()
        }
    }

    pub fn evaluate_script(&self, js: &str) {
        if let Some(wv) = &self.webview {
            let _ = wv.evaluate_script(js);
        }
    }

    pub fn sync(
        &mut self,
        frame: &eframe::Frame,
        target: Option<(Rect, &str)>,
        rounded: bool,
        ctx: &Context,
    ) -> Result<(), String> {
        match target {
            Some((rect, url))
                if rect.width() >= 16.0 && rect.height() >= 16.0 && !url.is_empty() =>
            {
                if self.failed.is_some() {
                    return Err(self.failed.clone().unwrap_or_default());
                }
                if !self.clip_children_applied {
                    ensure_parent_clip_children(frame);
                    self.clip_children_applied = true;
                }
                let wry_bounds = to_wry_rect(rect);
                if self.webview.is_none() && !cfg!(windows) {
                    // Only WebView2 has Widevine; WebKit on macOS and Linux can't play these
                    // channels (and on Linux a child WebView needs GTK, which eframe doesn't start).
                    let msg = "Protected (DRM) channels play only on Windows.".to_string();
                    self.failed = Some(msg.clone());
                    return Err(msg);
                }
                if self.webview.is_none() {
                    if self.web_context.is_none() {
                        self.web_context = Some(WebContext::new(Some(webview_data_dir())));
                    }
                    let q_ref = self.ipc_queue.clone();
                    let ready_ref = self.page_ready.clone();
                    self.page_ready
                        .store(false, std::sync::atomic::Ordering::SeqCst);
                    self.loading_since = Some(std::time::Instant::now());
                    let ctx_ref = ctx.clone();
                    let builder = if let Some(wc) = self.web_context.as_mut() {
                        WebViewBuilder::with_web_context(wc)
                    } else {
                        WebViewBuilder::new()
                    };
                    let wv = builder
                        .with_url(page_url(url, rounded))
                        .with_autoplay(true)
                        .with_background_color((0, 0, 0, 255))
                        .with_bounds(wry_bounds)
                        .with_initialization_script(SITE_FULLSCREEN_JS)
                        .with_ipc_handler(move |req| {
                            if !ipc_allowed(&req.uri().to_string(), req.body()) {
                                return;
                            }
                            if req.body() == "page-ready" {
                                ready_ref.store(true, std::sync::atomic::Ordering::SeqCst);
                                ctx_ref.request_repaint();
                                return;
                            }
                            if let Ok(mut q) = q_ref.lock() {
                                q.push(req.body().clone());
                            }
                            ctx_ref.request_repaint();
                        })
                        .build_as_child(frame)
                        .map_err(|e| {
                            let msg = format!("Embedded WebView2 unavailable: {e}");
                            self.failed = Some(msg.clone());
                            msg
                        })?;
                    let _ = wv.set_visible(false);
                    self.webview = Some(wv);
                    self.region_key = None;
                    self.loaded_url = url.to_string();
                    self.rounded_applied = Some(rounded);
                    self.rounded_pushed_at = Some(std::time::Instant::now());
                    self.last_bounds = Some(rect);
                    self.visible = false;
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                } else if let Some(wv) = &self.webview {
                    // `loaded_url` stores the base URL, so toggling the frame mode never reloads the stream.
                    if self.loaded_url != url {
                        // New stream: hide until the new page has painted.
                        self.page_ready
                            .store(false, std::sync::atomic::Ordering::SeqCst);
                        self.loading_since = Some(std::time::Instant::now());
                        let _ = wv.set_visible(false);
                        self.visible = false;
                        let _ = wv.load_url(&page_url(url, rounded));
                        self.loaded_url = url.to_string();
                        self.rounded_applied = Some(rounded);
                        self.rounded_pushed_at = Some(std::time::Instant::now());
                    }
                    let stale = self
                        .rounded_pushed_at
                        .map(|t| t.elapsed().as_secs_f32() > 1.0)
                        .unwrap_or(true);
                    if self.rounded_applied != Some(rounded) || stale {
                        let _ = wv.evaluate_script(&format!(
                            "document.documentElement.classList.toggle('rounded', {rounded});"
                        ));
                        self.rounded_applied = Some(rounded);
                        self.rounded_pushed_at = Some(std::time::Instant::now());
                    }
                    let bounds_changed = self
                        .last_bounds
                        .map(|prev| {
                            (prev.min.x.round() - rect.min.x.round()).abs() > 0.5
                                || (prev.min.y.round() - rect.min.y.round()).abs() > 0.5
                                || (prev.width().round() - rect.width().round()).abs() > 0.5
                                || (prev.height().round() - rect.height().round()).abs() > 0.5
                        })
                        .unwrap_or(true);
                    if bounds_changed {
                        let _ = wv.set_bounds(wry_bounds);
                        self.last_bounds = Some(rect);
                    }
                    // Reveal once the page has painted (or after 6 s, in case it never says so).
                    // Streaming sites never do.
                    let reveal_after = if is_player_page(url) { 6.0 } else { 1.5 };
                    let ready = self.page_ready.load(std::sync::atomic::Ordering::SeqCst)
                        || self
                            .loading_since
                            .is_none_or(|t| t.elapsed().as_secs_f32() > reveal_after);
                    if !self.visible {
                        if ready {
                            let _ = wv.set_visible(true);
                            self.visible = true;
                            self.loading_since = None;
                        } else {
                            ctx.request_repaint_after(std::time::Duration::from_millis(100));
                        }
                    }
                }
                Ok(())
            }
            _ => {
                self.hide();
                return Ok(());
            }
        }
        .map(|()| {
            // Keep the window's rounded clip in step with its size and frame mode.
            if let Some((rect, _)) = target {
                let ppp = ctx.pixels_per_point();
                let (w, h) = (
                    (rect.width() * ppp).round() as i32,
                    (rect.height() * ppp).round() as i32,
                );
                let r = if rounded {
                    (crate::theme::R_L * ppp).round() as i32
                } else {
                    0
                };
                if self.region_key != Some((w, h, r)) {
                    apply_round_region(frame, w, h, r);
                    self.region_key = Some((w, h, r));
                }
            }
        })
    }

    pub fn hide(&mut self) {
        if self.visible {
            if let Some(wv) = &self.webview {
                let _ = wv.set_visible(false);
            }
            self.visible = false;
        }
    }

    pub fn stop(&mut self) {
        self.hide();
        if let Some(wv) = &self.webview {
            let _ = wv.evaluate_script(
                "try{document.querySelectorAll('video').forEach(v=>{v.pause();v.removeAttribute('src');v.load();});}catch(e){}",
            );
            if self.loaded_url != "about:blank" {
                let _ = wv.load_url("about:blank");
            }
        }
        self.loaded_url = "about:blank".to_string();
    }
}

pub fn run_drm_webview(url: &str, title: &str) -> Result<(), String> {
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(format!("{title} - livTvee (Widevine DRM)"))
        .with_inner_size(LogicalSize::new(1120.0, 660.0))
        .build(&event_loop)
        .map_err(|e| format!("Failed to create DRM window: {e}"))?;

    let mut web_ctx = WebContext::new(Some(webview_data_dir()));
    let _webview = WebViewBuilder::with_web_context(&mut web_ctx)
        .with_url(url)
        .with_autoplay(true)
        .build(&window)
        .map_err(|e| format!("Failed to create WebView2: {e}"))?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{ipc_allowed, page_url};

    #[test]
    fn sites_can_only_ask_for_fullscreen() {
        assert!(ipc_allowed("http://127.0.0.1:4000/drm/player?id=1", "stop"));
        assert!(ipc_allowed("https://www.sonyliv.com/", "unfullscreen"));
        assert!(!ipc_allowed("https://www.sonyliv.com/", "stop"));
        assert!(!ipc_allowed("http://127.0.0.1.example.com/", "stop"));
    }

    #[test]
    fn page_url_adds_rounded_flag_only_when_embedded_rounded() {
        assert_eq!(
            page_url("http://127.0.0.1:1/drm/player?provider=jio&id=1", true),
            "http://127.0.0.1:1/drm/player?provider=jio&id=1&frame=rounded"
        );
        assert_eq!(page_url("http://h/p", true), "http://h/p?frame=rounded");
        assert_eq!(page_url("http://h/p?x=1", false), "http://h/p?x=1");
    }
}
