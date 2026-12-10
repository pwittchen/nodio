//! The model-independent half of decoding, as in the reference `decoding.py` / `transcribe.py`:
//! which tokens may come next (timestamp rules, suppressed tokens), sampling, how a decoded
//! window splits into timed segments, and the quality checks that trigger a retry.

use std::io::Write as _;

use crate::tokenizer::{SPACE, SUPPRESS, Special};

/// Up to 1 s of silence before the first word of a window (`max_initial_timestamp`).
const MAX_INITIAL_TIMESTAMP: u32 = 50;

/// Seconds per timestamp token.
pub const TIME_PRECISION: f64 = 0.02;

/// Masks the logits of the tokens that can't follow `sampled` (the tokens decoded so far in
/// this window, after the prompt).
pub fn filter_logits(logits: &mut [f32], sampled: &[u32], sp: &Special) {
    let ninf = f32::NEG_INFINITY;
    let tsb = sp.timestamp_begin as usize;
    let eot = sp.eot as usize;
    let mask = |range: std::ops::Range<usize>, logits: &mut [f32]| {
        let end = range.end.min(logits.len());
        for l in &mut logits[range.start.min(end)..end] {
            *l = ninf;
        }
    };

    // Never a blank first token or an empty transcript.
    if sampled.is_empty() {
        logits[SPACE as usize] = ninf;
        logits[eot] = ninf;
    }
    for &t in &SUPPRESS {
        logits[t as usize] = ninf;
    }
    for t in [
        sp.sot,
        sp.translate,
        sp.transcribe,
        sp.start_of_lm,
        sp.start_of_prev,
        sp.no_speech,
        sp.no_timestamps,
    ] {
        logits[t as usize] = ninf;
    }
    for t in sp.first_language..sp.first_language + sp.languages {
        logits[t as usize] = ninf;
    }

    // Timestamps come in pairs (end of one segment, start of the next), except right before
    // the end of text.
    let last_ts = sampled.last().is_some_and(|&t| sp.is_timestamp(t));
    let penultimate_ts = sampled.len() < 2 || sp.is_timestamp(sampled[sampled.len() - 2]);
    if last_ts {
        if penultimate_ts {
            mask(tsb..logits.len(), logits);
        } else {
            mask(0..eot, logits);
        }
    }
    // Timestamps never go back, and each segment lasts at least one step.
    if let Some(&last) = sampled.iter().rev().find(|&&t| sp.is_timestamp(t)) {
        let limit = if last_ts && !penultimate_ts {
            last
        } else {
            last + 1
        };
        mask(tsb..limit as usize, logits);
    }
    // A window starts with a timestamp, within its first second.
    if sampled.is_empty() {
        mask(0..tsb, logits);
        mask(
            tsb + MAX_INITIAL_TIMESTAMP as usize + 1..logits.len(),
            logits,
        );
    }
    // When a timestamp is likelier than any single text token, it's a timestamp.
    let lp = log_softmax(logits);
    let ts_lp = log_sum_exp(&lp[tsb..]);
    let text_max = lp[..tsb].iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if ts_lp > text_max {
        mask(0..tsb, logits);
    }
}

pub fn log_softmax(logits: &[f32]) -> Vec<f32> {
    let lse = log_sum_exp(logits);
    logits.iter().map(|l| l - lse).collect()
}

fn log_sum_exp(xs: &[f32]) -> f32 {
    let max = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if max == f32::NEG_INFINITY {
        return max;
    }
    let sum: f32 = xs.iter().map(|x| (x - max).exp()).sum();
    max + sum.ln()
}

/// The token to emit: the most likely one at temperature 0, else a sample from the softened
/// distribution.
pub fn pick(logits: &[f32], temperature: f32, rng: &mut Rng) -> u32 {
    let argmax = || {
        logits
            .iter()
            .enumerate()
            .fold((0usize, f32::NEG_INFINITY), |best, (i, &l)| {
                if l > best.1 { (i, l) } else { best }
            })
            .0
    };
    let i = if temperature <= 0.0 {
        argmax()
    } else {
        let scaled: Vec<f32> = logits.iter().map(|l| l / temperature).collect();
        let probs: Vec<f32> = log_softmax(&scaled).iter().map(|l| l.exp()).collect();
        let mut r = rng.next_f32();
        let mut chosen = None;
        for (i, p) in probs.iter().enumerate() {
            if *p <= 0.0 {
                continue;
            }
            r -= p;
            if r <= 0.0 {
                chosen = Some(i);
                break;
            }
        }
        chosen.unwrap_or_else(argmax)
    };
    u32::try_from(i).unwrap_or(0)
}

/// A small deterministic PRNG (xorshift64*) for temperature sampling.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }

    pub fn next_f32(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (v >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A piece of the transcript with its time in the window (seconds from the window's start).
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub start: f64,
    pub end: f64,
    pub tokens: Vec<u32>,
}

/// How a decoded window splits into pieces, and how far the next window starts (in mel
/// frames, 10 ms each) — the logic of the reference `transcribe()`. `window_frames` is the number
/// of frames of real audio in the window.
pub fn split(tokens: &[u32], sp: &Special, window_frames: usize) -> (Vec<Piece>, usize) {
    let ts = |t: u32| f64::from(t - sp.timestamp_begin) * TIME_PRECISION;
    let is_ts: Vec<bool> = tokens.iter().map(|&t| sp.is_timestamp(t)).collect();
    let single_ending = is_ts.len() >= 2 && !is_ts[is_ts.len() - 2] && is_ts[is_ts.len() - 1];
    let mut consecutive: Vec<usize> = (1..is_ts.len())
        .filter(|&i| is_ts[i] && is_ts[i - 1])
        .collect();
    let frames_of = |secs: f64| (secs * 100.0).round() as usize;

    if consecutive.is_empty() {
        // No pair of timestamps: the whole window is one piece, ending at its last timestamp
        // if there is one.
        let text: Vec<u32> = tokens.iter().copied().filter(|&t| t < sp.eot).collect();
        let mut end = window_frames as f64 / 100.0;
        if let Some(&last) = tokens.iter().rev().find(|&&t| sp.is_timestamp(t))
            && last != sp.timestamp_begin
        {
            end = ts(last);
        }
        let pieces = if text.is_empty() {
            Vec::new()
        } else {
            vec![Piece {
                start: 0.0,
                end,
                tokens: text,
            }]
        };
        return (pieces, window_frames);
    }

    if single_ending {
        consecutive.push(tokens.len());
    }
    let mut pieces = Vec::new();
    let mut last_slice = 0;
    for &current in &consecutive {
        let slice = &tokens[last_slice..current];
        let text: Vec<u32> = slice.iter().copied().filter(|&t| t < sp.eot).collect();
        if let (Some(&first), Some(&last)) = (slice.first(), slice.last())
            && sp.is_timestamp(first)
            && sp.is_timestamp(last)
            && !text.is_empty()
        {
            pieces.push(Piece {
                start: ts(first),
                end: ts(last),
                tokens: text,
            });
        }
        last_slice = current;
    }
    let advance = if single_ending {
        window_frames
    } else {
        // The audio after the last complete segment is decoded again in the next window.
        frames_of(ts(tokens[last_slice - 1])).min(window_frames)
    };
    (pieces, advance)
}

/// How well `text` compresses: repetitive hallucinations (the same phrase over and over)
/// compress far better than speech.
pub fn compression_ratio(text: &str) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = z.write_all(text.as_bytes());
    let compressed = z.finish().map_or(text.len(), |v| v.len()).max(1);
    text.len() as f32 / compressed as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp() -> Special {
        Special::new(50_257, 51_866).unwrap()
    }

    /// Flat text logits with unlikely timestamps (all-equal logits would make the 1501
    /// timestamps together likelier than any text token).
    fn logits() -> Vec<f32> {
        let mut l = vec![0.0; 51_866];
        for x in &mut l[sp().timestamp_begin as usize..] {
            *x = -10.0;
        }
        l
    }

    fn allowed(l: &[f32]) -> impl Fn(u32) -> bool + '_ {
        |t| l[t as usize] > f32::NEG_INFINITY
    }

    #[test]
    fn a_window_starts_with_an_early_timestamp() {
        let s = sp();
        let mut l = logits();
        filter_logits(&mut l, &[], &s);
        let ok = allowed(&l);
        assert!(!ok(100), "text first");
        assert!(!ok(s.eot));
        assert!(ok(s.timestamp_begin));
        assert!(ok(s.timestamp_begin + 50));
        assert!(!ok(s.timestamp_begin + 51));
        assert!(!ok(s.no_timestamps));
    }

    #[test]
    fn timestamps_pair_up_and_never_go_back() {
        let s = sp();
        let t0 = s.timestamp_begin;
        // After "<|0.00|> hello": text or a closing timestamp after 0.00.
        let mut l = logits();
        l[100] = 5.0;
        filter_logits(&mut l, &[t0, 100], &s);
        let ok = allowed(&l);
        assert!(ok(100));
        assert!(!ok(t0), "no going back to 0.00");
        assert!(ok(t0 + 1));
        // After "<|0.00|> hello <|1.00|>": the next segment starts at 1.00 or later, or text ends.
        let mut l = logits();
        filter_logits(&mut l, &[t0, 100, t0 + 50], &s);
        let ok = allowed(&l);
        assert!(!ok(100), "a timestamp must follow a closing timestamp");
        assert!(ok(s.eot));
        assert!(!ok(t0 + 49));
        assert!(ok(t0 + 50));
        // After "<|0.00|> hello <|1.00|><|1.00|>": text.
        let mut l = logits();
        filter_logits(&mut l, &[t0, 100, t0 + 50, t0 + 50], &s);
        let ok = allowed(&l);
        assert!(ok(100));
        assert!(!ok(t0 + 60));
    }

    #[test]
    fn suppressed_tokens_never_come() {
        let s = sp();
        let mut l = logits();
        filter_logits(&mut l, &[s.timestamp_begin, 100], &s);
        let ok = allowed(&l);
        assert!(!ok(SUPPRESS[0]));
        assert!(!ok(s.language("pl").unwrap()));
        assert!(!ok(s.sot));
        assert!(ok(SPACE), "a space is fine after the first token");
    }

    #[test]
    fn likely_timestamps_win_over_text() {
        let s = sp();
        let mut l = vec![0.0; 51_866];
        for t in s.timestamp_begin..s.vocab {
            l[t as usize] = 3.0;
        }
        l[100] = 4.0;
        filter_logits(&mut l, &[s.timestamp_begin, 100], &s);
        assert!(l[100].is_infinite() && l[100] < 0.0);
    }

    #[test]
    fn picks_greedily_and_samples() {
        let mut rng = Rng::new(7);
        let l = [0.0, 3.0, 1.0, f32::NEG_INFINITY];
        assert_eq!(pick(&l, 0.0, &mut rng), 1);
        for _ in 0..100 {
            assert_ne!(pick(&l, 1.0, &mut rng), 3, "never a masked token");
        }
        let draws: Vec<u32> = (0..200).map(|_| pick(&l, 1.0, &mut rng)).collect();
        assert!(
            draws.contains(&0) && draws.contains(&2),
            "sampling explores"
        );
    }

    #[test]
    fn splits_on_timestamp_pairs() {
        let s = sp();
        let t = |secs_x50: u32| s.timestamp_begin + secs_x50;
        // <|0.00|> a b <|1.00|><|1.00|> c <|2.50|><|2.60|> d   (cut mid-segment)
        let tokens = [t(0), 1, 2, t(50), t(50), 3, t(125), t(130), 4];
        let (pieces, advance) = split(&tokens, &s, 3000);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].tokens, vec![1, 2]);
        assert!((pieces[0].end - 1.0).abs() < 1e-9);
        assert_eq!(pieces[1].tokens, vec![3]);
        assert!((pieces[1].start - 1.0).abs() < 1e-9);
        assert!((pieces[1].end - 2.5).abs() < 1e-9);
        // The next window starts where the last complete segment ended (2.50 s): the
        // unfinished "d" is decoded again.
        assert_eq!(advance, 250);
    }

    #[test]
    fn a_single_ending_timestamp_consumes_the_window() {
        let s = sp();
        let t = |x: u32| s.timestamp_begin + x;
        let tokens = [t(0), 1, t(50), t(50), 2, t(100)];
        let (pieces, advance) = split(&tokens, &s, 3000);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1].tokens, vec![2]);
        assert!((pieces[1].end - 2.0).abs() < 1e-9);
        assert_eq!(advance, 3000);
    }

    #[test]
    fn no_pairs_is_one_piece() {
        let s = sp();
        let tokens = [s.timestamp_begin, 1, 2, s.timestamp_begin + 200];
        let (pieces, advance) = split(&tokens, &s, 1200);
        assert_eq!(pieces.len(), 1);
        assert!((pieces[0].end - 4.0).abs() < 1e-9);
        assert_eq!(advance, 1200);
        let (pieces, _) = split(&[s.timestamp_begin], &s, 1200);
        assert_eq!(pieces, Vec::new());
    }

    #[test]
    fn repetition_compresses_well() {
        let speech = "So the plan for next week is to finish the release notes and ship it.";
        let loop_ = "Thank you. ".repeat(20);
        assert!(compression_ratio(speech) < 2.0);
        assert!(compression_ratio(&loop_) > 2.4);
    }
}
