//! Transcription (SPEC §4.9): recording the microphone and / or the system's sound, turning it
//! into text with Whisper on MLX (`nodio-whisper`), locally, and saving the transcript as a new
//! note in the meetings folder. Off by default; it can be turned on only once the model is
//! downloaded (Settings → Transcription).
//!
//! While recording, a small floating window shows the time and a stop button whenever nodio's
//! window isn't the active one (minimized, hidden, behind a meeting app).

pub mod capture;
pub mod model;
pub mod permissions;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use std::fmt::Write as _;

use chrono::{DateTime, Local};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::config::{self, TranscriptionCfg};
use crate::fs_ops;
use crate::state::AppState;
use capture::Source;
use model::ModelStatus;
use nodio_whisper::Segment;

/// Label of the floating recorder window.
pub const RECORDER: &str = "recorder";
const RECORDER_SIZE: (f64, f64) = (148.0, 36.0);

/// What the UI shows about a recording (`transcribe://status`).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Status {
    /// `idle`, `recording` or `finishing` (transcribing what's left after Stop).
    pub state: &'static str,
    /// When the recording started (unix ms).
    pub started_at: Option<i64>,
    /// Length of the recording so far (ms); fixed once it stops.
    pub elapsed_ms: u64,
    /// `microphone`, `system audio`.
    pub sources: Vec<&'static str>,
    /// Seconds of audio not transcribed yet.
    pub pending_secs: f64,
}

impl Status {
    fn idle() -> Status {
        Status {
            state: "idle",
            started_at: None,
            elapsed_ms: 0,
            sources: Vec::new(),
            pending_secs: 0.0,
        }
    }
}

/// The transcript saved when a recording is done (`transcribe://done`).
#[derive(Debug, Clone, Serialize)]
pub struct Done {
    /// The new note, relative to the workspace.
    pub path: String,
}

struct Recording {
    capture: capture::Capture,
    started: Instant,
    started_at: DateTime<Local>,
    sources: Vec<Source>,
    stopped: Option<Duration>,
    pending_secs: Arc<Mutex<f64>>,
}

#[derive(Default)]
pub struct Transcriber {
    recording: Mutex<Option<Recording>>,
    download_cancel: Arc<AtomicBool>,
    download: Mutex<Option<ModelStatus>>,
    metallib_set: AtomicBool,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Transcriber {
    pub fn new() -> Transcriber {
        Transcriber::default()
    }

    // ───────────────────────────── model ─────────────────────────────

    pub fn model_status(&self) -> ModelStatus {
        if let Some(d) = self.download.lock().ok().and_then(|d| d.clone()) {
            return d;
        }
        let dir = model::dir();
        ModelStatus {
            name: model::NAME,
            state: if model::is_ready(&dir) {
                "ready"
            } else {
                "absent"
            },
            size: model::total_size(),
            downloaded: 0,
            error: None,
            path: config::contract_tilde(&dir),
        }
    }

    pub fn model_ready(&self) -> bool {
        self.model_status().state == "ready"
    }

    fn set_download(&self, app: &AppHandle, status: Option<ModelStatus>) {
        if let Ok(mut d) = self.download.lock() {
            *d = status;
        }
        let _ = app.emit("transcribe://model", self.model_status());
    }

    /// Starts downloading the model in the background (`transcribe://model` reports progress).
    pub fn download_model(&self, app: &AppHandle) -> ModelStatus {
        let current = self.model_status();
        if current.state != "absent" {
            return current;
        }
        self.download_cancel.store(false, Ordering::Relaxed);
        let base = ModelStatus {
            state: "downloading",
            ..current
        };
        self.set_download(app, Some(base.clone()));
        let app = app.clone();
        let cancel = self.download_cancel.clone();
        std::thread::spawn(move || {
            let me = &app.state::<AppState>().transcribe;
            let result = model::download(&model::dir(), &cancel, |done, total| {
                me.set_download(
                    &app,
                    Some(ModelStatus {
                        downloaded: done,
                        size: total,
                        ..base.clone()
                    }),
                );
            });
            match result {
                Ok(()) => me.set_download(&app, None),
                Err(e) if e == "cancelled" => me.set_download(&app, None),
                Err(e) => {
                    me.set_download(&app, None);
                    let status = ModelStatus {
                        error: Some(e.clone()),
                        ..me.model_status()
                    };
                    let _ = app.emit("transcribe://model", status);
                    crate::commands::notice(
                        &app,
                        format!("Couldn't download the speech model: {e}"),
                        "error",
                        None,
                    );
                }
            }
        });
        self.model_status()
    }

    pub fn cancel_download(&self) {
        self.download_cancel.store(true, Ordering::Relaxed);
    }

    /// Deletes the model and turns transcription off.
    pub fn remove_model(&self, app: &AppHandle) -> Result<ModelStatus, String> {
        if self.is_active() {
            return Err("stop the recording first".into());
        }
        if self.model_status().state == "downloading" {
            return Err("the model is still downloading".into());
        }
        model::remove(&model::dir())?;
        let state = app.state::<AppState>();
        state.update_config(|c| c.transcription.enabled = false);
        let status = self.model_status();
        let _ = app.emit("transcribe://model", status.clone());
        Ok(status)
    }

    // ───────────────────────────── recording ─────────────────────────────

    pub fn is_active(&self) -> bool {
        self.recording.lock().is_ok_and(|r| r.is_some())
    }

    pub fn status(&self) -> Status {
        let Ok(r) = self.recording.lock() else {
            return Status::idle();
        };
        let Some(r) = r.as_ref() else {
            return Status::idle();
        };
        let elapsed = r.stopped.unwrap_or_else(|| r.started.elapsed());
        Status {
            state: if r.stopped.is_some() {
                "finishing"
            } else {
                "recording"
            },
            started_at: Some(r.started_at.timestamp_millis()),
            elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
            sources: r.sources.iter().map(|s| s.label()).collect(),
            pending_secs: r.pending_secs.lock().map_or(0.0, |p| *p),
        }
    }

    fn emit(&self, app: &AppHandle) {
        let _ = app.emit("transcribe://status", self.status());
    }

    /// Starts recording and transcribing.
    pub fn start(&self, app: &AppHandle) -> Result<Status, String> {
        let state = app.state::<AppState>();
        let cfg = state.config().transcription;
        if !cfg.enabled {
            return Err("transcription is turned off (Settings → Transcription)".into());
        }
        if !self.model_ready() {
            return Err("the speech model isn't downloaded (Settings → Transcription)".into());
        }
        state.ws()?;
        let mut slot = self.recording.lock().map_err(err)?;
        if slot.is_some() {
            return Err("already recording".into());
        }
        let mut sources = Vec::new();
        if cfg.microphone {
            sources.push(Source::Microphone);
        }
        if cfg.system_audio {
            sources.push(Source::System);
        }
        if sources.is_empty() {
            return Err("choose what to record: the microphone, system audio or both".into());
        }
        self.use_bundled_metallib(app);
        let (tx, rx) = mpsc::channel();
        let capture = capture::start(&sources, tx)?;
        let pending_secs = Arc::new(Mutex::new(0.0));
        *slot = Some(Recording {
            capture,
            started: Instant::now(),
            started_at: Local::now(),
            sources: sources.clone(),
            stopped: None,
            pending_secs: pending_secs.clone(),
        });
        drop(slot);

        let worker_app = app.clone();
        let language = cfg.language.clone();
        std::thread::Builder::new()
            .name("nodio-transcribe".into())
            .spawn(move || worker(&worker_app, &rx, language.as_str(), &pending_secs))
            .map_err(err)?;
        // A one-second tick keeps the status fresh for the floating window and the UI.
        let tick_app = app.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let me = &tick_app.state::<AppState>().transcribe;
                if !me.is_active() {
                    break;
                }
                me.emit(&tick_app);
            }
        });
        open_recorder(app);
        self.emit(app);
        Ok(self.status())
    }

    /// Stops recording; the rest of the audio is transcribed and the note saved in the
    /// background.
    pub fn stop(&self, app: &AppHandle) -> Status {
        let capture = {
            let Ok(mut slot) = self.recording.lock() else {
                return self.status();
            };
            match slot.as_mut() {
                Some(r) if r.stopped.is_none() => {
                    r.stopped = Some(r.started.elapsed());
                    // Stopped outside the lock: it waits for the capture thread.
                    Some(std::mem::replace(&mut r.capture, capture::Capture::idle()))
                }
                _ => None,
            }
        };
        if let Some(mut c) = capture {
            c.stop();
        }
        self.emit(app);
        self.status()
    }

    /// Ends the recording session (after the transcript is saved or the worker failed).
    fn finish(&self, app: &AppHandle) {
        if let Ok(mut slot) = self.recording.lock() {
            *slot = None;
        }
        close_recorder(app);
        self.emit(app);
    }

    /// The Metal library shipped in the app bundle (`Contents/Resources/mlx.metallib`); dev
    /// builds use the one MLX was built with.
    fn use_bundled_metallib(&self, app: &AppHandle) {
        if self.metallib_set.swap(true, Ordering::Relaxed) {
            return;
        }
        if let Ok(dir) = app.path().resource_dir() {
            let lib = dir.join("mlx.metallib");
            if lib.is_file()
                && let Err(e) = nodio_whisper::set_metallib_path(&lib)
            {
                eprintln!("nodio: {e}");
            }
        }
    }

    /// Shows the floating recorder while nodio's window isn't the active one.
    pub fn main_focus_changed(&self, app: &AppHandle, focused: bool) {
        if !self.is_active() {
            return;
        }
        if let Some(w) = app.get_webview_window(RECORDER) {
            let _ = if focused { w.hide() } else { w.show() };
        }
    }
}

/// Loads the model, transcribes windows as they fill while recording and the rest after
/// Stop, then saves the transcript.
fn worker(
    app: &AppHandle,
    rx: &mpsc::Receiver<capture::Event>,
    language: &str,
    pending: &Mutex<f64>,
) {
    let me = &app.state::<AppState>().transcribe;
    let set_pending = |s: f64| {
        if let Ok(mut p) = pending.lock() {
            *p = s;
        }
    };
    let whisper = match nodio_whisper::Whisper::load(&model::dir()) {
        Ok(w) => Some(w),
        Err(e) => {
            crate::commands::notice(
                app,
                format!("Couldn't load the speech model: {e}"),
                "error",
                None,
            );
            None
        }
    };
    let Some(whisper) = whisper else {
        // Keep the capture from blocking on a full channel, then end.
        let _ = me.stop(app);
        me.finish(app);
        return;
    };
    let mut session = nodio_whisper::Session::new(Some(language));
    let mut segments: Vec<Segment> = Vec::new();
    let mut failed: Option<String> = None;
    let step = |session: &mut nodio_whisper::Session,
                finishing: bool,
                segments: &mut Vec<Segment>,
                failed: &mut Option<String>| {
        if failed.is_some() {
            return;
        }
        match session.step(&whisper, finishing) {
            Ok(s) => segments.extend(s),
            Err(e) => *failed = Some(e),
        }
    };
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(capture::Event::Audio(samples)) => session.push(&samples),
            Ok(capture::Event::MicrophoneSilent) => crate::commands::notice(
                app,
                "The microphone records only silence — check System Settings → Privacy & Security → Microphone",
                "error",
                None,
            ),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if session.ready(false) {
            step(&mut session, false, &mut segments, &mut failed);
            nodio_whisper::release_memory();
        }
        set_pending(session.pending_secs());
    }
    while session.ready(true) && failed.is_none() {
        set_pending(session.pending_secs());
        me.emit(app);
        step(&mut session, true, &mut segments, &mut failed);
    }
    set_pending(0.0);
    drop(whisper);
    nodio_whisper::release_memory();

    let (started_at, duration, sources) = me
        .recording
        .lock()
        .ok()
        .and_then(|r| {
            r.as_ref().map(|r| {
                (
                    r.started_at,
                    r.stopped.unwrap_or_default(),
                    r.sources.clone(),
                )
            })
        })
        .unwrap_or_else(|| (Local::now(), Duration::ZERO, Vec::new()));
    if let Some(e) = &failed {
        crate::commands::notice(app, format!("Transcription failed: {e}"), "error", None);
    }
    match save(app, started_at, duration, &sources, &segments) {
        Ok(path) => {
            let _ = app.emit("transcribe://done", Done { path });
        }
        Err(e) => crate::commands::notice(
            app,
            format!("Couldn't save the transcript: {e}"),
            "error",
            None,
        ),
    }
    me.finish(app);
}

/// Writes the transcript as a new note in the meetings folder; returns its path.
fn save(
    app: &AppHandle,
    started_at: DateTime<Local>,
    duration: Duration,
    sources: &[Source],
    segments: &[Segment],
) -> Result<String, String> {
    let state = app.state::<AppState>();
    let ws = state.ws()?;
    let cfg = state.config().transcription;
    let folder = config::NotesCfg::folder(&cfg.folder);
    let title = format!("Recording {}", started_at.format("%Y-%m-%d %H:%M"));
    let text = transcript_markdown(&title, started_at, duration, sources, segments);
    let path = fs_ops::create_note_titled(&ws.root, &folder, &title, Some(&text))?;
    ws.rescan();
    Ok(path)
}

/// `1:02:03` or `02:03`.
fn clock(secs: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "seconds ≥ 0"
    )]
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

/// A paragraph ends after a pause this long, or once it spans this many seconds.
const PARAGRAPH_PAUSE: f64 = 2.0;
const PARAGRAPH_SPAN: f64 = 60.0;

/// The transcript note: a heading, when and what was recorded, then paragraphs of the
/// transcript, each with the time it starts at.
pub fn transcript_markdown(
    title: &str,
    started_at: DateTime<Local>,
    duration: Duration,
    sources: &[Source],
    segments: &[Segment],
) -> String {
    let ended = started_at + chrono::Duration::from_std(duration).unwrap_or_default();
    let minutes = duration.as_secs().div_ceil(60).max(1);
    let what = match sources {
        [] => String::new(),
        [one] => format!(" · {}", one.label()),
        _ => format!(
            " · {}",
            sources
                .iter()
                .map(|s| s.label())
                .collect::<Vec<_>>()
                .join(" and ")
        ),
    };
    let mut out = format!(
        "# {title}\n\nRecorded {}–{} · {minutes} min{what}\n\n",
        started_at.format("%H:%M"),
        ended.format("%H:%M"),
    );
    if segments.is_empty() {
        out.push_str("_No speech was recognized._\n");
        return out;
    }
    let mut para: Vec<&str> = Vec::new();
    let mut para_start = 0.0;
    let mut last_end = 0.0;
    let flush = |out: &mut String, para: &mut Vec<&str>, start: f64| {
        if !para.is_empty() {
            let _ = write!(out, "**{}** {}\n\n", clock(start), para.join(" "));
            para.clear();
        }
    };
    for s in segments {
        if !para.is_empty()
            && (s.start - last_end > PARAGRAPH_PAUSE || s.start - para_start > PARAGRAPH_SPAN)
        {
            flush(&mut out, &mut para, para_start);
        }
        if para.is_empty() {
            para_start = s.start;
        }
        para.push(s.text.as_str());
        last_end = s.end;
    }
    flush(&mut out, &mut para, para_start);
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

fn open_recorder(app: &AppHandle) {
    if app.get_webview_window(RECORDER).is_some() {
        return;
    }
    let (w, h) = RECORDER_SIZE;
    let mut builder = tauri::WebviewWindowBuilder::new(
        app,
        RECORDER,
        tauri::WebviewUrl::App(PathBuf::from("index.html")),
    )
    .title("nodio — Recording")
    .inner_size(w, h)
    .resizable(false)
    .decorations(false)
    .transparent(true)
    // The native shadow follows the pill (the window is transparent) and isn't clipped by it.
    .shadow(true)
    .always_on_top(true)
    .visible_on_all_workspaces(true)
    .skip_taskbar(true)
    .focused(false)
    .visible(false);
    // Top right of the screen nodio is on, below the menu bar.
    let monitor = app
        .get_webview_window("main")
        .and_then(|m| m.current_monitor().ok().flatten());
    if let Some(m) = monitor {
        let scale = m.scale_factor();
        let size = m.size().to_logical::<f64>(scale);
        let pos = m.position().to_logical::<f64>(scale);
        builder = builder.position(pos.x + size.width - w - 16.0, pos.y + 40.0);
    }
    match builder.build() {
        Ok(win) => {
            let main_focused = app.get_webview_window("main").is_some_and(|m| {
                m.is_focused().unwrap_or(false) && m.is_visible().unwrap_or(false)
            });
            if !main_focused {
                let _ = win.show();
            }
        }
        Err(e) => eprintln!("nodio: recorder window: {e}"),
    }
}

fn close_recorder(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(RECORDER) {
        let _ = w.destroy();
    }
}

/// The System Settings pane where the user lets nodio record: `"microphone"` (Privacy &
/// Security → Microphone) or `"system_audio"` (Screen & System Audio Recording).
pub fn privacy_settings_url(pane: &str) -> Option<&'static str> {
    match pane {
        "microphone" => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
        }
        "system_audio" => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        }
        _ => None,
    }
}

/// Settings may turn transcription on only with the model in place.
pub fn sanitize(cfg: &mut TranscriptionCfg, model_ready: bool) {
    if !model_ready {
        cfg.enabled = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;

    fn seg(start: f64, end: f64, text: &str) -> Segment {
        Segment {
            start,
            end,
            text: text.into(),
            language: "en",
        }
    }

    fn at() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 10, 14, 30, 0).unwrap()
    }

    #[test]
    fn transcript_groups_segments_into_timed_paragraphs() {
        let md = transcript_markdown(
            "Recording 2026-12-10 14:30",
            at(),
            Duration::from_secs(42 * 60 + 5),
            &[Source::Microphone, Source::System],
            &[
                seg(0.0, 2.0, "Good morning everyone."),
                seg(2.2, 5.0, "Let's start."),
                seg(9.0, 12.0, "First, the release."),
                seg(75.0, 80.0, "Questions?"),
            ],
        );
        assert_eq!(
            md,
            "# Recording 2026-12-10 14:30\n\n\
             Recorded 14:30–15:12 · 43 min · microphone and system audio\n\n\
             **00:00** Good morning everyone. Let's start.\n\n\
             **00:09** First, the release.\n\n\
             **01:15** Questions?\n"
        );
    }

    #[test]
    fn long_monologues_are_split_every_minute() {
        let segs: Vec<Segment> = (0..30)
            .map(|i| seg(f64::from(i) * 4.0, f64::from(i) * 4.0 + 4.0, "word"))
            .collect();
        let md = transcript_markdown(
            "T",
            at(),
            Duration::from_secs(120),
            &[Source::Microphone],
            &segs,
        );
        assert!(md.contains("· microphone\n"));
        assert_eq!(md.matches("**").count() / 2, 2, "{md}");
        assert!(md.contains("**01:04** word"), "{md}");
    }

    #[test]
    fn empty_transcript_says_so() {
        let md = transcript_markdown("T", at(), Duration::from_secs(5), &[Source::System], &[]);
        assert!(md.ends_with("_No speech was recognized._\n"));
        assert!(md.contains("Recorded 14:30–14:30 · 1 min · system audio"));
    }

    #[test]
    fn privacy_panes_are_fixed() {
        assert!(
            privacy_settings_url("microphone")
                .unwrap()
                .ends_with("Privacy_Microphone")
        );
        assert!(
            privacy_settings_url("system_audio")
                .unwrap()
                .ends_with("Privacy_ScreenCapture")
        );
        assert_eq!(privacy_settings_url("https://example.com"), None);
    }

    #[test]
    fn clock_formats() {
        assert_eq!(clock(0.0), "00:00");
        assert_eq!(clock(75.4), "01:15");
        assert_eq!(clock(3723.0), "1:02:03");
    }

    #[test]
    fn transcription_needs_the_model() {
        let mut c = TranscriptionCfg {
            enabled: true,
            ..TranscriptionCfg::default()
        };
        sanitize(&mut c, false);
        assert!(!c.enabled);
        c.enabled = true;
        sanitize(&mut c, true);
        assert!(c.enabled);
    }
}
