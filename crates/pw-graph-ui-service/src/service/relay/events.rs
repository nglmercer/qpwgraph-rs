use crate::service::relay::connections::{
    clear_trusted_candidate_refused, connect_trusted_peer, connection_refused,
    note_trusted_candidate_failure, note_trusted_candidate_refused, retry_pending_relay_reconnect,
    schedule_relay_reconnect,
};
use crate::service::relay::direction::{
    advance_relay_direction_switch, handle_relay_mode_resolved, poll_relay_direction_switch_timeout,
};
use crate::service::relay::{
    accept_relay_enrollment_transaction, remember_preferred_mode, remember_trusted_peer,
    trusted_secret_for,
};
use crate::service::{RelaySessionPeerState, ServiceState};
use pw_graph_config::RelayMode as ConfigRelayMode;
use pw_graph_ui_protocol::UiRelayEnrollment;
use std::time::{Duration, Instant};

pub(in crate::service) fn poll_relay_usb_hotplug(state: &mut ServiceState) {
    const POLL_INTERVAL: Duration = Duration::from_secs(1);
    if state
        .relay
        .usb_last_poll
        .is_some_and(|last| last.elapsed() < POLL_INTERVAL)
    {
        return;
    }
    state.relay.usb_last_poll = Some(Instant::now());
    let present = state.backend.driver().relay_usb_link_present();
    let appeared = present && !state.relay.usb_present;
    let disappeared = !present && state.relay.usb_present;
    state.relay.usb_present = present;
    if disappeared {
        state.backend.driver_mut().relay_discovery_usb_link_lost();
        state.relay.usb_auto_attempted = false;
    }
    if appeared {
        state.relay.usb_auto_attempted = false;
    }
    if appeared && !state.relay.usb_auto_attempted {
        state.relay.usb_auto_attempted = true;
        if !state.relay.discovery_active {
            match state.backend.driver_mut().relay_discovery_start() {
                Ok(()) => state.relay.discovery_active = true,
                Err(error) => eprintln!("relay USB discovery failed: {error}"),
            }
        }
    }
}

pub(in crate::service) fn relay_events_pending(state: &mut ServiceState) -> bool {
    let mut changed = false;
    let runtime_before = (
        state.relay.connecting.is_some(),
        state.relay.reconnect_pending.is_some(),
        state.relay.direction_switch.is_some(),
    );
    for event in state.backend.driver_mut().relay_events() {
        changed = true;
        match event {
            pw_graph_backend::RelayEvent::HostStarted { .. }
            | pw_graph_backend::RelayEvent::HostStopped
            | pw_graph_backend::RelayEvent::PeerLost { .. } => {}
            pw_graph_backend::RelayEvent::PeerDiscovered { peer } => {
                clear_trusted_candidate_refused(state, &peer.id, &peer.addr.to_string());
                let pending_for_peer = state
                    .relay
                    .reconnect_pending
                    .as_ref()
                    .is_some_and(|pending| pending.peer_id == peer.id);
                let should_auto_connect = state.config.relay_auto_connect_trusted
                    && state.relay.direction_switch.is_none()
                    && trusted_secret_for(&state.config, &peer.id).is_some();
                if should_auto_connect && (pending_for_peer || state.relay.connecting.is_none()) {
                    if pending_for_peer {
                        state.relay.reconnect_pending = None;
                    }
                    let _ = connect_trusted_peer(state, &peer, true);
                }
            }
            pw_graph_backend::RelayEvent::TrustedPeerAvailable {
                peer_id,
                peer,
                secret,
            } => {
                if remember_trusted_peer(
                    state,
                    &peer_id,
                    &peer.name,
                    &peer.addr.to_string(),
                    secret,
                ) {
                    if let Err(error) = state.save_config() {
                        eprintln!("{error}");
                    }
                }
            }
            pw_graph_backend::RelayEvent::TrustedPeerEnrollmentRequested {
                transaction_id,
                peer_id,
                peer,
            } => {
                let already_trusted = state
                    .config
                    .relay_trusted_peers
                    .iter()
                    .any(|stored| stored.peer_id == peer_id);
                let enrollment = UiRelayEnrollment {
                    transaction_id: transaction_id.to_string(),
                    peer_id,
                    peer_name: peer.name,
                    peer_address: peer.addr.to_string(),
                };
                state.relay.pending_enrollment = Some(enrollment);
                if already_trusted {
                    let _ = accept_relay_enrollment_transaction(state, transaction_id);
                }
            }
            pw_graph_backend::RelayEvent::SessionEstablished { id, peer, .. } => {
                state.relay.session_peers.insert(
                    id.0,
                    RelaySessionPeerState {
                        peer_id: peer.id.clone(),
                        peer_name: peer.name.clone(),
                        peer_addr: peer.addr.to_string(),
                    },
                );
                if state.relay.connecting.as_ref().is_some_and(|attempt| {
                    attempt.session == id.0
                        || attempt.peer_id.as_deref() == Some(peer.id.as_str())
                        || attempt.target == peer.addr.to_string()
                }) {
                    state.relay.connecting = None;
                }
                if state
                    .relay
                    .reconnect_pending
                    .as_ref()
                    .is_some_and(|pending| pending.peer_id == peer.id)
                {
                    state.relay.reconnect_pending = None;
                }
                state.relay.manual_disconnects.remove(&id.0);
                clear_trusted_candidate_refused(state, &peer.id, &peer.addr.to_string());
                if let Some(stored) = state
                    .config
                    .relay_trusted_peers
                    .iter_mut()
                    .find(|stored| stored.peer_id == peer.id)
                {
                    let address = peer.addr.to_string();
                    if stored.name != peer.name || stored.address != address {
                        stored.name = peer.name.clone();
                        stored.address = address;
                        if let Err(error) = state.save_config() {
                            eprintln!("{error}");
                        }
                    }
                }
                remember_preferred_mode(state, &peer.id, state.config.relay_mode);
            }
            pw_graph_backend::RelayEvent::FlowResolved {
                id,
                generation,
                mode,
                ..
            } => {
                let mode = match mode {
                    pw_graph_backend::RelayMode::Emitter => ConfigRelayMode::Emitter,
                    pw_graph_backend::RelayMode::Receiver => ConfigRelayMode::Receiver,
                };
                handle_relay_mode_resolved(state, id, generation, mode);
            }
            pw_graph_backend::RelayEvent::DirectionResolved {
                id,
                generation,
                direction,
                ..
            } => {
                let mode = match direction {
                    pw_graph_backend::RelayDirection::MobileToDesktop => ConfigRelayMode::Receiver,
                    pw_graph_backend::RelayDirection::DesktopToMobile => ConfigRelayMode::Emitter,
                };
                handle_relay_mode_resolved(state, id, generation, mode);
            }
            pw_graph_backend::RelayEvent::SessionLost { id, reason } => {
                state.relay.levels.remove(&id.0);
                let manual = state.relay.manual_disconnects.remove(&id.0);
                let session_peer = state.relay.session_peers.remove(&id.0);
                let mut advance_switch = false;
                if let Some(switch) = state.relay.direction_switch.as_mut() {
                    if switch.sessions.remove(&id.0) {
                        if switch.sessions.is_empty() && !switch.resolved {
                            switch.resolved = true;
                        }
                        advance_switch = switch.resolved;
                    }
                }
                if state
                    .relay
                    .connecting
                    .as_ref()
                    .is_some_and(|attempt| attempt.session == id.0)
                {
                    if let Some(attempt) = state.relay.connecting.take() {
                        if !manual && attempt.trusted {
                            if let Some(peer_id) = attempt.peer_id {
                                note_trusted_candidate_failure(state, &peer_id, &attempt.target);
                                if connection_refused(&reason) {
                                    note_trusted_candidate_refused(
                                        state,
                                        &peer_id,
                                        &attempt.target,
                                    );
                                } else {
                                    let peer_name = state
                                        .config
                                        .relay_trusted_peers
                                        .iter()
                                        .find(|peer| peer.peer_id == peer_id)
                                        .map(|peer| peer.name.clone())
                                        .filter(|name| !name.is_empty())
                                        .unwrap_or_else(|| peer_id.clone());
                                    schedule_relay_reconnect(
                                        state,
                                        peer_id,
                                        peer_name,
                                        attempt.target,
                                    );
                                }
                            }
                        }
                    }
                } else if !manual {
                    if let Some(peer) = session_peer {
                        schedule_relay_reconnect(
                            state,
                            peer.peer_id,
                            peer.peer_name,
                            peer.peer_addr,
                        );
                    }
                }
                if advance_switch {
                    advance_relay_direction_switch(state);
                }
            }
            pw_graph_backend::RelayEvent::AudioLevel { id, rms } => {
                state.relay.levels.insert(id.0, rms.clamp(0.0, 1.0));
            }
            pw_graph_backend::RelayEvent::Error { message } => {
                eprintln!("relay error: {message}");
                state.relay.connecting = None;
            }
        }
    }
    poll_relay_direction_switch_timeout(state);
    retry_pending_relay_reconnect(state);
    let runtime_after = (
        state.relay.connecting.is_some(),
        state.relay.reconnect_pending.is_some(),
        state.relay.direction_switch.is_some(),
    );
    changed || runtime_before != runtime_after
}
