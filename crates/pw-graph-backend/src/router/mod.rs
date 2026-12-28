//! Cross-platform scheduling for audio links, effects and recording.
//!
//! [`engine`] owns the route table, processor lifecycle and audio clock.
//! [`qpw_audio`] provides the sample rings, metering, channel maps, gain,
//! accumulation, rate conversion and PCM encoding. [`endpoints`] connect
//! device workers to the graph. [`recorder`] drains a bounded ring to disk
//! on a separate thread so the audio cycle never waits for file I/O.

pub mod diagnostics;
pub mod endpoints;
pub mod engine;
pub mod format;
pub mod meter;
pub mod recorder;
pub mod thread;
/// Real Windows endpoints as router sources and sinks.
#[cfg(target_os = "windows")]
pub mod wasapi;

pub use diagnostics::{RouteFault, RouteMetrics};
pub use endpoints::{
    ring_sink, ring_source, ring_source_fanout, BufferSource, CaptureSink, RingSink, RingSinkDrain,
    RingSource, RingSourceFanout, RingSourceFanoutControl, RingSourceFeed,
};
pub use engine::{
    AudioSink, AudioSource, Backlog, DestinationSpec, ProcessReport, ProcessorId, RouteId,
    RouteSpec, RouterConfig, RouterCore, RouterError, SinkId, SinkWrite, SourceId, SourceRead,
    StreamHealth,
};
pub use format::AudioFormat;
pub use meter::MeterReading;
pub use recorder::{
    copy_recording, copy_recording_preserving_source, default_recording_filename,
    pending_recording_dir, read_wav_header, recover_pending_recordings, render_recording_filename,
    repair_wav_header, replace_recording_preserving_source, save_recording,
    scan_pending_recordings, unique_recording_path, RecorderDiagnostics, RecorderError,
    RecorderResult, RecorderSink, RecorderWriter, RecorderWriterState, RecoveredRecording,
    WavHeader, WavWriter, DEFAULT_RECORDER_CAPACITY_MS, MAX_RIFF_DATA_BYTES,
};
pub use thread::{RouterStopped, RouterThread};

#[cfg(test)]
mod tests;
