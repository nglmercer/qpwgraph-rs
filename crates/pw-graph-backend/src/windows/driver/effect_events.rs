//! Effect contracts. Private application chains share the preparation pool
//! with public effect tickets, but only public events go to the UI.

use super::*;
use crate::api;
use pw_graph_effects::EffectPreparationEvent;

impl api::EffectDriver for WindowsAudioDriver {
    fn effect_descriptors(&self) -> Vec<pw_graph_effects::EffectDescriptor> {
        self.effects.descriptors()
    }

    fn effect_instances(&self) -> Vec<api::EffectInstance> {
        let mut instances = self.effects.instances();
        for instance in &mut instances {
            if let Some(diagnostics) = self
                .routing
                .as_ref()
                .and_then(|routing| routing.effect_diagnostics(instance.input_port))
            {
                instance.diagnostics = Some(diagnostics.summary_text());
                instance.error = diagnostics.failure_reason();
                instance.health = if diagnostics.is_bypassed() {
                    pw_graph_effects::EffectHealth::Bypassed
                } else {
                    pw_graph_effects::EffectHealth::from(diagnostics.health())
                };
                instance.lifecycle = if instance.health == pw_graph_effects::EffectHealth::Failed {
                    pw_graph_effects::EffectLifecycle::Degraded
                } else {
                    pw_graph_effects::EffectLifecycle::Active
                };
            }
        }
        instances
    }

    fn effect_diagnostics(&self, instance_id: &str) -> BackendResult<Option<String>> {
        let input_port = self
            .effects
            .get(instance_id)
            .ok_or_else(|| BackendError::unknown_effect_instance(instance_id))?
            .input_port;
        Ok(self
            .routing
            .as_ref()
            .and_then(|routing| routing.effect_diagnostics(input_port))
            .map(|diagnostics| diagnostics.status_text()))
    }

    fn supports_effect_nodes(&self) -> bool {
        true
    }

    fn begin_create_effect(
        &mut self,
        request: api::EffectCreateRequest,
    ) -> BackendResult<api::EffectTicket> {
        self.effects.begin_create_effect(request)
    }

    fn poll_effect_events(&mut self) -> BackendResult<Vec<api::EffectEvent>> {
        let mut events = Vec::new();
        for event in self.effects.poll_preparation_events() {
            match event {
                EffectPreparationEvent::Loading { ticket, stage } => {
                    if !self.pending_application_effects.contains_key(&ticket) {
                        events.push(api::EffectEvent::Loading { ticket, stage });
                    }
                }
                EffectPreparationEvent::Ready { ticket, prepared } => {
                    if self.pending_application_effects.contains_key(&ticket) {
                        self.handle_application_effect_ready(ticket, prepared)?;
                        continue;
                    }
                    let Some(request) = self.effects.take_pending(ticket) else {
                        continue;
                    };
                    let (node, endpoints) = request.into_node();
                    let result = match endpoints {
                        Some((source, destination)) => self.insert_effect_prepared_into_link(
                            node,
                            source,
                            destination,
                            prepared,
                        ),
                        None => self.create_effect_prepared(node, prepared),
                    };
                    match result {
                        Ok(instance) => events.push(api::EffectEvent::Ready {
                            ticket,
                            instance: Box::new(instance),
                        }),
                        Err(error) => events.push(api::EffectEvent::Failed {
                            ticket,
                            error: error.to_string(),
                        }),
                    }
                }
                EffectPreparationEvent::Failed { ticket, error } => {
                    if self.pending_application_effects.contains_key(&ticket) {
                        self.handle_application_effect_failure(ticket, error.to_string());
                        continue;
                    }
                    self.effects.take_pending(ticket);
                    events.push(api::EffectEvent::Failed {
                        ticket,
                        error: error.to_string(),
                    });
                }
                EffectPreparationEvent::Cancelled { ticket } => {
                    if self.pending_application_effects.contains_key(&ticket) {
                        self.handle_application_effect_failure(
                            ticket,
                            "effect preparation was cancelled".into(),
                        );
                        continue;
                    }
                    self.effects.take_pending(ticket);
                    events.push(api::EffectEvent::Cancelled { ticket });
                }
            }
        }
        Ok(events)
    }

    fn cancel_effect(&mut self, ticket: api::EffectTicket) -> BackendResult<()> {
        if self.effects.cancel_effect(ticket) {
            Ok(())
        } else {
            Err(BackendError::native(format!(
                "unknown or completed effect ticket {}",
                ticket.0
            )))
        }
    }

    fn set_effect_enabled(&mut self, instance_id: &str, enabled: bool) -> BackendResult<()> {
        self.set_effect_bypassed(instance_id, enabled)
    }

    fn set_effect_parameter(
        &mut self,
        instance_id: &str,
        parameter: &str,
        value: f32,
    ) -> BackendResult<()> {
        self.set_effect_value(instance_id, parameter, value)
    }

    fn remove_effect(&mut self, instance_id: &str) -> BackendResult<()> {
        self.destroy_effect(instance_id)
    }
}
