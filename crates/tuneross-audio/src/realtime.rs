//! Lock-free real-time audio thread powered by `cpal` + `rtrb`.

use crate::error::AudioError;
use crate::playback::{AudioTelemetry, PlaybackMode, PlaybackSnapshot, RenderEngine};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::Arc;
use tuneross_core::{Tick, TrackId};

/// Lock-free commands sent from UI / MCP thread to the real-time audio callback.
pub enum AudioCommand {
    Play,
    Pause,
    Stop,
    Seek(Tick),
    SetLoop(bool),
    SetPlaybackMode(PlaybackMode),
    SwapSnapshot(Arc<PlaybackSnapshot>),
    AuditionNoteOn {
        track_id: TrackId,
        pitch: u8,
        velocity: u8,
    },
    AuditionNoteOff {
        track_id: TrackId,
        pitch: u8,
    },
    PanicAllNotesOff,
}

/// Audio-thread processor that drains `rtrb` commands and renders stereo frames into cpal buffers.
pub struct RealtimeAudioProcessor {
    engine: RenderEngine,
    rx: Consumer<AudioCommand>,
    telemetry: Arc<AudioTelemetry>,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
}

impl RealtimeAudioProcessor {
    pub fn new(
        sample_rate: u32,
        rx: Consumer<AudioCommand>,
        telemetry: Arc<AudioTelemetry>,
    ) -> Self {
        Self {
            engine: RenderEngine::new(sample_rate),
            rx,
            telemetry,
            scratch_l: vec![0.0; 2048],
            scratch_r: vec![0.0; 2048],
        }
    }

    /// Drains all pending lock-free commands without blocking.
    pub fn drain_commands(&mut self) {
        while let Ok(cmd) = self.rx.pop() {
            match cmd {
                AudioCommand::Play => self.engine.set_playing(true),
                AudioCommand::Pause => self.engine.set_playing(false),
                AudioCommand::Stop => self.engine.stop_and_rewind(),
                AudioCommand::Seek(tick) => self.engine.seek_tick(tick),
                AudioCommand::SetLoop(en) => self.engine.set_loop_enabled(en),
                AudioCommand::SetPlaybackMode(mode) => self.engine.set_playback_mode(mode),
                AudioCommand::SwapSnapshot(snap) => self.engine.set_snapshot(snap),
                AudioCommand::AuditionNoteOn {
                    track_id,
                    pitch,
                    velocity,
                } => self.engine.audition_note_on(track_id, pitch, velocity),
                AudioCommand::AuditionNoteOff { track_id, pitch } => {
                    self.engine.audition_note_off(track_id, pitch)
                }
                AudioCommand::PanicAllNotesOff => self.engine.all_notes_off(true),
            }
        }
    }

    /// Renders directly into an interleaved cpal output buffer (0 heap allocations).
    pub fn process_interleaved(&mut self, output: &mut [f32], channels: usize) {
        self.drain_commands();
        if channels == 0 || output.is_empty() {
            return;
        }
        let total_frames = output.len() / channels;
        let mut frame_offset = 0usize;
        let mut peak_l = 0.0f32;
        let mut peak_r = 0.0f32;

        while frame_offset < total_frames {
            let chunk = (total_frames - frame_offset).min(self.scratch_l.len());
            let (pl, pr) = self
                .engine
                .render_block(&mut self.scratch_l[..chunk], &mut self.scratch_r[..chunk]);
            peak_l = peak_l.max(pl);
            peak_r = peak_r.max(pr);

            for i in 0..chunk {
                let base = (frame_offset + i) * channels;
                let l = self.scratch_l[i];
                let r = self.scratch_r[i];
                if channels == 1 {
                    output[base] = 0.5 * (l + r);
                } else {
                    output[base] = l;
                    output[base + 1] = r;
                    for c in 2..channels {
                        output[base + c] = 0.0;
                    }
                }
            }
            frame_offset += chunk;
        }

        self.telemetry.set_playing(self.engine.is_playing());
        self.telemetry.set_playhead(self.engine.current_tick());
        self.telemetry.set_master_peaks(peak_l, peak_r);
    }
}

/// Handle held on the UI thread to control the live `cpal` audio stream.
pub struct RealtimeAudioHost {
    tx: Producer<AudioCommand>,
    telemetry: Arc<AudioTelemetry>,
    sample_rate: u32,
    _stream: cpal::Stream,
}

impl RealtimeAudioHost {
    /// Opens the system default output audio device and starts the real-time audio stream.
    pub fn start_default() -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| AudioError::Device("no default output audio device".into()))?;
        let supported = device
            .default_output_config()
            .map_err(|e| AudioError::Device(e.to_string()))?;
        let sample_rate = supported.sample_rate().0;
        let channels = supported.channels() as usize;
        let config: cpal::StreamConfig = supported.into();

        let (tx, rx) = RingBuffer::<AudioCommand>::new(128);
        let telemetry = AudioTelemetry::new();
        let mut processor = RealtimeAudioProcessor::new(sample_rate, rx, telemetry.clone());

        let stream = device
            .build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    processor.process_interleaved(data, channels);
                },
                |_err| {},
                None,
            )
            .map_err(|e| AudioError::Device(e.to_string()))?;
        stream
            .play()
            .map_err(|e| AudioError::Device(e.to_string()))?;

        Ok(Self {
            tx,
            telemetry,
            sample_rate,
            _stream: stream,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn telemetry(&self) -> &Arc<AudioTelemetry> {
        &self.telemetry
    }

    pub fn send(&mut self, cmd: AudioCommand) -> bool {
        self.tx.push(cmd).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_clip::AudioClipRegistry;
    use crate::soundfont::SoundFontRegistry;
    use tuneross_core::{
        build_synthetic_sf2, Command, InstrumentConfig, Project, SyntheticPresetSpec, UndoStack,
        PPQ,
    };

    #[test]
    fn lock_free_processor_plays_notes_and_updates_telemetry() {
        let samples: Vec<i16> = (0..4096)
            .map(|i| {
                let t = i as f32 / 44_100.0;
                ((t * 440.0 * std::f32::consts::TAU).sin() * 20_000.0) as i16
            })
            .collect();
        let sf2 = build_synthetic_sf2(&[SyntheticPresetSpec {
            name: "Lead",
            bank: 0,
            preset: 0,
            root_key: 69,
            sample_rate: 44_100,
            samples,
        }]);

        let mut sf_reg = SoundFontRegistry::new();
        sf_reg.register_builtin_bytes(&sf2).unwrap();

        let mut project = Project::new("RT Test");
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
        let pid = undo
            .execute(
                &mut project,
                Command::CreatePattern {
                    name: "P1".into(),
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
                duration_tick: PPQ * 2,
                pitch: 69,
                velocity: 110,
                respect_scale_lock: false,
                scope: tuneross_core::EditScope::Unique,
            },
        )
        .unwrap();
        undo.execute(
            &mut project,
            Command::PlacePatternClip {
                track_id: tid,
                pattern_id: pid,
                start_tick: 0,
                length_ticks: None,
            },
        )
        .unwrap();

        let (mut tx, rx) = RingBuffer::<AudioCommand>::new(32);
        let telemetry = AudioTelemetry::new();
        let mut proc = RealtimeAudioProcessor::new(48_000, rx, telemetry.clone());

        let snap = Arc::new(PlaybackSnapshot::new(
            project,
            sf_reg,
            AudioClipRegistry::new(),
        ));
        tx.push(AudioCommand::SwapSnapshot(snap)).unwrap();
        tx.push(AudioCommand::Play).unwrap();

        let mut interleaved = vec![0.0f32; 1024 * 2];
        proc.process_interleaved(&mut interleaved, 2);

        assert!(telemetry.is_playing());
        assert!(telemetry.playhead() > 0);
        let (pl, pr) = telemetry.master_peaks();
        assert!(pl > 0.02 && pr > 0.02, "expected audible stereo output, peaks=({pl}, {pr})");
    }

    #[test]
    fn audition_auto_stops_and_pattern_play_loops_at_pattern_length() {
        let samples: Vec<i16> = (0..4096)
            .map(|i| {
                let t = i as f32 / 44_100.0;
                ((t * 440.0 * std::f32::consts::TAU).sin() * 20_000.0) as i16
            })
            .collect();
        let sf2 = build_synthetic_sf2(&[SyntheticPresetSpec {
            name: "Pad",
            bank: 0,
            preset: 0,
            root_key: 69,
            sample_rate: 44_100,
            samples,
        }]);
        let mut sf_reg = SoundFontRegistry::new();
        sf_reg.register_builtin_bytes(&sf2).unwrap();

        let mut project = Project::new("Audition & Pattern Play");
        let mut undo = UndoStack::default();
        let tid = undo
            .execute(
                &mut project,
                Command::AddInstrumentTrack {
                    name: "Pad".into(),
                    config: InstrumentConfig::default(),
                },
            )
            .unwrap()
            .created_track
            .unwrap();
        let pid = undo
            .execute(
                &mut project,
                Command::CreatePattern {
                    name: "Short".into(),
                    length_ticks: PPQ * 2, // 1.0 sec @ 120 BPM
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
                pitch: 69,
                velocity: 100,
                respect_scale_lock: false,
                scope: tuneross_core::EditScope::Unique,
            },
        )
        .unwrap();

        let snap = Arc::new(PlaybackSnapshot::new(project, sf_reg, AudioClipRegistry::new()));
        let (mut tx, rx) = RingBuffer::<AudioCommand>::new(32);
        let telemetry = AudioTelemetry::new();
        let mut proc = RealtimeAudioProcessor::new(48_000, rx, telemetry.clone());
        tx.push(AudioCommand::SwapSnapshot(snap)).unwrap();

        // 1. Trigger audition note while stopped: should sound immediately, then auto-stop after ~0.35s
        tx.push(AudioCommand::AuditionNoteOn {
            track_id: tid,
            pitch: 69,
            velocity: 100,
        })
        .unwrap();
        let mut buf = vec![0.0f32; 2048 * 2];
        proc.process_interleaved(&mut buf, 2);
        let initial_peak = telemetry.master_peaks().0;
        assert!(initial_peak > 0.02, "audition must sound immediately");

        // Advance ~1.0 second without calling Stop -> audition must auto-expire & silence!
        for _ in 0..24 {
            proc.process_interleaved(&mut buf, 2);
        }
        let decayed_peak = telemetry.master_peaks().0;
        assert!(
            decayed_peak < initial_peak * 0.15,
            "audition should auto-stop, initial={initial_peak}, decayed={decayed_peak}"
        );

        // 2. Pattern Play mode must wrap playhead at pattern length (PPQ * 2 = 1920)
        tx.push(AudioCommand::SetPlaybackMode(PlaybackMode::Pattern {
            track_id: tid,
            pattern_id: pid,
        }))
        .unwrap();
        tx.push(AudioCommand::Play).unwrap();
        // Render 1.2 seconds (past 1.0s pattern length) -> playhead must have wrapped back < PPQ * 2
        for _ in 0..28 {
            proc.process_interleaved(&mut buf, 2);
        }
        assert!(
            telemetry.playhead() < PPQ * 2,
            "pattern playhead must wrap at pattern length, got {}",
            telemetry.playhead()
        );
    }
}
