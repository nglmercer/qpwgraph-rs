//! Single-owner request handling, periodic reconciliation and event fanout.

use crate::service::relay::events::{poll_relay_usb_hotplug, relay_events_pending};
use crate::service::requests::{process_request, Reply};
use crate::service::ServiceState;
use crate::socket::{encode, ServiceCommand};
use pw_graph_app_core::ApplicationDriver;
use pw_graph_backend::{EffectEvent, EffectTicket};
use pw_graph_core::{Graph, NodeId};
use pw_graph_ui_protocol::{ErrorCode, ServerMessage, Success, UiRequest, UiSnapshot};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

const RECONCILE_INTERVAL: Duration = Duration::from_millis(75);
const METER_INTERVAL: Duration = Duration::from_millis(150);
type Peers = Vec<Sender<String>>;
// Request IDs are local to each socket. The backend ticket identifies the
// operation even when two clients send the same request ID.
type PendingEffects = BTreeMap<EffectTicket, (u64, Sender<String>)>;

pub(crate) fn run(mut state: ServiceState, commands: Receiver<ServiceCommand>) {
    let mut peers = Peers::new();
    let mut pending = PendingEffects::new();
    loop {
        // Keep the reconciliation deadline even when clients send a steady
        // stream of commands. Waiting for a socket never stalls this thread.
        let deadline = Instant::now() + RECONCILE_INTERVAL;
        while let Some(wait) = deadline.checked_duration_since(Instant::now()) {
            match commands.recv_timeout(wait) {
                Ok(ServiceCommand::Subscribe(peer)) => peers.push(peer),
                Ok(ServiceCommand::Request { request, reply }) => {
                    respond(&mut state, request, reply, &mut peers, &mut pending);
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }

        refresh(&mut state, &mut peers, &mut pending);
    }
}

pub(super) fn respond(
    state: &mut ServiceState,
    request: UiRequest,
    reply: Sender<String>,
    peers: &mut Peers,
    pending: &mut PendingEffects,
) {
    let id = request.id();
    match process_request(request, state) {
        Ok(Reply::PendingEffect(ticket)) => {
            pending.insert(ticket, (id, reply));
        }
        Ok(Reply::Snapshot) => {
            let snapshot = state.snapshot();
            state.last_snapshot_fingerprint = Some(snapshot_fingerprint(state.backend.driver()));
            send_success(id, reply, Success::Snapshot(&snapshot));
            broadcast_snapshot(peers, &snapshot);
        }
        Ok(Reply::Diagnostics(report)) => send_success(id, reply, Success::Diagnostics(&report)),
        Ok(Reply::Preview { image, status }) => {
            send_success(
                id,
                reply,
                Success::Preview {
                    image: image.as_deref(),
                    status: &status,
                },
            );
        }
        Err(error) => send_failure(id, reply, &error),
    }
}

fn send_success(id: u64, reply: Sender<String>, payload: Success<'_>) {
    let _ = reply.send(encode(ServerMessage::success(id, payload)));
}

fn send_failure(id: u64, reply: Sender<String>, error: &str) {
    let _ = reply.send(encode(ServerMessage::failure(
        id,
        ErrorCode::Backend,
        error,
    )));
}

fn broadcast_snapshot(peers: &mut Peers, snapshot: &UiSnapshot) {
    let text = encode(ServerMessage::snapshot_event(snapshot));
    peers.retain(|peer| peer.send(text.clone()).is_ok());
}

fn poll_effects(
    driver: &mut dyn ApplicationDriver,
    restoring: &mut BTreeSet<EffectTicket>,
    pending: &mut PendingEffects,
) -> Vec<(u64, Sender<String>)> {
    if pending.is_empty() && restoring.is_empty() {
        return Vec::new();
    }
    let events = match driver.poll_effect_events() {
        Ok(events) => events,
        Err(error) => {
            for ticket in std::mem::take(restoring) {
                let _ = driver.cancel_effect(ticket);
            }
            eprintln!("effect polling failed: {error}");
            for (ticket, (id, reply)) in std::mem::take(pending) {
                let _ = driver.cancel_effect(ticket);
                send_failure(id, reply, &error.to_string());
            }
            return Vec::new();
        }
    };
    let mut ready = Vec::new();
    for event in events {
        let (ticket, error) = match event {
            EffectEvent::Loading { .. } => continue,
            EffectEvent::Ready { ticket, .. } => (ticket, None),
            EffectEvent::Failed { ticket, error } => (ticket, Some(error)),
            EffectEvent::Cancelled { ticket } => (ticket, Some("effect creation cancelled".into())),
        };
        if restoring.remove(&ticket) {
            if let Some(error) = error {
                eprintln!("could not restore effect: {error}");
            }
            continue;
        }
        let Some((id, reply)) = pending.remove(&ticket) else {
            continue;
        };
        if let Some(error) = error {
            send_failure(id, reply, &error);
        } else {
            ready.push((id, reply));
        }
    }
    ready
}

pub(super) fn refresh(state: &mut ServiceState, peers: &mut Peers, pending: &mut PendingEffects) {
    let now = Instant::now();
    let before = topology_fingerprint(state.backend.driver().graph());
    let was_restoring = !state.restoring.is_empty();
    let ready = poll_effects(state.backend.driver_mut(), &mut state.restoring, pending);
    if let Err(error) = state.backend.driver_mut().refresh_if_needed() {
        eprintln!("backend refresh failed: {error}");
    }
    let after_refresh = topology_fingerprint(state.backend.driver().graph());
    if before != after_refresh {
        state.graph_generation = state.graph_generation.wrapping_add(1);
        state.reconciler.mark_dirty(now);
    }

    // Startup effects publish their ports asynchronously. Reconnect only
    // their saved routes when the full patchbay is switched off.
    if was_restoring && state.restoring.is_empty() {
        if state.patchbay_activated {
            state.reconciler.schedule_now(now);
        } else if let Err(error) =
            state
                .patchbay
                .effect_connections()
                .activate(state.backend.driver_mut(), false, false)
        {
            eprintln!("could not restore effect routes: {error}");
        }
    }
    let reconcile_result = if state.patchbay_activated && state.restoring.is_empty() {
        state.reconciler.reconcile_if_due(
            &state.patchbay,
            state.backend.driver_mut(),
            state.config.patchbay_exclusive,
            state.config.patchbay_auto_disconnect,
            now,
            state.graph_generation,
        )
    } else {
        Ok(None)
    };
    match reconcile_result {
        Ok(Some(report)) => {
            for warning in &report.warnings {
                eprintln!("patchbay reconcile warning: {warning}");
            }
        }
        Ok(None) => {}
        Err(error) => eprintln!("patchbay reconcile failed: {error}"),
    }

    if now.duration_since(state.last_meter_poll) >= METER_INTERVAL {
        state.last_meter_poll = now;
        poll_meters(state);
    }
    let relay_changed = relay_changed(state);
    let meter_fingerprint = meter_fingerprint(&state.meter_cache);
    let meter_changed = state.last_meter_fingerprint != meter_fingerprint;
    let fingerprint = snapshot_fingerprint(state.backend.driver());
    if !ready.is_empty()
        || state.last_snapshot_fingerprint != Some(fingerprint)
        || relay_changed
        || meter_changed
    {
        state.last_snapshot_fingerprint = Some(fingerprint);
        state.last_meter_fingerprint = meter_fingerprint;

        let snapshot = state.snapshot();
        for (id, reply) in ready {
            send_success(id, reply, Success::Snapshot(&snapshot));
        }
        broadcast_snapshot(peers, &snapshot);
    }
}

fn poll_meters(state: &mut ServiceState) {
    let meter_nodes: BTreeSet<NodeId> = state
        .backend
        .driver()
        .graph()
        .nodes
        .values()
        .filter(|node| {
            node.ports.iter().any(|port| {
                state
                    .backend
                    .driver()
                    .graph()
                    .port(*port)
                    .is_some_and(|port| port.port_type == pw_graph_core::PortType::Audio)
            })
        })
        .map(|node| node.id)
        .collect();
    let _ = state.backend.driver_mut().request_meters(&meter_nodes);
    state.meter_cache.clear();
    if let Ok(meters) = state.backend.driver_mut().audio_meters() {
        for meter in meters {
            if meter.available && meter.age_ms < 1000 {
                state
                    .meter_cache
                    .entry(meter.node_id)
                    .and_modify(|current| {
                        current.rms = current.rms.max(meter.rms);
                        current.peak = current.peak.max(meter.peak);
                        current.age_ms = current.age_ms.min(meter.age_ms);
                    })
                    .or_insert(meter);
            }
        }
    }
}

fn relay_changed(state: &mut ServiceState) -> bool {
    poll_relay_usb_hotplug(state);
    let relay_events_changed = relay_events_pending(state);
    let relay_playback = state.backend.driver().relay_playback_status();
    let relay_status_debug = format!(
        "{:?}|{:?}|{}|{}|{}|{}|{:.2}|{:.2}|{:.2}|{:.2}|{:?}|{:?}|{:?}",
        state.backend.driver().relay_status(),
        relay_playback.state,
        relay_playback.sink_name.as_deref().unwrap_or(""),
        relay_playback.enabled,
        relay_playback.muted,
        relay_playback.gain,
        relay_playback.meters.input_rms,
        relay_playback.meters.input_peak,
        relay_playback.meters.output_rms,
        relay_playback.meters.output_peak,
        state.relay.connecting,
        state.relay.reconnect_pending,
        state.relay.direction_switch,
    );
    let relay_changed = relay_events_changed || state.relay.last_status_debug != relay_status_debug;
    if relay_changed {
        state.relay.last_status_debug = relay_status_debug;
    }

    relay_changed
}

fn topology_fingerprint(graph: &Graph) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (id, node) in &graph.nodes {
        id.0.hash(&mut hasher);
        node.name.hash(&mut hasher);
        node.serial.hash(&mut hasher);
        node.icon_name.hash(&mut hasher);
    }
    for (id, port) in &graph.ports {
        id.0.hash(&mut hasher);
        port.node_id.0.hash(&mut hasher);
        port.name.hash(&mut hasher);
        port.channel.hash(&mut hasher);
    }
    for (id, link) in &graph.links {
        id.0.hash(&mut hasher);
        link.output_port.0.hash(&mut hasher);
        link.input_port.0.hash(&mut hasher);
    }
    hasher.finish()
}

fn snapshot_fingerprint(driver: &dyn ApplicationDriver) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    topology_fingerprint(driver.graph()).hash(&mut hasher);
    for node in driver.graph().nodes.values() {
        node.position[0].to_bits().hash(&mut hasher);
        node.position[1].to_bits().hash(&mut hasher);
        node.identity.application_name.hash(&mut hasher);
        node.identity.process_binary.hash(&mut hasher);
        node.identity.process_id.hash(&mut hasher);
        if let Ok(audio) = driver.node_audio_state(node.id) {
            audio.volume.map(f32::to_bits).hash(&mut hasher);
            audio.muted.hash(&mut hasher);
            audio.volume_readable.hash(&mut hasher);
            audio.volume_writable.hash(&mut hasher);
            audio.mute_readable.hash(&mut hasher);
            audio.mute_writable.hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn meter_fingerprint(meters: &BTreeMap<NodeId, pw_graph_backend::AudioMeter>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (node, meter) in meters {
        node.0.hash(&mut hasher);
        meter.rms.to_bits().hash(&mut hasher);
        meter.peak.to_bits().hash(&mut hasher);
        meter.available.hash(&mut hasher);
    }
    hasher.finish()
}

#[test]
fn quiet_signal_changes_the_silence_fingerprint() {
    let mut readings = BTreeMap::from([(
        NodeId(1),
        pw_graph_backend::AudioMeter {
            node_id: NodeId(1),
            port_id: None,
            rms: 0.0,
            peak: 0.0,
            age_ms: 0,
            available: true,
        },
    )]);
    let silence = meter_fingerprint(&readings);
    readings.get_mut(&NodeId(1)).unwrap().peak = 0.0001;
    assert_ne!(silence, meter_fingerprint(&readings));
}
