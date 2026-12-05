//! Single-source-of-truth Command Pattern & UndoStack shared by UI and (future) MCP.

use crate::automation::{AutomationCurve, AutomationLane, AutomationPoint, AutomationTarget};
use crate::expression::ExpressionConfig;
use crate::fx::{FxKind, FxSlot, LimiterParams};
use crate::ids::{AutomationLaneId, AutomationPointId, ClipId, FxSlotId, NoteId, PatternId, TrackId};
use crate::model::{
    AssetRef, ClipKind, InstrumentConfig, LoopRegion, Note, Pattern, PlaylistClip, Project, Track,
    TrackKind,
};
use crate::music::{build_chord, ChordKind, ScaleConfig};
use crate::time::{GridDivision, Tick, TimeSignature};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned when validating or applying a `Command`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CoreError {
    #[error("track not found: {0}")]
    TrackNotFound(TrackId),
    #[error("pattern not found: {0}")]
    PatternNotFound(PatternId),
    #[error("clip not found: {0}")]
    ClipNotFound(ClipId),
    #[error("note not found: {0}")]
    NoteNotFound(NoteId),
    #[error("fx slot not found: {0}")]
    FxSlotNotFound(FxSlotId),
    #[error("automation lane not found: {0}")]
    AutomationLaneNotFound(AutomationLaneId),
    #[error("automation point not found: {0}")]
    AutomationPointNotFound(AutomationPointId),
    #[error("operation requires an instrument track: {0}")]
    NotAnInstrumentTrack(TrackId),
    #[error("operation requires an audio track: {0}")]
    NotAnAudioTrack(TrackId),
    #[error("clip is not a pattern clip: {0}")]
    NotAPatternClip(ClipId),
    #[error("clip is not an audio clip: {0}")]
    NotAnAudioClip(ClipId),
    #[error("invalid argument: {0}")]
    InvalidArgument(&'static str),
}

/// Target for FX commands (either a specific Track or the Master bus).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FxTarget {
    Track(TrackId),
    Master,
}

/// Controls whether a Piano Roll / Step Sequencer edit stays on this clip only (`Unique`)
/// or propagates the delta operation to all linked sibling patterns (`LinkedGroup`)
/// without overwriting siblings' unique notes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditScope {
    #[default]
    Unique,
    LinkedGroup,
}

/// Every mutating operation on a `Project` goes through this enum so UI and MCP
/// share 100% identical behavior and Undo/Redo semantics.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    // --- Project globals ---
    SetProjectName(String),
    SetBpm(f64),
    SetTimeSignature(TimeSignature),
    SetGridDivision(GridDivision),
    SetScale(ScaleConfig),
    SetLoopRegion(LoopRegion),

    // --- Tracks ---
    AddInstrumentTrack {
        name: String,
        config: InstrumentConfig,
    },
    AddAudioTrack {
        name: String,
    },
    RemoveTrack {
        track_id: TrackId,
    },
    RenameTrack {
        track_id: TrackId,
        name: String,
    },
    SetTrackColor {
        track_id: TrackId,
        color: [u8; 3],
    },
    SetTrackMix {
        track_id: TrackId,
        volume: f32,
        pan: f32,
        muted: bool,
        solo: bool,
    },
    SetTrackInstrument {
        track_id: TrackId,
        config: InstrumentConfig,
    },
    SetTrackExpression {
        track_id: TrackId,
        expression: ExpressionConfig,
    },
    ReorderTrack {
        track_id: TrackId,
        new_index: usize,
    },

    // --- Patterns & Notes (Piano Roll + Step Sequencer) ---
    CreatePattern {
        name: String,
        length_ticks: Tick,
    },
    DeletePattern {
        pattern_id: PatternId,
    },
    RenamePattern {
        pattern_id: PatternId,
        name: String,
    },
    ResizePattern {
        pattern_id: PatternId,
        length_ticks: Tick,
    },
    AddNote {
        pattern_id: PatternId,
        start_tick: Tick,
        duration_tick: Tick,
        pitch: u8,
        velocity: u8,
        /// When true, applies the project's ScaleLockMode (snaps if Snap mode is active).
        respect_scale_lock: bool,
        #[serde(default)]
        scope: EditScope,
    },
    RemoveNote {
        pattern_id: PatternId,
        note_id: NoteId,
        #[serde(default)]
        scope: EditScope,
    },
    UpdateNote {
        pattern_id: PatternId,
        note_id: NoteId,
        start_tick: Tick,
        duration_tick: Tick,
        pitch: u8,
        velocity: u8,
        #[serde(default)]
        scope: EditScope,
    },
    ToggleStep {
        pattern_id: PatternId,
        step_index: u64,
        step_ticks: Tick,
        pitch: u8,
        velocity: u8,
        #[serde(default)]
        scope: EditScope,
    },
    StampChord {
        pattern_id: PatternId,
        start_tick: Tick,
        duration_tick: Tick,
        root_pitch: u8,
        kind: ChordKind,
        velocity: u8,
        #[serde(default)]
        scope: EditScope,
    },

    // --- Playlist Clips (LMMS-style track rows) ---
    /// LMMS-style frictionless clip creation: creates a new Pattern and places a Clip on `track_id`.
    CreateClipWithNewPattern {
        track_id: TrackId,
        start_tick: Tick,
        length_ticks: Tick,
        name: String,
    },
    /// Clones a pattern clip into a linked sibling (independent Pattern sharing `link_group` & `sync_id`s).
    CloneClipLinked {
        track_id: TrackId,
        clip_id: ClipId,
        new_start_tick: Tick,
    },
    /// Clones a pattern clip into a fully independent unlinked Pattern.
    CloneClipUnique {
        track_id: TrackId,
        clip_id: ClipId,
        new_start_tick: Tick,
    },
    /// Links multiple selected clips into a shared `LinkGroupId` (Ctrl+L in Playlist).
    LinkClips {
        clips: Vec<(TrackId, ClipId)>,
    },
    /// Links multiple selected notes within a pattern so they share pitch & velocity (Ctrl+L in Piano Roll).
    LinkNotes {
        pattern_id: PatternId,
        note_ids: Vec<NoteId>,
    },
    /// Unlinks selected notes within a pattern so each becomes independent (Ctrl+U in Piano Roll).
    UnlinkNotes {
        pattern_id: PatternId,
        note_ids: Vec<NoteId>,
    },
    PlacePatternClip {
        track_id: TrackId,
        pattern_id: PatternId,
        start_tick: Tick,
        length_ticks: Option<Tick>,
    },
    PlaceAudioClip {
        track_id: TrackId,
        asset: AssetRef,
        start_tick: Tick,
        length_ticks: Tick,
        trim_start_sec: f64,
        fade_in_sec: f32,
        fade_out_sec: f32,
        gain: f32,
    },
    MoveResizeClip {
        track_id: TrackId,
        clip_id: ClipId,
        start_tick: Tick,
        length_ticks: Tick,
    },
    UpdateAudioClipParams {
        track_id: TrackId,
        clip_id: ClipId,
        trim_start_sec: f64,
        fade_in_sec: f32,
        fade_out_sec: f32,
        gain: f32,
    },
    DeleteClip {
        track_id: TrackId,
        clip_id: ClipId,
    },
    /// Clones the clip's linked pattern into a new independent pattern and rebinds the clip.
    MakeClipUnique {
        track_id: TrackId,
        clip_id: ClipId,
    },

    // --- FX Chain & Master ---
    AddFx {
        target: FxTarget,
        kind: FxKind,
    },
    RemoveFx {
        target: FxTarget,
        slot_id: FxSlotId,
    },
    SetFxParams {
        target: FxTarget,
        slot_id: FxSlotId,
        kind: FxKind,
    },
    SetFxEnabled {
        target: FxTarget,
        slot_id: FxSlotId,
        enabled: bool,
    },
    ReorderFx {
        target: FxTarget,
        slot_id: FxSlotId,
        new_index: usize,
    },
    SetMasterMix {
        volume: f32,
        limiter_enabled: bool,
        limiter: LimiterParams,
    },

    // --- Track Overlay Automation ---
    UpsertAutomationPoint {
        target_owner: FxTarget,
        target: AutomationTarget,
        point_id: Option<AutomationPointId>,
        tick: Tick,
        value: f32,
        curve: AutomationCurve,
    },
    RemoveAutomationPoint {
        target_owner: FxTarget,
        lane_id: AutomationLaneId,
        point_id: AutomationPointId,
    },
    SetAutomationLaneEnabled {
        target_owner: FxTarget,
        lane_id: AutomationLaneId,
        enabled: bool,
    },
    ClearAutomationLane {
        target_owner: FxTarget,
        lane_id: AutomationLaneId,
    },

    // --- Compound Transaction (single Undo step for multi-command edits / MCP batches) ---
    Batch {
        label: String,
        commands: Vec<Command>,
    },
}

/// Information about newly created entities returned when applying a command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOutput {
    pub created_track: Option<TrackId>,
    pub created_pattern: Option<PatternId>,
    pub created_clip: Option<ClipId>,
    pub created_notes: Vec<NoteId>,
    pub created_fx_slot: Option<FxSlotId>,
    pub created_automation_lane: Option<AutomationLaneId>,
    pub created_automation_point: Option<AutomationPointId>,
}

/// Recorded undo entry capturing pre/post project snapshots cleanly.
/// Because `Project` contains only lightweight metadata/notes (audio & SF2 blobs live in
/// external registries/SQLite), snapshot-based undo is 100% bug-free, guarantees exact
/// symmetry for complex operations (DeleteTrack, MakeClipUnique, Batch), and takes microseconds.
#[derive(Clone, Debug)]
struct UndoEntry {
    label: String,
    before: Project,
    after: Project,
}

/// Undo/Redo stack with dirty-state tracking and bounded history.
#[derive(Clone, Debug)]
pub struct UndoStack {
    entries: Vec<UndoEntry>,
    cursor: usize,
    saved_cursor: usize,
    max_entries: usize,
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new(200)
    }
}

impl UndoStack {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: Vec::new(),
            cursor: 0,
            saved_cursor: 0,
            max_entries: max_entries.max(1),
        }
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor < self.entries.len()
    }

    pub fn is_dirty(&self) -> bool {
        self.cursor != self.saved_cursor
    }

    pub fn mark_saved(&mut self) {
        self.saved_cursor = self.cursor;
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.cursor
            .checked_sub(1)
            .and_then(|i| self.entries.get(i))
            .map(|e| e.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.entries.get(self.cursor).map(|e| e.label.as_str())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.cursor = 0;
        self.saved_cursor = 0;
    }

    /// Validates and applies `cmd` to `project`, pushing an atomic entry onto the undo stack.
    pub fn execute(
        &mut self,
        project: &mut Project,
        cmd: Command,
    ) -> Result<CommandOutput, CoreError> {
        let label = command_label(&cmd);
        let before = project.clone();
        let mut working = before.clone();
        let output = apply_command_unchecked(&mut working, cmd)?;
        *project = working.clone();

        // Discard any redo tail
        self.entries.truncate(self.cursor);
        if self.saved_cursor > self.cursor {
            self.saved_cursor = usize::MAX;
        }
        self.entries.push(UndoEntry {
            label,
            before,
            after: working,
        });
        self.cursor = self.entries.len();

        if self.entries.len() > self.max_entries {
            let overflow = self.entries.len() - self.max_entries;
            self.entries.drain(0..overflow);
            self.cursor = self.cursor.saturating_sub(overflow);
            if self.saved_cursor != usize::MAX {
                self.saved_cursor = self.saved_cursor.saturating_sub(overflow);
            }
        }

        Ok(output)
    }

    pub fn undo(&mut self, project: &mut Project) -> bool {
        if self.cursor == 0 {
            return false;
        }
        self.cursor -= 1;
        *project = self.entries[self.cursor].before.clone();
        true
    }

    pub fn redo(&mut self, project: &mut Project) -> bool {
        if self.cursor >= self.entries.len() {
            return false;
        }
        *project = self.entries[self.cursor].after.clone();
        self.cursor += 1;
        true
    }
}

fn command_label(cmd: &Command) -> String {
    match cmd {
        Command::SetProjectName(_) => "Rename Project".into(),
        Command::SetBpm(_) => "Set BPM".into(),
        Command::SetTimeSignature(_) => "Set Time Signature".into(),
        Command::SetGridDivision(_) => "Set Grid Division".into(),
        Command::SetScale(_) => "Set Scale".into(),
        Command::SetLoopRegion(_) => "Set Loop Region".into(),
        Command::AddInstrumentTrack { .. } => "Add Instrument Track".into(),
        Command::AddAudioTrack { .. } => "Add Audio Track".into(),
        Command::RemoveTrack { .. } => "Remove Track".into(),
        Command::RenameTrack { .. } => "Rename Track".into(),
        Command::SetTrackColor { .. } => "Set Track Color".into(),
        Command::SetTrackMix { .. } => "Update Track Mix".into(),
        Command::SetTrackInstrument { .. } => "Set Track Instrument".into(),
        Command::SetTrackExpression { .. } => "Update Track Expression".into(),
        Command::ReorderTrack { .. } => "Reorder Track".into(),
        Command::CreatePattern { .. } => "Create Pattern".into(),
        Command::DeletePattern { .. } => "Delete Pattern".into(),
        Command::RenamePattern { .. } => "Rename Pattern".into(),
        Command::ResizePattern { .. } => "Resize Pattern".into(),
        Command::AddNote { .. } => "Add Note".into(),
        Command::RemoveNote { .. } => "Remove Note".into(),
        Command::UpdateNote { .. } => "Update Note".into(),
        Command::ToggleStep { .. } => "Toggle Step".into(),
        Command::StampChord { .. } => "Stamp Chord".into(),
        Command::CreateClipWithNewPattern { .. } => "Create Clip".into(),
        Command::CloneClipLinked { .. } => "Linked Clone Clip".into(),
        Command::CloneClipUnique { .. } => "Duplicate Clip".into(),
        Command::LinkClips { .. } => "Link Clips".into(),
        Command::LinkNotes { .. } => "Link Notes".into(),
        Command::UnlinkNotes { .. } => "Unlink Notes".into(),
        Command::PlacePatternClip { .. } => "Place Pattern Clip".into(),
        Command::PlaceAudioClip { .. } => "Place Audio Clip".into(),
        Command::MoveResizeClip { .. } => "Move/Resize Clip".into(),
        Command::UpdateAudioClipParams { .. } => "Update Audio Clip".into(),
        Command::DeleteClip { .. } => "Delete Clip".into(),
        Command::MakeClipUnique { .. } => "Make Clip Unique".into(),
        Command::AddFx { .. } => "Add FX".into(),
        Command::RemoveFx { .. } => "Remove FX".into(),
        Command::SetFxParams { .. } => "Update FX Params".into(),
        Command::SetFxEnabled { .. } => "Toggle FX".into(),
        Command::ReorderFx { .. } => "Reorder FX".into(),
        Command::SetMasterMix { .. } => "Update Master Mix".into(),
        Command::UpsertAutomationPoint { .. } => "Edit Automation".into(),
        Command::RemoveAutomationPoint { .. } => "Remove Automation Point".into(),
        Command::SetAutomationLaneEnabled { .. } => "Toggle Automation Lane".into(),
        Command::ClearAutomationLane { .. } => "Clear Automation Lane".into(),
        Command::Batch { label, .. } => label.clone(),
    }
}

fn target_pattern_ids(
    project: &Project,
    pattern_id: PatternId,
    scope: EditScope,
) -> Result<Vec<PatternId>, CoreError> {
    let pat = project
        .pattern(pattern_id)
        .ok_or(CoreError::PatternNotFound(pattern_id))?;
    match (scope, pat.link_group) {
        (EditScope::LinkedGroup, Some(group)) => Ok(project
            .patterns
            .iter()
            .filter(|p| p.link_group == Some(group))
            .map(|p| p.id)
            .collect()),
        _ => Ok(vec![pattern_id]),
    }
}

fn fx_chain_mut(project: &mut Project, target: FxTarget) -> Result<&mut Vec<FxSlot>, CoreError> {
    match target {
        FxTarget::Track(id) => Ok(&mut project
            .track_mut(id)
            .ok_or(CoreError::TrackNotFound(id))?
            .fx_chain),
        FxTarget::Master => Ok(&mut project.master.fx_chain),
    }
}

fn automations_mut(
    project: &mut Project,
    owner: FxTarget,
) -> Result<&mut Vec<AutomationLane>, CoreError> {
    match owner {
        FxTarget::Track(id) => Ok(&mut project
            .track_mut(id)
            .ok_or(CoreError::TrackNotFound(id))?
            .automations),
        FxTarget::Master => Ok(&mut project.master.automations),
    }
}

fn apply_command_unchecked(
    project: &mut Project,
    cmd: Command,
) -> Result<CommandOutput, CoreError> {
    let mut out = CommandOutput::default();
    match cmd {
        Command::SetProjectName(name) => {
            project.name = name;
        }
        Command::SetBpm(bpm) => {
            if !bpm.is_finite() {
                return Err(CoreError::InvalidArgument("bpm must be finite"));
            }
            project.bpm = bpm.clamp(20.0, 400.0);
        }
        Command::SetTimeSignature(ts) => {
            project.time_signature = TimeSignature::new(ts.numerator, ts.denominator);
        }
        Command::SetGridDivision(div) => {
            project.grid_division = div;
        }
        Command::SetScale(scale) => {
            project.scale = ScaleConfig::new(scale.root, scale.kind, scale.mode);
        }
        Command::SetLoopRegion(mut region) => {
            if region.end_tick <= region.start_tick {
                region.end_tick = region.start_tick + project.time_signature.ticks_per_bar();
            }
            project.loop_region = region;
        }

        Command::AddInstrumentTrack { name, mut config } => {
            config.expression = config.expression.clamped();
            let id = project.id_gen.next_track();
            project.tracks.push(Track::new_instrument(id, name, config));
            out.created_track = Some(id);
        }
        Command::AddAudioTrack { name } => {
            let id = project.id_gen.next_track();
            project.tracks.push(Track::new_audio(id, name));
            out.created_track = Some(id);
        }
        Command::RemoveTrack { track_id } => {
            let pos = project
                .tracks
                .iter()
                .position(|t| t.id == track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            project.tracks.remove(pos);
        }
        Command::RenameTrack { track_id, name } => {
            let track = project
                .track_mut(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            track.name = name;
        }
        Command::SetTrackColor { track_id, color } => {
            let track = project
                .track_mut(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            track.color = color;
        }
        Command::SetTrackMix {
            track_id,
            volume,
            pan,
            muted,
            solo,
        } => {
            let track = project
                .track_mut(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            track.volume = volume.clamp(0.0, 1.5);
            track.pan = pan.clamp(-1.0, 1.0);
            track.muted = muted;
            track.solo = solo;
        }
        Command::SetTrackInstrument {
            track_id,
            mut config,
        } => {
            config.expression = config.expression.clamped();
            let track = project
                .track_mut(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            match &mut track.kind {
                TrackKind::Instrument(inst) => *inst = config,
                TrackKind::Audio => return Err(CoreError::NotAnInstrumentTrack(track_id)),
            }
        }
        Command::SetTrackExpression {
            track_id,
            expression,
        } => {
            let track = project
                .track_mut(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            match &mut track.kind {
                TrackKind::Instrument(inst) => inst.expression = expression.clamped(),
                TrackKind::Audio => return Err(CoreError::NotAnInstrumentTrack(track_id)),
            }
        }
        Command::ReorderTrack {
            track_id,
            new_index,
        } => {
            let pos = project
                .tracks
                .iter()
                .position(|t| t.id == track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            let track = project.tracks.remove(pos);
            let clamped = new_index.min(project.tracks.len());
            project.tracks.insert(clamped, track);
        }

        Command::CreatePattern { name, length_ticks } => {
            let id = project.id_gen.next_pattern();
            project
                .patterns
                .push(Pattern::new(id, name, length_ticks));
            out.created_pattern = Some(id);
        }
        Command::DeletePattern { pattern_id } => {
            let pos = project
                .patterns
                .iter()
                .position(|p| p.id == pattern_id)
                .ok_or(CoreError::PatternNotFound(pattern_id))?;
            project.patterns.remove(pos);
            // Also remove any playlist clips referencing the deleted pattern
            for track in &mut project.tracks {
                track
                    .clips
                    .retain(|c| c.pattern_id() != Some(pattern_id));
            }
        }
        Command::RenamePattern { pattern_id, name } => {
            let pat = project
                .pattern_mut(pattern_id)
                .ok_or(CoreError::PatternNotFound(pattern_id))?;
            pat.name = name;
        }
        Command::ResizePattern {
            pattern_id,
            length_ticks,
        } => {
            if length_ticks == 0 {
                return Err(CoreError::InvalidArgument("pattern length must be > 0"));
            }
            let pat = project
                .pattern_mut(pattern_id)
                .ok_or(CoreError::PatternNotFound(pattern_id))?;
            pat.length_ticks = length_ticks;
        }
        Command::AddNote {
            pattern_id,
            start_tick,
            duration_tick,
            pitch,
            velocity,
            respect_scale_lock,
            scope,
        } => {
            let final_pitch = if respect_scale_lock {
                project.scale.apply_lock(pitch)
            } else {
                pitch.min(127)
            };
            let target_ids = target_pattern_ids(project, pattern_id, scope)?;
            let sync_id = project.id_gen.next_sync_id();
            for pid in target_ids {
                let note_id = project.id_gen.next_note();
                let pat = project.pattern_mut(pid).unwrap();
                pat.notes.push(
                    Note::new(note_id, start_tick, duration_tick, final_pitch, velocity)
                        .with_sync_id(sync_id),
                );
                pat.notes.sort_by_key(|n| (n.start_tick, n.pitch, n.id.raw()));
                if pid == pattern_id {
                    out.created_notes.push(note_id);
                }
            }
        }
        Command::RemoveNote {
            pattern_id,
            note_id,
            scope,
        } => {
            let sync_id = {
                let pat = project
                    .pattern(pattern_id)
                    .ok_or(CoreError::PatternNotFound(pattern_id))?;
                pat.notes
                    .iter()
                    .find(|n| n.id == note_id)
                    .ok_or(CoreError::NoteNotFound(note_id))?
                    .sync_id
            };
            let target_ids = target_pattern_ids(project, pattern_id, scope)?;
            for pid in target_ids {
                let pat = project.pattern_mut(pid).unwrap();
                if pid == pattern_id {
                    pat.notes.retain(|n| n.id != note_id);
                } else if sync_id != 0 {
                    pat.notes.retain(|n| n.sync_id != sync_id);
                }
            }
        }
        Command::UpdateNote {
            pattern_id,
            note_id,
            start_tick,
            duration_tick,
            pitch,
            velocity,
            scope,
        } => {
            let (sync_id, intra_group) = {
                let pat = project
                    .pattern(pattern_id)
                    .ok_or(CoreError::PatternNotFound(pattern_id))?;
                let n = pat
                    .notes
                    .iter()
                    .find(|n| n.id == note_id)
                    .ok_or(CoreError::NoteNotFound(note_id))?;
                (n.sync_id, n.note_link_group)
            };
            let target_ids = target_pattern_ids(project, pattern_id, scope)?;
            let clamped_pitch = pitch.min(127);
            let clamped_vel = velocity.clamp(1, 127);
            for pid in target_ids {
                let pat = project.pattern_mut(pid).unwrap();
                let maybe_note = if pid == pattern_id {
                    pat.notes.iter_mut().find(|n| n.id == note_id)
                } else if sync_id != 0 {
                    pat.notes.iter_mut().find(|n| n.sync_id == sync_id)
                } else {
                    None
                };
                if let Some(note) = maybe_note {
                    note.start_tick = start_tick;
                    note.duration_tick = duration_tick.max(1);
                    note.pitch = clamped_pitch;
                    note.velocity = clamped_vel;
                }
                // Propagate pitch & velocity to intra-pattern linked note siblings
                if let Some(lg) = intra_group {
                    for sibling in &mut pat.notes {
                        if sibling.note_link_group == Some(lg) {
                            sibling.pitch = clamped_pitch;
                            sibling.velocity = clamped_vel;
                        }
                    }
                }
                pat.notes.sort_by_key(|n| (n.start_tick, n.pitch, n.id.raw()));
            }
        }
        Command::ToggleStep {
            pattern_id,
            step_index,
            step_ticks,
            pitch,
            velocity,
            scope,
        } => {
            if step_ticks == 0 {
                return Err(CoreError::InvalidArgument("step_ticks must be > 0"));
            }
            let existing = project
                .pattern(pattern_id)
                .ok_or(CoreError::PatternNotFound(pattern_id))?
                .note_at_step(step_index, step_ticks, pitch);
            if let Some(note_id) = existing {
                let _ = apply_command_unchecked(
                    project,
                    Command::RemoveNote {
                        pattern_id,
                        note_id,
                        scope,
                    },
                )?;
            } else {
                let sub = apply_command_unchecked(
                    project,
                    Command::AddNote {
                        pattern_id,
                        start_tick: step_index.saturating_mul(step_ticks),
                        duration_tick: step_ticks,
                        pitch,
                        velocity,
                        respect_scale_lock: false,
                        scope,
                    },
                )?;
                out.created_notes.extend(sub.created_notes);
            }
        }
        Command::StampChord {
            pattern_id,
            start_tick,
            duration_tick,
            root_pitch,
            kind,
            velocity,
            scope,
        } => {
            let pitches = build_chord(root_pitch, kind, &project.scale);
            let target_ids = target_pattern_ids(project, pattern_id, scope)?;
            for p in pitches {
                let sync_id = project.id_gen.next_sync_id();
                for &pid in &target_ids {
                    let note_id = project.id_gen.next_note();
                    let pat = project.pattern_mut(pid).unwrap();
                    pat.notes.push(
                        Note::new(note_id, start_tick, duration_tick, p, velocity)
                            .with_sync_id(sync_id),
                    );
                    pat.notes.sort_by_key(|n| (n.start_tick, n.pitch, n.id.raw()));
                    if pid == pattern_id {
                        out.created_notes.push(note_id);
                    }
                }
            }
        }

        Command::CreateClipWithNewPattern {
            track_id,
            start_tick,
            length_ticks,
            name,
        } => {
            let track = project
                .track(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            if !matches!(track.kind, TrackKind::Instrument(_)) {
                return Err(CoreError::NotAnInstrumentTrack(track_id));
            }
            let pat_id = project.id_gen.next_pattern();
            project.patterns.push(Pattern::new(pat_id, name, length_ticks));
            let clip_id = project.id_gen.next_clip();
            let track = project.track_mut(track_id).unwrap();
            track.clips.push(PlaylistClip {
                id: clip_id,
                start_tick,
                length_ticks: length_ticks.max(1),
                kind: ClipKind::Pattern { pattern_id: pat_id },
            });
            track.clips.sort_by_key(|c| (c.start_tick, c.id.raw()));
            out.created_pattern = Some(pat_id);
            out.created_clip = Some(clip_id);
        }
        Command::CloneClipLinked {
            track_id,
            clip_id,
            new_start_tick,
        } => {
            let (old_pat_id, clip_len) = {
                let track = project
                    .track(track_id)
                    .ok_or(CoreError::TrackNotFound(track_id))?;
                let clip = track
                    .clips
                    .iter()
                    .find(|c| c.id == clip_id)
                    .ok_or(CoreError::ClipNotFound(clip_id))?;
                (
                    clip.pattern_id().ok_or(CoreError::NotAPatternClip(clip_id))?,
                    clip.length_ticks,
                )
            };
            // Ensure source pattern has a LinkGroupId
            let group_id = match project
                .pattern(old_pat_id)
                .ok_or(CoreError::PatternNotFound(old_pat_id))?
                .link_group
            {
                Some(g) => g,
                None => {
                    let g = project.id_gen.next_link_group();
                    project.pattern_mut(old_pat_id).unwrap().link_group = Some(g);
                    g
                }
            };
            let source = project.pattern(old_pat_id).unwrap().clone();
            let new_pat_id = project.id_gen.next_pattern();
            let mut cloned_notes = Vec::with_capacity(source.notes.len());
            for n in &source.notes {
                let nid = project.id_gen.next_note();
                // Preserve sync_id across linked siblings!
                cloned_notes.push(Note {
                    id: nid,
                    sync_id: if n.sync_id != 0 { n.sync_id } else { n.id.raw() },
                    ..*n
                });
            }
            project.patterns.push(Pattern {
                id: new_pat_id,
                name: source.name.clone(),
                length_ticks: source.length_ticks,
                notes: cloned_notes,
                link_group: Some(group_id),
            });
            let new_clip_id = project.id_gen.next_clip();
            let track = project.track_mut(track_id).unwrap();
            track.clips.push(PlaylistClip {
                id: new_clip_id,
                start_tick: new_start_tick,
                length_ticks: clip_len,
                kind: ClipKind::Pattern {
                    pattern_id: new_pat_id,
                },
            });
            track.clips.sort_by_key(|c| (c.start_tick, c.id.raw()));
            out.created_pattern = Some(new_pat_id);
            out.created_clip = Some(new_clip_id);
        }
        Command::CloneClipUnique {
            track_id,
            clip_id,
            new_start_tick,
        } => {
            let (old_pat_id, clip_len) = {
                let track = project
                    .track(track_id)
                    .ok_or(CoreError::TrackNotFound(track_id))?;
                let clip = track
                    .clips
                    .iter()
                    .find(|c| c.id == clip_id)
                    .ok_or(CoreError::ClipNotFound(clip_id))?;
                (
                    clip.pattern_id().ok_or(CoreError::NotAPatternClip(clip_id))?,
                    clip.length_ticks,
                )
            };
            let source = project
                .pattern(old_pat_id)
                .ok_or(CoreError::PatternNotFound(old_pat_id))?
                .clone();
            let new_pat_id = project.id_gen.next_pattern();
            let mut cloned_notes = Vec::with_capacity(source.notes.len());
            for n in &source.notes {
                let nid = project.id_gen.next_note();
                let sid = project.id_gen.next_sync_id();
                cloned_notes.push(Note {
                    id: nid,
                    sync_id: sid,
                    ..*n
                });
            }
            project.patterns.push(Pattern {
                id: new_pat_id,
                name: source.name.clone(),
                length_ticks: source.length_ticks,
                notes: cloned_notes,
                link_group: None,
            });
            let new_clip_id = project.id_gen.next_clip();
            let track = project.track_mut(track_id).unwrap();
            track.clips.push(PlaylistClip {
                id: new_clip_id,
                start_tick: new_start_tick,
                length_ticks: clip_len,
                kind: ClipKind::Pattern {
                    pattern_id: new_pat_id,
                },
            });
            track.clips.sort_by_key(|c| (c.start_tick, c.id.raw()));
            out.created_pattern = Some(new_pat_id);
            out.created_clip = Some(new_clip_id);
        }
        Command::LinkClips { clips } => {
            if clips.len() < 2 {
                return Ok(out);
            }
            let mut pat_ids = Vec::new();
            let mut existing_group = None;
            for (tid, cid) in clips {
                if let Some(pid) = project
                    .track(tid)
                    .and_then(|t| t.clips.iter().find(|c| c.id == cid))
                    .and_then(|c| c.pattern_id())
                {
                    if existing_group.is_none() {
                        existing_group = project.pattern(pid).and_then(|p| p.link_group);
                    }
                    if !pat_ids.contains(&pid) {
                        pat_ids.push(pid);
                    }
                }
            }
            if pat_ids.len() >= 2 {
                let group = existing_group.unwrap_or_else(|| project.id_gen.next_link_group());
                for pid in pat_ids {
                    if let Some(p) = project.pattern_mut(pid) {
                        p.link_group = Some(group);
                    }
                }
            }
        }
        Command::LinkNotes {
            pattern_id,
            note_ids,
        } => {
            if note_ids.len() < 2 {
                return Ok(out);
            }
            let group = {
                let pat = project
                    .pattern(pattern_id)
                    .ok_or(CoreError::PatternNotFound(pattern_id))?;
                pat.notes
                    .iter()
                    .find(|n| note_ids.contains(&n.id) && n.note_link_group.is_some())
                    .and_then(|n| n.note_link_group)
            }
            .unwrap_or_else(|| project.id_gen.next_link_group());
            let pat = project
                .pattern_mut(pattern_id)
                .ok_or(CoreError::PatternNotFound(pattern_id))?;
            // Align linked notes to the first selected note's pitch & velocity
            let anchor = pat
                .notes
                .iter()
                .find(|n| note_ids.contains(&n.id))
                .map(|n| (n.pitch, n.velocity));
            for n in &mut pat.notes {
                if note_ids.contains(&n.id) {
                    n.note_link_group = Some(group);
                    if let Some((ap, av)) = anchor {
                        n.pitch = ap;
                        n.velocity = av;
                    }
                }
            }
        }
        Command::UnlinkNotes {
            pattern_id,
            note_ids,
        } => {
            let pat = project
                .pattern_mut(pattern_id)
                .ok_or(CoreError::PatternNotFound(pattern_id))?;
            for n in &mut pat.notes {
                if note_ids.contains(&n.id) {
                    n.note_link_group = None;
                }
            }
        }
        Command::PlacePatternClip {
            track_id,
            pattern_id,
            start_tick,
            length_ticks,
        } => {
            let default_len = project
                .pattern(pattern_id)
                .ok_or(CoreError::PatternNotFound(pattern_id))?
                .length_ticks;
            let track = project
                .track(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            if !matches!(track.kind, TrackKind::Instrument(_)) {
                return Err(CoreError::NotAnInstrumentTrack(track_id));
            }
            let clip_id = project.id_gen.next_clip();
            let clip = PlaylistClip {
                id: clip_id,
                start_tick,
                length_ticks: length_ticks.unwrap_or(default_len).max(1),
                kind: ClipKind::Pattern { pattern_id },
            };
            let track = project.track_mut(track_id).unwrap();
            track.clips.push(clip);
            track.clips.sort_by_key(|c| (c.start_tick, c.id.raw()));
            out.created_clip = Some(clip_id);
        }
        Command::PlaceAudioClip {
            track_id,
            asset,
            start_tick,
            length_ticks,
            trim_start_sec,
            fade_in_sec,
            fade_out_sec,
            gain,
        } => {
            let track = project
                .track(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            if !matches!(track.kind, TrackKind::Audio) {
                return Err(CoreError::NotAnAudioTrack(track_id));
            }
            let clip_id = project.id_gen.next_clip();
            let clip = PlaylistClip {
                id: clip_id,
                start_tick,
                length_ticks: length_ticks.max(1),
                kind: ClipKind::Audio {
                    asset,
                    trim_start_sec: trim_start_sec.max(0.0),
                    fade_in_sec: fade_in_sec.max(0.0),
                    fade_out_sec: fade_out_sec.max(0.0),
                    gain: gain.clamp(0.0, 2.0),
                },
            };
            let track = project.track_mut(track_id).unwrap();
            track.clips.push(clip);
            track.clips.sort_by_key(|c| (c.start_tick, c.id.raw()));
            out.created_clip = Some(clip_id);
        }
        Command::MoveResizeClip {
            track_id,
            clip_id,
            start_tick,
            length_ticks,
        } => {
            let track = project
                .track_mut(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            let clip = track
                .clips
                .iter_mut()
                .find(|c| c.id == clip_id)
                .ok_or(CoreError::ClipNotFound(clip_id))?;
            clip.start_tick = start_tick;
            clip.length_ticks = length_ticks.max(1);
            track.clips.sort_by_key(|c| (c.start_tick, c.id.raw()));
        }
        Command::UpdateAudioClipParams {
            track_id,
            clip_id,
            trim_start_sec,
            fade_in_sec,
            fade_out_sec,
            gain,
        } => {
            let track = project
                .track_mut(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            let clip = track
                .clips
                .iter_mut()
                .find(|c| c.id == clip_id)
                .ok_or(CoreError::ClipNotFound(clip_id))?;
            match &mut clip.kind {
                ClipKind::Audio {
                    trim_start_sec: t,
                    fade_in_sec: fi,
                    fade_out_sec: fo,
                    gain: g,
                    ..
                } => {
                    *t = trim_start_sec.max(0.0);
                    *fi = fade_in_sec.max(0.0);
                    *fo = fade_out_sec.max(0.0);
                    *g = gain.clamp(0.0, 2.0);
                }
                ClipKind::Pattern { .. } => return Err(CoreError::NotAnAudioClip(clip_id)),
            }
        }
        Command::DeleteClip { track_id, clip_id } => {
            let track = project
                .track_mut(track_id)
                .ok_or(CoreError::TrackNotFound(track_id))?;
            let pos = track
                .clips
                .iter()
                .position(|c| c.id == clip_id)
                .ok_or(CoreError::ClipNotFound(clip_id))?;
            track.clips.remove(pos);
        }
        Command::MakeClipUnique { track_id, clip_id } => {
            let old_pat_id = {
                let track = project
                    .track(track_id)
                    .ok_or(CoreError::TrackNotFound(track_id))?;
                let clip = track
                    .clips
                    .iter()
                    .find(|c| c.id == clip_id)
                    .ok_or(CoreError::ClipNotFound(clip_id))?;
                clip.pattern_id().ok_or(CoreError::NotAPatternClip(clip_id))?
            };
            let source = project
                .pattern(old_pat_id)
                .ok_or(CoreError::PatternNotFound(old_pat_id))?
                .clone();
            let new_pat_id = project.id_gen.next_pattern();
            let mut cloned_notes = Vec::with_capacity(source.notes.len());
            for n in &source.notes {
                let nid = project.id_gen.next_note();
                cloned_notes.push(Note { id: nid, ..*n });
            }
            project.patterns.push(Pattern {
                id: new_pat_id,
                name: source.name.clone(),
                length_ticks: source.length_ticks,
                notes: cloned_notes,
                link_group: None,
            });
            let track = project.track_mut(track_id).unwrap();
            let clip = track.clips.iter_mut().find(|c| c.id == clip_id).unwrap();
            clip.kind = ClipKind::Pattern {
                pattern_id: new_pat_id,
            };
            out.created_pattern = Some(new_pat_id);
        }

        Command::AddFx { target, kind } => {
            let slot_id = project.id_gen.next_fx_slot();
            let chain = fx_chain_mut(project, target)?;
            chain.push(FxSlot::new(slot_id, kind));
            out.created_fx_slot = Some(slot_id);
        }
        Command::RemoveFx { target, slot_id } => {
            let chain = fx_chain_mut(project, target)?;
            let pos = chain
                .iter()
                .position(|s| s.id == slot_id)
                .ok_or(CoreError::FxSlotNotFound(slot_id))?;
            chain.remove(pos);
        }
        Command::SetFxParams {
            target,
            slot_id,
            kind,
        } => {
            let chain = fx_chain_mut(project, target)?;
            let slot = chain
                .iter_mut()
                .find(|s| s.id == slot_id)
                .ok_or(CoreError::FxSlotNotFound(slot_id))?;
            slot.kind = kind.clamped();
        }
        Command::SetFxEnabled {
            target,
            slot_id,
            enabled,
        } => {
            let chain = fx_chain_mut(project, target)?;
            let slot = chain
                .iter_mut()
                .find(|s| s.id == slot_id)
                .ok_or(CoreError::FxSlotNotFound(slot_id))?;
            slot.enabled = enabled;
        }
        Command::ReorderFx {
            target,
            slot_id,
            new_index,
        } => {
            let chain = fx_chain_mut(project, target)?;
            let pos = chain
                .iter()
                .position(|s| s.id == slot_id)
                .ok_or(CoreError::FxSlotNotFound(slot_id))?;
            let slot = chain.remove(pos);
            let clamped = new_index.min(chain.len());
            chain.insert(clamped, slot);
        }
        Command::SetMasterMix {
            volume,
            limiter_enabled,
            limiter,
        } => {
            project.master.volume = volume.clamp(0.0, 1.5);
            project.master.limiter_enabled = limiter_enabled;
            if let FxKind::Limiter(clamped) = FxKind::Limiter(limiter).clamped() {
                project.master.limiter = clamped;
            }
        }

        Command::UpsertAutomationPoint {
            target_owner,
            target,
            point_id,
            tick,
            value,
            curve,
        } => {
            let existing_lane_id = {
                let lanes = automations_mut(project, target_owner)?;
                lanes.iter().find(|l| l.target == target).map(|l| l.id)
            };
            let lane_id = match existing_lane_id {
                Some(id) => id,
                None => {
                    let id = project.id_gen.next_automation_lane();
                    let lanes = automations_mut(project, target_owner)?;
                    lanes.push(AutomationLane::new(id, target));
                    out.created_automation_lane = Some(id);
                    id
                }
            };
            let pid = match point_id {
                Some(id) => id,
                None => {
                    let id = project.id_gen.next_automation_point();
                    out.created_automation_point = Some(id);
                    id
                }
            };
            let lanes = automations_mut(project, target_owner)?;
            let lane = lanes
                .iter_mut()
                .find(|l| l.id == lane_id)
                .ok_or(CoreError::AutomationLaneNotFound(lane_id))?;
            lane.upsert_point(AutomationPoint {
                id: pid,
                tick,
                value,
                curve,
            });
        }
        Command::RemoveAutomationPoint {
            target_owner,
            lane_id,
            point_id,
        } => {
            let lanes = automations_mut(project, target_owner)?;
            let lane = lanes
                .iter_mut()
                .find(|l| l.id == lane_id)
                .ok_or(CoreError::AutomationLaneNotFound(lane_id))?;
            lane.remove_point(point_id)
                .ok_or(CoreError::AutomationPointNotFound(point_id))?;
        }
        Command::SetAutomationLaneEnabled {
            target_owner,
            lane_id,
            enabled,
        } => {
            let lanes = automations_mut(project, target_owner)?;
            let lane = lanes
                .iter_mut()
                .find(|l| l.id == lane_id)
                .ok_or(CoreError::AutomationLaneNotFound(lane_id))?;
            lane.enabled = enabled;
        }
        Command::ClearAutomationLane {
            target_owner,
            lane_id,
        } => {
            let lanes = automations_mut(project, target_owner)?;
            let lane = lanes
                .iter_mut()
                .find(|l| l.id == lane_id)
                .ok_or(CoreError::AutomationLaneNotFound(lane_id))?;
            lane.points.clear();
        }

        Command::Batch { commands, .. } => {
            for sub in commands {
                let sub_out = apply_command_unchecked(project, sub)?;
                if sub_out.created_track.is_some() {
                    out.created_track = sub_out.created_track;
                }
                if sub_out.created_pattern.is_some() {
                    out.created_pattern = sub_out.created_pattern;
                }
                if sub_out.created_clip.is_some() {
                    out.created_clip = sub_out.created_clip;
                }
                out.created_notes.extend(sub_out.created_notes);
                if sub_out.created_fx_slot.is_some() {
                    out.created_fx_slot = sub_out.created_fx_slot;
                }
                if sub_out.created_automation_lane.is_some() {
                    out.created_automation_lane = sub_out.created_automation_lane;
                }
                if sub_out.created_automation_point.is_some() {
                    out.created_automation_point = sub_out.created_automation_point;
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::ExpressionPreset;
    use crate::fx::ReverbParams;
    use crate::music::{theory_check, ScaleKind, ScaleLockMode};
    use crate::time::PPQ;

    #[test]
    fn full_command_lifecycle_undo_redo_symmetry() {
        let mut project = Project::new("Gothic Test");
        let mut undo = UndoStack::default();
        assert!(!undo.is_dirty());

        let t_out = undo
            .execute(
                &mut project,
                Command::AddInstrumentTrack {
                    name: "Cello".into(),
                    config: InstrumentConfig {
                        preset: 42,
                        expression: ExpressionPreset::ExpressiveStrings.config(),
                        ..Default::default()
                    },
                },
            )
            .unwrap();
        let tid = t_out.created_track.unwrap();
        assert!(undo.is_dirty());

        let p_out = undo
            .execute(
                &mut project,
                Command::CreatePattern {
                    name: "Intro".into(),
                    length_ticks: PPQ * 4,
                },
            )
            .unwrap();
        let pid = p_out.created_pattern.unwrap();

        // Stamp a diatonic triad in A minor
        let c_out = undo
            .execute(
                &mut project,
                Command::StampChord {
                    pattern_id: pid,
                    start_tick: 0,
                    duration_tick: PPQ * 2,
                    root_pitch: 57, // A3
                    kind: ChordKind::DiatonicTriad,
                    velocity: 100,
                    scope: EditScope::Unique,
                },
            )
            .unwrap();
        assert_eq!(c_out.created_notes.len(), 3);

        // Place two linked clips, then Make Unique on the second
        let c1 = undo
            .execute(
                &mut project,
                Command::PlacePatternClip {
                    track_id: tid,
                    pattern_id: pid,
                    start_tick: 0,
                    length_ticks: None,
                },
            )
            .unwrap()
            .created_clip
            .unwrap();
        let c2 = undo
            .execute(
                &mut project,
                Command::PlacePatternClip {
                    track_id: tid,
                    pattern_id: pid,
                    start_tick: PPQ * 4,
                    length_ticks: None,
                },
            )
            .unwrap()
            .created_clip
            .unwrap();
        assert_ne!(c1, c2);

        let uniq = undo
            .execute(
                &mut project,
                Command::MakeClipUnique {
                    track_id: tid,
                    clip_id: c2,
                },
            )
            .unwrap();
        let pid2 = uniq.created_pattern.unwrap();
        assert_ne!(pid, pid2);
        assert_eq!(project.patterns.len(), 2);

        // Add Cathedral Reverb + Volume Automation
        let fx_id = undo
            .execute(
                &mut project,
                Command::AddFx {
                    target: FxTarget::Track(tid),
                    kind: FxKind::Reverb(ReverbParams {
                        room_size: 0.92,
                        damping: 0.4,
                        mix: 0.35,
                        ..Default::default()
                    }),
                },
            )
            .unwrap()
            .created_fx_slot
            .unwrap();
        assert_eq!(project.track(tid).unwrap().fx_chain[0].id, fx_id);

        undo.execute(
            &mut project,
            Command::UpsertAutomationPoint {
                target_owner: FxTarget::Track(tid),
                target: AutomationTarget::TrackVolume,
                point_id: None,
                tick: 0,
                value: 0.2,
                curve: AutomationCurve::Smooth,
            },
        )
        .unwrap();

        // Theory check: all A minor diatonic triad notes must be in scale
        let report = theory_check(&project);
        assert_eq!(report.out_of_scale.len(), 0);
        assert_eq!(report.total_notes_checked, 6);

        // Undo everything back to empty project
        let snapshot_end = project.clone();
        while undo.can_undo() {
            assert!(undo.undo(&mut project));
        }
        assert!(project.tracks.is_empty());
        assert!(project.patterns.is_empty());
        assert!(!undo.is_dirty());

        // Redo everything back to exact identical state
        while undo.can_redo() {
            assert!(undo.redo(&mut project));
        }
        assert_eq!(project, snapshot_end);
    }

    #[test]
    fn batch_command_is_single_atomic_undo_and_rolls_back_on_error() {
        let mut project = Project::new("Batch Test");
        let mut undo = UndoStack::default();
        let pid = undo
            .execute(
                &mut project,
                Command::CreatePattern {
                    name: "Beat".into(),
                    length_ticks: PPQ * 4,
                },
            )
            .unwrap()
            .created_pattern
            .unwrap();

        // Failing batch must not mutate project
        let err = undo.execute(
            &mut project,
            Command::Batch {
                label: "Bad Batch".into(),
                commands: vec![
                    Command::SetBpm(140.0),
                    Command::RemoveTrack {
                        track_id: TrackId::new(999),
                    },
                ],
            },
        );
        assert!(err.is_err());
        assert_eq!(project.bpm, 120.0);

        // Successful batch undoes in one step
        undo.execute(
            &mut project,
            Command::Batch {
                label: "4-on-the-floor".into(),
                commands: (0..4)
                    .map(|step| Command::ToggleStep {
                        pattern_id: pid,
                        step_index: step,
                        step_ticks: PPQ,
                        pitch: 36,
                        velocity: 110,
                        scope: EditScope::Unique,
                    })
                    .collect(),
            },
        )
        .unwrap();
        assert_eq!(project.pattern(pid).unwrap().notes.len(), 4);
        assert!(undo.undo(&mut project));
        assert_eq!(project.pattern(pid).unwrap().notes.len(), 0);
    }

    #[test]
    fn scale_lock_snap_applies_when_requested() {
        let mut project = Project::new("Scale Test");
        let mut undo = UndoStack::default();
        undo.execute(
            &mut project,
            Command::SetScale(ScaleConfig::new(0, ScaleKind::Major, ScaleLockMode::Snap)),
        )
        .unwrap();
        let pid = undo
            .execute(
                &mut project,
                Command::CreatePattern {
                    name: "Lead".into(),
                    length_ticks: PPQ * 4,
                },
            )
            .unwrap()
            .created_pattern
            .unwrap();
        undo.execute(
            &mut project,
            Command::AddNote {
                pattern_id: pid,
                start_tick: 0,
                duration_tick: PPQ,
                pitch: 61, // C#4 -> should snap to C4 (60)
                velocity: 100,
                respect_scale_lock: true,
                scope: EditScope::Unique,
            },
        )
        .unwrap();
        assert_eq!(project.pattern(pid).unwrap().notes[0].pitch, 60);
    }

    #[test]
    fn linked_mode_propagates_deltas_while_preserving_unique_notes() {
        let mut project = Project::new("Linked Delta Test");
        let mut undo = UndoStack::default();
        let tid = undo
            .execute(
                &mut project,
                Command::AddInstrumentTrack {
                    name: "Lead".into(),
                    config: InstrumentConfig::default(),
                },
            )
            .unwrap()
            .created_track
            .unwrap();
        let c1_out = undo
            .execute(
                &mut project,
                Command::CreateClipWithNewPattern {
                    track_id: tid,
                    start_tick: 0,
                    length_ticks: PPQ * 4,
                    name: "Chorus".into(),
                },
            )
            .unwrap();
        let pat_a = c1_out.created_pattern.unwrap();
        let clip_a = c1_out.created_clip.unwrap();

        // Add base note C4 to pat_a
        let base_note_a = undo
            .execute(
                &mut project,
                Command::AddNote {
                    pattern_id: pat_a,
                    start_tick: 0,
                    duration_tick: PPQ,
                    pitch: 60,
                    velocity: 100,
                    respect_scale_lock: false,
                    scope: EditScope::Unique,
                },
            )
            .unwrap()
            .created_notes[0];

        // Create linked sibling clip_b (pat_b)
        let pat_b = undo
            .execute(
                &mut project,
                Command::CloneClipLinked {
                    track_id: tid,
                    clip_id: clip_a,
                    new_start_tick: PPQ * 4,
                },
            )
            .unwrap()
            .created_pattern
            .unwrap();
        assert_eq!(project.linked_group_size(pat_a), 2);
        assert_eq!(project.linked_group_size(pat_b), 2);

        // In UNIQUE mode, add an ornament note E5 ONLY to pat_b
        undo.execute(
            &mut project,
            Command::AddNote {
                pattern_id: pat_b,
                start_tick: PPQ * 3,
                duration_tick: PPQ / 2,
                pitch: 76,
                velocity: 95,
                respect_scale_lock: false,
                scope: EditScope::Unique,
            },
        )
        .unwrap();
        assert_eq!(project.pattern(pat_a).unwrap().notes.len(), 1);
        assert_eq!(project.pattern(pat_b).unwrap().notes.len(), 2);

        // In LINKED mode, move base note C4 -> D4 on pat_a:
        // pat_b must update its C4 -> D4 while KEEPING its unique E5 ornament!
        undo.execute(
            &mut project,
            Command::UpdateNote {
                pattern_id: pat_a,
                note_id: base_note_a,
                start_tick: 0,
                duration_tick: PPQ,
                pitch: 62,
                velocity: 100,
                scope: EditScope::LinkedGroup,
            },
        )
        .unwrap();
        assert_eq!(project.pattern(pat_a).unwrap().notes[0].pitch, 62);
        let b_pitches: Vec<u8> = project.pattern(pat_b).unwrap().notes.iter().map(|n| n.pitch).collect();
        assert_eq!(b_pitches, vec![62, 76]);

        // Single Ctrl+Z reverts BOTH pat_a and pat_b atomically
        assert!(undo.undo(&mut project));
        assert_eq!(project.pattern(pat_a).unwrap().notes[0].pitch, 60);
        let b_pitches_undo: Vec<u8> = project.pattern(pat_b).unwrap().notes.iter().map(|n| n.pitch).collect();
        assert_eq!(b_pitches_undo, vec![60, 76]);
    }
}
