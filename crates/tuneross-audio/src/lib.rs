//! Tuneross Audio — SoundFont & AudioClip engine, Expression, DSP FX, real-time cpal/rtrb loop, export, and analysis.

pub mod analyze;
pub mod audio_clip;
pub mod dsp;
pub mod error;
pub mod export;
pub mod expression_engine;
pub mod playback;
pub mod realtime;
pub mod soundfont;

pub use analyze::{analyze_project, analyze_stereo, AudioAnalysisReport, FrequencyBands};
pub use audio_clip::{decode_audio_bytes, AudioBuffer, AudioClipRegistry};
pub use dsp::FxChainState;
pub use error::AudioError;
pub use export::{
    export_audio, export_audio_with_progress, export_midi, export_stems,
    export_stems_with_progress, export_wav, render_offline_stereo,
    render_offline_stereo_with_progress, write_stereo_audio, write_stereo_mp3,
    write_stereo_ogg_vorbis, write_stereo_opus, write_stereo_wav, ExportFormat, ExportOptions,
    ExportStats, WavBitDepth,
};
pub use expression_engine::{humanize_note, ExpressionEngine};
pub use playback::{song_total_samples, AudioTelemetry, PlaybackMode, PlaybackSnapshot, RenderEngine};
pub use realtime::{AudioCommand, RealtimeAudioHost, RealtimeAudioProcessor};
pub use soundfont::{
    create_track_synthesizer, load_soundfont, semitones_to_pitch_bend, PresetInfo,
    SoundFontRegistry, PITCH_BEND_RANGE_SEMITONES,
};
