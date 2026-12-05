//! Core DAW project data model: LMMS-style tracks, linked patterns, unified notes,
//! audio clips, mixer, and asset references.

use crate::automation::AutomationLane;
use crate::expression::ExpressionConfig;
use crate::fx::{FxSlot, LimiterParams};
use crate::ids::{ClipId, IdGenerator, LinkGroupId, NoteId, PatternId, TrackId};
use crate::music::ScaleConfig;
use crate::time::{GridDivision, Tick, TimeSignature, PPQ};
use serde::{Deserialize, Serialize};

/// Reference to a SoundFont or Audio Clip asset.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AssetRef {
    /// Built-in default General MIDI SoundFont bundled inside the binary (never duplicated into .tuneross).
    BuiltinDefault,
    /// Embedded asset stored once by SHA-256 hash inside the .tuneross SQLite container.
    Embedded {
        hash: String,
        display_name: String,
    },
}

/// Unified note structure shared by both Piano Roll and Step Sequencer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: NoteId,
    /// Shared identity across command-propagating linked sibling patterns.
    #[serde(default)]
    pub sync_id: u64,
    /// Optional intra-pattern link group: linked notes share pitch & velocity updates.
    #[serde(default)]
    pub note_link_group: Option<LinkGroupId>,
    /// Offset relative to pattern start, in ticks (960 PPQ).
    pub start_tick: Tick,
    pub duration_tick: Tick,
    /// MIDI pitch 0..=127.
    pub pitch: u8,
    /// MIDI velocity 1..=127.
    pub velocity: u8,
}

impl Note {
    pub fn new(id: NoteId, start_tick: Tick, duration_tick: Tick, pitch: u8, velocity: u8) -> Self {
        Self {
            id,
            sync_id: id.raw(),
            note_link_group: None,
            start_tick,
            duration_tick: duration_tick.max(1),
            pitch: pitch.min(127),
            velocity: velocity.clamp(1, 127),
        }
    }

    pub fn with_sync_id(mut self, sync_id: u64) -> Self {
        self.sync_id = sync_id;
        self
    }

    pub const fn end_tick(&self) -> Tick {
        self.start_tick.saturating_add(self.duration_tick)
    }
}

/// Reusable musical pattern (can be linked by multiple clips on the playlist).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pattern {
    pub id: PatternId,
    pub name: String,
    pub length_ticks: Tick,
    pub notes: Vec<Note>,
    /// Optional group ID shared by command-propagating linked sibling patterns.
    #[serde(default)]
    pub link_group: Option<LinkGroupId>,
}

impl Pattern {
    pub fn new(id: PatternId, name: impl Into<String>, length_ticks: Tick) -> Self {
        Self {
            id,
            name: name.into(),
            length_ticks: length_ticks.max(PPQ),
            notes: Vec::new(),
            link_group: None,
        }
    }

    /// Convenience helper for Step Sequencer: checks if a step has a note at `pitch`.
    pub fn note_at_step(&self, step_index: u64, step_ticks: Tick, pitch: u8) -> Option<NoteId> {
        let target_tick = step_index.saturating_mul(step_ticks);
        self.notes
            .iter()
            .find(|n| n.pitch == pitch && n.start_tick == target_tick)
            .map(|n| n.id)
    }
}

/// Instrument configuration for a SoundFont-backed track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InstrumentConfig {
    pub soundfont: AssetRef,
    /// MIDI bank number (0 = melodic, 128 = GM percussion).
    pub bank: i32,
    /// MIDI program/preset number (0..=127).
    pub preset: i32,
    pub expression: ExpressionConfig,
}

impl Default for InstrumentConfig {
    fn default() -> Self {
        Self {
            soundfont: AssetRef::BuiltinDefault,
            bank: 0,
            preset: 0,
            expression: ExpressionConfig::default(),
        }
    }
}

/// Discriminates between SoundFont instrument tracks and lightweight audio clip tracks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TrackKind {
    Instrument(InstrumentConfig),
    Audio,
}

/// Content of a clip placed on a track's playlist row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ClipKind {
    /// Linked reference to a Pattern (editing the pattern updates all linked clips).
    Pattern {
        pattern_id: PatternId,
    },
    /// Lightweight audio clip (.wav / .ogg / .mp3 / .flac) with non-destructive trim & fades.
    Audio {
        asset: AssetRef,
        /// Trim offset from the start of the source audio, in ticks (at project BPM) or seconds.
        trim_start_sec: f64,
        fade_in_sec: f32,
        fade_out_sec: f32,
        /// Linear clip gain (0.0 ..= 2.0, default 1.0).
        gain: f32,
    },
}

/// A clip placed on a track's timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaylistClip {
    pub id: ClipId,
    pub start_tick: Tick,
    pub length_ticks: Tick,
    pub kind: ClipKind,
}

impl PlaylistClip {
    pub const fn end_tick(&self) -> Tick {
        self.start_tick.saturating_add(self.length_ticks)
    }

    pub const fn pattern_id(&self) -> Option<PatternId> {
        match self.kind {
            ClipKind::Pattern { pattern_id } => Some(pattern_id),
            ClipKind::Audio { .. } => None,
        }
    }
}

/// A single LMMS-style track row owning its instrument/audio config, clips, FX chain, and overlay automations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: TrackId,
    pub name: String,
    pub color: [u8; 3],
    pub kind: TrackKind,
    /// Linear gain (0.0 ..= 1.5, default 0.8).
    pub volume: f32,
    /// Stereo pan (-1.0 = left, 0.0 = center, 1.0 = right).
    pub pan: f32,
    pub muted: bool,
    pub solo: bool,
    pub clips: Vec<PlaylistClip>,
    pub fx_chain: Vec<FxSlot>,
    pub automations: Vec<AutomationLane>,
}

impl Track {
    pub fn new_instrument(id: TrackId, name: impl Into<String>, config: InstrumentConfig) -> Self {
        Self {
            id,
            name: name.into(),
            color: [96, 152, 224],
            kind: TrackKind::Instrument(config),
            volume: 0.8,
            pan: 0.0,
            muted: false,
            solo: false,
            clips: Vec::new(),
            fx_chain: Vec::new(),
            automations: Vec::new(),
        }
    }

    pub fn new_audio(id: TrackId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            color: [224, 148, 96],
            kind: TrackKind::Audio,
            volume: 0.8,
            pan: 0.0,
            muted: false,
            solo: false,
            clips: Vec::new(),
            fx_chain: Vec::new(),
            automations: Vec::new(),
        }
    }
}

/// Master bus state (always includes a built-in Master Limiter guardrail).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MasterBus {
    pub volume: f32,
    pub fx_chain: Vec<FxSlot>,
    pub limiter_enabled: bool,
    pub limiter: LimiterParams,
    pub automations: Vec<AutomationLane>,
}

impl Default for MasterBus {
    fn default() -> Self {
        Self {
            volume: 0.9,
            fx_chain: Vec::new(),
            limiter_enabled: true,
            limiter: LimiterParams::default(),
            automations: Vec::new(),
        }
    }
}

/// Loop region in ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopRegion {
    pub enabled: bool,
    pub start_tick: Tick,
    pub end_tick: Tick,
}

impl Default for LoopRegion {
    fn default() -> Self {
        Self {
            enabled: true,
            start_tick: 0,
            end_tick: TimeSignature::default().ticks_per_bar() * 4,
        }
    }
}

/// Root serializable Tuneross project state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub schema_version: u32,
    pub name: String,
    pub bpm: f64,
    pub time_signature: TimeSignature,
    pub grid_division: GridDivision,
    pub scale: ScaleConfig,
    pub loop_region: LoopRegion,
    pub id_gen: IdGenerator,
    pub tracks: Vec<Track>,
    pub patterns: Vec<Pattern>,
    pub master: MasterBus,
}

impl Default for Project {
    fn default() -> Self {
        Self::new("Untitled")
    }
}

impl Project {
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    pub fn new(name: impl Into<String>) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            name: name.into(),
            bpm: 120.0,
            time_signature: TimeSignature::default(),
            grid_division: GridDivision::Sixteenth,
            scale: ScaleConfig::default(),
            loop_region: LoopRegion::default(),
            id_gen: IdGenerator::default(),
            tracks: Vec::new(),
            patterns: Vec::new(),
            master: MasterBus::default(),
        }
    }

    pub fn track(&self, id: TrackId) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn track_mut(&mut self, id: TrackId) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    pub fn pattern(&self, id: PatternId) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.id == id)
    }

    pub fn pattern_mut(&mut self, id: PatternId) -> Option<&mut Pattern> {
        self.patterns.iter_mut().find(|p| p.id == id)
    }

    /// Returns how many patterns share `pattern_id`'s link group (1 if unlinked).
    pub fn linked_group_size(&self, pattern_id: PatternId) -> usize {
        let Some(group) = self.pattern(pattern_id).and_then(|p| p.link_group) else {
            return 1;
        };
        self.patterns
            .iter()
            .filter(|p| p.link_group == Some(group))
            .count()
            .max(1)
    }

    /// Returns the canonical root name of a pattern's link group when linked with 2+ patterns.
    pub fn linked_group_root_name(&self, pattern_id: PatternId) -> Option<&str> {
        let group = self.pattern(pattern_id).and_then(|p| p.link_group)?;
        let count = self.patterns.iter().filter(|p| p.link_group == Some(group)).count();
        if count <= 1 {
            return None;
        }
        self.patterns
            .iter()
            .find(|p| p.link_group == Some(group))
            .map(|p| p.name.as_str())
    }

    /// Total song end tick computed from the furthest clip across all tracks.
    pub fn song_end_tick(&self) -> Tick {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(PlaylistClip::end_tick)
            .max()
            .unwrap_or(self.time_signature.ticks_per_bar() * 4)
    }

    /// Collects all unique embedded asset hashes referenced anywhere in the project.
    pub fn referenced_asset_hashes(&self) -> Vec<String> {
        let mut hashes = Vec::new();
        for track in &self.tracks {
            if let TrackKind::Instrument(inst) = &track.kind {
                if let AssetRef::Embedded { hash, .. } = &inst.soundfont {
                    if !hashes.contains(hash) {
                        hashes.push(hash.clone());
                    }
                }
            }
            for clip in &track.clips {
                if let ClipKind::Audio {
                    asset: AssetRef::Embedded { hash, .. },
                    ..
                } = &clip.kind
                {
                    if !hashes.contains(hash) {
                        hashes.push(hash.clone());
                    }
                }
            }
        }
        hashes
    }

    /// Collects `(bank, preset)` pairs used for a given embedded SoundFont hash (for Smart Pruning).
    pub fn used_presets_for_soundfont(&self, target_hash: &str) -> Vec<(i32, i32)> {
        let mut pairs = Vec::new();
        for track in &self.tracks {
            if let TrackKind::Instrument(inst) = &track.kind {
                if let AssetRef::Embedded { hash, .. } = &inst.soundfont {
                    if hash == target_hash {
                        let pair = (inst.bank, inst.preset);
                        if !pairs.contains(&pair) {
                            pairs.push(pair);
                        }
                    }
                }
            }
        }
        pairs
    }
}
