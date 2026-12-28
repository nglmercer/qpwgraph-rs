//! Graph operations and node controls exposed to the application.

use super::*;

impl GraphDriver for PipewireDriver {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            topology: true,
            connect: true,
            disconnect: true,
            volume: true,
            mute: true,
            meters: true,
            effects: true,
            relay: cfg!(feature = "relay"),
            recorders: true,
            video: true,
        }
    }

    fn refresh(&mut self) -> BackendResult<Vec<Node>> {
        self.with_loop(|driver| {
            driver.sync()?;
            #[cfg(all(target_os = "linux", feature = "relay"))]
            if let Some(mode) = driver.relay.as_ref().and_then(|set| set.local_router.mode) {
                // Default-device metadata and endpoint topology share the
                // registry dirty bit. Reconcile here so a WirePlumber
                // default change moves only the qpwgraph-owned automatic
                // route; ordinary user links remain untouched.
                driver.ensure_relay_local_route_locked(mode)?;
            }
            driver.reconcile_video_locked()?;
            driver.registry_dirty.store(false, Ordering::Relaxed);
            Ok(driver.graph.nodes.values().cloned().collect())
        })
    }

    fn connect(&mut self, src: PortId, dst: PortId) -> BackendResult<Link> {
        self.with_loop(|driver| {
            driver.sync()?;
            if video_driver::is_video_synthetic_id(src.0)
                || video_driver::is_video_synthetic_id(dst.0)
            {
                driver.video_connect_locked(src, dst)
            } else {
                driver.connect_locked(src, dst)
            }
        })
    }

    fn disconnect(&mut self, link: LinkId) -> BackendResult<Link> {
        self.with_loop(|driver| {
            driver.sync()?;
            if driver.video_links.contains_key(&link) {
                driver.video_disconnect_locked(link)
            } else {
                driver.disconnect_locked(link)
            }
        })
    }

    fn allow_connection(&mut self, output: &PortKey, input: &PortKey) {
        self.allow_blocked_connection(output, input);
    }

    fn suppress_connection(&mut self, output: &PortKey, input: &PortKey) {
        if !self.is_blocked_pair(output, input) {
            self.blocked_connections
                .push((output.clone(), input.clone()));
        }
    }

    fn set_node_position(&mut self, node: NodeId, position: [f32; 2]) -> BackendResult<()> {
        if !self.graph.nodes.contains_key(&node) {
            return Err(GraphError::MissingNode(node).into());
        }
        self.positions.insert(node, position);
        if let Some(effect) = self
            .effects
            .values_mut()
            .find(|effect| effect.instance.node_id == node)
        {
            effect.set_position(position);
        }
        self.graph
            .nodes
            .get_mut(&node)
            .expect("node checked above")
            .position = position;
        Ok(())
    }

    fn set_node_mute(&mut self, node: NodeId, muted: bool) -> BackendResult<()> {
        if !self.graph.nodes.contains_key(&node) {
            return Err(GraphError::MissingNode(node).into());
        }
        // One round-trip per control write, inside `set_node_props_locked`.
        // A second one here made every fader/mute tick wait for PipeWire
        // twice, which is what made dragged sliders feel sticky.
        self.with_loop(|driver| driver.set_node_mute_locked(node, muted))
    }

    fn set_node_volume(&mut self, node: NodeId, volume: f32) -> BackendResult<()> {
        if !self.graph.nodes.contains_key(&node) {
            return Err(GraphError::MissingNode(node).into());
        }
        // See `set_node_mute`: the write itself round-trips, so a second
        // pre-write round-trip only doubled slider latency.
        self.with_loop(|driver| driver.set_node_volume_locked(node, volume))
    }

    /// Audio state for one node.
    ///
    /// Both controls are writable, and both are read back from the node's
    /// `Props` during each graph rebuild. A node that has never answered stays
    /// `None`, so the UI shows "not read" rather than inventing a level.
    fn node_audio_state(&self, node: NodeId) -> BackendResult<NodeAudioState> {
        let record = self
            .graph
            .nodes
            .get(&node)
            .ok_or(GraphError::MissingNode(node))?;
        if matches!(record.node_type, NodeType::Effect | NodeType::Recorder) {
            return Ok(NodeAudioState::UNSUPPORTED);
        }
        // The `relay` field only exists with the `relay` feature; without it
        // `is_relay_device_node` always returns false.
        #[cfg(all(target_os = "linux", feature = "relay"))]
        if is_relay_device_node(&record.name) {
            // Relay nodes expose application-local gain (0.0..2.0) instead of
            // PipeWire Props. This mirrors the node-audio slider/mute that
            // Firefox/WEBRTC nodes have, but without touching the system sink
            // volume.
            if let Some(relay) = self.relay.as_ref() {
                let gain = relay.playback_shared.gain();
                let muted = relay.playback_shared.muted();
                return Ok(NodeAudioState {
                    volume: Some(gain),
                    muted: Some(muted),
                    volume_readable: true,
                    volume_writable: true,
                    mute_readable: true,
                    mute_writable: true,
                });
            }
            return Ok(NodeAudioState::UNSUPPORTED);
        }
        let known = self.audio_controls.get(&node).copied().unwrap_or_default();
        Ok(NodeAudioState {
            volume: known.volume,
            muted: known.muted,
            volume_readable: known.volume_readable,
            volume_writable: true,
            mute_readable: known.mute_readable,
            mute_writable: true,
        })
    }

    /// PipeWire accepts gain above unity, which `set_node_volume_locked`
    /// clamps at 1.5, so the fader is allowed the same boost range.
    fn node_capabilities(&self, node: NodeId) -> NodeCapabilities {
        let Ok(state) = self.node_audio_state(node) else {
            return NodeCapabilities::NONE;
        };
        let mut capabilities = state.control_capabilities();
        // Relay nodes use linear 0..2.0 (200%) gain, not the PipeWire cubic curve.
        if self
            .graph
            .node(node)
            .is_some_and(|n| is_relay_device_node(&n.name))
        {
            capabilities.volume_max = 2.0;
            capabilities.meter_peak = true;
            capabilities.meter_rms = true;
            return capabilities;
        }
        if self.is_node_measurable(node) {
            capabilities.volume_max = PIPEWIRE_MAX_VOLUME;
            capabilities.meter_peak = true;
            capabilities.meter_rms = true;
        }
        capabilities
    }

    fn graph(&self) -> &Graph {
        &self.graph
    }

    fn graph_dirty(&self) -> bool {
        self.registry_dirty.load(Ordering::Relaxed)
    }

    /// The registry listener fires for every global added or removed, so the
    /// dirty flag covers every topology change.
    fn reports_graph_changes(&self) -> bool {
        true
    }

    fn is_node_type(&self, node_type: NodeType) -> bool {
        matches!(
            node_type,
            NodeType::PipeWire | NodeType::Effect | NodeType::Recorder
        )
    }

    fn is_port_type(&self, port_type: PortType) -> bool {
        matches!(
            port_type,
            PortType::Audio | PortType::Video | PortType::MidiJack | PortType::Unknown
        )
    }

    fn audio_meters(&mut self) -> BackendResult<Vec<AudioMeter>> {
        // Readings are published through atomics by the realtime data thread and
        // `self.meters` is only ever mutated from this thread, so no lock is
        // needed. Taking the thread-loop lock here would stall the loop on every
        // UI frame, and a registry round-trip would cost a full core sync for
        // data the sync does not affect.
        let now_ms = metering::elapsed_ms_since(self.epoch);
        Ok(self
            .meters
            .iter()
            .filter_map(|(node_id, meter)| {
                if !meter.shared.connected.load(Ordering::Relaxed) {
                    return None;
                }
                let (rms, peak, age_ms) = meter.shared.levels(now_ms)?;
                // A helper stream currently aggregates the target node's
                // buffer, so it cannot honestly report independent levels for
                // each port. Keep the optional port association in the public
                // API for backends that can provide it and use node fallback
                // here until PipeWire per-port capture is implemented.
                Some(AudioMeter {
                    node_id: *node_id,
                    port_id: None,
                    rms: rms.clamp(0.0, 1.0),
                    peak: peak.clamp(0.0, 1.0),
                    age_ms,
                    available: true,
                })
            })
            .collect())
    }

    fn set_meter_policy(&mut self, policy: MeterPolicy) -> BackendResult<()> {
        if self.meter_policy == policy {
            return Ok(());
        }
        self.meter_policy = policy;
        if policy != MeterPolicy::OnDemand {
            self.meter_requests.clear();
        }
        self.with_loop(|driver| {
            driver.ensure_meters_locked();
            Ok(())
        })
    }

    fn request_meters(&mut self, nodes: &BTreeSet<NodeId>) -> BackendResult<()> {
        if self.meter_policy != MeterPolicy::OnDemand {
            return Ok(());
        }
        if nodes.is_empty() {
            // A hidden window should release streams immediately.
            self.meter_requests.clear();
        } else {
            let now = Instant::now();
            self.meter_requests
                .extend(nodes.iter().map(|&id| (id, now)));
            self.expire_meter_requests();
        }
        // The UI repeats this every frame. Only take the loop lock when the set
        // of live streams actually has to change.
        let wanted = self.wanted_meter_nodes();
        if wanted.iter().eq(self.meters.keys()) {
            return Ok(());
        }
        self.with_loop(|driver| {
            driver.apply_meter_set_locked(wanted);
            Ok(())
        })
    }

    fn reset_audio_config(&mut self) -> BackendResult<()> {
        self.meter_requests.clear();
        self.with_loop(|driver| {
            driver.meters.clear();
            Ok(())
        })
    }
}
