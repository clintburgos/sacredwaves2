//! Lossless and compressed audio decoding, multichannel downmixing, and multi-bit-depth WAV encoding.

use std::f64::consts::FRAC_1_SQRT_2;
use std::fs::{self, File};
use std::io::{BufReader, Cursor, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::types::{AudioBuffer, ExportBitDepth, SculptError};

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempFileGuard {
    path: PathBuf,
}

impl TempFileGuard {
    fn new(ext: &str) -> Self {
        let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let clean_ext = ext
            .trim_start_matches('.')
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>();
        let suffix = if clean_ext.is_empty() {
            "tmp".to_string()
        } else {
            clean_ext
        };
        let filename = format!("sacredwaves_dec_{pid}_{seq}.{suffix}");
        Self {
            path: std::env::temp_dir().join(filename),
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Loads and decodes audio from a filesystem path or virtual `demo:` URI into normalized planar `f64` channels.
pub fn load_audio<P: AsRef<Path>>(path: P) -> Result<AudioBuffer, SculptError> {
    let path = path.as_ref();
    if let Some(s) = path.to_str() {
        if crate::demo_fixtures::is_demo_uri(s) {
            return crate::demo_fixtures::load_demo_corner(s);
        }
    }
    if path.is_dir() {
        return Err(SculptError::InvalidAudio(format!(
            "'{}' is a directory, not an audio file (pass an audio file like .wav/.flac/.mp3/.m4a, or use sculpt/stems with --out-dir for folder batch processing)",
            path.display()
        )));
    }
    let hint_ext = path.extension().and_then(|e| e.to_str());

    if is_wav_hint(hint_ext) {
        let file = File::open(path).map_err(|e| SculptError::Io(e.to_string()))?;
        if let Ok(buf) = decode_wav_reader(BufReader::new(file)) {
            return normalize_audio_buffer(buf);
        }
    }

    let file = File::open(path).map_err(|e| SculptError::Io(e.to_string()))?;
    if file.metadata().map(|m| m.len() == 0).unwrap_or(false) {
        return Err(SculptError::InvalidAudio(
            "audio file is empty (0 bytes)".to_string(),
        ));
    }
    match decode_with_symphonia(Box::new(file), hint_ext) {
        Ok(buf) => Ok(buf),
        Err(symphonia_err) => {
            if let Ok(bytes) = fs::read(path) {
                if let Ok(buf) = decode_audio_bytes_native(&bytes, hint_ext) {
                    return Ok(buf);
                }
            }
            if should_try_external_decoder(hint_ext) {
                decode_via_external_tool(path, symphonia_err)
            } else {
                Err(symphonia_err)
            }
        }
    }
}

/// Decodes an in-memory audio byte slice purely in Rust without invoking external decoders.
pub fn decode_audio_bytes_native(
    bytes: &[u8],
    hint_ext: Option<&str>,
) -> Result<AudioBuffer, SculptError> {
    if bytes.is_empty() {
        return Err(SculptError::InvalidAudio(
            "audio byte slice is empty".to_string(),
        ));
    }

    let looks_like_wav = is_wav_hint(hint_ext)
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE");

    if looks_like_wav {
        if let Ok(buf) = decode_wav_reader(Cursor::new(bytes)) {
            return normalize_audio_buffer(buf);
        }
    }

    if let Some(adts_buf) = normalize_adts_frames(bytes) {
        return decode_adts_frames(adts_buf);
    }

    match decode_with_symphonia(Box::new(Cursor::new(bytes.to_vec())), hint_ext) {
        Ok(buf) => Ok(buf),
        Err(symphonia_err) => {
            if is_aac_hint(hint_ext) {
                if let Some(adts_buf) = find_and_normalize_adts_frames(bytes) {
                    if let Ok(buf) = decode_adts_frames(adts_buf) {
                        return Ok(buf);
                    }
                }
            }
            Err(symphonia_err)
        }
    }
}

/// Decodes an in-memory audio byte slice using an optional format extension hint (e.g. `"wav"`, `"m4a"`, `"flac"`).
pub fn load_audio_bytes(bytes: &[u8], hint_ext: Option<&str>) -> Result<AudioBuffer, SculptError> {
    if bytes.is_empty() {
        return Err(SculptError::InvalidAudio(
            "audio byte slice is empty".to_string(),
        ));
    }

    let looks_like_wav = is_wav_hint(hint_ext)
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE");

    match decode_audio_bytes_native(bytes, hint_ext) {
        Ok(buf) => Ok(buf),
        Err(symphonia_err) if !looks_like_wav && should_try_external_decoder(hint_ext) => {
            let ext = infer_temp_ext(bytes, hint_ext);
            let tmp_in = TempFileGuard::new(ext);
            fs::write(tmp_in.path(), bytes).map_err(|e| SculptError::Io(e.to_string()))?;
            decode_via_external_tool(tmp_in.path(), symphonia_err)
        }
        Err(err) => Err(err),
    }
}

/// Encodes `audio` at the requested `depth` and writes a WAV file to `path` (creating parent directories if needed).
pub fn save_wav<P: AsRef<Path>>(
    path: P,
    audio: &AudioBuffer,
    depth: ExportBitDepth,
) -> Result<(), SculptError> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| SculptError::Io(e.to_string()))?;
        }
    }

    let bytes = encode_wav_bytes(audio, depth)?;
    fs::write(path, bytes).map_err(|e| SculptError::Io(e.to_string()))
}

/// Encodes `audio` into an in-memory WAV byte buffer at 16-bit PCM, 24-bit PCM, or 32-bit float resolution.
pub fn encode_wav_bytes(
    audio: &AudioBuffer,
    depth: ExportBitDepth,
) -> Result<Vec<u8>, SculptError> {
    validate_export_audio(audio)?;

    let num_channels = audio.channels.len() as u16;
    let num_frames = audio.channels[0].len();

    let spec = match depth {
        ExportBitDepth::Pcm16 => WavSpec {
            channels: num_channels,
            sample_rate: audio.sample_rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        },
        ExportBitDepth::Pcm24 => WavSpec {
            channels: num_channels,
            sample_rate: audio.sample_rate,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        },
        ExportBitDepth::Float32 => WavSpec {
            channels: num_channels,
            sample_rate: audio.sample_rate,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        },
    };

    let mut buffer = Vec::new();
    {
        let cursor = Cursor::new(&mut buffer);
        let mut writer =
            WavWriter::new(cursor, spec).map_err(|e| SculptError::Io(e.to_string()))?;

        let mut ch_iters: Vec<_> = audio.channels.iter().map(|ch| ch.iter().copied()).collect();
        match depth {
            ExportBitDepth::Pcm16 => {
                for _ in 0..num_frames {
                    for it in &mut ch_iters {
                        let s = sanitize_sample(it.next().unwrap_or(0.0)).clamp(-1.0, 1.0);
                        let q = (s * 32_767.0).round() as i16;
                        writer
                            .write_sample(q)
                            .map_err(|e| SculptError::Io(e.to_string()))?;
                    }
                }
            }
            ExportBitDepth::Pcm24 => {
                for _ in 0..num_frames {
                    for it in &mut ch_iters {
                        let s = sanitize_sample(it.next().unwrap_or(0.0)).clamp(-1.0, 1.0);
                        let q = (s * 8_388_607.0).round() as i32;
                        writer
                            .write_sample(q)
                            .map_err(|e| SculptError::Io(e.to_string()))?;
                    }
                }
            }
            ExportBitDepth::Float32 => {
                for _ in 0..num_frames {
                    for it in &mut ch_iters {
                        let raw = sanitize_sample(it.next().unwrap_or(0.0));
                        let s = raw as f32;
                        let finite = if s.is_finite() {
                            s
                        } else if raw.is_sign_negative() {
                            -f32::MAX
                        } else {
                            f32::MAX
                        };
                        writer
                            .write_sample(finite)
                            .map_err(|e| SculptError::Io(e.to_string()))?;
                    }
                }
            }
        }

        writer
            .finalize()
            .map_err(|e| SculptError::Io(e.to_string()))?;
    }

    Ok(buffer)
}

/// Gain-staging statistics measured after bit-depth quantization and clamping.
#[derive(Clone, Debug, PartialEq)]
pub struct QuantizedStats {
    /// Post-quantization overall peak amplitude in dBFS (`-300.0` floor when silent).
    pub peak_dbfs: f64,
    /// Post-quantization overall RMS amplitude in dBFS (`-300.0` floor when silent).
    pub rms_dbfs: f64,
    /// Post-quantization crest factor (`peak_dbfs - rms_dbfs`, `0.0` when silent).
    pub crest_factor_db: f64,
    /// Per-channel post-quantization peak levels in dBFS.
    pub channel_peaks_dbfs: Vec<f64>,
    /// Per-channel post-quantization RMS levels in dBFS.
    pub channel_rms_dbfs: Vec<f64>,
    /// Count of sample values hard-clipped at `[-1.0, 1.0]` during 16/24-bit integer PCM encoding (`0` for Float32).
    pub clipped_samples: usize,
}

#[inline]
fn amp_to_dbfs(amp: f64) -> f64 {
    if !amp.is_finite() || amp <= 1e-15 {
        -300.0
    } else {
        (20.0 * amp.log10()).max(-300.0)
    }
}

/// Measures exact post-quantization Peak, RMS, crest, per-channel levels, and clipped-sample count for `depth`.
pub fn measure_quantized_wav_stats(audio: &AudioBuffer, depth: ExportBitDepth) -> QuantizedStats {
    let mut global_peak = 0.0_f64;
    let mut global_sum_sq = 0.0_f64;
    let mut global_count = 0usize;
    let mut clipped_samples = 0usize;
    let mut channel_peaks_dbfs = Vec::with_capacity(audio.channels.len());
    let mut channel_rms_dbfs = Vec::with_capacity(audio.channels.len());

    for ch in &audio.channels {
        let mut ch_peak = 0.0_f64;
        let mut ch_sum_sq = 0.0_f64;
        for &raw_in in ch {
            let raw = sanitize_sample(raw_in);
            let q = match depth {
                ExportBitDepth::Pcm16 => {
                    if raw.abs() > 1.0 {
                        clipped_samples += 1;
                    }
                    (raw.clamp(-1.0, 1.0) * 32_767.0).round() / 32_767.0
                }
                ExportBitDepth::Pcm24 => {
                    if raw.abs() > 1.0 {
                        clipped_samples += 1;
                    }
                    (raw.clamp(-1.0, 1.0) * 8_388_607.0).round() / 8_388_607.0
                }
                ExportBitDepth::Float32 => {
                    let s = raw as f32;
                    if s.is_finite() {
                        s as f64
                    } else if raw.is_sign_negative() {
                        -(f32::MAX as f64)
                    } else {
                        f32::MAX as f64
                    }
                }
            };
            ch_peak = ch_peak.max(q.abs());
            ch_sum_sq += q * q;
        }
        let ch_rms = if ch.is_empty() {
            0.0
        } else {
            (ch_sum_sq / ch.len() as f64).sqrt()
        };
        channel_peaks_dbfs.push(amp_to_dbfs(ch_peak));
        channel_rms_dbfs.push(amp_to_dbfs(ch_rms));
        global_peak = global_peak.max(ch_peak);
        global_sum_sq += ch_sum_sq;
        global_count += ch.len();
    }

    let global_rms = if global_count == 0 {
        0.0
    } else {
        (global_sum_sq / global_count as f64).sqrt()
    };
    let peak_dbfs = amp_to_dbfs(global_peak);
    let rms_dbfs = amp_to_dbfs(global_rms);
    let crest_factor_db = if global_rms > 1e-15 && global_peak > 1e-15 {
        peak_dbfs - rms_dbfs
    } else {
        0.0
    };

    QuantizedStats {
        peak_dbfs,
        rms_dbfs,
        crest_factor_db,
        channel_peaks_dbfs,
        channel_rms_dbfs,
        clipped_samples,
    }
}

/// Trims `audio` to at most `max_seconds` seconds when finite (`None` leaves the buffer unchanged).
pub fn trim_audio_seconds(audio: &AudioBuffer, max_seconds: Option<f64>) -> AudioBuffer {
    let Some(seconds) = max_seconds else {
        return audio.clone();
    };
    if !seconds.is_finite() {
        return audio.clone();
    }
    let max_samples = if seconds <= 0.0 {
        0
    } else {
        (seconds * audio.sample_rate as f64).round() as usize
    };
    let channels = audio
        .channels
        .iter()
        .map(|ch| {
            let take = ch.len().min(max_samples);
            ch[..take].to_vec()
        })
        .collect();
    AudioBuffer {
        sample_rate: audio.sample_rate,
        channels,
    }
}

fn is_wav_hint(hint_ext: Option<&str>) -> bool {
    hint_ext
        .map(|ext| ext.trim_start_matches('.').eq_ignore_ascii_case("wav"))
        .unwrap_or(false)
}

fn is_aac_hint(hint_ext: Option<&str>) -> bool {
    hint_ext
        .map(|ext| ext.trim_start_matches('.').eq_ignore_ascii_case("aac"))
        .unwrap_or(false)
}

fn should_try_external_decoder(hint_ext: Option<&str>) -> bool {
    match hint_ext.map(|e| e.trim_start_matches('.').to_ascii_lowercase()) {
        None => true,
        Some(ext) if ext.is_empty() => true,
        Some(ext) => matches!(
            ext.as_str(),
            "m4a" | "aac" | "mp4" | "mov" | "caf" | "aif" | "aiff" | "mp3" | "ogg" | "opus"
        ),
    }
}

fn infer_temp_ext<'a>(bytes: &[u8], hint_ext: Option<&'a str>) -> &'a str {
    if let Some(ext) = hint_ext {
        let trimmed = ext.trim_start_matches('.');
        if !trimmed.is_empty() {
            return trimmed;
        }
    }
    if bytes.len() >= 8 && &bytes[4..8] == b"ftyp" {
        "m4a"
    } else {
        "bin"
    }
}

fn load_wav_file(path: &Path) -> Result<AudioBuffer, SculptError> {
    let file = File::open(path).map_err(|e| SculptError::Io(e.to_string()))?;
    if let Ok(buf) = decode_wav_reader(BufReader::new(file)) {
        return normalize_audio_buffer(buf);
    }
    let file = File::open(path).map_err(|e| SculptError::Io(e.to_string()))?;
    decode_with_symphonia(Box::new(file), Some("wav"))
}

fn format_external_decode_error(
    base_reason: &str,
    ffmpeg_ran: bool,
    ffmpeg_no_audio: bool,
) -> String {
    let has_ext_list = base_reason.contains(".wav") && base_reason.contains(".opus");
    let ext_hint = if has_ext_list {
        ""
    } else {
        " (.wav, .m4a, .mp4, .flac, .aif, .aiff, .mp3, .caf, .aac, .ogg, .opus)"
    };
    if ffmpeg_no_audio
        || (ffmpeg_ran
            && base_reason
                .to_ascii_lowercase()
                .contains("no supported audio track"))
    {
        format!(
            "{base_reason}; external fallback (afconvert/ffmpeg) confirmed container has no audio stream (video-only or empty container){ext_hint}"
        )
    } else if ffmpeg_ran {
        format!(
            "{base_reason}; external fallback (afconvert/ffmpeg) failed — verify the file is valid audio{ext_hint}"
        )
    } else {
        format!(
            "{base_reason}; external fallback (afconvert/ffmpeg) failed — verify the file is valid audio{ext_hint} or install ffmpeg"
        )
    }
}

fn decode_via_external_tool(
    input_path: &Path,
    original_err: SculptError,
) -> Result<AudioBuffer, SculptError> {
    let tmp_wav = TempFileGuard::new("wav");

    if let Ok(output) = Command::new("/usr/bin/afconvert")
        .args(["-f", "WAVE", "-d", "LEI24"])
        .arg(input_path)
        .arg(tmp_wav.path())
        .output()
    {
        if output.status.success() && tmp_wav.path().exists() {
            if let Ok(buf) = load_wav_file(tmp_wav.path()) {
                return Ok(buf);
            }
        }
    }

    let mut ffmpeg_ran = false;
    let mut ffmpeg_no_audio = false;
    if let Ok(output) = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(input_path)
        .args(["-f", "wav"])
        .arg(tmp_wav.path())
        .output()
    {
        ffmpeg_ran = true;
        let stderr_lower = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        if stderr_lower.contains("does not contain any stream")
            || stderr_lower.contains("matches no streams")
            || stderr_lower.contains("output file is empty")
        {
            ffmpeg_no_audio = true;
        }
        if output.status.success() && tmp_wav.path().exists() {
            return load_wav_file(tmp_wav.path());
        }
    }

    let base_reason = match original_err {
        SculptError::Decode(msg) => msg,
        other => other.to_string(),
    };
    Err(SculptError::Decode(format_external_decode_error(
        &base_reason,
        ffmpeg_ran,
        ffmpeg_no_audio,
    )))
}

fn sanitize_sample(x: f64) -> f64 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

fn validate_export_audio(audio: &AudioBuffer) -> Result<(), SculptError> {
    if audio.sample_rate == 0 {
        return Err(SculptError::InvalidAudio(
            "sample_rate must be non-zero".to_string(),
        ));
    }
    if audio.channels.is_empty() {
        return Err(SculptError::InvalidAudio(
            "cannot export audio with 0 channels".to_string(),
        ));
    }
    if audio.channels.len() > usize::from(u16::MAX) {
        return Err(SculptError::InvalidAudio(
            "channel count exceeds WAV limit".to_string(),
        ));
    }
    let expected_len = audio.channels[0].len();
    if audio.channels.iter().any(|ch| ch.len() != expected_len) {
        return Err(SculptError::InvalidAudio(
            "all channels must have equal sample counts".to_string(),
        ));
    }
    Ok(())
}

fn decode_wav_reader<R: Read>(reader: R) -> Result<AudioBuffer, SculptError> {
    let wav = WavReader::new(reader).map_err(|e| SculptError::Decode(e.to_string()))?;
    let spec = wav.spec();
    let num_channels = spec.channels as usize;
    if spec.sample_rate == 0 || num_channels == 0 {
        return Err(SculptError::InvalidAudio(
            "WAV header reports invalid sample rate or channel count".to_string(),
        ));
    }

    let mut channels = vec![Vec::new(); num_channels];
    match (spec.sample_format, spec.bits_per_sample) {
        (SampleFormat::Int, 16) => {
            let inv = 1.0 / 32_767.0;
            for (idx, sample) in wav.into_samples::<i16>().enumerate() {
                let s = sample.map_err(|e| SculptError::Decode(e.to_string()))?;
                channels[idx % num_channels].push(((s as f64) * inv).clamp(-1.0, 1.0));
            }
        }
        (SampleFormat::Int, 1..=15) => {
            let scale = 1.0 / ((1_i64 << (spec.bits_per_sample.saturating_sub(1))) as f64);
            for (idx, sample) in wav.into_samples::<i16>().enumerate() {
                let s = sample.map_err(|e| SculptError::Decode(e.to_string()))?;
                channels[idx % num_channels].push(((s as f64) * scale).clamp(-1.0, 1.0));
            }
        }
        (SampleFormat::Int, 24) => {
            let inv = 1.0 / 8_388_607.0;
            for (idx, sample) in wav.into_samples::<i32>().enumerate() {
                let s = sample.map_err(|e| SculptError::Decode(e.to_string()))?;
                channels[idx % num_channels].push(((s as f64) * inv).clamp(-1.0, 1.0));
            }
        }
        (SampleFormat::Int, 17..=23 | 25..=32) => {
            let scale = 1.0 / ((1_i64 << (spec.bits_per_sample.saturating_sub(1))) as f64);
            for (idx, sample) in wav.into_samples::<i32>().enumerate() {
                let s = sample.map_err(|e| SculptError::Decode(e.to_string()))?;
                channels[idx % num_channels].push((s as f64) * scale);
            }
        }
        (SampleFormat::Float, 32) => {
            for (idx, sample) in wav.into_samples::<f32>().enumerate() {
                let s = sample.map_err(|e| SculptError::Decode(e.to_string()))?;
                channels[idx % num_channels].push(sanitize_sample(s as f64));
            }
        }
        (fmt, bits) => {
            return Err(SculptError::Decode(format!(
                "unsupported WAV format: {fmt:?} {bits}-bit"
            )));
        }
    }

    Ok(AudioBuffer {
        sample_rate: spec.sample_rate,
        channels,
    })
}

fn skip_id3v2_prefix(bytes: &[u8]) -> &[u8] {
    if bytes.len() >= 10 && bytes.starts_with(b"ID3") {
        let b = &bytes[6..10];
        if (b[0] | b[1] | b[2] | b[3]) & 0x80 == 0 {
            let tag_size = ((b[0] as usize) << 21)
                | ((b[1] as usize) << 14)
                | ((b[2] as usize) << 7)
                | (b[3] as usize);
            let footer = if (bytes[5] & 0x10) != 0 { 10 } else { 0 };
            let total = 10usize.saturating_add(tag_size).saturating_add(footer);
            if total <= bytes.len() {
                return &bytes[total..];
            }
        }
    }
    bytes
}

fn normalize_adts_frames_slice(slice: &[u8]) -> Option<Vec<u8>> {
    if slice.len() < 7 || slice[0] != 0xff || (slice[1] & 0xf6) != 0xf0 {
        return None;
    }

    let mut pos = 0usize;
    let mut out = Vec::with_capacity(slice.len());
    let mut frame_count = 0usize;

    while pos < slice.len() {
        if pos + 7 > slice.len() {
            return None;
        }
        let b = &slice[pos..];
        if b[0] != 0xff || (b[1] & 0xf6) != 0xf0 {
            return None;
        }

        let has_crc = (b[1] & 0x01) == 0;
        let hdr_size = if has_crc { 9 } else { 7 };
        let frame_len =
            (((b[3] as usize) & 0x03) << 11) | ((b[4] as usize) << 3) | ((b[5] as usize) >> 5);
        if frame_len < hdr_size || pos + frame_len > slice.len() {
            return None;
        }

        let mut hdr = [0u8; 7];
        hdr.copy_from_slice(&b[..7]);
        hdr[1] = 0xf1;
        if has_crc {
            let new_len = frame_len - 2;
            hdr[3] = (hdr[3] & 0xfc) | ((new_len >> 11) as u8 & 0x03);
            hdr[4] = (new_len >> 3) as u8;
            hdr[5] = ((new_len as u8 & 0x07) << 5) | (hdr[5] & 0x1f);
            out.extend_from_slice(&hdr);
            out.extend_from_slice(&b[9..frame_len]);
        } else {
            out.extend_from_slice(&hdr);
            out.extend_from_slice(&b[7..frame_len]);
        }

        pos += frame_len;
        frame_count += 1;
    }

    if frame_count == 0 {
        None
    } else {
        Some(out)
    }
}

fn normalize_adts_frames(bytes: &[u8]) -> Option<Vec<u8>> {
    normalize_adts_frames_slice(skip_id3v2_prefix(bytes))
}

fn find_and_normalize_adts_frames(bytes: &[u8]) -> Option<Vec<u8>> {
    let slice = skip_id3v2_prefix(bytes);
    if let Some(adts) = normalize_adts_frames_slice(slice) {
        return Some(adts);
    }
    let limit = slice.len().min(4096);
    for i in 1..limit {
        if slice[i] == 0xff && i + 7 <= slice.len() && (slice[i + 1] & 0xf6) == 0xf0 {
            if let Some(adts) = normalize_adts_frames_slice(&slice[i..]) {
                return Some(adts);
            }
        }
    }
    None
}

fn decode_adts_frames(adts_buf: Vec<u8>) -> Result<AudioBuffer, SculptError> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(adts_buf)), Default::default());
    let format: Box<dyn symphonia::core::formats::FormatReader> = Box::new(
        symphonia::default::formats::AdtsReader::try_new(mss, &FormatOptions::default())
            .map_err(|e| SculptError::Decode(e.to_string()))?,
    );
    decode_format_reader(format)
}

fn decode_with_symphonia(
    source: Box<dyn MediaSource>,
    hint_ext: Option<&str>,
) -> Result<AudioBuffer, SculptError> {
    let mss = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = hint_ext {
        let trimmed = ext.trim_start_matches('.');
        if !trimmed.is_empty() {
            hint.with_extension(trimmed);
        }
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| match e {
            SymphoniaError::Unsupported(_) => SculptError::Decode(
                "unrecognized or unsupported audio format; supported extensions: .wav, .m4a, .mp4, .flac, .aif, .aiff, .mp3, .caf, .aac, .ogg, .opus"
                    .to_string(),
            ),
            other => SculptError::Decode(other.to_string()),
        })?;

    decode_format_reader(probed.format)
}

fn decode_format_reader(
    mut format: Box<dyn symphonia::core::formats::FormatReader>,
) -> Result<AudioBuffer, SculptError> {
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| SculptError::InvalidAudio("no supported audio track found".to_string()))?;

    let track_id = track.id;
    let mut sample_rate = track.codec_params.sample_rate.unwrap_or(0);
    let mut num_channels = track.codec_params.channels.map(|c| c.count()).unwrap_or(0);

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| SculptError::Decode(e.to_string()))?;

    let mut channels: Vec<Vec<f64>> = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f64>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(err)) if err.kind() == ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => return Err(SculptError::Decode(err.to_string())),
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymphoniaError::IoError(err)) if err.kind() == ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => return Err(SculptError::Decode(err.to_string())),
        };

        let spec = *decoded.spec();
        if spec.rate > 0 {
            sample_rate = spec.rate;
        }
        let pkt_channels = spec.channels.count();
        if pkt_channels == 0 {
            return Err(SculptError::InvalidAudio(
                "decoded packet has 0 channels".to_string(),
            ));
        }

        if channels.is_empty() {
            num_channels = pkt_channels;
            channels = vec![Vec::new(); num_channels];
        } else if pkt_channels != num_channels {
            return Err(SculptError::InvalidAudio(
                "channel count changed mid-stream".to_string(),
            ));
        }

        let capacity = decoded.capacity() as u64;
        let buf = match sample_buf.as_mut() {
            Some(buf) if buf.capacity() >= decoded.frames() * pkt_channels => buf,
            _ => {
                sample_buf = Some(SampleBuffer::<f64>::new(capacity, spec));
                sample_buf.as_mut().expect("sample_buf just initialized")
            }
        };

        buf.copy_interleaved_ref(decoded);
        let samples = buf.samples();
        for frame in samples.chunks_exact(num_channels) {
            for (ch, &sample) in frame.iter().enumerate() {
                channels[ch].push(sanitize_sample(sample));
            }
        }
    }

    normalize_audio_buffer(AudioBuffer {
        sample_rate,
        channels,
    })
}

fn normalize_audio_buffer(mut audio: AudioBuffer) -> Result<AudioBuffer, SculptError> {
    if audio.sample_rate == 0 {
        return Err(SculptError::InvalidAudio(
            "audio has sample_rate = 0".to_string(),
        ));
    }
    if audio.channels.is_empty() {
        return Err(SculptError::InvalidAudio(
            "audio has 0 channels".to_string(),
        ));
    }

    let min_len = audio.channels.iter().map(|ch| ch.len()).min().unwrap_or(0);
    if min_len == 0 {
        return Err(SculptError::InvalidAudio(
            "audio buffer is empty".to_string(),
        ));
    }

    for ch in &mut audio.channels {
        ch.truncate(min_len);
    }

    if audio.channels.len() <= 2 {
        return Ok(audio);
    }

    // Clean energy-normalized downmix for >2 channels to stereo.
    let n_ch = audio.channels.len();
    let mut left = vec![0.0_f64; min_len];
    let mut right = vec![0.0_f64; min_len];

    if n_ch == 6 {
        // Standard 5.1 layout: [L, R, C, LFE, Ls, Rs]
        let norm = 1.0 / (1.0 + FRAC_1_SQRT_2 + 0.5 + FRAC_1_SQRT_2);
        let [c0, c1, c2, c3, c4, c5] = audio.channels.as_slice() else {
            unreachable!()
        };
        for ((((&s0, &s1), (&s2, &s3)), (&s4, &s5)), (l_out, r_out)) in c0
            .iter()
            .zip(c1)
            .zip(c2.iter().zip(c3))
            .zip(c4.iter().zip(c5))
            .zip(left.iter_mut().zip(&mut right))
        {
            let c = s2 * FRAC_1_SQRT_2;
            let lfe = s3 * 0.5;
            *l_out = (s0 + c + lfe + s4 * FRAC_1_SQRT_2) * norm;
            *r_out = (s1 + c + lfe + s5 * FRAC_1_SQRT_2) * norm;
        }
    } else if n_ch == 8 {
        // 7.1 surround layout: [L, R, C, LFE, Ls, Rs, Lrs, Rrs]
        let s = FRAC_1_SQRT_2;
        let norm = 1.0 / (1.0 + s + 0.5 + s + s);
        let [c0, c1, c2, c3, c4, c5, c6, c7] = audio.channels.as_slice() else {
            unreachable!()
        };
        for (((((&s0, &s1), (&s2, &s3)), (&s4, &s5)), (&s6, &s7)), (l_out, r_out)) in c0
            .iter()
            .zip(c1)
            .zip(c2.iter().zip(c3))
            .zip(c4.iter().zip(c5))
            .zip(c6.iter().zip(c7))
            .zip(left.iter_mut().zip(&mut right))
        {
            let c = s2 * s;
            let lfe = s3 * 0.5;
            *l_out = (s0 + c + lfe + s4 * s + s6 * s) * norm;
            *r_out = (s1 + c + lfe + s5 * s + s7 * s) * norm;
        }
    } else {
        let extra = n_ch - 2;
        let extra_weight = 0.5;
        let norm = 1.0 / (1.0 + (extra as f64) * extra_weight);
        let mut ch_iters: Vec<_> = audio.channels.iter().map(|c| c.iter().copied()).collect();
        for (l_out, r_out) in left.iter_mut().zip(&mut right) {
            let s0 = ch_iters[0].next().unwrap_or(0.0);
            let s1 = ch_iters[1].next().unwrap_or(0.0);
            let mut center_sum = 0.0;
            for it in &mut ch_iters[2..] {
                center_sum += it.next().unwrap_or(0.0) * extra_weight;
            }
            *l_out = (s0 + center_sum) * norm;
            *r_out = (s1 + center_sum) * norm;
        }
    }

    Ok(AudioBuffer {
        sample_rate: audio.sample_rate,
        channels: vec![left, right],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_pcm16_pcm24_float32_bytes() {
        let audio = AudioBuffer {
            sample_rate: 48_000,
            channels: vec![
                vec![0.0, 0.5, -0.5, 1.5, -1.5],
                vec![0.25, -0.25, 0.0, 0.8, -0.8],
            ],
        };

        let b16 = encode_wav_bytes(&audio, ExportBitDepth::Pcm16).unwrap();
        let d16 = load_audio_bytes(&b16, Some("wav")).unwrap();
        assert_eq!(d16.sample_rate, 48_000);
        assert_eq!(d16.channels.len(), 2);
        assert!((d16.channels[0][3] - 1.0).abs() < 1e-4);
        assert!((d16.channels[0][4] + 1.0).abs() < 1e-4);

        let b24 = encode_wav_bytes(&audio, ExportBitDepth::Pcm24).unwrap();
        let d24 = load_audio_bytes(&b24, Some("wav")).unwrap();
        assert!((d24.channels[0][1] - 0.5).abs() < 1e-6);
        assert!((d24.channels[0][3] - 1.0).abs() < 1e-6);
        assert!((d24.channels[0][4] + 1.0).abs() < 1e-6);

        let bf32 = encode_wav_bytes(&audio, ExportBitDepth::Float32).unwrap();
        let df32 = load_audio_bytes(&bf32, Some("wav")).unwrap();
        assert!((df32.channels[0][3] - 1.5).abs() < 1e-6);
        assert!((df32.channels[0][4] + 1.5).abs() < 1e-6);
    }

    #[test]
    fn downmix_multichannel_and_trim() {
        let raw = AudioBuffer {
            sample_rate: 44_100,
            channels: vec![
                vec![1.0; 100],
                vec![1.0; 100],
                vec![1.0; 100],
                vec![1.0; 100],
            ],
        };
        let norm = normalize_audio_buffer(raw).unwrap();
        assert_eq!(norm.channels.len(), 2);
        assert!((norm.channels[0][0] - 1.0).abs() < 1e-12);

        let trimmed = trim_audio_seconds(&norm, Some(0.001));
        assert_eq!(trimmed.channels[0].len(), 44);
    }

    #[test]
    fn reject_empty_audio() {
        let empty = AudioBuffer {
            sample_rate: 48_000,
            channels: vec![],
        };
        assert!(matches!(
            encode_wav_bytes(&empty, ExportBitDepth::Pcm24),
            Err(SculptError::InvalidAudio(_))
        ));
        assert!(matches!(
            load_audio_bytes(&[], Some("wav")),
            Err(SculptError::InvalidAudio(_))
        ));
    }

    #[test]
    fn external_fallback_error_and_temp_cleanup() {
        let guarded_path = {
            let guard = TempFileGuard::new("wav");
            let p = guard.path().to_path_buf();
            fs::write(&p, b"temp").unwrap();
            assert!(p.exists());
            p
        };
        assert!(
            !guarded_path.exists(),
            "TempFileGuard must remove temp file on drop: {}",
            guarded_path.display()
        );

        let err = load_audio_bytes(b"not valid audio container bytes", Some("m4a"));
        let err_msg = match err {
            Err(SculptError::Decode(msg)) => msg,
            other => panic!("expected Decode error, got {other:?}"),
        };
        assert!(
            !err_msg.contains("WAV/FLAC/AIFF/MP3/M4A/AAC/ALAC"),
            "unexpected legacy format list in: {err_msg}"
        );
        assert_eq!(
            err_msg.matches(".wav").count(),
            1,
            "expected exactly one unified 11-extension list in: {err_msg}"
        );
        assert_eq!(
            err_msg.matches(".opus").count(),
            1,
            "expected exactly one unified 11-extension list in: {err_msg}"
        );

        let fallback_err = decode_via_external_tool(
            Path::new("nonexistent.m4a"),
            SculptError::Decode("codec init failed".to_string()),
        )
        .unwrap_err()
        .to_string();
        assert!(
            !fallback_err.contains("WAV/FLAC/AIFF/MP3/M4A/AAC/ALAC"),
            "unexpected legacy format list in: {fallback_err}"
        );
        assert_eq!(fallback_err.matches(".wav").count(), 1);
        assert_eq!(fallback_err.matches(".opus").count(), 1);
    }

    #[test]
    fn load_audio_supports_demo_uris() {
        let buf = load_audio("demo:corner1_percussive").expect("demo URI loads via load_audio");
        assert_eq!(buf.sample_rate, 44_100);
        assert_eq!(buf.channels.len(), 2);
        assert!((buf.duration_sec() - 2.0).abs() < 1e-3);
    }

    #[test]
    fn load_audio_rejects_directory_with_explicit_error() {
        let dir = std::env::temp_dir().join(format!(
            "sacredwaves_audio_io_dir_{}_{}",
            std::process::id(),
            TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let err = load_audio(&dir).unwrap_err();
        let _ = fs::remove_dir_all(&dir);
        match err {
            SculptError::InvalidAudio(msg) => {
                assert!(
                    msg.contains("is a directory, not an audio file"),
                    "got: {msg}"
                );
            }
            other => panic!("expected InvalidAudio, got {other:?}"),
        }
    }

    #[test]
    fn decode_real_multichannel_m4a_if_present() {
        let m4a_path = match std::env::var("SACREDWAVES_TEST_M4A") {
            Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
            _ => return,
        };
        if !m4a_path.exists() {
            return;
        }

        let buf_from_path = load_audio(&m4a_path).expect("load_audio should decode m4a");
        assert_eq!(buf_from_path.channels.len(), 2);
        assert!(buf_from_path.sample_rate > 0);
        assert!(!buf_from_path.channels[0].is_empty());
        assert!(buf_from_path.channels[0].iter().all(|s| s.is_finite()));

        let raw_bytes = fs::read(&m4a_path).unwrap();
        let buf_from_bytes = load_audio_bytes(&raw_bytes, Some("m4a"))
            .expect("load_audio_bytes should decode 7.1 m4a");
        assert_eq!(buf_from_bytes.channels.len(), 2);
        assert_eq!(buf_from_bytes.sample_rate, buf_from_path.sample_rate);
        assert_eq!(
            buf_from_bytes.channels[0].len(),
            buf_from_path.channels[0].len()
        );
    }

    #[test]
    fn quantized_stats_match_encoded_wav_and_empty_file_errors() {
        let audio = AudioBuffer::stereo(
            48_000,
            vec![0.5, 1.5, -1.5, 0.25],
            vec![0.25, -0.25, 0.5, -0.5],
        );
        let stats16 = measure_quantized_wav_stats(&audio, ExportBitDepth::Pcm16);
        assert_eq!(stats16.clipped_samples, 2);
        assert!(stats16.peak_dbfs <= 1e-6);

        let b16 = encode_wav_bytes(&audio, ExportBitDepth::Pcm16).unwrap();
        let d16 = load_audio_bytes(&b16, Some("wav")).unwrap();
        let expected_rms_dbfs = amp_to_dbfs(d16.rms());
        assert!((stats16.rms_dbfs - expected_rms_dbfs).abs() < 1e-4);

        let stats32 = measure_quantized_wav_stats(&audio, ExportBitDepth::Float32);
        assert_eq!(stats32.clipped_samples, 0);
        assert!(stats32.peak_dbfs > 3.0);

        let empty_guard = TempFileGuard::new("wav");
        fs::write(empty_guard.path(), b"").unwrap();
        let empty_err = load_audio(empty_guard.path()).unwrap_err().to_string();
        assert!(empty_err.contains("empty (0 bytes)"), "got: {empty_err}");

        let bad_err = load_audio_bytes(b"not audio at all", Some("wav"))
            .unwrap_err()
            .to_string();
        assert!(
            bad_err.contains(".wav") && bad_err.contains(".opus"),
            "got: {bad_err}"
        );
    }

    #[test]
    fn decode_audio_bytes_native_handles_adts_and_preserves_decode_error() {
        assert!(matches!(
            decode_audio_bytes_native(&[], Some("aac")),
            Err(SculptError::InvalidAudio(_))
        ));

        // MPEG-2 ADTS header + 2-byte payload (frame_len = 9)
        let mpeg2_frame = [0xff, 0xf9, 0x50, 0x80, 0x01, 0x20, 0x00, 0xaa, 0xbb];
        let norm_mpeg2 = normalize_adts_frames(&mpeg2_frame).expect("MPEG-2 ADTS normalizes");
        assert_eq!(norm_mpeg2[1], 0xf1);
        assert_eq!(
            norm_mpeg2,
            [0xff, 0xf1, 0x50, 0x80, 0x01, 0x20, 0x00, 0xaa, 0xbb]
        );

        // CRC-protected MPEG-4 ADTS frame (protection_absent=0, frame_len=11, 2-byte CRC stripped -> 9)
        let crc_frame = [
            0xff, 0xf0, 0x50, 0x80, 0x01, 0x60, 0x00, 0x12, 0x34, 0xaa, 0xbb,
        ];
        let norm_crc = normalize_adts_frames(&crc_frame).expect("CRC ADTS normalizes");
        assert_eq!(
            norm_crc,
            [0xff, 0xf1, 0x50, 0x80, 0x01, 0x20, 0x00, 0xaa, 0xbb]
        );

        // ID3v2 header (syncsafe size 3) preceding ADTS frame
        let mut id3_wrapped = vec![b'I', b'D', b'3', 4, 0, 0, 0, 0, 0, 3, b'T', b'A', b'G'];
        id3_wrapped.extend_from_slice(&mpeg2_frame);
        let norm_id3 = normalize_adts_frames(&id3_wrapped).expect("ID3v2 + ADTS normalizes");
        assert_eq!(norm_id3, norm_mpeg2);

        // Non-ADTS garbage `.aac` preserves unified 11-extension SculptError::Decode without external tools
        let err_msg = match decode_audio_bytes_native(b"not-valid-aac-bytes", Some("aac")) {
            Err(SculptError::Decode(msg)) => msg,
            other => panic!("expected SculptError::Decode, got {other:?}"),
        };
        assert_eq!(err_msg.matches(".wav").count(), 1, "got: {err_msg}");
        assert_eq!(err_msg.matches(".opus").count(), 1, "got: {err_msg}");
        assert!(
            !err_msg.contains("external fallback"),
            "native decoder must not invoke external fallback: {err_msg}"
        );
    }

    #[test]
    fn format_external_decode_error_distinguishes_ffmpeg_presence_and_no_audio_streams() {
        let symphonia_list = "unrecognized or unsupported audio format; supported extensions: .wav, .m4a, .mp4, .flac, .aif, .aiff, .mp3, .caf, .aac, .ogg, .opus";

        for base in [
            "codec init failed",
            "no supported audio track found",
            symphonia_list,
        ] {
            let missing_ff = format_external_decode_error(base, false, false);
            assert!(
                missing_ff.contains("or install ffmpeg"),
                "expected install hint when ffmpeg did not run: {missing_ff}"
            );
            assert_eq!(missing_ff.matches(".wav").count(), 1);
            assert_eq!(missing_ff.matches(".opus").count(), 1);

            let ran_failed = format_external_decode_error(base, true, false);
            assert!(
                !ran_failed.contains("or install ffmpeg"),
                "must omit install hint when ffmpeg ran: {ran_failed}"
            );
            assert_eq!(ran_failed.matches(".wav").count(), 1);
            assert_eq!(ran_failed.matches(".opus").count(), 1);

            let ran_no_audio = format_external_decode_error(base, true, true);
            assert!(
                ran_no_audio.contains("has no audio stream (video-only or empty container)"),
                "expected video-only/empty message: {ran_no_audio}"
            );
            assert!(!ran_no_audio.contains("or install ffmpeg"));
            assert_eq!(ran_no_audio.matches(".wav").count(), 1);
            assert_eq!(ran_no_audio.matches(".opus").count(), 1);
        }

        let no_track_with_ffmpeg =
            format_external_decode_error("no supported audio track found", true, false);
        assert!(
            no_track_with_ffmpeg.contains("has no audio stream (video-only or empty container)"),
            "expected no-audio-stream message when base_reason says no supported audio track and ffmpeg ran: {no_track_with_ffmpeg}"
        );
        assert!(!no_track_with_ffmpeg.contains("or install ffmpeg"));
        assert_eq!(no_track_with_ffmpeg.matches(".wav").count(), 1);
        assert_eq!(no_track_with_ffmpeg.matches(".opus").count(), 1);
    }
}
