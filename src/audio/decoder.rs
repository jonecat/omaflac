use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Default)]
pub struct CustomTrackMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration_secs: u64,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub bitrate_kbps: Option<u32>,
    pub has_cover_art: bool,
    pub artwork_data: Option<Vec<u8>>,
}

pub fn is_custom_format(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    matches!(ext.as_str(), "ape" | "dsf" | "dff" | "dsd")
}

pub fn cache_dir() -> PathBuf {
    let base = dirs::cache_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
    let dir = base.join("omaflac").join("decoded");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn cache_key_for_path(path: &Path) -> String {
    let meta = fs::metadata(path).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let raw = format!("{}|{}|{}", path.to_string_lossy(), size, mtime);
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    let hash = hasher.finalize();
    hex::encode(&hash[..16])
}

pub fn playable_pcm_path(path: &Path) -> anyhow::Result<PathBuf> {
    if !is_custom_format(path) {
        return Ok(path.to_path_buf());
    }

    let key = cache_key_for_path(path);
    let cached_wav = cache_dir().join(format!("{}.wav", key));

    if cached_wav.exists() {
        if let Ok(meta) = fs::metadata(&cached_wav) {
            if meta.len() > 44 {
                return Ok(cached_wav);
            }
        }
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();

    let temp_wav = cache_dir().join(format!("{}.tmp.wav", key));
    let _ = fs::remove_file(&temp_wav);

    // First attempt native pure-Rust DSD decimation for DSF and DFF
    if ext == "dsf" {
        if decode_dsf_to_wav(path, &temp_wav).is_ok() {
            let _ = fs::remove_file(&cached_wav);
            if fs::rename(&temp_wav, &cached_wav).is_ok() {
                return Ok(cached_wav);
            }
        }
    } else if ext == "dff" || ext == "dsd" {
        if decode_dff_to_wav(path, &temp_wav).is_ok() {
            let _ = fs::remove_file(&cached_wav);
            if fs::rename(&temp_wav, &cached_wav).is_ok() {
                return Ok(cached_wav);
            }
        }
    }

    // High fidelity FFmpeg decoder fallback (lossless 24-bit PCM)
    let status = if ext == "dsf" || ext == "dff" || ext == "dsd" {
        Command::new("ffmpeg")
            .arg("-y")
            .arg("-v")
            .arg("error")
            .arg("-i")
            .arg(path)
            .arg("-af")
            .arg("lowpass=f=40000")
            .arg("-ar")
            .arg("88200")
            .arg("-c:a")
            .arg("pcm_s24le")
            .arg(&temp_wav)
            .status()
    } else {
        // Monkey's Audio (.ape) lossless decode
        Command::new("ffmpeg")
            .arg("-y")
            .arg("-v")
            .arg("error")
            .arg("-i")
            .arg(path)
            .arg("-vn")
            .arg("-c:a")
            .arg("pcm_s24le")
            .arg(&temp_wav)
            .status()
    };

    if let Ok(s) = status {
        if s.success() && temp_wav.exists() {
            let _ = fs::remove_file(&cached_wav);
            fs::rename(&temp_wav, &cached_wav)?;
            return Ok(cached_wav);
        }
    }

    let _ = fs::remove_file(&temp_wav);
    anyhow::bail!("Failed to decode custom audio format: {}", path.display())
}

// ----------------------------------------------------------------------------
// Pure Rust 1-bit DSD to 16-bit / 88.2 kHz Stereo PCM Decimator
// ----------------------------------------------------------------------------

fn write_wav_header<W: Write>(
    writer: &mut W,
    sample_rate: u32,
    channels: u16,
    bits_per_sample: u16,
    data_byte_size: u32,
) -> std::io::Result<()> {
    let byte_rate = sample_rate * (channels as u32) * (bits_per_sample as u32 / 8);
    let block_align = channels * (bits_per_sample / 8);
    let file_size = 36 + data_byte_size;

    writer.write_all(b"RIFF")?;
    writer.write_all(&file_size.to_le_bytes())?;
    writer.write_all(b"WAVE")?;

    writer.write_all(b"fmt ")?;
    writer.write_all(&16u32.to_le_bytes())?; // Subchunk1Size
    writer.write_all(&1u16.to_le_bytes())?; // AudioFormat = 1 (PCM)
    writer.write_all(&channels.to_le_bytes())?;
    writer.write_all(&sample_rate.to_le_bytes())?;
    writer.write_all(&byte_rate.to_le_bytes())?;
    writer.write_all(&block_align.to_le_bytes())?;
    writer.write_all(&bits_per_sample.to_le_bytes())?;

    writer.write_all(b"data")?;
    writer.write_all(&data_byte_size.to_le_bytes())?;
    Ok(())
}

fn decode_dsf_to_wav(source: &Path, destination: &Path) -> anyhow::Result<()> {
    let mut file = File::open(source)?;
    let mut header = [0u8; 92];
    file.read_exact(&mut header)?;

    if &header[0..4] != b"DSD " || &header[28..32] != b"fmt " || &header[80..84] != b"data" {
        anyhow::bail!("Invalid DSF header signature");
    }

    let channels = u32::from_le_bytes(header[52..56].try_into()?) as usize;
    let dsd_sample_rate = u32::from_le_bytes(header[56..60].try_into()?);
    let bits_per_sample = u32::from_le_bytes(header[60..64].try_into()?);
    let total_dsd_samples = u64::from_le_bytes(header[64..72].try_into()?);
    let block_size_per_channel = u32::from_le_bytes(header[72..76].try_into()?) as usize;
    let data_chunk_size = u64::from_le_bytes(header[84..92].try_into()?).saturating_sub(12);

    if channels < 1 || channels > 2 || block_size_per_channel == 0 || dsd_sample_rate < 2_822_400 {
        anyhow::bail!("Unsupported DSF channel or rate configuration");
    }

    let lsb_first = bits_per_sample == 1;
    let bytes_per_sample_ratio = (dsd_sample_rate / (88200 * 8)).max(4) as usize;
    let target_sample_rate = dsd_sample_rate / (bytes_per_sample_ratio as u32 * 8);
    let total_pcm_samples_per_channel =
        (total_dsd_samples / (bytes_per_sample_ratio as u64 * 8)) as usize;

    let mut byte_table = [0.0f32; 256];
    for (b, val) in byte_table.iter_mut().enumerate() {
        let mut sum = 0.0f32;
        for bit in 0..8 {
            let is_one = if lsb_first {
                ((b >> bit) & 1) != 0
            } else {
                ((b >> (7 - bit)) & 1) != 0
            };
            sum += if is_one { 1.0 } else { -1.0 };
        }
        *val = sum / 8.0;
    }

    let mut out_file = File::create(destination)?;
    let wav_data_bytes = (total_pcm_samples_per_channel * channels * 2) as u32;
    write_wav_header(
        &mut out_file,
        target_sample_rate,
        channels as u16,
        16,
        wav_data_bytes,
    )?;

    let frame_group_size = block_size_per_channel * channels;
    let mut bytes_remaining = data_chunk_size;
    let mut pcm_frames_written = 0;
    let mut lp1 = vec![0.0f32; channels];
    let mut lp2 = vec![0.0f32; channels];
    let alpha = 0.42f32;
    let mut block_data = vec![0u8; frame_group_size];

    while bytes_remaining >= frame_group_size as u64
        && pcm_frames_written < total_pcm_samples_per_channel
    {
        if file.read_exact(&mut block_data).is_err() {
            break;
        }
        bytes_remaining -= frame_group_size as u64;

        let pcm_samples_in_block = block_size_per_channel / bytes_per_sample_ratio;
        let count_to_write =
            pcm_samples_in_block.min(total_pcm_samples_per_channel - pcm_frames_written);
        let mut out_buffer = vec![0i16; count_to_write * channels];

        for s in 0..count_to_write {
            for ch in 0..channels {
                let base_idx = ch * block_size_per_channel + s * bytes_per_sample_ratio;
                let mut acc = 0.0f32;
                for k in 0..bytes_per_sample_ratio {
                    acc += byte_table[block_data[base_idx + k] as usize];
                }
                let avg = acc / (bytes_per_sample_ratio as f32);
                lp1[ch] += alpha * (avg - lp1[ch]);
                lp2[ch] += alpha * (lp1[ch] - lp2[ch]);
                let clamped = (lp2[ch] * 1.35).clamp(-1.0, 1.0);
                out_buffer[s * channels + ch] = (clamped * 32767.0) as i16;
            }
        }

        for sample in out_buffer {
            out_file.write_all(&sample.to_le_bytes())?;
        }
        pcm_frames_written += count_to_write;
    }

    Ok(())
}

fn decode_dff_to_wav(source: &Path, destination: &Path) -> anyhow::Result<()> {
    let mut file = File::open(source)?;
    let mut header = [0u8; 16];
    file.read_exact(&mut header)?;

    if &header[0..4] != b"FRM8" || &header[12..16] != b"DSD " {
        anyhow::bail!("Invalid DSDIFF header");
    }

    let file_size = u64::from_be_bytes(header[4..12].try_into()?) + 12;
    let mut offset = 16u64;
    let mut dsd_sample_rate = 2_822_400u32;
    let mut channels = 2usize;
    let mut dsd_data_offset = 0u64;
    let mut dsd_data_bytes = 0u64;

    while offset + 12 <= file_size {
        file.seek(SeekFrom::Start(offset))?;
        let mut chunk_header = [0u8; 12];
        if file.read_exact(&mut chunk_header).is_err() {
            break;
        }
        let chunk_id = &chunk_header[0..4];
        let chunk_size = u64::from_be_bytes(chunk_header[4..12].try_into()?);

        if chunk_id == b"PROP" {
            let mut prop_data = vec![0u8; (chunk_size as usize).min(4096)];
            if file.read_exact(&mut prop_data).is_ok() && prop_data.len() >= 4 {
                let mut p_off = 4usize;
                while p_off + 12 <= prop_data.len() {
                    let sub_id = &prop_data[p_off..p_off + 4];
                    let sub_size =
                        u64::from_be_bytes(prop_data[p_off + 4..p_off + 12].try_into()?) as usize;
                    let sub_start = p_off + 12;
                    if sub_id == b"FS  " && sub_start + 4 <= prop_data.len() {
                        dsd_sample_rate =
                            u32::from_be_bytes(prop_data[sub_start..sub_start + 4].try_into()?);
                    } else if sub_id == b"CHNL" && sub_start + 2 <= prop_data.len() {
                        channels =
                            u16::from_be_bytes(prop_data[sub_start..sub_start + 2].try_into()?)
                                as usize;
                    }
                    p_off = sub_start + sub_size + (sub_size % 2);
                }
            }
        } else if chunk_id == b"DSD " {
            dsd_data_offset = offset + 12;
            dsd_data_bytes = chunk_size;
            break;
        }

        offset += 12 + chunk_size + (chunk_size % 2);
    }

    if dsd_data_offset == 0 || dsd_data_bytes == 0 || channels < 1 || channels > 2 {
        anyhow::bail!("Invalid DSD data offset in DFF file");
    }

    let mut byte_table = [0.0f32; 256];
    for (b, val) in byte_table.iter_mut().enumerate() {
        let mut sum = 0.0f32;
        for bit in 0..8 {
            let is_one = ((b >> (7 - bit)) & 1) != 0;
            sum += if is_one { 1.0 } else { -1.0 };
        }
        *val = sum / 8.0;
    }

    let bytes_per_sample_ratio = (dsd_sample_rate / (88200 * 8)).max(4) as usize;
    let target_sample_rate = dsd_sample_rate / (bytes_per_sample_ratio as u32 * 8);
    let total_pcm_samples_per_channel =
        (dsd_data_bytes / (channels as u64 * bytes_per_sample_ratio as u64)) as usize;

    let mut out_file = File::create(destination)?;
    let wav_data_bytes = (total_pcm_samples_per_channel * channels * 2) as u32;
    write_wav_header(
        &mut out_file,
        target_sample_rate,
        channels as u16,
        16,
        wav_data_bytes,
    )?;

    file.seek(SeekFrom::Start(dsd_data_offset))?;
    let chunk_frames = 4096;
    let chunk_byte_size = chunk_frames * bytes_per_sample_ratio * channels;
    let mut remaining_samples = total_pcm_samples_per_channel;
    let mut lp1 = vec![0.0f32; channels];
    let mut lp2 = vec![0.0f32; channels];
    let alpha = 0.42f32;
    let mut raw_data = vec![0u8; chunk_byte_size];

    while remaining_samples > 0 {
        let frames_this_pass = chunk_frames.min(remaining_samples);
        let bytes_to_read = frames_this_pass * bytes_per_sample_ratio * channels;
        if file.read_exact(&mut raw_data[..bytes_to_read]).is_err() {
            break;
        }

        let mut out_buffer = vec![0i16; frames_this_pass * channels];
        for s in 0..frames_this_pass {
            for ch in 0..channels {
                let mut acc = 0.0f32;
                for k in 0..bytes_per_sample_ratio {
                    let idx = (s * bytes_per_sample_ratio + k) * channels + ch;
                    acc += byte_table[raw_data[idx] as usize];
                }
                let avg = acc / (bytes_per_sample_ratio as f32);
                lp1[ch] += alpha * (avg - lp1[ch]);
                lp2[ch] += alpha * (lp1[ch] - lp2[ch]);
                let clamped = (lp2[ch] * 1.35).clamp(-1.0, 1.0);
                out_buffer[s * channels + ch] = (clamped * 32767.0) as i16;
            }
        }

        for sample in out_buffer {
            out_file.write_all(&sample.to_le_bytes())?;
        }
        remaining_samples -= frames_this_pass;
    }

    Ok(())
}

// ----------------------------------------------------------------------------
// Technical Metadata Extractors for DSF, DFF, and APE
// ----------------------------------------------------------------------------

pub fn read_custom_metadata(path: &Path) -> Option<CustomTrackMetadata> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "dsf" => parse_dsf_header(path),
        "dff" | "dsd" => parse_dff_header(path),
        "ape" => parse_ape_header(path),
        _ => None,
    }
}

fn parse_dsf_header(path: &Path) -> Option<CustomTrackMetadata> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 80];
    file.read_exact(&mut header).ok()?;

    if &header[0..4] != b"DSD " || &header[28..32] != b"fmt " {
        return None;
    }

    let total_file_size = u64::from_le_bytes(header[12..20].try_into().ok()?);
    let sample_rate = u32::from_le_bytes(header[56..60].try_into().ok()?);
    let sample_count = u64::from_le_bytes(header[64..72].try_into().ok()?);

    let mut meta = CustomTrackMetadata {
        sample_rate: Some(sample_rate),
        bit_depth: Some(1),
        ..Default::default()
    };

    if sample_rate > 0 && sample_count > 0 {
        meta.duration_secs = sample_count / (sample_rate as u64);
        if meta.duration_secs > 0 {
            meta.bitrate_kbps =
                Some(((total_file_size * 8) / meta.duration_secs / 1000) as u32);
        }
    }

    Some(meta)
}

fn parse_dff_header(path: &Path) -> Option<CustomTrackMetadata> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 16];
    file.read_exact(&mut header).ok()?;

    if &header[0..4] != b"FRM8" || &header[12..16] != b"DSD " {
        return None;
    }

    let file_size = u64::from_be_bytes(header[4..12].try_into().ok()?);
    let mut offset = 16u64;
    let mut sample_rate = 2_822_400u32;
    let mut channels = 2u16;
    let mut dsd_data_bytes = 0u64;

    while offset + 12 <= file_size {
        if file.seek(SeekFrom::Start(offset)).is_err() {
            break;
        }
        let mut chunk_header = [0u8; 12];
        if file.read_exact(&mut chunk_header).is_err() {
            break;
        }
        let chunk_id = &chunk_header[0..4];
        let chunk_size = u64::from_be_bytes(chunk_header[4..12].try_into().ok()?);

        if chunk_id == b"PROP" {
            let mut prop_data = vec![0u8; (chunk_size as usize).min(4096)];
            if file.read_exact(&mut prop_data).is_ok() && prop_data.len() >= 4 {
                let mut p_off = 4usize;
                while p_off + 12 <= prop_data.len() {
                    let sub_id = &prop_data[p_off..p_off + 4];
                    let sub_size =
                        u64::from_be_bytes(prop_data[p_off + 4..p_off + 12].try_into().ok()?)
                            as usize;
                    let sub_start = p_off + 12;
                    if sub_id == b"FS  " && sub_start + 4 <= prop_data.len() {
                        sample_rate =
                            u32::from_be_bytes(prop_data[sub_start..sub_start + 4].try_into().ok()?);
                    } else if sub_id == b"CHNL" && sub_start + 2 <= prop_data.len() {
                        channels =
                            u16::from_be_bytes(prop_data[sub_start..sub_start + 2].try_into().ok()?);
                    }
                    p_off = sub_start + sub_size + (sub_size % 2);
                }
            }
        } else if chunk_id == b"DSD " {
            dsd_data_bytes = chunk_size;
            break;
        }

        offset += 12 + chunk_size + (chunk_size % 2);
    }

    let mut meta = CustomTrackMetadata {
        sample_rate: Some(sample_rate),
        bit_depth: Some(1),
        ..Default::default()
    };

    if sample_rate > 0 && channels > 0 && dsd_data_bytes > 0 {
        let total_samples = (dsd_data_bytes * 8) / (channels as u64);
        meta.duration_secs = total_samples / (sample_rate as u64);
        if meta.duration_secs > 0 {
            meta.bitrate_kbps = Some(((file_size * 8) / meta.duration_secs / 1000) as u32);
        }
    }

    Some(meta)
}

fn parse_ape_header(path: &Path) -> Option<CustomTrackMetadata> {
    let mut file = File::open(path).ok()?;
    let mut head = [0u8; 76];
    if file.read_exact(&mut head).is_err() {
        return None;
    }

    if &head[0..4] != b"MAC " {
        return None;
    }

    let version = u16::from_le_bytes(head[4..6].try_into().ok()?);
    let mut meta = CustomTrackMetadata::default();

    if version >= 3980 {
        let desc_bytes = u32::from_le_bytes(head[8..12].try_into().ok()?) as usize;
        let hdr_offset = 52.max(desc_bytes);
        if hdr_offset + 24 <= head.len() {
            let blocks_per_frame =
                u32::from_le_bytes(head[hdr_offset + 4..hdr_offset + 8].try_into().ok()?) as u64;
            let final_frame_blocks =
                u32::from_le_bytes(head[hdr_offset + 8..hdr_offset + 12].try_into().ok()?) as u64;
            let total_frames =
                u32::from_le_bytes(head[hdr_offset + 12..hdr_offset + 16].try_into().ok()?) as u64;
            let bits_per_sample =
                u16::from_le_bytes(head[hdr_offset + 16..hdr_offset + 18].try_into().ok()?);
            let sample_rate =
                u32::from_le_bytes(head[hdr_offset + 20..hdr_offset + 24].try_into().ok()?);

            meta.bit_depth = Some(bits_per_sample as u8);
            meta.sample_rate = Some(sample_rate);
            if total_frames > 0 && sample_rate > 0 {
                let total_blocks =
                    (total_frames.saturating_sub(1)) * blocks_per_frame + final_frame_blocks;
                meta.duration_secs = total_blocks / (sample_rate as u64);
            }
        }
    }

    Some(meta)
}
