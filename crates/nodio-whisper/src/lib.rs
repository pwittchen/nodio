//! Local speech-to-text for nodio: Whisper running on Apple's MLX (Metal), from the
//! `mlx-community` conversions of the weights. No I/O besides loading a model directory.
//!
//! A [`Session`] takes 16 kHz mono audio as it is recorded and turns every complete 30 s
//! window into timed [`Segment`]s, so a long recording is mostly transcribed by the time it
//! stops; [`Session::step`] with `finishing` then transcribes the rest.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    // Errors are messages shown to the user as they are.
    clippy::missing_errors_doc
)]

pub mod audio;
pub mod decode;
mod model;
pub mod tokenizer;

use std::path::Path;

use decode::Rng;
pub use model::Dims;
use model::{Model, Result};
use tokenizer::Tokenizer;

use audio::{CHUNK_SAMPLES, HOP, SAMPLE_RATE};

/// Files of a model directory.
pub const CONFIG_FILE: &str = "config.json";
pub const WEIGHTS_FILE: &str = "weights.safetensors";
pub const VOCAB_FILE: &str = "multilingual.tiktoken";

/// Below this level (RMS, about −66 dBFS) a window is silence and isn't decoded: Whisper
/// tends to invent text ("Thank you.") for silence.
const SILENCE_RMS: f32 = 0.0005;
/// The final piece of a recording shorter than this is dropped.
const MIN_TAIL: usize = SAMPLE_RATE / 5;
const TEMPERATURES: [f32; 6] = [0.0, 0.2, 0.4, 0.6, 0.8, 1.0];
const COMPRESSION_RATIO_THRESHOLD: f32 = 2.4;
const LOGPROB_THRESHOLD: f32 = -1.0;
const NO_SPEECH_THRESHOLD: f32 = 0.6;

/// Tells MLX where its Metal library is (an app bundle ships it as a resource). Call before
/// [`Whisper::load`].
pub fn set_metallib_path(path: &Path) -> Result<()> {
    let p = path.to_str().ok_or("metallib path is not UTF-8")?;
    mlx_rs::metal::set_metallib_path(p).map_err(|e| e.to_string())
}

/// Returns the memory MLX keeps cached for reuse to the system.
pub fn release_memory() {
    let _ = mlx_rs::memory::clear_cache();
}

/// A piece of the transcript, timed from the start of the session.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// The language Whisper heard (`"pl"`).
    pub language: &'static str,
}

pub struct Whisper {
    model: Model,
    tok: Tokenizer,
}

struct Decoded {
    tokens: Vec<u32>,
    avg_logprob: f32,
    no_speech: f32,
    compression: f32,
}

impl Whisper {
    /// Loads a model directory ([`CONFIG_FILE`], [`WEIGHTS_FILE`], [`VOCAB_FILE`]).
    pub fn load(dir: &Path) -> Result<Whisper> {
        let model = Model::load(dir)?;
        let vocab = std::fs::read_to_string(dir.join(VOCAB_FILE)).map_err(|e| e.to_string())?;
        let n_vocab = u32::try_from(model.dims.n_vocab).map_err(|e| e.to_string())?;
        let tok = Tokenizer::parse(&vocab, n_vocab)?;
        Ok(Whisper { model, tok })
    }

    pub fn dims(&self) -> Dims {
        self.model.dims
    }

    /// The most likely language of a window's audio.
    fn detect_language(&self, features: &mlx_rs::Array) -> Result<u32> {
        let sp = self.tok.special;
        let mut cache = self.model.cache(features)?;
        let logits = self.model.decode(&[sp.sot], &mut cache, &[0])?;
        let l = &logits[0];
        let first = sp.first_language as usize;
        let (best, _) = l[first..first + sp.languages as usize]
            .iter()
            .enumerate()
            .fold(
                (0, f32::NEG_INFINITY),
                |b, (i, &v)| if v > b.1 { (i, v) } else { b },
            );
        Ok(sp.first_language + u32::try_from(best).unwrap_or(0))
    }

    fn decode(
        &self,
        features: &mlx_rs::Array,
        prompt: &[u32],
        language: u32,
        temperature: f32,
        rng: &mut Rng,
    ) -> Result<Decoded> {
        let sp = self.tok.special;
        let ctx = usize::try_from(self.model.dims.n_text_ctx).map_err(|e| e.to_string())?;
        let mut init = Vec::with_capacity(ctx);
        if !prompt.is_empty() {
            init.push(sp.start_of_prev);
            init.extend_from_slice(&prompt[prompt.len().saturating_sub(ctx / 2 - 1)..]);
        }
        let sot_index = init.len();
        init.extend([sp.sot, language, sp.transcribe]);
        let mut cache = self.model.cache(features)?;
        let first = self
            .model
            .decode(&init, &mut cache, &[sot_index, init.len() - 1])?;
        let no_speech = decode::log_softmax(&first[0])[sp.no_speech as usize].exp();
        let mut logits = first.into_iter().nth(1).unwrap_or_default();
        let mut tokens = Vec::new();
        let mut sum_logprob = 0.0f32;
        for _ in 0..ctx / 2 {
            decode::filter_logits(&mut logits, &tokens, &sp);
            let token = decode::pick(&logits, temperature, rng);
            sum_logprob += decode::log_softmax(&logits)[token as usize];
            if token == sp.eot {
                break;
            }
            tokens.push(token);
            if usize::try_from(cache.len).unwrap_or(ctx) >= ctx {
                break;
            }
            logits = self
                .model
                .decode(&[token], &mut cache, &[0])?
                .into_iter()
                .next()
                .unwrap_or_default();
        }
        let text: Vec<u32> = tokens.iter().copied().filter(|&t| t < sp.eot).collect();
        let avg_logprob = sum_logprob / (tokens.len() + 1) as f32;
        Ok(Decoded {
            compression: decode::compression_ratio(&self.tok.decode(&text)),
            tokens,
            avg_logprob,
            no_speech,
        })
    }
}

/// A recording being transcribed.
pub struct Session {
    /// Audio not transcribed yet.
    audio: Vec<f32>,
    /// Samples before `audio[0]`.
    offset: usize,
    /// Text tokens of the transcript so far (conditions the next window).
    prompt: Vec<u32>,
    /// A fixed language code; `None` detects it in every window.
    language: Option<String>,
    rng: Rng,
}

impl Session {
    pub fn new(language: Option<&str>) -> Session {
        Session {
            audio: Vec::new(),
            offset: 0,
            prompt: Vec::new(),
            language: language.filter(|l| !l.is_empty()).map(str::to_string),
            rng: Rng::new(0x5EED),
        }
    }

    /// Adds recorded 16 kHz mono samples.
    pub fn push(&mut self, samples: &[f32]) {
        self.audio.extend_from_slice(samples);
    }

    /// Seconds of audio not transcribed yet.
    pub fn pending_secs(&self) -> f64 {
        self.audio.len() as f64 / SAMPLE_RATE as f64
    }

    /// Whether [`Session::step`] has work: a full window, or with `finishing` any audio left.
    pub fn ready(&self, finishing: bool) -> bool {
        self.audio.len() >= CHUNK_SAMPLES || (finishing && !self.audio.is_empty())
    }

    /// Transcribes the next window, if [`Session::ready`]; returns its segments.
    pub fn step(&mut self, w: &Whisper, finishing: bool) -> Result<Vec<Segment>> {
        if !self.ready(finishing) {
            return Ok(Vec::new());
        }
        let len = self.audio.len().min(CHUNK_SAMPLES);
        if len < MIN_TAIL {
            self.advance(len);
            return Ok(Vec::new());
        }
        let samples = &self.audio[..len];
        let frames_in_window = len / HOP;
        if audio::rms(samples) < SILENCE_RMS {
            self.advance(len);
            return Ok(Vec::new());
        }
        let mel = w.model.log_mel(&audio::frames(samples))?;
        let features = w.model.encode(&mel)?;
        let sp = w.tok.special;
        let language = match self.language.as_deref().and_then(|l| sp.language(l)) {
            Some(l) => l,
            None => w.detect_language(&features)?,
        };

        let mut best: Option<(Decoded, f32)> = None;
        for t in TEMPERATURES {
            let prompt = if t > 0.5 { &[][..] } else { &self.prompt[..] };
            let d = w.decode(&features, prompt, language, t, &mut self.rng)?;
            let silent = d.no_speech > NO_SPEECH_THRESHOLD && d.avg_logprob < LOGPROB_THRESHOLD;
            let fallback =
                d.compression > COMPRESSION_RATIO_THRESHOLD || d.avg_logprob < LOGPROB_THRESHOLD;
            let done = silent || !fallback;
            best = Some((d, t));
            if done {
                break;
            }
        }
        let Some((d, temperature)) = best else {
            return Ok(Vec::new());
        };
        if d.no_speech > NO_SPEECH_THRESHOLD && d.avg_logprob < LOGPROB_THRESHOLD {
            self.advance(len);
            return Ok(Vec::new());
        }

        let (pieces, advance_frames) = decode::split(&d.tokens, &sp, frames_in_window);
        let (base, window_secs) = (
            self.offset as f64 / SAMPLE_RATE as f64,
            len as f64 / SAMPLE_RATE as f64,
        );
        let code = sp.language_code(language).unwrap_or("en");
        let mut segments = Vec::new();
        for p in pieces {
            let text = w.tok.decode(&p.tokens).trim().to_string();
            if text.is_empty() {
                continue;
            }
            if temperature <= 0.5 {
                self.prompt.extend(&p.tokens);
            }
            segments.push(Segment {
                start: base + p.start.min(window_secs),
                end: base + p.end.min(window_secs),
                text,
                language: code,
            });
        }
        if temperature > 0.5 {
            self.prompt.clear();
        }
        // Never stall: a window that yields no progress is consumed whole.
        let advance = (advance_frames * HOP).min(len);
        self.advance(if advance == 0 { len } else { advance });
        Ok(segments)
    }

    fn advance(&mut self, samples: usize) {
        let n = samples.min(self.audio.len());
        self.audio.drain(..n);
        self.offset += n;
    }
}
