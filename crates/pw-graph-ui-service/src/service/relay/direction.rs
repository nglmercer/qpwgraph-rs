use crate::service::relay::connections::connect_relay_endpoint;
use crate::service::relay::{
    backend_relay_mode, ensure_relay_identity, remember_preferred_mode,
    start_relay_host_with_config, trusted_secret_for,
};
use crate::service::{RelayConnectionAttemptState, RelayDirectionSwitchState, ServiceState};
use pw_graph_backend::RelaySessionId;
use pw_graph_config::RelayMode as ConfigRelayMode;
use std::collections::BTreeSet;
use std::net::ToSocketAddrs;
use std::time::{Duration, Instant};

const RELAY_DIRECTION_SWITCH_TIMEOUT: Duration = Duration::from_secs(5);

pub(in crate::service) fn begin_relay_mode_switch(
    state: &mut ServiceState,
    target: ConfigRelayMode,
) -> Result<bool, String> {
    if state.config.relay_mode == target {
        return Ok(true);
    }
    let status = state.backend.driver().relay_status();
    let live_sessions = status
        .sessions
        .iter()
        .map(|session| session.id.0)
        .collect::<BTreeSet<_>>();
    if live_sessions.is_empty() {
        if let Some(attempt) = state.relay.connecting.take() {
            state.relay.manual_disconnects.insert(attempt.session);
            let _ = state
                .backend
                .driver_mut()
                .relay_disconnect(RelaySessionId(attempt.session));
        }
        if state.config.relay_mode == ConfigRelayMode::Receiver
            && target == ConfigRelayMode::Emitter
            && status.host_active
        {
            let _ = state.backend.driver_mut().relay_stop_host();
        }
        let generation = state.config.relay_mode_generation.saturating_add(1);
        state.config.set_relay_mode(target, generation);
        state.save_config()?;
        return Ok(true);
    }

    for peer_id in status
        .sessions
        .iter()
        .map(|session| session.peer.id.as_str())
        .filter(|peer_id| !peer_id.is_empty())
        .collect::<Vec<_>>()
    {
        remember_preferred_mode(state, peer_id, target);
    }
    let generation = state.config.relay_mode_generation.saturating_add(1);
    let first_peer = status.sessions.first().map(|session| session.peer.clone());
    let switch = if let Some(switch) = state.relay.direction_switch.as_mut() {
        switch.target = target;
        switch.generation = generation;
        switch.sessions = live_sessions.clone();
        switch.resolved_sessions.clear();
        switch.resolved = false;
        switch.peer_id = first_peer
            .as_ref()
            .map(|peer| peer.id.clone())
            .or_else(|| switch.peer_id.clone());
        switch.peer_name = first_peer
            .as_ref()
            .map(|peer| peer.name.clone())
            .or_else(|| switch.peer_name.clone());
        switch.peer_addr = first_peer
            .as_ref()
            .map(|peer| peer.addr.to_string())
            .or_else(|| switch.peer_addr.clone());
        switch.started_at = Instant::now();
        switch.clone()
    } else {
        RelayDirectionSwitchState {
            from: state.config.relay_mode,
            target,
            generation,
            sessions: live_sessions.clone(),
            resolved_sessions: BTreeSet::new(),
            resolved: false,
            peer_id: first_peer.as_ref().map(|peer| peer.id.clone()),
            peer_name: first_peer.as_ref().map(|peer| peer.name.clone()),
            peer_addr: first_peer.as_ref().map(|peer| peer.addr.to_string()),
            started_at: Instant::now(),
        }
    };

    let mut offered = false;
    let mut last_error = None;
    for session in &switch.sessions {
        match state.backend.driver_mut().relay_offer_mode(
            RelaySessionId(*session),
            backend_relay_mode(target),
            generation,
        ) {
            Ok(()) => offered = true,
            Err(error) => last_error = Some(error.to_string()),
        }
    }
    if !offered {
        let mut switch = switch;
        switch.resolved = true;
        state.relay.direction_switch = Some(switch);
        advance_relay_direction_switch(state);
        if let Some(error) = last_error {
            eprintln!("relay mode offer failed; falling back to local switch: {error}");
        }
    } else {
        state.relay.direction_switch = Some(switch);
    }
    Ok(false)
}

pub(in crate::service) fn advance_relay_direction_switch(state: &mut ServiceState) {
    let live = state
        .backend
        .driver()
        .relay_status()
        .sessions
        .into_iter()
        .map(|session| session.id.0)
        .collect::<BTreeSet<_>>();
    let mut disconnect = Vec::new();
    let mut finish = None;
    let mut take_switch = false;
    if let Some(switch) = state.relay.direction_switch.as_mut() {
        switch.sessions.retain(|session| live.contains(session));
        if switch.resolved {
            disconnect.extend(switch.sessions.iter().copied());
            take_switch = switch.sessions.is_empty();
        }
    }
    if take_switch {
        finish = state.relay.direction_switch.take();
    }
    for session in disconnect {
        state.relay.manual_disconnects.insert(session);
        let _ = state
            .backend
            .driver_mut()
            .relay_disconnect(RelaySessionId(session));
    }
    if let Some(switch) = finish {
        finish_relay_direction_switch(state, switch);
    }
}

fn finish_relay_direction_switch(state: &mut ServiceState, switch: RelayDirectionSwitchState) {
    if let Some(peer_id) = switch.peer_id.as_deref() {
        remember_preferred_mode(state, peer_id, switch.target);
    }
    let generation = state.config.relay_mode_generation.max(switch.generation);
    state.config.set_relay_mode(switch.target, generation);
    if let Err(error) = state.save_config() {
        eprintln!("{error}");
    }

    match switch.target {
        ConfigRelayMode::Receiver => {
            if state.backend.driver().relay_status().host_active {
                let _ = state.backend.driver_mut().relay_stop_host();
            }
            if let Err(error) = start_relay_host_with_config(state) {
                eprintln!("could not restart relay host after mode switch: {error}");
            }
        }
        ConfigRelayMode::Emitter => {
            if state.backend.driver().relay_status().host_active {
                let _ = state.backend.driver_mut().relay_stop_host();
            }
            let target_text = switch
                .peer_addr
                .filter(|target| !target.trim().is_empty())
                .unwrap_or_else(|| state.config.relay_client_target.clone());
            let target = target_text
                .to_socket_addrs()
                .ok()
                .and_then(|mut addrs| addrs.next());
            if let Some(target) = target {
                state.config.relay_client_target = target_text.clone();
                if let Err(error) = state.save_config() {
                    eprintln!("{error}");
                }
                let trusted = switch.peer_id.as_deref().and_then(|peer_id| {
                    trusted_secret_for(&state.config, peer_id)
                        .map(|secret| (peer_id.to_owned(), secret))
                });
                if let Some((peer_id, secret)) = trusted {
                    let result = ensure_relay_identity(state).and_then(|_| {
                        state
                            .backend
                            .driver_mut()
                            .relay_connect_trusted_mode(
                                target,
                                &peer_id,
                                secret,
                                backend_relay_mode(switch.target),
                                generation,
                            )
                            .map_err(|error| error.to_string())
                    });
                    match result {
                        Ok(session) => {
                            state.relay.connecting = Some(RelayConnectionAttemptState {
                                target: target_text,
                                session: session.0,
                                peer_id: Some(peer_id),
                                trusted: true,
                            });
                        }
                        Err(error) => {
                            eprintln!("could not reconnect relay after mode switch: {error}");
                        }
                    }
                } else if let Err(error) =
                    connect_relay_endpoint(state, target, target_text.clone(), None)
                {
                    eprintln!("could not reconnect relay after mode switch: {error}");
                }
            }
        }
    }
}

fn adopt_remote_relay_mode(
    state: &mut ServiceState,
    resolved_session: RelaySessionId,
    generation: u64,
    mode: ConfigRelayMode,
) {
    let from = state.config.relay_mode;
    if mode == from {
        if generation > state.config.relay_mode_generation {
            state.config.relay_mode_generation = generation;
            state.config.relay_direction_generation = generation;
            if let Err(error) = state.save_config() {
                eprintln!("{error}");
            }
        }
        return;
    }

    let status = state.backend.driver().relay_status();
    let sessions = status
        .sessions
        .iter()
        .map(|session| session.id.0)
        .collect::<BTreeSet<_>>();
    let next_generation = state.config.relay_mode_generation.max(generation);
    state.config.set_relay_mode(mode, next_generation);
    if let Err(error) = state.save_config() {
        eprintln!("{error}");
    }
    if sessions.is_empty() {
        return;
    }

    let peer = status
        .sessions
        .iter()
        .find(|session| session.id == resolved_session)
        .or_else(|| status.sessions.first())
        .map(|session| session.peer.clone());
    let mut resolved_sessions = BTreeSet::new();
    resolved_sessions.insert(resolved_session.0);
    let resolved = resolved_sessions.len() == sessions.len();
    state.relay.direction_switch = Some(RelayDirectionSwitchState {
        from,
        target: mode,
        generation,
        sessions: sessions.clone(),
        resolved_sessions,
        resolved,
        peer_id: peer.as_ref().map(|peer| peer.id.clone()),
        peer_name: peer.as_ref().map(|peer| peer.name.clone()),
        peer_addr: peer.as_ref().map(|peer| peer.addr.to_string()),
        started_at: Instant::now(),
    });
    for session in sessions {
        if session == resolved_session.0 {
            continue;
        }
        let _ = state.backend.driver_mut().relay_offer_mode(
            RelaySessionId(session),
            backend_relay_mode(mode),
            generation,
        );
    }
    advance_relay_direction_switch(state);
}

pub(in crate::service) fn poll_relay_direction_switch_timeout(state: &mut ServiceState) {
    let expired = state
        .relay
        .direction_switch
        .as_ref()
        .is_some_and(|switch| switch.started_at.elapsed() >= RELAY_DIRECTION_SWITCH_TIMEOUT);
    if !expired {
        return;
    }
    if let Some(switch) = state.relay.direction_switch.as_mut() {
        switch.resolved = true;
        switch.resolved_sessions = switch.sessions.clone();
    }
    advance_relay_direction_switch(state);
}

pub(in crate::service) fn handle_relay_mode_resolved(
    state: &mut ServiceState,
    id: RelaySessionId,
    generation: u64,
    mode: ConfigRelayMode,
) {
    let mut ready = false;
    if let Some(switch) = state.relay.direction_switch.as_mut() {
        if switch.sessions.contains(&id.0) && generation == switch.generation {
            switch.target = mode;
            switch.resolved_sessions.insert(id.0);
            if switch.resolved_sessions.len() >= switch.sessions.len() {
                switch.resolved = true;
                ready = true;
            }
        }
    }
    if ready {
        advance_relay_direction_switch(state);
    } else if state.relay.direction_switch.is_none() && mode != state.config.relay_mode {
        adopt_remote_relay_mode(state, id, generation, mode);
    } else if generation > state.config.relay_mode_generation && mode == state.config.relay_mode {
        state.config.relay_mode_generation = generation;
        state.config.relay_direction_generation = generation;
        if let Err(error) = state.save_config() {
            eprintln!("{error}");
        }
    }
}
