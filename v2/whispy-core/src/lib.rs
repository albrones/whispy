//! Whispy V2 core: everything between captured PCM and the text to insert.
//!
//! The app (menu bar, Fn key, insertion) lives elsewhere and only needs
//! [`Pipeline`]: hand it 16 kHz mono `f32` samples, get text back.
//!
//! ```no_run
//! let mut pipeline = whispy_core::Pipeline::load_default()?;
//! let samples = whispy_core::audio::read_wav(std::path::Path::new("clip.wav"))?;
//! let transcript = pipeline.transcribe(&samples)?;
//! println!("{} (by {:?})", transcript.text, transcript.engine);
//! # Ok::<(), whispy_core::Error>(())
//! ```

pub mod audio;
pub mod clean;
pub mod dictionary;
pub mod itn;
pub mod join;
pub mod json;
pub mod lazy;
mod loops;
pub mod mel;
pub mod models;
pub mod parakeet;
pub mod pipeline;
mod relisten;
mod second_look;
pub mod split;
pub mod stream;
pub mod vad;
pub mod whisper;

pub use dictionary::Dictionary;
pub use lazy::{Lazy, FALLBACK_IDLE};
pub use pipeline::{EngineKind, Pipeline, Strategy, Transcript, DEFAULT_ENGINE, DEFAULT_STRATEGY};

use std::fmt;

/// Turns 16 kHz mono PCM into text. One call is one independent utterance.
///
/// `Send` so the app can own an engine on a worker thread.
pub trait Transcriber: Send {
    /// Short stable name, used in logs and in the bench report.
    fn name(&self) -> &'static str;
    /// Text for `samples` (16 kHz mono, -1.0..1.0); empty when the engine heard nothing.
    fn transcribe(&mut self, samples: &[f32]) -> Result<String, Error>;
    /// The words of the transcript with their start and end time in `samples`
    /// (seconds from its first sample), for the rolling re-transcription of
    /// [`stream`]. `None` when the engine has no timings: it never invents them.
    fn transcribe_timed(&mut self, _samples: &[f32]) -> Result<Option<Vec<Word>>, Error> {
        Ok(None)
    }
}

/// One word of a transcript and where it sits in the audio it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// The word as the engine prints it, punctuation attached.
    pub text: String,
    pub start_s: f32,
    pub end_s: f32,
}

#[derive(Debug)]
pub enum Error {
    /// A model file is missing; names the path looked at and how to provide it.
    ModelMissing(String),
    /// A model file could not be downloaded; names its URL and why.
    Download {
        url: String,
        reason: String,
    },
    /// Audio in a format the pipeline does not take; names the actual and expected format.
    UnsupportedAudio(String),
    /// The inference runtime failed.
    Inference(String),
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::ModelMissing(message) => write!(f, "model missing: {message}"),
            Error::Download { url, reason } => {
                write!(f, "model missing: could not download {url}: {reason}")
            }
            Error::UnsupportedAudio(message) => write!(f, "unsupported audio: {message}"),
            Error::Inference(message) => write!(f, "inference failed: {message}"),
            Error::Io(error) => write!(f, "I/O error: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Io(error)
    }
}

impl From<ort::Error> for Error {
    fn from(error: ort::Error) -> Self {
        Error::Inference(format!("ONNX Runtime: {error}"))
    }
}
