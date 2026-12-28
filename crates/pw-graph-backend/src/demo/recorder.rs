//! Demo recorder lifecycle using the same pending-file writer as live recording.

use super::DemoDriver;
use crate::api::{
    BackendError, BackendResult, RecorderCreateRequest, RecorderDriver, RecorderId,
    RecorderInstance, RecorderResult, RecorderState, RecorderStatus,
};
use pw_graph_core::{Direction, Node, NodeType, Port, PortId, PortType};
use std::path::PathBuf;

use crate::router::{
    save_recording as save_recording_file, RecorderSink, RecorderWriter,
    DEFAULT_RECORDER_CAPACITY_MS,
};

pub(super) struct DemoRecorder {
    instance: RecorderInstance,
    request: RecorderCreateRequest,
    sink: Option<RecorderSink>,
    writer: Option<RecorderWriter>,
}

fn idle_status(id: RecorderId, request: &RecorderCreateRequest) -> RecorderStatus {
    RecorderStatus {
        id,
        state: RecorderState::Idle,
        writer_state: crate::router::RecorderWriterState::Starting,
        sample_rate: request.format.sample_rate,
        channels: request.format.channels,
        ..RecorderStatus::default()
    }
}

impl DemoRecorder {
    fn finished(&mut self, result: crate::router::RecorderResult) -> RecorderResult {
        let result = RecorderResult {
            id: self.instance.id,
            temporary_path: result.temporary_path,
            elapsed_frames: result.frames_written,
            sample_rate: self.request.format.sample_rate,
            channels: self.request.format.channels,
            frames_written: result.frames_written,
            dropped_frames: result.dropped_frames,
            file_bytes: result.file_bytes,
        };
        self.instance.status.state = RecorderState::Unsaved;
        self.instance.status.writer_state = crate::router::RecorderWriterState::Finished;
        self.instance.status.elapsed_frames = result.elapsed_frames;
        self.instance.status.frames_written = result.frames_written;
        self.instance.status.dropped_frames = result.dropped_frames;
        self.instance.status.file_bytes = result.file_bytes;
        self.instance.status.temporary_path = Some(result.temporary_path.clone());

        result
    }
}

impl DemoDriver {
    fn recorder_mut(&mut self, id: RecorderId) -> BackendResult<&mut DemoRecorder> {
        self.recorders
            .get_mut(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))
    }
}

impl RecorderDriver for DemoDriver {
    fn supports_recorders(&self) -> bool {
        true
    }

    fn create_recorder(
        &mut self,
        request: RecorderCreateRequest,
    ) -> BackendResult<RecorderInstance> {
        let id = self.next_recorder_id;
        self.next_recorder_id = self.next_recorder_id.saturating_add(1);

        let node_id = self.available_node_id();
        let input_port = PortId(self.resource_id());
        let name = if request.name.trim().is_empty() {
            format!("Recorder {id}")
        } else {
            request.name.clone()
        };
        let mut node = Node::new(node_id, name, NodeType::Recorder);
        node.position = request.position;

        self.add_media_node(
            node,
            [Port::new(
                input_port,
                node_id,
                "record",
                Direction::Sink,
                PortType::Audio,
            )],
        )?;
        let status = idle_status(id, &request);
        let instance = RecorderInstance {
            id,
            node_id,
            input_port,
            status,
        };
        self.recorders.insert(
            id,
            DemoRecorder {
                instance: instance.clone(),
                request,
                sink: None,
                writer: None,
            },
        );
        Ok(instance)
    }

    fn remove_recorder(&mut self, id: RecorderId) -> BackendResult<()> {
        let recorder = self
            .recorders
            .get(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        if recorder.instance.status.state == RecorderState::Recording {
            return Err(BackendError::native(
                "stop or discard the recording before removing its node",
            ));
        }
        if recorder.instance.status.temporary_path.is_some()
            && matches!(
                recorder.instance.status.state,
                RecorderState::Unsaved | RecorderState::Error
            )
        {
            return Err(BackendError::native(
                "save or explicitly discard the pending recording before removing its node",
            ));
        }
        let recorder = self
            .recorders
            .remove(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;

        self.remove_media_node(recorder.instance.node_id);
        Ok(())
    }

    fn start_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        let recorder = self.recorder_mut(id)?;
        let directory = recorder
            .request
            .recording_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("qpwgraph-rs-recordings"));
        if recorder.instance.status.state == RecorderState::Recording {
            return Err(BackendError::native("recorder is already recording"));
        }
        if recorder.instance.status.state != RecorderState::Idle {
            return Err(BackendError::native(
                "save or discard the pending recording before starting again",
            ));
        }
        let capacity = recorder.request.capacity_frames.max(
            (usize::try_from(recorder.request.format.sample_rate)
                .unwrap_or(48_000)
                .saturating_mul(DEFAULT_RECORDER_CAPACITY_MS as usize)
                / 1_000)
                .max(1),
        );
        let (sink, writer) =
            RecorderWriter::start_pending(directory, recorder.request.format, capacity)
                .map_err(|error| BackendError::native(error.to_string()))?;
        let path = writer.temporary_path().to_owned();
        recorder.sink = Some(sink);
        recorder.writer = Some(writer);

        recorder.instance.status = RecorderStatus {
            id,
            state: RecorderState::Recording,
            writer_state: crate::router::RecorderWriterState::Recording,
            sample_rate: recorder.request.format.sample_rate,
            channels: recorder.request.format.channels,
            temporary_path: Some(path),
            queue_capacity: capacity,
            ..RecorderStatus::default()
        };
        Ok(())
    }

    fn request_stop_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        let recorder = self.recorder_mut(id)?;
        if recorder.instance.status.state != RecorderState::Recording {
            return Err(BackendError::native("recorder is not recording"));
        }
        recorder
            .writer
            .as_mut()
            .ok_or_else(|| BackendError::native("recorder is not recording"))?
            .request_stop()
            .map_err(|error| BackendError::native(error.to_string()))
    }

    fn stop_recording(&mut self, id: RecorderId) -> BackendResult<RecorderResult> {
        let recorder = self.recorder_mut(id)?;
        let writer = recorder
            .writer
            .as_mut()
            .ok_or_else(|| BackendError::native("recorder is not recording"))?;
        let result = writer
            .finish()
            .map_err(|error| BackendError::native(error.to_string()))?;

        Ok(recorder.finished(result))
    }

    fn save_recording(
        &mut self,
        id: RecorderId,
        destination: &std::path::Path,
    ) -> BackendResult<PathBuf> {
        let recorder = self.recorder_mut(id)?;
        if recorder.instance.status.state == RecorderState::Recording {
            return Err(BackendError::native("stop the recorder before saving it"));
        }
        if recorder.instance.status.state != RecorderState::Unsaved {
            return Err(BackendError::native(
                "recorder has no finished recording to save",
            ));
        }
        let source = recorder
            .instance
            .status
            .temporary_path
            .clone()
            .ok_or_else(|| BackendError::native("recorder has no pending recording"))?;
        if let Some(writer) = recorder.writer.as_mut() {
            if writer.status().writer_state != crate::router::RecorderWriterState::Finished {
                if let Err(error) = writer.finish() {
                    let message = error.to_string();
                    recorder.instance.status.error = Some(message.clone());
                    return Err(BackendError::native(message));
                }
            }
        }
        if let Err(error) = save_recording_file(&source, destination) {
            let message = error.to_string();
            recorder.instance.status.error = Some(message.clone());
            return Err(BackendError::native(message));
        }
        let destination = destination.to_owned();
        recorder.sink = None;
        recorder.writer = None;

        recorder.instance.status.state = RecorderState::Idle;
        recorder.instance.status.writer_state = crate::router::RecorderWriterState::Starting;
        recorder.instance.status.final_path = Some(destination.clone());
        recorder.instance.status.temporary_path = None;
        recorder.instance.status.error = None;
        Ok(destination)
    }

    fn recorder_status(&self, id: RecorderId) -> BackendResult<RecorderStatus> {
        let recorder = self
            .recorders
            .get(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        let mut status = recorder.instance.status.clone();
        if let Some(writer) = recorder.writer.as_ref() {
            let diagnostics = writer.status();
            status.elapsed_frames = diagnostics.frames_written;
            status.frames_written = diagnostics.frames_written;
            status.dropped_frames = diagnostics.dropped_frames;
            status.queue_depth = diagnostics.queue_depth;
            status.queue_capacity = diagnostics.queue_capacity;
            status.file_bytes = diagnostics.file_bytes;
            status.error = diagnostics.last_error.or(status.error);
            status.writer_state = diagnostics.writer_state;
            if diagnostics.writer_state == crate::router::RecorderWriterState::Error {
                status.state = RecorderState::Error;
            }
        }
        Ok(status)
    }

    fn recorder_instance(&self, id: RecorderId) -> BackendResult<RecorderInstance> {
        self.recorders
            .get(&id)
            .map(|recorder| recorder.instance.clone())
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))
    }

    fn poll_recording(&mut self, id: RecorderId) -> BackendResult<Option<RecorderResult>> {
        let recorder = self.recorder_mut(id)?;
        if recorder.instance.status.state != RecorderState::Recording {
            return Ok(None);
        }
        let Some(writer) = recorder.writer.as_mut() else {
            return Ok(None);
        };
        let polled = writer.poll();
        let Some(result) = (match polled {
            Ok(result) => result,
            Err(error) => {
                let message = error.to_string();
                recorder.instance.status.state = RecorderState::Error;
                recorder.instance.status.error = Some(message.clone());
                return Err(BackendError::native(message));
            }
        }) else {
            return Ok(None);
        };

        Ok(Some(recorder.finished(result)))
    }

    fn discard_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        let recorder = self.recorder_mut(id)?;
        if recorder.instance.status.state == RecorderState::Recording {
            return Err(BackendError::native(
                "stop the recorder before discarding it",
            ));
        }
        if let Some(path) = recorder.instance.status.temporary_path.take() {
            if path.exists() {
                std::fs::remove_file(path)
                    .map_err(|error| BackendError::native(error.to_string()))?;
            }
        }
        recorder.sink = None;
        recorder.writer = None;

        recorder.instance.status = idle_status(id, &recorder.request);
        Ok(())
    }
}
