//! SoundFont (.sf2) synthetic builder (for deterministic tests) and Smart Pruning
//! (strips unused presets/samples while preserving bit-exact PCM for used instruments).

use crate::storage::flac_codec::CodecError;
use std::collections::{HashMap, HashSet};

fn push_chunk(out: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
}

fn push_list(out: &mut Vec<u8>, list_type: &[u8; 4], body: &[u8]) {
    let mut payload = Vec::with_capacity(4 + body.len());
    payload.extend_from_slice(list_type);
    payload.extend_from_slice(body);
    push_chunk(out, b"LIST", &payload);
}

fn fixed_name(name: &str) -> [u8; 20] {
    let mut buf = [0u8; 20];
    let bytes = name.as_bytes();
    let n = bytes.len().min(19);
    buf[..n].copy_from_slice(&bytes[..n]);
    buf
}

/// Definition of a synthetic preset for building valid test SoundFonts.
pub struct SyntheticPresetSpec<'a> {
    pub name: &'a str,
    pub bank: u16,
    pub preset: u16,
    /// Root MIDI key for the sine wave sample (e.g. 69 = A4 440Hz).
    pub root_key: u8,
    pub sample_rate: u32,
    pub samples: Vec<i16>,
}

/// Builds a 100% spec-compliant SF2 (RIFF/sfbk) file containing one or more looping presets.
/// Useful for both unit tests and verifying `rustysynth` / FLAC / Smart Pruning without external files.
pub fn build_synthetic_sf2(presets: &[SyntheticPresetSpec<'_>]) -> Vec<u8> {
    // 1. INFO list
    let mut info_body = Vec::new();
    let mut ifil = Vec::new();
    ifil.extend_from_slice(&2u16.to_le_bytes());
    ifil.extend_from_slice(&1u16.to_le_bytes());
    push_chunk(&mut info_body, b"ifil", &ifil);
    push_chunk(&mut info_body, b"isng", b"EMU8000\0");
    push_chunk(&mut info_body, b"INAM", b"Tuneross Synthetic\0\0");

    // 2. sdta/smpl + pdta tables
    let mut smpl_bytes = Vec::new();
    let mut phdr = Vec::new();
    let mut pbag = Vec::new();
    let mut pgen = Vec::new();
    let mut inst = Vec::new();
    let mut ibag = Vec::new();
    let mut igen = Vec::new();
    let mut shdr = Vec::new();

    let mut sample_cursor: u32 = 0;

    for (i, spec) in presets.iter().enumerate() {
        let idx = i as u16;
        let start = sample_cursor;
        let len = spec.samples.len() as u32;
        for &s in &spec.samples {
            smpl_bytes.extend_from_slice(&s.to_le_bytes());
        }
        // SF2 spec requires 46 zero samples after each sample
        for _ in 0..46 {
            smpl_bytes.extend_from_slice(&0i16.to_le_bytes());
        }
        let end = start + len;
        let loop_start = start;
        let loop_end = end.saturating_sub(1).max(start + 1);
        sample_cursor = end + 46;

        // phdr (38 bytes): name(20), preset(2), bank(2), bagNdx(2), library(4), genre(4), morph(4)
        phdr.extend_from_slice(&fixed_name(spec.name));
        phdr.extend_from_slice(&spec.preset.to_le_bytes());
        phdr.extend_from_slice(&spec.bank.to_le_bytes());
        phdr.extend_from_slice(&idx.to_le_bytes());
        phdr.extend_from_slice(&0u32.to_le_bytes());
        phdr.extend_from_slice(&0u32.to_le_bytes());
        phdr.extend_from_slice(&0u32.to_le_bytes());

        // pbag (4 bytes): genNdx(2), modNdx(2)
        pbag.extend_from_slice(&idx.to_le_bytes());
        pbag.extend_from_slice(&0u16.to_le_bytes());

        // pgen (4 bytes): oper=41 (instrument), amount=idx
        pgen.extend_from_slice(&41u16.to_le_bytes());
        pgen.extend_from_slice(&idx.to_le_bytes());

        // inst (22 bytes): name(20), bagNdx(2)
        inst.extend_from_slice(&fixed_name(spec.name));
        inst.extend_from_slice(&idx.to_le_bytes());

        // ibag (4 bytes): genNdx(2), modNdx(2) — 2 generators per instrument (sampleModes + sampleID)
        let igen_start = idx * 2;
        ibag.extend_from_slice(&igen_start.to_le_bytes());
        ibag.extend_from_slice(&0u16.to_le_bytes());

        // igen #1: oper=54 (sampleModes), amount=1 (continuous loop)
        igen.extend_from_slice(&54u16.to_le_bytes());
        igen.extend_from_slice(&1u16.to_le_bytes());
        // igen #2: oper=53 (sampleID), amount=idx
        igen.extend_from_slice(&53u16.to_le_bytes());
        igen.extend_from_slice(&idx.to_le_bytes());

        // shdr (46 bytes)
        shdr.extend_from_slice(&fixed_name(spec.name));
        shdr.extend_from_slice(&start.to_le_bytes());
        shdr.extend_from_slice(&end.to_le_bytes());
        shdr.extend_from_slice(&loop_start.to_le_bytes());
        shdr.extend_from_slice(&loop_end.to_le_bytes());
        shdr.extend_from_slice(&spec.sample_rate.to_le_bytes());
        shdr.push(spec.root_key); // originalPitch
        shdr.push(0); // pitchCorrection
        shdr.extend_from_slice(&0u16.to_le_bytes()); // sampleLink
        shdr.extend_from_slice(&1u16.to_le_bytes()); // monoSample = 1
    }

    let n = presets.len() as u16;
    // Terminal records (EOP, pbag, pgen, EOI, ibag, igen, EOS)
    phdr.extend_from_slice(&fixed_name("EOP"));
    phdr.extend_from_slice(&0u16.to_le_bytes());
    phdr.extend_from_slice(&0u16.to_le_bytes());
    phdr.extend_from_slice(&n.to_le_bytes());
    phdr.extend_from_slice(&[0u8; 12]);

    pbag.extend_from_slice(&n.to_le_bytes());
    pbag.extend_from_slice(&0u16.to_le_bytes());
    pgen.extend_from_slice(&[0u8; 4]);

    inst.extend_from_slice(&fixed_name("EOI"));
    inst.extend_from_slice(&n.to_le_bytes());

    ibag.extend_from_slice(&(n * 2).to_le_bytes());
    ibag.extend_from_slice(&0u16.to_le_bytes());
    igen.extend_from_slice(&[0u8; 4]);

    shdr.extend_from_slice(&fixed_name("EOS"));
    shdr.extend_from_slice(&[0u8; 26]);

    let mut sdta_body = Vec::new();
    push_chunk(&mut sdta_body, b"smpl", &smpl_bytes);

    let mut pdta_body = Vec::new();
    push_chunk(&mut pdta_body, b"phdr", &phdr);
    push_chunk(&mut pdta_body, b"pbag", &pbag);
    push_chunk(&mut pdta_body, b"pmod", &[0u8; 10]);
    push_chunk(&mut pdta_body, b"pgen", &pgen);
    push_chunk(&mut pdta_body, b"inst", &inst);
    push_chunk(&mut pdta_body, b"ibag", &ibag);
    push_chunk(&mut pdta_body, b"imod", &[0u8; 10]);
    push_chunk(&mut pdta_body, b"igen", &igen);
    push_chunk(&mut pdta_body, b"shdr", &shdr);

    let mut sfbk_body = Vec::new();
    sfbk_body.extend_from_slice(b"sfbk");
    push_list(&mut sfbk_body, b"INFO", &info_body);
    push_list(&mut sfbk_body, b"sdta", &sdta_body);
    push_list(&mut sfbk_body, b"pdta", &pdta_body);

    let mut out = Vec::with_capacity(8 + sfbk_body.len());
    push_chunk(&mut out, b"RIFF", &sfbk_body);
    out
}

/// Smart Pruning: creates a new valid `.sf2` keeping ONLY the presets matching `used_presets`
/// `(bank, preset)` and their referenced instruments & sample slices.
/// Falls back to returning the original bytes if `used_presets` is empty or all presets are used.
pub fn prune_sf2_to_used_presets(
    sf2: &[u8],
    used_presets: &[(i32, i32)],
) -> Result<Vec<u8>, CodecError> {
    if used_presets.is_empty() {
        return Ok(sf2.to_vec());
    }
    if sf2.len() < 12 || &sf2[0..4] != b"RIFF" || &sf2[8..12] != b"sfbk" {
        return Err(CodecError::InvalidSf2("missing RIFF/sfbk header"));
    }

    let mut info_raw: Option<&[u8]> = None;
    let mut smpl_raw: Option<&[u8]> = None;
    let mut pdta_chunks: HashMap<[u8; 4], &[u8]> = HashMap::new();

    let mut pos = 12usize;
    while pos + 8 <= sf2.len() {
        let id = &sf2[pos..pos + 4];
        let size = u32::from_le_bytes(sf2[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let start = pos + 8;
        let end = start.saturating_add(size).min(sf2.len());
        if id == b"LIST" && start + 4 <= end {
            let ltype = &sf2[start..start + 4];
            let body = &sf2[start + 4..end];
            if ltype == b"INFO" {
                info_raw = Some(body);
            } else if ltype == b"sdta" || ltype == b"pdta" {
                let mut sub = 0usize;
                while sub + 8 <= body.len() {
                    let sid: [u8; 4] = body[sub..sub + 4].try_into().unwrap();
                    let ssize =
                        u32::from_le_bytes(body[sub + 4..sub + 8].try_into().unwrap()) as usize;
                    let sstart = sub + 8;
                    let send = sstart.saturating_add(ssize).min(body.len());
                    if ltype == b"sdta" && &sid == b"smpl" {
                        smpl_raw = Some(&body[sstart..send]);
                    } else if ltype == b"pdta" {
                        pdta_chunks.insert(sid, &body[sstart..send]);
                    }
                    sub = send + (ssize & 1);
                }
            }
        }
        pos = end + (size & 1);
    }

    let smpl = smpl_raw.ok_or(CodecError::InvalidSf2("missing smpl"))?;
    let phdr = *pdta_chunks.get(b"phdr").ok_or(CodecError::InvalidSf2("missing phdr"))?;
    let pbag = *pdta_chunks.get(b"pbag").ok_or(CodecError::InvalidSf2("missing pbag"))?;
    let pmod = pdta_chunks.get(b"pmod").copied().unwrap_or(&[0u8; 10]);
    let pgen = *pdta_chunks.get(b"pgen").ok_or(CodecError::InvalidSf2("missing pgen"))?;
    let inst = *pdta_chunks.get(b"inst").ok_or(CodecError::InvalidSf2("missing inst"))?;
    let ibag = *pdta_chunks.get(b"ibag").ok_or(CodecError::InvalidSf2("missing ibag"))?;
    let imod = pdta_chunks.get(b"imod").copied().unwrap_or(&[0u8; 10]);
    let igen = *pdta_chunks.get(b"igen").ok_or(CodecError::InvalidSf2("missing igen"))?;
    let shdr = *pdta_chunks.get(b"shdr").ok_or(CodecError::InvalidSf2("missing shdr"))?;

    let num_phdr = phdr.len() / 38;
    let num_inst = inst.len() / 22;
    let num_shdr = shdr.len() / 46;
    if num_phdr < 2 || num_inst < 2 || num_shdr < 2 {
        return Ok(sf2.to_vec());
    }

    let wanted: HashSet<(u16, u16)> = used_presets
        .iter()
        .map(|&(b, p)| (b.max(0) as u16, p.max(0) as u16))
        .collect();

    // 1. Select matching preset indices
    let mut kept_presets = Vec::new();
    for i in 0..(num_phdr - 1) {
        let rec = &phdr[i * 38..(i + 1) * 38];
        let preset_num = u16::from_le_bytes([rec[20], rec[21]]);
        let bank_num = u16::from_le_bytes([rec[22], rec[23]]);
        if wanted.contains(&(bank_num, preset_num)) {
            kept_presets.push(i);
        }
    }
    if kept_presets.is_empty() || kept_presets.len() == num_phdr - 1 {
        return Ok(sf2.to_vec());
    }

    // 2. Collect referenced instrument indices from kept presets
    let mut kept_inst_set = HashSet::new();
    for &pi in &kept_presets {
        let bag_start = u16::from_le_bytes([phdr[pi * 38 + 24], phdr[pi * 38 + 25]]) as usize;
        let bag_end = u16::from_le_bytes([phdr[(pi + 1) * 38 + 24], phdr[(pi + 1) * 38 + 25]]) as usize;
        for bi in bag_start..bag_end {
            if (bi + 1) * 4 + 2 > pbag.len() {
                break;
            }
            let g_start = u16::from_le_bytes([pbag[bi * 4], pbag[bi * 4 + 1]]) as usize;
            let g_end = u16::from_le_bytes([pbag[(bi + 1) * 4], pbag[(bi + 1) * 4 + 1]]) as usize;
            for gi in g_start..g_end {
                if gi * 4 + 4 > pgen.len() {
                    break;
                }
                let oper = u16::from_le_bytes([pgen[gi * 4], pgen[gi * 4 + 1]]);
                if oper == 41 {
                    let inst_idx = u16::from_le_bytes([pgen[gi * 4 + 2], pgen[gi * 4 + 3]]) as usize;
                    if inst_idx < num_inst - 1 {
                        kept_inst_set.insert(inst_idx);
                    }
                }
            }
        }
    }
    let mut kept_insts: Vec<usize> = kept_inst_set.into_iter().collect();
    kept_insts.sort_unstable();
    let inst_remap: HashMap<usize, u16> = kept_insts
        .iter()
        .enumerate()
        .map(|(new_i, &old_i)| (old_i, new_i as u16))
        .collect();

    // 3. Collect referenced sample indices (including stereo linked pairs)
    let mut kept_sample_set = HashSet::new();
    for &ii in &kept_insts {
        let bag_start = u16::from_le_bytes([inst[ii * 22 + 20], inst[ii * 22 + 21]]) as usize;
        let bag_end = u16::from_le_bytes([inst[(ii + 1) * 22 + 20], inst[(ii + 1) * 22 + 21]]) as usize;
        for bi in bag_start..bag_end {
            if (bi + 1) * 4 + 2 > ibag.len() {
                break;
            }
            let g_start = u16::from_le_bytes([ibag[bi * 4], ibag[bi * 4 + 1]]) as usize;
            let g_end = u16::from_le_bytes([ibag[(bi + 1) * 4], ibag[(bi + 1) * 4 + 1]]) as usize;
            for gi in g_start..g_end {
                if gi * 4 + 4 > igen.len() {
                    break;
                }
                let oper = u16::from_le_bytes([igen[gi * 4], igen[gi * 4 + 1]]);
                if oper == 53 {
                    let s_idx = u16::from_le_bytes([igen[gi * 4 + 2], igen[gi * 4 + 3]]) as usize;
                    if s_idx < num_shdr - 1 {
                        kept_sample_set.insert(s_idx);
                        // Also include stereo sampleLink if present
                        let rec = &shdr[s_idx * 46..(s_idx + 1) * 46];
                        let s_type = u16::from_le_bytes([rec[44], rec[45]]);
                        if s_type == 2 || s_type == 4 {
                            let link = u16::from_le_bytes([rec[42], rec[43]]) as usize;
                            if link < num_shdr - 1 {
                                kept_sample_set.insert(link);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut kept_samples: Vec<usize> = kept_sample_set.into_iter().collect();
    kept_samples.sort_unstable();
    let sample_remap: HashMap<usize, u16> = kept_samples
        .iter()
        .enumerate()
        .map(|(new_i, &old_i)| (old_i, new_i as u16))
        .collect();

    // 4. Rebuild smpl and shdr
    let mut new_smpl = Vec::new();
    let mut new_shdr = Vec::new();
    let mut cursor: u32 = 0;

    for &si in &kept_samples {
        let rec = &shdr[si * 46..(si + 1) * 46];
        let old_start = u32::from_le_bytes(rec[20..24].try_into().unwrap());
        let old_end = u32::from_le_bytes(rec[24..28].try_into().unwrap());
        let old_lstart = u32::from_le_bytes(rec[28..32].try_into().unwrap());
        let old_lend = u32::from_le_bytes(rec[32..36].try_into().unwrap());
        let byte_start = (old_start as usize * 2).min(smpl.len());
        let byte_end = (old_end as usize * 2).min(smpl.len());
        let slice = &smpl[byte_start..byte_end];
        let sample_len = (slice.len() / 2) as u32;

        new_smpl.extend_from_slice(slice);
        // Pad with 46 zero samples per SF2 spec
        new_smpl.resize(new_smpl.len() + 46 * 2, 0);

        let new_start = cursor;
        let new_end = cursor + sample_len;
        let new_lstart = new_start + old_lstart.saturating_sub(old_start);
        let new_lend = new_start + old_lend.saturating_sub(old_start);
        cursor = new_end + 46;

        let mut new_rec = [0u8; 46];
        new_rec.copy_from_slice(rec);
        new_rec[20..24].copy_from_slice(&new_start.to_le_bytes());
        new_rec[24..28].copy_from_slice(&new_end.to_le_bytes());
        new_rec[28..32].copy_from_slice(&new_lstart.to_le_bytes());
        new_rec[32..36].copy_from_slice(&new_lend.to_le_bytes());
        let old_link = u16::from_le_bytes([rec[42], rec[43]]) as usize;
        let new_link = sample_remap.get(&old_link).copied().unwrap_or(0);
        new_rec[42..44].copy_from_slice(&new_link.to_le_bytes());
        new_shdr.extend_from_slice(&new_rec);
    }
    // Terminal EOS
    new_shdr.extend_from_slice(&fixed_name("EOS"));
    new_shdr.extend_from_slice(&[0u8; 26]);

    // 5. Rebuild inst / ibag / igen
    let mut new_inst = Vec::new();
    let mut new_ibag = Vec::new();
    let mut new_igen = Vec::new();
    for &ii in &kept_insts {
        let mut irec = [0u8; 22];
        irec.copy_from_slice(&inst[ii * 22..(ii + 1) * 22]);
        let new_bag_start = (new_ibag.len() / 4) as u16;
        irec[20..22].copy_from_slice(&new_bag_start.to_le_bytes());
        new_inst.extend_from_slice(&irec);

        let bag_start = u16::from_le_bytes([inst[ii * 22 + 20], inst[ii * 22 + 21]]) as usize;
        let bag_end = u16::from_le_bytes([inst[(ii + 1) * 22 + 20], inst[(ii + 1) * 22 + 21]]) as usize;
        for bi in bag_start..bag_end {
            let new_g_start = (new_igen.len() / 4) as u16;
            new_ibag.extend_from_slice(&new_g_start.to_le_bytes());
            new_ibag.extend_from_slice(&0u16.to_le_bytes());
            let g_start = u16::from_le_bytes([ibag[bi * 4], ibag[bi * 4 + 1]]) as usize;
            let g_end = u16::from_le_bytes([ibag[(bi + 1) * 4], ibag[(bi + 1) * 4 + 1]]) as usize;
            for gi in g_start..g_end {
                let oper = u16::from_le_bytes([igen[gi * 4], igen[gi * 4 + 1]]);
                let mut amt = u16::from_le_bytes([igen[gi * 4 + 2], igen[gi * 4 + 3]]);
                if oper == 53 {
                    amt = *sample_remap.get(&(amt as usize)).unwrap_or(&0);
                }
                new_igen.extend_from_slice(&oper.to_le_bytes());
                new_igen.extend_from_slice(&amt.to_le_bytes());
            }
        }
    }
    new_inst.extend_from_slice(&fixed_name("EOI"));
    new_inst.extend_from_slice(&((new_ibag.len() / 4) as u16).to_le_bytes());
    new_ibag.extend_from_slice(&((new_igen.len() / 4) as u16).to_le_bytes());
    new_ibag.extend_from_slice(&0u16.to_le_bytes());
    new_igen.extend_from_slice(&[0u8; 4]);

    // 6. Rebuild phdr / pbag / pgen
    let mut new_phdr = Vec::new();
    let mut new_pbag = Vec::new();
    let mut new_pgen = Vec::new();
    for &pi in &kept_presets {
        let mut prec = [0u8; 38];
        prec.copy_from_slice(&phdr[pi * 38..(pi + 1) * 38]);
        let new_bag_start = (new_pbag.len() / 4) as u16;
        prec[24..26].copy_from_slice(&new_bag_start.to_le_bytes());
        new_phdr.extend_from_slice(&prec);

        let bag_start = u16::from_le_bytes([phdr[pi * 38 + 24], phdr[pi * 38 + 25]]) as usize;
        let bag_end = u16::from_le_bytes([phdr[(pi + 1) * 38 + 24], phdr[(pi + 1) * 38 + 25]]) as usize;
        for bi in bag_start..bag_end {
            let new_g_start = (new_pgen.len() / 4) as u16;
            new_pbag.extend_from_slice(&new_g_start.to_le_bytes());
            new_pbag.extend_from_slice(&0u16.to_le_bytes());
            let g_start = u16::from_le_bytes([pbag[bi * 4], pbag[bi * 4 + 1]]) as usize;
            let g_end = u16::from_le_bytes([pbag[(bi + 1) * 4], pbag[(bi + 1) * 4 + 1]]) as usize;
            for gi in g_start..g_end {
                let oper = u16::from_le_bytes([pgen[gi * 4], pgen[gi * 4 + 1]]);
                let mut amt = u16::from_le_bytes([pgen[gi * 4 + 2], pgen[gi * 4 + 3]]);
                if oper == 41 {
                    amt = *inst_remap.get(&(amt as usize)).unwrap_or(&0);
                }
                new_pgen.extend_from_slice(&oper.to_le_bytes());
                new_pgen.extend_from_slice(&amt.to_le_bytes());
            }
        }
    }
    new_phdr.extend_from_slice(&fixed_name("EOP"));
    new_phdr.extend_from_slice(&0u16.to_le_bytes());
    new_phdr.extend_from_slice(&0u16.to_le_bytes());
    new_phdr.extend_from_slice(&((new_pbag.len() / 4) as u16).to_le_bytes());
    new_phdr.extend_from_slice(&[0u8; 12]);
    new_pbag.extend_from_slice(&((new_pgen.len() / 4) as u16).to_le_bytes());
    new_pbag.extend_from_slice(&0u16.to_le_bytes());
    new_pgen.extend_from_slice(&[0u8; 4]);

    let mut sdta_body = Vec::new();
    push_chunk(&mut sdta_body, b"smpl", &new_smpl);

    let mut pdta_body = Vec::new();
    push_chunk(&mut pdta_body, b"phdr", &new_phdr);
    push_chunk(&mut pdta_body, b"pbag", &new_pbag);
    push_chunk(&mut pdta_body, b"pmod", pmod);
    push_chunk(&mut pdta_body, b"pgen", &new_pgen);
    push_chunk(&mut pdta_body, b"inst", &new_inst);
    push_chunk(&mut pdta_body, b"ibag", &new_ibag);
    push_chunk(&mut pdta_body, b"imod", imod);
    push_chunk(&mut pdta_body, b"igen", &new_igen);
    push_chunk(&mut pdta_body, b"shdr", &new_shdr);

    let mut sfbk_body = Vec::new();
    sfbk_body.extend_from_slice(b"sfbk");
    if let Some(info) = info_raw {
        push_list(&mut sfbk_body, b"INFO", info);
    }
    push_list(&mut sfbk_body, b"sdta", &sdta_body);
    push_list(&mut sfbk_body, b"pdta", &pdta_body);

    let mut out = Vec::with_capacity(8 + sfbk_body.len());
    push_chunk(&mut out, b"RIFF", &sfbk_body);
    Ok(out)
}
