//! Demo effect preparation, activation and transactional insertion.

use super::DemoDriver;
use crate::api::{
    BackendError, BackendResult, EffectCreateRequest, EffectDriver, EffectEvent, EffectInstance,
    EffectNodeRequest, EffectTarget, GraphDriver,
};
use pw_graph_core::{
    Direction, Link, LinkId, Node, NodeId, NodeType, Port, PortId, PortKey, PortType,
};
use pw_graph_effects::{
    AudioSpec, EffectInstanceConfig, EffectPreparationEvent, EffectPrepareRequest, EffectTicket,
    PreparedEffect,
};

impl DemoDriver {
    /// Set up an isolated demo fixture through the same ticket lifecycle as a live effect.
    pub fn create_demo_effect(
        &mut self,
        request: EffectCreateRequest,
    ) -> BackendResult<EffectInstance> {
        if !self.pending_effects.is_empty() {
            return Err(BackendError::native("another demo effect is pending"));
        }
        let ticket = self.begin_create_effect(request)?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            for event in self.poll_effect_events()? {
                match event {
                    EffectEvent::Ready { instance, .. } => return Ok(*instance),
                    EffectEvent::Failed { error, .. } => return Err(BackendError::native(error)),
                    EffectEvent::Cancelled { .. } => {
                        return Err(BackendError::native("effect cancelled"))
                    }
                    EffectEvent::Loading { .. } => {}
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let _ = self.cancel_effect(ticket);
        Err(BackendError::native("demo effect preparation timed out"))
    }

    fn add_prepared_effect(
        &mut self,
        request: EffectNodeRequest,
        prepared: PreparedEffect,
    ) -> BackendResult<EffectInstance> {
        if self.effects.contains_key(&request.instance_id) {
            return Err(BackendError::effect_already_exists(&request.instance_id));
        }
        if prepared.descriptor.id != request.effect_id {
            return Err(BackendError::native(format!(
                "prepared effect {} does not match requested effect {}",
                prepared.descriptor.id, request.effect_id
            )));
        }
        let mut processor = prepared.processor;
        if !request.enabled {
            processor.set_host_bypass(true);
        }

        // PortKey identifies a saved/manual connection by node name and
        // port name. Use the stable instance id in the visible node name so
        // several copies of the same effect never collapse into one routing
        // target when a patchbay or undo command is restored.
        let node_name = format!("{} ({})", processor.descriptor().name, request.instance_id);

        let node_id = NodeId(self.resource_id());
        let input_port = PortId(self.resource_id());
        let output_port = PortId(self.resource_id());
        let mut node = Node::new(node_id, node_name, NodeType::Effect)
            .with_effect_instance(request.instance_id.clone());
        node.position = request.position;

        self.add_media_node(
            node,
            [
                Port::new(
                    input_port,
                    node_id,
                    "input",
                    Direction::Sink,
                    PortType::Audio,
                ),
                Port::new(
                    output_port,
                    node_id,
                    "output",
                    Direction::Source,
                    PortType::Audio,
                ),
            ],
        )?;
        let instance = EffectInstance {
            config: EffectInstanceConfig {
                instance_id: request.instance_id.clone(),
                effect_id: request.effect_id,
                module_path: request.module_path,
                enabled: request.enabled,
                parameters: request.parameters,
                channel_policy: request.channel_policy,
            },
            node_id,
            input_port,
            output_port,
            source: None,
            destination: None,
            error: None,
            diagnostics: None,
            lifecycle: pw_graph_effects::EffectLifecycle::Active,
            health: pw_graph_effects::EffectHealth::Healthy,
        };
        self.effects
            .insert(instance.config.instance_id.clone(), instance.clone());
        self.effect_processors
            .insert(instance.config.instance_id.clone(), processor);
        Ok(instance)
    }

    fn inferred_audio_channels(&self, source: &PortKey) -> Option<u16> {
        if source.port_type != PortType::Audio || source.direction != Direction::Source {
            return None;
        }
        let source_id = self.graph.resolve_port_key(source)?;
        let source_port = self.graph.port(source_id)?;
        if source_port.channel.as_deref().is_some_and(|channel| {
            channel.eq_ignore_ascii_case("mono")
                || channel.eq_ignore_ascii_case("fc")
                || channel.eq_ignore_ascii_case("center")
        }) {
            return Some(1);
        }
        let node = self.graph.node(source_port.node_id)?;
        let audio_outputs = node
            .ports
            .iter()
            .filter_map(|id| self.graph.port(*id))
            .filter(|port| port.direction == Direction::Source && port.port_type == PortType::Audio)
            .count();
        Some(audio_outputs.clamp(1, u16::MAX as usize) as u16)
    }

    fn insert_prepared_effect(
        &mut self,
        request: EffectNodeRequest,
        source: PortKey,
        destination: PortKey,
        prepared: PreparedEffect,
    ) -> BackendResult<EffectInstance> {
        let (_, _, original) = self.effect_link_endpoints(&source, &destination)?;
        let instance = self.add_prepared_effect(request, prepared)?;

        self.route_inserted_effect(instance, source, destination, original)
    }

    fn route_inserted_effect(
        &mut self,
        mut instance: EffectInstance,
        source: PortKey,
        destination: PortKey,
        original: Link,
    ) -> BackendResult<EffectInstance> {
        let output = original.output_port;
        let input = original.input_port;
        if let Err(error) = self.graph.remove_link(original.id) {
            let mut rollback_errors = Vec::new();
            if let Err(cleanup) = self.remove_effect_node(&instance) {
                rollback_errors.push(cleanup);
            }
            return Err(Self::rollback_error(error.into(), rollback_errors));
        }
        let first = self.allocate_link_id();
        let second = self.allocate_link_id();

        let rewrite = self
            .graph
            .add_link(first, output, instance.input_port)
            .and_then(|_| self.graph.add_link(second, instance.output_port, input));
        if let Err(error) = rewrite {
            // Cleanup also removes the first half of a partially committed route.
            let mut rollback_errors = Vec::new();
            if let Err(cleanup) = self.remove_effect_node(&instance) {
                rollback_errors.push(cleanup);
            }
            if let Err(restore) = self.graph.add_link(original.id, output, input) {
                rollback_errors.push(restore.into());
            }
            return Err(Self::rollback_error(error.into(), rollback_errors));
        }
        instance.source = Some(source);
        instance.destination = Some(destination);
        self.effects
            .insert(instance.config.instance_id.clone(), instance.clone());
        Ok(instance)
    }

    /// Links attached to either of an effect node's DSP ports. Both removal
    /// paths (standalone node and inserted-effect rollback) collect these.
    fn links_touching(&self, instance: &EffectInstance) -> Vec<LinkId> {
        self.graph
            .links
            .values()
            .filter(|link| {
                link.output_port == instance.output_port || link.input_port == instance.input_port
            })
            .map(|link| link.id)
            .collect()
    }

    /// Remove an effect node and all links touching it without restoring an
    /// original connection. Used for standalone-node removal and insertion
    /// rollback after a graph mutation fails. Every link-removal error is
    /// retained so a failed cleanup is never silently reported as complete.
    fn remove_effect_node(&mut self, instance: &EffectInstance) -> BackendResult<()> {
        let mut errors = Vec::new();
        for link in self.links_touching(instance) {
            if let Err(error) = self.graph.remove_link(link) {
                errors.push(error.into());
            }
        }
        self.graph.ports.remove(&instance.input_port);
        self.graph.ports.remove(&instance.output_port);
        self.graph.nodes.remove(&instance.node_id);
        self.effects.remove(&instance.config.instance_id);
        self.effect_processors.remove(&instance.config.instance_id);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(Self::rollback_error(
                BackendError::native("effect-node cleanup failed"),
                errors,
            ))
        }
    }

    /// Preserve the primary failure while making incomplete graph cleanup
    /// explicit to callers. The demo backend is used by the command and
    /// patchbay tests, so it must model the same partial-rollback semantics
    /// as a real backend rather than hiding GraphError values.
    fn rollback_error(cause: BackendError, errors: Vec<BackendError>) -> BackendError {
        if errors.is_empty() {
            cause
        } else {
            let details = errors
                .into_iter()
                .map(|error| error.to_string())
                .collect::<Vec<_>>()
                .join("; ");
            BackendError::native(format!("{cause}; rollback incomplete: {details}"))
        }
    }
}

impl EffectDriver for DemoDriver {
    fn effect_descriptors(&self) -> Vec<pw_graph_effects::EffectDescriptor> {
        self.effect_host.descriptors()
    }

    fn effect_instances(&self) -> Vec<EffectInstance> {
        self.effects.values().cloned().collect()
    }

    fn supports_effect_nodes(&self) -> bool {
        true
    }

    fn begin_create_effect(&mut self, request: EffectCreateRequest) -> BackendResult<EffectTicket> {
        if request.instance_id.trim().is_empty() || request.effect_id.trim().is_empty() {
            return Err(BackendError::native(
                "effect instance and effect IDs cannot be empty",
            ));
        }
        if self.effects.contains_key(&request.instance_id)
            || self
                .pending_effects
                .values()
                .any(|pending| pending.instance_id == request.instance_id)
        {
            return Err(BackendError::effect_already_exists(&request.instance_id));
        }

        // The fixture exposes logical channels, without native port capacity limits.
        let topology_channels = match &request.target {
            EffectTarget::Standalone { .. } => None,
            EffectTarget::Insert {
                source,
                destination,
                ..
            } => {
                self.effect_link_endpoints(source, destination)?;
                self.inferred_audio_channels(source)
            }
        };
        let channels = self
            .effect_host
            .physical_channels_for_request(
                &request.effect_id,
                request.module_path.as_deref(),
                request.channel_policy,
                topology_channels,
            )
            .map_err(BackendError::native)?;
        let ticket = self
            .effect_loader
            .begin_prepare(
                &self.effect_host,
                EffectPrepareRequest {
                    effect_id: request.effect_id.clone(),
                    module_path: request.module_path.clone(),
                    spec: AudioSpec {
                        sample_rate: 48_000,
                        channels,
                        max_frames: 1024,
                    },
                    parameters: request.parameters.clone(),
                    cancellation: pw_graph_effects::EffectCancellation::default(),
                },
            )
            .map_err(BackendError::native)?;
        self.pending_effects.insert(ticket, request);
        Ok(ticket)
    }

    fn poll_effect_events(&mut self) -> BackendResult<Vec<EffectEvent>> {
        let preparation_events = self.effect_loader.poll_events();
        let mut events = Vec::with_capacity(preparation_events.len());
        for event in preparation_events {
            match event {
                EffectPreparationEvent::Loading { ticket, stage } => {
                    events.push(EffectEvent::Loading { ticket, stage });
                }
                EffectPreparationEvent::Ready { ticket, prepared } => {
                    let Some(request) = self.pending_effects.remove(&ticket) else {
                        continue;
                    };
                    let (node, endpoints) = request.into_node();
                    let result = match endpoints {
                        Some((source, destination)) => {
                            self.insert_prepared_effect(node, source, destination, prepared)
                        }
                        None => self.add_prepared_effect(node, prepared),
                    };
                    match result {
                        Ok(instance) => events.push(EffectEvent::Ready {
                            ticket,
                            instance: Box::new(instance),
                        }),
                        Err(error) => events.push(EffectEvent::Failed {
                            ticket,
                            error: error.to_string(),
                        }),
                    }
                }
                EffectPreparationEvent::Failed { ticket, error } => {
                    self.pending_effects.remove(&ticket);
                    events.push(EffectEvent::Failed {
                        ticket,
                        error: error.to_string(),
                    });
                }
                EffectPreparationEvent::Cancelled { ticket } => {
                    self.pending_effects.remove(&ticket);
                    events.push(EffectEvent::Cancelled { ticket });
                }
            }
        }
        Ok(events)
    }

    fn cancel_effect(&mut self, ticket: EffectTicket) -> BackendResult<()> {
        if self.effect_loader.cancel(ticket) {
            Ok(())
        } else {
            Err(BackendError::native(format!(
                "unknown or completed effect ticket {}",
                ticket.0
            )))
        }
    }

    fn set_effect_enabled(&mut self, instance_id: &str, enabled: bool) -> BackendResult<()> {
        let instance = self
            .effects
            .get_mut(instance_id)
            .ok_or_else(|| BackendError::unknown_effect_instance(instance_id))?;
        if instance.config.enabled != enabled {
            if let Some(processor) = self.effect_processors.get_mut(instance_id) {
                if !processor.set_host_bypass(!enabled) {
                    processor.reset();
                }
            }
        }
        instance.config.enabled = enabled;
        Ok(())
    }

    fn set_effect_parameter(
        &mut self,
        instance_id: &str,
        parameter: &str,
        value: f32,
    ) -> BackendResult<()> {
        let processor = self
            .effect_processors
            .get_mut(instance_id)
            .ok_or_else(|| BackendError::unknown_effect_instance(instance_id))?;
        processor
            .set_parameter(parameter, value)
            .map_err(BackendError::native)?;
        let instance = self
            .effects
            .get_mut(instance_id)
            .ok_or_else(|| BackendError::unknown_effect_instance(instance_id))?;
        instance.config.parameters.insert(parameter.into(), value);
        Ok(())
    }

    fn remove_effect(&mut self, instance_id: &str) -> BackendResult<()> {
        let instance = self
            .effects
            .get(instance_id)
            .cloned()
            .ok_or_else(|| BackendError::unknown_effect_instance(instance_id))?;

        let restored_endpoints = match (&instance.source, &instance.destination) {
            (Some(source), Some(destination)) => {
                Some(self.effect_restore_endpoints(source, destination)?)
            }
            (None, None) => None,
            _ => return Err(BackendError::effect_routing_incomplete()),
        };
        let links = self.links_touching(&instance);
        let mut removed_links = Vec::with_capacity(links.len());
        for link in links {
            match self.graph.remove_link(link) {
                Ok(removed) => removed_links.push(removed),
                Err(error) => {
                    let mut rollback_errors = Vec::new();
                    for removed in removed_links.into_iter().rev() {
                        if let Err(restore) = self.graph.insert_existing_link(removed) {
                            rollback_errors.push(restore.into());
                        }
                    }
                    return Err(Self::rollback_error(error.into(), rollback_errors));
                }
            }
        }
        if let Some((source, destination)) = restored_endpoints {
            let link_id = self.allocate_link_id();
            if let Err(error) = self.graph.add_link(link_id, source, destination) {
                let mut rollback_errors = Vec::new();
                for link in removed_links {
                    if let Err(restore) = self.graph.insert_existing_link(link) {
                        rollback_errors.push(restore.into());
                    }
                }
                return Err(Self::rollback_error(error.into(), rollback_errors));
            }
        }
        self.remove_effect_node(&instance)
    }
}
