//! End-to-end transcription with a real model. Skipped unless `NODIO_WHISPER_MODEL` names a
//! model directory (`config.json`, `weights.safetensors`, `multilingual.tiktoken`) and
//! `NODIO_WHISPER_AUDIO` a folder with `en.wav` / `pl.wav` (16 kHz mono float WAV, e.g. from
//! `say -o x.aiff "…" && afconvert -f WAVE -d LEF32@16000 -c 1 x.aiff x.wav`).

use std::path::{Path, PathBuf};
use std::time::Instant;

use nodio_whisper::{Session, Whisper};

fn secs(samples: &[f32]) -> f64 {
    f64::from(u32::try_from(samples.len()).unwrap()) / 16_000.0
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

/// The samples of a float32 WAV file.
fn read_wav(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap();
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let size = u32::from_le_bytes(bytes[i + 4..i + 8].try_into().unwrap()) as usize;
        if id == b"data" {
            return bytes[i + 8..i + 8 + size]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| f32::from_le_bytes(*c))
                .collect();
        }
        i += 8 + size + (size & 1);
    }
    panic!("no data chunk in {}", path.display());
}

fn transcribe(w: &Whisper, samples: &[f32], language: Option<&str>) -> (String, Vec<&'static str>) {
    let mut s = Session::new(language);
    // Fed like a recording: 100 ms at a time, windows transcribed as they fill.
    let mut out = Vec::new();
    for chunk in samples.chunks(1600) {
        s.push(chunk);
        while s.ready(false) {
            out.extend(s.step(w, false).unwrap());
        }
    }
    while s.ready(true) {
        out.extend(s.step(w, true).unwrap());
    }
    for seg in &out {
        eprintln!("[{:6.2} → {:6.2}] {}", seg.start, seg.end, seg.text);
    }
    let text = out
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    (text, out.iter().map(|s| s.language).collect())
}

fn words(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect()
}

#[test]
fn transcribes_speech() {
    let (Some(model), Some(audio)) = (
        env_dir("NODIO_WHISPER_MODEL"),
        env_dir("NODIO_WHISPER_AUDIO"),
    ) else {
        eprintln!("NODIO_WHISPER_MODEL / NODIO_WHISPER_AUDIO not set: skipped");
        return;
    };
    let t = Instant::now();
    let w = Whisper::load(&model).unwrap();
    eprintln!("loaded in {:?}", t.elapsed());

    let en = read_wav(&audio.join("en.wav"));
    let t = Instant::now();
    let (text, langs) = transcribe(&w, &en, None);
    eprintln!("en: {:.1} s of audio in {:?}", secs(&en), t.elapsed());
    let text = words(&text);
    for w in [
        "good morning",
        "weekly meeting",
        "friday",
        "budget",
        "next quarter",
    ] {
        assert!(text.contains(w), "missing {w:?} in {text:?}");
    }
    assert!(langs.iter().all(|l| *l == "en"));

    let pl = read_wav(&audio.join("pl.wav"));
    let (text, langs) = transcribe(&w, &pl, None);
    let text = words(&text);
    for w in ["dzień dobry", "sprzedaży", "przyszły rok", "aplikacji"] {
        assert!(text.contains(w), "missing {w:?} in {text:?}");
    }
    assert!(langs.iter().all(|l| *l == "pl"));

    // Two minutes: several windows, with silence between the takes.
    let mut long = Vec::new();
    for _ in 0..6 {
        long.extend_from_slice(&en);
        long.extend(std::iter::repeat_n(0.0f32, 16_000 * 2));
    }
    let t = Instant::now();
    let (text, _) = transcribe(&w, &long, Some("en"));
    eprintln!("long: {:.1} s of audio in {:?}", secs(&long), t.elapsed());
    assert_eq!(words(&text).matches("weekly meeting").count(), 6, "{text}");

    // Silence alone yields nothing (no invented "Thank you.").
    let (text, _) = transcribe(&w, &vec![0.0; 16_000 * 40], None);
    assert!(text.is_empty(), "{text}");
}
