use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::HeapRb;
use std::collections::VecDeque;
use std::io::Read;
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Frames are delivered letterboxed into a 16:9 canvas.
pub const VIDEO_ASPECT: f32 = 16.0 / 9.0;

/// Size of the decoded frames for a quality setting. High/Auto keep full HD instead of
/// shrinking 1080p streams to 720p.
pub fn output_size_for(q: crate::models::Quality) -> (usize, usize) {
    use crate::models::Quality;
    match q {
        Quality::High | Quality::Auto => (1920, 1080),
        Quality::Medium => (1280, 720),
        Quality::Low => (854, 480),
    }
}
const DEFAULT_AUDIO_RATE: u32 = 48_000;
const DEFAULT_AUDIO_CHANNELS: usize = 2;
const VIDEO_FPS: f64 = 30.0;
const VIDEO_QUEUE_CAP: usize = 30;
const AUDIO_RB_SECS: usize = 3;
const AUDIO_PREBUFFER_MS: usize = 220;
const AUDIO_REBUFFER_MS: usize = 180;
const FADE_FRAMES: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerStatus {
    Idle,
    Buffering(String),
    Playing,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTrack {
    /// Zero-based FFmpeg audio stream index (`0:a:{audio_index}`).
    pub audio_index: usize,
    /// ISO language code if present (e.g. `"hin"`, `"eng"`), else `"und"`.
    pub language: String,
    /// Human-readable label for the UI selector (e.g. `"Hindi"`, `"English"`).
    pub label: String,
    pub is_default: bool,
}

struct SharedFrame {
    image: ColorImage,
    seq: u64,
}

struct VideoQueueState {
    frame_bytes: usize,
    frames: VecDeque<(u64, Vec<u8>)>,
    free_bufs: Vec<Vec<u8>>,
    eof: bool,
    err: Option<String>,
}

impl VideoQueueState {
    fn new(frame_bytes: usize) -> Self {
        Self {
            frame_bytes,
            frames: VecDeque::with_capacity(VIDEO_QUEUE_CAP),
            free_bufs: Vec::with_capacity(VIDEO_QUEUE_CAP),
            eof: false,
            err: None,
        }
    }

    fn take_buf(&mut self) -> Vec<u8> {
        self.free_bufs
            .pop()
            .unwrap_or_else(|| vec![0u8; self.frame_bytes])
    }

    fn recycle_buf(&mut self, mut buf: Vec<u8>) {
        if self.free_bufs.len() < VIDEO_QUEUE_CAP + 4 {
            buf.resize(self.frame_bytes, 0);
            self.free_bufs.push(buf);
        }
    }
}

pub struct NativePlayer {
    /// Decoded frame size; set from the quality setting before playback starts.
    output_size: (usize, usize),
    child: Option<Child>,
    drm_child: Option<Child>,
    stop_flag: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    rebuffering: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    latest_frame: Arc<Mutex<Option<SharedFrame>>>,
    status: Arc<Mutex<PlayerStatus>>,
    texture: Option<TextureHandle>,
    last_uploaded_seq: u64,
    /// A tiny, heavily blurred copy of the current frame: stretched over a region it gives real
    /// frosted glass over the video (and the ambient glow around the player).
    blur_texture: Option<TextureHandle>,
    last_blur_at: std::time::Instant,
    _audio_stream: Option<cpal::Stream>,
    audio_tracks: Arc<Mutex<Vec<AudioTrack>>>,
    selected_audio_index: usize,
    pub current_title: String,
    pub current_url: String,
    pub is_drm_external: bool,
    /// Some = the input is a direct (non-HLS) stream opened by ffmpeg itself, with these
    /// request headers ("Name: value\r\n" lines, possibly empty). None = proxied HLS.
    direct_headers: Option<String>,
}

impl NativePlayer {
    pub fn new() -> Self {
        Self {
            output_size: (1920, 1080),
            child: None,
            drm_child: None,
            stop_flag: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            muted: Arc::new(AtomicBool::new(false)),
            rebuffering: Arc::new(AtomicBool::new(false)),
            volume_bits: Arc::new(AtomicU32::new(crate::models::DEFAULT_VOLUME.to_bits())),
            latest_frame: Arc::new(Mutex::new(None)),
            status: Arc::new(Mutex::new(PlayerStatus::Idle)),
            texture: None,
            blur_texture: None,
            last_blur_at: std::time::Instant::now(),
            last_uploaded_seq: 0,
            _audio_stream: None,
            audio_tracks: Arc::new(Mutex::new(Vec::new())),
            selected_audio_index: 0,
            current_title: String::new(),
            current_url: String::new(),
            is_drm_external: false,
            direct_headers: None,
        }
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    pub fn set_volume(&self, v: f32) {
        self.volume_bits
            .store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn set_muted(&self, m: bool) {
        self.muted.store(m, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn is_rebuffering(&self) -> bool {
        self.rebuffering.load(Ordering::Relaxed)
    }

    pub fn toggle_pause(&self) {
        let next = !self.paused.load(Ordering::Relaxed);
        self.paused.store(next, Ordering::Relaxed);
    }

    pub fn status(&self) -> PlayerStatus {
        self.status
            .lock()
            .map(|s| s.clone())
            .unwrap_or(PlayerStatus::Idle)
    }

    pub fn set_buffering(&mut self, title: &str) {
        self.current_title = title.to_string();
        self.is_drm_external = false;
        self.rebuffering.store(false, Ordering::Relaxed);
        if let Ok(mut st) = self.status.lock() {
            *st = PlayerStatus::Buffering(title.to_string());
        }
    }

    pub fn audio_tracks(&self) -> Vec<AudioTrack> {
        self.audio_tracks
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn selected_audio_index(&self) -> usize {
        self.selected_audio_index
    }

    pub fn select_audio_track(&mut self, audio_index: usize, ctx: &Context) {
        if self.current_url.is_empty() || self.is_drm_external {
            return;
        }
        let url = self.current_url.clone();
        let title = self.current_title.clone();
        self.selected_audio_index = audio_index;
        self.start_hls(&url, &title, audio_index, true, ctx);
    }

    pub fn stop(&mut self) {
        self.stop_inner(true);
    }

    fn stop_inner(&mut self, clear_tracks: bool) {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.rebuffering.store(false, Ordering::Relaxed);
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            thread::spawn(move || {
                let _ = c.wait();
            });
        }
        self._audio_stream = None;
        if let Ok(mut f) = self.latest_frame.lock() {
            *f = None;
        }
        self.texture = None;
        self.blur_texture = None;
        self.last_uploaded_seq = 0;
        if clear_tracks {
            if let Ok(mut tracks) = self.audio_tracks.lock() {
                tracks.clear();
            }
            self.selected_audio_index = 0;
        }
        if let Ok(mut st) = self.status.lock() {
            *st = PlayerStatus::Idle;
        }
        self.is_drm_external = false;
    }

    pub fn stop_drm_window(&mut self) {
        if let Some(mut c) = self.drm_child.take() {
            let _ = c.kill();
            thread::spawn(move || {
                let _ = c.wait();
            });
        }
    }

    pub fn launch_drm_webview(&mut self, player_url: &str, title: &str) -> Result<(), String> {
        self.stop();
        self.stop_drm_window();
        self.current_title = title.to_string();
        self.current_url = player_url.to_string();
        self.is_drm_external = true;
        if let Ok(mut st) = self.status.lock() {
            *st = PlayerStatus::Playing;
        }

        let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
        let child = Command::new(exe)
            .arg("--drm-player")
            .arg(player_url)
            .arg(title)
            .spawn()
            .map_err(|e| format!("Failed to spawn WebView2 DRM window: {e}"))?;
        self.drm_child = Some(child);
        Ok(())
    }

    pub fn set_output_quality(&mut self, q: crate::models::Quality) {
        self.output_size = output_size_for(q);
    }

    pub fn play_hls(&mut self, stream_url: &str, title: &str, ctx: &Context) {
        self.direct_headers = None;
        self.selected_audio_index = 0;
        self.start_hls(stream_url, title, 0, false, ctx);
    }

    /// Play a non-HLS stream (MPEG-TS / MP4 over HTTP, RTMP…) that ffmpeg opens directly.
    pub fn play_direct(
        &mut self,
        url: &str,
        title: &str,
        headers: &[(String, String)],
        ctx: &Context,
    ) {
        self.direct_headers = Some(
            headers
                .iter()
                .map(|(k, v)| format!("{k}: {v}\r\n"))
                .collect(),
        );
        self.selected_audio_index = 0;
        self.start_hls(url, title, 0, false, ctx);
    }

    fn start_hls(
        &mut self,
        stream_url: &str,
        title: &str,
        audio_index: usize,
        preserve_tracks: bool,
        ctx: &Context,
    ) {
        self.stop_inner(!preserve_tracks);
        self.stop_drm_window();

        self.stop_flag = Arc::new(AtomicBool::new(false));
        self.paused.store(false, Ordering::Relaxed);
        self.rebuffering.store(false, Ordering::Relaxed);
        self.current_title = title.to_string();
        self.current_url = stream_url.to_string();
        self.selected_audio_index = audio_index;
        self.is_drm_external = false;

        if let Ok(mut st) = self.status.lock() {
            *st = PlayerStatus::Buffering(title.to_string());
        }

        let audio_listener = match TcpListener::bind("127.0.0.1:0") {
            Ok(l) => l,
            Err(e) => {
                if let Ok(mut st) = self.status.lock() {
                    *st = PlayerStatus::Error(format!("Audio socket bind failed: {e}"));
                }
                return;
            }
        };
        let audio_port = audio_listener.local_addr().map(|a| a.port()).unwrap_or(0);

        let audio_started = Arc::new(AtomicBool::new(false));
        let audio_connected = Arc::new(AtomicBool::new(false));
        let audio_eof = Arc::new(AtomicBool::new(false));
        let video_queue_full = Arc::new(AtomicBool::new(false));
        let played_audio_frames = Arc::new(AtomicU64::new(0));

        let audio_ctx = AudioOutputSetup::open(
            self.muted.clone(),
            self.volume_bits.clone(),
            self.paused.clone(),
            self.rebuffering.clone(),
            audio_started.clone(),
            audio_eof.clone(),
            video_queue_full.clone(),
            played_audio_frames.clone(),
        );
        let sample_rate = audio_ctx.sample_rate;
        let channels = audio_ctx.channels;
        let rb = HeapRb::<f32>::new(sample_rate as usize * channels * AUDIO_RB_SECS);
        let (mut audio_prod, mut audio_cons) = rb.split();
        let prebuffer_frames = (sample_rate as usize * AUDIO_PREBUFFER_MS) / 1000;
        let rebuffer_frames = (sample_rate as usize * AUDIO_REBUFFER_MS) / 1000;
        let fade_step = 1.0_f32 / (FADE_FRAMES as f32);

        let audio_stream = audio_ctx.start(
            move |data: &mut [f32], ctx_state: &mut AudioCallbackState| {
                let ch = channels.max(1);
                let frame_count = data.len() / ch;
                let paused_now = ctx_state.paused.load(Ordering::Relaxed);
                let muted_now = ctx_state.muted.load(Ordering::Relaxed);
                let target_vol = if muted_now {
                    0.0
                } else {
                    f32::from_bits(ctx_state.volume_bits.load(Ordering::Relaxed))
                };
                let avail_frames = audio_cons.occupied_len() / ch;
                let eof_now = ctx_state.audio_eof.load(Ordering::Relaxed);
                let q_full = ctx_state.video_queue_full.load(Ordering::Relaxed);

                if paused_now {
                    for f in 0..frame_count {
                        ctx_state.gain = (ctx_state.gain - fade_step).max(0.0);
                        for c in 0..ch {
                            data[f * ch + c] = ctx_state.last_hold[c.min(7)] * ctx_state.gain;
                        }
                    }
                    return;
                }

                if ctx_state.in_prebuffer {
                    let threshold = if ctx_state.has_started_once {
                        rebuffer_frames
                    } else {
                        prebuffer_frames
                    };
                    let ready = avail_frames >= threshold
                        || (eof_now && avail_frames > 0)
                        || (q_full && avail_frames > 0);
                    if !ready {
                        for f in 0..frame_count {
                            ctx_state.gain = (ctx_state.gain - fade_step).max(0.0);
                            for c in 0..ch {
                                data[f * ch + c] = ctx_state.last_hold[c.min(7)] * ctx_state.gain;
                            }
                        }
                        return;
                    }
                    ctx_state.in_prebuffer = false;
                    ctx_state.has_started_once = true;
                    ctx_state.audio_started.store(true, Ordering::Release);
                    ctx_state.rebuffering.store(false, Ordering::Relaxed);
                }

                let mut played_now: u64 = 0;
                for f in 0..frame_count {
                    if audio_cons.occupied_len() >= ch {
                        ctx_state.gain = (ctx_state.gain + fade_step).min(1.0);
                        let g = ctx_state.gain * target_vol;
                        for c in 0..ch {
                            let s = audio_cons.try_pop().unwrap_or(0.0);
                            if c < 8 {
                                ctx_state.last_hold[c] = s;
                            }
                            data[f * ch + c] = s * g;
                        }
                        played_now += 1;
                    } else {
                        if !ctx_state.in_prebuffer {
                            ctx_state.in_prebuffer = true;
                            if !eof_now {
                                ctx_state.rebuffering.store(true, Ordering::Relaxed);
                            }
                        }
                        ctx_state.gain = (ctx_state.gain - fade_step).max(0.0);
                        for c in 0..ch {
                            data[f * ch + c] = ctx_state.last_hold[c.min(7)] * ctx_state.gain;
                        }
                    }
                }
                if played_now > 0 {
                    ctx_state
                        .played_frames
                        .fetch_add(played_now, Ordering::Relaxed);
                }
            },
        );
        let audio_unavailable = audio_stream.is_none();
        self._audio_stream = audio_stream;

        let stop_audio = self.stop_flag.clone();
        let audio_conn_flag = audio_connected.clone();
        let audio_eof_flag = audio_eof.clone();
        thread::spawn(move || {
            let _ = audio_listener.set_nonblocking(true);
            let accepted = loop {
                if stop_audio.load(Ordering::Relaxed) || audio_eof_flag.load(Ordering::Relaxed) {
                    return;
                }
                match audio_listener.accept() {
                    Ok((stream, _)) => break Some(stream),
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => break None,
                }
            };
            if let Some(mut stream) = accepted {
                audio_conn_flag.store(true, Ordering::Relaxed);
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
                let mut byte_buf = [0u8; 8192];
                let mut leftover: Vec<u8> = Vec::with_capacity(4);
                while !stop_audio.load(Ordering::Relaxed) {
                    match stream.read(&mut byte_buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            leftover.extend_from_slice(&byte_buf[..n]);
                            let chunks = leftover.len() / 4;
                            for i in 0..chunks {
                                let off = i * 4;
                                let s = f32::from_le_bytes([
                                    leftover[off],
                                    leftover[off + 1],
                                    leftover[off + 2],
                                    leftover[off + 3],
                                ]);
                                if audio_unavailable {
                                    continue;
                                }
                                while audio_prod.is_full() && !stop_audio.load(Ordering::Relaxed) {
                                    thread::sleep(Duration::from_millis(4));
                                }
                                let _ = audio_prod.try_push(s);
                            }
                            let rem = leftover.len() % 4;
                            if rem > 0 {
                                let tail = leftover[leftover.len() - rem..].to_vec();
                                leftover = tail;
                            } else {
                                leftover.clear();
                            }
                        }
                        Err(ref e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                || e.kind() == std::io::ErrorKind::TimedOut =>
                        {
                            continue;
                        }
                        Err(_) => break,
                    }
                }
            }
            audio_eof_flag.store(true, Ordering::Relaxed);
        });

        let (vw, vh) = self.output_size;
        let vf = format!(
            "fps=30:start_time=0,scale={vw}:{vh}:force_original_aspect_ratio=decrease,pad={vw}:{vh}:(ow-iw)/2:(oh-ih)/2:black,format=rgba"
        );
        let audio_dest = format!("tcp://127.0.0.1:{audio_port}");
        let ar_str = sample_rate.to_string();
        let ac_str = channels.to_string();
        let audio_map = format!("0:a:{audio_index}?");

        let mut cmd = Command::new(ffmpeg_path());
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "info",
            "-nostats",
            "-err_detect",
            "ignore_err",
            "-probesize",
            "1500000",
            "-analyzeduration",
            "2000000",
        ]);
        match &self.direct_headers {
            None => {
                cmd.args([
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
                ]);
            }
            Some(headers) => {
                if stream_url.starts_with("http://") || stream_url.starts_with("https://") {
                    cmd.args([
                        "-reconnect",
                        "1",
                        "-reconnect_streamed",
                        "1",
                        "-reconnect_delay_max",
                        "5",
                        "-rw_timeout",
                        "15000000",
                    ]);
                    if !headers.is_empty() {
                        cmd.args(["-headers", headers.as_str()]);
                    }
                }
            }
        }
        cmd.args([
            "-i",
            stream_url,
            "-map",
            "0:v:0",
            "-vf",
            &vf,
            "-sws_flags",
            "bicubic",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
            "-map",
            &audio_map,
            "-af",
            "aresample=async=1:first_pts=0",
            "-f",
            "f32le",
            "-ac",
            &ac_str,
            "-ar",
            &ar_str,
            &audio_dest,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

        #[cfg(windows)]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                if let Ok(mut st) = self.status.lock() {
                    *st = PlayerStatus::Error(format!(
                        "Failed to launch ffmpeg (is ffmpeg in PATH?): {e}"
                    ));
                }
                return;
            }
        };

        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            return;
        };
        let stderr_pipe = child.stderr.take();
        self.child = Some(child);

        // Drain stderr continuously so FFmpeg never blocks on stdout/stderr pipes,
        // while extracting Input #0 audio track metadata for the language selector.
        let stderr_tail = Arc::new(Mutex::new(String::new()));
        if let Some(mut se) = stderr_pipe {
            let tail_arc = stderr_tail.clone();
            let tracks_arc = self.audio_tracks.clone();
            let stop_se = self.stop_flag.clone();
            let ctx_se = ctx.clone();
            thread::spawn(move || {
                let mut buf = [0u8; 1024];
                let mut pending_line = String::new();
                let mut parser = AudioProbeParser::new();
                loop {
                    match se.read(&mut buf) {
                        Ok(0) | Err(_) => {
                            if !pending_line.trim().is_empty() {
                                if let Some(tracks) = parser.feed_line(&pending_line) {
                                    if !stop_se.load(Ordering::Relaxed) {
                                        if let Ok(mut g) = tracks_arc.lock() {
                                            *g = tracks;
                                        }
                                        ctx_se.request_repaint();
                                    }
                                }
                            }
                            if let Some(tracks) = parser.finish() {
                                if !stop_se.load(Ordering::Relaxed) {
                                    if let Ok(mut g) = tracks_arc.lock() {
                                        *g = tracks;
                                    }
                                    ctx_se.request_repaint();
                                }
                            }
                            break;
                        }
                        Ok(n) => {
                            let chunk = String::from_utf8_lossy(&buf[..n]);
                            pending_line.push_str(&chunk);
                            while let Some(nl) = pending_line.find('\n') {
                                let line = pending_line[..nl].trim_end_matches('\r').to_string();
                                pending_line.drain(..=nl);
                                if should_keep_stderr_line(&line) {
                                    if let Ok(mut guard) = tail_arc.lock() {
                                        guard.push_str(&line);
                                        guard.push('\n');
                                        if guard.len() > 4096 {
                                            let keep_from = guard.len() - 4096;
                                            let safe_idx = guard
                                                .char_indices()
                                                .find(|(i, _)| *i >= keep_from)
                                                .map(|(i, _)| i)
                                                .unwrap_or(0);
                                            guard.drain(..safe_idx);
                                        }
                                    }
                                }
                                if let Some(tracks) = parser.feed_line(&line) {
                                    if !stop_se.load(Ordering::Relaxed) {
                                        if let Ok(mut g) = tracks_arc.lock() {
                                            *g = tracks;
                                        }
                                        ctx_se.request_repaint();
                                    }
                                }
                            }
                        }
                    }
                }
            });
        }

        let vq = Arc::new((
            Mutex::new(VideoQueueState::new(vw * vh * 4)),
            Condvar::new(),
        ));

        // Thread 1: Raw video pipe reader -> bounded recycled frame queue
        let vq_reader = vq.clone();
        let stop_reader = self.stop_flag.clone();
        let q_full_reader = video_queue_full.clone();
        thread::spawn(move || {
            let mut frame_idx: u64 = 0;
            while !stop_reader.load(Ordering::Relaxed) {
                let mut buf = {
                    let (lock, _) = &*vq_reader;
                    let mut st = lock.lock().unwrap();
                    st.take_buf()
                };

                if let Err(e) = read_exact_or_stop(&mut stdout, &mut buf, &stop_reader) {
                    let (lock, cvar) = &*vq_reader;
                    let mut st = lock.lock().unwrap();
                    st.recycle_buf(buf);
                    st.eof = true;
                    if !stop_reader.load(Ordering::Relaxed) {
                        st.err = Some(e);
                    }
                    cvar.notify_all();
                    break;
                }

                let (lock, cvar) = &*vq_reader;
                let mut st = lock.lock().unwrap();
                while st.frames.len() >= VIDEO_QUEUE_CAP && !stop_reader.load(Ordering::Relaxed) {
                    q_full_reader.store(true, Ordering::Relaxed);
                    let (guard, _) = cvar.wait_timeout(st, Duration::from_millis(80)).unwrap();
                    st = guard;
                }
                if stop_reader.load(Ordering::Relaxed) {
                    st.recycle_buf(buf);
                    cvar.notify_all();
                    break;
                }
                st.frames.push_back((frame_idx, buf));
                q_full_reader.store(st.frames.len() >= VIDEO_QUEUE_CAP, Ordering::Relaxed);
                frame_idx += 1;
                cvar.notify_all();
            }
        });

        // Thread 2: Audio-master A/V sync pacer -> converts active frame to ColorImage
        let vq_pacer = vq;
        let stop_pacer = self.stop_flag.clone();
        let paused_pacer = self.paused.clone();
        let rebuf_pacer = self.rebuffering.clone();
        let audio_started_pacer = audio_started;
        let audio_conn_pacer = audio_connected;
        let audio_eof_pacer = audio_eof;
        let played_frames_pacer = played_audio_frames;
        let q_full_pacer = video_queue_full;
        let frame_arc = self.latest_frame.clone();
        let status_arc = self.status.clone();
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            let mut seq: u64 = 0;
            let mut first_frame_at: Option<Instant> = None;
            let mut fallback_clock_base: Option<(Instant, f64)> = None;

            loop {
                if stop_pacer.load(Ordering::Relaxed) {
                    break;
                }

                if paused_pacer.load(Ordering::Relaxed) {
                    if let Some((_, anchored_pts)) = fallback_clock_base {
                        fallback_clock_base = Some((Instant::now(), anchored_pts));
                    }
                    thread::sleep(Duration::from_millis(25));
                    continue;
                }

                let (front_idx, is_eof, err_opt, has_any) = {
                    let (lock, cvar) = &*vq_pacer;
                    let mut st = lock.lock().unwrap();
                    while st.frames.is_empty() && !st.eof && !stop_pacer.load(Ordering::Relaxed) {
                        let (guard, _) = cvar.wait_timeout(st, Duration::from_millis(60)).unwrap();
                        st = guard;
                    }
                    if stop_pacer.load(Ordering::Relaxed) {
                        break;
                    }
                    (
                        st.frames.front().map(|(idx, _)| *idx),
                        st.eof,
                        st.err.clone(),
                        !st.frames.is_empty(),
                    )
                };

                if !has_any && is_eof {
                    audio_eof_pacer.store(true, Ordering::Relaxed);
                    if !stop_pacer.load(Ordering::Relaxed) {
                        let mut err_detail = err_opt.unwrap_or_else(|| "EOF".to_string());
                        if let Ok(tail) = stderr_tail.lock() {
                            let trimmed = tail.trim();
                            if !trimmed.is_empty() {
                                err_detail = trimmed.to_string();
                            }
                        }
                        if let Ok(mut st) = status_arc.lock() {
                            *st = PlayerStatus::Error(format!("Stream ended: {err_detail}"));
                        }
                        ctx_clone.request_repaint();
                    }
                    break;
                }

                let Some(next_idx) = front_idx else {
                    continue;
                };

                if first_frame_at.is_none() {
                    first_frame_at = Some(Instant::now());
                }

                let has_audio_clock = audio_started_pacer.load(Ordering::Acquire);
                let clock_secs = if has_audio_clock {
                    fallback_clock_base = None;
                    if rebuf_pacer.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(12));
                        continue;
                    }
                    played_frames_pacer.load(Ordering::Relaxed) as f64 / sample_rate as f64
                } else {
                    let allow_video_only = audio_unavailable
                        || audio_eof_pacer.load(Ordering::Relaxed)
                        || (!audio_conn_pacer.load(Ordering::Relaxed)
                            && first_frame_at
                                .map(|t| t.elapsed() >= Duration::from_millis(750))
                                .unwrap_or(false));
                    if !allow_video_only {
                        thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    let (start_inst, base_pts) = *fallback_clock_base
                        .get_or_insert_with(|| (Instant::now(), next_idx as f64 / VIDEO_FPS));
                    base_pts + start_inst.elapsed().as_secs_f64()
                };

                let frame_pts = next_idx as f64 / VIDEO_FPS;
                if frame_pts > clock_secs + 0.014 {
                    let wait = Duration::from_secs_f64((frame_pts - clock_secs).min(0.016));
                    thread::sleep(wait);
                    continue;
                }

                // Pop the due frame (and skip any stale frames already behind the audio clock)
                let chosen_buf = {
                    let (lock, cvar) = &*vq_pacer;
                    let mut st = lock.lock().unwrap();
                    let mut popped = st.frames.pop_front();
                    while let Some(&(peek_idx, _)) = st.frames.front() {
                        let peek_pts = peek_idx as f64 / VIDEO_FPS;
                        if peek_pts <= clock_secs + 0.012 {
                            if let Some((_, stale)) = popped.take() {
                                st.recycle_buf(stale);
                            }
                            popped = st.frames.pop_front();
                        } else {
                            break;
                        }
                    }
                    q_full_pacer.store(st.frames.len() >= VIDEO_QUEUE_CAP, Ordering::Relaxed);
                    cvar.notify_all();
                    popped.map(|(_, b)| b)
                };

                if let Some(raw_buf) = chosen_buf {
                    let image = rgba_to_color_image(&raw_buf, vw, vh);
                    {
                        let (lock, cvar) = &*vq_pacer;
                        let mut st = lock.lock().unwrap();
                        st.recycle_buf(raw_buf);
                        cvar.notify_all();
                    }

                    seq += 1;
                    if seq == 1 {
                        if let Ok(mut st) = status_arc.lock() {
                            *st = PlayerStatus::Playing;
                        }
                    }
                    if let Ok(mut guard) = frame_arc.lock() {
                        *guard = Some(SharedFrame { image, seq });
                    }
                    ctx_clone.request_repaint();
                }
            }
        });
    }

    pub fn texture(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        let frame_opt = self.latest_frame.lock().ok().and_then(|mut g| g.take());
        if let Some(frame) = frame_opt {
            if frame.seq != self.last_uploaded_seq {
                self.last_uploaded_seq = frame.seq;
                // ~12 updates a second is plenty for a blur; it costs well under a millisecond.
                if self.last_blur_at.elapsed() >= std::time::Duration::from_millis(80) {
                    self.last_blur_at = std::time::Instant::now();
                    let small = blurred_thumbnail(&frame.image);
                    match &mut self.blur_texture {
                        Some(t) => t.set(small, TextureOptions::LINEAR),
                        None => {
                            self.blur_texture =
                                Some(ctx.load_texture("video_blur", small, TextureOptions::LINEAR))
                        }
                    }
                }
                match &mut self.texture {
                    Some(tex) => tex.set(frame.image, TextureOptions::LINEAR),
                    None => {
                        self.texture = Some(ctx.load_texture(
                            "video_frame",
                            frame.image,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
            }
        }
        self.texture.as_ref()
    }

    /// The blurred copy of the latest frame (native playback only).
    pub fn blur_texture(&self) -> Option<&TextureHandle> {
        self.blur_texture.as_ref()
    }

    #[cfg(test)]
    pub fn latest_frame_seq_for_test(&self) -> Option<u64> {
        self.latest_frame
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|f| f.seq))
    }
}

impl Drop for NativePlayer {
    fn drop(&mut self) {
        self.stop();
        self.stop_drm_window();
    }
}

/// Downscale a frame to about 48 px wide (each cell averages a 3×3 sample grid), then box-blur
/// it twice. Drawn stretched with linear filtering this reads as a ~40 px gaussian blur.
pub(crate) fn blurred_thumbnail(img: &ColorImage) -> ColorImage {
    let [w, h] = img.size;
    let tw = 48usize;
    let th = ((tw * h) / w.max(1)).clamp(1, 64);
    if w == 0 || h == 0 {
        return ColorImage::new([1, 1], Color32::BLACK);
    }
    let mut buf = vec![[0f32; 3]; tw * th];
    for ty in 0..th {
        for tx in 0..tw {
            let mut acc = [0f32; 3];
            for sy in 0..3 {
                for sx in 0..3 {
                    let x = ((tx * 3 + sx) * w / (tw * 3)).min(w - 1);
                    let y = ((ty * 3 + sy) * h / (th * 3)).min(h - 1);
                    let c = img.pixels[y * w + x];
                    acc[0] += c.r() as f32;
                    acc[1] += c.g() as f32;
                    acc[2] += c.b() as f32;
                }
            }
            buf[ty * tw + tx] = [acc[0] / 9.0, acc[1] / 9.0, acc[2] / 9.0];
        }
    }
    for _ in 0..2 {
        let src = buf.clone();
        for y in 0..th {
            for x in 0..tw {
                let mut acc = [0f32; 3];
                let mut n = 0f32;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let xx = (x as i32 + dx).clamp(0, tw as i32 - 1) as usize;
                        let yy = (y as i32 + dy).clamp(0, th as i32 - 1) as usize;
                        let c = src[yy * tw + xx];
                        acc[0] += c[0];
                        acc[1] += c[1];
                        acc[2] += c[2];
                        n += 1.0;
                    }
                }
                buf[y * tw + x] = [acc[0] / n, acc[1] / n, acc[2] / n];
            }
        }
    }
    ColorImage {
        size: [tw, th],
        pixels: buf
            .iter()
            .map(|c| Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8))
            .collect(),
    }
}

fn rgba_to_color_image(rgba: &[u8], width: usize, height: usize) -> ColorImage {
    let mut pixels = Vec::with_capacity(width * height);
    for chunk in rgba.as_chunks::<4>().0 {
        pixels.push(Color32::from_rgba_premultiplied(
            chunk[0], chunk[1], chunk[2], 255,
        ));
    }
    ColorImage {
        size: [width, height],
        pixels,
    }
}

fn read_exact_or_stop(
    reader: &mut dyn Read,
    buf: &mut [u8],
    stop: &AtomicBool,
) -> Result<(), String> {
    let mut offset = 0;
    while offset < buf.len() {
        if stop.load(Ordering::Relaxed) {
            return Err("stopped".to_string());
        }
        match reader.read(&mut buf[offset..]) {
            Ok(0) => return Err("EOF".to_string()),
            Ok(n) => offset += n,
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

fn language_display_name(code: &str) -> Option<&'static str> {
    match code.trim().to_ascii_lowercase().as_str() {
        "hin" | "hi" => Some("Hindi"),
        "eng" | "en" => Some("English"),
        "tam" | "ta" => Some("Tamil"),
        "tel" | "te" => Some("Telugu"),
        "mal" | "ml" => Some("Malayalam"),
        "kan" | "kn" => Some("Kannada"),
        "ben" | "bn" => Some("Bengali"),
        "mar" | "mr" => Some("Marathi"),
        "guj" | "gu" => Some("Gujarati"),
        "pan" | "pa" => Some("Punjabi"),
        "ori" | "or" | "ory" => Some("Odia"),
        "asm" | "as" => Some("Assamese"),
        "urd" | "ur" => Some("Urdu"),
        "san" | "sa" => Some("Sanskrit"),
        "kas" | "ks" => Some("Kashmiri"),
        "kok" => Some("Konkani"),
        "mai" => Some("Maithili"),
        "mni" => Some("Manipuri"),
        "nep" | "ne" => Some("Nepali"),
        "bho" => Some("Bhojpuri"),
        "kor" | "ko" => Some("Korean"),
        "jpn" | "ja" => Some("Japanese"),
        "spa" | "es" => Some("Spanish"),
        "fra" | "fre" | "fr" => Some("French"),
        "deu" | "ger" | "de" => Some("German"),
        "ara" | "ar" => Some("Arabic"),
        "rus" | "ru" => Some("Russian"),
        "por" | "pt" => Some("Portuguese"),
        "zho" | "chi" | "zh" => Some("Chinese"),
        "mul" => Some("Multi"),
        "qaa" => Some("Original"),
        _ => None,
    }
}

fn extract_stream_lang(before_audio: &str) -> String {
    let trimmed = before_audio.trim_end();
    if trimmed.ends_with(')') {
        if let Some(open) = trimmed.rfind('(') {
            let code = trimmed[open + 1..trimmed.len() - 1].trim();
            if !code.is_empty() && !code.contains([' ', '[']) {
                return code.to_ascii_lowercase();
            }
        }
    }
    "und".to_string()
}

fn should_keep_stderr_line(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if lower.contains("error")
        || lower.contains("failed")
        || lower.contains("invalid")
        || lower.contains("timed out")
        || lower.contains("http ")
        || lower.contains("403")
        || lower.contains("404")
    {
        return true;
    }
    !(t.starts_with("Input #")
        || t.starts_with("Output #")
        || t.starts_with("Duration:")
        || t.starts_with("Program ")
        || t.starts_with("Stream #")
        || t.starts_with("Metadata:")
        || t.starts_with("Side data:")
        || t.starts_with("Stream mapping:")
        || t.starts_with("Press [q]")
        || lower.contains("opening 'http://127.0.0.1")
        || lower.starts_with("[in#0") && lower.contains("skip ('")
        || lower.contains("variant_bitrate")
        || lower.starts_with("comment")
        || lower.starts_with("title")
        || lower.starts_with("encoder"))
}

struct PendingAudioTrack {
    audio_index: usize,
    language: String,
    title_meta: Option<String>,
    is_default: bool,
}

struct AudioProbeParser {
    in_input0: bool,
    active_audio_slot: Option<usize>,
    pending: Vec<PendingAudioTrack>,
    committed: bool,
}

impl AudioProbeParser {
    fn new() -> Self {
        Self {
            in_input0: false,
            active_audio_slot: None,
            pending: Vec::new(),
            committed: false,
        }
    }

    fn feed_line(&mut self, line: &str) -> Option<Vec<AudioTrack>> {
        let trimmed = line.trim();
        if trimmed.starts_with("Input #0") {
            self.in_input0 = true;
            self.active_audio_slot = None;
            self.pending.clear();
            self.committed = false;
            return None;
        }
        if !self.in_input0 {
            return None;
        }
        if trimmed.starts_with("Stream mapping:")
            || trimmed.starts_with("Output #")
            || trimmed.starts_with("Press [q]")
        {
            return self.finish();
        }
        if let Some(after_stream) = trimmed.strip_prefix("Stream #0:") {
            self.active_audio_slot = None;
            if let Some(audio_pos) = after_stream.find(": Audio:") {
                let before_audio = &after_stream[..audio_pos];
                let language = extract_stream_lang(before_audio);
                let is_default = after_stream[audio_pos..].contains("(default)");
                let idx = self.pending.len();
                self.pending.push(PendingAudioTrack {
                    audio_index: idx,
                    language,
                    title_meta: None,
                    is_default,
                });
                self.active_audio_slot = Some(idx);
            }
            return None;
        }
        if trimmed.starts_with("Program ") || trimmed.starts_with("Input #") {
            self.active_audio_slot = None;
            return None;
        }
        if let Some(slot) = self.active_audio_slot {
            if let Some((key, val)) = trimmed.split_once(':') {
                let k = key.trim().to_ascii_lowercase();
                let v = val.trim();
                if !v.is_empty() {
                    let entry = &mut self.pending[slot];
                    if k == "language" && entry.language == "und" {
                        entry.language = v.to_ascii_lowercase();
                    } else if (k == "title" || k == "name" || k == "comment")
                        && !v.eq_ignore_ascii_case("soundhandler")
                        && (entry.title_meta.is_none() || k != "comment")
                    {
                        entry.title_meta = Some(v.to_string());
                    }
                }
            }
        }
        None
    }

    fn finish(&mut self) -> Option<Vec<AudioTrack>> {
        if self.committed || self.pending.is_empty() {
            self.in_input0 = false;
            return None;
        }
        self.in_input0 = false;
        self.committed = true;
        Some(finalize_audio_tracks(&self.pending))
    }
}

fn finalize_audio_tracks(raw: &[PendingAudioTrack]) -> Vec<AudioTrack> {
    let mut base_labels: Vec<String> = raw
        .iter()
        .map(|t| {
            let lang_pretty = language_display_name(&t.language);
            if let Some(meta) = t
                .title_meta
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                // Upgrade bare ISO language codes (e.g. NAME="hin") to friendly names when available.
                if let Some(pretty) = language_display_name(meta) {
                    return pretty.to_string();
                }
                if meta.eq_ignore_ascii_case(&t.language) {
                    if let Some(pretty) = lang_pretty {
                        return pretty.to_string();
                    }
                }
                return meta.to_string();
            }
            if let Some(pretty) = lang_pretty {
                return pretty.to_string();
            }
            if t.language != "und" {
                return t.language.to_ascii_uppercase();
            }
            format!("Audio {}", t.audio_index + 1)
        })
        .collect();

    let mut counts = std::collections::HashMap::<String, usize>::new();
    for lbl in &base_labels {
        *counts.entry(lbl.to_ascii_lowercase()).or_insert(0) += 1;
    }
    let mut seen = std::collections::HashMap::<String, usize>::new();
    for lbl in &mut base_labels {
        let key = lbl.to_ascii_lowercase();
        if counts.get(&key).copied().unwrap_or(0) > 1 {
            let n = seen.entry(key).or_insert(0);
            *n += 1;
            if *n > 1 {
                *lbl = format!("{lbl} ({n})");
            }
        }
    }

    raw.iter()
        .zip(base_labels)
        .map(|(t, label)| AudioTrack {
            audio_index: t.audio_index,
            language: t.language.clone(),
            label,
            is_default: t.is_default,
        })
        .collect()
}

struct AudioCallbackState {
    muted: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    paused: Arc<AtomicBool>,
    rebuffering: Arc<AtomicBool>,
    audio_started: Arc<AtomicBool>,
    audio_eof: Arc<AtomicBool>,
    video_queue_full: Arc<AtomicBool>,
    played_frames: Arc<AtomicU64>,
    in_prebuffer: bool,
    has_started_once: bool,
    gain: f32,
    last_hold: [f32; 8],
}

struct AudioOutputSetup {
    device: Option<cpal::Device>,
    sample_rate: u32,
    channels: usize,
    state: AudioCallbackState,
}

impl AudioOutputSetup {
    #[allow(clippy::too_many_arguments)]
    fn open(
        muted: Arc<AtomicBool>,
        volume_bits: Arc<AtomicU32>,
        paused: Arc<AtomicBool>,
        rebuffering: Arc<AtomicBool>,
        audio_started: Arc<AtomicBool>,
        audio_eof: Arc<AtomicBool>,
        video_queue_full: Arc<AtomicBool>,
        played_frames: Arc<AtomicU64>,
    ) -> Self {
        let host = cpal::default_host();
        let device = host.default_output_device();
        let mut sample_rate = DEFAULT_AUDIO_RATE;
        let mut channels = DEFAULT_AUDIO_CHANNELS;

        if let Some(dev) = &device {
            if let Ok(cfg) = dev.default_output_config() {
                sample_rate = cfg.sample_rate().0;
                let default_ch = cfg.channels() as usize;
                let preferred_ch = if default_ch == 1 { 1 } else { 2 };
                // Prefer stereo (or mono if mono device), falling back to default_ch if WASAPI requires it
                let mut probe_ok = false;
                if let Ok(mut ranges) = dev.supported_output_configs() {
                    probe_ok = ranges.any(|r| {
                        r.channels() == preferred_ch as u16
                            && r.min_sample_rate().0 <= sample_rate
                            && r.max_sample_rate().0 >= sample_rate
                    });
                }
                channels = if probe_ok || default_ch <= 2 {
                    preferred_ch
                } else {
                    default_ch.clamp(1, 8)
                };
            }
        }

        Self {
            device,
            sample_rate,
            channels,
            state: AudioCallbackState {
                muted,
                volume_bits,
                paused,
                rebuffering,
                audio_started,
                audio_eof,
                video_queue_full,
                played_frames,
                in_prebuffer: true,
                has_started_once: false,
                gain: 0.0,
                last_hold: [0.0; 8],
            },
        }
    }

    fn start<F>(self, mut fill_fn: F) -> Option<cpal::Stream>
    where
        F: FnMut(&mut [f32], &mut AudioCallbackState) + Send + 'static,
    {
        let device = self.device?;
        let config = cpal::StreamConfig {
            channels: self.channels as u16,
            sample_rate: cpal::SampleRate(self.sample_rate),
            buffer_size: cpal::BufferSize::Default,
        };
        let mut state = self.state;
        let stream = device
            .build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    fill_fn(data, &mut state);
                },
                |err| {
                    tracing::warn!("Audio stream error: {err}");
                },
                None,
            )
            .ok()?;
        stream.play().ok()?;
        Some(stream)
    }
}

/// `ffmpeg.exe` next to livtvee.exe when present (portable installs), else `ffmpeg` on PATH.
/// On macOS, also the Homebrew locations: apps opened from Finder don't get the shell's PATH.
fn ffmpeg_path() -> std::path::PathBuf {
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(name)));
    let homebrew = if cfg!(target_os = "macos") {
        &["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"][..]
    } else {
        &[][..]
    };
    beside_exe
        .into_iter()
        .chain(homebrew.iter().map(std::path::PathBuf::from))
        .find(|p| p.is_file())
        .unwrap_or_else(|| std::path::PathBuf::from("ffmpeg"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_queue_recycles_buffers_cleanly() {
        let mut q = VideoQueueState::new(64);
        let b1 = q.take_buf();
        assert_eq!(b1.len(), 64);
        q.recycle_buf(b1);
        assert_eq!(q.free_bufs.len(), 1);
        let b2 = q.take_buf();
        assert_eq!(b2.len(), 64);
        assert!(q.free_bufs.is_empty());
    }

    #[test]
    fn rgba_to_color_image_converts_pixels() {
        let raw = [10u8, 20, 30, 255, 200, 100, 50, 128];
        let img = rgba_to_color_image(&raw, 2, 1);
        assert_eq!(img.size, [2, 1]);
        assert_eq!(img.pixels.len(), 2);
        assert_eq!(
            img.pixels[0],
            Color32::from_rgba_premultiplied(10, 20, 30, 255)
        );
        assert_eq!(
            img.pixels[1],
            Color32::from_rgba_premultiplied(200, 100, 50, 255)
        );
    }

    #[test]
    fn parses_ffmpeg_muxed_multi_audio_streams() {
        let stderr = "\
Input #0, hls, from 'http://127.0.0.1:5000/hls/live/146':
  Duration: N/A, start: 120.000000, bitrate: N/A
  Program 1
  Stream #0:0[0x100]: Video: h264 (High), yuv420p, 1920x1080
    Metadata:
      title : Main Video
  Stream #0:1[0x101](hin): Audio: aac (LC), 48000 Hz, stereo, fltp (default)
  Stream #0:2[0x102](eng): Audio: aac (LC), 48000 Hz, stereo, fltp
Stream mapping:
  Stream #0:0 -> #0:0
";
        let mut p = AudioProbeParser::new();
        let mut result = None;
        for line in stderr.lines() {
            if let Some(t) = p.feed_line(line) {
                result = Some(t);
            }
        }
        let tracks = result.expect("tracks parsed on Stream mapping");
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].audio_index, 0);
        assert_eq!(tracks[0].language, "hin");
        assert_eq!(tracks[0].label, "Hindi");
        assert!(tracks[0].is_default);
        assert_eq!(tracks[1].audio_index, 1);
        assert_eq!(tracks[1].language, "eng");
        assert_eq!(tracks[1].label, "English");
        assert!(!tracks[1].is_default);
    }

    #[test]
    fn parses_ffmpeg_hls_ext_x_media_comment_and_dedupes() {
        let stderr = "\
Input #0, hls, from 'http://127.0.0.1:5000/hls/manifest/abc.m3u8':
  Stream #0:0[0x0](tam): Audio: aac (LC), 48000 Hz, stereo, fltp (default)
    Metadata:
      variant_bitrate : 500000
      comment         : Tamil Dolby
  Stream #0:1[0x1](tam): Audio: aac (LC), 48000 Hz, stereo, fltp
    Metadata:
      comment         : Tamil Dolby
  Stream #0:2[0x2]: Video: h264, yuv420p, 1280x720
Output #0, rawvideo, to 'pipe:1':
";
        let mut p = AudioProbeParser::new();
        let mut result = None;
        for line in stderr.lines() {
            if let Some(t) = p.feed_line(line) {
                result = Some(t);
            }
        }
        let tracks = result.expect("tracks parsed on Output #0");
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].label, "Tamil Dolby");
        assert_eq!(tracks[1].label, "Tamil Dolby (2)");
        assert_eq!(tracks[1].audio_index, 1);
    }
}
