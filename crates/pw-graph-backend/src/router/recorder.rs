//! Bounded, asynchronous recording for router audio destinations.
//!
//! RecorderSink is the realtime side: a thin wrapper around the router's
//! bounded RingSink. It never opens a file, waits for a lock, or formats an
//! error. RecorderWriter owns the matching drain on a normal worker thread
//! and writes a temporary float32 WAV file there.

mod files;
#[cfg(test)]
mod tests;
mod wave;
mod writer;

pub use files::{
    copy_recording, copy_recording as save_recording, copy_recording_preserving_source,
    default_recording_filename, pending_recording_dir, render_recording_filename,
    replace_recording_preserving_source, scan_pending_recordings,
    scan_pending_recordings as recover_pending_recordings, unique_recording_path,
    RecoveredRecording,
};
pub use wave::{read_wav_header, repair_wav_header, WavHeader, WavWriter, MAX_RIFF_DATA_BYTES};
pub use writer::RecorderWriter;

use super::endpoints::RingSink;
use super::engine::{AudioSink, Backlog, SinkWrite, StreamHealth};
use super::format::AudioFormat;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use thiserror::Error;

pub const DEFAULT_RECORDER_CAPACITY_MS: u32 = 250;

#[derive(Debug, Error)]
pub enum RecorderError {
    #[error("recording format is invalid: {0}")]
    InvalidFormat(String),
    #[error("recording path is invalid: {0}")]
    InvalidPath(String),
    #[error("recording WAV file is too large for classic RIFF ({bytes} bytes)")]
    TooLarge { bytes: u64 },
    #[error("recording writer thread failed: {0}")]
    Writer(String),
    #[error("recording writer has already been stopped")]
    AlreadyStopped,
    #[error("recording file is not a valid float32 WAV: {0}")]
    InvalidWav(String),
    #[error("could not access recording file: {0}")]
    Io(#[from] io::Error),
}

fn validate_format(format: AudioFormat) -> Result<qpw_audio::AudioFormat, RecorderError> {
    qpw_audio::AudioFormat::new(format.sample_rate, format.channels)
        .map_err(|error| RecorderError::InvalidFormat(error.to_string()))
}

/// A take moves forward through these states. A failed open can transition
/// directly from Starting to Error, even if a stop was requested concurrently.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RecorderWriterState {
    #[default]
    Starting,
    Recording,
    Stopping,
    Finished,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecorderDiagnostics {
    pub frames_written: u64,
    pub dropped_frames: u64,
    pub queue_depth: usize,
    pub queue_capacity: usize,
    pub sample_rate: u32,
    pub channels: u16,
    pub writer_state: RecorderWriterState,
    pub file_bytes: u64,
    pub temporary_path: PathBuf,
    pub last_error: Option<String>,
}

struct WriterShared {
    started: AtomicBool,
    frames_written: AtomicU64,
    dropped_frames: AtomicU64,
    queue_depth: AtomicU64,
    queue_capacity: usize,
    file_bytes: AtomicU64,
    state: AtomicU8,
    error: Mutex<Option<String>>,
}

impl WriterShared {
    fn new(capacity_frames: usize, accepting: bool) -> Self {
        Self {
            started: AtomicBool::new(accepting),
            frames_written: AtomicU64::new(0),
            dropped_frames: AtomicU64::new(0),
            queue_depth: AtomicU64::new(0),
            queue_capacity: capacity_frames,
            file_bytes: AtomicU64::new(0),
            state: AtomicU8::new(RecorderWriterState::Starting as u8),
            error: Mutex::new(None),
        }
    }

    fn state(&self) -> RecorderWriterState {
        use RecorderWriterState::*;
        [Starting, Recording, Stopping, Finished, Error]
            [usize::from(self.state.load(Ordering::Acquire))]
    }

    fn advance(&self, state: RecorderWriterState) {
        // A late startup or repeated stop cannot overwrite a terminal result.
        self.state.fetch_max(state as u8, Ordering::AcqRel);
    }

    fn set_error(&self, error: impl Into<String>) {
        if let Ok(mut slot) = self.error.lock() {
            *slot = Some(error.into());
        }
        self.advance(RecorderWriterState::Error);
    }

    fn snapshot(&self, format: AudioFormat, path: &Path) -> RecorderDiagnostics {
        RecorderDiagnostics {
            frames_written: self.frames_written.load(Ordering::Acquire),
            dropped_frames: self.dropped_frames.load(Ordering::Acquire),
            queue_depth: self.queue_depth.load(Ordering::Acquire) as usize,
            queue_capacity: self.queue_capacity,
            sample_rate: format.sample_rate,
            channels: format.channels,
            writer_state: self.state(),
            file_bytes: self.file_bytes.load(Ordering::Acquire),
            temporary_path: path.to_owned(),
            last_error: self.error.lock().ok().and_then(|error| error.clone()),
        }
    }
}

pub struct RecorderSink {
    inner: RingSink,
    shared: Arc<WriterShared>,
}

impl std::fmt::Debug for RecorderSink {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RecorderSink")
            .field("format", &self.format())
            .field("backlog", &self.inner.backlog())
            .finish()
    }
}

impl RecorderSink {
    pub fn queue_depth(&self) -> usize {
        self.inner
            .backlog()
            .map(|backlog| backlog.frames)
            .unwrap_or_default()
    }

    pub fn dropped_frames(&self) -> u64 {
        self.shared.dropped_frames.load(Ordering::Acquire)
    }
}

impl AudioSink for RecorderSink {
    fn format(&self) -> AudioFormat {
        self.inner.format()
    }

    fn write(&mut self, src: &[f32]) -> SinkWrite {
        let format = self.format();
        let offered = format.frames(src.len());
        if offered == 0 {
            return SinkWrite::ok(0);
        }
        match self.shared.state() {
            RecorderWriterState::Recording => {}
            // Accept the first block while the file is still opening.
            RecorderWriterState::Starting if self.shared.started.load(Ordering::Acquire) => {}
            RecorderWriterState::Error => {
                self.shared
                    .dropped_frames
                    .fetch_add(offered as u64, Ordering::Relaxed);
                // A writer failure is a recorder diagnostic, not a lost
                // physical endpoint. Keep Windows' route recovery from
                // reopening every source while the user chooses Discard.
                return SinkWrite {
                    frames: 0,
                    health: StreamHealth::Starved,
                };
            }
            // A paused or completed take may remain connected in the graph.
            _ => return SinkWrite::ok(offered),
        }
        let result = self.inner.write(&src[..format.samples(offered)]);
        let dropped = offered.saturating_sub(result.frames);
        if dropped != 0 {
            self.shared
                .dropped_frames
                .fetch_add(dropped as u64, Ordering::Relaxed);
        }
        if let Some(backlog) = self.inner.backlog() {
            self.shared
                .queue_depth
                .store(backlog.frames as u64, Ordering::Release);
        }
        result
    }

    fn backlog(&self) -> Option<Backlog> {
        self.inner.backlog()
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.shared.queue_depth.store(0, Ordering::Release);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecorderResult {
    pub temporary_path: PathBuf,
    pub frames_written: u64,
    pub dropped_frames: u64,
    pub file_bytes: u64,
}
