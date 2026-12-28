//! Effects are hosted by whichever child backend supports them.

use super::*;

impl pw_graph_backend::EffectDriver for CompositeDriver {
    fn effect_descriptors(&self) -> Vec<pw_graph_effects::EffectDescriptor> {
        self.session()
            .map(|driver| driver.effect_descriptors())
            .unwrap_or_default()
    }

    fn effect_instances(&self) -> Vec<pw_graph_backend::EffectInstance> {
        self.session()
            .map(|driver| driver.effect_instances())
            .unwrap_or_default()
    }

    fn effect_diagnostics(&self, instance_id: &str) -> BackendResult<Option<String>> {
        self.session()
            .map_or(Ok(None), |driver| driver.effect_diagnostics(instance_id))
    }

    fn supports_effect_nodes(&self) -> bool {
        self.session()
            .is_some_and(|driver| driver.supports_effect_nodes())
    }

    fn begin_create_effect(
        &mut self,
        request: pw_graph_backend::EffectCreateRequest,
    ) -> BackendResult<pw_graph_backend::EffectTicket> {
        self.require_session()?.begin_create_effect(request)
    }

    fn poll_effect_events(&mut self) -> BackendResult<Vec<pw_graph_backend::EffectEvent>> {
        let Some(session) = self.session_mut() else {
            return Ok(Vec::new());
        };
        let events = session.poll_effect_events()?;
        // A Ready event exposes a node ID to the UI. Publish its position
        // and ports before the caller persists or wires the new node.
        if events
            .iter()
            .any(|event| matches!(event, pw_graph_backend::EffectEvent::Ready { .. }))
        {
            self.rebuild_after_native_mutation();
        }
        Ok(events)
    }

    fn cancel_effect(&mut self, ticket: pw_graph_backend::EffectTicket) -> BackendResult<()> {
        self.require_session()?.cancel_effect(ticket)
    }

    fn set_effect_enabled(&mut self, instance_id: &str, enabled: bool) -> BackendResult<()> {
        self.require_session()?
            .set_effect_enabled(instance_id, enabled)
    }

    fn set_effect_parameter(
        &mut self,
        instance_id: &str,
        parameter: &str,
        value: f32,
    ) -> BackendResult<()> {
        self.require_session()?
            .set_effect_parameter(instance_id, parameter, value)
    }

    fn remove_effect(&mut self, instance_id: &str) -> BackendResult<()> {
        self.mutate_session(|driver| driver.remove_effect(instance_id))
    }
}
