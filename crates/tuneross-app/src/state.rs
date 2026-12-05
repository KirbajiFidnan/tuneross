//! Shared single-thread UI state bridging Rossframework panels, tuneross-core, and tuneross-audio.

use crate::default_sf2::build_default_gm_sf2;
use rossframework::egui::Pos2;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tuneross_audio::{
    export_audio_with_progress, export_stems_with_progress, AudioClipRegistry, AudioCommand,
    AudioTelemetry, ExportOptions, PlaybackMode, PlaybackSnapshot, PresetInfo, RealtimeAudioHost,
    SoundFontRegistry,
};
use tuneross_core::{
    AssetRef, AutomationLaneId, AutomationPointId, AutomationTarget, ChordKind, ClipId, Command,
    CommandOutput, CoreError, EditScope, ExpressionPreset, FxKind, FxTarget, InstrumentConfig,
    LoopRegion, NoteId, PatternId, Project, ReverbParams, Tick, TrackId, TunerossFile, UndoStack,
    PPQ,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CentralView {
    Playlist,
    PianoRoll,
    StepSequencer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectorTab {
    Instrument,
    Expression,
    Fx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PianoTool {
    Draw,
    Cut,
    ChordStamp(ChordKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportMode {
    FullMix,
    SeamlessLoop,
    Stems,
}

/// Active background audio export job with lock-free progress reporting.
pub struct ExportJob {
    pub progress: Arc<AtomicU32>,
    pub stage: Arc<Mutex<String>>,
    pub result: Arc<Mutex<Option<Result<String, String>>>>,
    pub started_at: Instant,
}

impl ExportJob {
    pub fn progress_fraction(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    pub fn stage_text(&self) -> String {
        self.stage
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "Exporting...".to_owned())
    }
}

/// Active cross-panel drag-and-drop payload (Browser -> Playlist or Track Reorder).
#[derive(Clone, Debug)]
pub enum DragPayload {
    BrowserPreset {
        soundfont: AssetRef,
        bank: i32,
        preset: i32,
        name: String,
    },
    BrowserAudio {
        asset: AssetRef,
        name: String,
    },
    TrackReorder(TrackId),
}

/// Active clip drag session in Playlist.
#[derive(Clone, Copy, Debug)]
pub struct ClipDragState {
    pub track_id: TrackId,
    pub clip_id: ClipId,
    pub resizing: bool,
    pub grab_offset_ticks: Tick,
}

/// Active note drag session in Piano Roll.
#[derive(Clone, Copy, Debug)]
pub struct NoteDragState {
    pub note_id: NoteId,
    pub resizing: bool,
    /// Horizontal offset from the note's start_tick to where the user grabbed it (prevents teleporting!).
    pub grab_offset_ticks: Tick,
    /// When set right after click-to-place, resizing waits until pointer moves >= 6px
    /// so a plain click preserves last_note_duration_tick.
    pub resize_origin_x: Option<f32>,
}

pub struct AppState {
    pub project: Project,
    pub undo: UndoStack,
    pub project_path: Option<PathBuf>,
    pub container: Option<TunerossFile>,

    // Audio engine & registries
    pub soundfonts: SoundFontRegistry,
    pub audio_clips: AudioClipRegistry,
    pub waveform_cache: HashMap<String, Vec<(f32, f32)>>,
    pub audio_host: Option<RealtimeAudioHost>,
    pub telemetry: Arc<AudioTelemetry>,
    pub sample_rate: u32,
    pub playback_mode: PlaybackMode,

    // Embedded asset display lists for Browser
    pub embedded_soundfonts: Vec<AssetRef>,
    pub embedded_audio_clips: Vec<AssetRef>,
    pub browser_search: String,
    pub browser_selected_preset: Option<(AssetRef, i32, i32)>,
    /// Floating resizable Add FX picker window state.
    pub fx_picker_open: bool,
    pub fx_picker_search: String,
    /// Floating resizable Export Audio dialog state.
    pub export_dialog_open: bool,
    pub export_opts: ExportOptions,
    pub export_mode: ExportMode,
    /// Active background audio export job (renders & encodes off the UI thread).
    pub export_job: Option<ExportJob>,

    // Input isolation: true ONLY when pointer is over the central canvas (no floating/docked panel above it)
    pub pointer_over_canvas: bool,

    // View & selection state
    pub central_view: CentralView,
    pub piano_roll_popped_out: bool,
    pub selected_track: Option<TrackId>,
    pub selected_clip: Option<ClipId>,
    pub selected_clips: HashSet<(TrackId, ClipId)>,
    pub active_pattern: Option<PatternId>,
    pub selected_notes: HashSet<NoteId>,
    pub selected_auto_point: Option<(TrackId, AutomationLaneId, AutomationPointId)>,
    pub edit_scope: EditScope,
    pub auto_loop_to_song: bool,
    /// Automation curves are ALWAYS visible; when `automation_edit_mode` is true, single-click on a track lane adds points directly.
    pub automation_edit_mode: bool,
    pub active_automation_targets: HashMap<TrackId, AutomationTarget>,
    pub inspector_tab: InspectorTab,
    pub piano_tool: PianoTool,

    // Interactive drag / marquee state
    pub active_drag: Option<DragPayload>,
    pub dragging_note: Option<NoteDragState>,
    pub dragging_clip: Option<ClipDragState>,
    pub dragging_auto_point: Option<(TrackId, AutomationLaneId, AutomationPointId, AutomationTarget)>,
    pub dragging_loop_start: Option<Tick>,
    pub playlist_marquee: Option<(Pos2, Pos2)>,
    pub pr_marquee: Option<(Pos2, Pos2)>,
    pub pr_cut_line: Option<(Pos2, Pos2)>,
    pub last_note_duration_tick: Tick,

    // Independent X/Y camera parameters for Playlist & Piano Roll
    pub playlist_px_per_tick: f32,
    pub playlist_track_height: f32,
    pub playlist_scroll_x: f32,
    pub playlist_scroll_y: f32,

    pub pr_px_per_tick: f32,
    pub pr_row_height: f32,
    pub pr_scroll_x: f32,
    pub pr_top_pitch: i32,

    pub status_message: String,
    pub status_is_error: bool,
}

impl AppState {
    pub fn new() -> Self {
        let mut soundfonts = SoundFontRegistry::new();
        let default_sf2 = build_default_gm_sf2();
        let _ = soundfonts.register_builtin_bytes(&default_sf2);

        let (audio_host, telemetry, sample_rate, audio_status) =
            match RealtimeAudioHost::start_default() {
                Ok(host) => {
                    let t = host.telemetry().clone();
                    let sr = host.sample_rate();
                    (Some(host), t, sr, format!("Audio ready ({sr} Hz)"))
                }
                Err(e) => (
                    None,
                    AudioTelemetry::new(),
                    48_000,
                    format!("Audio offline ({e})"),
                ),
            };

        let mut state = Self {
            project: Project::new("New Soundtrack"),
            undo: UndoStack::default(),
            project_path: None,
            container: None,
            soundfonts,
            audio_clips: AudioClipRegistry::new(),
            waveform_cache: HashMap::new(),
            audio_host,
            telemetry,
            sample_rate,
            playback_mode: PlaybackMode::Song,
            embedded_soundfonts: vec![AssetRef::BuiltinDefault],
            embedded_audio_clips: Vec::new(),
            browser_search: String::new(),
            browser_selected_preset: None,
            fx_picker_open: false,
            fx_picker_search: String::new(),
            export_dialog_open: false,
            export_opts: ExportOptions {
                sample_rate,
                ..Default::default()
            },
            export_mode: ExportMode::FullMix,
            export_job: None,
            pointer_over_canvas: true,
            central_view: CentralView::Playlist,
            piano_roll_popped_out: false,
            selected_track: None,
            selected_clip: None,
            selected_clips: HashSet::new(),
            active_pattern: None,
            selected_notes: HashSet::new(),
            selected_auto_point: None,
            edit_scope: EditScope::LinkedGroup,
            auto_loop_to_song: true,
            automation_edit_mode: false,
            active_automation_targets: HashMap::new(),
            inspector_tab: InspectorTab::Instrument,
            piano_tool: PianoTool::Draw,
            active_drag: None,
            dragging_note: None,
            dragging_clip: None,
            dragging_auto_point: None,
            dragging_loop_start: None,
            playlist_marquee: None,
            pr_marquee: None,
            pr_cut_line: None,
            last_note_duration_tick: tuneross_core::PPQ,
            playlist_px_per_tick: 0.048,
            playlist_track_height: 72.0,
            playlist_scroll_x: 0.0,
            playlist_scroll_y: 0.0,
            pr_px_per_tick: 0.14,
            pr_row_height: 16.0,
            pr_scroll_x: 0.0,
            pr_top_pitch: 76,
            status_message: audio_status,
            status_is_error: false,
        };

        state.seed_starter_project();
        state
    }

    pub fn seed_starter_project(&mut self) {
        self.project = Project::new("New Soundtrack");
        self.undo.clear();
        self.selected_notes.clear();
        self.selected_clips.clear();
        self.selected_auto_point = None;
        self.auto_loop_to_song = true;

        let _ = self.dispatch(Command::SetBpm(118.0));
        let cello = self
            .dispatch(Command::AddInstrumentTrack {
                name: "Gothic Cello".into(),
                config: InstrumentConfig {
                    soundfont: AssetRef::BuiltinDefault,
                    bank: 0,
                    preset: 42,
                    expression: ExpressionPreset::ExpressiveStrings.config(),
                },
            })
            .ok()
            .and_then(|o| o.created_track);

        let bass = self
            .dispatch(Command::AddInstrumentTrack {
                name: "Dark Synth Bass".into(),
                config: InstrumentConfig {
                    soundfont: AssetRef::BuiltinDefault,
                    bank: 0,
                    preset: 38,
                    expression: ExpressionPreset::DarkSynthLead.config(),
                },
            })
            .ok()
            .and_then(|o| o.created_track);

        if let Some(tid) = cello {
            let _ = self.dispatch(Command::AddFx {
                target: FxTarget::Track(tid),
                kind: FxKind::Reverb(ReverbParams {
                    room_size: 0.88,
                    damping: 0.4,
                    mix: 0.30,
                    ..Default::default()
                }),
            });
            if let Ok(out) = self.dispatch(Command::CreateClipWithNewPattern {
                track_id: tid,
                start_tick: 0,
                length_ticks: PPQ * 8,
                name: "Cello Theme".into(),
            }) {
                if let Some(pid) = out.created_pattern {
                    let _ = self.dispatch(Command::StampChord {
                        pattern_id: pid,
                        start_tick: 0,
                        duration_tick: PPQ * 4,
                        root_pitch: 57,
                        kind: ChordKind::DiatonicTriad,
                        velocity: 92,
                        scope: EditScope::Unique,
                    });
                    let _ = self.dispatch(Command::StampChord {
                        pattern_id: pid,
                        start_tick: PPQ * 4,
                        duration_tick: PPQ * 4,
                        root_pitch: 53,
                        kind: ChordKind::DiatonicTriad,
                        velocity: 88,
                        scope: EditScope::Unique,
                    });
                    self.active_pattern = Some(pid);
                    self.selected_clip = out.created_clip;
                    if let Some(cid) = out.created_clip {
                        self.selected_clips.insert((tid, cid));
                    }
                }
            }
            self.selected_track = Some(tid);
        }

        if let Some(tid) = bass {
            if let Ok(out) = self.dispatch(Command::CreateClipWithNewPattern {
                track_id: tid,
                start_tick: 0,
                length_ticks: PPQ * 8,
                name: "Bass Pulse".into(),
            }) {
                if let Some(pid) = out.created_pattern {
                    for step in 0..16u64 {
                        let pitch = if step < 8 { 45 } else { 41 };
                        let _ = self.dispatch(Command::ToggleStep {
                            pattern_id: pid,
                            step_index: step,
                            step_ticks: PPQ / 2,
                            pitch,
                            velocity: 96,
                            scope: EditScope::Unique,
                        });
                    }
                }
            }
        }

        self.sync_auto_loop();
        self.undo.clear();
        self.undo.mark_saved();
        self.push_audio_snapshot();
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
    }

    pub fn sync_auto_loop(&mut self) {
        if !self.auto_loop_to_song {
            return;
        }
        let bar = self.project.time_signature.ticks_per_bar().max(PPQ);
        let raw_end = self
            .project
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(|c| c.end_tick())
            .max()
            .unwrap_or(bar * 2);
        let bars = raw_end.div_ceil(bar).max(1);
        self.project.loop_region = LoopRegion {
            enabled: self.project.loop_region.enabled,
            start_tick: 0,
            end_tick: bars * bar,
        };
    }

    pub fn dispatch(&mut self, cmd: Command) -> Result<CommandOutput, CoreError> {
        let res = self.undo.execute(&mut self.project, cmd)?;
        self.sync_auto_loop();
        self.push_audio_snapshot();
        Ok(res)
    }

    pub fn undo(&mut self) {
        if self.undo.undo(&mut self.project) {
            self.selected_notes.clear();
            self.selected_clips.clear();
            self.selected_auto_point = None;
            self.push_audio_snapshot();
            self.set_status("Undo", false);
        }
    }

    pub fn redo(&mut self) {
        if self.undo.redo(&mut self.project) {
            self.selected_notes.clear();
            self.selected_clips.clear();
            self.selected_auto_point = None;
            self.push_audio_snapshot();
            self.set_status("Redo", false);
        }
    }

    pub fn snapshot(&self) -> Arc<PlaybackSnapshot> {
        Arc::new(PlaybackSnapshot::new(
            self.project.clone(),
            self.soundfonts.clone(),
            self.audio_clips.clone(),
        ))
    }

    pub fn push_audio_snapshot(&mut self) {
        let snap = self.snapshot();
        if let Some(host) = self.audio_host.as_mut() {
            host.send(AudioCommand::SwapSnapshot(snap));
        }
    }

    pub fn send_audio(&mut self, cmd: AudioCommand) {
        if let Some(host) = self.audio_host.as_mut() {
            host.send(cmd);
        }
    }

    pub fn toggle_song_play(&mut self) {
        if self.telemetry.is_playing() && self.playback_mode == PlaybackMode::Song {
            self.send_audio(AudioCommand::Pause);
        } else {
            self.playback_mode = PlaybackMode::Song;
            self.send_audio(AudioCommand::SetPlaybackMode(PlaybackMode::Song));
            self.push_audio_snapshot();
            self.send_audio(AudioCommand::Play);
        }
    }

    pub fn toggle_pattern_play(&mut self) {
        let Some(pat_id) = self.active_pattern else {
            self.toggle_song_play();
            return;
        };
        let track_id = self.selected_track.or_else(|| {
            self.project
                .tracks
                .iter()
                .find(|t| t.clips.iter().any(|c| c.pattern_id() == Some(pat_id)))
                .map(|t| t.id)
        });
        let Some(tid) = track_id else {
            self.toggle_song_play();
            return;
        };
        let target_mode = PlaybackMode::Pattern {
            track_id: tid,
            pattern_id: pat_id,
        };
        if self.telemetry.is_playing() && self.playback_mode == target_mode {
            self.send_audio(AudioCommand::Pause);
        } else {
            self.playback_mode = target_mode;
            self.send_audio(AudioCommand::SetPlaybackMode(target_mode));
            self.push_audio_snapshot();
            self.send_audio(AudioCommand::Play);
        }
    }

    pub fn stop_playback(&mut self) {
        self.send_audio(AudioCommand::Stop);
    }

    pub fn seek(&mut self, tick: Tick) {
        self.send_audio(AudioCommand::Seek(tick));
    }

    pub fn audition_note(&mut self, pitch: u8, velocity: u8) {
        if let Some(tid) = self.selected_track {
            self.send_audio(AudioCommand::AuditionNoteOn {
                track_id: tid,
                pitch,
                velocity,
            });
        }
    }

    pub fn delete_selected_notes(&mut self) {
        let Some(pat_id) = self.active_pattern else { return };
        if self.selected_notes.is_empty() {
            return;
        }
        let ids: Vec<NoteId> = self.selected_notes.drain().collect();
        let scope = self.edit_scope;
        let cmds: Vec<Command> = ids
            .into_iter()
            .map(|note_id| Command::RemoveNote {
                pattern_id: pat_id,
                note_id,
                scope,
            })
            .collect();
        let _ = self.dispatch(Command::Batch {
            label: "Delete Notes".into(),
            commands: cmds,
        });
    }

    pub fn duplicate_selected_notes(&mut self) {
        let Some(pat_id) = self.active_pattern else { return };
        if self.selected_notes.is_empty() {
            return;
        }
        let Some(pat) = self.project.pattern(pat_id) else { return };
        let notes: Vec<_> = pat
            .notes
            .iter()
            .filter(|n| self.selected_notes.contains(&n.id))
            .copied()
            .collect();
        if notes.is_empty() {
            return;
        }
        let min_s = notes.iter().map(|n| n.start_tick).min().unwrap_or(0);
        let max_e = notes.iter().map(|n| n.end_tick()).max().unwrap_or(min_s + PPQ);
        let span = max_e.saturating_sub(min_s).max(PPQ / 4);
        let scope = self.edit_scope;

        let cmds: Vec<Command> = notes
            .into_iter()
            .map(|n| Command::AddNote {
                pattern_id: pat_id,
                start_tick: n.start_tick + span,
                duration_tick: n.duration_tick,
                pitch: n.pitch,
                velocity: n.velocity,
                respect_scale_lock: false,
                scope,
            })
            .collect();
        if let Ok(out) = self.dispatch(Command::Batch {
            label: "Duplicate Notes".into(),
            commands: cmds,
        }) {
            self.selected_notes = out.created_notes.into_iter().collect();
        }
    }

    pub fn select_all_notes(&mut self) {
        if let Some(pat) = self.active_pattern.and_then(|id| self.project.pattern(id)) {
            self.selected_notes = pat.notes.iter().map(|n| n.id).collect();
        }
    }

    /// Ctrl+L in Playlist: links selected clips into a shared LinkGroupId.
    pub fn link_selected_clips(&mut self) {
        let clips: Vec<_> = self.selected_clips.iter().copied().collect();
        if clips.len() < 2 {
            self.set_status("Select 2+ clips (Shift+Click / Shift+Drag) to link", false);
            return;
        }
        if self.dispatch(Command::LinkClips { clips }).is_ok() {
            self.set_status("Linked selected clips", false);
        }
    }

    /// Ctrl+U in Playlist: makes selected clips unique (unlinked).
    pub fn unlink_selected_clips(&mut self) {
        let clips: Vec<_> = if self.selected_clips.is_empty() {
            if let (Some(tid), Some(cid)) = (self.selected_track, self.selected_clip) {
                vec![(tid, cid)]
            } else {
                Vec::new()
            }
        } else {
            self.selected_clips.iter().copied().collect()
        };
        if clips.is_empty() {
            return;
        }
        let cmds: Vec<Command> = clips
            .into_iter()
            .map(|(track_id, clip_id)| Command::MakeClipUnique { track_id, clip_id })
            .collect();
        if self
            .dispatch(Command::Batch {
                label: "Make Clips Unique".into(),
                commands: cmds,
            })
            .is_ok()
        {
            self.set_status("Selected clip(s) set to Unique", false);
        }
    }

    /// Ctrl+L in Piano Roll: links selected notes so they share pitch & velocity.
    pub fn link_selected_notes(&mut self) {
        let Some(pat_id) = self.active_pattern else { return };
        let note_ids: Vec<_> = self.selected_notes.iter().copied().collect();
        if note_ids.len() < 2 {
            self.set_status("Select 2+ notes (Shift+Click / Shift+Drag) to link", false);
            return;
        }
        if self
            .dispatch(Command::LinkNotes {
                pattern_id: pat_id,
                note_ids,
            })
            .is_ok()
        {
            self.set_status("Linked selected notes", false);
        }
    }

    /// Ctrl+U in Piano Roll: unlinks selected notes.
    pub fn unlink_selected_notes(&mut self) {
        let Some(pat_id) = self.active_pattern else { return };
        let note_ids: Vec<_> = self.selected_notes.iter().copied().collect();
        if note_ids.is_empty() {
            return;
        }
        if self
            .dispatch(Command::UnlinkNotes {
                pattern_id: pat_id,
                note_ids,
            })
            .is_ok()
        {
            self.set_status("Selected note(s) set to Unique", false);
        }
    }

    pub fn delete_selected_automation_point(&mut self) -> bool {
        let Some((tid, lid, pid)) = self.selected_auto_point.take() else {
            return false;
        };
        let _ = self.dispatch(Command::RemoveAutomationPoint {
            target_owner: FxTarget::Track(tid),
            lane_id: lid,
            point_id: pid,
        });
        self.set_status("Deleted automation point", false);
        true
    }

    pub fn delete_selected_clips(&mut self) {
        if self.selected_clips.is_empty() {
            if let (Some(tid), Some(cid)) = (self.selected_track, self.selected_clip) {
                self.selected_clips.insert((tid, cid));
            } else {
                return;
            }
        }
        let items: Vec<(TrackId, ClipId)> = self.selected_clips.drain().collect();
        self.selected_clip = None;
        let cmds: Vec<Command> = items
            .into_iter()
            .map(|(track_id, clip_id)| Command::DeleteClip { track_id, clip_id })
            .collect();
        let count = cmds.len();
        if self
            .dispatch(Command::Batch {
                label: "Delete Clips".into(),
                commands: cmds,
            })
            .is_ok()
        {
            self.set_status(format!("Deleted {count} clip(s)"), false);
        }
    }

    pub fn duplicate_selected_clips(&mut self, linked: bool) {
        if self.selected_clips.is_empty() {
            if let (Some(tid), Some(cid)) = (self.selected_track, self.selected_clip) {
                self.selected_clips.insert((tid, cid));
            } else {
                return;
            }
        }
        let mut items = Vec::new();
        let mut min_s = u64::MAX;
        let mut max_e = 0u64;
        for &(tid, cid) in &self.selected_clips {
            if let Some(c) = self
                .project
                .track(tid)
                .and_then(|t| t.clips.iter().find(|c| c.id == cid))
            {
                min_s = min_s.min(c.start_tick);
                max_e = max_e.max(c.end_tick());
                items.push((tid, cid, c.start_tick));
            }
        }
        if items.is_empty() {
            return;
        }
        let span = max_e.saturating_sub(min_s).max(PPQ);
        let mut new_sel = HashSet::new();
        for (tid, cid, start) in items {
            let cmd = if linked {
                Command::CloneClipLinked {
                    track_id: tid,
                    clip_id: cid,
                    new_start_tick: start + span,
                }
            } else {
                Command::CloneClipUnique {
                    track_id: tid,
                    clip_id: cid,
                    new_start_tick: start + span,
                }
            };
            if let Ok(out) = self.dispatch(cmd) {
                if let Some(new_cid) = out.created_clip {
                    new_sel.insert((tid, new_cid));
                    self.selected_clip = Some(new_cid);
                }
                if let Some(new_pid) = out.created_pattern {
                    self.active_pattern = Some(new_pid);
                }
            }
        }
        if !new_sel.is_empty() {
            self.selected_clips = new_sel;
            self.set_status(
                if linked { "Linked clone created" } else { "Duplicated clip(s)" },
                false,
            );
        }
    }

    pub fn presets_for(&self, asset: &AssetRef) -> Vec<PresetInfo> {
        self.soundfonts.list_presets(asset).unwrap_or_default()
    }

    pub fn ensure_container(&mut self) -> Result<&mut TunerossFile, String> {
        if self.container.is_none() {
            let file = TunerossFile::open_in_memory().map_err(|e| e.to_string())?;
            self.container = Some(file);
        }
        Ok(self.container.as_mut().unwrap())
    }

    pub fn import_soundfont_file(&mut self, path: PathBuf) {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("SoundFont.sf2")
            .to_owned();
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(format!("Failed to read SF2: {e}"), true);
                return;
            }
        };
        let asset_ref = match self
            .ensure_container()
            .and_then(|c| c.embed_soundfont(&name, &bytes).map_err(|e| e.to_string()))
        {
            Ok(r) => r,
            Err(e) => {
                self.set_status(format!("Failed to embed SF2: {e}"), true);
                return;
            }
        };
        if let AssetRef::Embedded { hash, .. } = &asset_ref {
            if let Err(e) = self.soundfonts.register_embedded_bytes(hash.clone(), &bytes) {
                self.set_status(format!("Invalid SF2: {e}"), true);
                return;
            }
        }
        if !self.embedded_soundfonts.contains(&asset_ref) {
            self.embedded_soundfonts.push(asset_ref);
        }
        self.set_status(format!("Loaded SoundFont: {name}"), false);
    }

    pub fn import_audio_clip_file(&mut self, path: PathBuf) {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Sample.wav")
            .to_owned();
        let ext = path.extension().and_then(|e| e.to_str()).map(str::to_owned);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(format!("Failed to read audio: {e}"), true);
                return;
            }
        };
        let asset_ref = match self
            .ensure_container()
            .and_then(|c| c.embed_audio_clip(&name, &bytes).map_err(|e| e.to_string()))
        {
            Ok(r) => r,
            Err(e) => {
                self.set_status(format!("Failed to embed audio: {e}"), true);
                return;
            }
        };
        if let AssetRef::Embedded { hash, .. } = &asset_ref {
            match self
                .audio_clips
                .register_bytes(hash.clone(), &bytes, ext.as_deref(), self.sample_rate)
            {
                Ok(buf) => {
                    self.waveform_cache
                        .insert(hash.clone(), buf.waveform_peaks(128));
                }
                Err(e) => {
                    self.set_status(format!("Decode failed: {e}"), true);
                    return;
                }
            }
        }
        if !self.embedded_audio_clips.contains(&asset_ref) {
            self.embedded_audio_clips.push(asset_ref);
        }
        self.set_status(format!("Loaded Audio Clip: {name}"), false);
    }

    pub fn save_project_to(&mut self, path: PathBuf) {
        let existing_assets: Vec<(tuneross_core::AssetMetadata, Vec<u8>)> = self
            .container
            .as_ref()
            .and_then(|c| c.list_assets().ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|m| {
                let bytes = self.container.as_ref()?.load_asset(&m.hash).ok()?;
                Some((m, bytes))
            })
            .collect();

        let mut dest = match TunerossFile::open(&path) {
            Ok(f) => f,
            Err(e) => {
                self.set_status(format!("Save failed: {e}"), true);
                return;
            }
        };
        for (meta, raw) in existing_assets {
            let _ = match meta.kind {
                tuneross_core::AssetKind::SoundFont => dest.embed_soundfont(meta.display_name, &raw),
                tuneross_core::AssetKind::AudioClip => dest.embed_audio_clip(meta.display_name, &raw),
            };
        }
        if let Err(e) = dest.save_project(&self.project) {
            self.set_status(format!("Save failed: {e}"), true);
            return;
        }
        self.container = Some(dest);
        self.project_path = Some(path.clone());
        self.undo.mark_saved();
        self.set_status(format!("Saved: {}", path.display()), false);
    }

    pub fn open_project_from(&mut self, path: PathBuf) {
        let file = match TunerossFile::open(&path) {
            Ok(f) => f,
            Err(e) => {
                self.set_status(format!("Open failed: {e}"), true);
                return;
            }
        };
        let proj = match file.load_project() {
            Ok(p) => p,
            Err(e) => {
                self.set_status(format!("Load failed: {e}"), true);
                return;
            }
        };

        self.embedded_soundfonts = vec![AssetRef::BuiltinDefault];
        self.embedded_audio_clips.clear();
        if let Ok(assets) = file.list_assets() {
            for meta in assets {
                if let Ok(raw) = file.load_asset(&meta.hash) {
                    let asset_ref = AssetRef::Embedded {
                        hash: meta.hash.clone(),
                        display_name: meta.display_name.clone(),
                    };
                    match meta.kind {
                        tuneross_core::AssetKind::SoundFont => {
                            let _ = self.soundfonts.register_embedded_bytes(meta.hash, &raw);
                            self.embedded_soundfonts.push(asset_ref);
                        }
                        tuneross_core::AssetKind::AudioClip => {
                            if let Ok(buf) = self.audio_clips.register_bytes(
                                meta.hash.clone(),
                                &raw,
                                None,
                                self.sample_rate,
                            ) {
                                self.waveform_cache
                                    .insert(meta.hash, buf.waveform_peaks(128));
                            }
                            self.embedded_audio_clips.push(asset_ref);
                        }
                    }
                }
            }
        }

        self.project = proj;
        self.undo.clear();
        self.undo.mark_saved();
        self.selected_notes.clear();
        self.selected_clips.clear();
        self.project_path = Some(path.clone());
        self.container = Some(file);
        self.selected_track = self.project.tracks.first().map(|t| t.id);
        self.active_pattern = self.project.patterns.first().map(|p| p.id);
        self.central_view = CentralView::Playlist;
        self.push_audio_snapshot();
        self.set_status(format!("Opened: {}", path.display()), false);
    }

    pub fn open_pattern_editor(&mut self, track_id: TrackId, clip_id: ClipId, pattern_id: PatternId) {
        self.selected_track = Some(track_id);
        self.selected_clip = Some(clip_id);
        self.selected_clips.clear();
        self.selected_clips.insert((track_id, clip_id));
        self.active_pattern = Some(pattern_id);
        self.selected_notes.clear();
        if !self.piano_roll_popped_out {
            self.central_view = CentralView::PianoRoll;
        }
    }

    pub fn active_automation_target(&self, track_id: TrackId) -> AutomationTarget {
        self.active_automation_targets
            .get(&track_id)
            .cloned()
            .unwrap_or(AutomationTarget::TrackVolume)
    }
}

impl AppState {
    /// Starts an asynchronous audio export (WAV/MP3/OGG/OPUS) on a background thread.
    pub fn start_export_audio(&mut self, path: PathBuf, opts: ExportOptions) {
        if self.export_job.is_some() {
            self.set_status("An export is already in progress", true);
            return;
        }
        let snap = self.snapshot();
        let progress = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let stage = Arc::new(Mutex::new("Rendering audio...".to_owned()));
        let result = Arc::new(Mutex::new(None));

        let p_clone = progress.clone();
        let s_clone = stage.clone();
        let r_clone = result.clone();
        std::thread::spawn(move || {
            let outcome = export_audio_with_progress(&path, snap, &opts, &mut |frac, label| {
                p_clone.store(frac.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
                if let Ok(mut st) = s_clone.lock() {
                    st.clear();
                    st.push_str(label);
                }
            })
            .map(|stats| {
                format!(
                    "Exported {} ({:.1}s, {})",
                    path.display(),
                    stats.total_frames as f64 / stats.sample_rate as f64,
                    opts.format.label()
                )
            })
            .map_err(|e| format!("Export failed: {e}"));

            p_clone.store(1.0f32.to_bits(), Ordering::Relaxed);
            if let Ok(mut slot) = r_clone.lock() {
                *slot = Some(outcome);
            }
        });

        self.export_job = Some(ExportJob {
            progress,
            stage,
            result,
            started_at: Instant::now(),
        });
        self.set_status(format!("Exporting {}...", opts.format.label()), false);
    }

    /// Starts an asynchronous per-track stem export on a background thread.
    pub fn start_export_stems(&mut self, dir: PathBuf, opts: ExportOptions) {
        if self.export_job.is_some() {
            self.set_status("An export is already in progress", true);
            return;
        }
        let snap = self.snapshot();
        let progress = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let stage = Arc::new(Mutex::new("Rendering stems...".to_owned()));
        let result = Arc::new(Mutex::new(None));

        let p_clone = progress.clone();
        let s_clone = stage.clone();
        let r_clone = result.clone();
        std::thread::spawn(move || {
            let outcome = export_stems_with_progress(&dir, snap, &opts, &mut |frac, label| {
                p_clone.store(frac.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
                if let Ok(mut st) = s_clone.lock() {
                    st.clear();
                    st.push_str(label);
                }
            })
            .map(|list| {
                format!(
                    "Exported {} .{} stems to {}",
                    list.len(),
                    opts.format.extension(),
                    dir.display()
                )
            })
            .map_err(|e| format!("Stem export failed: {e}"));

            p_clone.store(1.0f32.to_bits(), Ordering::Relaxed);
            if let Ok(mut slot) = r_clone.lock() {
                *slot = Some(outcome);
            }
        });

        self.export_job = Some(ExportJob {
            progress,
            stage,
            result,
            started_at: Instant::now(),
        });
        self.set_status(
            format!("Exporting .{} stems...", opts.format.extension()),
            false,
        );
    }

    /// Polls any active background export job. Returns `true` while still running.
    pub fn poll_export_job(&mut self) -> bool {
        let finished = if let Some(job) = &self.export_job {
            job.result.lock().ok().and_then(|mut g| g.take())
        } else {
            return false;
        };

        if let Some(outcome) = finished {
            self.export_job = None;
            match outcome {
                Ok(msg) => {
                    self.set_status(msg, false);
                    self.export_dialog_open = false;
                }
                Err(err) => self.set_status(err, true),
            }
            false
        } else {
            true
        }
    }
}
