//! Unified real-time & offline RenderEngine: per-track rustysynth + shared Arc<SoundFont>,
//! AudioClip playback (trim + fades), Track Expression, Overlay Automation, 6+1 FX + Sidechain,
//! and Master Limiter.

use crate::audio_clip::AudioClipRegistry;
use crate::dsp::limiter::LimiterDsp;
use crate::dsp::FxChainState;
use crate::expression_engine::{humanize_note, ExpressionEngine};
use crate::soundfont::{create_track_synthesizer, semitones_to_pitch_bend, SoundFontRegistry};
use rustysynth::Synthesizer;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use tuneross_core::{
    seconds_to_ticks, ticks_to_samples, ticks_to_seconds, AssetRef, AutomationTarget, ClipKind,
    FxKind, FxSlot, PatternId, Project, SidechainSource, Tick, Track, TrackId, TrackKind, PPQ,
};

/// Playback scope: full Playlist arrangement (`Song`) or isolated Pattern loop (`Pattern`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaybackMode {
    #[default]
    Song,
    Pattern {
        track_id: TrackId,
        pattern_id: PatternId,
    },
}

const SUB_BLOCK_FRAMES: usize = 64;

/// Immutable project + asset registries snapshot pushed to the audio thread via lock-free rtrb.
#[derive(Clone)]
pub struct PlaybackSnapshot {
    pub project: Project,
    pub soundfonts: SoundFontRegistry,
    pub audio_clips: AudioClipRegistry,
}

impl PlaybackSnapshot {
    pub fn new(
        project: Project,
        soundfonts: SoundFontRegistry,
        audio_clips: AudioClipRegistry,
    ) -> Self {
        Self {
            project,
            soundfonts,
            audio_clips,
        }
    }
}

/// Lock-free telemetry read by the UI thread (playhead + master peak meters).
#[derive(Default)]
pub struct AudioTelemetry {
    playhead_tick: AtomicU64,
    is_playing: AtomicBool,
    master_peak_l: AtomicU32,
    master_peak_r: AtomicU32,
}

impl AudioTelemetry {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn set_playhead(&self, tick: Tick) {
        self.playhead_tick.store(tick, Ordering::Relaxed);
    }

    pub fn playhead(&self) -> Tick {
        self.playhead_tick.load(Ordering::Relaxed)
    }

    pub fn set_playing(&self, playing: bool) {
        self.is_playing.store(playing, Ordering::Relaxed);
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing.load(Ordering::Relaxed)
    }

    pub fn set_master_peaks(&self, l: f32, r: f32) {
        self.master_peak_l.store(l.to_bits(), Ordering::Relaxed);
        self.master_peak_r.store(r.to_bits(), Ordering::Relaxed);
    }

    pub fn master_peaks(&self) -> (f32, f32) {
        (
            f32::from_bits(self.master_peak_l.load(Ordering::Relaxed)),
            f32::from_bits(self.master_peak_r.load(Ordering::Relaxed)),
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct ScheduledMidiEvent {
    sample_pos: u64,
    is_note_on: bool,
    pitch: u8,
    velocity: u8,
}

struct TrackRuntime {
    track_id: TrackId,
    sf_key: Option<AssetRef>,
    bank: i32,
    preset: i32,
    synth: Option<Synthesizer>,
    expression: ExpressionEngine,
    fx: FxChainState,
    events: Vec<ScheduledMidiEvent>,
    event_cursor: usize,
    // Pre-allocated scratch buffers for zero-alloc audio processing
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    mono_sc: Vec<f32>,
}

impl TrackRuntime {
    fn new(track_id: TrackId, sample_rate: u32) -> Self {
        Self {
            track_id,
            sf_key: None,
            bank: -1,
            preset: -1,
            synth: None,
            expression: ExpressionEngine::new(sample_rate),
            fx: FxChainState::new(sample_rate),
            events: Vec::new(),
            event_cursor: 0,
            buf_l: vec![0.0; SUB_BLOCK_FRAMES],
            buf_r: vec![0.0; SUB_BLOCK_FRAMES],
            mono_sc: vec![0.0; SUB_BLOCK_FRAMES],
        }
    }

    fn reset_audio_state(&mut self) {
        if let Some(s) = self.synth.as_mut() {
            s.note_off_all(true);
            s.reset_all_controllers();
        }
        self.expression.reset();
        self.fx.reset();
    }

    fn midi_channel(&self) -> i32 {
        if self.bank == 128 { 9 } else { 0 }
    }
}

/// Core multi-track synthesis, mixing, FX, Expression, and Automation engine.
pub struct RenderEngine {
    sample_rate: u32,
    snapshot: Option<Arc<PlaybackSnapshot>>,
    tracks: Vec<TrackRuntime>,
    master_fx: FxChainState,
    master_limiter: LimiterDsp,
    sample_pos: u64,
    playing: bool,
    loop_enabled: bool,
    /// Optional single-track isolation for Stem Export.
    isolate_track: Option<TrackId>,
    playback_mode: PlaybackMode,
    /// Active auto-expiring audition notes: (track_id, pitch, remaining_samples).
    active_auditions: Vec<(TrackId, u8, u32)>,
    // Pre-allocated master scratch buffers
    mix_l: Vec<f32>,
    mix_r: Vec<f32>,
    fx_scratch: Vec<FxSlot>,
}

impl RenderEngine {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000);
        Self {
            sample_rate: sr,
            snapshot: None,
            tracks: Vec::new(),
            master_fx: FxChainState::new(sr),
            master_limiter: LimiterDsp::new(sr),
            sample_pos: 0,
            playing: false,
            loop_enabled: true,
            isolate_track: None,
            playback_mode: PlaybackMode::Song,
            active_auditions: Vec::with_capacity(16),
            mix_l: vec![0.0; SUB_BLOCK_FRAMES],
            mix_r: vec![0.0; SUB_BLOCK_FRAMES],
            fx_scratch: Vec::with_capacity(16),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn set_playing(&mut self, playing: bool) {
        if self.playing && !playing {
            self.all_notes_off(false);
        }
        self.playing = playing;
    }

    pub fn set_loop_enabled(&mut self, enabled: bool) {
        self.loop_enabled = enabled;
    }

    pub fn set_isolate_track(&mut self, track_id: Option<TrackId>) {
        self.isolate_track = track_id;
    }

    pub fn playback_mode(&self) -> PlaybackMode {
        self.playback_mode
    }

    pub fn set_playback_mode(&mut self, mode: PlaybackMode) {
        if self.playback_mode != mode {
            self.all_notes_off(true);
            self.playback_mode = mode;
            self.sample_pos = 0;
            self.recompile_events();
            self.resync_event_cursors();
        }
    }

    pub fn current_tick(&self) -> Tick {
        let Some(snap) = &self.snapshot else {
            return 0;
        };
        let sec = self.sample_pos as f64 / self.sample_rate as f64;
        seconds_to_ticks(sec, snap.project.bpm)
    }

    pub fn seek_tick(&mut self, tick: Tick) {
        self.all_notes_off(true);
        if let Some(snap) = &self.snapshot {
            self.sample_pos = ticks_to_samples(tick, snap.project.bpm, self.sample_rate);
        } else {
            self.sample_pos = 0;
        }
        self.resync_event_cursors();
    }

    pub fn stop_and_rewind(&mut self) {
        self.playing = false;
        self.seek_tick(0);
        for tr in &mut self.tracks {
            tr.reset_audio_state();
        }
        self.master_fx.reset();
        self.master_limiter.reset();
    }

    pub fn all_notes_off(&mut self, immediate: bool) {
        for tr in &mut self.tracks {
            if let Some(s) = tr.synth.as_mut() {
                s.note_off_all(immediate);
            }
            tr.expression.reset();
        }
    }

    /// Triggers a short auto-expiring audition note on `track_id` (~350 ms) so looped SF2 samples
    /// never ring forever. Stops any previous audition on the same track cleanly.
    pub fn audition_note_on(&mut self, track_id: TrackId, pitch: u8, velocity: u8) {
        let Some(snap) = &self.snapshot else { return };
        let Some(track) = snap.project.track(track_id) else { return };
        let TrackKind::Instrument(inst) = &track.kind else { return };
        let pitch = pitch.min(127);
        let dur_samples = ((self.sample_rate as f32) * 0.35).round() as u32;

        // Release any previous audition note on this track to avoid muddy overlap
        let mut to_release = Vec::new();
        self.active_auditions.retain(|&(tid, p, _)| {
            if tid == track_id {
                to_release.push(p);
                false
            } else {
                true
            }
        });

        if let Some(tr) = self.tracks.iter_mut().find(|t| t.track_id == track_id) {
            let ch = tr.midi_channel();
            if let Some(synth) = tr.synth.as_mut() {
                for old_p in to_release {
                    synth.note_off(ch, i32::from(old_p));
                    tr.expression.on_note_off();
                }
                tr.expression.on_note_on(pitch, &inst.expression);
                synth.note_on(ch, i32::from(pitch), i32::from(velocity.clamp(1, 127)));
                self.active_auditions.push((track_id, pitch, dur_samples));
            }
        }
    }

    pub fn audition_note_off(&mut self, track_id: TrackId, pitch: u8) {
        if let Some(tr) = self.tracks.iter_mut().find(|t| t.track_id == track_id) {
            let ch = tr.midi_channel();
            if let Some(synth) = tr.synth.as_mut() {
                synth.note_off(ch, i32::from(pitch.min(127)));
                tr.expression.on_note_off();
            }
        }
    }

    /// Loads or updates the active `PlaybackSnapshot` while preserving existing synth/FX state where unchanged.
    pub fn set_snapshot(&mut self, snapshot: Arc<PlaybackSnapshot>) {
        let project = &snapshot.project;
        self.loop_enabled = project.loop_region.enabled;

        let mut old_tracks: HashMap<TrackId, TrackRuntime> =
            self.tracks.drain(..).map(|t| (t.track_id, t)).collect();
        let mut new_tracks = Vec::with_capacity(project.tracks.len());

        for track in &project.tracks {
            let mut tr = old_tracks
                .remove(&track.id)
                .unwrap_or_else(|| TrackRuntime::new(track.id, self.sample_rate));

            // Sync synth if instrument track
            match &track.kind {
                TrackKind::Instrument(inst) => {
                    let needs_rebuild = tr.synth.is_none()
                        || tr.sf_key.as_ref() != Some(&inst.soundfont)
                        || tr.bank != inst.bank
                        || tr.preset != inst.preset;
                    if needs_rebuild {
                        tr.sf_key = Some(inst.soundfont.clone());
                        tr.bank = inst.bank;
                        tr.preset = inst.preset;
                        tr.synth = snapshot.soundfonts.get(&inst.soundfont).and_then(|sf| {
                            create_track_synthesizer(
                                &sf,
                                self.sample_rate as i32,
                                inst.bank,
                                inst.preset,
                            )
                            .ok()
                        });
                    }
                    tr.events = compile_events_for_mode(project, track, self.sample_rate, self.playback_mode);
                }
                TrackKind::Audio => {
                    tr.synth = None;
                    tr.sf_key = None;
                    tr.events.clear();
                }
            }

            tr.fx.sync_slots(&track.fx_chain);
            new_tracks.push(tr);
        }

        self.tracks = new_tracks;
        self.master_fx.sync_slots(&project.master.fx_chain);
        self.snapshot = Some(snapshot);
        self.resync_event_cursors();
    }

    fn recompile_events(&mut self) {
        let Some(snap) = &self.snapshot else { return };
        let project = &snap.project;
        for (idx, track) in project.tracks.iter().enumerate() {
            if let Some(tr) = self.tracks.get_mut(idx) {
                tr.events = compile_events_for_mode(project, track, self.sample_rate, self.playback_mode);
            }
        }
    }

    fn tick_auditions(&mut self, frames: u32) {
        if self.active_auditions.is_empty() {
            return;
        }
        let mut expired = Vec::new();
        for item in &mut self.active_auditions {
            if item.2 <= frames {
                expired.push((item.0, item.1));
                item.2 = 0;
            } else {
                item.2 -= frames;
            }
        }
        self.active_auditions.retain(|item| item.2 > 0);
        for (tid, pitch) in expired {
            if let Some(tr) = self.tracks.iter_mut().find(|t| t.track_id == tid) {
                let ch = tr.midi_channel();
                if let Some(synth) = tr.synth.as_mut() {
                    synth.note_off(ch, i32::from(pitch));
                    tr.expression.on_note_off();
                }
            }
        }
    }

    fn resync_event_cursors(&mut self) {
        let pos = self.sample_pos;
        for tr in &mut self.tracks {
            tr.event_cursor = tr.events.partition_point(|e| e.sample_pos < pos);
        }
    }

    /// Renders `out_l.len()` stereo frames into `out_l` and `out_r`.
    /// Also returns `(peak_l, peak_r)` for lock-free VU metering.
    pub fn render_block(&mut self, out_l: &mut [f32], out_r: &mut [f32]) -> (f32, f32) {
        let total = out_l.len().min(out_r.len());
        out_l[..total].fill(0.0);
        out_r[..total].fill(0.0);

        if self.snapshot.is_none() || total == 0 {
            return (0.0, 0.0);
        }

        let mut offset = 0usize;
        let mut peak_l = 0.0f32;
        let mut peak_r = 0.0f32;

        while offset < total {
            let chunk = (total - offset).min(SUB_BLOCK_FRAMES);
            self.render_sub_block(&mut out_l[offset..offset + chunk], &mut out_r[offset..offset + chunk]);
            for i in offset..offset + chunk {
                peak_l = peak_l.max(out_l[i].abs());
                peak_r = peak_r.max(out_r[i].abs());
            }
            offset += chunk;
        }

        (peak_l, peak_r)
    }

    fn render_sub_block(&mut self, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len();
        let Some(snap) = self.snapshot.clone() else {
            return;
        };
        let project = &snap.project;
        let bpm = project.bpm;
        let sr = self.sample_rate;

        // Auto-expire short audition notes
        self.tick_auditions(n as u32);

        // Loop wrap check when playing
        if self.playing {
            match self.playback_mode {
                PlaybackMode::Pattern { pattern_id, .. } => {
                    let pat_len = project
                        .pattern(pattern_id)
                        .map(|p| p.length_ticks)
                        .unwrap_or(PPQ * 4);
                    let pat_end_sample = ticks_to_samples(pat_len, bpm, sr);
                    if pat_end_sample > 0 && self.sample_pos >= pat_end_sample {
                        self.all_notes_off(false);
                        self.sample_pos = 0;
                        self.resync_event_cursors();
                    }
                }
                PlaybackMode::Song if self.loop_enabled => {
                    let loop_end_sample = ticks_to_samples(project.loop_region.end_tick, bpm, sr);
                    if loop_end_sample > 0 && self.sample_pos >= loop_end_sample {
                        let loop_start_sample = ticks_to_samples(project.loop_region.start_tick, bpm, sr);
                        self.all_notes_off(false);
                        self.sample_pos = loop_start_sample;
                        self.resync_event_cursors();
                    }
                }
                _ => {}
            }
        }

        let block_start = self.sample_pos;
        let block_end = block_start + n as u64;
        let current_tick = seconds_to_ticks(block_start as f64 / sr as f64, bpm);
        let beat_phase_start = (block_start as f64 / sr as f64) * (bpm / 60.0);
        let any_solo = project.tracks.iter().any(|t| t.solo);

        self.mix_l[..n].fill(0.0);
        self.mix_r[..n].fill(0.0);

        // Pass 1: Synthesize raw audio + Expression for every track and capture mono sidechain buffers
        for (idx, track) in project.tracks.iter().enumerate() {
            let tr = &mut self.tracks[idx];
            tr.buf_l[..n].fill(0.0);
            tr.buf_r[..n].fill(0.0);
            tr.mono_sc[..n].fill(0.0);

            let audible = match (self.isolate_track, self.playback_mode) {
                (Some(iso), _) => track.id == iso,
                (None, PlaybackMode::Pattern { track_id, .. }) => track.id == track_id,
                (None, PlaybackMode::Song) => !track.muted && (!any_solo || track.solo),
            };
            // Still render sidechain sources even if muted? No, only if audible or referenced as sidechain.
            let is_sc_source = project.tracks.iter().any(|other| {
                other.fx_chain.iter().any(|s| {
                    matches!(
                        s.kind,
                        FxKind::Compressor(c) if c.sidechain == SidechainSource::Track(track.id)
                    )
                })
            });
            if !audible && !is_sc_source {
                continue;
            }

            match &track.kind {
                TrackKind::Instrument(inst) => {
                    let ch = tr.midi_channel();
                    if self.playing {
                        while tr.event_cursor < tr.events.len()
                            && tr.events[tr.event_cursor].sample_pos < block_end
                        {
                            let ev = tr.events[tr.event_cursor];
                            tr.event_cursor += 1;
                            if let Some(synth) = tr.synth.as_mut() {
                                if ev.is_note_on {
                                    tr.expression.on_note_on(ev.pitch, &inst.expression);
                                    synth.note_on(ch, i32::from(ev.pitch), i32::from(ev.velocity));
                                } else {
                                    synth.note_off(ch, i32::from(ev.pitch));
                                    tr.expression.on_note_off();
                                }
                            }
                        }
                    }

                    // Apply Track Expression pitch bend (Vibrato + Glide)
                    let pb_semi = tr.expression.advance_pitch_bend(n, &inst.expression);
                    if let Some(synth) = tr.synth.as_mut() {
                        let (lsb, msb) = semitones_to_pitch_bend(pb_semi);
                        synth.process_midi_message(ch, 0xE0, lsb, msb);
                        synth.render(&mut tr.buf_l[..n], &mut tr.buf_r[..n]);
                    }
                    tr.expression
                        .process_tone_block(&mut tr.buf_l[..n], &mut tr.buf_r[..n], &inst.expression);
                }
                TrackKind::Audio => {
                    if self.playing {
                        render_audio_track_clips(
                            track,
                            &snap.audio_clips,
                            bpm,
                            sr,
                            block_start,
                            &mut tr.buf_l[..n],
                            &mut tr.buf_r[..n],
                        );
                    }
                }
            }

            for i in 0..n {
                tr.mono_sc[i] = 0.5 * (tr.buf_l[i].abs() + tr.buf_r[i].abs());
            }
        }

        // Pass 2: Apply per-track FX (with sidechain lookup) + Overlay Automation + Volume/Pan -> Master mix
        for (idx, track) in project.tracks.iter().enumerate() {
            let audible = match (self.isolate_track, self.playback_mode) {
                (Some(iso), _) => track.id == iso,
                (None, PlaybackMode::Pattern { track_id, .. }) => track.id == track_id,
                (None, PlaybackMode::Song) => !track.muted && (!any_solo || track.solo),
            };
            if !audible {
                continue;
            }

            // Prepare FX slots with any active Automation overrides
            self.fx_scratch.clear();
            self.fx_scratch.extend(track.fx_chain.iter().cloned());
            apply_fx_automations(&mut self.fx_scratch, &track.automations, current_tick);

            // Split borrow so sidechain lookup can read other tracks' mono_sc without allocation
            let (left_tracks, right_tracks) = self.tracks.split_at_mut(idx);
            let (tr, tail_tracks) = right_tracks.split_first_mut().unwrap();

            tr.fx.process_block(
                &self.fx_scratch,
                &mut tr.buf_l[..n],
                &mut tr.buf_r[..n],
                bpm,
                beat_phase_start,
                |sc_id| {
                    left_tracks
                        .iter()
                        .chain(tail_tracks.iter())
                        .find(|other| other.track_id == sc_id)
                        .map(|other| &other.mono_sc[..n])
                },
            );

            // Evaluate TrackVolume & TrackPan overlay automations (multiplicative with mixer fader!)
            let vol_auto = track
                .automations
                .iter()
                .find(|l| l.target == AutomationTarget::TrackVolume)
                .and_then(|l| l.evaluate(current_tick))
                .unwrap_or(1.0);
            let vol = track.volume * vol_auto;
            let pan = track
                .automations
                .iter()
                .find(|l| l.target == AutomationTarget::TrackPan)
                .and_then(|l| l.evaluate(current_tick))
                .map(|v| v * 2.0 - 1.0)
                .unwrap_or(track.pan)
                .clamp(-1.0, 1.0);

            // Equal-power stereo pan law
            let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
            let gain_l = vol * angle.cos();
            let gain_r = vol * angle.sin();

            for i in 0..n {
                self.mix_l[i] += tr.buf_l[i] * gain_l;
                self.mix_r[i] += tr.buf_r[i] * gain_r;
            }
        }

        // Master FX chain
        self.fx_scratch.clear();
        self.fx_scratch.extend(project.master.fx_chain.iter().cloned());
        apply_fx_automations(&mut self.fx_scratch, &project.master.automations, current_tick);
        self.master_fx.process_block(
            &self.fx_scratch,
            &mut self.mix_l[..n],
            &mut self.mix_r[..n],
            bpm,
            beat_phase_start,
            |_| None,
        );

        // Master Volume (+ multiplicative automation)
        let master_auto = project
            .master
            .automations
            .iter()
            .find(|l| l.target == AutomationTarget::MasterVolume)
            .and_then(|l| l.evaluate(current_tick))
            .unwrap_or(1.0);
        let master_vol = project.master.volume * master_auto;

        for i in 0..n {
            self.mix_l[i] *= master_vol;
            self.mix_r[i] *= master_vol;
        }

        // Built-in Master Limiter guardrail
        if project.master.limiter_enabled {
            self.master_limiter.process_block(
                &mut self.mix_l[..n],
                &mut self.mix_r[..n],
                &project.master.limiter,
            );
        }

        out_l.copy_from_slice(&self.mix_l[..n]);
        out_r.copy_from_slice(&self.mix_r[..n]);

        if self.playing {
            self.sample_pos = self.sample_pos.saturating_add(n as u64);
        }
    }
}

fn compile_events_for_mode(
    project: &Project,
    track: &Track,
    sample_rate: u32,
    mode: PlaybackMode,
) -> Vec<ScheduledMidiEvent> {
    match mode {
        PlaybackMode::Song => compile_track_midi_events(project, track, sample_rate),
        PlaybackMode::Pattern {
            track_id,
            pattern_id,
        } => {
            if track.id != track_id {
                return Vec::new();
            }
            let TrackKind::Instrument(inst) = &track.kind else {
                return Vec::new();
            };
            let Some(pat) = project.pattern(pattern_id) else {
                return Vec::new();
            };
            let mut raw = Vec::with_capacity(pat.notes.len());
            for note in &pat.notes {
                let (h_delay, h_vel) =
                    humanize_note(note.id, note.velocity, sample_rate, &inst.expression);
                let start_sample =
                    ticks_to_samples(note.start_tick, project.bpm, sample_rate) + h_delay;
                let end_sample = ticks_to_samples(note.end_tick(), project.bpm, sample_rate)
                    .max(start_sample + 1);
                raw.push((start_sample, end_sample, note.pitch, h_vel));
            }
            finalize_midi_events(raw, inst.bank == 128, sample_rate)
        }
    }
}

/// Minimum core hold time (140 ms) so ultra-short note blocks never clip an
/// instrument's core attack/body before it can speak naturally.
const MIN_CORE_NOTE_HOLD_SECS: f64 = 0.14;

/// Converts raw (start_sample, end_sample, pitch, velocity) note spans into
/// scheduled MIDI events:
/// - Bank 128 percussion/drums play as natural one-shots (no premature NoteOff
///   cutting off drum body/decay on short blocks).
/// - Melodic instruments enforce at least MIN_CORE_NOTE_HOLD_SECS while
///   clamping before any subsequent NoteOn of the same pitch so repeated rapid
///   notes never choke each other.
fn finalize_midi_events(
    mut raw: Vec<(u64, u64, u8, u8)>,
    is_percussion: bool,
    sample_rate: u32,
) -> Vec<ScheduledMidiEvent> {
    if is_percussion {
        let mut events: Vec<ScheduledMidiEvent> = raw
            .into_iter()
            .map(|(start_sample, _, pitch, velocity)| ScheduledMidiEvent {
                sample_pos: start_sample,
                is_note_on: true,
                pitch,
                velocity,
            })
            .collect();
        events.sort_by_key(|e| (e.sample_pos, e.is_note_on));
        return events;
    }

    let min_hold_samples = ((sample_rate as f64) * MIN_CORE_NOTE_HOLD_SECS).round() as u64;
    raw.sort_by_key(|&(start, _, pitch, _)| (pitch, start));

    let mut events = Vec::with_capacity(raw.len() * 2);
    for i in 0..raw.len() {
        let (start_sample, raw_end_sample, pitch, velocity) = raw[i];
        let desired_end = raw_end_sample.max(start_sample.saturating_add(min_hold_samples));
        let effective_end = if let Some(&(next_start, _, next_pitch, _)) = raw.get(i + 1) {
            if next_pitch == pitch && next_start > start_sample {
                desired_end.min(next_start.saturating_sub(1)).max(start_sample + 1)
            } else {
                desired_end
            }
        } else {
            desired_end
        };

        events.push(ScheduledMidiEvent {
            sample_pos: start_sample,
            is_note_on: true,
            pitch,
            velocity,
        });
        events.push(ScheduledMidiEvent {
            sample_pos: effective_end,
            is_note_on: false,
            pitch,
            velocity: 0,
        });
    }
    // Sort by sample_pos; NoteOff before NoteOn at exact same sample so re-triggered notes speak cleanly
    events.sort_by_key(|e| (e.sample_pos, e.is_note_on));
    events
}

fn compile_track_midi_events(
    project: &Project,
    track: &Track,
    sample_rate: u32,
) -> Vec<ScheduledMidiEvent> {
    let TrackKind::Instrument(inst) = &track.kind else {
        return Vec::new();
    };
    let mut raw = Vec::new();
    for clip in &track.clips {
        let ClipKind::Pattern { pattern_id } = clip.kind else {
            continue;
        };
        let Some(pat) = project.pattern(pattern_id) else {
            continue;
        };
        if pat.length_ticks == 0 {
            continue;
        }
        // Loop pattern inside clip if clip.length_ticks > pat.length_ticks
        let mut loop_offset = 0u64;
        while loop_offset < clip.length_ticks {
            for note in &pat.notes {
                let rel_start = loop_offset + note.start_tick;
                if rel_start >= clip.length_ticks {
                    continue;
                }
                let rel_end = (rel_start + note.duration_tick).min(clip.length_ticks);
                let abs_start_tick = clip.start_tick + rel_start;
                let abs_end_tick = clip.start_tick + rel_end;

                let (h_delay, h_vel) =
                    humanize_note(note.id, note.velocity, sample_rate, &inst.expression);
                let start_sample =
                    ticks_to_samples(abs_start_tick, project.bpm, sample_rate) + h_delay;
                let end_sample = ticks_to_samples(abs_end_tick, project.bpm, sample_rate)
                    .max(start_sample + 1);
                raw.push((start_sample, end_sample, note.pitch, h_vel));
            }
            loop_offset = loop_offset.saturating_add(pat.length_ticks);
        }
    }
    finalize_midi_events(raw, inst.bank == 128, sample_rate)
}

fn render_audio_track_clips(
    track: &Track,
    registry: &AudioClipRegistry,
    bpm: f64,
    sample_rate: u32,
    block_start: u64,
    out_l: &mut [f32],
    out_r: &mut [f32],
) {
    let n = out_l.len();
    let block_end = block_start + n as u64;

    for clip in &track.clips {
        let ClipKind::Audio {
            asset: AssetRef::Embedded { hash, .. },
            trim_start_sec,
            fade_in_sec,
            fade_out_sec,
            gain,
        } = &clip.kind
        else {
            continue;
        };

        let clip_start_s = ticks_to_samples(clip.start_tick, bpm, sample_rate);
        let clip_end_s = ticks_to_samples(clip.end_tick(), bpm, sample_rate);
        if block_end <= clip_start_s || block_start >= clip_end_s {
            continue;
        }
        let Some(buf) = registry.get(hash) else {
            continue;
        };
        let trim_samples = (*trim_start_sec * sample_rate as f64).round() as usize;
        let clip_dur_s = clip_end_s.saturating_sub(clip_start_s).max(1);
        let fade_in_s = (*fade_in_sec as f64 * sample_rate as f64).round() as u64;
        let fade_out_s = (*fade_out_sec as f64 * sample_rate as f64).round() as u64;

        let overlap_start = block_start.max(clip_start_s);
        let overlap_end = block_end.min(clip_end_s);

        for abs_s in overlap_start..overlap_end {
            let local_s = abs_s - clip_start_s;
            let src_idx = trim_samples + local_s as usize;
            if src_idx >= buf.len_frames() {
                break;
            }
            let mut env = *gain;
            if fade_in_s > 0 && local_s < fade_in_s {
                env *= local_s as f32 / fade_in_s as f32;
            }
            let rem = clip_dur_s.saturating_sub(local_s);
            if fade_out_s > 0 && rem < fade_out_s {
                env *= rem as f32 / fade_out_s as f32;
            }
            let out_i = (abs_s - block_start) as usize;
            out_l[out_i] += buf.left[src_idx] * env;
            out_r[out_i] += buf.right[src_idx] * env;
        }
    }
}

fn apply_fx_automations(
    slots: &mut [FxSlot],
    lanes: &[tuneross_core::AutomationLane],
    tick: Tick,
) {
    for lane in lanes {
        let AutomationTarget::FxParam { slot_id, param } = &lane.target else {
            continue;
        };
        let Some(val) = lane.evaluate(tick) else {
            continue;
        };
        let Some(slot) = slots.iter_mut().find(|s| s.id == *slot_id) else {
            continue;
        };
        match (&mut slot.kind, param.as_str()) {
            (FxKind::EqFilter(p), "low_pass_hz") => {
                // Exponential frequency mapping: 120 Hz .. 20 kHz
                p.low_pass_hz = 120.0 * (20_000.0f32 / 120.0).powf(val);
            }
            (FxKind::EqFilter(p), "high_pass_hz") => {
                p.high_pass_hz = 20.0 * (4_000.0f32 / 20.0).powf(val);
            }
            (FxKind::Reverb(p), "mix") => p.mix = val,
            (FxKind::Reverb(p), "room_size") => p.room_size = val,
            (FxKind::Reverb(p), "dry") => p.dry = val * 1.5,
            (FxKind::Reverb(p), "wet") => p.wet = val * 1.5,
            (FxKind::Reverb(p), "crossing") => p.crossing = val,
            (FxKind::Delay(p), "mix") => p.mix = val,
            (FxKind::Delay(p), "feedback") => p.feedback = val * 0.90,
            (FxKind::Retro(p), "drive") => p.drive = val,
            (FxKind::Retro(p), "mix") => p.mix = val,
            (FxKind::Distortion(p), "drive") => p.drive = val,
            (FxKind::Distortion(p), "tone_hz") => p.tone_hz = 400.0 + val * 17_600.0,
            (FxKind::Distortion(p), "mix") => p.mix = val,
            (FxKind::Compressor(p), "duck_depth") => p.duck_depth = val,
            _ => {}
        }
    }
}

/// Computes total render samples for a project song length (plus optional tail in seconds).
pub fn song_total_samples(project: &Project, sample_rate: u32, extra_tail_sec: f64) -> usize {
    let song_sec = ticks_to_seconds(project.song_end_tick().max(PPQ * 4), project.bpm);
    ((song_sec + extra_tail_sec.max(0.0)) * sample_rate as f64).ceil() as usize
}

#[cfg(test)]
mod midi_event_tests {
    use super::*;

    #[test]
    fn percussion_bank_128_plays_oneshot_without_premature_note_off() {
        let events = finalize_midi_events(vec![(1000, 1200, 36, 110)], true, 44_100);
        assert_eq!(events.len(), 1);
        assert!(events[0].is_note_on);
        assert_eq!(events[0].sample_pos, 1000);
    }

    #[test]
    fn melodic_short_note_preserves_min_core_hold_and_respects_retrigger() {
        let sr = 44_100;
        let min_hold = ((sr as f64) * MIN_CORE_NOTE_HOLD_SECS).round() as u64;
        // Single short note (100 samples) extends to at least min_hold
        let single = finalize_midi_events(vec![(0, 100, 60, 100)], false, sr);
        assert_eq!(single.len(), 2);
        assert_eq!(single[1].is_note_on, false);
        assert_eq!(single[1].sample_pos, min_hold);

        // Two rapid notes of same pitch 2000 samples apart clamp first NoteOff before second NoteOn
        let rapid = finalize_midi_events(vec![(0, 100, 60, 100), (2000, 2100, 60, 100)], false, sr);
        assert_eq!(rapid.len(), 4);
        assert_eq!(rapid[0].sample_pos, 0);
        assert!(rapid[0].is_note_on);
        assert_eq!(rapid[1].sample_pos, 1999);
        assert!(!rapid[1].is_note_on);
        assert_eq!(rapid[2].sample_pos, 2000);
        assert!(rapid[2].is_note_on);
        assert_eq!(rapid[3].sample_pos, 2000 + min_hold);
    }
}
