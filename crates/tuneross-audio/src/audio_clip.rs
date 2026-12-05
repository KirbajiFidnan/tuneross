//! Lightweight audio clip decoding (WAV/OGG/MP3/FLAC via symphonia), resampling, and waveform peaks.

use crate::error::AudioError;
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Decoded planar stereo f32 audio buffer held behind `Arc` for zero-copy real-time playback.
#[derive(Clone, Debug)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl AudioBuffer {
    pub fn len_frames(&self) -> usize {
        self.left.len().min(self.right.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len_frames() == 0
    }

    pub fn duration_sec(&self) -> f64 {
        if self.sample_rate == 0 {
            0.0
        } else {
            self.len_frames() as f64 / self.sample_rate as f64
        }
    }

    /// Linear interpolation resampler to match the engine's sample rate at load time.
    pub fn resample(&self, target_rate: u32) -> Self {
        if self.sample_rate == target_rate || self.is_empty() || target_rate == 0 {
            return self.clone();
        }
        let ratio = self.sample_rate as f64 / target_rate as f64;
        let out_len = ((self.len_frames() as f64 / ratio).ceil() as usize).max(1);
        let mut left = Vec::with_capacity(out_len);
        let mut right = Vec::with_capacity(out_len);
        let max_idx = self.len_frames() - 1;

        for i in 0..out_len {
            let src_pos = i as f64 * ratio;
            let idx = (src_pos.floor() as usize).min(max_idx);
            let next = (idx + 1).min(max_idx);
            let frac = (src_pos - idx as f64) as f32;
            left.push(self.left[idx] + (self.left[next] - self.left[idx]) * frac);
            right.push(self.right[idx] + (self.right[next] - self.right[idx]) * frac);
        }

        Self {
            sample_rate: target_rate,
            left,
            right,
        }
    }

    /// Computes `(min, max)` mono-mixed amplitude bins for fast UI waveform drawing.
    pub fn waveform_peaks(&self, num_bins: usize) -> Vec<(f32, f32)> {
        if num_bins == 0 || self.is_empty() {
            return Vec::new();
        }
        let total = self.len_frames();
        let mut bins = Vec::with_capacity(num_bins);
        for b in 0..num_bins {
            let start = (b * total) / num_bins;
            let end = (((b + 1) * total) / num_bins).max(start + 1).min(total);
            let mut min_v = 0.0f32;
            let mut max_v = 0.0f32;
            for i in start..end {
                let m = 0.5 * (self.left[i] + self.right[i]);
                if m < min_v {
                    min_v = m;
                }
                if m > max_v {
                    max_v = m;
                }
            }
            bins.push((min_v, max_v));
        }
        bins
    }
}

/// Decodes WAV, OGG/Vorbis, MP3, or FLAC bytes into a stereo `AudioBuffer`.
pub fn decode_audio_bytes(
    bytes: &[u8],
    extension_hint: Option<&str>,
) -> Result<AudioBuffer, AudioError> {
    let cursor = Cursor::new(bytes.to_vec());
    let mss = MediaSourceStream::new(Box::new(cursor), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = extension_hint {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| AudioError::Decode(e.to_string()))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| AudioError::Decode("no supported audio track found".into()))?;

    let track_id = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(44_100);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| AudioError::Decode(e.to_string()))?;

    let mut left = Vec::new();
    let mut right = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(symphonia::core::errors::Error::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(symphonia::core::errors::Error::ResetRequired) => continue,
            Err(_) => break,
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(_) => break,
        };

        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if channels == 0 {
            continue;
        }
        let mut sbuf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        sbuf.copy_interleaved_ref(decoded);
        let interleaved = sbuf.samples();

        for frame in interleaved.chunks_exact(channels) {
            let l = frame[0];
            let r = if channels >= 2 { frame[1] } else { frame[0] };
            left.push(l);
            right.push(r);
        }
    }

    if left.is_empty() {
        return Err(AudioError::Decode("decoded 0 frames".into()));
    }

    Ok(AudioBuffer {
        sample_rate,
        left,
        right,
    })
}

/// Registry of decoded audio clips keyed by their SHA-256 asset hash.
#[derive(Default, Clone)]
pub struct AudioClipRegistry {
    clips: HashMap<String, Arc<AudioBuffer>>,
}

impl AudioClipRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, hash: impl Into<String>, buffer: AudioBuffer) {
        self.clips.insert(hash.into(), Arc::new(buffer));
    }

    pub fn register_bytes(
        &mut self,
        hash: impl Into<String>,
        bytes: &[u8],
        ext_hint: Option<&str>,
        target_sample_rate: u32,
    ) -> Result<Arc<AudioBuffer>, AudioError> {
        let hash = hash.into();
        if let Some(existing) = self.clips.get(&hash) {
            return Ok(existing.clone());
        }
        let decoded = decode_audio_bytes(bytes, ext_hint)?;
        let resampled = Arc::new(decoded.resample(target_sample_rate));
        self.clips.insert(hash, resampled.clone());
        Ok(resampled)
    }

    pub fn get(&self, hash: &str) -> Option<Arc<AudioBuffer>> {
        self.clips.get(hash).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_wav_resamples_and_computes_waveform_peaks() {
        // Generate an in-memory 44.1kHz stereo WAV via hound
        let mut wav_bytes = Vec::new();
        {
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: 44_100,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::new(Cursor::new(&mut wav_bytes), spec).unwrap();
            for i in 0..4410 {
                let s = ((i as f32 / 44_100.0 * 440.0 * std::f32::consts::TAU).sin() * 16_000.0)
                    as i16;
                writer.write_sample(s).unwrap();
                writer.write_sample(s).unwrap();
            }
            writer.finalize().unwrap();
        }

        let buf = decode_audio_bytes(&wav_bytes, Some("wav")).unwrap();
        assert_eq!(buf.sample_rate, 44_100);
        assert_eq!(buf.len_frames(), 4410);

        let resampled = buf.resample(48_000);
        assert_eq!(resampled.sample_rate, 48_000);
        assert!((resampled.len_frames() as i32 - 4800).abs() <= 2);

        let peaks = resampled.waveform_peaks(16);
        assert_eq!(peaks.len(), 16);
        assert!(peaks.iter().all(|&(mn, mx)| mn < -0.2 && mx > 0.2));
    }
}
