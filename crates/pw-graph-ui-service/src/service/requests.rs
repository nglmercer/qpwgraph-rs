use crate::service::diagnostics::{
    effect_diagnostics_response, node_diagnostics_response, patchbay_diagnostics_response,
};
use crate::service::relay::direction::begin_relay_mode_switch;
use crate::service::relay::{
    accept_relay_enrollment_transaction, apply_relay_preferences, require_relay,
    start_relay_host_with_config,
};
use crate::service::settings::{save_settings, set_node_appearance};
use crate::service::ServiceState;
use crate::service::{patchbay, relay, video};
use pw_graph_backend::{
    EffectCreateRequest, EffectTarget, EffectTicket, RecorderCreateRequest, RecorderId,
    RelaySessionId,
};
use pw_graph_config::RelayMode as ConfigRelayMode;
use pw_graph_core::{LinkId, NodeId, PortId};
use pw_graph_effects::ChannelPolicy;
use pw_graph_ui_protocol::UiRequest;
use std::time::Instant;

#[derive(Debug)]
pub(super) enum Reply {
    Snapshot,
    PendingEffect(EffectTicket),
    Diagnostics(String),
    Preview {
        image: Option<String>,
        status: String,
    },
}

pub(super) fn process_request(
    request: UiRequest,
    state: &mut ServiceState,
) -> Result<Reply, String> {
    match request {
        UiRequest::GetSnapshot { .. } => Ok(()),
        UiRequest::GetVideoPreview { target, .. } => {
            let (image, status) = video::preview_response(state.backend.driver(), &target)?;
            return Ok(Reply::Preview { image, status });
        }
        UiRequest::GetNodeDiagnostics { node, .. } => {
            return node_diagnostics_response(state, parse_node(&node)?).map(Reply::Diagnostics)
        }
        UiRequest::GetEffectDiagnostics { instance_id, .. } => {
            return effect_diagnostics_response(state, &instance_id).map(Reply::Diagnostics)
        }
        UiRequest::GetPatchbayDiagnostics { .. } => {
            return patchbay_diagnostics_response(state).map(Reply::Diagnostics)
        }
        UiRequest::Connect {
            output_port,
            input_port,
            patchbay_pinned,
            ..
        } => {
            let output = parse_port(&output_port)?;
            let input = parse_port(&input_port)?;

            state
                .backend
                .driver_mut()
                .connect(output, input)
                .map_err(|error| error.to_string())?;
            state.patchbay.add_graph_connection(
                state.backend.driver().graph(),
                output,
                input,
                patchbay_pinned.unwrap_or(false),
            );
            state.save_patchbay();
            state.reconciler.schedule_now(Instant::now());
            Ok(())
        }
        UiRequest::Disconnect { link, .. } => {
            let link = parse_link(&link)?;

            let graph = state.backend.driver().graph();
            let stable_pair = graph.link(link).and_then(|existing| {
                graph
                    .port_key(existing.output_port)
                    .zip(graph.port_key(existing.input_port))
            });
            state
                .backend
                .driver_mut()
                .disconnect(link)
                .map(|_| {
                    if let Some((output, input)) = stable_pair {
                        state.patchbay.remove_stable_connection(&output, &input);
                        state.save_patchbay();
                    }
                })
                .map_err(|error| error.to_string())
        }
        UiRequest::MoveNode { node, x, y, .. } => {
            let node = parse_node(&node)?;
            state
                .backend
                .driver_mut()
                .set_node_position(node, [x, y])
                .map_err(|error| error.to_string())
        }
        UiRequest::SetVolume { node, value, .. } => {
            let node = parse_node(&node)?;
            state
                .backend
                .driver_mut()
                .set_node_volume(node, value)
                .map_err(|error| error.to_string())
        }
        UiRequest::SetMuted { node, muted, .. } => {
            let node = parse_node(&node)?;
            state
                .backend
                .driver_mut()
                .set_node_mute(node, muted)
                .map_err(|error| error.to_string())
        }

        UiRequest::CreateEffect {
            effect_id, x, y, ..
        } => return begin_effect(state, effect_id, x, y).map(Reply::PendingEffect),
        UiRequest::SetEffectEnabled {
            instance_id,
            enabled,
            ..
        } => state
            .backend
            .driver_mut()
            .set_effect_enabled(&instance_id, enabled)
            .map_err(|error| error.to_string()),
        UiRequest::SetEffectParameter {
            instance_id,
            parameter,
            value,
            ..
        } => state
            .backend
            .driver_mut()
            .set_effect_parameter(&instance_id, &parameter, value)
            .map_err(|error| error.to_string()),
        UiRequest::RemoveEffect { instance_id, .. } => state
            .backend
            .driver_mut()
            .remove_effect(&instance_id)
            .map_err(|error| error.to_string()),
        UiRequest::CreateRecorder { x, y, .. } => {
            let instance = state
                .backend
                .driver_mut()
                .create_recorder(RecorderCreateRequest {
                    position: [x.unwrap_or(260.0), y.unwrap_or(180.0)],
                    ..RecorderCreateRequest::default()
                })
                .map_err(|error| error.to_string())?;
            state.recorder_ids.insert(instance.id);
            Ok(())
        }
        UiRequest::RemoveRecorder { recorder, .. } => {
            let recorder = parse_recorder(&recorder)?;

            state
                .backend
                .driver_mut()
                .remove_recorder(recorder)
                .map_err(|error| error.to_string())?;
            state.recorder_ids.remove(&recorder);
            Ok(())
        }
        UiRequest::StartRecording { recorder, .. } => {
            let recorder = parse_recorder(&recorder)?;
            state
                .backend
                .driver_mut()
                .start_recording(recorder)
                .map_err(|error| error.to_string())
        }
        UiRequest::StopRecording { recorder, .. } => {
            let recorder = parse_recorder(&recorder)?;
            state
                .backend
                .driver_mut()
                .stop_recording(recorder)
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        UiRequest::DiscardRecording { recorder, .. } => {
            let recorder = parse_recorder(&recorder)?;
            state
                .backend
                .driver_mut()
                .discard_recording(recorder)
                .map_err(|error| error.to_string())
        }
        UiRequest::SaveRecording { recorder, path, .. } => {
            let recorder = parse_recorder(&recorder)?;
            let path = match path {
                Some(path) => std::path::PathBuf::from(path),
                None => recording_destination(&state.config)?,
            };
            state
                .backend
                .driver_mut()
                .save_recording(recorder, &path)
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        UiRequest::SavePatchbay { path, .. } => patchbay::save_file(state, path),
        UiRequest::LoadPatchbay { path, .. } => patchbay::load_file(state, path),
        UiRequest::SetPatchbayDirectory { path, .. } => {
            if path.trim().is_empty() {
                return Err("patchbay directory is empty".to_owned());
            }
            state.config.patchbay_dir = Some(std::path::PathBuf::from(path));
            state.save_config()?;
            Ok(())
        }
        UiRequest::SnapshotPatchbay { pinned, .. } => {
            let pinned = pinned.unwrap_or(false);

            state
                .patchbay
                .snapshot_driver(state.backend.driver(), pinned);
            state.save_patchbay();
            state.reconciler.schedule_now(Instant::now());
            Ok(())
        }
        UiRequest::SetPatchbayActivated { activated, .. } => {
            state.patchbay_activated = activated;
            if activated {
                state.reconciler.schedule_now(Instant::now());
            }
            Ok(())
        }
        UiRequest::SetPatchbayRulePinned { index, pinned, .. } => {
            let Some(rule) = state.patchbay.connections.get_mut(index) else {
                return Err("status.rule_not_found".to_owned());
            };
            rule.pinned = pinned;
            state.save_patchbay();
            state.reconciler.schedule_now(Instant::now());
            Ok(())
        }
        UiRequest::AddPatchbayRule {
            output_node,
            output_port,
            input_node,
            input_port,
            ..
        } => patchbay::edit_rule(
            state,
            None,
            &output_node,
            &output_port,
            &input_node,
            &input_port,
        ),
        UiRequest::SetPatchbayRule {
            index,
            output_node,
            output_port,
            input_node,
            input_port,
            ..
        } => patchbay::edit_rule(
            state,
            Some(index),
            &output_node,
            &output_port,
            &input_node,
            &input_port,
        ),
        UiRequest::RemovePatchbayRule { index, .. } => {
            if index >= state.patchbay.connections.len() {
                return Err("status.rule_not_found".to_owned());
            }
            state.patchbay.connections.remove(index);
            state.save_patchbay();
            Ok(())
        }
        UiRequest::SavePatchbayProfile { name, .. } => patchbay::save_profile(state, &name),
        UiRequest::LoadPatchbayProfile { name, .. } => patchbay::load_profile(state, &name),
        UiRequest::SaveRecoveredRecording { index, path, .. } => {
            let recording = recovered_recording_at(state, index)?;
            pw_graph_backend::router::copy_recording(&recording.path, std::path::Path::new(&path))
                .map_err(|error| error.to_string())?;
            Ok(())
        }
        UiRequest::DiscardRecoveredRecording { index, .. } => {
            let recording = recovered_recording_at(state, index)?;
            std::fs::remove_file(&recording.path).map_err(|error| error.to_string())
        }

        UiRequest::SaveConfig { settings, .. } => save_settings(state, *settings),
        UiRequest::SetNodeAppearance {
            node,
            custom_name,
            color,
            collapsed,
            ..
        } => set_node_appearance(state, &node, &custom_name, &color, collapsed),
        UiRequest::CreateVideoFilter {
            filter_id,
            crop,
            scale,
            x,
            y,
            ..
        } => video::create_filter(state, filter_id, crop, scale, x, y),
        UiRequest::RemoveVideoFilter { instance_id, .. } => state
            .backend
            .driver_mut()
            .remove_video_filter(&instance_id)
            .map_err(|error| error.to_string()),
        UiRequest::SetVideoFilterEnabled {
            instance_id,
            enabled,
            ..
        } => state
            .backend
            .driver_mut()
            .set_video_filter_enabled(&instance_id, enabled)
            .map_err(|error| error.to_string()),
        UiRequest::StartScreenCast { source, .. } => video::start_capture(state, &source),
        UiRequest::StopScreenCast { .. } => state
            .backend
            .driver_mut()
            .stop_screen_cast()
            .map_err(|error| error.to_string()),
        UiRequest::CreateVirtualDisplay {
            width,
            height,
            refresh_hz,
            ..
        } => video::create_display(state, width, height, refresh_hz),
        UiRequest::StopVirtualDisplay { .. } => state
            .backend
            .driver_mut()
            .stop_virtual_display()
            .map_err(|error| error.to_string()),
        UiRequest::StartRelayHost {
            device_name,
            pin,
            port,
            codec,
            frame_ms,
            transport,
            auto_connect_trusted,
            ..
        } => {
            require_relay(state)?;
            state.config.relay_device_name = device_name.trim().to_owned();
            state.config.relay_host_pin = if pin.trim().is_empty() {
                pw_graph_backend::relay_generate_pin()
            } else {
                pin.trim().to_owned()
            };
            state.config.relay_host_port = port;
            state.config.relay_codec = codec;
            state.config.relay_frame_ms = pw_graph_backend::relay_normalize_frame_ms(frame_ms);
            state.config.relay_transport = transport;
            state.config.relay_auto_connect_trusted = auto_connect_trusted;
            state.save_config()?;
            if state.config.relay_mode != ConfigRelayMode::Receiver
                && !begin_relay_mode_switch(state, ConfigRelayMode::Receiver)?
            {
                return Ok(Reply::Snapshot);
            }
            start_relay_host_with_config(state)
        }
        UiRequest::StopRelayHost { .. } => state
            .backend
            .driver_mut()
            .relay_stop_host()
            .map_err(|error| error.to_string()),
        UiRequest::ConnectRelay {
            target,
            pin,
            mode: requested_mode,
            ..
        } => relay::connect(state, &target, &pin, requested_mode),
        UiRequest::CancelRelayConnect { .. } => relay::cancel_connect(state),
        UiRequest::DisconnectRelay { session, .. } => {
            let session = session
                .parse::<u64>()
                .map(RelaySessionId)
                .map_err(|_| format!("invalid relay session id: {session}"))?;

            state.relay.manual_disconnects.insert(session.0);
            state
                .backend
                .driver_mut()
                .relay_disconnect(session)
                .map_err(|error| error.to_string())
        }
        UiRequest::StartRelayDiscovery { .. } => {
            state
                .backend
                .driver_mut()
                .relay_discovery_start()
                .map_err(|error| error.to_string())?;
            state.relay.discovery_active = true;
            Ok(())
        }
        UiRequest::StopRelayDiscovery { .. } => {
            state.backend.driver_mut().relay_discovery_stop();
            state.relay.discovery_active = false;
            Ok(())
        }
        UiRequest::AcceptRelayEnrollment { transaction_id, .. } => {
            let transaction_id = transaction_id
                .parse::<u64>()
                .map_err(|_| format!("invalid relay enrollment transaction: {transaction_id}"))?;

            accept_relay_enrollment_transaction(state, transaction_id)
        }
        UiRequest::RejectRelayEnrollment { transaction_id, .. } => {
            let transaction_id = transaction_id
                .parse::<u64>()
                .map_err(|_| format!("invalid relay enrollment transaction: {transaction_id}"))?;

            state
                .backend
                .driver_mut()
                .relay_reject_trusted_enrollment(transaction_id, "rejected by the local user")
                .map_err(|error| error.to_string())?;
            state.relay.pending_enrollment = None;
            Ok(())
        }
        UiRequest::RemoveRelayTrustedPeer { peer_id, .. } => {
            relay::remove_trusted_peer(state, &peer_id)
        }
        UiRequest::SetRelaySendSource { source, .. } => {
            require_relay(state)?;
            let source = source.trim().to_owned();
            if source.is_empty() {
                return Err("relay send source is required".into());
            }
            state.config.relay_send_source = source;
            state.save_config()?;
            apply_relay_preferences(state)
        }
        UiRequest::SetRelayReceiveSink { sink, .. } => {
            require_relay(state)?;
            let sink = sink.trim().to_owned();
            if sink.is_empty() {
                return Err("relay receive sink is required".into());
            }
            state.config.relay_receive_sink = sink;
            state.save_config()?;
            apply_relay_preferences(state)
        }
        UiRequest::SetRelayPlaybackEnabled { enabled, .. } => {
            require_relay(state)?;
            state.config.relay_playback_enabled = enabled;
            state.save_config()?;
            state
                .backend
                .driver_mut()
                .relay_set_playback_enabled(enabled)
                .map_err(|error| error.to_string())
        }
        UiRequest::SetRelayPlaybackGain { gain, .. } => {
            if !gain.is_finite() {
                return Err("relay playback gain must be finite".into());
            }
            let gain = gain.clamp(0.0, 2.0);

            require_relay(state)?;
            state.config.relay_playback_gain = gain;
            state.save_config()?;
            state
                .backend
                .driver_mut()
                .relay_set_playback_gain(gain)
                .map_err(|error| error.to_string())
        }
        UiRequest::SetRelayPlaybackMuted { muted, .. } => {
            require_relay(state)?;
            state.config.relay_playback_muted = muted;
            state.save_config()?;
            state
                .backend
                .driver_mut()
                .relay_set_playback_mute(muted)
                .map_err(|error| error.to_string())
        }
    }?;
    Ok(Reply::Snapshot)
}

fn begin_effect(
    state: &mut ServiceState,
    effect_id: String,
    x: Option<f32>,
    y: Option<f32>,
) -> Result<EffectTicket, String> {
    let driver = state.backend.driver_mut();
    let descriptor = driver
        .effect_descriptors()
        .into_iter()
        .find(|descriptor| descriptor.id == effect_id)
        .ok_or_else(|| format!("unknown effect {effect_id}"))?;
    let parameters = pw_graph_app_core::effects::default_parameters(&descriptor);
    let instances = driver.effect_instances();
    let instance_id = state
        .effect_sequence
        .audio(&effect_id, &instances, &state.config)
        .map_err(|error| error.to_string())?;
    driver
        .begin_create_effect(EffectCreateRequest {
            instance_id,
            effect_id,
            module_path: None,
            enabled: true,
            parameters,
            channel_policy: ChannelPolicy::Auto,
            target: EffectTarget::Standalone {
                position: [
                    x.unwrap_or(160.0 + instances.len() as f32 * 48.0),
                    y.unwrap_or(120.0),
                ],
            },
        })
        .map_err(|error| error.to_string())
}

fn recovered_recording_at(
    state: &ServiceState,
    index: usize,
) -> Result<pw_graph_backend::router::RecoveredRecording, String> {
    state
        .recovered_recordings()?
        .into_iter()
        .nth(index)
        .ok_or_else(|| format!("unknown recovered recording {index}"))
}

fn parse_recorder(value: &str) -> Result<RecorderId, String> {
    value
        .parse::<u64>()
        .map_err(|_| format!("invalid recorder id: {value}"))
}

pub(super) fn parse_node(value: &str) -> Result<NodeId, String> {
    value
        .parse::<u64>()
        .map(NodeId)
        .map_err(|_| format!("invalid node id: {value}"))
}

fn parse_port(value: &str) -> Result<PortId, String> {
    value
        .parse::<u64>()
        .map(PortId)
        .map_err(|_| format!("invalid port id: {value}"))
}

fn parse_link(value: &str) -> Result<LinkId, String> {
    value
        .parse::<u64>()
        .map(LinkId)
        .map_err(|_| format!("invalid link id: {value}"))
}

pub(super) fn recording_destination(
    config: &pw_graph_config::AppConfig,
) -> Result<std::path::PathBuf, String> {
    let directory = config
        .recording_dir
        .clone()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| pw_graph_config::config_dir("qpwgraph-rs").join("recordings"));
    let stem = pw_graph_backend::router::render_recording_filename(
        &config.recording_filename_template,
        std::time::SystemTime::now(),
    );
    pw_graph_backend::router::unique_recording_path(directory, &stem, "wav")
        .map_err(|error| error.to_string())
}
