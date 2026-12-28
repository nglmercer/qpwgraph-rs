//! Adapt the portable recorder's queue to the graph's sink and health contracts.
//! The queue, writer thread, WAV format and pending files belong to qpw-recording.

use super::engine::{AudioSink, Backlog, SinkWrite, StreamHealth};
use super::format::AudioFormat;
pub use qpw_recording::{
    copy_recording, copy_recording as save_recording, copy_recording_preserving_source,
    default_recording_filename, pending_recording_dir, read_wav_header, render_recording_filename,
    repair_wav_header, replace_recording_preserving_source, scan_pending_recordings,
    scan_pending_recordings as recover_pending_recordings, unique_recording_path,
    RecorderDiagnostics, RecorderError, RecorderResult, RecorderSink, RecorderWriter,
    RecorderWriterState, RecoveredRecording, WavHeader, WavWriter, MAX_RIFF_DATA_BYTES,
};

/// Default queue target used by the graph's recording destinations.
pub const DEFAULT_RECORDER_CAPACITY_MS: u32 = 250;

impl AudioSink for RecorderSink {
    fn format(&self) -> AudioFormat {
        let format = self.audio_format();
        AudioFormat::new(format.sample_rate(), format.channels())
    }

    fn write(&mut self, src: &[f32]) -> SinkWrite {
        let frames = self.push(src);
        if frames == self.format().frames(src.len()) {
            SinkWrite::ok(frames)
        } else {
            // An overrun or file error must never trigger hardware recovery.
            SinkWrite {
                frames,
                health: StreamHealth::Starved,
            }
        }
    }

    fn backlog(&self) -> Option<Backlog> {
        Some(Backlog {
            frames: self.queue_depth(),
            capacity: self.queue_capacity(),
        })
    }
}

#[cfg(test)]
mod tests;
