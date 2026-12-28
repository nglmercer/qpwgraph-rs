//! Worker lifecycle and bounded-ring draining. The join handle carries the
//! result, and the shared recorder state signals when to drain the last block.

use super::{
    files::recording_id, pending_recording_dir, unique_recording_path, validate_format,
    wave::WAV_HEADER_BYTES, AudioFormat, RecorderDiagnostics, RecorderError, RecorderResult,
    RecorderSink, RecorderWriterState, WavWriter, WriterShared,
};
use crate::router::{ring_sink, RingSinkDrain};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{atomic::Ordering, Arc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const WRITER_POLL: Duration = Duration::from_millis(5);

pub struct RecorderWriter {
    format: AudioFormat,
    temporary_path: PathBuf,
    shared: Arc<WriterShared>,
    worker: Option<JoinHandle<Result<RecorderResult, RecorderError>>>,
}

impl std::fmt::Debug for RecorderWriter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RecorderWriter")
            .field("format", &self.format)
            .field("temporary_path", &self.temporary_path)
            .field("status", &self.status())
            .finish()
    }
}

impl RecorderWriter {
    pub fn start(
        format: AudioFormat,
        temporary_path: impl Into<PathBuf>,
        capacity_frames: usize,
    ) -> Result<(RecorderSink, Self), RecorderError> {
        Self::start_internal(format, temporary_path, capacity_frames, true)
    }

    /// Start the bounded writer without accepting audio yet. This is useful
    /// for native stream-backed recorders whose graph destination exists in
    /// Idle state; call resume when the user presses Record.
    pub fn start_paused(
        format: AudioFormat,
        temporary_path: impl Into<PathBuf>,
        capacity_frames: usize,
    ) -> Result<(RecorderSink, Self), RecorderError> {
        Self::start_internal(format, temporary_path, capacity_frames, false)
    }

    fn start_internal(
        format: AudioFormat,
        temporary_path: impl Into<PathBuf>,
        capacity_frames: usize,
        accepting: bool,
    ) -> Result<(RecorderSink, Self), RecorderError> {
        validate_format(format)?;
        if capacity_frames == 0 {
            return Err(RecorderError::InvalidFormat(
                "recorder queue capacity must be non-zero".into(),
            ));
        }
        let temporary_path = temporary_path.into();
        if temporary_path.as_os_str().is_empty() {
            return Err(RecorderError::InvalidPath("path is empty".into()));
        }

        let (inner, drain) = ring_sink(format, capacity_frames);
        let shared = Arc::new(WriterShared::new(capacity_frames, accepting));
        let worker_shared = Arc::clone(&shared);
        let worker_path = temporary_path.clone();
        let worker = thread::Builder::new()
            .name("qpwgraph-recorder".into())
            .spawn(move || {
                let result = run_writer(format, &worker_path, drain, &worker_shared);
                match &result {
                    Ok(_) => worker_shared.advance(RecorderWriterState::Finished),
                    Err(error) => worker_shared.set_error(error.to_string()),
                }
                result
            })
            .map_err(|error| RecorderError::Writer(error.to_string()))?;

        let sink = RecorderSink {
            inner,
            shared: Arc::clone(&shared),
        };
        let writer = Self {
            format,
            temporary_path,
            shared,
            worker: Some(worker),
        };
        Ok((sink, writer))
    }

    pub fn start_pending(
        directory: impl AsRef<Path>,
        format: AudioFormat,
        capacity_frames: usize,
    ) -> Result<(RecorderSink, Self), RecorderError> {
        Self::start_pending_with_accepting(directory, format, capacity_frames, true)
    }

    /// Allocate a crash-repairable pending path without accepting audio yet.
    /// Native stream-backed recorders use this while their graph destination
    /// is visible in Idle state; the first Record action calls `resume`.
    pub fn start_pending_paused(
        directory: impl AsRef<Path>,
        format: AudioFormat,
        capacity_frames: usize,
    ) -> Result<(RecorderSink, Self), RecorderError> {
        Self::start_pending_with_accepting(directory, format, capacity_frames, false)
    }

    fn start_pending_with_accepting(
        directory: impl AsRef<Path>,
        format: AudioFormat,
        capacity_frames: usize,
        accepting: bool,
    ) -> Result<(RecorderSink, Self), RecorderError> {
        let pending = pending_recording_dir(directory);
        let path = unique_recording_path(
            &pending,
            &format!("recording-{}", recording_id()),
            "wav.part",
        )?;
        Self::start_internal(format, path, capacity_frames, accepting)
    }

    pub fn request_stop(&mut self) -> Result<(), RecorderError> {
        let worker = self.worker.as_ref().ok_or(RecorderError::AlreadyStopped)?;
        self.shared.advance(RecorderWriterState::Stopping);
        worker.thread().unpark();
        Ok(())
    }

    /// Begin accepting audio on a paused writer.
    pub fn resume(&self) -> Result<(), RecorderError> {
        if !matches!(
            self.shared.state(),
            RecorderWriterState::Starting | RecorderWriterState::Recording
        ) {
            return Err(RecorderError::AlreadyStopped);
        }
        self.shared.started.store(true, Ordering::Release);
        self.shared.advance(RecorderWriterState::Recording);
        Ok(())
    }

    /// Deliver a completed take once, without waiting for a running worker.
    pub fn poll(&mut self) -> Result<Option<RecorderResult>, RecorderError> {
        match &self.worker {
            Some(worker) if worker.is_finished() => self.join_worker().map(Some),
            None if self.shared.state() == RecorderWriterState::Error => {
                Err(RecorderError::Writer(
                    self.status()
                        .last_error
                        .unwrap_or_else(|| "writer failed".into()),
                ))
            }
            _ => Ok(None),
        }
    }

    pub fn finish(&mut self) -> Result<RecorderResult, RecorderError> {
        self.request_stop()?;
        self.join_worker()
    }

    pub fn status(&self) -> RecorderDiagnostics {
        self.shared.snapshot(self.format, &self.temporary_path)
    }

    pub fn temporary_path(&self) -> &Path {
        &self.temporary_path
    }

    fn join_worker(&mut self) -> Result<RecorderResult, RecorderError> {
        self.worker
            .take()
            .ok_or(RecorderError::AlreadyStopped)?
            .join()
            .map_err(|_| {
                let message = "writer thread panicked while finalizing";
                self.shared.set_error(message);
                RecorderError::Writer(message.into())
            })?
    }
}

impl Drop for RecorderWriter {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let never_started = !self.shared.started.load(Ordering::Acquire);
            if self
                .finish()
                .is_ok_and(|take| never_started && take.frames_written == 0)
            {
                let _ = fs::remove_file(&self.temporary_path);
            }
        }
    }
}

fn run_writer(
    format: AudioFormat,
    temporary_path: &Path,
    mut drain: RingSinkDrain,
    shared: &WriterShared,
) -> Result<RecorderResult, RecorderError> {
    let mut writer = WavWriter::create(temporary_path, format)?;
    shared.file_bytes.store(WAV_HEADER_BYTES, Ordering::Release);
    if shared.started.load(Ordering::Acquire) {
        shared.advance(RecorderWriterState::Recording);
    }
    let mut samples = vec![0.0_f32; format.samples(4096)];

    loop {
        // Read the stop flag before pulling so all frames queued before
        // request_stop are drained even if it races the final empty read.
        let stopping = shared.state() == RecorderWriterState::Stopping;
        let pulled = drain.pull(&mut samples);
        if pulled == 0 {
            if stopping {
                break;
            }
            thread::park_timeout(WRITER_POLL);
            continue;
        }
        writer.write_interleaved(&samples[..pulled])?;
        shared
            .frames_written
            .fetch_add(format.frames(pulled) as u64, Ordering::Relaxed);
        shared
            .file_bytes
            .store(writer.file_bytes(), Ordering::Release);
        shared
            .queue_depth
            .store(format.frames(drain.available()) as u64, Ordering::Release);
    }

    let result = writer.finalize()?;
    shared
        .file_bytes
        .store(result.file_bytes, Ordering::Release);
    shared.queue_depth.store(0, Ordering::Release);
    Ok(RecorderResult {
        temporary_path: temporary_path.to_owned(),
        frames_written: shared.frames_written.load(Ordering::Acquire),
        dropped_frames: shared.dropped_frames.load(Ordering::Acquire),
        file_bytes: result.file_bytes,
    })
}
