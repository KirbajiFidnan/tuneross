//! Game-ready offline export: WAV (16/24/32f), MP3 (LAME), OGG Vorbis, Ogg Opus,
//! Seamless Loop (2-pass tail wrap-around), per-track Stem Export, and Standard MIDI File (.mid, 960 PPQ).

use crate::audio_clip::AudioBuffer;
use crate::error::AudioError;
use crate::playback::{song_total_samples, PlaybackSnapshot, RenderEngine};
use midly::num::{u15, u24, u28, u4, u7};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::num::{NonZeroU32, NonZeroU8};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tuneross_core::{ticks_to_samples, ClipKind, Project, TrackId, TrackKind, PPQ};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Wav,
    Mp3,
    OggVorbis,
    Opus,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 4] = [
        ExportFormat::Wav,
        ExportFormat::Mp3,
        ExportFormat::OggVorbis,
        ExportFormat::Opus,
    ];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
            Self::OggVorbis => "ogg",
            Self::Opus => "opus",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wav => "WAV",
            Self::Mp3 => "MP3",
            Self::OggVorbis => "OGG",
            Self::Opus => "OPUS",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Wav => "Uncompressed PCM / Float",
            Self::Mp3 => "MP3 Audio (LAME)",
            Self::OggVorbis => "Ogg Vorbis (VBR)",
            Self::Opus => "Ogg Opus (48 kHz)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WavBitDepth {
    Pcm16,
    Pcm24,
    Float32,
}

#[derive(Clone, Copy, Debug)]
pub struct ExportOptions {
    pub format: ExportFormat,
    pub sample_rate: u32,
    pub bit_depth: WavBitDepth,
    /// MP3 CBR bitrate in kbps (128, 192, 256, 320).
    pub mp3_kbps: u32,
    /// Ogg Vorbis VBR perceptual quality in [0.0, 1.0] (0.6 ≈ ~192 kbps).
    pub ogg_quality: f32,
    /// Opus target bitrate in kbps (64, 96, 128, 192, 256).
    pub opus_kbps: u32,
    /// When true, renders 2 passes of the loop/song region and keeps the 2nd pass so
    /// reverb/delay tails wrap seamlessly from the end into the start with zero click.
    pub seamless_loop: bool,
    /// Extra tail seconds appended when `seamless_loop == false`.
    pub tail_sec: f64,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Wav,
            sample_rate: 48_000,
            bit_depth: WavBitDepth::Pcm16,
            mp3_kbps: 320,
            ogg_quality: 0.6,
            opus_kbps: 128,
            seamless_loop: false,
            tail_sec: 1.5,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportStats {
    pub sample_rate: u32,
    pub total_frames: usize,
    pub peak: f32,
}

/// Renders the project (or a single isolated track for stems) offline to stereo f32 buffers.
pub fn render_offline_stereo(
    snapshot: Arc<PlaybackSnapshot>,
    opts: &ExportOptions,
    isolate_track: Option<TrackId>,
) -> (Vec<f32>, Vec<f32>) {
    render_offline_stereo_with_progress(snapshot, opts, isolate_track, &mut |_| {})
}

/// Renders offline stereo audio while reporting progress in `0.0..=1.0` to `on_progress`.
pub fn render_offline_stereo_with_progress(
    snapshot: Arc<PlaybackSnapshot>,
    opts: &ExportOptions,
    isolate_track: Option<TrackId>,
    on_progress: &mut dyn FnMut(f32),
) -> (Vec<f32>, Vec<f32>) {
    let sr = opts.sample_rate.max(8_000);
    let mut engine = RenderEngine::new(sr);
    engine.set_isolate_track(isolate_track);
    engine.set_snapshot(snapshot.clone());

    let project = &snapshot.project;
    let block = 512usize;
    let mut tmp_l = vec![0.0f32; block];
    let mut tmp_r = vec![0.0f32; block];

    if opts.seamless_loop {
        let start_tick = if project.loop_region.enabled {
            project.loop_region.start_tick
        } else {
            0
        };
        let end_tick = if project.loop_region.enabled {
            project.loop_region.end_tick
        } else {
            project.song_end_tick().max(PPQ * 4)
        };
        let start_s = ticks_to_samples(start_tick, project.bpm, sr);
        let end_s = ticks_to_samples(end_tick, project.bpm, sr).max(start_s + 1);
        let loop_frames = (end_s - start_s) as usize;
        let denom = (loop_frames * 2).max(1) as f32;

        engine.set_loop_enabled(true);
        engine.seek_tick(start_tick);
        engine.set_playing(true);

        // Pass 1 (warm-up): fills reverb/delay tails at the loop boundary
        let mut rendered = 0usize;
        while rendered < loop_frames {
            let n = (loop_frames - rendered).min(block);
            engine.render_block(&mut tmp_l[..n], &mut tmp_r[..n]);
            rendered += n;
            on_progress((rendered as f32 / denom).clamp(0.0, 1.0));
        }

        // Pass 2 (capture): exact 1 loop length with wrapped tails
        let mut out_l = Vec::with_capacity(loop_frames);
        let mut out_r = Vec::with_capacity(loop_frames);
        let mut captured = 0usize;
        while captured < loop_frames {
            let n = (loop_frames - captured).min(block);
            engine.render_block(&mut tmp_l[..n], &mut tmp_r[..n]);
            out_l.extend_from_slice(&tmp_l[..n]);
            out_r.extend_from_slice(&tmp_r[..n]);
            captured += n;
            on_progress(((loop_frames + captured) as f32 / denom).clamp(0.0, 1.0));
        }
        (out_l, out_r)
    } else {
        let total_frames = song_total_samples(project, sr, opts.tail_sec).max(1);
        let denom = total_frames as f32;
        engine.set_loop_enabled(false);
        engine.seek_tick(0);
        engine.set_playing(true);

        let mut out_l = Vec::with_capacity(total_frames);
        let mut out_r = Vec::with_capacity(total_frames);
        let mut rendered = 0usize;
        while rendered < total_frames {
            let n = (total_frames - rendered).min(block);
            engine.render_block(&mut tmp_l[..n], &mut tmp_r[..n]);
            out_l.extend_from_slice(&tmp_l[..n]);
            out_r.extend_from_slice(&tmp_r[..n]);
            rendered += n;
            on_progress((rendered as f32 / denom).clamp(0.0, 1.0));
        }
        (out_l, out_r)
    }
}

/// Writes stereo f32 buffers to a WAV file on disk.
pub fn write_stereo_wav(
    path: impl AsRef<Path>,
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
    bit_depth: WavBitDepth,
) -> Result<ExportStats, AudioError> {
    let (bits_per_sample, sample_format) = match bit_depth {
        WavBitDepth::Pcm16 => (16, hound::SampleFormat::Int),
        WavBitDepth::Pcm24 => (24, hound::SampleFormat::Int),
        WavBitDepth::Float32 => (32, hound::SampleFormat::Float),
    };
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample,
        sample_format,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .map_err(|e| AudioError::Export(e.to_string()))?;

    let frames = left.len().min(right.len());
    let mut peak = 0.0f32;

    for i in 0..frames {
        let l = left[i].clamp(-1.0, 1.0);
        let r = right[i].clamp(-1.0, 1.0);
        peak = peak.max(l.abs()).max(r.abs());
        match bit_depth {
            WavBitDepth::Pcm16 => {
                writer
                    .write_sample((l * 32767.0).round() as i16)
                    .map_err(|e| AudioError::Export(e.to_string()))?;
                writer
                    .write_sample((r * 32767.0).round() as i16)
                    .map_err(|e| AudioError::Export(e.to_string()))?;
            }
            WavBitDepth::Pcm24 => {
                writer
                    .write_sample((l * 8_388_607.0).round() as i32)
                    .map_err(|e| AudioError::Export(e.to_string()))?;
                writer
                    .write_sample((r * 8_388_607.0).round() as i32)
                    .map_err(|e| AudioError::Export(e.to_string()))?;
            }
            WavBitDepth::Float32 => {
                writer
                    .write_sample(l)
                    .map_err(|e| AudioError::Export(e.to_string()))?;
                writer
                    .write_sample(r)
                    .map_err(|e| AudioError::Export(e.to_string()))?;
            }
        }
    }
    writer
        .finalize()
        .map_err(|e| AudioError::Export(e.to_string()))?;

    Ok(ExportStats {
        sample_rate,
        total_frames: frames,
        peak,
    })
}

fn map_mp3_bitrate(kbps: u32) -> mp3lame_encoder::Bitrate {
    use mp3lame_encoder::Bitrate;
    match kbps {
        0..=96 => Bitrate::Kbps96,
        97..=128 => Bitrate::Kbps128,
        129..=160 => Bitrate::Kbps160,
        161..=192 => Bitrate::Kbps192,
        193..=256 => Bitrate::Kbps256,
        _ => Bitrate::Kbps320,
    }
}

/// Writes stereo f32 buffers to an MP3 file using statically-linked LAME.
pub fn write_stereo_mp3(
    path: impl AsRef<Path>,
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
    kbps: u32,
) -> Result<ExportStats, AudioError> {
    use mp3lame_encoder::{Builder, DualPcm, FlushNoGap, Quality};

    let frames = left.len().min(right.len());
    let mut peak = 0.0f32;
    let mut l_i16 = Vec::with_capacity(frames);
    let mut r_i16 = Vec::with_capacity(frames);
    for i in 0..frames {
        let l = left[i].clamp(-1.0, 1.0);
        let r = right[i].clamp(-1.0, 1.0);
        peak = peak.max(l.abs()).max(r.abs());
        l_i16.push((l * 32767.0).round() as i16);
        r_i16.push((r * 32767.0).round() as i16);
    }

    let mut builder = Builder::new()
        .ok_or_else(|| AudioError::Export("Failed to initialize LAME MP3 encoder".into()))?;
    builder
        .set_num_channels(2)
        .map_err(|e| AudioError::Export(format!("MP3 channels error: {e}")))?;
    builder
        .set_sample_rate(sample_rate)
        .map_err(|e| AudioError::Export(format!("MP3 sample rate error: {e}")))?;
    builder
        .set_brate(map_mp3_bitrate(kbps))
        .map_err(|e| AudioError::Export(format!("MP3 bitrate error: {e}")))?;
    builder
        .set_quality(Quality::Best)
        .map_err(|e| AudioError::Export(format!("MP3 quality error: {e}")))?;
    let mut encoder = builder
        .build()
        .map_err(|e| AudioError::Export(format!("MP3 build error: {e}")))?;

    let mut mp3_out: Vec<u8> = Vec::with_capacity(mp3lame_encoder::max_required_buffer_size(frames.max(1152)));
    let chunk_size = 1152 * 16;
    let mut offset = 0usize;
    while offset < frames {
        let end = (offset + chunk_size).min(frames);
        let len = end - offset;
        mp3_out.reserve(mp3lame_encoder::max_required_buffer_size(len));
        encoder
            .encode_to_vec(
                DualPcm {
                    left: &l_i16[offset..end],
                    right: &r_i16[offset..end],
                },
                &mut mp3_out,
            )
            .map_err(|e| AudioError::Export(format!("MP3 encode error: {e}")))?;
        offset = end;
    }

    mp3_out.reserve(7200);
    encoder
        .flush_to_vec::<FlushNoGap>(&mut mp3_out)
        .map_err(|e| AudioError::Export(format!("MP3 flush error: {e}")))?;

    let mut file = BufWriter::new(File::create(path)?);
    file.write_all(&mp3_out)?;
    file.flush()?;

    Ok(ExportStats {
        sample_rate,
        total_frames: frames,
        peak,
    })
}

/// Writes stereo f32 buffers to an Ogg Vorbis (.ogg) file using VBR quality mode.
pub fn write_stereo_ogg_vorbis(
    path: impl AsRef<Path>,
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
    quality: f32,
) -> Result<ExportStats, AudioError> {
    use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};

    let frames = left.len().min(right.len());
    let mut peak = 0.0f32;
    let mut clamped_l = Vec::with_capacity(frames);
    let mut clamped_r = Vec::with_capacity(frames);
    for i in 0..frames {
        let l = left[i].clamp(-1.0, 1.0);
        let r = right[i].clamp(-1.0, 1.0);
        peak = peak.max(l.abs()).max(r.abs());
        clamped_l.push(l);
        clamped_r.push(r);
    }

    let sr = NonZeroU32::new(sample_rate.max(8_000))
        .ok_or_else(|| AudioError::Export("Invalid sample rate for OGG".into()))?;
    let ch = NonZeroU8::new(2).unwrap();
    let writer = BufWriter::new(File::create(path)?);

    let mut encoder = VorbisEncoderBuilder::new_with_serial(sr, ch, writer, 0x5455_4E45)
        .bitrate_management_strategy(VorbisBitrateManagementStrategy::QualityVbr {
            target_quality: quality.clamp(0.0, 1.0),
        })
        .build()
        .map_err(|e| AudioError::Export(format!("OGG Vorbis init error: {e}")))?;

    let chunk_size = 4096usize;
    let mut offset = 0usize;
    while offset < frames {
        let end = (offset + chunk_size).min(frames);
        encoder
            .encode_audio_block([&clamped_l[offset..end], &clamped_r[offset..end]])
            .map_err(|e| AudioError::Export(format!("OGG Vorbis encode error: {e}")))?;
        offset = end;
    }

    let mut writer = encoder
        .finish()
        .map_err(|e| AudioError::Export(format!("OGG Vorbis finish error: {e}")))?;
    writer.flush()?;

    Ok(ExportStats {
        sample_rate,
        total_frames: frames,
        peak,
    })
}

/// Writes stereo f32 buffers to an RFC 7845 Ogg Opus (.opus) file at 48 kHz.
pub fn write_stereo_opus(
    path: impl AsRef<Path>,
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
    kbps: u32,
) -> Result<ExportStats, AudioError> {
    use audiopus::coder::Encoder as OpusEncoder;
    use audiopus::{Application, Bitrate, Channels, SampleRate};
    use ogg::{PacketWriteEndInfo, PacketWriter};

    let frames_in = left.len().min(right.len());
    let mut peak = 0.0f32;
    for i in 0..frames_in {
        peak = peak
            .max(left[i].clamp(-1.0, 1.0).abs())
            .max(right[i].clamp(-1.0, 1.0).abs());
    }

    // Opus natively operates at 48 kHz; resample cleanly if source rate differs.
    let (buf_l, buf_r) = if sample_rate == 48_000 {
        (left[..frames_in].to_vec(), right[..frames_in].to_vec())
    } else {
        let resampled = AudioBuffer {
            sample_rate,
            left: left[..frames_in].to_vec(),
            right: right[..frames_in].to_vec(),
        }
        .resample(48_000);
        (resampled.left, resampled.right)
    };
    let total_48k = buf_l.len().min(buf_r.len());

    let mut encoder = OpusEncoder::new(SampleRate::Hz48000, Channels::Stereo, Application::Audio)
        .map_err(|e| AudioError::Export(format!("Opus init error: {e}")))?;
    let bps = (kbps.clamp(32, 510) as i32) * 1000;
    encoder
        .set_bitrate(Bitrate::BitsPerSecond(bps))
        .map_err(|e| AudioError::Export(format!("Opus bitrate error: {e}")))?;
    let _ = encoder.set_complexity(10);

    let pre_skip = encoder.lookahead().unwrap_or(312).min(u16::MAX as u32) as u16;
    let serial = 0x4F50_5553u32;

    let mut ogg_writer = PacketWriter::new(BufWriter::new(File::create(path)?));

    // Packet 0: OpusHead (RFC 7845 Section 5.1)
    let mut head = Vec::with_capacity(19);
    head.extend_from_slice(b"OpusHead");
    head.push(1u8); // version
    head.push(2u8); // channels (stereo)
    head.extend_from_slice(&pre_skip.to_le_bytes());
    head.extend_from_slice(&sample_rate.to_le_bytes()); // original input sample rate
    head.extend_from_slice(&0i16.to_le_bytes()); // output gain
    head.push(0u8); // channel mapping family 0 (RTP / stereo)
    ogg_writer
        .write_packet(head, serial, PacketWriteEndInfo::EndPage, 0)
        .map_err(|e| AudioError::Export(format!("OpusHead write error: {e}")))?;

    // Packet 1: OpusTags (RFC 7845 Section 5.2)
    let vendor = b"Tuneross";
    let mut tags = Vec::with_capacity(16 + vendor.len());
    tags.extend_from_slice(b"OpusTags");
    tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    tags.extend_from_slice(vendor);
    tags.extend_from_slice(&0u32.to_le_bytes()); // user comment list length = 0
    ogg_writer
        .write_packet(tags, serial, PacketWriteEndInfo::EndPage, 0)
        .map_err(|e| AudioError::Export(format!("OpusTags write error: {e}")))?;

    // Audio packets: 20 ms = 960 frames at 48 kHz.
    // Feed total_48k + pre_skip samples so the encoder flushes its lookahead cleanly.
    const FRAME_SIZE: usize = 960;
    let total_with_preskip = total_48k.saturating_add(pre_skip as usize);
    let num_packets = total_with_preskip.div_ceil(FRAME_SIZE).max(1);

    let mut interleaved = vec![0.0f32; FRAME_SIZE * 2];
    let mut packet_buf = vec![0u8; 4000];

    for pkt_idx in 0..num_packets {
        let base = pkt_idx * FRAME_SIZE;
        for j in 0..FRAME_SIZE {
            let idx = base + j;
            if idx < total_48k {
                interleaved[j * 2] = buf_l[idx].clamp(-1.0, 1.0);
                interleaved[j * 2 + 1] = buf_r[idx].clamp(-1.0, 1.0);
            } else {
                interleaved[j * 2] = 0.0;
                interleaved[j * 2 + 1] = 0.0;
            }
        }

        let encoded_len = encoder
            .encode_float(&interleaved, &mut packet_buf)
            .map_err(|e| AudioError::Export(format!("Opus encode error: {e}")))?;

        let is_last = pkt_idx + 1 == num_packets;
        let granule_pos = if is_last {
            total_with_preskip as u64
        } else {
            ((pkt_idx + 1) * FRAME_SIZE) as u64
        };
        let end_info = if is_last {
            PacketWriteEndInfo::EndStream
        } else {
            PacketWriteEndInfo::NormalPacket
        };

        ogg_writer
            .write_packet(packet_buf[..encoded_len].to_vec(), serial, end_info, granule_pos)
            .map_err(|e| AudioError::Export(format!("Opus packet write error: {e}")))?;
    }

    let mut inner = ogg_writer.into_inner();
    inner.flush()?;

    Ok(ExportStats {
        sample_rate: 48_000,
        total_frames: total_48k,
        peak,
    })
}

/// Writes stereo f32 buffers using the format specified in `opts`.
pub fn write_stereo_audio(
    path: impl AsRef<Path>,
    left: &[f32],
    right: &[f32],
    opts: &ExportOptions,
) -> Result<ExportStats, AudioError> {
    match opts.format {
        ExportFormat::Wav => write_stereo_wav(path, left, right, opts.sample_rate, opts.bit_depth),
        ExportFormat::Mp3 => write_stereo_mp3(path, left, right, opts.sample_rate, opts.mp3_kbps),
        ExportFormat::OggVorbis => {
            write_stereo_ogg_vorbis(path, left, right, opts.sample_rate, opts.ogg_quality)
        }
        ExportFormat::Opus => write_stereo_opus(path, left, right, opts.sample_rate, opts.opus_kbps),
    }
}

/// Exports the full mix in the format chosen by `opts` (WAV, MP3, OGG Vorbis, or Ogg Opus).
pub fn export_audio(
    path: impl AsRef<Path>,
    snapshot: Arc<PlaybackSnapshot>,
    opts: &ExportOptions,
) -> Result<ExportStats, AudioError> {
    export_audio_with_progress(path, snapshot, opts, &mut |_, _| {})
}

/// Exports the full mix while reporting progress (`0.0..=1.0`) and stage text.
pub fn export_audio_with_progress(
    path: impl AsRef<Path>,
    snapshot: Arc<PlaybackSnapshot>,
    opts: &ExportOptions,
    on_progress: &mut dyn FnMut(f32, &str),
) -> Result<ExportStats, AudioError> {
    on_progress(0.0, "Rendering audio...");
    let (l, r) = render_offline_stereo_with_progress(snapshot, opts, None, &mut |p| {
        on_progress(p * 0.80, "Rendering audio...");
    });
    let enc_label = format!("Encoding {}...", opts.format.label());
    on_progress(0.82, &enc_label);
    let stats = write_stereo_audio(path, &l, &r, opts)?;
    on_progress(1.0, "Done");
    Ok(stats)
}

/// Exports the full mix as a WAV file (standard or seamless loop).
pub fn export_wav(
    path: impl AsRef<Path>,
    snapshot: Arc<PlaybackSnapshot>,
    opts: &ExportOptions,
) -> Result<ExportStats, AudioError> {
    let mut wav_opts = *opts;
    wav_opts.format = ExportFormat::Wav;
    export_audio(path, snapshot, &wav_opts)
}

/// Exports every unmuted track individually as a separate stem file inside `dest_dir`
/// using `opts.format` (WAV, MP3, OGG, or OPUS).
pub fn export_stems(
    dest_dir: impl AsRef<Path>,
    snapshot: Arc<PlaybackSnapshot>,
    opts: &ExportOptions,
) -> Result<Vec<(TrackId, PathBuf)>, AudioError> {
    export_stems_with_progress(dest_dir, snapshot, opts, &mut |_, _| {})
}

/// Exports every unmuted track as a separate stem while reporting progress (`0.0..=1.0`).
pub fn export_stems_with_progress(
    dest_dir: impl AsRef<Path>,
    snapshot: Arc<PlaybackSnapshot>,
    opts: &ExportOptions,
    on_progress: &mut dyn FnMut(f32, &str),
) -> Result<Vec<(TrackId, PathBuf)>, AudioError> {
    let dest_dir = dest_dir.as_ref();
    std::fs::create_dir_all(dest_dir)?;
    let ext = opts.format.extension();
    let active_tracks: Vec<(usize, TrackId, String)> = snapshot
        .project
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.muted)
        .map(|(i, t)| (i, t.id, t.name.clone()))
        .collect();
    let total = active_tracks.len().max(1) as f32;
    let mut written = Vec::new();

    for (done_i, (orig_idx, track_id, track_name)) in active_tracks.iter().enumerate() {
        let safe_name: String = track_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let filename = format!(
            "{:02}_{}.{}",
            orig_idx + 1,
            if safe_name.is_empty() { "track" } else { &safe_name },
            ext
        );
        let out_path = dest_dir.join(filename);
        let render_stage = format!(
            "Rendering stem {}/{}: {}...",
            done_i + 1,
            active_tracks.len(),
            track_name
        );
        let base = done_i as f32 / total;
        let span = 1.0 / total;
        let (l, r) =
            render_offline_stereo_with_progress(snapshot.clone(), opts, Some(*track_id), &mut |p| {
                on_progress(base + p * span * 0.85, &render_stage);
            });
        let enc_stage = format!(
            "Encoding {} stem {}/{}...",
            opts.format.label(),
            done_i + 1,
            active_tracks.len()
        );
        on_progress(base + span * 0.88, &enc_stage);
        write_stereo_audio(&out_path, &l, &r, opts)?;
        written.push((*track_id, out_path));
    }
    on_progress(1.0, "Done");
    Ok(written)
}

/// Exports all instrument tracks to a Standard MIDI File (.mid, Format 1, 960 PPQ).
pub fn export_midi(path: impl AsRef<Path>, project: &Project) -> Result<(), AudioError> {
    let mut smf = Smf::new(Header {
        format: Format::Parallel,
        timing: Timing::Metrical(u15::new(PPQ as u16)),
    });

    // Track 0: tempo & time signature meta track
    let us_per_quarter = (60_000_000.0 / project.bpm.clamp(20.0, 400.0)).round() as u32;
    let den_pow = match project.time_signature.denominator {
        2 => 1,
        4 => 2,
        8 => 3,
        16 => 4,
        _ => 2,
    };
    let meta_track = vec![
        TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(us_per_quarter.min(0xFF_FFFF)))),
        },
        TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::TimeSignature(
                project.time_signature.numerator,
                den_pow,
                24,
                8,
            )),
        },
        TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        },
    ];
    smf.tracks.push(meta_track);

    let mut next_melodic_ch = 0u8;
    for track in &project.tracks {
        let TrackKind::Instrument(inst) = &track.kind else {
            continue;
        };
        let ch_num = if inst.bank == 128 {
            9u8
        } else {
            let c = next_melodic_ch;
            next_melodic_ch = if next_melodic_ch == 8 { 10 } else { (next_melodic_ch + 1).min(15) };
            c
        };
        let channel = u4::new(ch_num);

        // Collect absolute tick events
        let mut raw_events: Vec<(u64, u8, MidiMessage)> = Vec::new();
        raw_events.push((
            0,
            0,
            MidiMessage::ProgramChange {
                program: u7::new(inst.preset.clamp(0, 127) as u8),
            },
        ));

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
            let mut offset = 0u64;
            while offset < clip.length_ticks {
                for note in &pat.notes {
                    let rel_s = offset + note.start_tick;
                    if rel_s >= clip.length_ticks {
                        continue;
                    }
                    let rel_e = (rel_s + note.duration_tick).min(clip.length_ticks);
                    raw_events.push((
                        clip.start_tick + rel_s,
                        2,
                        MidiMessage::NoteOn {
                            key: u7::new(note.pitch.min(127)),
                            vel: u7::new(note.velocity.clamp(1, 127)),
                        },
                    ));
                    raw_events.push((
                        clip.start_tick + rel_e,
                        1,
                        MidiMessage::NoteOff {
                            key: u7::new(note.pitch.min(127)),
                            vel: u7::new(0),
                        },
                    ));
                }
                offset = offset.saturating_add(pat.length_ticks);
            }
        }
        raw_events.sort_by_key(|(tick, order, _)| (*tick, *order));

        let mut midi_track = Vec::with_capacity(raw_events.len() + 1);
        let mut prev_tick = 0u64;
        for (tick, _, msg) in raw_events {
            let delta = tick.saturating_sub(prev_tick).min(0x0FFF_FFFF) as u32;
            prev_tick = tick;
            midi_track.push(TrackEvent {
                delta: u28::new(delta),
                kind: TrackEventKind::Midi {
                    channel,
                    message: msg,
                },
            });
        }
        midi_track.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        smf.tracks.push(midi_track);
    }

    smf.save(path)
        .map_err(|e| AudioError::Export(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_clip::decode_audio_bytes;

    fn test_sine_stereo(sample_rate: u32, seconds: f32) -> (Vec<f32>, Vec<f32>) {
        let n = (sample_rate as f32 * seconds) as usize;
        let mut l = Vec::with_capacity(n);
        let mut r = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / sample_rate as f32;
            l.push((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.5);
            r.push((2.0 * std::f32::consts::PI * 554.37 * t).sin() * 0.5);
        }
        (l, r)
    }

    #[test]
    fn write_all_four_formats_wav_mp3_ogg_opus() {
        let dir = std::env::temp_dir().join(format!(
            "tuneross_export_test_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let (l, r) = test_sine_stereo(44_100, 0.5);

        // 1. WAV
        let wav_path = dir.join("test.wav");
        let wav_stats = write_stereo_wav(&wav_path, &l, &r, 44_100, WavBitDepth::Pcm16).unwrap();
        assert_eq!(wav_stats.total_frames, l.len());
        let wav_bytes = std::fs::read(&wav_path).unwrap();
        assert_eq!(&wav_bytes[0..4], b"RIFF");
        let decoded_wav = decode_audio_bytes(&wav_bytes, Some("wav")).unwrap();
        assert!(!decoded_wav.is_empty());

        // 2. MP3
        let mp3_path = dir.join("test.mp3");
        let mp3_stats = write_stereo_mp3(&mp3_path, &l, &r, 44_100, 192).unwrap();
        assert_eq!(mp3_stats.total_frames, l.len());
        let mp3_bytes = std::fs::read(&mp3_path).unwrap();
        assert!(mp3_bytes.len() > 1000, "MP3 too small: {}", mp3_bytes.len());
        let decoded_mp3 = decode_audio_bytes(&mp3_bytes, Some("mp3")).unwrap();
        assert!(!decoded_mp3.is_empty());

        // 3. OGG Vorbis
        let ogg_path = dir.join("test.ogg");
        let ogg_stats = write_stereo_ogg_vorbis(&ogg_path, &l, &r, 44_100, 0.6).unwrap();
        assert_eq!(ogg_stats.total_frames, l.len());
        let ogg_bytes = std::fs::read(&ogg_path).unwrap();
        assert_eq!(&ogg_bytes[0..4], b"OggS");
        assert!(ogg_bytes.windows(6).any(|w| w == b"vorbis"));
        let decoded_ogg = decode_audio_bytes(&ogg_bytes, Some("ogg")).unwrap();
        assert!(!decoded_ogg.is_empty());

        // 4. Ogg Opus (auto-resamples 44.1 kHz -> 48 kHz)
        let opus_path = dir.join("test.opus");
        let opus_stats = write_stereo_opus(&opus_path, &l, &r, 44_100, 128).unwrap();
        assert_eq!(opus_stats.sample_rate, 48_000);
        assert!(opus_stats.total_frames > 20_000);
        let opus_bytes = std::fs::read(&opus_path).unwrap();
        assert_eq!(&opus_bytes[0..4], b"OggS");
        assert!(opus_bytes.windows(8).any(|w| w == b"OpusHead"));
        assert!(opus_bytes.windows(8).any(|w| w == b"OpusTags"));
        assert!(opus_bytes.len() > 500, "Opus too small: {}", opus_bytes.len());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_render_reports_monotonic_progress_to_completion() {
        use crate::audio_clip::AudioClipRegistry;
        use crate::soundfont::SoundFontRegistry;
        let proj = Project::new("ProgressTest");
        let snap = Arc::new(PlaybackSnapshot {
            project: proj,
            soundfonts: SoundFontRegistry::new(),
            audio_clips: AudioClipRegistry::new(),
        });
        let opts = ExportOptions {
            sample_rate: 44_100,
            tail_sec: 0.25,
            ..Default::default()
        };
        let mut updates = Vec::new();
        let (l, _r) = render_offline_stereo_with_progress(snap, &opts, None, &mut |p| {
            updates.push(p);
        });
        assert!(!l.is_empty());
        assert!(!updates.is_empty());
        assert!((*updates.last().unwrap() - 1.0).abs() < 1e-5);
        for w in updates.windows(2) {
            assert!(w[1] >= w[0]);
        }
    }
}
