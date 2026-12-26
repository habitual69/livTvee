//! Protected (Widevine) channels and streaming sites inside the app window on Linux.
//!
//! The system WebView has no Widevine there, but Google Chrome, Edge and Brave ship it. This runs
//! the browser's player page in its own profile and hosts that browser window as a child of the
//! app's X11 window, over the video area. The browser does all the decryption, exactly as it
//! would in a normal window.
//!
//! A streaming site also gets the keyboard, and its fullscreen button fills the screen: this
//! module answers those two requests the way a window manager would.
//!
//! One thread per playback owns the browser process and the X11 side; the UI only sends it
//! [`Cmd`]s, so a slow browser start never blocks a frame.

use crate::webview_drm::{is_player_page, page_url};
use egui::{Context, Rect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConfigureNotifyEvent,
    ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, EventMask, InputFocus, MapState,
    NotifyDetail, PropMode, StackMode, UnmapNotifyEvent, Window, WindowClass,
    CONFIGURE_NOTIFY_EVENT, UNMAP_NOTIFY_EVENT,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// Browsers that include Widevine (plain Chromium builds usually don't).
const BROWSERS: &[&str] = &[
    "google-chrome-stable",
    "google-chrome",
    "microsoft-edge-stable",
    "microsoft-edge",
    "brave-browser",
];

const NO_BROWSER_MSG: &str =
    "This needs Google Chrome, Microsoft Edge or Brave. Install one, then try again.";
const NO_X11_MSG: &str =
    "This can't open inside livTvee on this desktop: it needs X11 or XWayland.";
const START_FAILED_MSG: &str = "The player didn't start. Try again.";
const CLOSED_MSG: &str = "The player closed. Try again.";

/// How long the browser gets to open its window.
const START_TIMEOUT: Duration = Duration::from_secs(20);
/// The page says when it has painted; show it anyway after this long.
const REVEAL_TIMEOUT: Duration = Duration::from_secs(8);

fn find_browser() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    BROWSERS.iter().find_map(|name| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(name))
            .find(|p| p.is_file())
    })
}

/// True when protected channels can play in the window: a Widevine browser and an X server
/// (XWayland counts). The app window must then be an X11 one, as Wayland can't host it.
pub fn can_embed() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) && find_browser().is_some()
}

/// A rectangle in physical pixels, relative to the app window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Geometry {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

fn to_physical(rect: Rect, pixels_per_point: f32) -> Geometry {
    let px = |v: f32| (v * pixels_per_point).round();
    let (x, y) = (px(rect.left()).max(0.0), px(rect.top()).max(0.0));
    Geometry {
        x: x as i32,
        y: y as i32,
        w: (px(rect.right()) - x).max(1.0) as u32,
        h: (px(rect.bottom()) - y).max(1.0) as u32,
    }
}

enum Cmd {
    Place(Geometry),
    Show(bool),
}

/// What the session's thread tells the UI about the page.
#[derive(Default)]
struct PageState {
    /// The browser's window is inside the app's.
    hosted: AtomicBool,
    /// Commands for the app, as the player page would send them.
    actions: Mutex<Vec<String>>,
}

struct Session {
    /// Dropping this ends the session's thread, which closes the browser.
    tx: Sender<Cmd>,
    /// Set by the thread when it ends without being asked to.
    error: Arc<Mutex<Option<String>>>,
    page: Arc<PageState>,
    geometry: Geometry,
    shown: bool,
    started: Instant,
}

/// The same interface as the WebView2 player in `webview_drm.rs`.
pub struct EmbeddedDrmWebView {
    session: Option<Session>,
    loaded_url: String,
    page_ready: bool,
    failed: Option<String>,
    /// The latest session's thread. The next one waits for it, because two browsers can't share
    /// a profile folder.
    thread: Option<JoinHandle<()>>,
}

impl EmbeddedDrmWebView {
    pub fn new() -> Self {
        Self {
            session: None,
            loaded_url: String::new(),
            page_ready: false,
            failed: None,
            thread: None,
        }
    }

    pub fn last_error(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Fullscreen requests from a streaming site. The player page sends its commands through the
    /// local proxy (`/drm/cmd`) instead.
    pub fn take_actions(&self) -> Vec<String> {
        self.session
            .as_ref()
            .and_then(|s| {
                s.page
                    .actions
                    .lock()
                    .ok()
                    .map(|mut a| std::mem::take(&mut *a))
            })
            .unwrap_or_default()
    }

    /// The page follows the window size by itself, so there is nothing to tell it.
    pub fn evaluate_script(&self, _js: &str) {}

    /// The page has painted: it can replace the app's own loader.
    pub fn mark_page_ready(&mut self) {
        self.page_ready = true;
    }

    pub fn sync(
        &mut self,
        frame: &eframe::Frame,
        target: Option<(Rect, &str)>,
        rounded: bool,
        ctx: &Context,
    ) -> Result<(), String> {
        let Some((rect, url)) =
            target.filter(|(r, url)| r.width() >= 16.0 && r.height() >= 16.0 && !url.is_empty())
        else {
            self.hide();
            return Ok(());
        };
        if let Some(e) = &self.failed {
            return Err(e.clone());
        }
        let geometry = to_physical(rect, ctx.pixels_per_point());
        if self.session.is_none() || self.loaded_url != url {
            if let Err(e) = self.start(frame, url, rounded, geometry, ctx) {
                self.failed = Some(e.clone());
                return Err(e);
            }
        }
        let Some(s) = &mut self.session else {
            return Ok(());
        };
        if let Some(e) = s.error.lock().ok().and_then(|mut g| g.take()) {
            self.session = None;
            self.failed = Some(e.clone());
            return Err(e);
        }
        if s.geometry != geometry {
            s.geometry = geometry;
            let _ = s.tx.send(Cmd::Place(geometry));
        }
        // Only the player page says when it has painted.
        let ready = self.page_ready
            || s.started.elapsed() > REVEAL_TIMEOUT
            || (!is_player_page(url) && s.page.hosted.load(Ordering::Relaxed));
        if !s.shown && ready {
            s.shown = true;
            let _ = s.tx.send(Cmd::Show(true));
        }
        // The page's button presses wait in the proxy until the next frame picks them up.
        ctx.request_repaint_after(Duration::from_millis(100));
        Ok(())
    }

    fn start(
        &mut self,
        frame: &eframe::Frame,
        url: &str,
        rounded: bool,
        geometry: Geometry,
        ctx: &Context,
    ) -> Result<(), String> {
        self.session = None;
        let browser = find_browser().ok_or(NO_BROWSER_MSG)?;
        let handle = frame.window_handle().map_err(|_| NO_X11_MSG)?;
        let parent = match handle.as_raw() {
            RawWindowHandle::Xlib(h) => h.window as Window,
            RawWindowHandle::Xcb(h) => h.window.get(),
            _ => return Err(NO_X11_MSG.to_string()),
        };
        let (tx, rx) = channel();
        let error = Arc::new(Mutex::new(None));
        let page = Arc::new(PageState::default());
        let job = Job {
            page: page.clone(),
            site: !is_player_page(url),
            shown: false,
            window: None,
            has_keyboard: false,
            parent,
            geometry,
            browser,
            url: page_url(url, rounded),
            scale: ctx.pixels_per_point(),
        };
        let previous = self.thread.take();
        let (error_out, ctx) = (error.clone(), ctx.clone());
        self.thread = Some(std::thread::spawn(move || {
            if let Some(t) = previous {
                let _ = t.join();
            }
            if let Err(e) = job.run(&rx) {
                tracing::warn!("embedded DRM player: {e}");
                if let Ok(mut g) = error_out.lock() {
                    *g = Some(e);
                }
                ctx.request_repaint();
            }
        }));
        self.session = Some(Session {
            tx,
            error,
            page,
            geometry,
            shown: false,
            started: Instant::now(),
        });
        self.loaded_url = url.to_string();
        self.page_ready = false;
        Ok(())
    }

    pub fn hide(&mut self) {
        if let Some(s) = self.session.as_mut().filter(|s| s.shown) {
            s.shown = false;
            let _ = s.tx.send(Cmd::Show(false));
        }
    }

    /// Closes the player. Also forgets an earlier failure, so the next channel tries again.
    pub fn stop(&mut self) {
        self.session = None;
        self.loaded_url.clear();
        self.page_ready = false;
        self.failed = None;
    }
}

/// Everything one playback needs, moved to its thread.
struct Job {
    page: Arc<PageState>,
    /// A streaming site, not the app's own player page.
    site: bool,
    shown: bool,
    /// The browser's window, once it's in the container.
    window: Option<Window>,
    /// The page had the keyboard when last checked.
    has_keyboard: bool,
    parent: Window,
    geometry: Geometry,
    browser: PathBuf,
    url: String,
    scale: f32,
}

impl Job {
    /// Runs until the UI drops its end of `rx` (`Ok`) or the player fails (`Err`).
    fn run(mut self, rx: &Receiver<Cmd>) -> Result<(), String> {
        // Channel changes can queue several sessions; skip those already replaced.
        if !self.drain(rx) {
            return Ok(());
        }
        let (conn, screen) = x11rb::connect(None).map_err(x11_error)?;
        let root = conn.setup().roots[screen].root;
        let container = self.create_container(&conn).map_err(x11_error)?;
        if self.shown {
            conn.map_window(container).map_err(x11_error)?;
        }

        let class = format!("livtvee-drm-{}", uuid::Uuid::new_v4().simple());
        let mut browser = self.spawn_browser(&class)?;
        let result = self.host(&conn, root, container, &class, &mut browser, rx);
        // Hide at once; the browser can take a moment to exit.
        let _ = self.take_keyboard_back(&conn, container);
        let _ = conn.unmap_window(container);
        let _ = conn.flush();
        close_browser(&mut browser);
        let _ = conn.destroy_window(container);
        let _ = self.take_keyboard_back(&conn, container);
        result
    }

    /// Gives the keyboard back to the app's window if the page had it. When the browser closes by
    /// itself, the X server can leave the keyboard with no window at all.
    fn take_keyboard_back(
        &self,
        conn: &RustConnection,
        container: Window,
    ) -> Result<(), x11rb::errors::ReplyError> {
        let focus = conn.get_input_focus()?.reply()?.focus;
        let ours = focus == container || Some(focus) == self.window;
        if ours || (self.has_keyboard && focus == x11rb::NONE) {
            conn.set_input_focus(InputFocus::PARENT, self.parent, x11rb::CURRENT_TIME)?;
        }
        conn.flush()?;
        Ok(())
    }

    /// Applies commands that are already waiting. False when the session was dropped.
    fn drain(&mut self, rx: &Receiver<Cmd>) -> bool {
        loop {
            match rx.try_recv() {
                Ok(Cmd::Place(g)) => self.geometry = g,
                Ok(Cmd::Show(s)) => self.shown = s,
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return false,
            }
        }
    }

    /// A black, still hidden window over the video area that holds the browser's window.
    fn create_container(
        &self,
        conn: &RustConnection,
    ) -> Result<Window, x11rb::errors::ReplyOrIdError> {
        let id = conn.generate_id()?;
        let g = self.geometry;
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            id,
            self.parent,
            g.x as i16,
            g.y as i16,
            g.w as u16,
            g.h as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().background_pixel(0xff00_0000),
        )?
        .check()?;
        Ok(id)
    }

    fn spawn_browser(&self, class: &str) -> Result<Child, String> {
        let profile = directories::ProjectDirs::from("dev", "livtvee", "livTvee")
            .map(|d| d.data_local_dir().join("drm-browser"))
            .ok_or(START_FAILED_MSG)?;
        forget_service_workers(&profile);
        let mut cmd = Command::new(&self.browser);
        cmd.arg(format!("--user-data-dir={}", profile.display()))
            .arg(format!("--app={}", self.url))
            .arg(format!("--class={class}"))
            .arg(format!("--force-device-scale-factor={}", self.scale))
            .arg(format!(
                "--window-size={},{}",
                self.geometry.w, self.geometry.h
            ))
            .args([
                "--ozone-platform=x11",
                "--autoplay-policy=no-user-gesture-required",
                "--no-first-run",
                "--no-default-browser-check",
                "--hide-crash-restore-bubble",
                "--password-store=basic",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: prctl is async-signal-safe and touches only the new process. It makes the
        // browser close with the app even if the app crashes.
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        cmd.spawn().map_err(|e| {
            tracing::warn!("could not start {}: {e}", self.browser.display());
            START_FAILED_MSG.to_string()
        })
    }

    fn host(
        &mut self,
        conn: &RustConnection,
        root: Window,
        container: Window,
        class: &str,
        browser: &mut Child,
        rx: &Receiver<Cmd>,
    ) -> Result<(), String> {
        let started = Instant::now();
        let wm_state = if self.site {
            Some(self.watch_site(conn, root).map_err(x11_error)?)
        } else {
            None
        };
        let mut window: Option<Window> = None;
        let mut origin = None;
        loop {
            // Look often until the window exists, to take it before it shows up on the desktop.
            let wait = Duration::from_millis(if window.is_none() { 10 } else { 100 });
            match rx.recv_timeout(wait) {
                Ok(Cmd::Place(g)) => {
                    self.geometry = g;
                    place(conn, container, g).map_err(x11_error)?;
                    if let Some(w) = window {
                        place(conn, w, Geometry { x: 0, y: 0, ..g }).map_err(x11_error)?;
                    }
                }
                Ok(Cmd::Show(true)) => {
                    let above = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
                    conn.configure_window(container, &above)
                        .map_err(x11_error)?;
                    conn.map_window(container).map_err(x11_error)?;
                    self.shown = true;
                    self.focus_if_app_active(conn, window).map_err(x11_error)?;
                }
                Ok(Cmd::Show(false)) => {
                    // The X server hands the keyboard back to the app's window.
                    self.shown = false;
                    conn.unmap_window(container).map_err(x11_error)?;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            conn.flush().map_err(x11_error)?;

            if !matches!(browser.try_wait(), Ok(None)) {
                return Err(match window {
                    Some(_) => CLOSED_MSG.to_string(),
                    None => START_FAILED_MSG.to_string(),
                });
            }
            let Some(w) = window else {
                if let Some(w) = find_window(conn, root, class, 3) {
                    adopt(conn, root, container, w, self.geometry).map_err(x11_error)?;
                    window = Some(w);
                    self.window = window;
                    self.focus_if_app_active(conn, window).map_err(x11_error)?;
                    self.page.hosted.store(true, Ordering::Relaxed);
                } else if started.elapsed() > START_TIMEOUT {
                    return Err(START_FAILED_MSG.to_string());
                }
                continue;
            };
            while let Some(event) = conn.poll_for_event().map_err(x11_error)? {
                if let Some(atoms) = &wm_state {
                    self.on_event(conn, w, atoms, &event).map_err(x11_error)?;
                }
            }
            if self.site {
                let focus = conn
                    .get_input_focus()
                    .map_err(x11_error)?
                    .reply()
                    .map_err(x11_error)?
                    .focus;
                self.has_keyboard = focus == w || focus == container;
            }
            // The browser isn't told when the app window moves, and would open its menus in the
            // old place: tell it, the way a window manager does.
            let at = conn
                .translate_coordinates(container, root, 0, 0)
                .map_err(x11_error)?
                .reply()
                .map_err(x11_error)?;
            let now = (at.dst_x, at.dst_y, self.geometry);
            if origin != Some(now) {
                origin = Some(now);
                let event = ConfigureNotifyEvent {
                    response_type: CONFIGURE_NOTIFY_EVENT,
                    sequence: 0,
                    event: w,
                    window: w,
                    above_sibling: x11rb::NONE,
                    x: at.dst_x,
                    y: at.dst_y,
                    width: self.geometry.w as u16,
                    height: self.geometry.h as u16,
                    border_width: 0,
                    override_redirect: false,
                };
                conn.send_event(false, w, EventMask::STRUCTURE_NOTIFY, event)
                    .map_err(x11_error)?;
                conn.flush().map_err(x11_error)?;
            }
        }
    }
}

/// The atoms a window uses to ask for fullscreen.
struct WmState {
    state: u32,
    fullscreen: u32,
}

impl Job {
    /// Asks the X server for the events a streaming site needs: the app window getting the
    /// keyboard, and requests to the window manager.
    fn watch_site(
        &self,
        conn: &RustConnection,
        root: Window,
    ) -> Result<WmState, x11rb::errors::ReplyError> {
        let on = |mask| ChangeWindowAttributesAux::new().event_mask(mask);
        conn.change_window_attributes(self.parent, &on(EventMask::FOCUS_CHANGE))?;
        conn.change_window_attributes(root, &on(EventMask::SUBSTRUCTURE_NOTIFY))?;
        Ok(WmState {
            state: conn.intern_atom(false, b"_NET_WM_STATE")?.reply()?.atom,
            fullscreen: conn
                .intern_atom(false, b"_NET_WM_STATE_FULLSCREEN")?
                .reply()?
                .atom,
        })
    }

    /// Gives the keyboard to a visible site when the app window has it. Never takes it from
    /// another application.
    fn focus_if_app_active(
        &self,
        conn: &RustConnection,
        window: Option<Window>,
    ) -> Result<(), x11rb::errors::ReplyError> {
        let Some(window) = window.filter(|_| self.site && self.shown) else {
            return Ok(());
        };
        if conn.get_input_focus()?.reply()?.focus == self.parent {
            conn.set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)?;
            conn.flush()?;
        }
        Ok(())
    }

    fn on_event(
        &self,
        conn: &RustConnection,
        window: Window,
        atoms: &WmState,
        event: &Event,
    ) -> Result<(), x11rb::errors::ReplyError> {
        match event {
            // The desktop gives the keyboard to the app's window when the user comes back to it.
            Event::FocusIn(e) if e.event == self.parent && e.detail != NotifyDetail::POINTER => {
                self.focus_if_app_active(conn, Some(window))
            }
            Event::ClientMessage(e) if e.window == window && e.type_ == atoms.state => {
                let Some(on) = fullscreen_request(e, atoms.fullscreen) else {
                    return Ok(());
                };
                // Confirm it, or the browser won't know that it worked.
                let state: &[u32] = if on { &[atoms.fullscreen] } else { &[] };
                conn.change_property32(
                    PropMode::REPLACE,
                    window,
                    atoms.state,
                    AtomEnum::ATOM,
                    state,
                )?;
                // It may have resized itself to the whole screen: put it back.
                place(
                    conn,
                    window,
                    Geometry {
                        x: 0,
                        y: 0,
                        ..self.geometry
                    },
                )?;
                conn.flush()?;
                if let Ok(mut a) = self.page.actions.lock() {
                    a.push(if on { "fullscreen-on" } else { "unfullscreen" }.to_string());
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

/// Whether a `_NET_WM_STATE` message turns fullscreen on or off; `None` if it's about something
/// else.
fn fullscreen_request(e: &ClientMessageEvent, fullscreen: u32) -> Option<bool> {
    let [action, first, second, ..] = e.data.as_data32();
    (first == fullscreen || second == fullscreen).then_some(action != 0)
}

/// Whether a running browser has this profile open. Its lock is a link to "host-pid", which stays
/// behind when the browser is killed.
fn profile_in_use(profile: &Path) -> bool {
    let Ok(lock) = std::fs::read_link(profile.join("SingletonLock")) else {
        return false;
    };
    let lock = lock.to_string_lossy();
    let Some(pid) = lock.rsplit('-').next().and_then(|p| p.parse::<u32>().ok()) else {
        return true;
    };
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .is_ok_and(|cmd| String::from_utf8_lossy(&cmd).contains(&*profile.to_string_lossy()))
}

/// Removes the service workers that sites left in the profile. SonyLIV's makes its next first
/// page load hang on a blank page. They hold no sign-ins, and a site installs its own again.
fn forget_service_workers(profile: &Path) {
    if !profile_in_use(profile) {
        let _ = std::fs::remove_dir_all(profile.join("Default/Service Worker"));
    }
}

fn x11_error(e: impl std::fmt::Display) -> String {
    tracing::warn!("X11: {e}");
    CLOSED_MSG.to_string()
}

fn place(
    conn: &RustConnection,
    window: Window,
    g: Geometry,
) -> Result<(), x11rb::errors::ConnectionError> {
    let aux = ConfigureWindowAux::new()
        .x(g.x)
        .y(g.y)
        .width(g.w)
        .height(g.h);
    conn.configure_window(window, &aux)?;
    Ok(())
}

/// True when a WM_CLASS value ("instance\0class\0") names `class`.
fn wm_class_matches(value: &[u8], class: &str) -> bool {
    value.split(|b| *b == 0).any(|p| p == class.as_bytes())
}

/// The browser's main window: the class is unique to this launch, and the size check skips its
/// tiny helper windows. Windows that vanish while we look are ignored.
fn find_window(conn: &RustConnection, from: Window, class: &str, depth: u8) -> Option<Window> {
    let children = conn.query_tree(from).ok()?.reply().ok()?.children;
    for w in children {
        let named = conn
            .get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
            .ok()?
            .reply()
            .is_ok_and(|p| wm_class_matches(&p.value, class));
        if named {
            let big = conn
                .get_geometry(w)
                .ok()?
                .reply()
                .is_ok_and(|g| g.width > 100 && g.height > 100);
            if big {
                return Some(w);
            }
        } else if depth > 1 {
            if let Some(found) = find_window(conn, w, class, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Moves the browser's window into `container`, filling it.
fn adopt(
    conn: &RustConnection,
    root: Window,
    container: Window,
    window: Window,
    g: Geometry,
) -> Result<(), x11rb::errors::ReplyError> {
    let state = conn.get_window_attributes(window)?.reply()?.map_state;
    if state != MapState::UNMAPPED {
        // Already on the desktop: withdraw it (ICCCM 4.1.4) so the window manager lets go.
        conn.unmap_window(window)?;
        let event = UnmapNotifyEvent {
            response_type: UNMAP_NOTIFY_EVENT,
            sequence: 0,
            event: root,
            window,
            from_configure: false,
        };
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        conn.send_event(false, root, mask, event)?;
        conn.flush()?;
        std::thread::sleep(Duration::from_millis(150));
    }
    conn.reparent_window(window, container, 0, 0)?.check()?;
    place(conn, window, Geometry { x: 0, y: 0, ..g })?;
    conn.map_window(window)?.check()?;
    Ok(())
}

/// Asks the browser to exit, so it saves its profile cleanly, and insists after a few seconds.
fn close_browser(browser: &mut Child) {
    // SAFETY: the child hasn't been waited for yet, so its process ID is still ours.
    if matches!(browser.try_wait(), Ok(None)) {
        unsafe { libc::kill(browser.id() as libc::pid_t, libc::SIGTERM) };
    }
    let asked = Instant::now();
    while matches!(browser.try_wait(), Ok(None)) {
        if asked.elapsed() > Duration::from_secs(3) {
            let _ = browser.kill();
            let _ = browser.wait();
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wm_class_needs_an_exact_part() {
        assert!(wm_class_matches(
            b"127.0.0.1__drm\0livtvee-drm-ab\0",
            "livtvee-drm-ab"
        ));
        assert!(!wm_class_matches(
            b"livtvee\0livtvee-drm-abc\0",
            "livtvee-drm-ab"
        ));
        assert!(!wm_class_matches(b"", "livtvee-drm-ab"));
    }

    #[test]
    fn fullscreen_requests_are_recognised() {
        let msg = |data: [u32; 5]| ClientMessageEvent::new(32, 1, 2_u32, data);
        assert_eq!(fullscreen_request(&msg([1, 7, 0, 1, 0]), 7), Some(true));
        assert_eq!(fullscreen_request(&msg([0, 0, 7, 1, 0]), 7), Some(false));
        assert_eq!(fullscreen_request(&msg([1, 8, 9, 1, 0]), 7), None);
    }

    #[test]
    fn service_workers_go_but_sign_ins_stay() {
        let dir = std::env::temp_dir().join(format!("livtvee-sw-{}", uuid::Uuid::new_v4()));
        let workers = dir.join("Default/Service Worker/ScriptCache");
        std::fs::create_dir_all(&workers).unwrap();
        std::fs::write(dir.join("Default/Cookies"), "x").unwrap();
        // In use by a running program that names the profile: leave everything alone.
        let mut user = Command::new("sh")
            .args(["-c", "read _", &dir.to_string_lossy()])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let lock = dir.join("SingletonLock");
        std::os::unix::fs::symlink(format!("my-host-{}", user.id()), &lock).unwrap();
        forget_service_workers(&dir);
        assert!(workers.exists());
        // The lock of a browser that is gone doesn't count.
        user.kill().unwrap();
        user.wait().unwrap();
        forget_service_workers(&dir);
        assert!(!dir.join("Default/Service Worker").exists());
        assert!(dir.join("Default/Cookies").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn geometry_scales_and_never_collapses() {
        let r = Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(100.0, 50.0));
        let g = to_physical(r, 1.5);
        assert_eq!((g.x, g.y, g.w, g.h), (15, 30, 150, 75));
        let off = Rect::from_min_size(egui::pos2(-50.0, 0.0), egui::vec2(10.0, 0.0));
        let g = to_physical(off, 1.0);
        assert_eq!((g.x, g.y, g.w, g.h), (0, 0, 1, 1));
    }
}
