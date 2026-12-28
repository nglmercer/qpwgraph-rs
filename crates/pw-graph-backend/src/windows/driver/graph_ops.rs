//! Graph projection, connection policy, per-node controls and metering.

use super::*;

impl WindowsAudioDriver {
    fn route_ports(&self, src: PortId, dst: PortId) -> BackendResult<(&Port, &Port)> {
        let output = self.graph.port(src).ok_or(GraphError::MissingPort(src))?;
        let input = self.graph.port(dst).ok_or(GraphError::MissingPort(dst))?;
        if !output.direction.is_source() {
            return Err(GraphError::NotSource(src).into());
        }
        if !input.direction.is_sink() {
            return Err(GraphError::NotSink(dst).into());
        }
        if output.port_type != input.port_type {
            return Err(GraphError::IncompatiblePorts(src, dst).into());
        }
        Ok((output, input))
    }

    /// A node's source port, if qpwgraph is routing that device.
    ///
    /// A playback endpoint has two source-side identities -- its monitor is
    /// routable, its input is not -- so this searches the node's ports rather
    /// than assuming one.
    pub(in super::super) fn routed_source_port(&self, node: NodeId) -> Option<PortId> {
        let routing = self.routing.as_ref()?;
        self.graph
            .nodes
            .get(&node)?
            .ports
            .iter()
            .copied()
            .find(|port| routing.carries_source(*port))
    }

    fn routed_process_source_port(&self, node: NodeId) -> Option<PortId> {
        let port = self.routed_source_port(node)?;
        self.endpoint_ports
            .get(&port)
            .is_some_and(|endpoint| matches!(&endpoint.role, EndpointPortRole::Process { .. }))
            .then_some(port)
    }

    /// Fold each route's software gain back into the volume Core Audio just
    /// reported, so a boosted node keeps reading as boosted.
    pub(super) fn restore_routed_gain(&mut self) {
        let Some(routing) = self.routing.as_ref() else {
            return;
        };
        let routed: Vec<(NodeId, f32, bool, bool)> = self
            .graph
            .nodes
            .values()
            .filter_map(|node| {
                let port = node
                    .ports
                    .iter()
                    .copied()
                    .find(|port| routing.carries_source(*port))?;
                let gain = routing.source_gain(port);
                let muted = routing.source_muted(port);
                let process = self.endpoint_ports.get(&port).is_some_and(|endpoint| {
                    matches!(&endpoint.role, EndpointPortRole::Process { .. })
                });
                (process || gain != 1.0 || muted).then_some((node.id, gain, muted, process))
            })
            .collect();
        if routed.is_empty() {
            return;
        }
        if let Ok(mut states) = self.audio_states.lock() {
            for (node, gain, muted, process) in routed {
                if let Some(state) = states.get_mut(&node) {
                    if process {
                        state.volume = Some(gain);
                        state.muted = Some(muted);
                        state.volume_readable = true;
                        state.mute_readable = true;
                    } else if let Some(volume) = state.volume {
                        state.volume = Some(volume * gain);
                    }
                }
            }
        }
    }

    /// Counters for every route this driver is carrying.
    ///
    /// Empty when nothing has been connected. Reading them never touches the
    /// audio path, so this is safe to poll: it is how "this link is drawn but
    /// carries nothing" becomes a visible fact rather than a silent one.
    pub fn route_metrics(&self) -> Vec<(LinkId, crate::router::RouteMetrics)> {
        self.routing
            .as_ref()
            .map(WindowsRouting::metrics)
            .unwrap_or_default()
    }

    fn support_for_ports(&self, output_port: &Port, input_port: &Port) -> ConnectionSupport {
        let Some(output_node) = self.graph.node(output_port.node_id) else {
            return ConnectionSupport::Unsupported;
        };
        let Some(input_node) = self.graph.node(input_port.node_id) else {
            return ConnectionSupport::Unsupported;
        };

        let input = input_port.id;
        let output = output_port.id;
        let recorder = input_node.node_type == NodeType::Recorder;
        // Application sessions may feed an owned destination by capture only.
        // Check that effects and recorders actually own the selected port.
        let accepts_input = match input_node.node_type {
            NodeType::Effect => self.effects.has_input_port(input),
            NodeType::Recorder => self.recorders.values().any(|entry| {
                entry.instance.node_id == input_node.id && entry.instance.input_port == input
            }),
            _ => self.node_supports_routing(input_node.id),
        };
        if !accepts_input {
            return ConnectionSupport::Unsupported;
        }
        if output_node.node_type == NodeType::WindowsAudioSession {
            if recorder
                && self
                    .routing
                    .as_ref()
                    .is_some_and(|routing| routing.carries_source(output))
            {
                return ConnectionSupport::Route;
            }
            return if self.node_supports_routing(output_node.id)
                && self.endpoint_ports.contains_key(&output)
            {
                ConnectionSupport::CaptureOnly
            } else {
                ConnectionSupport::Unsupported
            };
        }

        // A label alone does not establish that an effect owns live PCM.
        if self
            .routing
            .as_ref()
            .is_some_and(|routing| routing.carries_effect_output(output))
        {
            return ConnectionSupport::Route;
        }
        if !self.node_supports_routing(output_node.id) {
            return ConnectionSupport::Unsupported;
        }
        if recorder
            && !self.endpoint_ports.get(&output).is_some_and(|endpoint| {
                matches!(
                    endpoint.role,
                    EndpointPortRole::Capture | EndpointPortRole::Monitor
                )
            })
        {
            return ConnectionSupport::Unsupported;
        }
        ConnectionSupport::Route
    }
}

impl GraphDriver for WindowsAudioDriver {
    fn capabilities(&self) -> BackendCapabilities {
        WINDOWS_AUDIO_CAPABILITIES
    }

    fn refresh(&mut self) -> BackendResult<Vec<Node>> {
        self.refresh_snapshot(false)?;
        Ok(self.graph.nodes.values().cloned().collect())
    }

    fn refresh_if_needed(&mut self) -> BackendResult<Vec<Node>> {
        self.refresh_snapshot(true)?;
        Ok(self.graph.nodes.values().cloned().collect())
    }

    /// Carry audio from one endpoint to another, for real.
    ///
    /// The graph is only touched after the audio is running, so a link never
    /// appears for a route that failed to start. Ports that name an
    /// application session are read-only process-loopback captures: the route
    /// owns PCM, not the application's Windows endpoint assignment.
    fn connect(&mut self, src: PortId, dst: PortId) -> BackendResult<Link> {
        let (source, destination) = self.route_ports(src, dst)?;
        if self
            .graph
            .links
            .values()
            .any(|link| link.output_port == src && link.input_port == dst)
        {
            return Err(GraphError::DuplicateConnection(src, dst).into());
        }
        let support = self.support_for_ports(source, destination);
        if support == ConnectionSupport::Unsupported {
            return Err(BackendError::unsupported(
                "Windows does not support that source/destination connection",
            ));
        }
        let link = managed_link(src, dst);
        if self.graph.links.contains_key(&link.id) {
            return Err(GraphError::DuplicateLink(link.id).into());
        }
        if self.routing.is_none() {
            self.routing = Some(WindowsRouting::start()?);
        }
        let source_is_registered = self
            .routing
            .as_ref()
            .is_some_and(|routing| routing.carries_source(src));
        let capture_lease = if source_is_registered {
            None
        } else {
            self.process_route_request_for_link_with_ports(&link, &self.endpoint_ports)
        };
        let shared_process_source = if let Some((port, request)) = &capture_lease {
            Some(self.acquire_process_route_source(*port, request.clone())?)
        } else {
            None
        };
        let routing = self.routing.as_mut().expect("routing was just started");
        let connected = routing
            .connect(link.clone(), &self.endpoint_ports, shared_process_source)
            .and_then(|_| {
                self.graph.add_link(link.id, src, dst).map_err(|error| {
                    let _ = routing.disconnect(link.id);
                    BackendError::from(error)
                })
            });
        if let Err(error) = connected {
            if let Some((port, request)) = capture_lease {
                self.release_process_route(port, request);
            }
            return Err(error);
        }
        self.restore_routed_gain();
        Ok(link)
    }

    fn disconnect(&mut self, link: LinkId) -> BackendResult<Link> {
        let Some(routing) = self.routing.as_mut() else {
            return Err(BackendError::unsupported(
                "that link is a relationship Windows reports, not a route qpwgraph carries",
            ));
        };
        let removed = routing.disconnect(link)?;
        // The audio has stopped; drop the drawing to match. A link left in
        // the graph after its route is gone is exactly the stale link the
        // parity contract forbids.
        let _ = self.graph.remove_link(link);
        if !routing.carries_source(removed.output_port) {
            if let Some((port, request)) =
                self.process_route_request_for_link_with_ports(&removed, &self.endpoint_ports)
            {
                self.release_process_route(port, request);
            }
        }
        Ok(removed)
    }

    /// Only the routes qpwgraph carries are mutable.
    ///
    /// An observed session-to-endpoint relationship stays visible, selectable,
    /// and clickable, but it is not something a user can rewire, and letting
    /// it into patchbay persistence would promise a restore that cannot
    /// happen.
    fn is_link_mutable(&self, link: LinkId) -> bool {
        self.routing
            .as_ref()
            .is_some_and(|routing| routing.owns(link))
    }

    /// Endpoints can be rewired. A stable application session can also be used
    /// as a read-only process-loopback source without changing its normal
    /// Windows output assignment.
    fn node_supports_routing(&self, node: NodeId) -> bool {
        self.graph.nodes.get(&node).is_some_and(|node_record| {
            node_record.node_type == NodeType::WindowsAudioEndpoint
                || (node_record.node_type == NodeType::WindowsAudioSession
                    && self
                        .process_audio_capabilities
                        .get(&node)
                        .is_some_and(|capabilities| capabilities.capture_readonly))
        })
    }

    fn connection_support(&self, output: PortId, input: PortId) -> ConnectionSupport {
        match self.route_ports(output, input) {
            Ok((source, destination)) => self.support_for_ports(source, destination),
            Err(_) => ConnectionSupport::Unsupported,
        }
    }

    fn set_node_position(&mut self, node: NodeId, position: [f32; 2]) -> BackendResult<()> {
        self.graph
            .nodes
            .get_mut(&node)
            .ok_or(GraphError::MissingNode(node))?
            .position = position;
        self.positions.insert(node, position);
        Ok(())
    }

    /// Core Audio state as of the last refresh. Reads are served from that
    /// snapshot rather than re-entering COM, so the UI can ask per node per
    /// frame without a round trip to the worker thread.
    fn node_audio_state(&self, node: NodeId) -> BackendResult<NodeAudioState> {
        if !self.graph.nodes.contains_key(&node) {
            return Err(GraphError::MissingNode(node).into());
        }
        Ok(self
            .audio_states
            .lock()
            .ok()
            .and_then(|states| states.get(&node).copied())
            .unwrap_or(NodeAudioState::UNSUPPORTED))
    }

    /// A node only reports meter capability when something actually answered
    /// the meter query for it, so no card is given a meter it cannot fill.
    fn node_capabilities(&self, node: NodeId) -> NodeCapabilities {
        let Ok(state) = self.node_audio_state(node) else {
            return NodeCapabilities::NONE;
        };
        let mut capabilities = state.control_capabilities();
        if self.meterable.contains(&node) {
            // `IAudioMeterInformation` is a *peak* meter, on endpoints and on
            // sessions alike. It has no RMS reading, and `audio_meters` reports
            // rms: 0.0 accordingly, so claiming RMS here would make the UI draw
            // a permanently silent RMS bar next to a working peak one.
            capabilities.meter_peak = true;
            capabilities.meter_rms = false;
        }
        if let Some(process) = self.process_audio_capabilities.get(&node) {
            capabilities.meter_peak |= process.meter_peak;
            capabilities.meter_rms = process.meter_rms;
        }
        if self.routed_source_port(node).is_some() {
            // Once the router owns the PCM there is a real RMS to show, and
            // software gain that the endpoint's own fader cannot reach. Both
            // last exactly as long as the route does, which is why they are
            // reported per node rather than as a backend-wide capability.
            capabilities.meter_peak = true;
            capabilities.meter_rms = true;
            if capabilities.volume_write {
                capabilities.volume_max = ROUTED_VOLUME_MAX;
            }
        }
        capabilities
    }

    fn set_node_mute(&mut self, node: NodeId, muted: bool) -> BackendResult<()> {
        if let Some(port) = self.routed_process_source_port(node) {
            self.routing
                .as_mut()
                .expect("the port came from the router")
                .set_source_mute(port, muted)?;
        } else {
            self.worker_request(|reply| WorkerCommand::SetMute(node, muted, reply))?;
        }
        // Reflect the write straight away so the card does not flick back to
        // the previous value while waiting for the change callback.
        if let Ok(mut states) = self.audio_states.lock() {
            if let Some(state) = states.get_mut(&node) {
                state.muted = Some(muted);
                state.mute_readable = true;
            }
        }
        Ok(())
    }

    /// Set a node's volume, using software gain for anything past unity.
    ///
    /// A Windows endpoint's own control stops at unity. Where qpwgraph is
    /// carrying that device's audio it can make up the difference itself, so
    /// the endpoint takes `min(volume, 1.0)` and the route takes the rest.
    /// The two multiply, which is why the composition is exact rather than
    /// approximate — and why the boost disappears honestly if the route does.
    fn set_node_volume(&mut self, node: NodeId, volume: f32) -> BackendResult<()> {
        let ceiling = self.node_capabilities(node).volume_max.max(UNITY_VOLUME);
        let volume = volume.clamp(0.0, ceiling);
        if let Some(port) = self.routed_process_source_port(node) {
            self.routing
                .as_mut()
                .expect("the port came from the router")
                .set_source_gain(port, volume)?;
        } else {
            self.worker_request(|reply| {
                WorkerCommand::SetVolume(node, volume.min(UNITY_VOLUME), reply)
            })?;
            if let Some(port) = self.routed_source_port(node) {
                let routing = self
                    .routing
                    .as_mut()
                    .expect("the port came from the router");
                routing.set_source_gain(port, volume.max(UNITY_VOLUME))?;
            }
        }

        // Record the composed value: what the user will actually hear, not
        // just the part Windows is holding.
        if let Ok(mut states) = self.audio_states.lock() {
            if let Some(state) = states.get_mut(&node) {
                state.volume = Some(volume);
                state.volume_readable = true;
            }
        }
        Ok(())
    }

    fn graph(&self) -> &Graph {
        &self.graph
    }

    fn graph_dirty(&self) -> bool {
        self.dirty.load(Ordering::Acquire)
    }

    /// Device and session notification callbacks set the dirty flag for every
    /// topology change, so the application does not have to poll for them.
    fn reports_graph_changes(&self) -> bool {
        true
    }

    fn is_node_type(&self, node_type: NodeType) -> bool {
        matches!(
            node_type,
            NodeType::WindowsAudioEndpoint | NodeType::WindowsAudioSession | NodeType::Recorder
        )
    }

    fn is_port_type(&self, port_type: PortType) -> bool {
        matches!(port_type, PortType::Audio)
    }

    /// Core Audio's peak meters, with the router's readings laid over the top
    /// wherever qpwgraph owns the PCM.
    ///
    /// Where a device is routed, the router measured the very samples it
    /// carried, so it can report a real RMS as well as a peak; where it is
    /// not, `IAudioMeterInformation` is still the only source and is still
    /// peak-only. The reading is attached to the port it came out of, which
    /// is what lets a playback device's monitor meter separately from the
    /// device itself.
    fn audio_meters(&mut self) -> BackendResult<Vec<AudioMeter>> {
        let (mut meters, process_captures) = self.worker_request(WorkerCommand::AudioMeters)?;
        self.process_captures = process_captures;
        let Some(routing) = self.routing.as_ref() else {
            return Ok(meters);
        };
        for (port, reading) in routing.port_meters() {
            let Some(node_id) = self.graph.port(port).map(|port| port.node_id) else {
                continue;
            };
            let routed = AudioMeter {
                node_id,
                port_id: Some(port),
                rms: reading.rms,
                peak: reading.peak,
                age_ms: reading.age_ms,
                available: true,
            };
            // Replace Core Audio's node-level peak for this node rather than
            // sitting beside it: two readings for one card is one too many,
            // and this is the better of the two.
            match meters.iter_mut().find(|meter| meter.node_id == node_id) {
                Some(existing) => *existing = routed,
                None => meters.push(routed),
            }
        }
        Ok(meters)
    }

    fn set_meter_policy(&mut self, policy: MeterPolicy) -> BackendResult<()> {
        self.worker_request(|reply| WorkerCommand::SetMeterPolicy(policy, reply))
    }

    fn request_meters(&mut self, nodes: &BTreeSet<NodeId>) -> BackendResult<()> {
        self.worker_request(|reply| WorkerCommand::RequestMeters(nodes.clone(), reply))
    }

    fn reset_audio_config(&mut self) -> BackendResult<()> {
        self.worker_request(WorkerCommand::ResetAudio)
    }
}
