use crate::icons::icon_data_url_with_parent;
use crate::service::relay::snapshot::ui_relay_status;
use crate::service::settings::{layout_key_counts, ui_settings};
use crate::service::ServiceState;
use pw_graph_backend::video::VideoNodeState;
use pw_graph_config::node_layout_key;
use pw_graph_patchbay::ReconcileStatus;
use pw_graph_ui_protocol::{
    UiAudioState, UiCapabilities, UiEffectDescriptor, UiEffectInstance, UiEffectParameter, UiLink,
    UiNode, UiPatchbayReconcile, UiPatchbayRule, UiPort, UiRecorder, UiRecoveredRecording,
    UiScreenCastStatus, UiSnapshot, UiVideoFilter, UiVirtualDisplayStatus, UI_PROTOCOL_VERSION,
};

impl ServiceState {
    pub(super) fn snapshot(&self) -> UiSnapshot {
        let driver = self.backend.driver();
        let config = &self.config;
        let patchbay = &self.patchbay;
        let reconcile_report = self.reconciler.last_report();
        let patchbay_activated = self.patchbay_activated;
        let patchbay_path = self.patchbay_path.as_deref();
        let capabilities = driver.capabilities();
        let graph = driver.graph();
        let previews = pw_graph_app_core::video::preview_targets(driver);

        let layout_key_counts = layout_key_counts(graph);
        let nodes = graph
            .nodes
            .values()
            .map(|node| {
                let volume_max = driver.node_capabilities(node.id).volume_max;

                let state = driver
                    .node_audio_state(node.id)
                    .unwrap_or(pw_graph_backend::NodeAudioState::UNSUPPORTED);
                let meter = self.meter_cache.get(&node.id);
                let audio = UiAudioState {
                    volume: state.volume,
                    muted: state.muted,
                    volume_readable: state.volume_readable,
                    volume_writable: state.volume_writable,
                    mute_readable: state.mute_readable,
                    mute_writable: state.mute_writable,
                    volume_max,

                    meter_available: meter.is_some(),
                    meter_rms: meter.map(|meter| meter.rms).unwrap_or(0.0),
                    meter_peak: meter.map(|meter| meter.peak).unwrap_or(0.0),
                };
                let ports = node
                    .ports
                    .iter()
                    .filter_map(|id| graph.port(*id))
                    .map(|port| UiPort {
                        id: port.id.0.to_string(),
                        node_id: port.node_id.0.to_string(),
                        name: port.name.clone(),
                        channel: port.channel.clone(),
                        direction: format!("{:?}", port.direction),
                        port_type: format!("{:?}", port.port_type),
                        color: port.port_type.color_hex().to_owned(),
                    })
                    .collect();
                let layout_key = node_layout_key(node);
                let appearance = if layout_key_counts.get(&layout_key) == Some(&1) {
                    config.node_view_by_name.get(&layout_key)
                } else {
                    None
                };
                UiNode {
                    id: node.id.0.to_string(),
                    video_preview_target: previews.get(&node.id).map(|target| target.key()),
                    name: node.name.clone(),
                    node_type: format!("{:?}", node.node_type),
                    x: node.position[0],
                    y: node.position[1],
                    icon_name: node.icon_name.clone(),
                    icon_data_url: icon_data_url_with_parent(
                        node.icon_name.as_deref(),
                        node.identity.process_id,
                    ),
                    application_name: node.identity.application_name.clone(),
                    process_binary: node.identity.process_binary.clone(),
                    process_id: node.identity.process_id,
                    collapsed: appearance.map(|value| value.collapsed).unwrap_or(false),
                    custom_name: appearance.and_then(|value| value.custom_name.clone()),
                    custom_color: appearance
                        .and_then(|value| value.color)
                        .map(|[red, green, blue, _]| format!("#{red:02x}{green:02x}{blue:02x}")),
                    audio,
                    ports,
                }
            })
            .collect();
        let has_pinned_rules = patchbay.connections.iter().any(|rule| rule.pinned);
        let links = graph
            .links
            .values()
            .map(|link| {
                let mutable = driver.is_link_mutable(link.id);
                let patchbay_pinned = mutable
                    && has_pinned_rules
                    && graph
                        .port_key(link.output_port)
                        .zip(graph.port_key(link.input_port))
                        .is_some_and(|(output, input)| {
                            patchbay.is_connection_pinned(&output, &input)
                        });
                UiLink {
                    id: link.id.0.to_string(),
                    output_port: link.output_port.0.to_string(),
                    input_port: link.input_port.0.to_string(),
                    mutable,
                    patchbay_pinned,
                }
            })
            .collect();
        let effect_descriptors = driver
            .effect_descriptors()
            .into_iter()
            .map(|descriptor| UiEffectDescriptor {
                id: descriptor.id,
                name: descriptor.name,
                vendor: descriptor.vendor,
                version: descriptor.version,
                parameters: descriptor
                    .parameters
                    .into_iter()
                    .map(|parameter| UiEffectParameter {
                        id: parameter.id,
                        name: parameter.name,
                        minimum: parameter.minimum,
                        maximum: parameter.maximum,
                        default: parameter.default,
                        unit: parameter.unit,
                    })
                    .collect(),
            })
            .collect();
        let effect_instances = driver
            .effect_instances()
            .into_iter()
            .map(|instance| UiEffectInstance {
                instance_id: instance.config.instance_id,
                effect_id: instance.config.effect_id,
                node_id: instance.node_id.0.to_string(),
                enabled: instance.config.enabled,
                parameters: instance.config.parameters,
                lifecycle: format!("{:?}", instance.lifecycle),
                health: format!("{:?}", instance.health),
                error: instance.error,
                diagnostics: instance.diagnostics,
            })
            .collect();
        let patchbay_rules = patchbay
            .connections
            .iter()
            .enumerate()
            .map(|(index, rule)| {
                let reconcile_rule = reconcile_report
                    .rules
                    .iter()
                    .find(|candidate| candidate.rule_index == index);
                let (status, status_key) = reconcile_rule
                    .map(|candidate| {
                        let key = match candidate.status {
                            ReconcileStatus::Satisfied => "satisfied",
                            ReconcileStatus::WaitingForEndpoint => "waiting_for_endpoint",
                            ReconcileStatus::Ambiguous => "ambiguous",
                            ReconcileStatus::Retrying => "retrying",
                            ReconcileStatus::Failed => "failed",
                        };
                        (candidate.status.label().to_owned(), key.to_owned())
                    })
                    .unwrap_or_else(|| ("Saved".to_owned(), "saved".to_owned()));
                let detail = reconcile_rule
                    .map(|candidate| candidate.detail.clone())
                    .unwrap_or_default();
                UiPatchbayRule {
                    index,
                    output_node: rule.output_node.clone(),
                    output_port: rule.output_name.clone(),
                    input_node: rule.input_node.clone(),
                    input_port: rule.input_name.clone(),
                    pinned: rule.pinned,
                    status,
                    status_key,
                    detail,
                }
            })
            .collect();
        let recorders = self
            .recorder_ids
            .iter()
            .filter_map(|&id| {
                // A new take can republish a different node for the same recorder.
                // Only recorder_status reads the writer's live counters.
                let node_id = driver.recorder_instance(id).ok()?.node_id;
                driver.recorder_status(id).ok().map(|status| UiRecorder {
                    id: id.to_string(),
                    node_id: node_id.0.to_string(),
                    state: format!("{:?}", status.state),
                    writer_state: format!("{:?}", status.writer_state),
                    elapsed_frames: status.elapsed_frames,
                    sample_rate: status.sample_rate,
                    channels: status.channels,
                    dropped_frames: status.dropped_frames,
                    frames_written: status.frames_written,
                    file_bytes: status.file_bytes,
                    temporary_path: status
                        .temporary_path
                        .map(|path| path.to_string_lossy().into_owned()),
                    final_path: status
                        .final_path
                        .map(|path| path.to_string_lossy().into_owned()),
                    error: status.error,
                })
            })
            .collect();
        let video_filters = driver
            .video_filters()
            .into_iter()
            .map(|filter| {
                let info = driver.video_node_info(filter.node_id);
                let state = info
                    .as_ref()
                    .map(|info| info.state)
                    .unwrap_or(VideoNodeState::Idle);
                let counters = info.as_ref().and_then(|info| info.counters.as_ref());
                let summary = info.as_ref().map(|_info| {
                    let format = counters
                        .map(|counters| {
                            if counters.width > 0 && counters.height > 0 {
                                format!(
                                    "{}x{} · {} frames · {}",
                                    counters.width,
                                    counters.height,
                                    counters.frames_processed,
                                    counters.format
                                )
                            } else {
                                format!("{} frames", counters.frames_processed)
                            }
                        })
                        .unwrap_or_else(|| state.as_str().to_owned());
                    format!("{} · {}", state.as_str(), format)
                });
                UiVideoFilter {
                    instance_id: filter.instance_id,
                    node_id: filter.node_id.0.to_string(),
                    filter_id: filter.filter_id,
                    enabled: state != VideoNodeState::Bypassed,
                    state: state.as_str().to_owned(),
                    preview_state: info
                        .as_ref()
                        .map(|info| format!("{:?}", info.preview_state))
                        .unwrap_or_else(|| "Idle".to_owned()),
                    summary,
                }
            })
            .collect();
        let screen_cast_status = driver.screen_cast_status();
        let screen_cast = UiScreenCastStatus {
            state: format!("{:?}", screen_cast_status.state),
            node_id: driver.screen_cast_node().map(|node| node.0.to_string()),
            source: screen_cast_status
                .source
                .map(|source| source.as_str().to_owned()),
            error: screen_cast_status.error,
        };
        let virtual_display_status = driver.virtual_display_status();
        let virtual_display = UiVirtualDisplayStatus {
            supported: virtual_display_status.supported,
            active: virtual_display_status.active,
            error: virtual_display_status.error,
        };

        let settings = ui_settings(config);
        let recovered_recordings = self
            .recovered_recordings()
            .unwrap_or_default()
            .into_iter()
            .map(|recording| UiRecoveredRecording {
                path: recording.path.to_string_lossy().into_owned(),
                sample_rate: recording.header.sample_rate,
                channels: recording.header.channels,
                frames: recording.header.frames,
                file_bytes: recording.header.file_bytes,
                modified_unix_ms: recording
                    .modified
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_millis() as u64),
            })
            .collect();

        let relay = ui_relay_status(self);
        UiSnapshot {
            protocol_version: UI_PROTOCOL_VERSION,
            backend: self.backend.backend_name().to_owned(),
            capabilities: UiCapabilities {
                topology: capabilities.topology,
                connect: capabilities.connect,
                disconnect: capabilities.disconnect,
                volume: capabilities.volume,
                mute: capabilities.mute,
                meters: capabilities.meters,
                effects: capabilities.effects,
                relay: capabilities.relay,
                recorders: capabilities.recorders,
                video: capabilities.video,
            },
            nodes,
            links,
            effect_descriptors,
            effect_instances,
            recorders,
            patchbay_activated,
            patchbay_path: patchbay_path.map(|path| path.to_string_lossy().into_owned()),
            patchbay_active_profile: config.active_patchbay_profile.clone(),
            patchbay_profiles: {
                let mut profiles: Vec<_> = config.patchbay_profiles.keys().cloned().collect();
                profiles.sort();
                if !profiles
                    .iter()
                    .any(|name| name == &config.active_patchbay_profile)
                {
                    profiles.insert(0, config.active_patchbay_profile.clone());
                }
                profiles
            },
            patchbay_recent_paths: config
                .recent_patchbay_paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
            patchbay_reconcile: UiPatchbayReconcile {
                connected: reconcile_report.connected,
                already_present: reconcile_report.already_present,
                disconnected: reconcile_report.disconnected,
                warnings: reconcile_report.warnings.clone(),
            },
            patchbay_rules,
            video_filters,
            screen_cast,
            virtual_display,
            settings,
            recovered_recordings,
            relay,
        }
    }
}
