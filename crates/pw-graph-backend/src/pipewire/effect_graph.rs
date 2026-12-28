//! Publish, connect and roll back prepared effect nodes under the loop lock.

use super::*;

impl PipewireDriver {
    pub(super) fn create_effect_node_prepared_locked(
        &mut self,
        request: EffectNodeRequest,
        prepared: PreparedEffect,
    ) -> BackendResult<EffectInstance> {
        if self.effects.contains_key(&request.instance_id) {
            return Err(BackendError::effect_already_exists(&request.instance_id));
        }
        let instance_id = request.instance_id.clone();
        let effect = NativeEffect::activate(&self.thread_loop, request, prepared)?;
        self.finish_create_effect_node_locked(instance_id, effect)
    }

    fn finish_create_effect_node_locked(
        &mut self,
        instance_id: String,
        effect: NativeEffect,
    ) -> BackendResult<EffectInstance> {
        self.effects.insert(instance_id.clone(), effect);

        let result = (|| {
            // `pw_filter_new_simple` owns a small client connection of its
            // own. One round-trip from this driver's core normally observes
            // its globals, but a bounded second synchronization covers the
            // cross-client publication race without ever waiting in a loop.
            self.wait_for_publication(|driver| {
                let Some(effect) = driver.effects.get(&instance_id) else {
                    return false;
                };
                effect.resolved()
                    && driver.graph.node(effect.instance.node_id).is_some()
                    && driver.graph.port(effect.instance.input_port).is_some()
                    && driver.graph.port(effect.instance.output_port).is_some()
            })?;
            let effect = self.effects.get(&instance_id).ok_or_else(|| {
                BackendError::native("new PipeWire effect disappeared during creation")
            })?;
            if effect.resolved() {
                return Ok(effect.snapshot());
            }
            Err(BackendError::native(
                "PipeWire did not publish the effect node and both DSP ports",
            ))
        })();

        if result.is_err() {
            // Dropping the raw filter removes its links/ports. Best-effort
            // synchronization prevents a failed creation from lingering as an
            // unclassified node in the next UI frame.
            if let Some(effect) = self.effects.remove(&instance_id) {
                self.positions.remove(&effect.instance.node_id);
                drop(effect);
            }
            let _ = self.roundtrip_locked();
            let _ = self.rebuild_graph_locked();
        }
        result
    }

    pub(super) fn effect_link_endpoints_locked(
        &self,
        source: &PortKey,
        destination: &PortKey,
    ) -> BackendResult<(PortId, PortId, Link)> {
        let (output, input, link) = self.effect_link_endpoints(source, destination)?;
        let output_port = self
            .graph
            .port(output)
            .ok_or(GraphError::MissingPort(output))?;
        let input_port = self
            .graph
            .port(input)
            .ok_or(GraphError::MissingPort(input))?;
        if output_port.port_type != PortType::Audio || input_port.port_type != PortType::Audio {
            return Err(BackendError::native(
                "PipeWire effects can only be inserted into audio links",
            ));
        }
        Ok((output, input, link))
    }

    /// Remove only the filter node. PipeWire removes all links touching a
    /// destroyed filter, so this is the rollback primitive for a failed insert
    /// as well as the standalone-node removal path.
    fn destroy_effect_node_locked(&mut self, instance_id: &str) -> BackendResult<EffectInstance> {
        let effect = self
            .effects
            .remove(instance_id)
            .ok_or_else(|| BackendError::unknown_effect_instance(instance_id))?;
        let snapshot = effect.snapshot();
        self.positions.remove(&snapshot.node_id);
        drop(effect);
        self.roundtrip_locked()?;
        self.rebuild_graph_locked()?;
        Ok(snapshot)
    }

    /// Restore a direct connection after an inserted filter has gone away.
    /// A user may already have recreated it manually, in which case keeping
    /// that link is the successful, idempotent result.
    fn restore_direct_connection_locked(
        &mut self,
        output: PortId,
        input: PortId,
    ) -> BackendResult<()> {
        if self
            .graph
            .links
            .values()
            .any(|link| link.output_port == output && link.input_port == input)
        {
            if let (Some(output_key), Some(input_key)) =
                (self.graph.port_key(output), self.graph.port_key(input))
            {
                self.allow_blocked_connection(&output_key, &input_key);
            }
            return Ok(());
        }
        self.connect_locked(output, input)?;
        Ok(())
    }

    pub(super) fn commit_insert_effect_locked(
        &mut self,
        source: PortKey,
        destination: PortKey,
        instance: EffectInstance,
    ) -> BackendResult<EffectInstance> {
        let instance_id = &instance.config.instance_id;
        let result = (|| {
            let (output, input, direct_link) =
                self.effect_link_endpoints_locked(&source, &destination)?;
            self.disconnect_locked(direct_link.id)?;
            self.connect_locked(output, instance.input_port)?;
            self.connect_locked(instance.output_port, input)?;
            let effect = self.effects.get_mut(instance_id).ok_or_else(|| {
                BackendError::native("effect disappeared while committing insertion")
            })?;
            effect.instance.source = Some(source.clone());
            effect.instance.destination = Some(destination.clone());
            Ok(effect.snapshot())
        })();

        if let Err(error) = result {
            // The direct link is restored after filter destruction. This also
            // cleans up either half of a partially connected insertion.
            let cleanup = self.destroy_effect_node_locked(instance_id);
            let restore = (|| {
                let (output, input) = self.effect_restore_endpoints(&source, &destination)?;
                self.restore_direct_connection_locked(output, input)
            })();

            // Both rollback directions are independent. Preserve every
            // failure so a caller can distinguish a cleanly rolled-back
            // operation from a graph that still contains a partial effect.
            let mut rollback_errors = Vec::new();
            if let Err(restore_error) = restore {
                rollback_errors.push(format!(
                    "failed to restore the original link: {restore_error}"
                ));
            }
            if let Err(cleanup_error) = cleanup {
                rollback_errors.push(format!(
                    "failed to clean up the effect node: {cleanup_error}"
                ));
            }
            if rollback_errors.is_empty() {
                return Err(error);
            }
            return Err(BackendError::Native(format!(
                "{error}; additionally, {}",
                rollback_errors.join("; ")
            )));
        }
        result
    }

    pub(super) fn remove_effect_locked(&mut self, instance_id: &str) -> BackendResult<()> {
        let instance = self
            .effects
            .get(instance_id)
            .ok_or_else(|| BackendError::unknown_effect_instance(instance_id))?
            .snapshot();
        let endpoints = match (&instance.source, &instance.destination) {
            (Some(source), Some(destination)) => {
                // Refuse to destroy an inserted effect if the persisted
                // endpoints have already vanished; otherwise its original
                // routing could not honestly be restored.
                Some(self.effect_restore_endpoints(source, destination)?)
            }
            (None, None) => None,
            _ => return Err(BackendError::effect_routing_incomplete()),
        };

        self.destroy_effect_node_locked(instance_id)?;
        if let Some((output, input)) = endpoints {
            if let Err(error) = self.restore_direct_connection_locked(output, input) {
                return Err(BackendError::Native(format!(
                    "effect {instance_id} was removed but the original direct connection could not be restored: {error}"
                )));
            }
        }
        Ok(())
    }
}
