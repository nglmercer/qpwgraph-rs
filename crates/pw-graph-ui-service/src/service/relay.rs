//! Route preferences, enrollment and connection identity.

use crate::service::ServiceState;
use pw_graph_backend::{RelayHostRequest, RelayReceiveSink, RelaySendSource, RelaySessionId};
use pw_graph_config::{AppConfig, RelayMode as ConfigRelayMode};
use pw_graph_utils::hex::{hex_decode, hex_encode};
use std::net::{SocketAddr, ToSocketAddrs};
use std::time::Instant;

mod connections;
pub(super) mod direction;
pub(super) mod events;
pub(super) mod snapshot;

pub(super) fn require_relay(state: &ServiceState) -> Result<(), String> {
    if state.backend.driver().relay_available() {
        Ok(())
    } else {
        Err("audio relay is not available for this backend".into())
    }
}

fn relay_codec(value: &str) -> pw_graph_backend::RelayCodecKind {
    if value.eq_ignore_ascii_case("pcm") {
        pw_graph_backend::RelayCodecKind::Pcm
    } else {
        pw_graph_backend::RelayCodecKind::Opus
    }
}

fn relay_transport(value: &str) -> pw_graph_backend::RelayTransportPreference {
    use std::str::FromStr;
    pw_graph_backend::RelayTransportPreference::from_str(value).unwrap_or_default()
}

fn backend_relay_mode(mode: pw_graph_config::RelayMode) -> pw_graph_backend::RelayMode {
    match mode {
        pw_graph_config::RelayMode::Emitter => pw_graph_backend::RelayMode::Emitter,
        pw_graph_config::RelayMode::Receiver => pw_graph_backend::RelayMode::Receiver,
    }
}

pub(super) fn relay_send_source(selector: &str) -> RelaySendSource {
    match selector {
        "default-input" | "" => RelaySendSource::DefaultInput,
        "default-output-monitor" => RelaySendSource::DefaultOutputMonitor,
        "manual" => RelaySendSource::ManualGraph,
        selector => selector
            .strip_prefix("input:")
            .map(|id| RelaySendSource::InputDevice(id.to_owned()))
            .or_else(|| {
                selector
                    .strip_prefix("monitor:")
                    .map(|id| RelaySendSource::OutputMonitor(id.to_owned()))
            })
            .or_else(|| {
                selector
                    .strip_prefix("application:")
                    .map(|id| RelaySendSource::Application(id.to_owned()))
            })
            .unwrap_or_else(|| RelaySendSource::InputDevice(selector.to_owned())),
    }
}

pub(super) fn relay_receive_sink(selector: &str) -> RelayReceiveSink {
    match selector {
        "default-output" | "" => RelayReceiveSink::DefaultOutput,
        "virtual-microphone" => RelayReceiveSink::VirtualMicrophone,
        "manual" => RelayReceiveSink::ManualGraph,
        selector => RelayReceiveSink::OutputDevice(
            selector
                .strip_prefix("output:")
                .unwrap_or(selector)
                .to_owned(),
        ),
    }
}

pub(super) fn apply_relay_preferences(state: &mut ServiceState) -> Result<(), String> {
    require_relay(state)?;
    state
        .backend
        .driver_mut()
        .relay_set_send_source(relay_send_source(&state.config.relay_send_source))
        .map_err(|error| error.to_string())?;
    state
        .backend
        .driver_mut()
        .relay_set_receive_sink(relay_receive_sink(&state.config.relay_receive_sink))
        .map_err(|error| error.to_string())?;
    state
        .backend
        .driver_mut()
        .relay_set_playback_enabled(state.config.relay_playback_enabled)
        .map_err(|error| error.to_string())?;
    state
        .backend
        .driver_mut()
        .relay_set_playback_gain(state.config.relay_playback_gain)
        .map_err(|error| error.to_string())?;
    state
        .backend
        .driver_mut()
        .relay_set_playback_mute(state.config.relay_playback_muted)
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn configured_trusted_peers(config: &AppConfig) -> Vec<pw_graph_backend::RelayTrustedPeer> {
    config
        .relay_trusted_peers
        .iter()
        .filter_map(|stored| {
            let peer_id = stored.peer_id.trim();
            if peer_id.is_empty() {
                return None;
            }
            let secret = hex_decode(stored.secret.trim()).ok()?.try_into().ok()?;
            Some(pw_graph_backend::RelayTrustedPeer {
                peer_id: peer_id.to_owned(),
                secret,
            })
        })
        .collect()
}

fn trusted_secret_for(config: &AppConfig, peer_id: &str) -> Option<[u8; 32]> {
    config
        .relay_trusted_peers
        .iter()
        .find(|stored| stored.peer_id == peer_id)
        .and_then(|stored| hex_decode(stored.secret.trim()).ok()?.try_into().ok())
}

fn ensure_relay_identity(state: &mut ServiceState) -> Result<String, String> {
    if state.config.relay_device_id.trim().is_empty() {
        state.config.relay_device_id = pw_graph_backend::relay_generate_device_id();
        state.save_config()?;
    }
    let device_id = state.config.relay_device_id.clone();
    let peers = configured_trusted_peers(&state.config);
    let transport = relay_transport(&state.config.relay_transport);
    state
        .backend
        .driver_mut()
        .relay_configure_identity(device_id.clone(), peers, transport)
        .map_err(|error| error.to_string())?;
    Ok(device_id)
}

fn preferred_mode_for_peer(config: &AppConfig, peer_id: &str) -> ConfigRelayMode {
    config
        .relay_trusted_peers
        .iter()
        .find(|stored| stored.peer_id == peer_id)
        .and_then(|stored| stored.preferred_mode)
        .unwrap_or(config.relay_mode)
}

fn remember_preferred_mode(state: &mut ServiceState, peer_id: &str, mode: ConfigRelayMode) {
    let Some(stored) = state
        .config
        .relay_trusted_peers
        .iter_mut()
        .find(|stored| stored.peer_id == peer_id)
    else {
        return;
    };
    if stored.preferred_mode != Some(mode) {
        stored.preferred_mode = Some(mode);
        if let Err(error) = state.save_config() {
            eprintln!("{error}");
        }
    }
}

pub(super) fn start_relay_host_with_config(state: &mut ServiceState) -> Result<(), String> {
    let device_id = ensure_relay_identity(state)?;
    let request = RelayHostRequest {
        device_id,
        trusted_peers: configured_trusted_peers(&state.config),
        trust_new_peers: true,
        device_name: state.config.relay_device_name.clone(),
        pin: state.config.relay_host_pin.clone(),
        port: state.config.relay_host_port,
        codec: relay_codec(&state.config.relay_codec),
        frame_ms: state.config.relay_frame_ms,
        transport: relay_transport(&state.config.relay_transport),
        mode: backend_relay_mode(state.config.relay_mode),
        mode_generation: state.config.relay_mode_generation,
    };
    state
        .backend
        .driver_mut()
        .relay_start_host(request)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn remember_trusted_peer(
    state: &mut ServiceState,
    peer_id: &str,
    name: &str,
    address: &str,
    secret: [u8; 32],
) -> bool {
    let peer_id = peer_id.trim();
    if peer_id.is_empty() {
        return false;
    }
    let encoded = hex_encode(&secret);
    if let Some(stored) = state
        .config
        .relay_trusted_peers
        .iter_mut()
        .find(|stored| stored.peer_id == peer_id)
    {
        let mut changed = false;
        if stored.secret != encoded {
            stored.secret = encoded;
            changed = true;
        }
        if stored.name != name {
            stored.name = name.to_owned();
            changed = true;
        }
        if stored.address != address {
            stored.address = address.to_owned();
            changed = true;
        }
        return changed;
    }
    state
        .config
        .relay_trusted_peers
        .push(pw_graph_config::PersistedRelayPeer {
            peer_id: peer_id.to_owned(),
            secret: encoded,
            name: name.to_owned(),
            address: address.to_owned(),
            preferred_mode: None,
        });
    true
}

pub(super) fn accept_relay_enrollment_transaction(
    state: &mut ServiceState,
    transaction_id: u64,
) -> Result<(), String> {
    let Some(pending) = state.relay.pending_enrollment.clone() else {
        return Err("relay enrollment transaction is not pending".into());
    };
    if pending.transaction_id != transaction_id.to_string() {
        return Err("relay enrollment transaction does not match the pending request".into());
    }
    let secret = state
        .backend
        .driver()
        .relay_trusted_enrollment_secret(transaction_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "relay enrollment secret is no longer available".to_owned())?;
    let before = state.config.clone();
    remember_trusted_peer(
        state,
        &pending.peer_id,
        &pending.peer_name,
        &pending.peer_address,
        secret,
    );
    state.save_config()?;
    match state
        .backend
        .driver_mut()
        .relay_accept_trusted_enrollment(transaction_id)
    {
        Ok(()) => {
            state.relay.pending_enrollment = None;
            Ok(())
        }
        Err(error) => {
            state.config = before;
            if let Err(save_error) = state.save_config() {
                eprintln!("{save_error}");
            }
            let _ = state.backend.driver_mut().relay_reject_trusted_enrollment(
                transaction_id,
                "trusted credential could not be accepted after persistence rollback",
            );
            Err(error.to_string())
        }
    }
}

pub(super) fn parse_relay_target(
    raw_target: &str,
) -> Result<(SocketAddr, String, Option<String>), String> {
    let raw_target = raw_target.trim();
    if raw_target.is_empty() {
        return Err("relay target is required".into());
    }
    let (target_text, qr_pin) = match pw_graph_backend::relay_parse_qr_payload(raw_target) {
        Some(payload) => (payload.target, payload.pin),
        None => (raw_target.to_owned(), None),
    };
    let target = target_text
        .to_socket_addrs()
        .ok()
        .and_then(|mut addrs| addrs.next())
        .ok_or_else(|| format!("invalid relay target '{target_text}'"))?;
    Ok((target, target_text, qr_pin))
}

pub(super) fn connect(
    state: &mut ServiceState,
    target: &str,
    pin: &str,
    requested_mode: Option<String>,
) -> Result<(), String> {
    require_relay(state)?;
    let (target, target_text, qr_pin) = parse_relay_target(target)?;
    let requested_mode = requested_mode
        .as_deref()
        .map(|mode| {
            ConfigRelayMode::parse(mode).ok_or_else(|| format!("invalid relay mode '{mode}'"))
        })
        .transpose()?;
    state.config.relay_client_target = target_text.clone();
    if let Some(qr_pin) = qr_pin {
        state.config.relay_client_pin = qr_pin;
    } else if !pin.trim().is_empty() {
        state.config.relay_client_pin = pin.trim().to_owned();
    }
    state.save_config()?;
    if let Some(mode) = requested_mode {
        if mode != state.config.relay_mode && !direction::begin_relay_mode_switch(state, mode)? {
            return Ok(());
        }
    }
    let pin = state.config.relay_client_pin.clone();
    connections::connect_relay_endpoint(state, target, target_text, Some(pin))
}

pub(super) fn cancel_connect(state: &mut ServiceState) -> Result<(), String> {
    if let Some(attempt) = state.relay.connecting.take() {
        state.relay.manual_disconnects.insert(attempt.session);
        let _ = state
            .backend
            .driver_mut()
            .relay_disconnect(RelaySessionId(attempt.session));
        if let Some(peer_id) = attempt.peer_id {
            connections::note_trusted_candidate_failure(state, &peer_id, &attempt.target);
        }
    }
    if let Some(pending) = state.relay.reconnect_pending.take() {
        connections::note_trusted_candidate_failure(state, &pending.peer_id, &pending.peer_addr);
    }
    state.relay.trusted_auto_attempt_at = Some(Instant::now());
    Ok(())
}

pub(super) fn remove_trusted_peer(state: &mut ServiceState, peer_id: &str) -> Result<(), String> {
    state
        .backend
        .driver_mut()
        .relay_remove_trusted_peer(peer_id)
        .map_err(|error| error.to_string())?;
    let before = state.config.clone();
    state
        .config
        .relay_trusted_peers
        .retain(|peer| peer.peer_id != peer_id);
    if let Err(error) = state.save_config() {
        state.config = before;
        return Err(error);
    }
    ensure_relay_identity(state)?;
    Ok(())
}
