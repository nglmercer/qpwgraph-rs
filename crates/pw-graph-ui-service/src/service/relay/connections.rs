use crate::service::relay::{ensure_relay_identity, remember_preferred_mode, trusted_secret_for};
use crate::service::{RelayConnectionAttemptState, RelayReconnectPendingState, ServiceState};
use pw_graph_app_core::relay::{
    backend_mode, candidate_rank, connection_refused, preferred_mode_for_peer, RETRY_INTERVAL,
};
use std::net::SocketAddr;
use std::time::Instant;

pub(in crate::service) fn connect_relay_endpoint(
    state: &mut ServiceState,
    target: SocketAddr,
    target_text: String,
    pin: Option<String>,
) -> Result<(), String> {
    ensure_relay_identity(state)?;
    let trusted = state
        .backend
        .driver()
        .relay_peers()
        .into_iter()
        .find(|peer| peer.addr == target)
        .and_then(|peer| {
            trusted_secret_for(&state.config, &peer.id).map(|secret| (peer.id, secret))
        });
    let mode = backend_mode(state.config.relay_mode);
    let generation = state.config.relay_mode_generation;
    let result = if let Some((peer_id, secret)) = trusted {
        state
            .backend
            .driver_mut()
            .relay_connect_trusted_mode(target, &peer_id, secret, mode, generation)
            .map(|session| (session, Some(peer_id), true))
    } else {
        let pin = pin
            .filter(|pin| !pin.trim().is_empty())
            .unwrap_or_else(|| state.config.relay_client_pin.trim().to_owned());
        if pin.is_empty() {
            return Err("relay PIN is required".into());
        }
        state
            .backend
            .driver_mut()
            .relay_connect_mode(target, &pin, mode, generation)
            .map(|session| (session, None, false))
    };
    match result {
        Ok((session, peer_id, trusted)) => {
            state.relay.connecting = Some(RelayConnectionAttemptState {
                target: target_text,
                session: session.0,
                peer_id,
                trusted,
            });
            Ok(())
        }
        Err(error) => Err(error.to_string()),
    }
}

fn session_or_attempt_for_peer(
    state: &ServiceState,
    peer: &pw_graph_backend::RelayPeerInfo,
) -> bool {
    state
        .backend
        .driver()
        .relay_status()
        .sessions
        .iter()
        .any(|session| {
            (!peer.id.is_empty() && session.peer.id == peer.id) || session.peer.addr == peer.addr
        })
        || state.relay.connecting.as_ref().is_some_and(|attempt| {
            attempt.peer_id.as_deref() == Some(peer.id.as_str())
                || attempt.target == peer.addr.to_string()
        })
}

fn trusted_candidate_allowed(
    state: &mut ServiceState,
    peer: &pw_graph_backend::RelayPeerInfo,
) -> bool {
    let key = (peer.id.clone(), peer.addr.to_string());
    if state.relay.trusted_refused.contains(&key) {
        return false;
    }
    state
        .relay
        .trusted_candidate_failures
        .ready(&key, Instant::now())
}

pub(in crate::service) fn note_trusted_candidate_refused(
    state: &mut ServiceState,
    peer_id: &str,
    address: &str,
) {
    if peer_id.is_empty() || address.is_empty() {
        return;
    }
    state
        .relay
        .trusted_refused
        .insert((peer_id.to_owned(), address.to_owned()));
}

pub(in crate::service) fn clear_trusted_candidate_refused(
    state: &mut ServiceState,
    peer_id: &str,
    address: &str,
) {
    state
        .relay
        .trusted_refused
        .remove(&(peer_id.to_owned(), address.to_owned()));
}

pub(in crate::service) fn connect_trusted_peer(
    state: &mut ServiceState,
    peer: &pw_graph_backend::RelayPeerInfo,
    automatic: bool,
) -> bool {
    let Some(secret) = trusted_secret_for(&state.config, &peer.id) else {
        return false;
    };
    if automatic {
        if !trusted_candidate_allowed(state, peer) {
            return false;
        }
        state.relay.trusted_auto_attempt_at = Some(Instant::now());
    }
    if session_or_attempt_for_peer(state, peer) {
        return true;
    }
    if ensure_relay_identity(state).is_err() {
        return true;
    }
    let mode = preferred_mode_for_peer(&state.config, &peer.id);
    let generation = state.config.relay_mode_generation;
    match state.backend.driver_mut().relay_connect_trusted_mode(
        peer.addr,
        &peer.id,
        secret,
        backend_mode(mode),
        generation,
    ) {
        Ok(session) => {
            remember_preferred_mode(state, &peer.id, mode);
            state.relay.connecting = Some(RelayConnectionAttemptState {
                target: peer.addr.to_string(),
                session: session.0,
                peer_id: Some(peer.id.clone()),
                trusted: true,
            });
        }
        Err(error) => {
            let error = error.to_string();
            if automatic {
                state.relay.trusted_candidate_failures.failed(
                    &peer.id,
                    &peer.addr.to_string(),
                    Instant::now(),
                );
                if connection_refused(&error) {
                    note_trusted_candidate_refused(state, &peer.id, &peer.addr.to_string());
                }
            }
            eprintln!("trusted relay connect failed: {error}");
        }
    }
    true
}

fn trusted_peer_candidates(
    state: &ServiceState,
    peer_id_filter: Option<&str>,
) -> Vec<pw_graph_backend::RelayPeerInfo> {
    let mut peers = state.backend.driver().relay_peers();
    for stored in &state.config.relay_trusted_peers {
        if peer_id_filter.is_some_and(|peer_id| stored.peer_id != peer_id) {
            continue;
        }
        let Ok(address) = stored.address.parse::<SocketAddr>() else {
            continue;
        };
        if !peers
            .iter()
            .any(|peer| peer.id == stored.peer_id && peer.addr == address)
        {
            peers.push(pw_graph_backend::RelayPeerInfo {
                id: stored.peer_id.clone(),
                name: stored.name.clone(),
                kind: pw_graph_backend::RelayDeviceKind::Other,
                addr: address,
            });
        }
    }
    peers
}

pub(in crate::service) fn retry_pending_relay_reconnect(state: &mut ServiceState) {
    if let Some(pending) = state.relay.reconnect_pending.clone() {
        if Instant::now() < pending.next_retry || state.relay.connecting.is_some() {
            return;
        }
        if !state.config.relay_auto_connect_trusted
            || trusted_secret_for(&state.config, &pending.peer_id).is_none()
        {
            state.relay.reconnect_pending = None;
            return;
        }
        let mut peers = trusted_peer_candidates(state, Some(&pending.peer_id));
        peers.retain(|peer| {
            peer.id == pending.peer_id && trusted_secret_for(&state.config, &peer.id).is_some()
        });
        let all_refused = !peers.is_empty()
            && peers.iter().all(|peer| {
                state
                    .relay
                    .trusted_refused
                    .contains(&(peer.id.clone(), peer.addr.to_string()))
            });
        if all_refused {
            state.relay.reconnect_pending = None;
            return;
        }
        peers.retain(|peer| trusted_candidate_allowed(state, peer));
        peers.sort_by_key(|peer| candidate_rank(&state.config, state.backend.driver(), peer));
        if let Some(peer) = peers.into_iter().next() {
            state.relay.reconnect_pending = None;
            let _ = connect_trusted_peer(state, &peer, true);
        } else if let Some(pending) = state.relay.reconnect_pending.as_mut() {
            pending.next_retry = Instant::now() + RETRY_INTERVAL;
        }
        return;
    }

    if !state.config.relay_auto_connect_trusted
        || state.relay.connecting.is_some()
        || state
            .backend
            .driver()
            .relay_status()
            .sessions
            .iter()
            .any(|session| {
                state
                    .config
                    .relay_trusted_peers
                    .iter()
                    .any(|trusted| trusted.peer_id == session.peer.id)
            })
        || state
            .relay
            .trusted_auto_attempt_at
            .is_some_and(|last| last.elapsed() < RETRY_INTERVAL)
    {
        return;
    }

    let mut peers = trusted_peer_candidates(state, None);
    peers.retain(|peer| {
        trusted_secret_for(&state.config, &peer.id).is_some()
            && trusted_candidate_allowed(state, peer)
    });
    peers.sort_by_key(|peer| candidate_rank(&state.config, state.backend.driver(), peer));
    if let Some(peer) = peers.into_iter().next() {
        let _ = connect_trusted_peer(state, &peer, true);
    }
}

pub(in crate::service) fn schedule_relay_reconnect(
    state: &mut ServiceState,
    peer_id: String,
    peer_name: String,
    peer_addr: String,
) {
    if peer_id.is_empty()
        || !state.config.relay_auto_connect_trusted
        || trusted_secret_for(&state.config, &peer_id).is_none()
    {
        return;
    }
    state.relay.reconnect_pending = Some(RelayReconnectPendingState {
        peer_id,
        peer_name,
        peer_addr,
        next_retry: Instant::now() + RETRY_INTERVAL,
    });
}
