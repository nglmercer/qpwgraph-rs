//! Build a graph snapshot from the registry and client-owned nodes.

use super::*;

impl PipewireDriver {
    /// Reattach backend-owned effect instances to the global IDs PipeWire is
    /// currently using. A `pw_filter` has a stable Rust-side instance ID, but
    /// its node and port globals are assigned asynchronously and may change
    /// while a client reconnects. The registry remains the source of truth for
    /// graph IDs, while the filter's unique friendly node name is the fallback
    /// identity until `pw_filter_get_node_id` is available.
    ///
    /// The caller must hold the ThreadLoop lock because `runtime_node_id`
    /// touches the raw `pw_filter` object.
    fn reconcile_effects_locked(&mut self, state: &RegistryState) {
        for effect in self.effects.values_mut() {
            let raw_node = effect.runtime_node_id().filter(|node_id| {
                state
                    .nodes
                    .get(&native_node_id(*node_id))
                    .is_some_and(|record| record.name == effect.node_name())
            });
            let Some(node_id) = raw_node.or_else(|| {
                state
                    .nodes
                    .iter()
                    .find(|(_, record)| record.name == effect.node_name())
                    .map(|(id, _)| NodeId(graph_id(*id as u64)))
            }) else {
                continue;
            };
            let Some(input_port) = state
                .ports
                .iter()
                .find(|(_, port)| {
                    port.node_id == native_node_id(node_id)
                        && port.direction.is_sink()
                        && (port.name == "input_FL" || port.name == "input_MONO")
                })
                .map(|(id, _)| PortId(graph_id(*id as u64)))
            else {
                continue;
            };
            let Some(output_port) = state
                .ports
                .iter()
                .find(|(_, port)| {
                    port.node_id == native_node_id(node_id)
                        && port.direction.is_source()
                        && (port.name == "output_FL" || port.name == "output_MONO")
                })
                .map(|(id, _)| PortId(graph_id(*id as u64)))
            else {
                continue;
            };
            let old_node_id = effect.instance.node_id;
            let position = self
                .positions
                .get(&old_node_id)
                .copied()
                .unwrap_or_else(|| effect.position());
            effect.set_identity(node_id, input_port, output_port);
            effect.set_position(position);
            if old_node_id != node_id {
                self.positions.remove(&old_node_id);
            }
            self.positions.insert(node_id, position);
        }
    }

    fn build_graph_from_state(&mut self, state: RegistryState) -> BackendResult<Graph> {
        let mut graph = Graph::default();
        let clients = &state.clients;
        let devices = &state.devices;
        let effect_nodes: HashMap<NodeId, String> = self
            .effects
            .values()
            .filter(|effect| effect.resolved())
            .map(|effect| {
                (
                    effect.instance.node_id,
                    effect.instance.config.instance_id.clone(),
                )
            })
            .collect();

        let recorder_names: BTreeSet<_> = self
            .recorders
            .values()
            .filter_map(|recorder| recorder.handle.as_ref().map(|handle| handle.name.as_str()))
            .collect();
        for (id, record) in &state.nodes {
            let node_id = NodeId(graph_id(*id as u64));
            if record.name.starts_with(METER_NODE_PREFIX) {
                continue;
            }
            if record.name.starts_with(VIDEO_STREAM_PREFIX) {
                // Client-owned video helper streams are represented by
                // their synthetic filter node; showing them separately
                // would triple every filter in the canvas.
                continue;
            }
            let effect_instance_id = effect_nodes.get(&node_id);
            let client = record
                .client_id
                .and_then(|client_id| clients.get(&client_id));
            let icon_name = record
                .icon_name
                .clone()
                .or_else(|| {
                    record.device_id.and_then(|device_id| {
                        devices
                            .get(&device_id)
                            .and_then(|device| device.icon_name.clone())
                    })
                })
                .or_else(|| client.and_then(|client| client.icon_name.clone()))
                // Some clients publish the icon only as process metadata.
                // It uses the same XDG naming convention in practice and is
                // a useful fallback for applications such as Firefox.
                .or_else(|| record.process_binary.clone())
                .or_else(|| client.and_then(|client| client.process_binary.clone()))
                .or_else(|| {
                    record
                        .application_id
                        .as_deref()
                        .and_then(|application_id| application_id.rsplit(['.', '/']).next())
                        .map(str::to_owned)
                });
            let mut node = Node::new(
                node_id,
                &record.name,
                if recorder_names.contains(record.name.as_str()) {
                    NodeType::Recorder
                } else if effect_instance_id.is_some() {
                    NodeType::Effect
                } else {
                    NodeType::PipeWire
                },
            );
            let identity = NodeIdentity {
                application_id: record
                    .application_id
                    .clone()
                    .or_else(|| client.and_then(|client| client.application_id.clone())),
                application_name: record
                    .application_name
                    .clone()
                    .or_else(|| client.and_then(|client| client.application_name.clone())),
                process_binary: record
                    .process_binary
                    .clone()
                    .or_else(|| client.and_then(|client| client.process_binary.clone())),
                node_name: record.name.clone(),
                description: record.description.clone(),
                media_role: record.media_role.clone(),
                media_name: record.media_name.clone(),
                media_class: record.media_class.clone(),
                client_name: record
                    .client_name
                    .clone()
                    .or_else(|| client.and_then(|client| client.client_name.clone())),
                client_api: record
                    .client_api
                    .clone()
                    .or_else(|| client.and_then(|client| client.client_api.clone())),
                client_id: record.client_id,
                process_id: record
                    .process_id
                    .or_else(|| client.and_then(|client| client.process_id)),
                object_path: record.object_path.clone(),
                object_serial: record.serial,
                effect_instance_id: effect_instance_id.cloned(),
            };
            node = node.with_identity(identity);
            if let Some(icon_name) = icon_name {
                node = node.with_icon_name(icon_name);
            }
            if let Some(serial) = record.serial {
                node = node.with_serial(serial);
            }
            if let Some(instance_id) = effect_instance_id {
                node = node.with_effect_instance(instance_id.clone());
            }
            node.position = self.positions.get(&node_id).copied().unwrap_or([0.0, 0.0]);
            graph.add_node(node)?;
        }

        for (id, record) in state.ports {
            let node_id = NodeId(graph_id(record.node_id as u64));
            if graph.node(node_id).is_none() {
                continue;
            }
            let port_type = classify_port_type(
                &record.media_type,
                state
                    .nodes
                    .get(&record.node_id)
                    .map(|node| node.media_class.as_str()),
            );
            let port = Port::new(
                PortId(graph_id(id as u64)),
                node_id,
                record.name,
                record.direction,
                port_type,
            );
            let port = match record.channel {
                Some(channel) => port.with_channel(channel),
                None => port,
            };
            graph.add_port(port)?;
        }

        // Daemon link liveness for synthetic video projections. Helper-stream
        // ports are filtered out of the graph, so their daemon links never
        // appear as graph links; liveness must come from the registry.
        for (&id, record) in &state.links {
            let _ = graph.insert_existing_link(Link {
                id: LinkId(graph_id(id as u64)),
                output_port: PortId(graph_id(record.output_port as u64)),
                input_port: PortId(graph_id(record.input_port as u64)),
            });
        }

        // Project synthetic video filter nodes and links onto the registry
        // snapshot before layout, so filters participate in arrangement.
        self.inject_video_nodes(&mut graph, &state.links);

        // Compute defaults after links are in the graph. Otherwise the first
        // refresh has no topology for the layered layout to follow and every
        // node falls back to its port-role column until the next arrange.
        let default_positions = graph.default_node_positions();
        for (node_id, node) in &mut graph.nodes {
            if let Some(position) = self.positions.get(node_id).copied() {
                node.position = position;
            } else if let Some(position) = default_positions.get(node_id).copied() {
                node.position = position;
                self.positions.insert(*node_id, position);
            }
        }

        Ok(graph)
    }

    pub(super) fn rebuild_graph_locked(&mut self) -> BackendResult<()> {
        // A session manager can race us by recreating a deleted link while a
        // stream resumes. Bound the cleanup passes so a broken policy cannot
        // make a refresh loop forever.
        for pass in 0..3 {
            let state = self.state.lock().unwrap().clone();
            self.reconcile_effects_locked(&state);
            self.graph = self.build_graph_from_state(state)?;
            let suppressed: Vec<LinkId> = self
                .graph
                .links
                .values()
                .filter(|link| {
                    // Synthetic video projections have no daemon global;
                    // asking the registry to destroy one would fail the
                    // whole rebuild. They are pruned by endpoint liveness
                    // during injection instead.
                    !video_driver::is_video_synthetic_id(link.id.0)
                        && self.connection_is_blocked(link)
                })
                .map(|link| link.id)
                .collect();
            if suppressed.is_empty() || pass == 2 {
                // Volume and mute are read back here so a change made in
                // pavucontrol or with a media key reaches the cards.
                self.refresh_effect_channel_masks_locked();
                self.read_node_controls_locked();
                // The node proxy's Info callback carries the complete
                // application/device property dictionary. Rebuild once more
                // so metadata discovered during the readback is visible in
                // this graph snapshot rather than waiting for the next poll.
                let state = self.state.lock().unwrap().clone();
                self.graph = self.build_graph_from_state(state)?;
                self.ensure_meters_locked();
                return Ok(());
            }
            for link_id in suppressed {
                self.registry()?
                    .destroy_global(native_link_id(link_id))
                    .into_result()
                    .map_err(|error| native_error("PipeWire suppressed link destruction", error))?;
            }
            self.roundtrip_locked()?;
        }
        Ok(())
    }

    /// Publish graph topology to each live effect through its atomic
    /// realtime control.  This is deliberately derived from stable registry
    /// links, not from the presence of a DSP buffer in the most recent
    /// callback.  An Auto effect may expose two physical ports while only the
    /// linked input channels are active, so the mask also controls expensive
    /// per-channel work such as FastEnhancer inference.
    fn refresh_effect_channel_masks_locked(&self) {
        for effect in self.effects.values() {
            let mask = if effect.resolved() {
                active_channel_mask(
                    &self.graph,
                    effect.instance.node_id,
                    effect.physical_channels(),
                )
            } else {
                0
            };
            effect.set_active_channel_mask(mask);
        }
    }
}
