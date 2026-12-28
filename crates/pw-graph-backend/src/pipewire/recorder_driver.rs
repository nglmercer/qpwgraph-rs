//! Recorder lifecycle, stream recovery and recording file ownership.

use super::*;

use super::recorder::RecorderHandle;
use crate::router::{
    replace_recording_preserving_source, RecorderWriterState, DEFAULT_RECORDER_CAPACITY_MS,
};
use std::fs;

pub(super) struct NativeRecorder {
    request: RecorderCreateRequest,
    instance: RecorderInstance,
    /// A restart can lose the native PipeWire stream after the old one has
    /// been destroyed. Keep the stable recorder record even in that degraded
    /// state so callers never observe a spurious "unknown recorder" ID.
    pub(super) handle: Option<RecorderHandle>,
}

impl NativeRecorder {
    fn finish_take(&mut self, result: crate::router::RecorderResult) -> RecorderResult {
        let status = &mut self.instance.status;
        status.state = RecorderState::Unsaved;
        status.writer_state = RecorderWriterState::Finished;
        status.elapsed_frames = result.frames_written;
        status.frames_written = result.frames_written;
        status.dropped_frames = result.dropped_frames;
        status.file_bytes = result.file_bytes;
        status.temporary_path = Some(result.temporary_path.clone());
        RecorderResult {
            id: self.instance.id,
            temporary_path: result.temporary_path,
            elapsed_frames: result.frames_written,
            sample_rate: self.request.format.sample_rate,
            channels: self.request.format.channels,
            frames_written: result.frames_written,
            dropped_frames: result.dropped_frames,
            file_bytes: result.file_bytes,
        }
    }
}

/// A stream can appear in the registry before its first audio port.
fn recorder_input(graph: &Graph, name: &str) -> Option<(NodeId, Option<PortId>)> {
    let node = graph.nodes.values().find(|node| node.name == name)?;
    let port = node.ports.iter().copied().find(|id| {
        graph
            .port(*id)
            .is_some_and(|port| port.direction.is_sink() && port.port_type == PortType::Audio)
    });
    Some((node.id, port))
}

impl PipewireDriver {
    /// Both creation and restart use the same stream and publication policy.
    /// The caller owns cleanup on failure and restoration of any previous take.
    fn publish_recorder_locked(
        &mut self,
        id: RecorderId,
        request: &RecorderCreateRequest,
        name: &str,
        final_path: Option<std::path::PathBuf>,
        label: &str,
    ) -> BackendResult<RecorderInstance> {
        let capacity = request.capacity_frames.max(
            (usize::try_from(request.format.sample_rate)
                .unwrap_or(48_000)
                .saturating_mul(DEFAULT_RECORDER_CAPACITY_MS as usize)
                / 1_000)
                .max(1),
        );
        let handle = RecorderHandle::create(
            self.core()?,
            name.to_owned(),
            request.format,
            request.recording_dir.as_deref(),
            capacity,
        )?;
        let temporary_path = handle.writer.temporary_path().to_owned();
        self.recorders.insert(
            id,
            NativeRecorder {
                request: request.clone(),
                instance: RecorderInstance {
                    id,
                    node_id: NodeId(0),
                    input_port: PortId(0),
                    status: RecorderStatus {
                        id,
                        state: RecorderState::Idle,
                        writer_state: RecorderWriterState::Starting,
                        sample_rate: request.format.sample_rate,
                        channels: request.format.channels,
                        temporary_path: Some(temporary_path),
                        final_path,
                        queue_capacity: capacity,
                        ..RecorderStatus::default()
                    },
                },
                handle: Some(handle),
            },
        );

        self.wait_for_publication(|driver| {
            matches!(recorder_input(&driver.graph, name), Some((_, Some(_))))
        })?;
        let (node_id, port) = recorder_input(&self.graph, name).ok_or_else(|| {
            BackendError::native(format!("PipeWire did not publish the {label} node"))
        })?;
        let input_port = port.ok_or_else(|| {
            BackendError::native(format!("PipeWire did not publish the {label} input port"))
        })?;
        let recorder = self
            .recorders
            .get_mut(&id)
            .expect("recorder inserted before publication");
        recorder.instance.node_id = node_id;
        recorder.instance.input_port = input_port;
        Ok(recorder.instance.clone())
    }

    fn retain_failed_recorder(
        &mut self,
        id: RecorderId,
        mut instance: RecorderInstance,
        request: RecorderCreateRequest,
        message: impl Into<String>,
    ) {
        instance.status.state = RecorderState::Error;
        instance.status.writer_state = RecorderWriterState::Error;
        instance.status.error = Some(message.into());
        self.recorders.insert(
            id,
            NativeRecorder {
                request,
                instance,
                handle: None,
            },
        );
    }

    fn abort_recorder_restart(
        &mut self,
        id: RecorderId,
        instance: &RecorderInstance,
        request: &RecorderCreateRequest,
        error: BackendError,
    ) -> BackendError {
        self.recorders.remove(&id);
        let _ = self.roundtrip_locked();
        let _ = self.rebuild_graph_locked();
        self.retain_failed_recorder(id, instance.clone(), request.clone(), error.to_string());
        error
    }

    /// Recreate a finished recorder stream and keep its graph destination
    /// usable for another take. PipeWire stream writers are deliberately
    /// single-use: once the WAV worker has finalized, its sink cannot be
    /// swapped from outside the realtime callback. Replacing the stream on
    /// the control side gives the next take a fresh bounded sink while the
    /// stable Rust recorder ID, name, position, and incoming graph edges are
    /// retained.
    ///
    /// The caller must hold the ThreadLoop lock.
    fn restart_recorder_locked(
        &mut self,
        id: RecorderId,
        final_path: Option<std::path::PathBuf>,
        remove_old_path: bool,
    ) -> BackendResult<Option<String>> {
        let old = self
            .recorders
            .remove(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        let old_instance = old.instance.clone();
        let old_node_id = old.instance.node_id;
        let old_input = old.instance.input_port;
        let incoming: Vec<PortKey> = self
            .graph
            .links
            .values()
            .filter(|link| link.input_port == old_input)
            .filter_map(|link| self.graph.port_key(link.output_port))
            .collect();
        let name = old
            .handle
            .as_ref()
            .map(|handle| handle.name.clone())
            .unwrap_or_else(|| format!("{RECORDER_NODE_PREFIX} {id}"));
        let request = old.request.clone();
        let position = self
            .positions
            .get(&old_node_id)
            .copied()
            .unwrap_or(request.position);
        let old_path = old
            .handle
            .as_ref()
            .map(|handle| handle.writer.temporary_path().to_owned())
            .or_else(|| old.instance.status.temporary_path.clone());
        drop(old);

        // Let PipeWire observe destruction before publishing another stream
        // with the same node.name. This also removes links touching the old
        // global port from the next graph snapshot.
        if let Err(error) = self.roundtrip_locked() {
            return Err(self.abort_recorder_restart(id, &old_instance, &request, error));
        }
        if let Err(error) = self.rebuild_graph_locked() {
            return Err(self.abort_recorder_restart(id, &old_instance, &request, error));
        }

        let instance = self
            .publish_recorder_locked(id, &request, &name, final_path, "restarted recorder")
            .map_err(|error| self.abort_recorder_restart(id, &old_instance, &request, error))?;
        let node_id = instance.node_id;
        let input_port = instance.input_port;
        self.positions.remove(&old_node_id);
        self.positions.insert(node_id, position);
        if let Some(node) = self.graph.nodes.get_mut(&node_id) {
            node.position = position;
        }

        // Stream destruction removes the native links. Recreate them from
        // stable source keys where the source is still present; a vanished
        // source is intentionally skipped and will not produce a phantom
        // connection in the graph.
        let mut warnings = Vec::new();
        for output_key in incoming {
            let Some(output) = self.graph.resolve_port_key(&output_key) else {
                warnings.push("a source disappeared before it could be reconnected".into());
                continue;
            };
            if let Err(error) = self.connect_locked(output, input_port) {
                warnings.push(format!("a source could not be reconnected: {error}"));
            }
        }
        if remove_old_path {
            if let Some(old_path) = old_path.filter(|path| path.exists()) {
                if let Err(error) = fs::remove_file(old_path) {
                    warnings.push(format!("temporary recording cleanup failed: {error}"));
                }
            }
        }
        Ok(warning_text(warnings))
    }
}

impl RecorderDriver for PipewireDriver {
    fn supports_recorders(&self) -> bool {
        true
    }

    fn create_recorder(
        &mut self,
        request: RecorderCreateRequest,
    ) -> BackendResult<RecorderInstance> {
        let id = self
            .recorders
            .keys()
            .next_back()
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
        let name = format!("{RECORDER_NODE_PREFIX} {id}");
        self.with_loop(|driver| {
            let result = driver.publish_recorder_locked(id, &request, &name, None, "recorder");
            if result.is_err() {
                driver.recorders.remove(&id);
            }
            result
        })
    }

    fn remove_recorder(&mut self, id: RecorderId) -> BackendResult<()> {
        let state = self
            .recorders
            .get(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        if state.instance.status.state == RecorderState::Recording {
            return Err(BackendError::native(
                "stop or discard the recording before removing its node",
            ));
        }
        if matches!(
            state.instance.status.state,
            RecorderState::Unsaved | RecorderState::Error
        ) && state.instance.status.temporary_path.is_some()
        {
            return Err(BackendError::native(
                "save or explicitly discard the pending recording before removing its node",
            ));
        }
        self.with_loop(|driver| {
            let recorder = driver
                .recorders
                .remove(&id)
                .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
            let path = recorder
                .handle
                .as_ref()
                .map(|handle| handle.writer.temporary_path().to_owned())
                .or_else(|| recorder.instance.status.temporary_path.clone());
            drop(recorder);
            if let Some(path) = path {
                if path.exists() {
                    std::fs::remove_file(path)
                        .map_err(|error| BackendError::native(error.to_string()))?;
                }
            }
            driver.sync()?;
            Ok(())
        })
    }

    fn start_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        let (state, writer_state, final_path) = self
            .recorders
            .get(&id)
            .map(|recorder| {
                (
                    recorder.instance.status.state,
                    recorder
                        .handle
                        .as_ref()
                        .map(|handle| handle.status().writer_state)
                        .unwrap_or(recorder.instance.status.writer_state),
                    recorder.instance.status.final_path.clone(),
                )
            })
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        if state == RecorderState::Recording {
            return Err(BackendError::native("recorder is already recording"));
        }
        if state != RecorderState::Idle {
            return Err(BackendError::native(
                "save or discard the pending recording before starting again",
            ));
        }
        if writer_state != RecorderWriterState::Starting
            || self
                .recorders
                .get(&id)
                .and_then(|recorder| recorder.handle.as_ref())
                .is_none()
        {
            self.with_loop(|driver| {
                let warning = driver.restart_recorder_locked(id, final_path, true)?;
                let recorder = driver
                    .recorders
                    .get_mut(&id)
                    .expect("restarted recorder was inserted before resuming");
                let Some(handle) = recorder.handle.as_mut() else {
                    return Err(BackendError::native(
                        "PipeWire recorder stream is unavailable after restart",
                    ));
                };
                if let Err(error) = handle.resume() {
                    recorder.instance.status.state = RecorderState::Error;
                    recorder.instance.status.error = Some(error.to_string());
                    return Err(error);
                }
                recorder.instance.status.state = RecorderState::Recording;
                recorder.instance.status.writer_state = RecorderWriterState::Recording;
                recorder.instance.status.final_path = None;
                recorder.instance.status.error = warning;
                Ok(())
            })
        } else {
            let recorder = self
                .recorders
                .get_mut(&id)
                .expect("recorder was checked above");
            let Some(handle) = recorder.handle.as_mut() else {
                return Err(BackendError::native(
                    "PipeWire recorder stream is unavailable",
                ));
            };
            if let Err(error) = handle.resume() {
                recorder.instance.status.state = RecorderState::Error;
                recorder.instance.status.error = Some(error.to_string());
                return Err(error);
            }
            recorder.instance.status.state = RecorderState::Recording;
            recorder.instance.status.writer_state = RecorderWriterState::Recording;
            recorder.instance.status.final_path = None;
            recorder.instance.status.error = None;
            Ok(())
        }
    }

    fn request_stop_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        let recorder = self
            .recorders
            .get_mut(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        if recorder.instance.status.state != RecorderState::Recording {
            return Err(BackendError::native("recorder is not recording"));
        }
        let Some(handle) = recorder.handle.as_mut() else {
            return Err(BackendError::native(
                "PipeWire recorder stream is unavailable",
            ));
        };
        handle.request_stop()?;
        // The writer drains asynchronously. Keep the public state as
        // Recording until poll_recording observes the finalized result, so
        // the UI cannot offer Save while the `.part` header is still open.
        Ok(())
    }

    fn stop_recording(&mut self, id: RecorderId) -> BackendResult<RecorderResult> {
        let recorder = self
            .recorders
            .get_mut(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        if recorder.instance.status.state != RecorderState::Recording {
            return Err(BackendError::native("recorder is not recording"));
        }
        let Some(handle) = recorder.handle.as_mut() else {
            return Err(BackendError::native(
                "PipeWire recorder stream is unavailable",
            ));
        };
        let result = match handle.stop() {
            Ok(result) => result,
            Err(error) => {
                recorder.instance.status.state = RecorderState::Error;
                recorder.instance.status.error = Some(error.to_string());
                return Err(error);
            }
        };
        Ok(recorder.finish_take(result))
    }

    fn save_recording(
        &mut self,
        id: RecorderId,
        destination: &std::path::Path,
    ) -> BackendResult<std::path::PathBuf> {
        let recorder = self
            .recorders
            .get(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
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
        if let Err(error) = replace_recording_preserving_source(&source, destination) {
            let message = error.to_string();
            if let Some(recorder) = self.recorders.get_mut(&id) {
                recorder.instance.status.error = Some(message.clone());
            }
            return Err(BackendError::native(message));
        }
        let destination = destination.to_owned();
        let restart = self.with_loop(|driver| {
            driver.restart_recorder_locked(id, Some(destination.clone()), false)
        });
        let mut warnings = Vec::new();
        let reset_succeeded = match restart {
            Ok(warning) => {
                if let Some(warning) = warning {
                    warnings.push(warning);
                }
                true
            }
            Err(error) => {
                warnings.push(format!("recorder reset failed: {error}"));
                false
            }
        };
        if let Err(error) = fs::remove_file(&source) {
            if error.kind() != std::io::ErrorKind::NotFound {
                warnings.push(format!("temporary recording cleanup failed: {error}"));
            }
        }
        let recorder = self
            .recorders
            .get_mut(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        recorder.instance.status.state = RecorderState::Idle;
        recorder.instance.status.final_path = Some(destination.clone());
        recorder.instance.status.temporary_path = None;
        if reset_succeeded {
            recorder.instance.status.writer_state = RecorderWriterState::Starting;
        }
        recorder.instance.status.error = warning_text(warnings);
        Ok(destination)
    }

    fn recorder_status(&self, id: RecorderId) -> BackendResult<RecorderStatus> {
        let recorder = self
            .recorders
            .get(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        let mut status = recorder.instance.status.clone();
        if let Some(handle) = recorder.handle.as_ref() {
            let diagnostics = handle.status();
            status.elapsed_frames = diagnostics.frames_written;
            status.frames_written = diagnostics.frames_written;
            status.dropped_frames = diagnostics.dropped_frames;
            status.queue_depth = diagnostics.queue_depth;
            status.queue_capacity = diagnostics.queue_capacity;
            status.file_bytes = diagnostics.file_bytes;
            status.error = diagnostics.last_error.or(status.error);
            status.writer_state = diagnostics.writer_state;
            if diagnostics.writer_state == RecorderWriterState::Error {
                status.state = RecorderState::Error;
            }
            if let Some(error) = handle.failure_message() {
                status.state = RecorderState::Error;
                status.error = Some(error.into());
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
        let recorder = self
            .recorders
            .get_mut(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        if recorder.instance.status.state != RecorderState::Recording {
            return Ok(None);
        }
        let Some(handle) = recorder.handle.as_mut() else {
            let error = BackendError::native("PipeWire recorder stream is unavailable");
            recorder.instance.status.state = RecorderState::Error;
            recorder.instance.status.error = Some(error.to_string());
            return Err(error);
        };
        let polled = handle.poll();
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
        // Only asynchronous completion clears earlier restart warnings.
        recorder.instance.status.error = None;
        Ok(Some(recorder.finish_take(result)))
    }

    fn discard_recording(&mut self, id: RecorderId) -> BackendResult<()> {
        let state = self
            .recorders
            .get(&id)
            .ok_or_else(|| BackendError::native(format!("unknown recorder {id}")))?;
        if state.instance.status.state == RecorderState::Recording {
            return Err(BackendError::native(
                "stop the recorder before discarding it",
            ));
        }
        self.with_loop(|driver| {
            let warning = driver.restart_recorder_locked(id, None, true)?;
            let recorder = driver
                .recorders
                .get_mut(&id)
                .expect("restarted recorder was inserted before discard");
            recorder.instance.status.state = RecorderState::Idle;
            recorder.instance.status.writer_state = RecorderWriterState::Starting;
            recorder.instance.status.temporary_path = None;
            recorder.instance.status.final_path = None;
            recorder.instance.status.error = warning;
            Ok(())
        })?;
        Ok(())
    }
}

fn warning_text(warnings: Vec<String>) -> Option<String> {
    (!warnings.is_empty()).then(|| warnings.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_requires_the_recorders_own_audio_input() {
        let mut graph = Graph::default();
        let id = NodeId(11);
        assert_eq!(recorder_input(&graph, "take"), None);
        graph
            .add_node(Node::new(id, "take", NodeType::Recorder))
            .unwrap();
        graph
            .add_port(Port::new(
                PortId(1),
                id,
                "out",
                Direction::Source,
                PortType::Audio,
            ))
            .unwrap();
        graph
            .add_port(Port::new(
                PortId(2),
                id,
                "video",
                Direction::Sink,
                PortType::Video,
            ))
            .unwrap();
        assert_eq!(recorder_input(&graph, "take"), Some((id, None)));
        graph
            .add_port(Port::new(
                PortId(3),
                id,
                "in",
                Direction::Sink,
                PortType::Audio,
            ))
            .unwrap();
        assert_eq!(recorder_input(&graph, "take"), Some((id, Some(PortId(3)))));
    }
}
