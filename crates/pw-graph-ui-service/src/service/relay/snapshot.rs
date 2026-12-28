use crate::service::relay::relay_transport;
use crate::service::ServiceState;
use pw_graph_ui_protocol::{
    UiRelayConnectionAttempt, UiRelayDirectionSwitch, UiRelayEndpoint, UiRelayLocalLink,
    UiRelayPeer, UiRelayPlaybackStatus, UiRelayReconnectPending, UiRelaySession, UiRelayStatus,
    UiRelayTrustedPeer,
};
use std::collections::BTreeSet;
use std::time::Instant;

fn relay_host_link_addr(
    status: &pw_graph_backend::RelayEngineStatus,
    links: &[pw_graph_backend::RelayLocalLink],
    preference: pw_graph_backend::RelayTransportPreference,
) -> Option<std::net::Ipv4Addr> {
    status.host_addr.or_else(|| {
        let selected = pw_graph_backend::relay_select_links(links, preference);
        selected.first().map(|link| link.addr).or_else(|| {
            let fallback = pw_graph_backend::relay_select_links(
                links,
                pw_graph_backend::RelayTransportPreference::Auto,
            );
            fallback.first().map(|link| link.addr)
        })
    })
}

fn relay_qr_image_data_url(payload: &str) -> Option<String> {
    let scale = pw_graph_backend::relay_qr::module_scale_for(payload, 236)?;
    let bitmap = pw_graph_backend::relay_qr::render(
        payload,
        scale,
        pw_graph_backend::relay_qr::DEFAULT_QUIET_MODULES,
    )?;
    Some(format!(
        "data:image/bmp;base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bitmap.to_bmp())
    ))
}

fn ui_relay_endpoints(
    endpoints: Vec<pw_graph_backend::RelayEndpointInfo>,
    fallback_id: &str,
    fallback_name: &str,
    configured: &str,
) -> Vec<UiRelayEndpoint> {
    let mut options = endpoints
        .into_iter()
        .map(|endpoint| UiRelayEndpoint {
            id: endpoint.id,
            name: endpoint.name,
            description: endpoint.description,
        })
        .collect::<Vec<_>>();
    if options.is_empty() {
        options.push(UiRelayEndpoint {
            id: fallback_id.to_owned(),
            name: fallback_name.to_owned(),
            description: String::new(),
        });
    }
    if !configured.is_empty() && !options.iter().any(|endpoint| endpoint.id == configured) {
        options.push(UiRelayEndpoint {
            id: configured.to_owned(),
            name: format!("Unavailable: {configured}"),
            description: "Previously configured endpoint is not currently available".into(),
        });
    }
    options
}

fn ui_relay_playback_status(
    status: pw_graph_backend::RelayPlaybackStatus,
) -> UiRelayPlaybackStatus {
    UiRelayPlaybackStatus {
        state: match status.state {
            pw_graph_backend::RelayPlaybackState::Disabled => "disabled".into(),
            pw_graph_backend::RelayPlaybackState::WaitingForSink => "waitingForSink".into(),
            pw_graph_backend::RelayPlaybackState::Connected => "connected".into(),
            pw_graph_backend::RelayPlaybackState::Error(_) => "error".into(),
        },
        sink_name: status.sink_name,
        gain: status.gain,
        muted: status.muted,
        enabled: status.enabled,
        input_rms: status.meters.input_rms,
        input_peak: status.meters.input_peak,
        output_rms: status.meters.output_rms,
        output_peak: status.meters.output_peak,
        input_dbfs: status.meters.input_dbfs,
        output_dbfs: status.meters.output_dbfs,
        peak_dbfs: status.meters.peak_dbfs,
    }
}

pub(in crate::service) fn ui_relay_status(state: &ServiceState) -> UiRelayStatus {
    let driver = state.backend.driver();
    let config = &state.config;
    let discovery_active = state.relay.discovery_active;
    let pending_enrollment = state.relay.pending_enrollment.clone();
    let levels = &state.relay.levels;
    let connecting = state.relay.connecting.as_ref();
    let reconnect_pending = state.relay.reconnect_pending.as_ref();
    let direction_switch = state.relay.direction_switch.as_ref();
    let status = driver.relay_status();
    let peers = driver.relay_peers();
    let links = driver.relay_local_links();
    let mut playback = ui_relay_playback_status(driver.relay_playback_status());
    if !driver.relay_available() {
        playback.enabled = config.relay_playback_enabled;
        playback.gain = config.relay_playback_gain;
        playback.muted = config.relay_playback_muted;
    }
    let send_sources = ui_relay_endpoints(
        driver.relay_send_sources(),
        "default-input",
        "Default input",
        &config.relay_send_source,
    );
    let receive_sinks = ui_relay_endpoints(
        driver.relay_receive_sinks(),
        "default-output",
        "Default output",
        &config.relay_receive_sink,
    );
    let transport_preference = relay_transport(&config.relay_transport);
    let qr_payload = status.host_port.and_then(|port| {
        relay_host_link_addr(&status, &links, transport_preference).map(|addr| {
            pw_graph_backend::relay_build_qr_payload(addr, port, config.relay_host_pin.trim())
        })
    });
    let qr_image_data_url = qr_payload.as_deref().and_then(relay_qr_image_data_url);
    let connected_peer_ids: BTreeSet<&str> = status
        .sessions
        .iter()
        .map(|session| session.peer.id.as_str())
        .collect();
    let connected_addresses: BTreeSet<String> = status
        .sessions
        .iter()
        .map(|session| session.peer.addr.to_string())
        .collect();
    let trusted_ids: BTreeSet<&str> = config
        .relay_trusted_peers
        .iter()
        .map(|peer| peer.peer_id.as_str())
        .collect();
    UiRelayStatus {
        available: driver.relay_available(),
        devices_active: driver.relay_devices_active(),
        discovery_active,
        host_active: status.host_active,
        host_port: status.host_port,
        host_address: relay_host_link_addr(&status, &links, transport_preference)
            .map(|addr| addr.to_string()),
        device_name: config.relay_device_name.clone(),
        auto_connect_trusted: config.relay_auto_connect_trusted,
        client_target: config.relay_client_target.clone(),
        codec: config.relay_codec.clone(),
        frame_ms: config.relay_frame_ms,
        transport: config.relay_transport.clone(),
        mode: config.relay_mode.as_str().to_owned(),
        host_pin: config.relay_host_pin.clone(),
        qr_payload: qr_payload.clone(),
        qr_image_data_url,
        local_links: links
            .into_iter()
            .map(|link| UiRelayLocalLink {
                kind: format!("{:?}", link.kind).to_lowercase(),
                address: link.addr.to_string(),
                interface: link.name,
            })
            .collect(),
        peers: peers
            .into_iter()
            .map(|peer| UiRelayPeer {
                trusted: trusted_ids.contains(peer.id.as_str()),
                connected: connected_peer_ids.contains(peer.id.as_str())
                    || connected_addresses.contains(&peer.addr.to_string()),
                id: peer.id,
                name: peer.name,
                kind: format!("{:?}", peer.kind).to_lowercase(),
                address: peer.addr.to_string(),
            })
            .collect(),
        sessions: status
            .sessions
            .into_iter()
            .map(|session| UiRelaySession {
                level: levels.get(&session.id.0).copied().unwrap_or(0.0),
                id: session.id.0.to_string(),
                peer_id: session.peer.id,
                peer_name: session.peer.name,
                peer_kind: format!("{:?}", session.peer.kind).to_lowercase(),
                peer_address: session.peer.addr.to_string(),
                sending: session.sending,
                receiving: session.receiving,
                trusted: session.trusted,
                transport: session.transport,
                link: session.link,
                local_address: session.local_addr.map(|addr| addr.to_string()),
                remote_address: session.remote_addr.to_string(),
                control_state: session.control_state,
                audio_channel_state: session.audio_channel_state,
                mode: session.mode.map(|mode| mode.as_str().to_owned()),
            })
            .collect(),
        trusted_peers: config
            .relay_trusted_peers
            .iter()
            .map(|peer| UiRelayTrustedPeer {
                peer_id: peer.peer_id.clone(),
                name: peer.name.clone(),
                address: peer.address.clone(),
            })
            .collect(),
        pending_enrollment,
        send_source: config.relay_send_source.clone(),
        receive_sink: config.relay_receive_sink.clone(),
        send_sources,
        receive_sinks,
        playback,
        connecting: connecting.map(|attempt| UiRelayConnectionAttempt {
            target: attempt.target.clone(),
            session: attempt.session.to_string(),
            peer_id: attempt.peer_id.clone(),
            trusted: attempt.trusted,
        }),
        reconnect_pending: reconnect_pending.map(|pending| UiRelayReconnectPending {
            peer_id: pending.peer_id.clone(),
            peer_name: pending.peer_name.clone(),
            peer_address: pending.peer_addr.clone(),
            retry_in_ms: pending
                .next_retry
                .saturating_duration_since(Instant::now())
                .as_millis() as u64,
        }),
        direction_switch: direction_switch.map(|switch| UiRelayDirectionSwitch {
            from: switch.from.as_str().to_owned(),
            target: switch.target.as_str().to_owned(),
            generation: switch.generation,
            pending_sessions: switch
                .sessions
                .iter()
                .map(|session| session.to_string())
                .collect(),
            resolved_sessions: switch
                .resolved_sessions
                .iter()
                .map(|session| session.to_string())
                .collect(),
        }),
    }
}
