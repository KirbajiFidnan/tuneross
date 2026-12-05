//! Tuneross Core — UI-agnostic project model, Command/UndoStack, music theory, and .tuneross container I/O.

pub mod automation;
pub mod command;
pub mod expression;
pub mod fx;
pub mod ids;
pub mod model;
pub mod music;
pub mod storage;
pub mod time;

pub use automation::{AutomationCurve, AutomationLane, AutomationPoint, AutomationTarget};
pub use command::{Command, CommandOutput, CoreError, EditScope, FxTarget, UndoStack};
pub use expression::{
    ExpressionConfig, ExpressionPreset, GlideConfig, HumanizeConfig, ToneShapeConfig,
    VibratoConfig,
};
pub use fx::{
    CompressorParams, DelayDivision, DelayParams, DistortionMode, DistortionParams, EqFilterParams, FxKind, FxSlot, LimiterParams,
    RetroParams, ReverbParams, SidechainSource,
};
pub use ids::{
    AutomationLaneId, AutomationPointId, ClipId, FxSlotId, IdGenerator, LinkGroupId, NoteId,
    PatternId, TrackId,
};
pub use model::{
    AssetRef, ClipKind, InstrumentConfig, LoopRegion, MasterBus, Note, Pattern, PlaylistClip,
    Project, Track, TrackKind,
};
pub use music::{
    build_chord, build_scale_chord, build_scale_voicing, midi_note_name, theory_check, ChordKind, OutOfScaleNote, PitchClass, ScaleConfig,
    ScaleKind, ScaleLockMode, TheoryCheckReport,
};
pub use storage::{
    build_synthetic_sf2, compress_sf2_lossless, decode_flac_to_pcm16, decompress_sf2_lossless,
    encode_pcm16_flac, prune_sf2_to_used_presets, sha256_hex, AssetCodec, AssetKind, AssetMetadata,
    CodecError, StorageError, SyntheticPresetSpec, TunerossFile,
};
pub use time::{
    samples_to_ticks_f64, seconds_to_ticks, snap_tick_floor, snap_tick_nearest,
    tick_to_bar_beat_tick, ticks_to_samples, ticks_to_seconds, GridDivision, Tick, TimeSignature,
    PPQ,
};
