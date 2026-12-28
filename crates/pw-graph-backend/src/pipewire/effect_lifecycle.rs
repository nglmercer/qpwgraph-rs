//! PipeWire effect lifecycle bridge.
//!
//! Preparation is owned by the shared bounded component manager. This module
//! only translates backend calls into lifecycle events and performs the small
//! control-plane operations that are safe after preparation.

use super::*;
use pw_graph_effects::EffectDescriptor;

impl EffectDriver for PipewireDriver {
    fn effect_descriptors(&self) -> Vec<EffectDescriptor> {
        self.effect_host.descriptors()
    }

    fn effect_instances(&self) -> Vec<EffectInstance> {
        self.effects
            .values()
            .map(super::effects::NativeEffect::snapshot)
            .collect()
    }

    fn effect_diagnostics(&self, instance_id: &str) -> BackendResult<Option<String>> {
        let effect = self
            .effects
            .get(instance_id)
            .ok_or_else(|| BackendError::unknown_effect_instance(instance_id))?;
        Ok(effect.full_diagnostics())
    }

    fn supports_effect_nodes(&self) -> bool {
        true
    }

    fn begin_create_effect(&mut self, request: EffectCreateRequest) -> BackendResult<EffectTicket> {
        self.begin_create_effect_async(request)
    }

    fn poll_effect_events(&mut self) -> BackendResult<Vec<EffectEvent>> {
        self.poll_effect_lifecycle()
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
        let effect = self
            .effects
            .get_mut(instance_id)
            .ok_or_else(|| BackendError::unknown_effect_instance(instance_id))?;
        effect.set_enabled(enabled);
        Ok(())
    }

    fn set_effect_parameter(
        &mut self,
        instance_id: &str,
        parameter: &str,
        value: f32,
    ) -> BackendResult<()> {
        let effect = self
            .effects
            .get_mut(instance_id)
            .ok_or_else(|| BackendError::unknown_effect_instance(instance_id))?;
        effect.set_parameter(parameter, value)
    }

    fn remove_effect(&mut self, instance_id: &str) -> BackendResult<()> {
        self.with_loop(|driver| {
            driver.sync()?;
            driver.remove_effect_locked(instance_id)
        })
    }
}

impl PipewireDriver {
    fn begin_create_effect_async(
        &mut self,
        request: EffectCreateRequest,
    ) -> BackendResult<EffectTicket> {
        if request.instance_id.trim().is_empty() {
            return Err(BackendError::native("effect instance id cannot be empty"));
        }
        if request.effect_id.trim().is_empty() {
            return Err(BackendError::native("effect id cannot be empty"));
        }
        if self.effects.contains_key(&request.instance_id)
            || self
                .pending_effects
                .values()
                .any(|pending| pending.instance_id == request.instance_id)
        {
            return Err(BackendError::effect_already_exists(&request.instance_id));
        }

        let topology_channels = match &request.target {
            EffectTarget::Standalone { .. } => None,
            EffectTarget::Insert {
                source,
                destination,
                ..
            } => self.with_loop(|driver| {
                driver.sync()?;
                driver
                    .effect_link_endpoints_locked(source, destination)
                    .map(|_| driver.inferred_audio_channels(source))
            })?,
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
                        sample_rate: effects::PREPARED_SAMPLE_RATE,
                        channels,
                        max_frames: effects::MAX_DSP_FRAMES,
                    },
                    parameters: request.parameters.clone(),
                    cancellation: pw_graph_effects::EffectCancellation::default(),
                },
            )
            .map_err(BackendError::native)?;
        self.pending_effects.insert(ticket, request);
        Ok(ticket)
    }

    fn activate_pending_effect(
        &mut self,
        ticket: EffectTicket,
        request: EffectCreateRequest,
        prepared: PreparedEffect,
    ) -> BackendResult<EffectInstance> {
        self.with_loop(|driver| {
            driver.sync()?;
            let (node, endpoints) = request.into_node();
            if let Some((source, destination)) = &endpoints {
                driver.effect_link_endpoints_locked(source, destination)?;
            }
            let instance = driver.create_effect_node_prepared_locked(node, prepared)?;
            if let Some((source, destination)) = endpoints {
                driver.commit_insert_effect_locked(source, destination, instance)
            } else {
                Ok(instance)
            }
        })
        .map_err(|error| {
            BackendError::Native(format!(
                "effect ticket {} could not be activated: {error}",
                ticket.0
            ))
        })
    }

    fn poll_effect_lifecycle(&mut self) -> BackendResult<Vec<EffectEvent>> {
        let preparation_events = self.effect_loader.poll_events();
        let mut events = Vec::with_capacity(preparation_events.len());
        for event in preparation_events {
            match event {
                EffectPreparationEvent::Loading { ticket, stage } => {
                    events.push(EffectEvent::Loading { ticket, stage });
                }
                EffectPreparationEvent::Ready { ticket, prepared } => {
                    let Some(pending) = self.pending_effects.remove(&ticket) else {
                        // A cancelled/removed request may finish racing with
                        // the control poll. Its prepared processor is dropped
                        // here and can never mutate the graph.
                        continue;
                    };
                    match self.activate_pending_effect(ticket, pending, prepared) {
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

    /// Infer the selected source's connected audio width for generic effect
    /// negotiation.  The effect provider decides whether that width is
    /// supported; the backend does not branch on a concrete effect ID.
    fn inferred_audio_channels(&self, source: &PortKey) -> Option<u16> {
        if source.port_type != PortType::Audio
            || source.node_type != NodeType::PipeWire && source.node_type != NodeType::Effect
        {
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
        Some(if audio_outputs <= 1 { 1 } else { 2 })
    }
}
