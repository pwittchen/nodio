//! Whisper's encoder and decoder on MLX, reading the weights of the `mlx-community` Whisper
//! conversions (`weights.safetensors` + `config.json`, the layout of `mlx_whisper`).

use std::collections::HashMap;
use std::path::Path;

use mlx_rs::fast::{self, ScaledDotProductAttentionMask};
use mlx_rs::ops::indexing::TryIndexOp as _;
use mlx_rs::{Array, Dtype, nn, ops};

use crate::audio::{BINS, CHUNK_FRAMES, N_FFT};

pub type Result<T> = std::result::Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// `config.json` of a converted model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dims {
    pub n_mels: i32,
    pub n_audio_ctx: i32,
    pub n_audio_state: i32,
    pub n_audio_head: i32,
    pub n_audio_layer: i32,
    pub n_vocab: i32,
    pub n_text_ctx: i32,
    pub n_text_state: i32,
    pub n_text_head: i32,
    pub n_text_layer: i32,
}

impl Dims {
    /// Reads the integer fields of `config.json` (a flat JSON object).
    pub fn parse(json: &str) -> Result<Dims> {
        let field = |name: &str| -> Result<i32> {
            let key = format!("\"{name}\"");
            let at = json
                .find(&key)
                .ok_or_else(|| format!("config.json: no {name}"))?;
            let rest = json[at + key.len()..].trim_start();
            let rest = rest
                .strip_prefix(':')
                .ok_or_else(|| format!("config.json: bad {name}"))?
                .trim_start();
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits
                .parse()
                .map_err(|_| format!("config.json: bad {name}"))
        };
        Ok(Dims {
            n_mels: field("n_mels")?,
            n_audio_ctx: field("n_audio_ctx")?,
            n_audio_state: field("n_audio_state")?,
            n_audio_head: field("n_audio_head")?,
            n_audio_layer: field("n_audio_layer")?,
            n_vocab: field("n_vocab")?,
            n_text_ctx: field("n_text_ctx")?,
            n_text_state: field("n_text_state")?,
            n_text_head: field("n_text_head")?,
            n_text_layer: field("n_text_layer")?,
        })
    }
}

struct Weights(HashMap<String, Array>);

impl Weights {
    fn take(&mut self, name: &str) -> Result<Array> {
        self.0
            .remove(name)
            .ok_or_else(|| format!("weights: missing {name}"))
    }

    fn linear(&mut self, prefix: &str, bias: bool) -> Result<Linear> {
        Ok(Linear {
            // Stored as [out, in]; kept transposed for `x @ w`.
            w: self.take(&format!("{prefix}.weight"))?.t(),
            b: if bias {
                Some(self.take(&format!("{prefix}.bias"))?)
            } else {
                None
            },
        })
    }

    fn norm(&mut self, prefix: &str) -> Result<Norm> {
        Ok(Norm {
            w: self.take(&format!("{prefix}.weight"))?,
            b: self.take(&format!("{prefix}.bias"))?,
        })
    }
}

struct Linear {
    w: Array,
    b: Option<Array>,
}

impl Linear {
    fn forward(&self, x: &Array) -> Result<Array> {
        match &self.b {
            Some(b) => ops::addmm(b, x, &self.w, None, None).map_err(err),
            None => x.matmul(&self.w).map_err(err),
        }
    }
}

struct Norm {
    w: Array,
    b: Array,
}

impl Norm {
    fn forward(&self, x: &Array) -> Result<Array> {
        fast::layer_norm(x, &self.w, &self.b, 1e-5).map_err(err)
    }
}

struct Attention {
    query: Linear,
    key: Linear,
    value: Linear,
    out: Linear,
    heads: i32,
}

impl Attention {
    fn load(w: &mut Weights, prefix: &str, heads: i32) -> Result<Attention> {
        Ok(Attention {
            query: w.linear(&format!("{prefix}.query"), true)?,
            key: w.linear(&format!("{prefix}.key"), false)?,
            value: w.linear(&format!("{prefix}.value"), true)?,
            out: w.linear(&format!("{prefix}.out"), true)?,
            heads,
        })
    }

    /// `[batch, ctx, state]` → `[batch, heads, ctx, state / heads]`.
    fn split_heads(&self, x: &Array) -> Result<Array> {
        let s = x.shape();
        x.reshape(&[s[0], s[1], self.heads, -1])
            .and_then(|x| x.transpose_axes(&[0, 2, 1, 3]))
            .map_err(err)
    }

    fn attend(&self, q: &Array, k: &Array, v: &Array, causal: bool) -> Result<Array> {
        let (batch, ctx, state) = (q.shape()[0], q.shape()[1], q.shape()[2]);
        let scale = 1.0 / ((state / self.heads) as f32).sqrt();
        let (q, k, v) = (
            self.split_heads(q)?,
            self.split_heads(k)?,
            self.split_heads(v)?,
        );
        let mask = causal.then_some(ScaledDotProductAttentionMask::Causal);
        let heads = fast::scaled_dot_product_attention(&q, &k, &v, scale, mask, None::<&Array>)
            .and_then(|h| h.transpose_axes(&[0, 2, 1, 3]))
            .and_then(|h| h.reshape(&[batch, ctx, state]))
            .map_err(err)?;
        self.out.forward(&heads)
    }

    /// Self-attention: over the whole window in the encoder (no `cache`), causal in the
    /// decoder, whose `cache` holds the keys and values of earlier positions and is extended.
    fn self_attend(&self, x: &Array, cache: Option<&mut (Array, Array)>) -> Result<Array> {
        let q = self.query.forward(x)?;
        let mut k = self.key.forward(x)?;
        let mut v = self.value.forward(x)?;
        let causal = cache.is_some() && x.shape()[1] > 1;
        if let Some(cache) = cache {
            if cache.0.shape()[1] > 0 {
                k = ops::concatenate(&[&cache.0, &k], 1).map_err(err)?;
                v = ops::concatenate(&[&cache.1, &v], 1).map_err(err)?;
            }
            *cache = (k.clone(), v.clone());
        }
        // With a cache, a multi-token step only happens first (an empty cache), so the plain
        // causal mask is right.
        self.attend(&q, &k, &v, causal)
    }

    fn cross_attend(&self, x: &Array, kv: &(Array, Array)) -> Result<Array> {
        let q = self.query.forward(x)?;
        self.attend(&q, &kv.0, &kv.1, false)
    }
}

struct Block {
    attn: Attention,
    attn_ln: Norm,
    cross: Option<(Attention, Norm)>,
    mlp1: Linear,
    mlp2: Linear,
    mlp_ln: Norm,
}

impl Block {
    fn load(w: &mut Weights, prefix: &str, heads: i32, cross: bool) -> Result<Block> {
        Ok(Block {
            attn: Attention::load(w, &format!("{prefix}.attn"), heads)?,
            attn_ln: w.norm(&format!("{prefix}.attn_ln"))?,
            cross: if cross {
                Some((
                    Attention::load(w, &format!("{prefix}.cross_attn"), heads)?,
                    w.norm(&format!("{prefix}.cross_attn_ln"))?,
                ))
            } else {
                None
            },
            mlp1: w.linear(&format!("{prefix}.mlp1"), true)?,
            mlp2: w.linear(&format!("{prefix}.mlp2"), true)?,
            mlp_ln: w.norm(&format!("{prefix}.mlp_ln"))?,
        })
    }

    fn mlp(&self, x: &Array) -> Result<Array> {
        let h = self.mlp1.forward(&self.mlp_ln.forward(x)?)?;
        let h = nn::gelu(&h).map_err(err)?;
        let h = self.mlp2.forward(&h)?;
        x.add(&h).map_err(err)
    }
}

pub struct Model {
    pub dims: Dims,
    conv1: (Array, Array),
    conv2: (Array, Array),
    audio_pos: Array,
    encoder: Vec<Block>,
    ln_post: Norm,
    token_embedding: Array,
    text_pos: Array,
    decoder: Vec<Block>,
    ln: Norm,
    mel_filters: Array,
}

/// The decoder's per-layer key / value caches for one window.
pub struct Cache {
    self_kv: Vec<(Array, Array)>,
    cross_kv: Vec<(Array, Array)>,
    /// Tokens already in the self-attention caches.
    pub len: i32,
}

impl Model {
    pub fn load(dir: &Path) -> Result<Model> {
        let cfg = std::fs::read_to_string(dir.join("config.json")).map_err(err)?;
        let dims = Dims::parse(&cfg)?;
        let tensors = Array::load_safetensors(dir.join("weights.safetensors")).map_err(err)?;
        let mut w = Weights(tensors);
        let conv1 = (
            w.take("encoder.conv1.weight")?,
            w.take("encoder.conv1.bias")?,
        );
        let conv2 = (
            w.take("encoder.conv2.weight")?,
            w.take("encoder.conv2.bias")?,
        );
        let encoder = (0..dims.n_audio_layer)
            .map(|i| {
                Block::load(
                    &mut w,
                    &format!("encoder.blocks.{i}"),
                    dims.n_audio_head,
                    false,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let ln_post = w.norm("encoder.ln_post")?;
        let token_embedding = w.take("decoder.token_embedding.weight")?;
        let text_pos = w.take("decoder.positional_embedding")?;
        let decoder = (0..dims.n_text_layer)
            .map(|i| {
                Block::load(
                    &mut w,
                    &format!("decoder.blocks.{i}"),
                    dims.n_text_head,
                    true,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let ln = w.norm("decoder.ln")?;
        let dtype = token_embedding.dtype();
        let audio_pos = sinusoids(dims.n_audio_ctx, dims.n_audio_state)
            .as_dtype(dtype)
            .map_err(err)?;
        let n_mels = usize::try_from(dims.n_mels).map_err(err)?;
        let mel_filters = Array::from_slice(
            &crate::audio::mel_filters(n_mels),
            &[i32::try_from(BINS).map_err(err)?, dims.n_mels],
        );
        let model = Model {
            dims,
            conv1,
            conv2,
            audio_pos,
            encoder,
            ln_post,
            token_embedding,
            text_pos,
            decoder,
            ln,
            mel_filters,
        };
        // Materialize the weights now rather than during the first window.
        let mut all: Vec<&Array> = vec![
            &model.conv1.0,
            &model.conv2.0,
            &model.token_embedding,
            &model.audio_pos,
        ];
        for b in model.encoder.iter().chain(&model.decoder) {
            all.extend([&b.attn.query.w, &b.attn.key.w, &b.mlp1.w, &b.mlp2.w]);
        }
        mlx_rs::transforms::eval(all).map_err(err)?;
        Ok(model)
    }

    /// Whisper's log-mel spectrogram of one window (`frames` from [`crate::audio::frames`]),
    /// `[1, CHUNK_FRAMES, n_mels]`.
    pub fn log_mel(&self, frames: &[f32]) -> Result<Array> {
        let rows = i32::try_from(CHUNK_FRAMES).map_err(err)?;
        let cols = i32::try_from(N_FFT).map_err(err)?;
        let x = Array::from_slice(frames, &[rows, cols]);
        let spec = mlx_rs::fft::rfft(&x, cols, -1).map_err(err)?;
        let power = spec.abs().and_then(|m| m.square()).map_err(err)?;
        let mel = power.matmul(&self.mel_filters).map_err(err)?;
        let log = ops::maximum(&mel, Array::from_f32(1e-10))
            .and_then(|m| m.log10())
            .map_err(err)?;
        let floor = log
            .max(None)
            .and_then(|m| m.subtract(Array::from_f32(8.0)))
            .map_err(err)?;
        let log = ops::maximum(&log, &floor)
            .and_then(|l| l.add(Array::from_f32(4.0)))
            .and_then(|l| l.divide(Array::from_f32(4.0)))
            .and_then(|l| l.as_dtype(self.token_embedding.dtype()))
            .map_err(err)?;
        ops::expand_dims(&log, 0).map_err(err)
    }

    /// The audio features of a mel window, `[1, n_audio_ctx, state]`.
    pub fn encode(&self, mel: &Array) -> Result<Array> {
        let x = ops::conv1d(mel, &self.conv1.0, 1, 1, 1, 1)
            .and_then(|x| x.add(&self.conv1.1))
            .and_then(|x| nn::gelu(&x))
            .map_err(err)?;
        let x = ops::conv1d(&x, &self.conv2.0, 2, 1, 1, 1)
            .and_then(|x| x.add(&self.conv2.1))
            .and_then(|x| nn::gelu(&x))
            .map_err(err)?;
        let mut x = x.add(&self.audio_pos).map_err(err)?;
        for b in &self.encoder {
            let a = b.attn.self_attend(&b.attn_ln.forward(&x)?, None)?;
            x = x.add(&a).map_err(err)?;
            x = b.mlp(&x)?;
        }
        let x = self.ln_post.forward(&x)?;
        x.eval().map_err(err)?;
        Ok(x)
    }

    /// Empty caches for decoding against `audio` (the cross-attention keys and values are
    /// computed once here).
    pub fn cache(&self, audio: &Array) -> Result<Cache> {
        let mut cross_kv = Vec::with_capacity(self.decoder.len());
        for b in &self.decoder {
            let (attn, _) = b
                .cross
                .as_ref()
                .ok_or("decoder block without cross-attention")?;
            cross_kv.push((attn.key.forward(audio)?, attn.value.forward(audio)?));
        }
        let state = self.dims.n_text_state;
        let empty = || -> Result<(Array, Array)> {
            Ok((
                ops::zeros_dtype(&[1, 0, state], self.token_embedding.dtype()).map_err(err)?,
                ops::zeros_dtype(&[1, 0, state], self.token_embedding.dtype()).map_err(err)?,
            ))
        };
        Ok(Cache {
            self_kv: (0..self.decoder.len())
                .map(|_| empty())
                .collect::<Result<Vec<_>>>()?,
            cross_kv,
            len: 0,
        })
    }

    /// Runs `tokens` through the decoder after the cached ones; returns the logits (as f32) of
    /// each position in `rows` (indices into `tokens`).
    pub fn decode(
        &self,
        tokens: &[u32],
        cache: &mut Cache,
        rows: &[usize],
    ) -> Result<Vec<Vec<f32>>> {
        let n = i32::try_from(tokens.len()).map_err(err)?;
        if cache.len + n > self.dims.n_text_ctx {
            return Err("decoder context is full".into());
        }
        let ids: Vec<i32> = tokens
            .iter()
            .map(|&t| i32::try_from(t).map_err(err))
            .collect::<Result<_>>()?;
        let ids = Array::from_slice(&ids, &[n]);
        let emb = self.token_embedding.take_axis(&ids, 0).map_err(err)?;
        let pos = self
            .text_pos
            .try_index(cache.len..cache.len + n)
            .map_err(err)?;
        let mut x = emb
            .add(&pos)
            .and_then(|x| ops::expand_dims(&x, 0))
            .map_err(err)?;
        for (i, b) in self.decoder.iter().enumerate() {
            let a = b
                .attn
                .self_attend(&b.attn_ln.forward(&x)?, Some(&mut cache.self_kv[i]))?;
            x = x.add(&a).map_err(err)?;
            if let Some((cross, ln)) = &b.cross {
                let c = cross.cross_attend(&ln.forward(&x)?, &cache.cross_kv[i])?;
                x = x.add(&c).map_err(err)?;
            }
            x = b.mlp(&x)?;
        }
        cache.len += n;
        let x = self.ln.forward(&x)?;
        let mut out = Vec::with_capacity(rows.len());
        for &r in rows {
            let r = i32::try_from(r).map_err(err)?;
            let h = x.try_index((0, r)).map_err(err)?;
            let logits = self
                .token_embedding
                .matmul(&h)
                .and_then(|l| l.as_dtype(Dtype::Float32))
                .map_err(err)?;
            logits.eval().map_err(err)?;
            out.push(logits.try_as_slice::<f32>().map_err(err)?.to_vec());
        }
        Ok(out)
    }
}

/// Sinusoidal position embeddings of the encoder, `[length, channels]`.
fn sinusoids(length: i32, channels: i32) -> Array {
    let half = channels / 2;
    let inc = 10_000f32.ln() / (half - 1) as f32;
    let mut v = Vec::with_capacity((length * channels).unsigned_abs() as usize);
    for t in 0..length {
        let row: Vec<f32> = (0..half)
            .map(|i| t as f32 * (-inc * i as f32).exp())
            .collect();
        v.extend(row.iter().map(|x| x.sin()));
        v.extend(row.iter().map(|x| x.cos()));
    }
    Array::from_slice(&v, &[length, channels])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_config() {
        let d = Dims::parse(
            r#"{ "n_mels": 128, "n_audio_ctx": 1500, "n_audio_state": 1280, "n_audio_head": 20,
            "n_audio_layer": 32, "n_vocab": 51866, "n_text_ctx": 448, "n_text_state": 1280,
            "n_text_head": 20, "n_text_layer": 4, "model_type": "whisper" }"#,
        )
        .unwrap();
        assert_eq!(d.n_mels, 128);
        assert_eq!(d.n_text_layer, 4);
        assert_eq!(d.n_vocab, 51_866);
        assert!(Dims::parse("{}").is_err());
    }
}
