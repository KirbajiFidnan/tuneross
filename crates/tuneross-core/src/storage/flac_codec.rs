//! Pure-Rust lossless FLAC compression for 16-bit PCM audio and SoundFont (.sf2) `smpl` chunks.

use flacenc::bitsink::ByteSink;
use flacenc::component::BitRepr;
use flacenc::error::Verify;
use std::io::Cursor;
use thiserror::Error;

const SF2_FLAC_MAGIC: &[u8; 8] = b"TRSF2FLC";

#[derive(Debug, Error)]
pub enum CodecError {
    #[error("flac encode failed: {0}")]
    FlacEncode(String),
    #[error("flac decode failed: {0}")]
    FlacDecode(String),
    #[error("invalid sf2 container: {0}")]
    InvalidSf2(&'static str),
    #[error("corrupt compressed sf2 payload")]
    CorruptPayload,
}

/// Encodes interleaved 16-bit signed PCM samples into a lossless FLAC bitstream.
pub fn encode_pcm16_flac(
    samples: &[i16],
    channels: usize,
    sample_rate: usize,
) -> Result<Vec<u8>, CodecError> {
    if samples.is_empty() || channels == 0 || sample_rate == 0 {
        return Err(CodecError::FlacEncode("empty input or zero channels/rate".into()));
    }
    let samples_i32: Vec<i32> = samples.iter().map(|&s| i32::from(s)).collect();
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|(_, e)| CodecError::FlacEncode(format!("{e:?}")))?;
    let source = flacenc::source::MemSource::from_samples(
        &samples_i32,
        channels,
        16,
        sample_rate,
    );
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|e| CodecError::FlacEncode(format!("{e:?}")))?;
    let mut sink = ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|e| CodecError::FlacEncode(format!("{e:?}")))?;
    Ok(sink.as_slice().to_vec())
}

/// Decodes a 16-bit FLAC bitstream back into interleaved `i16` PCM samples.
pub fn decode_flac_to_pcm16(flac_bytes: &[u8]) -> Result<Vec<i16>, CodecError> {
    let mut reader = claxon::FlacReader::new(Cursor::new(flac_bytes))
        .map_err(|e| CodecError::FlacDecode(e.to_string()))?;
    let total = reader.streaminfo().samples.unwrap_or(0) as usize
        * reader.streaminfo().channels as usize;
    let mut out = Vec::with_capacity(total);
    for sample in reader.samples() {
        let s = sample.map_err(|e| CodecError::FlacDecode(e.to_string()))?;
        out.push(s as i16);
    }
    Ok(out)
}

/// Locates the `smpl` chunk payload byte range `(payload_start, payload_end)` inside a RIFF/sfbk SoundFont.
pub fn find_sf2_smpl_range(sf2: &[u8]) -> Result<(usize, usize), CodecError> {
    if sf2.len() < 12 || &sf2[0..4] != b"RIFF" || &sf2[8..12] != b"sfbk" {
        return Err(CodecError::InvalidSf2("missing RIFF/sfbk header"));
    }
    let mut pos = 12usize;
    while pos + 8 <= sf2.len() {
        let chunk_id = &sf2[pos..pos + 4];
        let chunk_size = u32::from_le_bytes(sf2[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let data_start = pos + 8;
        let data_end = data_start.saturating_add(chunk_size).min(sf2.len());
        if chunk_id == b"LIST" && data_start + 4 <= data_end {
            let list_type = &sf2[data_start..data_start + 4];
            if list_type == b"sdta" {
                let mut sub = data_start + 4;
                while sub + 8 <= data_end {
                    let sub_id = &sf2[sub..sub + 4];
                    let sub_size =
                        u32::from_le_bytes(sf2[sub + 4..sub + 8].try_into().unwrap()) as usize;
                    let sub_start = sub + 8;
                    let sub_end = sub_start.saturating_add(sub_size).min(data_end);
                    if sub_id == b"smpl" {
                        return Ok((sub_start, sub_end));
                    }
                    sub = sub_end + (sub_size & 1);
                }
            }
        }
        pos = data_end + (chunk_size & 1);
    }
    Err(CodecError::InvalidSf2("no sdta/smpl chunk found"))
}

/// Losslessly compresses a SoundFont (.sf2) by FLAC-encoding its 16-bit mono `smpl` PCM payload
/// while preserving every other byte of the RIFF/sfbk file bit-for-bit.
pub fn compress_sf2_lossless(sf2: &[u8]) -> Result<Vec<u8>, CodecError> {
    let (smpl_start, smpl_end) = find_sf2_smpl_range(sf2)?;
    let smpl_bytes = &sf2[smpl_start..smpl_end];
    if smpl_bytes.len() < 4 || !smpl_bytes.len().is_multiple_of(2) {
        return Err(CodecError::InvalidSf2("smpl payload length must be even and >= 4"));
    }

    let mut pcm = Vec::with_capacity(smpl_bytes.len() / 2);
    for &pair in smpl_bytes.as_chunks::<2>().0 {
        pcm.push(i16::from_le_bytes(pair));
    }
    // Mono 16-bit FLAC (sample rate is metadata-only here; 44100 is valid for any SF2 smpl stream)
    let flac = encode_pcm16_flac(&pcm, 1, 44_100)?;

    let prefix = &sf2[..smpl_start];
    let suffix = &sf2[smpl_end..];
    let mut out = Vec::with_capacity(8 + 12 + prefix.len() + flac.len() + suffix.len());
    out.extend_from_slice(SF2_FLAC_MAGIC);
    out.extend_from_slice(&(prefix.len() as u32).to_le_bytes());
    out.extend_from_slice(&(flac.len() as u32).to_le_bytes());
    out.extend_from_slice(&(suffix.len() as u32).to_le_bytes());
    out.extend_from_slice(prefix);
    out.extend_from_slice(&flac);
    out.extend_from_slice(suffix);
    Ok(out)
}

/// Decompresses a `compress_sf2_lossless` payload back into the exact bit-identical `.sf2` bytes.
pub fn decompress_sf2_lossless(data: &[u8]) -> Result<Vec<u8>, CodecError> {
    if data.len() < 20 || &data[0..8] != SF2_FLAC_MAGIC {
        return Err(CodecError::CorruptPayload);
    }
    let prefix_len = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
    let flac_len = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
    let suffix_len = u32::from_le_bytes(data[16..20].try_into().unwrap()) as usize;
    if 20 + prefix_len + flac_len + suffix_len != data.len() {
        return Err(CodecError::CorruptPayload);
    }
    let prefix = &data[20..20 + prefix_len];
    let flac = &data[20 + prefix_len..20 + prefix_len + flac_len];
    let suffix = &data[20 + prefix_len + flac_len..];

    let pcm = decode_flac_to_pcm16(flac)?;
    let mut out = Vec::with_capacity(prefix.len() + pcm.len() * 2 + suffix.len());
    out.extend_from_slice(prefix);
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out.extend_from_slice(suffix);
    Ok(out)
}
