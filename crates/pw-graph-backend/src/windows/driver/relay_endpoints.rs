//! Resolve durable relay selectors and start or retarget the WASAPI worker.

use super::*;

impl WindowsAudioDriver {
    /// Create the relay engine and its WASAPI endpoints on first use.
    ///
    /// A WASAPI client is bound to the device it was opened on, so changing
    /// the selected endpoints tears the devices down and starts them again.
    pub(in super::super) fn ensure_relay(
        &mut self,
        config: pw_graph_relay::EngineConfig,
    ) -> BackendResult<&crate::windows_relay::WindowsRelayDevices> {
        let wanted = self.relay_endpoints.clone();
        let mode = self.relay_mode;
        let send_source = self.relay_send_source.clone();
        let receive_sink = self.relay_receive_sink.clone();
        // The persisted/UI selector may be a PKEY stable id. Resolve it to
        // the current MMDevice id only at the WASAPI boundary; the relay
        // object keeps the durable selector for restart comparisons.
        let resolved_send_source = self.resolve_relay_send_source(&send_source);
        let resolved_receive_sink = self.resolve_relay_receive_sink(&receive_sink);
        let application = if mode == api::RelayMode::Emitter {
            match &send_source {
                api::RelaySendSource::Application(selector) => Some(
                    self.relay_application_source(selector)
                        .ok_or_else(|| {
                            BackendError::unsupported(
                                "selected application is not currently available for process-loopback capture",
                            )
                        })
                        .and_then(|application| {
                            // The snapshot deliberately stores a runtime PID,
                            // but a PID can be reused between refreshes. Verify
                            // the stable identity again immediately before
                            // activation so a stale selector can never bind to
                            // an unrelated process.
                            let matches = ProcessIdentity::from_pid(application.pid)
                                .ok()
                                .and_then(|identity| identity.selector_key())
                                .is_some_and(|key| {
                                    key.eq_ignore_ascii_case(&application.selector_key)
                                });
                            matches.then_some(application).ok_or_else(|| {
                                BackendError::unsupported(
                                    "selected application changed before process-loopback activation; refresh the Windows audio graph",
                                )
                            })
                        })?,
                ),
                _ => None,
            }
        } else {
            None
        };
        let default_generation = self.relay_default_generation;
        let selection = crate::windows_relay::RelayWorkerSelection {
            mode,
            send_source,
            receive_sink,
            application,
            default_generation,
            resolved_send_source,
            resolved_receive_sink,
        };
        let restart = self.relay.as_ref().is_some_and(|devices| {
            devices.endpoints() != &wanted
                || devices.needs_restart(
                    selection.mode,
                    &selection.send_source,
                    &selection.receive_sink,
                    selection.application.as_ref(),
                    selection.default_generation,
                )
        });
        if let Some(devices) = self.relay.as_mut() {
            if restart {
                // Keep the authenticated engine/session table alive while
                // replacing only the WASAPI worker.
                devices.restart_endpoint(selection)?;
            }
            devices.handle().update_config(config);
        } else {
            self.relay = Some(crate::windows_relay::WindowsRelayDevices::start_mode(
                config, wanted, selection,
            )?);
        }
        self.sync_relay_capture_manager()?;
        Ok(self.relay.as_ref().expect("relay was just created"))
    }

    pub(super) fn sync_relay_capture_manager(&mut self) -> BackendResult<()> {
        let key = self
            .relay
            .as_ref()
            .and_then(|devices| devices.process_capture_key().cloned());
        self.process_captures =
            self.worker_request(|reply| WorkerCommand::SetExternalRelayCapture(key, reply))?;
        if !self.application_routes.rules().is_empty() {
            self.reconcile_application_route_snapshot();
        }
        Ok(())
    }

    fn resolve_relay_send_source(&self, source: &api::RelaySendSource) -> api::RelaySendSource {
        match source {
            api::RelaySendSource::InputDevice(id) => api::RelaySendSource::InputDevice(
                self.resolve_relay_endpoint_id(id, AudioFlow::Capture),
            ),
            api::RelaySendSource::OutputMonitor(id) => api::RelaySendSource::OutputMonitor(
                self.resolve_relay_endpoint_id(id, AudioFlow::Render),
            ),
            other => other.clone(),
        }
    }

    fn resolve_relay_receive_sink(&self, sink: &api::RelayReceiveSink) -> api::RelayReceiveSink {
        match sink {
            api::RelayReceiveSink::OutputDevice(id) => api::RelayReceiveSink::OutputDevice(
                self.resolve_relay_endpoint_id(id, AudioFlow::Render),
            ),
            other => other.clone(),
        }
    }

    fn resolve_relay_endpoint_id(&self, selector: &str, flow: AudioFlow) -> String {
        self.endpoint_selectors
            .iter()
            .find(|(_, endpoint)| {
                endpoint.data_flow == flow
                    && (endpoint
                        .stable_id
                        .as_deref()
                        .is_some_and(|stable_id| stable_id == selector)
                        || endpoint.current_mmdevice_id.as_deref() == Some(selector))
            })
            .map(|(current_id, _)| current_id.clone())
            .unwrap_or_else(|| selector.to_owned())
    }

    pub(super) fn relay_endpoint_selector_token(
        &self,
        current_id: &str,
        flow: AudioFlow,
    ) -> String {
        self.endpoint_selectors
            .get(current_id)
            .filter(|endpoint| endpoint.data_flow == flow)
            .and_then(|endpoint| {
                endpoint
                    .stable_id
                    .clone()
                    .or_else(|| endpoint.current_mmdevice_id.clone())
            })
            .unwrap_or_else(|| current_id.to_owned())
    }

    fn relay_application_source(
        &self,
        selector: &str,
    ) -> Option<crate::windows_relay::RelayApplicationSource> {
        self.relay_application_sources
            .iter()
            .find(|(key, _, _)| key.eq_ignore_ascii_case(selector))
            .map(
                |(selector_key, _, pid)| crate::windows_relay::RelayApplicationSource {
                    selector_key: selector_key.clone(),
                    pid: *pid,
                },
            )
    }

    pub(super) fn reconcile_relay_worker(&mut self) -> BackendResult<()> {
        let Some(config) = self.relay.as_ref().map(|devices| devices.handle().config()) else {
            return Ok(());
        };
        self.ensure_relay(config)?;
        Ok(())
    }

    /// Choose which endpoints the relay taps and plays on.
    ///
    /// Ids are Core Audio device ids, the same ones the endpoint nodes are
    /// built from, so the UI can offer the cards it already draws. `None`
    /// tracks the default playback endpoint. Takes effect on the next relay
    /// start; if the relay is already running it is restarted.
    pub fn set_relay_endpoints(
        &mut self,
        endpoints: crate::windows_relay::RelayEndpoints,
    ) -> BackendResult<()> {
        if self.relay_endpoints == endpoints {
            return Ok(());
        }
        self.relay_endpoints = endpoints;
        // Preserve the old pair API while translating it into the canonical
        // Emitter/Receiver selectors. The running engine stays alive; only the
        // one affected WASAPI worker is replaced by `ensure_relay`.
        self.relay_send_source = self
            .relay_endpoints
            .capture
            .clone()
            .map(api::RelaySendSource::OutputMonitor)
            .unwrap_or(api::RelaySendSource::DefaultOutputMonitor);
        self.relay_receive_sink = self
            .relay_endpoints
            .playback
            .clone()
            .map(api::RelayReceiveSink::OutputDevice)
            .unwrap_or(api::RelayReceiveSink::DefaultOutput);
        self.reconcile_relay_worker()
    }

    /// Endpoints the relay is configured to use.
    pub fn relay_endpoints(&self) -> &crate::windows_relay::RelayEndpoints {
        &self.relay_endpoints
    }

    /// Playback endpoints the relay can be pointed at, as `(id, name)`.
    pub fn relay_endpoint_choices(&self) -> Vec<(String, String)> {
        self.relay_endpoint_choices.clone()
    }

    /// A PIN starts an explicit pairing. Trusted reconnects reuse the
    /// enrolled identity and never enable enrollment on a fresh client.
    pub(super) fn relay_client(
        &mut self,
        pin: Option<&str>,
        mode: api::RelayMode,
        generation: u64,
    ) -> BackendResult<&crate::windows_relay::WindowsRelayDevices> {
        self.relay_mode = mode;
        self.relay_mode_generation = generation;
        let config = if let Some(devices) = &self.relay {
            let mut config = devices.handle().config();
            if let Some(pin) = pin {
                config.pin = pin.to_owned();
            }
            api::apply_relay_mode(&mut config, mode, generation);
            config
        } else {
            Self::relay_config(api::RelayHostRequest {
                device_name: "qpwgraph-rs".into(),
                pin: pin.unwrap_or_default().to_owned(),
                port: 0,
                codec: api::RelayCodecKind::Opus,
                frame_ms: 10,
                transport: api::RelayTransportPreference::Auto,
                mode,
                mode_generation: generation,
                device_id: pw_graph_relay::generate_device_id(),
                trusted_peers: Vec::new(),
                trust_new_peers: pin.is_some(),
            })
        };
        self.ensure_relay(config)
    }

    /// The relay's format, fixed by the WASAPI endpoints that carry it.
    pub(super) fn relay_config(options: api::RelayHostRequest) -> pw_graph_relay::EngineConfig {
        pw_graph_relay::EngineConfig {
            device_kind: api::RelayDeviceKind::Other,
            sample_rate: crate::windows_relay::RELAY_SAMPLE_RATE,
            channels: crate::windows_relay::RELAY_CHANNELS,
            // The WASAPI relay endpoints run 48 kHz stereo, so that is this
            // machine's local geometry; sessions negotiating anything else are
            // converted rather than misinterpreted.
            local_sample_rate: crate::windows_relay::RELAY_SAMPLE_RATE,
            local_channels: crate::windows_relay::RELAY_CHANNELS,
            ..options.into_config()
        }
    }
}

pub(super) fn normalize_windows_send_source(
    source: api::RelaySendSource,
) -> BackendResult<api::RelaySendSource> {
    match source {
        api::RelaySendSource::InputDevice(id) => Ok(api::RelaySendSource::InputDevice(
            id.strip_prefix("input:").unwrap_or(&id).to_owned(),
        )),
        api::RelaySendSource::OutputMonitor(id) => Ok(api::RelaySendSource::OutputMonitor(
            id.strip_prefix("monitor:").unwrap_or(&id).to_owned(),
        )),
        api::RelaySendSource::Application(id) => Ok(api::RelaySendSource::Application(
            id.strip_prefix("application:").unwrap_or(&id).to_owned(),
        )),
        api::RelaySendSource::ManualGraph => Err(BackendError::unsupported(
            "Windows direct relay cannot use a manual graph source",
        )),
        other => Ok(other),
    }
}

pub(super) fn normalize_windows_receive_sink(
    sink: api::RelayReceiveSink,
) -> BackendResult<api::RelayReceiveSink> {
    match sink {
        api::RelayReceiveSink::OutputDevice(id) => Ok(api::RelayReceiveSink::OutputDevice(
            id.strip_prefix("output:").unwrap_or(&id).to_owned(),
        )),
        api::RelayReceiveSink::ManualGraph => Err(BackendError::unsupported(
            "Windows direct relay cannot use a manual graph sink",
        )),
        other => Ok(other),
    }
}
