//! Recorder nodes and recording lifecycle.
use super::{AudioFormat, BackendError, BackendResult};
use pw_graph_core::{NodeId, PortId};
use std::path::PathBuf;

pub type RecorderId = u64;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RecorderState {
    #[default]
    Idle,
    Recording,
    Unsaved,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecorderStatus {
    pub id: RecorderId,
    pub state: RecorderState,
    pub writer_state: crate::router::RecorderWriterState,
    pub elapsed_frames: u64,
    pub sample_rate: u32,
    pub channels: u16,
    pub temporary_path: Option<PathBuf>,
    pub final_path: Option<PathBuf>,
    pub dropped_frames: u64,
    pub frames_written: u64,
    pub queue_depth: usize,
    pub queue_capacity: usize,
    pub file_bytes: u64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecorderCreateRequest {
    pub name: String,
    pub format: AudioFormat,
    pub position: [f32; 2],
    pub recording_dir: Option<PathBuf>,
    pub capacity_frames: usize,
}

impl Default for RecorderCreateRequest {
    fn default() -> Self {
        Self {
            name: "Recorder".into(),
            format: AudioFormat::new(48_000, 2),
            position: [260.0, 180.0],
            recording_dir: None,
            capacity_frames: 12_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecorderInstance {
    pub id: RecorderId,
    pub node_id: NodeId,
    pub input_port: PortId,
    pub status: RecorderStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecorderResult {
    pub id: RecorderId,
    pub temporary_path: PathBuf,
    pub elapsed_frames: u64,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames_written: u64,
    pub dropped_frames: u64,
    pub file_bytes: u64,
}

/// Recorder lifecycle is separate from graph topology. A backend can expose a
/// recorder node and still use the default Unsupported answers until it has a
/// native writer integration.
pub trait RecorderDriver {
    fn supports_recorders(&self) -> bool {
        false
    }

    fn create_recorder(
        &mut self,
        _request: RecorderCreateRequest,
    ) -> BackendResult<RecorderInstance> {
        Err(BackendError::unsupported(
            "recorder nodes are not available for this backend",
        ))
    }

    fn remove_recorder(&mut self, _id: RecorderId) -> BackendResult<()> {
        Err(BackendError::unsupported(
            "recorder nodes are not available for this backend",
        ))
    }

    fn start_recording(&mut self, _id: RecorderId) -> BackendResult<()> {
        Err(BackendError::unsupported(
            "recording is not available for this backend",
        ))
    }

    fn stop_recording(&mut self, _id: RecorderId) -> BackendResult<RecorderResult> {
        Err(BackendError::unsupported(
            "recording is not available for this backend",
        ))
    }

    /// Copy a finalized temporary recording to a user-selected destination.
    /// Backends keep ownership of the recorder node so saving does not remove
    /// its graph destination or make a subsequent recording impossible.
    fn save_recording(
        &mut self,
        _id: RecorderId,
        _destination: &std::path::Path,
    ) -> BackendResult<std::path::PathBuf> {
        Err(BackendError::unsupported(
            "saving recordings is not available for this backend",
        ))
    }

    fn request_stop_recording(&mut self, _id: RecorderId) -> BackendResult<()> {
        Err(BackendError::unsupported(
            "recording is not available for this backend",
        ))
    }

    fn discard_recording(&mut self, _id: RecorderId) -> BackendResult<()> {
        Err(BackendError::unsupported(
            "discarding recordings is not available for this backend",
        ))
    }

    /// Return the backend-authoritative runtime identity for a recorder. A
    /// native stream may be recreated after saving or discarding, so its graph
    /// node and input-port IDs are not guaranteed to remain unchanged even
    /// though the public [`RecorderId`] does.
    fn recorder_instance(&self, _id: RecorderId) -> BackendResult<RecorderInstance> {
        Err(BackendError::unsupported(
            "recording is not available for this backend",
        ))
    }

    fn recorder_status(&self, _id: RecorderId) -> BackendResult<RecorderStatus> {
        Err(BackendError::unsupported(
            "recording is not available for this backend",
        ))
    }

    /// Poll a non-blocking stop/finalization operation. Empty is a normal
    /// answer while the writer drains its bounded queue.
    fn poll_recording(&mut self, _id: RecorderId) -> BackendResult<Option<RecorderResult>> {
        Ok(None)
    }
}
