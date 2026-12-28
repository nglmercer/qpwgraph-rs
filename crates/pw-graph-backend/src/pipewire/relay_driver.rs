//! PipeWire relay driver integration.
//!
//! Relay control and route reconciliation are kept out of the graph driver
//! composition module. All methods remain on PipewireDriver so the public
//! backend contract does not change, but the relay-specific policy is now
//! isolated behind the relay feature.

use super::*;

#[cfg(all(target_os = "linux", feature = "relay"))]
impl RelayDriver for PipewireDriver {
    fn relay_available(&self) -> bool {
        true
    }

    fn relay_status(&self) -> RelayEngineStatus {
        self.relay
            .as_ref()
            .map(|set| set.handle().status())
            .unwrap_or_default()
    }

    fn relay_devices_active(&self) -> bool {
        self.relay.is_some()
    }

    fn relay_start_host(&mut self, request: RelayHostRequest) -> BackendResult<u16> {
        if request.mode != RelayMode::Receiver {
            return Err(BackendError::unsupported(
                "a local relay host must run in Receiver mode",
            ));
        }
        self.with_loop(|driver| {
            let set = driver.ensure_relay_devices_locked(&request.device_name)?;
            set.local_router.set_mode(request.mode);
            let config = request.into_config();
            set.handle().update_config(config);
            set.handle()
                .host_start()
                .map_err(|error| BackendError::native(format!("relay host start failed: {error}")))
        })
    }

    fn relay_stop_host(&mut self) -> BackendResult<()> {
        if let Some(set) = self.relay.as_mut() {
            set.handle().host_stop().map_err(|error| {
                BackendError::native(format!("relay host stop failed: {error}"))
            })?;
        }
        Ok(())
    }

    fn relay_connect_mode(
        &mut self,
        target: std::net::SocketAddr,
        pin: &str,
        mode: RelayMode,
        generation: u64,
    ) -> BackendResult<RelaySessionId> {
        self.with_loop(|driver| {
            let set = driver.relay_client_locked(mode, generation)?;
            Ok(set.handle().connect_mode(target, pin, mode))
        })
    }

    fn relay_connect_trusted_mode(
        &mut self,
        target: std::net::SocketAddr,
        peer_id: &str,
        secret: [u8; 32],
        mode: RelayMode,
        generation: u64,
    ) -> BackendResult<RelaySessionId> {
        self.with_loop(|driver| {
            let set = driver.relay_client_locked(mode, generation)?;
            Ok(set
                .handle()
                .connect_trusted_mode(target, peer_id, secret, mode))
        })
    }

    fn relay_configure_identity(
        &mut self,
        device_id: String,
        trusted_peers: Vec<super::api::RelayTrustedPeer>,
        transport: RelayTransportPreference,
    ) -> BackendResult<()> {
        self.with_loop(|driver| {
            let device_name = driver
                .relay
                .as_ref()
                .map(|set| set.handle().config().device_name)
                .unwrap_or_else(|| "qpwgraph-rs".into());
            let set = driver.ensure_relay_devices_locked(&device_name)?;
            let mut config = set.handle().config();
            config.device_id = device_id;
            config.trusted_peers = trusted_peers;
            config.transport = transport;
            config.trust_new_peers = true;
            set.handle().update_config(config);
            Ok(())
        })
    }

    fn relay_offer_mode(
        &mut self,
        session: RelaySessionId,
        mode: RelayMode,
        generation: u64,
    ) -> BackendResult<()> {
        let Some(set) = self.relay.as_ref() else {
            return Err(BackendError::native("no relay session exists"));
        };
        set.handle()
            .offer_mode(session, mode, generation)
            .map_err(|error| BackendError::native(format!("relay mode offer failed: {error}")))
    }

    fn relay_disconnect(&mut self, session: RelaySessionId) -> BackendResult<()> {
        let Some(set) = self.relay.as_mut() else {
            return Err(BackendError::native(
                "no relay session exists to disconnect",
            ));
        };
        set.handle()
            .disconnect(session)
            .map_err(|error| BackendError::native(format!("relay disconnect failed: {error}")))
    }

    fn relay_trusted_enrollment_secret(
        &self,
        transaction_id: u64,
    ) -> BackendResult<Option<[u8; 32]>> {
        Ok(self
            .relay
            .as_ref()
            .and_then(|set| set.handle().trusted_enrollment_secret(transaction_id)))
    }

    fn relay_accept_trusted_enrollment(&mut self, transaction_id: u64) -> BackendResult<()> {
        let Some(set) = self.relay.as_ref() else {
            return Err(BackendError::native("no relay host is running"));
        };
        set.handle()
            .accept_trusted_enrollment(transaction_id)
            .map_err(|error| {
                BackendError::native(format!("trusted enrollment commit failed: {error}"))
            })
    }

    fn relay_reject_trusted_enrollment(
        &mut self,
        transaction_id: u64,
        reason: &str,
    ) -> BackendResult<()> {
        let Some(set) = self.relay.as_ref() else {
            return Err(BackendError::native("no relay host is running"));
        };
        set.handle()
            .reject_trusted_enrollment(transaction_id, reason)
            .map_err(|error| {
                BackendError::native(format!("trusted enrollment rejection failed: {error}"))
            })
    }

    fn relay_remove_trusted_peer(&mut self, peer_id: &str) -> BackendResult<()> {
        let Some(set) = self.relay.as_ref() else {
            return Err(BackendError::native("no relay engine is running"));
        };
        set.handle()
            .remove_trusted_peer(peer_id)
            .map_err(|error| BackendError::native(format!("trusted peer removal failed: {error}")))
    }

    fn relay_events(&mut self) -> Vec<RelayEvent> {
        let events = self
            .relay
            .as_mut()
            .map(|set| set.handle().events())
            .unwrap_or_default();
        // Session readiness is the authoritative signal that audio workers
        // are ready. When it arrives, the graph must be refreshed and the
        // relay route reconciled/verified before the UI reports Connected.
        // This makes the first connect work without requiring disconnect/reconnect.
        let resolved_mode = events.iter().rev().find_map(|event| match event {
            RelayEvent::FlowResolved { mode, .. } => Some(*mode),
            _ => None,
        });
        if events.iter().any(|e| {
            matches!(
                e,
                RelayEvent::SessionEstablished { .. } | RelayEvent::FlowResolved { .. }
            )
        }) {
            let _ = self.with_loop(|driver| {
                driver.rebuild_graph_locked()?;
                if let Some(mode) =
                    resolved_mode.or_else(|| driver.relay.as_ref()?.local_router.mode)
                {
                    driver.ensure_relay_local_route_locked(mode)?;
                }
                Ok(())
            });
        }
        events
    }

    fn relay_discovery_start(&mut self) -> BackendResult<()> {
        self.with_loop(|driver| {
            let set = driver.ensure_relay_devices_locked("qpwgraph-rs")?;
            set.handle()
                .discovery_start()
                .map_err(|error| BackendError::native(format!("relay discovery failed: {error}")))
        })
    }

    fn relay_discovery_stop(&mut self) {
        if let Some(set) = self.relay.as_ref() {
            set.handle().discovery_stop();
        }
    }

    fn relay_discovery_usb_link_lost(&mut self) {
        if let Some(set) = self.relay.as_ref() {
            set.handle().discovery_usb_link_lost();
        }
    }

    fn relay_usb_link_present(&self) -> bool {
        pw_graph_relay::netlink::local_links()
            .iter()
            .any(|link| link.kind == pw_graph_relay::LinkKind::Usb)
    }

    fn relay_peers(&self) -> Vec<RelayPeerInfo> {
        self.relay
            .as_ref()
            .map(|set| set.handle().discovered_peers())
            .unwrap_or_default()
    }

    fn relay_local_links(&self) -> Vec<pw_graph_relay::LocalLink> {
        pw_graph_relay::netlink::display_links()
    }

    fn relay_playback_status(&self) -> crate::RelayPlaybackStatus {
        if let Some(set) = &self.relay {
            let router = &set.local_router;
            let state = router.playback_state();
            crate::RelayPlaybackStatus {
                sink_name: if state == RelayPlaybackState::Connected {
                    router.state.sink_id.clone()
                } else {
                    None
                },
                state,
                gain: set.playback_shared.gain(),
                muted: set.playback_shared.muted(),
                enabled: router.enabled,
                meters: set.playback_shared.snapshot(),
            }
        } else {
            crate::RelayPlaybackStatus {
                gain: self.relay_playback_gain,
                muted: self.relay_playback_muted,
                enabled: self.relay_playback_enabled,
                ..Default::default()
            }
        }
    }

    fn relay_set_playback_enabled(&mut self, enabled: bool) -> BackendResult<()> {
        self.relay_playback_enabled = enabled;
        if let Some(set) = self.relay.as_mut() {
            set.local_router.enabled = enabled;
            // Log major state transitions only, not per frame
            if enabled {
                eprintln!("Relay playback starting");
            } else {
                eprintln!("Relay playback disabled");
            }
        }
        // Propagate routing failures so the UI does not show a healthy state
        // while the PipeWire link could not be created.
        self.with_loop(|driver| driver.reconcile_relay_route_locked().map(|_| ()))
    }

    fn relay_set_playback_gain(&mut self, gain: f32) -> BackendResult<()> {
        let gain = relay::clamp_gain(gain);
        self.relay_playback_gain = gain;
        if let Some(set) = self.relay.as_mut() {
            set.playback_shared.set_gain(gain);
            eprintln!(
                "Relay playback gain: {}% ({:.1} dB)",
                (gain * 100.0) as u32,
                if gain > 0.0 {
                    20.0 * gain.log10()
                } else {
                    f32::NEG_INFINITY
                }
            );
        }
        Ok(())
    }

    fn relay_set_playback_mute(&mut self, muted: bool) -> BackendResult<()> {
        self.relay_playback_muted = muted;
        if let Some(set) = self.relay.as_mut() {
            set.playback_shared.set_muted(muted);
            eprintln!("Relay playback mute: {}", muted);
        }
        Ok(())
    }

    fn relay_set_playback_sink(&mut self, sink: Option<String>) -> BackendResult<()> {
        let receive_sink = sink
            .clone()
            .map(RelayReceiveSink::OutputDevice)
            .unwrap_or(RelayReceiveSink::DefaultOutput);
        self.relay_receive_sink = receive_sink.clone();
        if let Some(set) = self.relay.as_mut() {
            set.local_router.set_receive_sink(receive_sink);
            if let Some(name) = &sink {
                eprintln!("Relay playback sink selected: {name}");
            } else {
                eprintln!("Relay playback sink selected: Default");
            }
        }
        self.with_loop(|driver| driver.reconcile_relay_route_locked().map(|_| ()))
    }

    fn relay_playback_sinks(&self) -> Vec<crate::RelaySinkInfo> {
        self.graph
            .nodes
            .values()
            .filter(|n| {
                n.name != relay::RELAY_SOURCE_NAME
                    && n.name != relay::RELAY_SINK_NAME
                    && n.ports.iter().any(|pid| {
                        self.graph.port(*pid).is_some_and(|p| {
                            p.direction.is_sink() && p.port_type == PortType::Audio
                        })
                    })
            })
            .map(|n| crate::RelaySinkInfo {
                name: n.name.clone(),
                description: n.name.clone(),
                serial: n.serial,
            })
            .collect()
    }

    fn relay_ensure_playback_route(&mut self) -> BackendResult<crate::RelayPlaybackState> {
        self.with_loop(|driver| {
            driver.reconcile_relay_route_locked()?;
            let status = driver.relay_playback_status();
            Ok(status.state)
        })
    }

    fn relay_send_sources(&self) -> Vec<RelayEndpointInfo> {
        let mut sources = vec![RelayEndpointInfo {
            id: "default-input".into(),
            name: "Default input".into(),
            description: "PipeWire/WirePlumber default.audio.source".into(),
        }];
        sources.push(RelayEndpointInfo {
            id: "manual".into(),
            name: "Manual graph".into(),
            description: "Leave Emitter routing to the PipeWire graph".into(),
        });
        sources.extend(self.pipewire_relay_endpoint_infos(true, false));
        sources.extend(self.pipewire_relay_endpoint_infos(false, true));
        sources
    }

    fn relay_receive_sinks(&self) -> Vec<RelayEndpointInfo> {
        let mut sinks = vec![RelayEndpointInfo {
            id: "default-output".into(),
            name: "Default output".into(),
            description: "PipeWire/WirePlumber default.audio.sink".into(),
        }];
        sinks.push(RelayEndpointInfo {
            id: "manual".into(),
            name: "Manual graph".into(),
            description: "Leave Receiver routing to the PipeWire graph".into(),
        });
        sinks.extend(self.pipewire_relay_endpoint_infos(false, false));
        sinks
    }

    fn relay_set_send_source(&mut self, source: RelaySendSource) -> BackendResult<()> {
        if matches!(&source, RelaySendSource::Application(_)) {
            return Err(BackendError::unsupported(
                "application relay selectors are available only on Windows",
            ));
        }
        self.relay_send_source = source.clone();
        self.with_loop(|driver| {
            if let Some(set) = driver.relay.as_mut() {
                set.local_router.set_send_source(source);
                if set.local_router.mode.is_some() {
                    driver.reconcile_relay_route_locked()?;
                }
            }
            Ok(())
        })
    }

    fn relay_set_receive_sink(&mut self, sink: RelayReceiveSink) -> BackendResult<()> {
        self.relay_receive_sink = sink.clone();
        self.with_loop(|driver| {
            if let Some(set) = driver.relay.as_mut() {
                set.local_router.set_receive_sink(sink);
                if set.local_router.mode.is_some() {
                    driver.reconcile_relay_route_locked()?;
                }
            }
            Ok(())
        })
    }

    fn relay_ensure_local_route(&mut self, mode: RelayMode) -> BackendResult<RelayLocalRouteState> {
        self.with_loop(|driver| driver.ensure_relay_local_route_locked(mode))
    }
}

#[cfg(all(target_os = "linux", feature = "relay"))]
impl PipewireDriver {
    fn pipewire_relay_endpoint_infos(
        &self,
        input_source: bool,
        output_monitor: bool,
    ) -> Vec<RelayEndpointInfo> {
        let registry = self.state.lock().unwrap().clone();
        self.graph
            .nodes
            .values()
            .filter_map(|node| {
                if node.name == relay::RELAY_SOURCE_NAME || node.name == relay::RELAY_SINK_NAME {
                    return None;
                }
                let record = registry.nodes.get(&native_node_id(node.id))?;
                let media_class = record.media_class.to_ascii_lowercase();
                let has_source = node.ports.iter().any(|port_id| {
                    self.graph.port(*port_id).is_some_and(|port| {
                        port.direction.is_source()
                            && (port.port_type == PortType::Audio
                                || port.port_type == PortType::Unknown)
                    })
                });
                let has_sink = node.ports.iter().any(|port_id| {
                    self.graph.port(*port_id).is_some_and(|port| {
                        port.direction.is_sink()
                            && (port.port_type == PortType::Audio
                                || port.port_type == PortType::Unknown)
                    })
                });
                let matches = if input_source {
                    // Physical sources and application playback streams both
                    // expose source ports. The latter are commonly classified
                    // as Stream/Output/Audio rather than Audio/Source.
                    (media_class.contains("source")
                        || media_class.contains("stream/output")
                        || media_class.contains("audio/output"))
                        && has_source
                } else if output_monitor {
                    media_class.contains("sink") && has_source
                } else {
                    media_class.contains("sink") && has_sink
                };
                matches.then(|| RelayEndpointInfo {
                    id: if input_source {
                        format!("input:{}", node.name)
                    } else if output_monitor {
                        format!("monitor:{}", node.name)
                    } else {
                        format!("output:{}", node.name)
                    },
                    name: record.name.clone(),
                    description: format!("{} ({})", record.name, node.name),
                })
            })
            .collect()
    }

    fn relay_client_locked(
        &mut self,
        mode: RelayMode,
        generation: u64,
    ) -> BackendResult<&mut relay::RelayRuntimeSet> {
        let device_name = self
            .relay
            .as_ref()
            .map(|set| set.handle().config().device_name)
            .unwrap_or_else(|| "qpwgraph-rs".into());
        let set = self.ensure_relay_devices_locked(&device_name)?;
        set.local_router.set_mode(mode);
        let mut config = set.handle().config();
        apply_relay_mode(&mut config, mode, generation);
        set.handle().update_config(config);
        Ok(set)
    }

    /// Create the relay engine and virtual devices on first use. The caller
    /// must hold the ThreadLoop lock.
    fn ensure_relay_devices_locked(
        &mut self,
        device_name: &str,
    ) -> BackendResult<&mut relay::RelayRuntimeSet> {
        if self.relay.is_none() {
            let mut set = relay::RelayRuntimeSet::create(&self.thread_loop, device_name)?;
            set.local_router
                .set_send_source(self.relay_send_source.clone());
            set.local_router
                .set_receive_sink(self.relay_receive_sink.clone());
            set.playback_shared.set_gain(self.relay_playback_gain);
            set.playback_shared.set_muted(self.relay_playback_muted);
            set.local_router.enabled = self.relay_playback_enabled;
            self.relay = Some(set);
            // `pw_filter_new_simple` owns a small client connection of its
            // own, so the new virtual devices are published across clients.
            // Mirror the effect-creation synchronization: one round-trip
            // normally observes the globals, and a bounded second pass
            // covers the publication race without ever waiting in a loop.
            self.wait_for_publication(|driver| driver.relay_devices_visible_locked())?;
        }
        Ok(self
            .relay
            .as_mut()
            .expect("relay set was just created above"))
    }

    pub(super) fn ensure_relay_local_route_locked(
        &mut self,
        mode: RelayMode,
    ) -> BackendResult<RelayLocalRouteState> {
        if let Some(set) = self.relay.as_mut() {
            // Keep explicit mode changes even if the graph refresh fails.
            set.local_router.set_mode(mode);
        }
        self.reconcile_relay_route_locked()
    }

    /// Reconcile exactly one qpwgraph-owned local route. The route is
    /// destroyed before a mode/endpoint change is created, so a rapid
    /// Emitter ↔ Receiver transition can never leave both automatic paths
    /// connected at once.
    fn reconcile_relay_route_locked(&mut self) -> BackendResult<RelayLocalRouteState> {
        if self.relay.is_none() {
            return Ok(RelayLocalRouteState::default());
        }
        self.rebuild_graph_locked()?;
        let (mode, enabled, manual, previous_ids, desired) = {
            let registry = self.state.lock().unwrap();
            let set = self.relay.as_mut().expect("relay set exists");
            // Playback controls can run before a session selects its mode.
            let mode = *set.local_router.mode.get_or_insert(RelayMode::Receiver);
            let manual = match mode {
                RelayMode::Emitter => {
                    matches!(
                        set.local_router.send_source,
                        RelaySendSource::ManualGraph | RelaySendSource::Application(_)
                    )
                }
                RelayMode::Receiver => {
                    matches!(
                        set.local_router.receive_sink,
                        RelayReceiveSink::ManualGraph | RelayReceiveSink::VirtualMicrophone
                    )
                }
            };
            let desired = set.local_router.desired_links(
                &self.graph,
                &registry.nodes,
                registry.default_source.as_ref(),
                registry.default_sink.as_ref(),
            );
            (
                mode,
                set.local_router.enabled,
                manual,
                set.local_router.link_ids.clone(),
                desired,
            )
        };

        let existing_owned_pairs: std::collections::BTreeSet<(PortId, PortId)> = previous_ids
            .iter()
            .filter_map(|id| self.graph.link(LinkId(*id)))
            .map(|link| (link.output_port, link.input_port))
            .collect();
        let desired_pairs = desired.as_ref().map(|(pairs, _, _, _)| {
            pairs
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
        });

        // Idempotent fast path: the exact owned route is already connected.
        if enabled
            && desired_pairs.as_ref().is_some_and(|pairs| {
                *pairs == existing_owned_pairs && previous_ids.len() == pairs.len()
            })
        {
            let state = desired.as_ref().map_or_else(
                RelayLocalRouteState::default,
                |(_, source, sink, description)| RelayLocalRouteState {
                    mode: Some(mode),
                    active: true,
                    source_id: Some(source.clone()),
                    sink_id: Some(sink.clone()),
                    description: description.clone(),
                },
            );
            if let Some(set) = self.relay.as_mut() {
                set.local_router.state = state.clone();
            }
            return Ok(state);
        }

        // Disconnect only links created by this router, preserving user links.
        for id in previous_ids {
            let link_id = LinkId(id);
            if self.graph.link(link_id).is_some() {
                let _ = self.disconnect_locked(link_id);
            }
        }
        if let Some(set) = self.relay.as_mut() {
            set.local_router.link_ids.clear();
        }

        let Some((pairs, source_id, sink_id, description)) = desired else {
            let state = RelayLocalRouteState {
                mode: Some(mode),
                active: false,
                source_id: None,
                sink_id: None,
                description: if !enabled {
                    "local relay route disabled".into()
                } else {
                    if manual {
                        "manual graph routing".into()
                    } else {
                        match mode {
                            RelayMode::Emitter => "waiting for an input source".into(),
                            RelayMode::Receiver => "waiting for an output sink".into(),
                        }
                    }
                },
            };
            if let Some(set) = self.relay.as_mut() {
                set.local_router.state = state.clone();
            }
            return Ok(state);
        };

        let mut owned_ids = Vec::new();
        for (output, input) in pairs.iter().copied() {
            if let Some(existing) = self
                .graph
                .links
                .values()
                .find(|link| link.output_port == output && link.input_port == input)
            {
                // A pre-existing user link is valid, but it is not ours to
                // remove on a later mode switch.
                if existing_owned_pairs.contains(&(output, input)) {
                    owned_ids.push(existing.id.0);
                }
                continue;
            }
            match self.connect_locked(output, input) {
                Ok(link) => owned_ids.push(link.id.0),
                Err(error) => {
                    for id in owned_ids.iter().copied() {
                        if self.graph.link(LinkId(id)).is_some() {
                            let _ = self.disconnect_locked(LinkId(id));
                        }
                    }
                    let state = RelayLocalRouteState {
                        mode: Some(mode),
                        active: false,
                        source_id: None,
                        sink_id: None,
                        description: format!("local relay route failed: {error}"),
                    };
                    if let Some(set) = self.relay.as_mut() {
                        set.local_router.state = state;
                    }
                    return Err(BackendError::native(format!(
                        "could not create local relay route: {error}"
                    )));
                }
            }
        }
        let state = RelayLocalRouteState {
            mode: Some(mode),
            active: true,
            source_id: Some(source_id),
            sink_id: Some(sink_id),
            description,
        };
        if let Some(set) = self.relay.as_mut() {
            set.local_router.link_ids = owned_ids;
            set.local_router.state = state.clone();
        }
        Ok(state)
    }

    /// Whether both relay virtual devices are present in the current graph.
    fn relay_devices_visible_locked(&self) -> bool {
        self.graph
            .nodes
            .values()
            .any(|node| node.name == relay::RELAY_SOURCE_NAME)
            && self
                .graph
                .nodes
                .values()
                .any(|node| node.name == relay::RELAY_SINK_NAME)
    }
}
