use super::*;

impl PipewireDriver {
    pub(super) fn set_node_props_locked(
        &self,
        node: NodeId,
        properties: Vec<pw::spa::pod::Property>,
    ) -> BackendResult<()> {
        let object = pw::registry::GlobalObject {
            id: native_node_id(node),
            permissions: pw::permissions::PermissionFlags::empty(),
            type_: pw::types::ObjectType::Node,
            // pipewire-rs keeps ObjectType::client_version private; version 3
            // is the public node interface version used by pipewire 0.8.
            version: NODE_INTERFACE_VERSION,
            props: None::<pw::properties::Properties>,
        };
        let proxy = self
            .registry()?
            .bind::<pw::node::Node, _>(&object)
            .map_err(|error| native_error("PipeWire node binding", error))?;
        let value = pw::spa::pod::Value::Object(pw::spa::pod::Object {
            type_: pw::spa::utils::SpaTypes::ObjectParamProps.as_raw(),
            id: ParamType::Props.as_raw(),
            properties,
        });
        let pod_bytes = PodSerializer::serialize(Cursor::new(Vec::new()), &value)
            .map_err(|error| native_error("PipeWire node properties serialization", error))?
            .0
            .into_inner();
        let pod = Pod::from_bytes(&pod_bytes).ok_or_else(|| {
            BackendError::Native("could not serialize PipeWire node properties".into())
        })?;
        proxy.set_param(ParamType::Props, 0, pod);
        drop(proxy);
        self.roundtrip_locked()
    }

    pub(super) fn set_node_mute_locked(&mut self, node: NodeId, muted: bool) -> BackendResult<()> {
        // Relay nodes use application-local gain/mute, not PipeWire Props.
        // The `relay` field only exists with the `relay` feature; without it
        // `is_relay_device_node` always returns false.
        #[cfg(all(target_os = "linux", feature = "relay"))]
        if self.relay.is_some()
            && self
                .graph
                .node(node)
                .is_some_and(|n| is_relay_device_node(&n.name))
        {
            return self.relay_set_playback_mute(muted);
        }
        self.set_node_props_locked(
            node,
            vec![pw::spa::pod::Property::new(
                pw::spa::sys::SPA_PROP_mute,
                pw::spa::pod::Value::Bool(muted),
            )],
        )?;
        let state = self.audio_controls.entry(node).or_default();
        state.muted = Some(muted);
        state.mute_readable = true;
        Ok(())
    }

    pub(super) fn set_node_volume_locked(
        &mut self,
        node: NodeId,
        volume: f32,
    ) -> BackendResult<()> {
        // Relay nodes: linear 0.0..2.0 gain, clamped and stored in shared playback state.
        // The `relay` field only exists with the `relay` feature; without it
        // `is_relay_device_node` always returns false.
        #[cfg(all(target_os = "linux", feature = "relay"))]
        if self.relay.is_some()
            && self
                .graph
                .node(node)
                .is_some_and(|n| is_relay_device_node(&n.name))
        {
            return self.relay_set_playback_gain(volume);
        }
        let volume = volume.clamp(0.0, PIPEWIRE_MAX_VOLUME);
        let spa_volume = ui_volume_to_spa_volume(volume);
        // Write the same control that parse_props reads back.
        let property = if let Some(balance) = self.channel_balance.get(&node) {
            let channels = balance.iter().map(|ratio| spa_volume * ratio).collect();
            pw::spa::pod::Property::new(
                pw::spa::sys::SPA_PROP_channelVolumes,
                Value::ValueArray(pw::spa::pod::ValueArray::Float(channels)),
            )
        } else {
            pw::spa::pod::Property::new(pw::spa::sys::SPA_PROP_volume, Value::Float(spa_volume))
        };
        self.set_node_props_locked(node, vec![property])?;
        let state = self.audio_controls.entry(node).or_default();
        state.volume = Some(volume);
        state.volume_readable = true;
        Ok(())
    }
}
