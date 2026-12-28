//! Recorder IDs belong to the sole active session. The session backend
//! validates them against its own registry, including restored recordings.
use super::*;
use pw_graph_backend::{
    RecorderCreateRequest, RecorderId, RecorderInstance, RecorderResult, RecorderStatus,
};
use std::path::{Path, PathBuf};

impl RecorderDriver for CompositeDriver {
    fn supports_recorders(&self) -> bool {
        self.session().is_some_and(|d| d.supports_recorders())
    }

    fn create_recorder(
        &mut self,
        request: RecorderCreateRequest,
    ) -> BackendResult<RecorderInstance> {
        self.mutate_session(|d| d.create_recorder(request))
    }

    fn remove_recorder(&mut self, id: RecorderId) -> BackendResult<()> {
        self.mutate_session(|d| d.remove_recorder(id))
    }

    fn start_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        self.mutate_session(|d| d.start_recording(id))
    }

    fn request_stop_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        self.require_session()?.request_stop_recording(id)
    }

    fn stop_recording(&mut self, id: RecorderId) -> BackendResult<RecorderResult> {
        self.require_session()?.stop_recording(id)
    }

    fn save_recording(&mut self, id: RecorderId, destination: &Path) -> BackendResult<PathBuf> {
        self.mutate_session(|d| d.save_recording(id, destination))
    }

    fn recorder_status(&self, id: RecorderId) -> BackendResult<RecorderStatus> {
        self.session()
            .ok_or_else(|| Self::unsupported("recorder backend is unavailable"))?
            .recorder_status(id)
    }

    fn recorder_instance(&self, id: RecorderId) -> BackendResult<RecorderInstance> {
        self.session()
            .ok_or_else(|| Self::unsupported("recorder backend is unavailable"))?
            .recorder_instance(id)
    }

    fn poll_recording(&mut self, id: RecorderId) -> BackendResult<Option<RecorderResult>> {
        self.require_session()?.poll_recording(id)
    }

    fn discard_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        self.mutate_session(|d| d.discard_recording(id))
    }
}
