//! Recording: the microphone and the system's sound output (Core Audio process tap, the sound
//! of Zoom, Google Meet, … — macOS 14.4+), each converted to 16 kHz mono and mixed into one
//! stream for the transcriber. The streams live on their own thread (cpal streams aren't `Send`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{SampleFormat, SizedSample};
use nodio_whisper::audio::{Resampler, SAMPLE_RATE};

/// Where sound is recorded from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Microphone,
    System,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Microphone => "microphone",
            Source::System => "system audio",
        }
    }
}

/// A running recording; dropping it (or [`Capture::stop`]) ends it, after which the receiver
/// gets the last samples and then disconnects.
pub struct Capture {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// A capture that records nothing (stands in for one that was stopped).
    pub fn idle() -> Capture {
        Capture {
            stop: Arc::new(AtomicBool::new(true)),
            thread: None,
        }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What the recording thread reports besides audio.
pub enum Event {
    Audio(Vec<f32>),
    /// The microphone delivered only digital silence for a while: usually no permission.
    MicrophoneSilent,
}

type Buffer = Arc<Mutex<Vec<f32>>>;

/// Starts recording `sources`; mixed 16 kHz mono audio arrives on `tx` about every 100 ms.
/// Fails when no source could be opened (the error names them).
pub fn start(sources: &[Source], tx: mpsc::Sender<Event>) -> Result<Capture, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    let sources = sources.to_vec();
    let stop_flag = stop.clone();
    let thread = std::thread::Builder::new()
        .name("nodio-capture".into())
        .spawn(move || run(&sources, &tx, &stop_flag, &ready_tx))
        .map_err(|e| e.to_string())?;
    match ready_rx.recv_timeout(Duration::from_secs(15)) {
        Ok(Ok(())) => Ok(Capture {
            stop,
            thread: Some(thread),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            Err("the audio devices didn't respond".into())
        }
    }
}

fn run(
    sources: &[Source],
    tx: &mpsc::Sender<Event>,
    stop: &AtomicBool,
    ready: &mpsc::Sender<Result<(), String>>,
) {
    let host = cpal::default_host();
    let mut streams = Vec::new();
    let mut buffers: Vec<(Source, Buffer)> = Vec::new();
    let mut errors = Vec::new();
    for &source in sources {
        let buf: Buffer = Arc::new(Mutex::new(Vec::new()));
        match open(&host, source, buf.clone()) {
            Ok(stream) => {
                streams.push(stream);
                buffers.push((source, buf));
            }
            Err(e) => errors.push(format!("{}: {e}", source.label())),
        }
    }
    if streams.is_empty() {
        let _ = ready.send(Err(if errors.is_empty() {
            "nothing to record".into()
        } else {
            errors.join("; ")
        }));
        return;
    }
    let _ = ready.send(Ok(()));

    let started = Instant::now();
    let mut mic_heard = false;
    let mut mic_warned = false;
    let mut pending: Vec<Vec<f32>> = vec![Vec::new(); buffers.len()];
    loop {
        let stopping = stop.load(Ordering::Relaxed);
        if stopping {
            // Let the devices deliver what they hold, then close them.
            std::thread::sleep(Duration::from_millis(60));
            drop(std::mem::take(&mut streams));
        }
        for (i, (source, buf)) in buffers.iter().enumerate() {
            let mut b = buf
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *source == Source::Microphone && !mic_heard {
                mic_heard = b.iter().any(|s| *s != 0.0);
            }
            pending[i].append(&mut b);
        }
        if !mic_heard
            && !mic_warned
            && sources.contains(&Source::Microphone)
            && started.elapsed() > Duration::from_secs(4)
        {
            mic_warned = true;
            let _ = tx.send(Event::MicrophoneSilent);
        }
        let mixed = mix(&mut pending, if stopping { 0 } else { MAX_LAG });
        if !mixed.is_empty() && tx.send(Event::Audio(mixed)).is_err() {
            return;
        }
        if stopping {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// How far one source may run ahead of the other before the late one is padded with silence
/// (a source that stalls or delivers nothing, e.g. a tap while nothing plays).
const MAX_LAG: usize = SAMPLE_RATE / 2;

/// Mixes the sources' pending samples: the part all of them have (or, when one lags by more
/// than `max_lag`, the leader's samples with silence for the late one). `max_lag` 0 flushes
/// everything.
fn mix(pending: &mut [Vec<f32>], max_lag: usize) -> Vec<f32> {
    let longest = pending.iter().map(Vec::len).max().unwrap_or(0);
    let shortest = pending.iter().map(Vec::len).min().unwrap_or(0);
    let n = if max_lag == 0 {
        longest
    } else if longest - shortest > max_lag {
        longest - max_lag / 2
    } else {
        shortest
    };
    if n == 0 {
        return Vec::new();
    }
    let mut out = vec![0.0f32; n];
    for p in pending.iter_mut() {
        let take = n.min(p.len());
        for (o, s) in out.iter_mut().zip(p.drain(..take)) {
            *o += s;
        }
    }
    for o in &mut out {
        *o = o.clamp(-1.0, 1.0);
    }
    out
}

/// Records a source for a moment and discards the sound: on first use macOS then asks for
/// access to it and lists nodio in System Settings (system audio has no other way to ask).
pub fn probe(source: Source) -> Result<(), String> {
    let host = cpal::default_host();
    let stream = open(&host, source, Buffer::default())?;
    std::thread::sleep(Duration::from_millis(1500));
    drop(stream);
    Ok(())
}

fn open(host: &cpal::Host, source: Source, buf: Buffer) -> Result<cpal::Stream, String> {
    let (device, config) = match source {
        Source::Microphone => {
            let d = host.default_input_device().ok_or("no microphone found")?;
            let c = d.default_input_config().map_err(|e| e.to_string())?;
            (d, c)
        }
        // An input stream on an output device records what it plays (cpal creates a process
        // tap and a private aggregate device for it).
        Source::System => {
            let d = host
                .default_output_device()
                .ok_or("no sound output device found")?;
            let c = d.default_output_config().map_err(|e| e.to_string())?;
            (d, c)
        }
    };
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, &config, buf),
        SampleFormat::I16 => build::<i16>(&device, &config, buf),
        SampleFormat::I32 => build::<i32>(&device, &config, buf),
        SampleFormat::U16 => build::<u16>(&device, &config, buf),
        SampleFormat::F64 => build::<f64>(&device, &config, buf),
        other => Err(format!("unsupported sample format {other}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    buf: Buffer,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: cpal::FromSample<T>,
{
    let mut resampler = Resampler::new(config.sample_rate, config.channels);
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_input_stream::<T, _, _>(
            *config,
            move |data: &[T], _| {
                scratch.clear();
                scratch.extend(data.iter().map(|s| cpal::Sample::to_sample::<f32>(*s)));
                let out = resampler.process(&scratch);
                if let Ok(mut b) = buf.lock() {
                    b.extend_from_slice(&out);
                }
            },
            |e| eprintln!("nodio: audio stream error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_what_both_sources_have() {
        let mut p = vec![vec![0.25; 100], vec![0.5; 60]];
        let out = mix(&mut p, MAX_LAG);
        assert_eq!(out.len(), 60);
        assert!(out.iter().all(|s| (*s - 0.75).abs() < 1e-6));
        assert_eq!(p[0].len(), 40);
        assert_eq!(p[1], Vec::<f32>::new());
    }

    #[test]
    fn a_stalled_source_is_padded_with_silence() {
        let mut p = vec![vec![0.25; MAX_LAG + 100], Vec::new()];
        let out = mix(&mut p, MAX_LAG);
        assert_eq!(out.len(), MAX_LAG / 2 + 100);
        assert!(out.iter().all(|s| (*s - 0.25).abs() < 1e-6));
        assert_eq!(p[0].len(), MAX_LAG / 2);
    }

    #[test]
    fn flushing_takes_everything_and_clamps() {
        let mut p = vec![vec![0.9; 10], vec![0.9; 4]];
        let out = mix(&mut p, 0);
        assert_eq!(out.len(), 10);
        assert!((out[0] - 1.0).abs() < 1e-6, "clamped");
        assert!((out[9] - 0.9).abs() < 1e-6);
        assert!(p.iter().all(Vec::is_empty));
        assert_eq!(mix(&mut p, MAX_LAG), Vec::<f32>::new());
    }

    #[test]
    fn a_single_source_passes_through() {
        let mut p = vec![vec![0.1; 1600]];
        assert_eq!(mix(&mut p, MAX_LAG).len(), 1600);
    }
}
