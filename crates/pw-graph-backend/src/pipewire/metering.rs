use super::*;

/// Live meter values shared between PipeWire's realtime data thread and the
/// thread that drives the UI. The callback only performs atomic stores.
#[derive(Debug)]
pub(super) struct MeterReadingState {
    rms_bits: AtomicU32,
    peak_bits: AtomicU32,
    pub(super) format: AtomicU32,
    pub(super) connected: AtomicBool,
    updated_at_ms: AtomicU64,
}

impl Default for MeterReadingState {
    fn default() -> Self {
        Self {
            rms_bits: AtomicU32::new(0),
            peak_bits: AtomicU32::new(0),
            format: AtomicU32::new(AudioFormat::F32LE.as_raw()),
            connected: AtomicBool::new(false),
            updated_at_ms: AtomicU64::new(u64::MAX),
        }
    }
}

impl MeterReadingState {
    pub(super) fn store_levels(&self, rms: f32, peak: f32, at_ms: u64) {
        self.rms_bits.store(rms.to_bits(), Ordering::Relaxed);
        self.peak_bits.store(peak.to_bits(), Ordering::Relaxed);
        self.updated_at_ms.store(at_ms, Ordering::Release);
    }

    pub(super) fn levels(&self, now_ms: u64) -> Option<(f32, f32, u32)> {
        let at_ms = self.updated_at_ms.load(Ordering::Acquire);
        if at_ms == u64::MAX {
            return None;
        }
        let age_ms = now_ms.saturating_sub(at_ms).min(u64::from(u32::MAX)) as u32;
        Some((
            f32::from_bits(self.rms_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.peak_bits.load(Ordering::Relaxed)),
            age_ms,
        ))
    }
}

pub(super) struct MeterCallbackState {
    pub(super) shared: Arc<MeterReadingState>,
    pub(super) epoch: Instant,
}

pub(super) struct MeterHandle {
    channels: u32,
    pub(super) _stream: pw::stream::Stream,
    pub(super) _listener: pw::stream::StreamListener<MeterCallbackState>,
    pub(super) shared: Arc<MeterReadingState>,
}

pub(super) fn elapsed_ms_since(epoch: Instant) -> u64 {
    epoch.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

/// Process callback for the meter stream. It intentionally contains no
/// thread-loop access, locks, allocations, or UI interaction.
pub(super) fn process_meter_buffer(stream: &pw::stream::StreamRef, data: &mut MeterCallbackState) {
    let Some(mut buffer) = stream.dequeue_buffer() else {
        return;
    };
    let format = AudioFormat::from_raw(data.shared.format.load(Ordering::Relaxed));
    if !matches!(
        format,
        AudioFormat::F32LE | AudioFormat::F32BE | AudioFormat::F32P
    ) {
        return;
    }

    let samples = buffer.datas_mut().iter_mut().flat_map(|block| {
        let offset = block.chunk().offset() as usize;
        let size = block.chunk().size() as usize;
        let bytes = block.data().unwrap_or_default();
        let end = offset.saturating_add(size).min(bytes.len());
        bytes
            .get(offset..end)
            .unwrap_or_default()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&word| {
                if format == AudioFormat::F32BE {
                    f32::from_be_bytes(word)
                } else if format == AudioFormat::F32P {
                    f32::from_ne_bytes(word)
                } else {
                    f32::from_le_bytes(word)
                }
            })
    });
    if let Some(level) = qpw_audio::Meter::measure_finite(samples) {
        data.shared.store_levels(
            level.rms.min(1.0),
            level.peak.min(1.0),
            elapsed_ms_since(data.epoch),
        );
    }
}

/// How long a metering stream outlives the last request for it. Without a
/// grace period, minimizing and immediately restoring the window would tear
/// down and rebuild every visible stream.
const METER_LINGER: Duration = Duration::from_secs(5);

/// Sources expose audio directly. Playback sinks use their monitor.
fn can_meter(graph: &Graph, state: &RegistryState, node_id: NodeId) -> bool {
    let Some(node) = graph.node(node_id) else {
        return false;
    };
    let mut has_source = false;
    let mut has_sink = false;
    for port_id in &node.ports {
        let Some(port) = graph.port(*port_id) else {
            continue;
        };
        if port.port_type != PortType::Audio {
            continue;
        }
        has_source |= port.direction.is_source();
        has_sink |= port.direction.is_sink();
    }
    let media_class = state
        .nodes
        .get(&native_node_id(node_id))
        .map(|record| record.media_class.as_str())
        .unwrap_or_default();
    is_measurable_audio_node(media_class, has_source, has_sink)
}

impl PipewireDriver {
    pub(super) fn is_node_measurable(&self, node_id: NodeId) -> bool {
        can_meter(&self.graph, &self.state.lock().unwrap(), node_id)
    }

    /// Check only requested nodes during a UI update. Hold the registry mutex
    /// for metadata lookups and release it before creating any streams.
    pub(super) fn wanted_meter_nodes(&self) -> BTreeSet<NodeId> {
        if self.meter_policy == MeterPolicy::Disabled
            || (self.meter_policy == MeterPolicy::OnDemand && self.meter_requests.is_empty())
        {
            return BTreeSet::new();
        }
        let state = self.state.lock().unwrap();
        let eligible = |&id: &NodeId| can_meter(&self.graph, &state, id);
        if self.meter_policy == MeterPolicy::OnDemand {
            self.meter_requests
                .keys()
                .copied()
                .filter(eligible)
                .collect()
        } else {
            self.graph.nodes.keys().copied().filter(eligible).collect()
        }
    }

    /// Number of live metering streams. Tests use this to prove that a plain
    /// launch attaches nothing to the user's audio graph.
    #[cfg(test)]
    pub(crate) fn active_meter_count(&self) -> usize {
        self.meters.len()
    }

    /// Drop request entries that have outlived [`METER_LINGER`].
    pub(super) fn expire_meter_requests(&mut self) {
        let now = Instant::now();
        self.meter_requests
            .retain(|_, requested_at| now.saturating_duration_since(*requested_at) < METER_LINGER);
    }

    pub(super) fn ensure_meters_locked(&mut self) {
        self.expire_meter_requests();
        let wanted = self.wanted_meter_nodes();
        self.apply_meter_set_locked(wanted);
    }

    pub(super) fn apply_meter_set_locked(&mut self, wanted: BTreeSet<NodeId>) {
        // A device can switch profiles without changing its node ID.
        self.meters.retain(|node_id, meter| {
            wanted.contains(node_id) && meter.channels == meter_channels(&self.graph, *node_id)
        });

        let missing: Vec<(NodeId, NodeRecord)> = {
            let state = self.state.lock().unwrap();
            wanted
                .into_iter()
                .filter(|node_id| !self.meters.contains_key(node_id))
                .filter_map(|node_id| {
                    state
                        .nodes
                        .get(&native_node_id(node_id))
                        .map(|record| (node_id, record.clone()))
                })
                .collect()
        };
        for (node_id, record) in missing {
            if let Ok(handle) = self.create_meter_locked(node_id, &record) {
                self.meters.insert(node_id, handle);
            }
        }
    }

    fn create_meter_locked(
        &self,
        node_id: NodeId,
        record: &NodeRecord,
    ) -> BackendResult<MeterHandle> {
        let core = self.core()?.clone();
        // Node names are not unique; the daemon-assigned serial is. Falling back
        // to the name only matters for objects that predate `object.serial`.
        let target = record
            .serial
            .map(|serial| serial.to_string())
            .unwrap_or_else(|| record.name.clone());
        // WirePlumber 0.4 resolves node.target by global ID and ignores target.object.
        let legacy_target = native_node_id(node_id).to_string();
        let stream_name = format!("{METER_NODE_PREFIX} {}", node_id.0);
        let description = format!("Level meter: {}", record.name);
        let mut properties = pw::properties::properties! {
            NODE_NAME => stream_name.as_str(),
            NODE_DESCRIPTION => description.as_str(),
            MEDIA_TYPE => MEDIA_TYPE_AUDIO,
            "media.category" => "Capture",
            "media.role" => "DSP",
            "media.class" => "Stream/Input/Audio",
            // Tells the session manager this client only observes. Monitoring
            // streams are excluded from routing decisions such as switching the
            // default device or counting active streams on a node.
            "stream.monitor" => "true",
            // Passive links never make our stream a driver and never keep the
            // target awake, so devices can still suspend while we are attached.
            "node.passive" => "true",
            // Never let the session manager move us to another node; without
            // this a meter can silently follow the default device instead.
            "node.dont-reconnect" => "true",
            "stream.dont-remix" => "true",
            "target.object" => target.as_str(),
            "node.target" => legacy_target.as_str(),
            "node.dont-fallback" => "true",
        };
        // A capture stream aimed at a sink must be told to read that sink's
        // monitor ports. Otherwise the session manager treats it as an ordinary
        // recording client and routes it to the default *source* -- which would
        // open the user's microphone instead of metering the sink.
        if record.media_class.to_ascii_lowercase().contains("sink") {
            properties.insert("stream.capture.sink", "true");
        }
        let stream = pw::stream::Stream::new(&core, &stream_name, properties)
            .map_err(|error| native_error("PipeWire audio meter stream creation", error))?;
        let shared = Arc::new(MeterReadingState::default());
        let listener = stream
            .add_local_listener_with_user_data(MeterCallbackState {
                shared: shared.clone(),
                epoch: self.epoch,
            })
            .state_changed(|_, data, _old, new| {
                data.shared.connected.store(
                    matches!(new, pw::stream::StreamState::Streaming),
                    Ordering::Relaxed,
                );
            })
            .param_changed(|_stream, data, id, param| {
                if id != ParamType::Format.as_raw() {
                    return;
                }
                let Some(param) = param else {
                    return;
                };
                let mut format = AudioInfoRaw::new();
                if format.parse(param).is_ok() {
                    data.shared
                        .format
                        .store(format.format().as_raw(), Ordering::Relaxed);
                }
            })
            .process(process_meter_buffer)
            .register()
            .map_err(|error| native_error("PipeWire audio meter listener", error))?;

        let channels = meter_channels(&self.graph, node_id);
        let pod_bytes = audio_format_pod(channels)?;
        let pod = Pod::from_bytes(&pod_bytes).ok_or_else(|| {
            BackendError::Native("could not serialize PipeWire audio meter format".into())
        })?;
        let mut params = [pod];
        stream
            .connect(
                SpaDirection::Input,
                None,
                pw::stream::StreamFlags::AUTOCONNECT
                    | pw::stream::StreamFlags::MAP_BUFFERS
                    | pw::stream::StreamFlags::RT_PROCESS
                    | pw::stream::StreamFlags::DONT_RECONNECT,
                &mut params,
            )
            .map_err(|error| native_error("PipeWire audio meter stream connection", error))?;

        Ok(MeterHandle {
            channels,
            _stream: stream,
            _listener: listener,
            shared,
        })
    }
}

// WirePlumber needs a nonzero channel count to configure the capture adapter.
// Count the monitor outputs once, falling back to playback inputs on sinks
// whose monitor ports are not yet published.
fn meter_channels(graph: &Graph, node_id: NodeId) -> u32 {
    let mut outputs = 0;
    let mut inputs = 0;
    if let Some(node) = graph.node(node_id) {
        for port in node.ports.iter().filter_map(|id| graph.port(*id)) {
            if port.port_type != PortType::Audio {
                continue;
            }
            if port.direction.is_source() {
                outputs += 1;
            } else {
                inputs += 1;
            }
        }
    }
    let channels = if outputs > 0 { outputs } else { inputs };
    channels.clamp(1, 64)
}

fn audio_format_pod(channels: u32) -> BackendResult<Vec<u8>> {
    let mut audio_info = AudioInfoRaw::new();
    audio_info.set_channels(channels);
    audio_info.set_format(AudioFormat::F32LE);
    let object = pw::spa::pod::Object {
        type_: pw::spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: ParamType::EnumFormat.as_raw(),
        properties: audio_info.into(),
    };
    PodSerializer::serialize(Cursor::new(Vec::new()), &Value::Object(object))
        .map(|success| success.0.into_inner())
        .map_err(|error| native_error("PipeWire audio format serialization", error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metering_requires_an_audio_source_or_a_playback_monitor() {
        let mut graph = Graph::default();
        let mut state = RegistryState::default();
        let id = NodeId(graph_id(7));
        graph
            .add_node(Node::new(id, "node", NodeType::PipeWire))
            .unwrap();
        graph
            .add_port(Port::new(
                PortId(1),
                id,
                "video",
                Direction::Source,
                PortType::Video,
            ))
            .unwrap();
        graph
            .add_port(Port::new(
                PortId(2),
                id,
                "input",
                Direction::Sink,
                PortType::Audio,
            ))
            .unwrap();
        assert_eq!(meter_channels(&graph, id), 1);
        assert!(!can_meter(&graph, &state, id));
        state.nodes.entry(7).or_default().media_class = "Audio/Sink".into();
        assert!(can_meter(&graph, &state, id));
        state.nodes.clear();
        graph
            .add_port(Port::new(
                PortId(3),
                id,
                "output",
                Direction::Source,
                PortType::Audio,
            ))
            .unwrap();
        assert!(can_meter(&graph, &state, id));
        graph
            .add_port(Port::new(
                PortId(4),
                id,
                "right",
                Direction::Source,
                PortType::Audio,
            ))
            .unwrap();
        let bytes = audio_format_pod(meter_channels(&graph, id)).unwrap();
        let mut format = AudioInfoRaw::new();
        format.parse(Pod::from_bytes(&bytes).unwrap()).unwrap();
        assert_eq!(format.channels(), 2);
    }
}
