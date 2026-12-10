//! Audio front end, in plain Rust: Whisper's STFT frames and mel filterbank, and a streaming
//! resampler from a device's rate to Whisper's 16 kHz mono.

use std::f64::consts::PI;

/// Whisper's input rate.
pub const SAMPLE_RATE: usize = 16_000;
pub const N_FFT: usize = 400;
pub const HOP: usize = 160;
/// One window of the model: 30 s.
pub const CHUNK_SAMPLES: usize = 30 * SAMPLE_RATE;
/// Mel frames in a window (100 per second).
pub const CHUNK_FRAMES: usize = CHUNK_SAMPLES / HOP;
/// FFT bins of a frame.
pub const BINS: usize = N_FFT / 2 + 1;

/// The Hann-windowed STFT frames of one window: `samples` padded (or cut) to 30 s, reflected at
/// both ends like `torch.stft(center=True)`, `CHUNK_FRAMES` rows of `N_FFT` values (the STFT's
/// last frame is dropped, as Whisper does).
pub fn frames(samples: &[f32]) -> Vec<f32> {
    let mut audio = vec![0.0f32; CHUNK_SAMPLES];
    let n = samples.len().min(CHUNK_SAMPLES);
    audio[..n].copy_from_slice(&samples[..n]);
    let pad = N_FFT / 2;
    let mut padded = Vec::with_capacity(CHUNK_SAMPLES + 2 * pad);
    padded.extend((1..=pad).rev().map(|i| audio[i]));
    padded.extend_from_slice(&audio);
    padded.extend(
        (CHUNK_SAMPLES - 1 - pad..CHUNK_SAMPLES - 1)
            .rev()
            .map(|i| audio[i]),
    );
    let window = hann();
    let mut out = Vec::with_capacity(CHUNK_FRAMES * N_FFT);
    for f in 0..CHUNK_FRAMES {
        let start = f * HOP;
        out.extend(
            padded[start..start + N_FFT]
                .iter()
                .zip(&window)
                .map(|(x, w)| x * w),
        );
    }
    out
}

/// A periodic Hann window of `N_FFT` points (`torch.hann_window`).
fn hann() -> Vec<f32> {
    (0..N_FFT)
        .map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / N_FFT as f64).cos()) as f32)
        .collect()
}

/// Slaney-style mel scale (librosa's default, `htk=False`).
fn hz_to_mel(f: f64) -> f64 {
    let f_sp = 200.0 / 3.0;
    let min_log_hz = 1000.0;
    let min_log_mel = min_log_hz / f_sp;
    let logstep = 6.4f64.ln() / 27.0;
    if f >= min_log_hz {
        min_log_mel + (f / min_log_hz).ln() / logstep
    } else {
        f / f_sp
    }
}

fn mel_to_hz(m: f64) -> f64 {
    let f_sp = 200.0 / 3.0;
    let min_log_hz = 1000.0;
    let min_log_mel = min_log_hz / f_sp;
    let logstep = 6.4f64.ln() / 27.0;
    if m >= min_log_mel {
        min_log_hz * (logstep * (m - min_log_mel)).exp()
    } else {
        f_sp * m
    }
}

/// The mel filterbank Whisper was trained with (`librosa.filters.mel(sr=16000, n_fft=400,
/// n_mels)`, Slaney-normalized), as `BINS` rows of `n_mels` weights: ready to multiply the
/// power spectrum (`frames × BINS`) from the right.
pub fn mel_filters(n_mels: usize) -> Vec<f32> {
    let sr = SAMPLE_RATE as f64;
    let fft_freqs: Vec<f64> = (0..BINS).map(|i| i as f64 * sr / N_FFT as f64).collect();
    let (lo, hi) = (hz_to_mel(0.0), hz_to_mel(sr / 2.0));
    let mel_f: Vec<f64> = (0..n_mels + 2)
        .map(|i| mel_to_hz(lo + (hi - lo) * i as f64 / (n_mels + 1) as f64))
        .collect();
    let mut out = vec![0.0f32; BINS * n_mels];
    for m in 0..n_mels {
        let (left, center, right) = (mel_f[m], mel_f[m + 1], mel_f[m + 2]);
        let enorm = 2.0 / (right - left);
        for (b, &f) in fft_freqs.iter().enumerate() {
            let lower = (f - left) / (center - left);
            let upper = (right - f) / (right - center);
            let w = lower.min(upper).max(0.0);
            out[b * n_mels + m] = (w * enorm) as f32;
        }
    }
    out
}

/// Root mean square of `samples`.
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

/// Streaming conversion of interleaved device audio to 16 kHz mono: channels are averaged and
/// the rate is changed with a windowed-sinc low-pass filter (no aliasing from 48 kHz devices).
pub struct Resampler {
    channels: usize,
    /// Input samples per output sample.
    step: f64,
    /// Position of the next output sample in `buf`, in input samples.
    pos: f64,
    /// Mono input not consumed yet (with `HALF` samples of history before `pos`).
    buf: Vec<f32>,
    /// Low-pass cutoff relative to the input rate.
    cutoff: f64,
}

/// Filter half-width, in input samples.
const HALF: usize = 16;

impl Resampler {
    pub fn new(rate: u32, channels: u16) -> Resampler {
        let step = f64::from(rate) / SAMPLE_RATE as f64;
        Resampler {
            channels: usize::from(channels.max(1)),
            step,
            pos: HALF as f64,
            buf: vec![0.0; HALF],
            // Just below the output's Nyquist frequency (8 kHz), never above the input's.
            cutoff: (0.45 / step).min(0.5),
        }
    }

    /// Feeds interleaved samples; returns the 16 kHz mono samples they complete.
    pub fn process(&mut self, interleaved: &[f32]) -> Vec<f32> {
        let ch = self.channels;
        let inv = 1.0 / ch as f32;
        self.buf.extend(
            interleaved
                .chunks_exact(ch)
                .map(|frame| frame.iter().sum::<f32>() * inv),
        );
        let mut out =
            Vec::with_capacity((interleaved.len() as f64 / ch as f64 / self.step) as usize + 1);
        while self.pos + (HALF as f64) < self.buf.len() as f64 {
            let center = self.pos.floor() as usize;
            let frac = self.pos - center as f64;
            let mut acc = 0.0f64;
            let mut norm = 0.0f64;
            for k in 0..2 * HALF {
                let idx = center + k + 1 - HALF;
                let dist = (k as f64 + 1.0 - HALF as f64) - frac;
                let arg = 2.0 * self.cutoff * dist;
                let sinc = if arg.abs() < 1e-9 {
                    1.0
                } else {
                    (PI * arg).sin() / (PI * arg)
                };
                // Blackman window over the filter span.
                let span = (dist + HALF as f64) / (2.0 * HALF as f64);
                let window = 0.42 - 0.5 * (2.0 * PI * span).cos() + 0.08 * (4.0 * PI * span).cos();
                let tap = sinc * window;
                acc += f64::from(self.buf[idx]) * tap;
                norm += tap;
            }
            out.push(if norm.abs() > 1e-12 {
                (acc / norm) as f32
            } else {
                0.0
            });
            self.pos += self.step;
        }
        // Keep only what the next outputs need.
        let keep_from = (self.pos.floor() as usize).saturating_sub(HALF);
        if keep_from > 0 {
            self.buf.drain(..keep_from);
            self.pos -= keep_from as f64;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_have_whisper_shape() {
        let f = frames(&[0.5; 1000]);
        assert_eq!(f.len(), CHUNK_FRAMES * N_FFT);
        // The first frame is centred on sample 0: its middle holds sample 0 times the window peak.
        assert!((f[N_FFT / 2] - 0.5).abs() < 1e-6);
        // Past the audio everything is silence.
        assert!(f[(CHUNK_FRAMES - 1) * N_FFT..].iter().all(|&x| x == 0.0));
    }

    #[test]
    fn mel_scale_round_trips() {
        for f in [0.0, 300.0, 999.0, 1000.0, 4000.0, 8000.0] {
            assert!((mel_to_hz(hz_to_mel(f)) - f).abs() < 1e-6, "{f}");
        }
        assert!((hz_to_mel(1000.0) - 15.0).abs() < 1e-9);
    }

    #[test]
    fn mel_filters_match_whisper_assets() {
        // Values of OpenAI's mel_filters.npz (mel_128, shape [mel][bin]).
        let m = mel_filters(128);
        let at = |mel: usize, bin: usize| m[bin * 128 + mel];
        for (mel, bin, want) in [
            (0, 1, 0.012_373_987),
            (1, 1, 0.030_392_565),
            (34, 21, 0.003_254_406),
            (62, 41, 0.018_355_422),
            (79, 60, 0.001_199_894),
            (91, 80, 0.000_023_252),
            (100, 100, 0.002_578_351),
            (113, 142, 0.001_524_589),
            (124, 180, 0.003_584_302),
            (1, 2, 0.0),
            (127, 200, 0.0),
        ] {
            assert!(
                (at(mel, bin) - want).abs() < 1e-6,
                "{mel},{bin}: {}",
                at(mel, bin)
            );
        }
        assert_eq!(m.iter().filter(|w| **w > 0.0).count(), 394);
        let sum: f32 = m.iter().sum();
        assert!((sum - 3.190_985_5).abs() < 1e-4, "{sum}");
        assert!(m.iter().all(|w| *w >= 0.0));
    }

    #[test]
    fn rms_of_a_square_wave() {
        assert!((rms(&[0.5, -0.5, 0.5, -0.5]) - 0.5).abs() < 1e-6);
        assert!(rms(&[]).abs() < f32::EPSILON);
    }

    fn tone(rate: u32, hz: f64, secs: f64, channels: usize) -> Vec<f32> {
        let n = (f64::from(rate) * secs) as usize;
        (0..n)
            .flat_map(|i| {
                let v = (2.0 * PI * hz * i as f64 / f64::from(rate)).sin() as f32;
                std::iter::repeat_n(v, channels)
            })
            .collect()
    }

    #[test]
    fn resampler_keeps_speech_and_drops_alias() {
        // 1 kHz passes, 12 kHz (above the 8 kHz output Nyquist) is filtered out.
        let mut r = Resampler::new(48_000, 2);
        let mut out = Vec::new();
        for chunk in tone(48_000, 1000.0, 1.0, 2).chunks(960) {
            out.extend(r.process(chunk));
        }
        assert!(out.len().abs_diff(16_000) < 40, "{}", out.len());
        let steady = &out[1000..15_000];
        assert!(
            (rms(steady) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02,
            "{}",
            rms(steady)
        );

        let mut r = Resampler::new(48_000, 1);
        let out = r.process(&tone(48_000, 12_000.0, 1.0, 1));
        assert!(
            rms(&out[1000..15_000]) < 0.02,
            "{}",
            rms(&out[1000..15_000])
        );
    }

    #[test]
    fn resampler_handles_odd_rates_and_chunks() {
        let mut r = Resampler::new(44_100, 1);
        let input = tone(44_100, 440.0, 2.0, 1);
        let mut out = Vec::new();
        for chunk in input.chunks(333) {
            out.extend(r.process(chunk));
        }
        assert!(out.len().abs_diff(32_000) < 40, "{}", out.len());
        let steady = &out[1000..31_000];
        assert!((rms(steady) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02);
    }
}
