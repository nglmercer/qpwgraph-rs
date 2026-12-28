//! Seekable float WAV takes. Keep the compact header so interrupted recordings
//! can be repaired in place without moving their sample data.

use super::{validate_format, AudioFormat, RecorderError};
use qpw_audio::{pcm::PcmFormat, wav};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::Path;

pub const MAX_RIFF_DATA_BYTES: u64 = u32::MAX as u64 - (WAV_HEADER_BYTES - 8);

const ENCODING: PcmFormat = PcmFormat::F32Le;
pub(super) const WAV_HEADER_BYTES: u64 = wav::COMPACT_HEADER_BYTES as u64;

fn frame_bytes(format: AudioFormat) -> u64 {
    u64::from(format.channels) * ENCODING.bytes_per_sample() as u64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WavHeader {
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub data_bytes: u64,
    pub file_bytes: u64,
}

/// Small classic RIFF/WAVE writer for interleaved IEEE float samples.
pub struct WavWriter {
    file: File,
    format: AudioFormat,
    data_bytes: u64,
    scratch: Vec<u8>,
}

impl std::fmt::Debug for WavWriter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WavWriter")
            .field("format", &self.format)
            .field("data_bytes", &self.data_bytes)
            .finish()
    }
}

impl WavWriter {
    /// Open without overwriting an existing path and write a placeholder
    /// header. The parent directory is created on the writer thread.
    pub fn create(path: impl AsRef<Path>, format: AudioFormat) -> Result<Self, RecorderError> {
        let header = recording_header(format, 0)?;
        let path = path.as_ref();
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        if let Some(parent) = parent {
            fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .open(path)?;
        file.write_all(&header)?;
        Ok(Self {
            file,
            format,
            data_bytes: 0,
            scratch: Vec::new(),
        })
    }

    pub fn format(&self) -> AudioFormat {
        self.format
    }

    pub fn frames(&self) -> u64 {
        self.data_bytes / frame_bytes(self.format)
    }

    pub fn data_bytes(&self) -> u64 {
        self.data_bytes
    }

    pub fn file_bytes(&self) -> u64 {
        WAV_HEADER_BYTES.saturating_add(self.data_bytes)
    }

    pub fn write_interleaved(&mut self, samples: &[f32]) -> Result<(), RecorderError> {
        let channels = self.format.channels as usize;
        if !samples.len().is_multiple_of(channels) {
            return Err(RecorderError::InvalidFormat(format!(
                "{} samples are not a whole number of {}-channel frames",
                samples.len(),
                channels
            )));
        }
        let bytes = (samples.len() as u64)
            .checked_mul(ENCODING.bytes_per_sample() as u64)
            .ok_or(RecorderError::TooLarge { bytes: u64::MAX })?;
        let next = self
            .data_bytes
            .checked_add(bytes)
            .ok_or(RecorderError::TooLarge { bytes: u64::MAX })?;
        if next > MAX_RIFF_DATA_BYTES {
            return Err(RecorderError::TooLarge { bytes: next });
        }
        let byte_count = usize::try_from(bytes).map_err(|_| RecorderError::TooLarge { bytes })?;
        let additional = byte_count.saturating_sub(self.scratch.len());
        self.scratch.try_reserve(additional).map_err(|error| {
            RecorderError::Writer(format!("could not allocate WAV block: {error}"))
        })?;
        self.scratch.resize(byte_count, 0);
        ENCODING
            .encode(samples, &mut self.scratch)
            .map_err(|error| RecorderError::Writer(error.to_string()))?;
        self.file.write_all(&self.scratch)?;
        self.file.flush()?;
        self.data_bytes = next;
        Ok(())
    }

    pub fn finalize(mut self) -> Result<WavHeader, RecorderError> {
        let header = recording_header(self.format, self.data_bytes)?;
        self.file.rewind()?;
        self.file.write_all(&header)?;
        self.file.flush()?;
        Ok(WavHeader {
            sample_rate: self.format.sample_rate,
            channels: self.format.channels,
            frames: self.frames(),
            data_bytes: self.data_bytes,
            file_bytes: WAV_HEADER_BYTES + self.data_bytes,
        })
    }
}

// Keep the original 44-byte float layout. Finalizing a take or repairing a
// pending file must never move its audio payload.
fn recording_header(
    format: AudioFormat,
    data_bytes: u64,
) -> Result<[u8; wav::COMPACT_HEADER_BYTES], RecorderError> {
    let stream = validate_format(format)?;
    if data_bytes > MAX_RIFF_DATA_BYTES {
        return Err(RecorderError::TooLarge { bytes: data_bytes });
    }
    let frames = (data_bytes / frame_bytes(format)) as u32;
    Ok(wav::compact_header(stream, ENCODING, frames)?)
}

fn inspect_recording(file: &mut File, recover: bool) -> Result<WavHeader, RecorderError> {
    let available = file
        .metadata()?
        .len()
        .checked_sub(WAV_HEADER_BYTES)
        .ok_or_else(|| RecorderError::InvalidWav("file is shorter than its header".into()))?;
    let mut bytes = [0; wav::COMPACT_HEADER_BYTES];
    file.read_exact(&mut bytes)?;
    let (format, encoding, declared) = wav::inspect_compact_header(bytes)
        .map_err(|error| RecorderError::InvalidWav(error.to_string()))?;
    if encoding != ENCODING {
        return Err(RecorderError::InvalidWav(
            "expected 32-bit IEEE float samples".into(),
        ));
    }
    let sample_rate = format.sample_rate();
    let channels = format.channels();
    let alignment = frame_bytes(AudioFormat::new(sample_rate, channels));
    // Pending files may still declare zero frames even after hours of capture.
    let payload = if recover {
        available
    } else {
        available.min(u64::from(declared))
    };
    let frames = payload / alignment;
    let data_bytes = frames * alignment;
    Ok(WavHeader {
        sample_rate,
        channels,
        frames,
        data_bytes,
        file_bytes: WAV_HEADER_BYTES + data_bytes,
    })
}

/// Read and validate a finalized or placeholder float32 WAV header.
pub fn read_wav_header(path: impl AsRef<Path>) -> Result<WavHeader, RecorderError> {
    inspect_recording(&mut File::open(path)?, false)
}

/// Recover all whole frames from a pending file. Validate the replacement
/// header before truncating the final incomplete frame.
pub fn repair_wav_header(path: impl AsRef<Path>) -> Result<WavHeader, RecorderError> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let header = inspect_recording(&mut file, true)?;
    let format = AudioFormat::new(header.sample_rate, header.channels);
    let bytes = recording_header(format, header.data_bytes)?;
    file.set_len(header.file_bytes)?;
    file.rewind()?;
    file.write_all(&bytes)?;
    file.flush()?;
    Ok(header)
}
