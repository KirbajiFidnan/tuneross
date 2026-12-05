//! End-to-end integration test verifying tuneross-core + tuneross-audio across:
//! SQLite .tuneross + FLAC SF2 + Smart Pruning + Expression + 6+1 FX + Sidechain +
//! Track Overlay Automation + AudioClip + Seamless Loop WAV + Stem Export + MIDI + DSP Analysis.

use std::io::Cursor;
use std::sync::Arc;
use tuneross_audio::{
    analyze_project, decode_audio_bytes, export_midi, export_stems, export_wav,
    AudioClipRegistry, ExportOptions, PlaybackSnapshot, SoundFontRegistry, WavBitDepth,
};
use tuneross_core::{
    build_synthetic_sf2, theory_check, AssetRef, AutomationCurve, AutomationTarget, ChordKind,
    Command, CompressorParams, DelayDivision, DelayParams, EqFilterParams, ExpressionPreset,
    FxKind, FxTarget, InstrumentConfig, LoopRegion, Project, RetroParams, ReverbParams,
    ScaleConfig, ScaleKind, ScaleLockMode, SidechainSource, SyntheticPresetSpec, TunerossFile,
    UndoStack, PPQ,
};

fn sine_i16(freq: f32, sr: u32, frames: usize, amp: f32) -> Vec<i16> {
    (0..frames)
        .map(|i| {
            let t = i as f32 / sr as f32;
            ((t * freq * std::f32::consts::TAU).sin() * amp) as i16
        })
        .collect()
}

fn make_wav_bytes(freq: f32, sr: u32, frames: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: sr,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::new(Cursor::new(&mut out), spec).unwrap();
    for s in sine_i16(freq, sr, frames, 14_000.0) {
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    out
}

#[test]
fn full_tuneross_core_and_audio_pipeline_end_to_end() {
    let tmp_dir = std::env::temp_dir().join("tuneross_e2e_test");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    // 1. Create a multi-preset SF2 (Cello, SynthBass, UnusedOrgan) and an AudioClip WAV
    let raw_sf2 = build_synthetic_sf2(&[
        SyntheticPresetSpec {
            name: "GothicCello",
            bank: 0,
            preset: 42,
            root_key: 69,
            sample_rate: 44_100,
            samples: sine_i16(440.0, 44_100, 12_000, 18_000.0),
        },
        SyntheticPresetSpec {
            name: "DarkSynthBass",
            bank: 0,
            preset: 38,
            root_key: 45,
            sample_rate: 44_100,
            samples: sine_i16(110.0, 44_100, 12_000, 20_000.0),
        },
        SyntheticPresetSpec {
            name: "UnusedCathedralOrgan",
            bank: 0,
            preset: 19,
            root_key: 60,
            sample_rate: 44_100,
            samples: sine_i16(261.63, 44_100, 32_000, 16_000.0),
        },
    ]);
    let humming_wav = make_wav_bytes(330.0, 44_100, 44_100);

    // 2. Embed into SQLite .tuneross container (FLAC lossless SF2 + deduplication)
    let proj_path = tmp_dir.join("cyber_gothic.tuneross");
    let mut container = TunerossFile::open(&proj_path).unwrap();
    let sf_ref = container.embed_soundfont("CyberGothic.sf2", &raw_sf2).unwrap();
    let sf_ref_dup = container.embed_soundfont("CyberGothic.sf2", &raw_sf2).unwrap();
    assert_eq!(sf_ref, sf_ref_dup);
    let audio_ref = container.embed_audio_clip("female_humming.wav", &humming_wav).unwrap();
    assert_eq!(container.list_assets().unwrap().len(), 2);

    // 3. Compose a 2-bar loop using Command + UndoStack
    let mut project = Project::new("Cyber Gothic");
    let mut undo = UndoStack::default();
    undo.execute(&mut project, Command::SetBpm(120.0)).unwrap();
    undo.execute(
        &mut project,
        Command::SetScale(ScaleConfig::new(9, ScaleKind::Minor, ScaleLockMode::Snap)),
    )
    .unwrap();
    undo.execute(
        &mut project,
        Command::SetLoopRegion(LoopRegion {
            enabled: true,
            start_tick: 0,
            end_tick: PPQ * 8, // 2 bars = 4.0 seconds @ 120 BPM
        }),
    )
    .unwrap();

    // Track 1: Gothic Cello with ExpressiveStrings + Cathedral Reverb + Delay + Volume Crescendo
    let cello_tid = undo
        .execute(
            &mut project,
            Command::AddInstrumentTrack {
                name: "Gothic Cello".into(),
                config: InstrumentConfig {
                    soundfont: sf_ref.clone(),
                    bank: 0,
                    preset: 42,
                    expression: ExpressionPreset::ExpressiveStrings.config(),
                },
            },
        )
        .unwrap()
        .created_track
        .unwrap();
    undo.execute(
        &mut project,
        Command::AddFx {
            target: FxTarget::Track(cello_tid),
            kind: FxKind::Reverb(ReverbParams {
                room_size: 0.94,
                damping: 0.35,
                mix: 0.40,
                ..Default::default()
            }),
        },
    )
    .unwrap();
    undo.execute(
        &mut project,
        Command::AddFx {
            target: FxTarget::Track(cello_tid),
            kind: FxKind::Delay(DelayParams {
                division: DelayDivision::Eighth,
                feedback: 0.4,
                mix: 0.25,
                ping_pong: true,
            }),
        },
    )
    .unwrap();
    undo.execute(
        &mut project,
        Command::UpsertAutomationPoint {
            target_owner: FxTarget::Track(cello_tid),
            target: AutomationTarget::TrackVolume,
            point_id: None,
            tick: 0,
            value: 0.4,
            curve: AutomationCurve::Smooth,
        },
    )
    .unwrap();
    undo.execute(
        &mut project,
        Command::UpsertAutomationPoint {
            target_owner: FxTarget::Track(cello_tid),
            target: AutomationTarget::TrackVolume,
            point_id: None,
            tick: PPQ * 8,
            value: 0.85,
            curve: AutomationCurve::Linear,
        },
    )
    .unwrap();

    // Track 2: Dark Synth Bass with Retro Drive + EQ Filter Automation + TempoPump Ducking
    let bass_tid = undo
        .execute(
            &mut project,
            Command::AddInstrumentTrack {
                name: "Synth Bass".into(),
                config: InstrumentConfig {
                    soundfont: sf_ref.clone(),
                    bank: 0,
                    preset: 38,
                    expression: ExpressionPreset::DarkSynthLead.config(),
                },
            },
        )
        .unwrap()
        .created_track
        .unwrap();
    let eq_slot = undo
        .execute(
            &mut project,
            Command::AddFx {
                target: FxTarget::Track(bass_tid),
                kind: FxKind::EqFilter(EqFilterParams {
                    low_db: 3.0,
                    low_pass_hz: 1800.0,
                    ..Default::default()
                }),
            },
        )
        .unwrap()
        .created_fx_slot
        .unwrap();
    undo.execute(
        &mut project,
        Command::AddFx {
            target: FxTarget::Track(bass_tid),
            kind: FxKind::Retro(RetroParams {
                bit_depth: 14.0,
                downsample: 1.0,
                drive: 0.75,
                mix: 0.6,
            }),
        },
    )
    .unwrap();
    undo.execute(
        &mut project,
        Command::AddFx {
            target: FxTarget::Track(bass_tid),
            kind: FxKind::Compressor(CompressorParams {
                sidechain: SidechainSource::TempoPump,
                duck_depth: 0.65,
                ..Default::default()
            }),
        },
    )
    .unwrap();
    undo.execute(
        &mut project,
        Command::UpsertAutomationPoint {
            target_owner: FxTarget::Track(bass_tid),
            target: AutomationTarget::FxParam {
                slot_id: eq_slot,
                param: "low_pass_hz".into(),
            },
            point_id: None,
            tick: 0,
            value: 0.25,
            curve: AutomationCurve::Linear,
        },
    )
    .unwrap();
    undo.execute(
        &mut project,
        Command::UpsertAutomationPoint {
            target_owner: FxTarget::Track(bass_tid),
            target: AutomationTarget::FxParam {
                slot_id: eq_slot,
                param: "low_pass_hz".into(),
            },
            point_id: None,
            tick: PPQ * 8,
            value: 0.9,
            curve: AutomationCurve::Linear,
        },
    )
    .unwrap();

    // Track 3: Audio Track with Humming sample (trim + fades)
    let audio_tid = undo
        .execute(
            &mut project,
            Command::AddAudioTrack {
                name: "Female Humming".into(),
            },
        )
        .unwrap()
        .created_track
        .unwrap();
    undo.execute(
        &mut project,
        Command::PlaceAudioClip {
            track_id: audio_tid,
            asset: audio_ref.clone(),
            start_tick: PPQ * 2,
            length_ticks: PPQ * 4,
            trim_start_sec: 0.05,
            fade_in_sec: 0.1,
            fade_out_sec: 0.15,
            gain: 0.6,
        },
    )
    .unwrap();

    // Patterns + Notes
    let cello_pat = undo
        .execute(
            &mut project,
            Command::CreatePattern {
                name: "Cello Chords".into(),
                length_ticks: PPQ * 4,
            },
        )
        .unwrap()
        .created_pattern
        .unwrap();
    undo.execute(
        &mut project,
        Command::StampChord {
            pattern_id: cello_pat,
            start_tick: 0,
            duration_tick: PPQ * 3,
            root_pitch: 57, // A3
            kind: ChordKind::DiatonicTriad,
            velocity: 100,
            scope: tuneross_core::EditScope::Unique,
        },
    )
    .unwrap();
    undo.execute(
        &mut project,
        Command::PlacePatternClip {
            track_id: cello_tid,
            pattern_id: cello_pat,
            start_tick: 0,
            length_ticks: Some(PPQ * 8), // loops pattern across 2 bars
        },
    )
    .unwrap();

    let bass_pat = undo
        .execute(
            &mut project,
            Command::CreatePattern {
                name: "Rolling Bass".into(),
                length_ticks: PPQ * 4,
            },
        )
        .unwrap()
        .created_pattern
        .unwrap();
    for step in 0..8 {
        undo.execute(
            &mut project,
            Command::ToggleStep {
                pattern_id: bass_pat,
                step_index: step,
                step_ticks: PPQ / 2,
                pitch: 45, // A2
                velocity: 112,
                scope: tuneross_core::EditScope::Unique,
            },
        )
        .unwrap();
    }
    undo.execute(
        &mut project,
        Command::PlacePatternClip {
            track_id: bass_tid,
            pattern_id: bass_pat,
            start_tick: 0,
            length_ticks: Some(PPQ * 8),
        },
    )
    .unwrap();

    // Music theory check must pass with 0 out-of-scale notes
    let theory = theory_check(&project);
    assert_eq!(theory.out_of_scale.len(), 0);

    // Save project to SQLite container and reload from disk
    container.save_project(&project).unwrap();
    let reopened = TunerossFile::open(&proj_path).unwrap();
    let loaded_project = reopened.load_project().unwrap();
    assert_eq!(loaded_project, project);

    // Hydrate audio registries from the .tuneross container
    let sr = 48_000;
    let mut sf_reg = SoundFontRegistry::new();
    let mut audio_reg = AudioClipRegistry::new();
    let AssetRef::Embedded { hash: sf_hash, .. } = &sf_ref else { unreachable!() };
    let AssetRef::Embedded { hash: au_hash, .. } = &audio_ref else { unreachable!() };
    let restored_sf2 = reopened.load_asset(sf_hash).unwrap();
    assert_eq!(restored_sf2, raw_sf2);
    sf_reg.register_embedded_bytes(sf_hash.clone(), &restored_sf2).unwrap();
    let restored_wav = reopened.load_asset(au_hash).unwrap();
    audio_reg.register_bytes(au_hash.clone(), &restored_wav, Some("wav"), sr).unwrap();

    let snapshot = Arc::new(PlaybackSnapshot::new(loaded_project.clone(), sf_reg, audio_reg));

    // 4. Export Seamless Loop WAV (4.0 seconds @ 48kHz = 192,000 frames)
    let loop_wav_path = tmp_dir.join("loop.wav");
    let loop_opts = ExportOptions {
        sample_rate: sr,
        bit_depth: WavBitDepth::Pcm16,
        seamless_loop: true,
        tail_sec: 0.0,
        ..Default::default()
    };
    let stats = export_wav(&loop_wav_path, snapshot.clone(), &loop_opts).unwrap();
    assert_eq!(stats.total_frames, 4 * sr as usize);
    assert!(stats.peak > 0.05 && stats.peak <= 1.0);

    // Verify exported WAV decodes cleanly and has wrapped tail energy at the very start
    let loop_bytes = std::fs::read(&loop_wav_path).unwrap();
    let decoded_loop = decode_audio_bytes(&loop_bytes, Some("wav")).unwrap();
    assert_eq!(decoded_loop.len_frames(), 4 * sr as usize);
    let head_energy: f32 = decoded_loop.left[..256].iter().map(|s| s.abs()).sum();
    assert!(head_energy > 0.01, "seamless loop pass 2 should carry wrapped reverb/delay tail at frame 0");

    // 5. Export Stems (3 unmuted tracks -> 3 WAV files)
    let stems_dir = tmp_dir.join("stems");
    let stems = export_stems(&stems_dir, snapshot.clone(), &loop_opts).unwrap();
    assert_eq!(stems.len(), 3);
    for (_, path) in &stems {
        assert!(path.exists());
        assert!(std::fs::metadata(path).unwrap().len() > 1000);
    }

    // 6. Export MIDI (.mid) and parse back with midly
    let midi_path = tmp_dir.join("cyber_gothic.mid");
    export_midi(&midi_path, &loaded_project).unwrap();
    let midi_bytes = std::fs::read(&midi_path).unwrap();
    let smf = midly::Smf::parse(&midi_bytes).unwrap();
    // 1 meta track + 2 instrument tracks = 3 tracks
    assert_eq!(smf.tracks.len(), 3);

    // 7. Closed-loop DSP Analysis (LUFS, True Peak, Clipping, FFT bands)
    let analysis = analyze_project(snapshot.clone(), sr).unwrap();
    assert!(analysis.integrated_lufs.is_finite() && analysis.integrated_lufs > -45.0);
    assert_eq!(analysis.clipped_samples, 0, "Master Limiter must prevent digital clipping");
    let band_sum = analysis.bands.sub_pct
        + analysis.bands.bass_pct
        + analysis.bands.low_mid_pct
        + analysis.bands.high_mid_pct
        + analysis.bands.presence_pct
        + analysis.bands.air_pct;
    assert!((band_sum - 100.0).abs() < 1.0, "FFT bands should sum to ~100%, got {band_sum}");

    // 8. Smart Pruning export -> verify UnusedCathedralOrgan is stripped and pruned SF2 loads in rustysynth!
    let pruned_path = tmp_dir.join("cyber_gothic_pruned.tuneross");
    let pruned_proj = reopened.export_pruned_copy(&loaded_project, &pruned_path).unwrap();
    let pruned_file = TunerossFile::open(&pruned_path).unwrap();
    let pruned_sf_hash = match &pruned_proj.tracks[0].kind {
        tuneross_core::TrackKind::Instrument(i) => match &i.soundfont {
            AssetRef::Embedded { hash, .. } => hash.clone(),
            _ => panic!("expected embedded"),
        },
        _ => panic!("expected instrument"),
    };
    let pruned_sf_bytes = pruned_file.load_asset(&pruned_sf_hash).unwrap();
    assert!(pruned_sf_bytes.len() < raw_sf2.len());
    let mut pruned_reg = SoundFontRegistry::new();
    pruned_reg.register_embedded_bytes("pruned", &pruned_sf_bytes).unwrap();
    let pruned_presets = pruned_reg
        .list_presets(&AssetRef::Embedded {
            hash: "pruned".into(),
            display_name: "pruned".into(),
        })
        .unwrap();
    assert_eq!(pruned_presets.len(), 2, "only Cello and SynthBass should remain after Smart Pruning");
    assert!(pruned_presets.iter().all(|p| p.preset != 19));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
