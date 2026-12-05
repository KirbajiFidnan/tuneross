//! Error types for tuneross-audio.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("soundfont error: {0}")]
    SoundFont(String),
    #[error("synthesizer error: {0}")]
    Synth(String),
    #[error("audio decode error: {0}")]
    Decode(String),
    #[error("export error: {0}")]
    Export(String),
    #[error("analysis error: {0}")]
    Analysis(String),
    #[error("audio device error: {0}")]
    Device(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
