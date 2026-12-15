//! Cohere Transcribe 2 Nano, Earshot's 4-bit ONNX export, run from Rust (issue #95).
//!
//! usage: cohere-nano-onnx <model-dir> <assets-dir> [--lang fr|auto] <clip.wav>...
//!
//! `<model-dir>` holds `encoder.onnx`, `decoder.onnx` and their `.data` files
//! (rjwittams/cohere-transcribe-2-nano-onnx-q4); `<assets-dir>` holds Earshot's
//! `mel_filters.bin` and `tokenizer.json` (the rjwittams/earshot Space). `fetch.sh`
//! downloads both. Clips are 16 kHz mono WAV. Prints one TSV line per clip on
//! stdout (file, seconds, transcript as JSON), the stages on stderr.
//!
//! A port of Earshot's `src/features.ts`, `src/tokenizer.ts` and the ONNX
//! Runtime decoding loop of `src/asr.ts`: greedy, no word timestamps, one chunk
//! (clips under 35 s).

use std::error::Error;
use std::path::Path;
use std::time::Instant;

use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;
use rustfft::num_complex::Complex;
use rustfft::FftPlanner;

const SAMPLE_RATE: u32 = 16_000;
const N_FFT: usize = 512;
const WIN: usize = 400;
const HOP: usize = 160;
const N_MELS: usize = 128;
const N_BINS: usize = N_FFT / 2 + 1;
const PREEMPH: f32 = 0.97;
const LOG_GUARD: f64 = 1.0 / (1u32 << 24) as f64;
const EPS: f64 = 1e-5;

const DECODER_START: i64 = 13764; // "▁"
const EOS: usize = 3;
const MAX_LENGTH: usize = 512;
const LAYERS: usize = 4;
const KV_HEADS: usize = 4;
const HEAD_DIM: usize = 128;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Log-mel features as transformers' CohereAsrFeatureExtractor computes them
/// (without dither): `frames * 128`, row-major.
fn log_mel(audio: &[f32], mel_filters: &[f32]) -> (Vec<f32>, usize) {
    let frames = audio.len() / HOP;
    let mut x = audio.to_vec();
    for i in (1..x.len()).rev() {
        x[i] -= PREEMPH * audio[i - 1];
    }
    // Symmetric Hann window, centred inside the n_fft frame.
    let off = (N_FFT - WIN) / 2;
    let window: Vec<f64> = (0..WIN)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (WIN - 1) as f64).cos())
        .collect();
    let fft = FftPlanner::<f64>::new().plan_fft_forward(N_FFT);
    let mut buf = vec![Complex::new(0.0, 0.0); N_FFT];
    let mut out = vec![0f32; frames * N_MELS];
    for f in 0..frames {
        // centre=True with zero padding
        let start = (f * HOP + off) as isize - (N_FFT / 2) as isize;
        buf.fill(Complex::new(0.0, 0.0));
        for (k, w) in window.iter().enumerate() {
            let idx = start + k as isize;
            if idx >= 0 && (idx as usize) < x.len() {
                buf[off + k].re = x[idx as usize] as f64 * w;
            }
        }
        fft.process(&mut buf);
        let o = f * N_MELS;
        for m in 0..N_MELS {
            let row = &mel_filters[m * N_BINS..(m + 1) * N_BINS];
            let s: f64 = row
                .iter()
                .zip(&buf[..N_BINS])
                .filter(|(w, _)| **w != 0.0)
                .map(|(w, c)| *w as f64 * c.norm_sqr())
                .sum();
            out[o + m] = (s + LOG_GUARD).ln() as f32;
        }
    }
    // Per-mel-bin normalisation over time (unbiased std).
    for m in 0..N_MELS {
        let mean = (0..frames).map(|f| out[f * N_MELS + m] as f64).sum::<f64>() / frames as f64;
        let var = (0..frames)
            .map(|f| (out[f * N_MELS + m] as f64 - mean).powi(2))
            .sum::<f64>()
            / (frames - 1) as f64;
        let inv = 1.0 / (var.sqrt() + EPS);
        for f in 0..frames {
            let v = &mut out[f * N_MELS + m];
            *v = ((*v as f64 - mean) * inv) as f32;
        }
    }
    (out, frames)
}

/// Decode-only SentencePiece: "▁" is a space, `<0xXX>` a byte, special tokens skipped.
struct Tokenizer {
    vocab: Vec<String>,
    special: Vec<bool>,
}

impl Tokenizer {
    fn load(path: &Path) -> Result<Self> {
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        let vocab: Vec<String> = json["vocab"]
            .as_array()
            .ok_or("tokenizer.json: no vocab")?
            .iter()
            .map(|piece| piece.as_str().unwrap_or("").to_string())
            .collect();
        let mut special = vec![false; vocab.len()];
        for id in json["special"]
            .as_array()
            .ok_or("tokenizer.json: no special")?
        {
            special[id.as_u64().ok_or("bad special id")? as usize] = true;
        }
        Ok(Self { vocab, special })
    }

    fn id(&self, token: &str) -> Result<i64> {
        let id = self.vocab.iter().position(|piece| piece == token);
        Ok(id.ok_or_else(|| format!("unknown token {token}"))? as i64)
    }

    fn decode(&self, tokens: &[usize]) -> String {
        let mut bytes = Vec::new();
        for &t in tokens {
            if self.special[t] {
                continue;
            }
            let piece = &self.vocab[t];
            match piece.strip_prefix("<0x").and_then(|p| p.strip_suffix('>')) {
                Some(hex) if hex.len() == 2 => {
                    bytes.push(u8::from_str_radix(hex, 16).unwrap_or(b'?'))
                }
                _ => bytes.extend(piece.replace('▁', " ").as_bytes()),
            }
        }
        String::from_utf8_lossy(&bytes).trim().to_string()
    }
}

struct Model {
    encoder: Session,
    decoder: Session,
    mel: Vec<f32>,
    tokenizer: Tokenizer,
}

/// Milliseconds per stage, and the token count.
#[derive(Default)]
struct Timing {
    features: f64,
    encoder: f64,
    decoder: f64,
    tokens: usize,
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

impl Model {
    fn load(env: &ort::environment::Environment, model: &Path, assets: &Path) -> Result<Self> {
        let session = |file: &str| -> Result<Session> {
            Ok(Session::builder(env)?
                .with_optimization_level(GraphOptimizationLevel::Level3)
                .map_err(|e| e.to_string())?
                .commit_from_file(model.join(file))?)
        };
        let mel = std::fs::read(assets.join("mel_filters.bin"))?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect::<Vec<_>>();
        if mel.len() != N_MELS * N_BINS {
            return Err(format!(
                "mel_filters.bin: {} floats, expected {}",
                mel.len(),
                N_MELS * N_BINS
            )
            .into());
        }
        Ok(Self {
            encoder: session("encoder.onnx")?,
            decoder: session("decoder.onnx")?,
            mel,
            tokenizer: Tokenizer::load(&assets.join("tokenizer.json"))?,
        })
    }

    fn prompt(&self, language: Option<&str>) -> Result<Vec<i64>> {
        let tk = &self.tokenizer;
        let mut prompt = vec![
            DECODER_START,
            tk.id("<|startofcontext|>")?,
            tk.id("<|startoftranscript|>")?,
            tk.id("<|pnc|>")?,
            tk.id("<|verbatim|>")?,
        ];
        if let Some(language) = language {
            prompt.push(tk.id(&format!("<|{language}|>"))?);
        }
        Ok(prompt)
    }

    fn transcribe(&mut self, audio: &[f32], language: Option<&str>) -> Result<(String, Timing)> {
        let mut timing = Timing::default();
        let t0 = Instant::now();
        let (features, frames) = log_mel(audio, &self.mel);
        timing.features = ms(t0);

        let t0 = Instant::now();
        let outputs = self.encoder.run(
            ort::inputs!["features" => Tensor::from_array(([1usize, frames, N_MELS], features))?],
        )?;
        let (k_shape, cross_k) = outputs["cross_k"].try_extract_tensor::<f32>()?;
        let (v_shape, cross_v) = outputs["cross_v"].try_extract_tensor::<f32>()?;
        let k_shape: Vec<usize> = k_shape.iter().map(|&d| d as usize).collect();
        let v_shape: Vec<usize> = v_shape.iter().map(|&d| d as usize).collect();
        let (cross_k, cross_v) = (cross_k.to_vec(), cross_v.to_vec());
        drop(outputs);
        timing.encoder = ms(t0);

        let t0 = Instant::now();
        let prompt = self.prompt(language)?;
        let mut cache: Vec<(Vec<usize>, Vec<f32>)> =
            vec![(vec![1, KV_HEADS, 0, HEAD_DIM], Vec::new()); 2 * LAYERS];
        let mut ids = prompt.clone();
        let mut past = 0usize;
        let mut out = Vec::new();
        while prompt.len() + out.len() < MAX_LENGTH {
            let mut inputs = ort::inputs![
                "input_ids" => Tensor::from_array(([1usize, ids.len()], ids.clone()))?,
                "cross_k" => Tensor::from_array((k_shape.clone(), cross_k.clone()))?,
                "cross_v" => Tensor::from_array((v_shape.clone(), cross_v.clone()))?,
                "seqlens_k" => Tensor::from_array(([1usize], vec![(past + ids.len() - 1) as i32]))?,
                "total_seq_len" => Tensor::from_array((Vec::<usize>::new(), vec![(past + ids.len()) as i32]))?,
            ];
            for (i, (shape, data)) in cache.iter().enumerate() {
                let name = format!("past_{}_{}", if i % 2 == 0 { "k" } else { "v" }, i / 2);
                inputs.push((
                    name.into(),
                    Tensor::from_array((shape.clone(), data.clone()))?.into(),
                ));
            }
            let outputs = self.decoder.run(inputs)?;
            past += ids.len();
            for (i, slot) in cache.iter_mut().enumerate() {
                let name = format!("present_{}_{}", if i % 2 == 0 { "k" } else { "v" }, i / 2);
                let (shape, data) = outputs[name.as_str()].try_extract_tensor::<f32>()?;
                *slot = (shape.iter().map(|&d| d as usize).collect(), data.to_vec());
            }
            let (_, logits) = outputs["logits"].try_extract_tensor::<f32>()?;
            let best = logits
                .iter()
                .enumerate()
                .fold(0, |best, (i, &v)| if v > logits[best] { i } else { best });
            if best == EOS {
                break;
            }
            out.push(best);
            ids = vec![best as i64];
        }
        timing.decoder = ms(t0);
        timing.tokens = out.len();
        Ok((self.tokenizer.decode(&out), timing))
    }
}

fn read_wav(path: &Path) -> Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path)?;
    let spec = reader.spec();
    if spec.sample_rate != SAMPLE_RATE || spec.channels != 1 {
        return Err(format!("{}: needs 16 kHz mono", path.display()).into());
    }
    Ok(match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<std::result::Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|s| s as f32 / scale))
                .collect::<std::result::Result<_, _>>()?
        }
    })
}

fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut language = Some("fr".to_string());
    if let Some(i) = args.iter().position(|a| a == "--lang") {
        let value = args.get(i + 1).ok_or("--lang needs a value")?.clone();
        language = (value != "auto").then_some(value);
        args.drain(i..=i + 1);
    }
    if args.len() < 3 {
        return Err(
            "usage: cohere-nano-onnx <model-dir> <assets-dir> [--lang fr|auto] <clip.wav>..."
                .into(),
        );
    }
    let env = ort::init().build()?;
    let t0 = Instant::now();
    let mut model = Model::load(&env, Path::new(&args[0]), Path::new(&args[1]))?;
    eprintln!("load: {:.0} ms", ms(t0));
    // One warm-up run, not reported: the first run pays for ONNX Runtime's allocations.
    model.transcribe(&read_wav(Path::new(&args[2]))?, language.as_deref())?;
    for clip in &args[2..] {
        let audio = read_wav(Path::new(clip))?;
        let t0 = Instant::now();
        let (text, timing) = model.transcribe(&audio, language.as_deref())?;
        let total = t0.elapsed().as_secs_f64();
        let name = Path::new(clip)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        println!("{name}\t{total:.3}s\t{}", serde_json::Value::String(text));
        eprintln!(
            "{name}: audio {:.2} s, features {:.0} ms, encoder {:.0} ms, decoder {:.0} ms ({} tokens)",
            audio.len() as f64 / SAMPLE_RATE as f64,
            timing.features,
            timing.encoder,
            timing.decoder,
            timing.tokens
        );
    }
    Ok(())
}
