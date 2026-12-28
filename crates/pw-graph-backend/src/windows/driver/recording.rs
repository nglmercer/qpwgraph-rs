//! Keep recorder links stable while swapping the bounded writer for each take.

use super::*;
use crate::router::{
    replace_recording_preserving_source, RecorderSink, RecorderWriter, RecorderWriterState,
    DEFAULT_RECORDER_CAPACITY_MS,
};
use std::fs;
use std::path::{Path, PathBuf};

impl WindowsAudioDriver {
    fn recorder_directory(request: &RecorderCreateRequest) -> PathBuf {
        request.recording_dir.clone().unwrap_or_else(|| {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("qpwgraph-rs")
                .join("recordings")
        })
    }

    fn recorder_capacity(request: &RecorderCreateRequest) -> usize {
        let default_capacity = usize::try_from(request.format.sample_rate)
            .unwrap_or(48_000)
            .saturating_mul(DEFAULT_RECORDER_CAPACITY_MS as usize)
            / 1_000;
        request.capacity_frames.max(default_capacity.max(1))
    }

    fn start_paused_recorder_writer(
        request: &RecorderCreateRequest,
    ) -> BackendResult<(RecorderSink, RecorderWriter)> {
        RecorderWriter::start_pending_paused(
            Self::recorder_directory(request),
            request.format,
            Self::recorder_capacity(request),
        )
        .map_err(|error| BackendError::native(error.to_string()))
    }

    /// The old writer stays installed until the replacement sink is live.
    /// A rejected paused writer cleans up its own empty placeholder on drop.
    fn reset_recorder_writer(&mut self, id: RecorderId) -> BackendResult<PathBuf> {
        let recorder = self
            .recorders
            .get_mut(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        let routing = self
            .routing
            .as_mut()
            .ok_or_else(|| BackendError::native("Windows recorder router is unavailable"))?;
        let (sink, writer) = Self::start_paused_recorder_writer(&recorder.request)?;
        routing.replace_recorder_sink(recorder.instance.input_port, sink)?;
        let old_path = recorder.writer.temporary_path().to_owned();
        recorder.writer = writer;
        Ok(old_path)
    }

    fn active_recorder(&mut self, id: RecorderId) -> BackendResult<&mut NativeRecorder> {
        let recorder = self
            .recorders
            .get_mut(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        if recorder.instance.status.state != RecorderState::Recording {
            return Err(BackendError::native("recorder is not recording"));
        }
        Ok(recorder)
    }
}

impl RecorderDriver for WindowsAudioDriver {
    fn supports_recorders(&self) -> bool {
        true
    }

    fn create_recorder(
        &mut self,
        request: RecorderCreateRequest,
    ) -> BackendResult<RecorderInstance> {
        if request.format != WINDOWS_RECORDER_FORMAT {
            return Err(BackendError::unsupported(
                "Windows recording currently supports 48 kHz stereo float32 WAV only",
            ));
        }

        let id = self
            .recorders
            .keys()
            .next_back()
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
        let node_id = NodeId(graph_id(recorder_node_local_id(id)));
        let input_port = PortId(graph_id(recorder_port_local_id(id)));
        let name = if request.name.trim().is_empty() {
            format!("Recorder {id}")
        } else {
            request.name.clone()
        };
        let capacity = Self::recorder_capacity(&request);
        let (sink, writer) = Self::start_paused_recorder_writer(&request)?;

        if self.routing.is_none() {
            self.routing = Some(WindowsRouting::start()?);
        }
        let routing = self.routing.as_mut().expect("routing was just started");
        routing.add_recorder_sink(input_port, sink)?;

        let instance = RecorderInstance {
            id,
            node_id,
            input_port,
            status: RecorderStatus {
                id,
                state: RecorderState::Idle,
                writer_state: RecorderWriterState::Starting,
                sample_rate: request.format.sample_rate,
                channels: request.format.channels,
                temporary_path: Some(writer.temporary_path().to_owned()),
                queue_capacity: capacity,
                ..RecorderStatus::default()
            },
        };
        if let Err(error) = draw_recorder(&mut self.graph, &instance, &name, request.position) {
            self.graph.ports.remove(&input_port);
            self.graph.nodes.remove(&node_id);
            let _ = routing.remove_recorder_sink(input_port);
            return Err(error);
        }
        self.positions.insert(node_id, request.position);
        self.recorders.insert(
            id,
            NativeRecorder {
                request,
                instance: instance.clone(),
                writer,
            },
        );
        Ok(instance)
    }

    fn remove_recorder(&mut self, id: RecorderId) -> BackendResult<()> {
        let recorder = self
            .recorders
            .get(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        let state = recorder.instance.status.state;
        if state == RecorderState::Recording {
            return Err(BackendError::native(
                "stop or discard the recording before removing its node",
            ));
        }
        if matches!(state, RecorderState::Unsaved | RecorderState::Error)
            && recorder.instance.status.temporary_path.is_some()
        {
            return Err(BackendError::native(
                "save or explicitly discard the pending recording before removing its node",
            ));
        }
        let input_port = recorder.instance.input_port;
        let node_id = recorder.instance.node_id;

        let links: Vec<LinkId> = self
            .routing
            .as_ref()
            .map(|routing| {
                routing
                    .links()
                    .filter(|link| link.input_port == input_port)
                    .map(|link| link.id)
                    .collect()
            })
            .unwrap_or_default();
        for link_id in links {
            self.disconnect(link_id)?;
        }
        if let Some(routing) = self.routing.as_mut() {
            routing.remove_recorder_sink(input_port)?;
        }

        let mut recorder = self
            .recorders
            .remove(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        let temporary_path = recorder.writer.temporary_path().to_owned();
        if !matches!(
            recorder.writer.status().writer_state,
            RecorderWriterState::Finished
        ) {
            let _ = recorder.writer.finish();
        }
        drop(recorder);
        if temporary_path.exists() {
            fs::remove_file(temporary_path)
                .map_err(|error| BackendError::native(error.to_string()))?;
        }
        self.graph
            .links
            .retain(|_, link| link.input_port != input_port);
        self.graph.ports.remove(&input_port);
        self.graph.nodes.remove(&node_id);
        self.positions.remove(&node_id);
        Ok(())
    }

    fn start_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        let recorder = self
            .recorders
            .get_mut(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        let state = recorder.instance.status.state;
        if state == RecorderState::Recording {
            return Err(BackendError::native("recorder is already recording"));
        }
        if state != RecorderState::Idle {
            return Err(BackendError::native(
                "save or discard the pending recording before starting again",
            ));
        }

        if recorder.writer.status().writer_state == RecorderWriterState::Starting {
            recorder
                .writer
                .resume()
                .map_err(|error| BackendError::native(error.to_string()))?;
            recorder.instance.status.state = RecorderState::Recording;
            recorder.instance.status.writer_state = RecorderWriterState::Recording;
            recorder.instance.status.final_path = None;
            recorder.instance.status.error = None;
            return Ok(());
        }

        let old_path = self.reset_recorder_writer(id)?;
        let recorder = self
            .recorders
            .get_mut(&id)
            .expect("recorder was checked above");
        let request = &recorder.request;
        let new_path = recorder.writer.temporary_path().to_owned();
        let _ = fs::remove_file(old_path);
        recorder
            .writer
            .resume()
            .map_err(|error| BackendError::native(error.to_string()))?;
        recorder.instance.status = RecorderStatus {
            id,
            state: RecorderState::Recording,
            writer_state: RecorderWriterState::Recording,
            sample_rate: request.format.sample_rate,
            channels: request.format.channels,
            temporary_path: Some(new_path),
            queue_capacity: Self::recorder_capacity(request),
            ..RecorderStatus::default()
        };
        Ok(())
    }

    fn request_stop_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        self.active_recorder(id)?
            .writer
            .request_stop()
            .map_err(|error| BackendError::native(error.to_string()))
    }

    fn stop_recording(&mut self, id: RecorderId) -> BackendResult<RecorderResult> {
        let recorder = self.active_recorder(id)?;
        let result = recorder.writer.finish();
        finish_take(recorder, result)
    }

    fn save_recording(&mut self, id: RecorderId, destination: &Path) -> BackendResult<PathBuf> {
        let recorder = self
            .recorders
            .get_mut(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        let state = recorder.instance.status.state;
        let source = recorder
            .instance
            .status
            .temporary_path
            .clone()
            .ok_or_else(|| BackendError::native("recorder has no pending recording"))?;
        if state == RecorderState::Recording {
            return Err(BackendError::native("stop the recorder before saving it"));
        }
        if state != RecorderState::Unsaved {
            return Err(BackendError::native(
                "recorder has no finished recording to save",
            ));
        }

        // Copy first while the finished writer and its sink are still intact;
        // a failed destination leaves the pending recording untouched.
        if let Err(error) = replace_recording_preserving_source(&source, destination) {
            let message = error.to_string();
            recorder.instance.status.error = Some(message.clone());
            return Err(BackendError::native(message));
        }
        let destination = destination.to_owned();
        let mut warnings = Vec::new();
        // The take is saved even when the next take cannot be armed.
        let replacement = self.reset_recorder_writer(id);
        if let Err(error) = &replacement {
            warnings.push(format!("recorder reset failed: {error}"));
        }
        if let Some(error) = remove_recording_file_warning(&source) {
            warnings.push(error);
        }
        let recorder = self
            .recorders
            .get_mut(&id)
            .expect("recorder was checked above");
        recorder.instance.status.state = RecorderState::Idle;
        recorder.instance.status.final_path = Some(destination.clone());
        recorder.instance.status.writer_state = if replacement.is_ok() {
            RecorderWriterState::Starting
        } else {
            recorder.writer.status().writer_state
        };
        recorder.instance.status.temporary_path = None;
        recorder.instance.status.error = (!warnings.is_empty()).then(|| warnings.join("; "));
        Ok(destination)
    }

    fn recorder_status(&self, id: RecorderId) -> BackendResult<RecorderStatus> {
        let recorder = self
            .recorders
            .get(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        let diagnostics = recorder.writer.status();
        let mut status = recorder.instance.status.clone();
        status.elapsed_frames = diagnostics.frames_written;
        status.frames_written = diagnostics.frames_written;
        status.dropped_frames = diagnostics.dropped_frames;
        status.queue_depth = diagnostics.queue_depth;
        status.queue_capacity = diagnostics.queue_capacity;
        status.file_bytes = diagnostics.file_bytes;
        status.error = diagnostics.last_error.or(status.error);
        status.writer_state = diagnostics.writer_state;
        if status.temporary_path.is_some()
            || matches!(
                status.state,
                RecorderState::Recording | RecorderState::Unsaved
            )
        {
            status.temporary_path = Some(diagnostics.temporary_path);
        }
        if diagnostics.writer_state == RecorderWriterState::Error {
            status.state = RecorderState::Error;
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
        let recorder = self
            .recorders
            .get_mut(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        if recorder.instance.status.state != RecorderState::Recording {
            return Ok(None);
        }
        let Some(result) = recorder.writer.poll().transpose() else {
            return Ok(None);
        };
        finish_take(recorder, result).map(Some)
    }

    fn discard_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        let recorder = self
            .recorders
            .get(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        if recorder.instance.status.state == RecorderState::Recording {
            return Err(BackendError::native(
                "stop the recorder before discarding it",
            ));
        }

        let old_path = self.reset_recorder_writer(id)?;
        let recorder = self
            .recorders
            .get_mut(&id)
            .expect("recorder was checked above");
        let request = &recorder.request;
        let warning = remove_recording_file_warning(&old_path);
        recorder.instance.status = RecorderStatus {
            id,
            state: RecorderState::Idle,
            writer_state: RecorderWriterState::Starting,
            sample_rate: request.format.sample_rate,
            channels: request.format.channels,
            error: warning,
            ..RecorderStatus::default()
        };
        Ok(())
    }
}

fn finish_take(
    recorder: &mut NativeRecorder,
    result: Result<crate::router::RecorderResult, crate::router::RecorderError>,
) -> BackendResult<RecorderResult> {
    let status = &mut recorder.instance.status;
    let raw = result.map_err(|error| {
        let message = error.to_string();
        status.state = RecorderState::Error;
        status.error = Some(message.clone());
        BackendError::native(message)
    })?;
    let request = &recorder.request;
    let result = RecorderResult {
        id: recorder.instance.id,
        temporary_path: raw.temporary_path,
        elapsed_frames: raw.frames_written,
        sample_rate: request.format.sample_rate,
        channels: request.format.channels,
        frames_written: raw.frames_written,
        dropped_frames: raw.dropped_frames,
        file_bytes: raw.file_bytes,
    };
    status.elapsed_frames = result.elapsed_frames;
    status.frames_written = result.frames_written;
    status.dropped_frames = result.dropped_frames;
    status.file_bytes = result.file_bytes;
    status.sample_rate = result.sample_rate;
    status.channels = result.channels;
    status.temporary_path = Some(result.temporary_path.clone());
    status.error = None;
    status.writer_state = RecorderWriterState::Finished;
    status.state = RecorderState::Unsaved;
    Ok(result)
}

fn remove_recording_file_warning(path: &Path) -> Option<String> {
    match fs::remove_file(path) {
        Ok(()) => None,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => Some(format!("temporary recording cleanup failed: {error}")),
    }
}
