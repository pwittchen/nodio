//! Whisper's multilingual tokenizer, decode side only: token ids → text, plus the ids of the
//! special tokens. The vocabulary is Whisper's `multilingual.tiktoken` (one `base64 rank` pair
//! per line); special tokens follow it in a fixed order that depends on the number of
//! languages the model knows (100 for large-v3 and turbo).

use base64::Engine as _;

/// Whisper's languages in token order (`<|en|>` is the first language token).
pub const LANGUAGES: [&str; 100] = [
    "en", "zh", "de", "es", "ru", "ko", "fr", "ja", "pt", "tr", "pl", "ca", "nl", "ar", "sv", "it",
    "id", "hi", "fi", "vi", "he", "uk", "el", "ms", "cs", "ro", "da", "hu", "ta", "no", "th", "ur",
    "hr", "bg", "lt", "la", "mi", "ml", "cy", "sk", "te", "fa", "lv", "bn", "sr", "az", "sl", "kn",
    "et", "mk", "br", "eu", "is", "hy", "ne", "mn", "bs", "kk", "sq", "sw", "gl", "mr", "pa", "si",
    "km", "sn", "yo", "so", "af", "oc", "ka", "be", "tg", "sd", "gu", "am", "yi", "lo", "uz", "fo",
    "ht", "ps", "tk", "nn", "mt", "sa", "lb", "my", "bo", "tl", "mg", "as", "tt", "haw", "ln",
    "ha", "ba", "jw", "su", "yue",
];

/// Text tokens that are never sampled: symbols and markers that don't belong in speech
/// (Whisper's `suppress_tokens` for the multilingual vocabulary, special tokens left out).
pub const SUPPRESS: [u32; 82] = [
    1, 2, 7, 8, 9, 10, 14, 25, 26, 27, 28, 29, 31, 58, 59, 60, 61, 62, 63, 90, 91, 92, 93, 359,
    503, 522, 542, 873, 893, 902, 918, 922, 931, 1350, 1853, 1982, 2460, 2627, 3246, 3253, 3268,
    3536, 3846, 3961, 4183, 4667, 6585, 6647, 7273, 9061, 9383, 10428, 10929, 11938, 12033, 12331,
    12562, 13793, 14157, 14635, 15265, 15618, 16553, 16604, 18362, 18956, 20075, 21675, 22520,
    26130, 26161, 26435, 28279, 29464, 31650, 32302, 32470, 36865, 42863, 47425, 49870, 50254,
];

/// The token of a single space, suppressed as the first token of a transcript.
pub const SPACE: u32 = 220;

/// Ids of the special tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Special {
    pub eot: u32,
    pub sot: u32,
    /// `<|en|>`; the other languages follow in [`LANGUAGES`] order.
    pub first_language: u32,
    pub languages: u32,
    pub translate: u32,
    pub transcribe: u32,
    pub start_of_lm: u32,
    pub start_of_prev: u32,
    pub no_speech: u32,
    pub no_timestamps: u32,
    /// `<|0.00|>`; each next id is 20 ms later.
    pub timestamp_begin: u32,
    pub vocab: u32,
}

impl Special {
    /// The layout for a vocabulary of `vocab` ids after `text_tokens` text tokens
    /// (`num_languages = vocab - 51765 - 1` for multilingual models, as in the reference code).
    pub fn new(text_tokens: u32, vocab: u32) -> Option<Special> {
        let languages = vocab.checked_sub(51_766)?;
        if languages == 0 || languages as usize > LANGUAGES.len() {
            return None;
        }
        let eot = text_tokens;
        let first_language = eot + 2;
        let translate = first_language + languages;
        Some(Special {
            eot,
            sot: eot + 1,
            first_language,
            languages,
            translate,
            transcribe: translate + 1,
            start_of_lm: translate + 2,
            start_of_prev: translate + 3,
            no_speech: translate + 4,
            no_timestamps: translate + 5,
            timestamp_begin: translate + 6,
            vocab,
        })
    }

    pub fn is_timestamp(&self, token: u32) -> bool {
        token >= self.timestamp_begin
    }

    /// The language token of a code (`"pl"`), if the model knows it.
    pub fn language(&self, code: &str) -> Option<u32> {
        let i = LANGUAGES.iter().position(|l| *l == code)?;
        let i = u32::try_from(i).ok()?;
        (i < self.languages).then_some(self.first_language + i)
    }

    /// The code of a language token.
    pub fn language_code(&self, token: u32) -> Option<&'static str> {
        let i = token.checked_sub(self.first_language)?;
        (i < self.languages).then(|| LANGUAGES[i as usize])
    }
}

pub struct Tokenizer {
    tokens: Vec<Vec<u8>>,
    pub special: Special,
}

impl Tokenizer {
    /// Parses a `.tiktoken` vocabulary for a model with `vocab` ids.
    pub fn parse(tiktoken: &str, vocab: u32) -> Result<Tokenizer, String> {
        let engine = base64::engine::general_purpose::STANDARD;
        let mut tokens: Vec<Vec<u8>> = Vec::with_capacity(50_257);
        for (n, line) in tiktoken.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let (b64, rank) = line
                .split_once(' ')
                .ok_or_else(|| format!("vocabulary line {}: no rank", n + 1))?;
            let rank: usize = rank
                .trim()
                .parse()
                .map_err(|_| format!("vocabulary line {}: bad rank", n + 1))?;
            if rank != tokens.len() {
                return Err(format!("vocabulary line {}: ranks out of order", n + 1));
            }
            // OpenAI's file has an empty token written as a bare "=" (Python decodes it to b"").
            let bytes = if b64.trim_matches('=').is_empty() {
                Vec::new()
            } else {
                engine
                    .decode(b64)
                    .map_err(|_| format!("vocabulary line {}: bad base64", n + 1))?
            };
            tokens.push(bytes);
        }
        let text_tokens =
            u32::try_from(tokens.len()).map_err(|_| "vocabulary too large".to_string())?;
        let special = Special::new(text_tokens, vocab)
            .ok_or_else(|| format!("unexpected vocabulary size {vocab}"))?;
        Ok(Tokenizer { tokens, special })
    }

    /// The text of `ids`; special tokens and timestamps are skipped.
    pub fn decode(&self, ids: &[u32]) -> String {
        let mut bytes = Vec::new();
        for &id in ids {
            if let Some(t) = self.tokens.get(id as usize) {
                bytes.extend_from_slice(t);
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny() -> String {
        // "a", "b", " c", "é" split over two tokens.
        let e = base64::engine::general_purpose::STANDARD;
        let mut out = String::new();
        for (i, t) in [b"a".as_slice(), b"b", b" c", &[0xC3], &[0xA9]]
            .iter()
            .enumerate()
        {
            out.push_str(&e.encode(t));
            out.push(' ');
            out.push_str(&i.to_string());
            out.push('\n');
        }
        out
    }

    #[test]
    fn special_layout_of_large_v3() {
        let s = Special::new(50_257, 51_866).unwrap();
        assert_eq!(s.eot, 50_257);
        assert_eq!(s.sot, 50_258);
        assert_eq!(s.languages, 100);
        assert_eq!(s.language("en"), Some(50_259));
        assert_eq!(s.language("yue"), Some(50_358));
        assert_eq!(s.translate, 50_359);
        assert_eq!(s.transcribe, 50_360);
        assert_eq!(s.start_of_prev, 50_362);
        assert_eq!(s.no_speech, 50_363);
        assert_eq!(s.no_timestamps, 50_364);
        assert_eq!(s.timestamp_begin, 50_365);
        // 1501 timestamps: 0.00 … 30.00 s.
        assert_eq!(s.vocab - s.timestamp_begin, 1501);
        assert_eq!(s.language_code(50_269), Some("pl"));
        assert_eq!(s.language("xx"), None);
    }

    #[test]
    fn older_vocabulary_has_99_languages() {
        let s = Special::new(50_257, 51_865).unwrap();
        assert_eq!(s.languages, 99);
        assert_eq!(s.transcribe, 50_359);
        assert_eq!(s.timestamp_begin, 50_364);
        assert_eq!(s.language("yue"), None);
    }

    #[test]
    fn decodes_bytes_across_tokens() {
        // 5 text tokens and a vocabulary with 5 languages.
        let t = Tokenizer::parse(&tiny(), 51_771).unwrap();
        assert_eq!(t.decode(&[0, 1, 2]), "ab c");
        assert_eq!(t.decode(&[3, 4]), "é");
        // Special ids decode to nothing.
        assert_eq!(
            t.decode(&[t.special.sot, 0, t.special.timestamp_begin]),
            "a"
        );
    }

    #[test]
    fn rejects_bad_vocabulary() {
        assert!(Tokenizer::parse("YQ== 1\n", 51_866).is_err());
        assert!(Tokenizer::parse("YQ==\n", 51_866).is_err());
        assert!(Tokenizer::parse("!!! 0\n", 51_866).is_err());
        assert!(Tokenizer::parse(&tiny(), 100).is_err());
    }
}
