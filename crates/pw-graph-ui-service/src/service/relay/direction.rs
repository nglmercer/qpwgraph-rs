use crate::service::relay::connections::connect_relay_endpoint;
use crate::service::relay::{
    ensure_relay_identity, remember_preferred_mode, start_relay_host_with_config,
    trusted_secret_for,
};
use crate::service::{RelayConnectionAttemptState, ServiceState};
use pw_graph_app_core::relay::{
    advance_switch, backend_mode, resolve_mode, DirectionSwitch, Resolution,
};
use pw_graph_backend::RelaySessionId;
use pw_graph_config::RelayMode as ConfigRelayMode;
use std::time::Instant;

pub(in crate::service) fn begin_relay_mode_switch(
    state: &mut ServiceState,
    target: ConfigRelayMode,
) -> Result<bool, String> {
    let pending = state.relay.direction_switch.as_ref();
    let current = state.config.relay_mode;
    if pending.map_or(current, |switch| switch.target) == target {
        return Ok(pending.is_none());
    }
    let status = state.backend.driver().relay_status();
    let from = pending.map_or(current, |switch| switch.from);
    let generation = state
        .config
        .relay_mode_generation
        .max(pending.map_or(0, |s| s.generation))
        .saturating_add(1);
    let Some(mut switch) = DirectionSwitch::new(&status, from, target, generation) else {
        state.relay.direction_switch = None;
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
        state.config.set_relay_mode(target, generation);
        state.save_config()?;
        return Ok(true);
    };
    for session in &status.sessions {
        if !session.peer.id.is_empty() {
            remember_preferred_mode(state, &session.peer.id, target);
        }
    }
    let result = switch.offer(state.backend.driver_mut());
    state.relay.direction_switch = Some(switch);
    if let Err(error) = result {
        advance_relay_direction_switch(state);
        eprintln!("relay mode offer failed; falling back to local switch: {error}");
    }
    Ok(false)
}

pub(in crate::service) fn advance_relay_direction_switch(state: &mut ServiceState) {
    let relay = &mut state.relay;
    if let Some(switch) = advance_switch(
        &mut relay.direction_switch,
        state.backend.driver_mut(),
        |id| {
            relay.manual_disconnects.insert(id);
        },
    ) {
        finish_relay_direction_switch(state, switch);
    }
}

fn finish_relay_direction_switch(state: &mut ServiceState, switch: DirectionSwitch) {
    remember_preferred_mode(state, &switch.peer.id, switch.target);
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
            let target = switch.peer.addr;
            let target_text = target.to_string();
            state.config.relay_client_target = target_text.clone();
            if let Err(error) = state.save_config() {
                eprintln!("{error}");
            }
            let trusted = trusted_secret_for(&state.config, &switch.peer.id)
                .map(|secret| (switch.peer.id, secret));
            if let Some((peer_id, secret)) = trusted {
                let result = ensure_relay_identity(state).and_then(|_| {
                    state
                        .backend
                        .driver_mut()
                        .relay_connect_trusted_mode(
                            target,
                            &peer_id,
                            secret,
                            backend_mode(switch.target),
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
            } else if let Err(error) = connect_relay_endpoint(state, target, target_text, None) {
                eprintln!("could not reconnect relay after mode switch: {error}");
            }
        }
    }
}

pub(in crate::service) fn poll_relay_direction_switch_timeout(state: &mut ServiceState) {
    if state
        .relay
        .direction_switch
        .as_mut()
        .is_some_and(|switch| switch.expire(Instant::now()))
    {
        advance_relay_direction_switch(state);
    }
}

pub(in crate::service) fn handle_relay_mode_resolved(
    state: &mut ServiceState,
    id: RelaySessionId,
    generation: u64,
    mode: ConfigRelayMode,
) {
    let result = resolve_mode(
        &mut state.relay.direction_switch,
        state.backend.driver_mut(),
        &mut state.config,
        id,
        generation,
        mode,
    );
    if matches!(result, Resolution::Adopted | Resolution::GenerationUpdated) {
        if let Err(error) = state.save_config() {
            eprintln!("{error}");
        }
    }
    if matches!(result, Resolution::Ready | Resolution::Adopted) {
        advance_relay_direction_switch(state);
    }
}
