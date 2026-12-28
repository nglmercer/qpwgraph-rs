//! Relay policy shared by desktop front ends. The views own presentation and
//! persistence. This module translates saved settings and coordinates the
//! authenticated handover between the old endpoint and its replacement.

use pw_graph_backend::{
    relay_normalize_frame_ms, relay_select_links, BackendResult, RelayCodecKind, RelayDirection,
    RelayDriver, RelayEngineStatus, RelayHostRequest, RelayLocalLink, RelayMode, RelayPeerInfo,
    RelayReceiveSink, RelaySendSource, RelaySessionId, RelayTransportPreference, RelayTrustedPeer,
};
use pw_graph_config::{AppConfig, RelayMode as Mode};
use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

pub const RETRY_INTERVAL: Duration = Duration::from_secs(5);
pub const USB_POLL_INTERVAL: Duration = Duration::from_secs(1);
const SWITCH_TIMEOUT: Duration = Duration::from_secs(5);

pub fn backend_mode(mode: Mode) -> RelayMode {
    match mode {
        Mode::Emitter => RelayMode::Emitter,
        Mode::Receiver => RelayMode::Receiver,
    }
}

pub fn config_mode(mode: RelayMode) -> Mode {
    match mode {
        RelayMode::Emitter => Mode::Emitter,
        RelayMode::Receiver => Mode::Receiver,
    }
}

/// Compatibility with peers that resolve a direction instead of a flow.
pub fn direction_mode(direction: RelayDirection) -> Mode {
    match direction {
        RelayDirection::DesktopToMobile => Mode::Emitter,
        RelayDirection::MobileToDesktop => Mode::Receiver,
    }
}

pub fn relay_transport(value: &str) -> RelayTransportPreference {
    value.parse().unwrap_or_default()
}

pub fn relay_send_source(selector: &str) -> RelaySendSource {
    match selector {
        "" | "default-input" => RelaySendSource::DefaultInput,
        "default-output-monitor" => RelaySendSource::DefaultOutputMonitor,
        "manual" => RelaySendSource::ManualGraph,
        _ => match selector.split_once(':') {
            Some(("monitor", id)) => RelaySendSource::OutputMonitor(id.into()),
            Some(("application", id)) => RelaySendSource::Application(id.into()),
            Some(("input", id)) => RelaySendSource::InputDevice(id.into()),
            _ => RelaySendSource::InputDevice(selector.into()),
        },
    }
}

pub fn relay_receive_sink(selector: &str) -> RelayReceiveSink {
    match selector {
        "" | "default-output" => RelayReceiveSink::DefaultOutput,
        "virtual-microphone" => RelayReceiveSink::VirtualMicrophone,
        "manual" => RelayReceiveSink::ManualGraph,
        _ => RelayReceiveSink::OutputDevice(
            selector.strip_prefix("output:").unwrap_or(selector).into(),
        ),
    }
}

/// Both front ends negotiate the same supported frame duration, even when a
/// hand-edited configuration contains an intermediate value.
pub fn host_request(config: &AppConfig, trusted_peers: Vec<RelayTrustedPeer>) -> RelayHostRequest {
    RelayHostRequest {
        device_id: config.relay_device_id.clone(),
        trusted_peers,
        trust_new_peers: true,
        device_name: config.relay_device_name.trim().to_owned(),
        pin: config.relay_host_pin.trim().to_owned(),
        port: config.relay_host_port,
        codec: if config.relay_codec.eq_ignore_ascii_case("pcm") {
            RelayCodecKind::Pcm
        } else {
            RelayCodecKind::Opus
        },
        frame_ms: relay_normalize_frame_ms(config.relay_frame_ms),
        transport: relay_transport(&config.relay_transport),
        mode: backend_mode(config.relay_mode),
        mode_generation: config.relay_mode_generation,
    }
}

/// Publish the bound address. Only wildcard listeners need a link lookup.
pub fn host_link_addr(
    status: &RelayEngineStatus,
    links: &[RelayLocalLink],
    preference: RelayTransportPreference,
) -> Option<Ipv4Addr> {
    status.host_addr.or_else(|| {
        [preference, RelayTransportPreference::Auto]
            .into_iter()
            .find_map(|choice| {
                relay_select_links(links, choice)
                    .first()
                    .map(|link| link.addr)
            })
    })
}

pub fn preferred_mode_for_peer(config: &AppConfig, peer_id: &str) -> Mode {
    config
        .relay_trusted_peers
        .iter()
        .find(|peer| peer.peer_id == peer_id)
        .and_then(|peer| peer.preferred_mode)
        .unwrap_or(config.relay_mode)
}

/// Return whether persistence is needed. Do not enroll an unknown peer.
pub fn remember_mode(config: &mut AppConfig, peer_id: &str, mode: Mode) -> bool {
    let Some(peer) = config
        .relay_trusted_peers
        .iter_mut()
        .find(|peer| peer.peer_id == peer_id)
    else {
        return false;
    };
    peer.preferred_mode.replace(mode) != Some(mode)
}

/// Prefer the peer's previously successful route, then tethering, then LAN.
pub fn candidate_rank(
    config: &AppConfig,
    driver: &(impl RelayDriver + ?Sized),
    peer: &RelayPeerInfo,
) -> (u8, SocketAddr) {
    let previous = config
        .relay_trusted_peers
        .iter()
        .find(|stored| stored.peer_id == peer.id)
        .and_then(|stored| stored.address.parse().ok());
    if previous == Some(peer.addr) {
        return (0, peer.addr);
    }
    if let IpAddr::V4(address) = peer.addr.ip() {
        if matches!(address.octets(), [192, 168, 42, _] | [10, 42, _, _]) {
            return (1, peer.addr);
        }
        if driver
            .relay_local_links()
            .iter()
            .any(|link| link.contains(address))
        {
            return (2, peer.addr);
        }
    }
    (3, peer.addr)
}

/// A stale lease should wait for discovery instead of being dialed on every retry.
pub fn connection_refused(error: &str) -> bool {
    [
        "refused",
        "unreachable",
        "No route to host",
        "os error 111",
        "os error 113",
        "os error 101",
        "os error 10061",
        "os error 10051",
    ]
    .iter()
    .any(|reason| error.contains(reason))
}

/// Per-address retry times. Explicit connection refusals remain suppressed
/// separately, until discovery re-announces the address.
#[derive(Default)]
pub struct RetrySchedule(BTreeMap<(String, String), (u8, Instant)>);

impl RetrySchedule {
    pub fn failed(&mut self, peer_id: &str, address: &str, now: Instant) {
        const LIMIT: usize = 256;
        let key = (peer_id.to_owned(), address.to_owned());
        if self.0.len() >= LIMIT && !self.0.contains_key(&key) {
            self.0.retain(|_, (_, retry)| *retry > now);
            if self.0.len() >= LIMIT {
                if let Some((key, _)) = self.0.iter().min_by_key(|(_, (_, retry))| retry) {
                    self.0.remove(&key.clone());
                }
            }
        }
        let attempt = self.0.entry(key).or_insert((0, now));
        let delay = Duration::from_millis(500 << attempt.0).min(Duration::from_secs(30));
        attempt.0 = (attempt.0 + 1).min(6);
        attempt.1 = now + delay;
    }

    pub fn ready(&mut self, key: &(String, String), now: Instant) -> bool {
        if self.0.get(key).is_some_and(|(_, retry)| *retry > now) {
            return false;
        }
        self.0.remove(key);
        true
    }
}

/// A handover covers only sessions live when the offer was made. A newer
/// local offer preserves the original endpoint but discards earlier votes.
#[derive(Debug)]
pub struct DirectionSwitch {
    pub from: Mode,
    pub target: Mode,
    pub generation: u64,
    pub peer: RelayPeerInfo,
    sessions: BTreeSet<RelaySessionId>,
    waiting: BTreeSet<RelaySessionId>,
    started: Instant,
}

impl DirectionSwitch {
    pub fn new(
        status: &RelayEngineStatus,
        from: Mode,
        target: Mode,
        generation: u64,
    ) -> Option<Self> {
        let peer = status.sessions.first()?.peer.clone();
        let sessions: BTreeSet<_> = status.sessions.iter().map(|s| s.id).collect();
        Some(Self {
            from,
            target,
            generation,
            peer,
            waiting: sessions.clone(),
            sessions,
            started: Instant::now(),
        })
    }

    pub fn sessions(&self) -> impl Iterator<Item = u64> + '_ {
        self.sessions.iter().map(|id| id.0)
    }

    pub fn resolved_sessions(&self) -> impl Iterator<Item = u64> + '_ {
        self.sessions.difference(&self.waiting).map(|id| id.0)
    }

    /// If no peer accepts an offer the caller can start local teardown
    /// immediately. Partial success still allows slow peers to respond.
    pub fn offer(&mut self, driver: &mut (impl RelayDriver + ?Sized)) -> BackendResult<()> {
        let mut delivered = false;
        let mut failure = None;
        for &session in &self.waiting {
            match driver.relay_offer_mode(session, backend_mode(self.target), self.generation) {
                Ok(()) => delivered = true,
                Err(error) => failure = Some(error),
            }
        }
        if !delivered {
            if let Some(error) = failure {
                self.waiting.clear();
                return Err(error);
            }
        }
        Ok(())
    }

    /// Return true once all remaining peers have voted or gone away.
    pub fn lost(&mut self, session: RelaySessionId) -> bool {
        if !self.sessions.remove(&session) {
            return false;
        }
        self.waiting.remove(&session);
        self.waiting.is_empty()
    }

    /// A missing acknowledgment must not leave the endpoint stuck forever.
    /// Recheck slow disconnects at the same bounded interval.
    pub fn expire(&mut self, now: Instant) -> bool {
        if now.saturating_duration_since(self.started) < SWITCH_TIMEOUT {
            return false;
        }
        self.waiting.clear();
        self.started = now;
        true
    }
}

pub enum Resolution {
    /// Every live participant acknowledged this generation.
    Ready,
    /// The peer initiated a change. Persist the updated configuration.
    Adopted,
    /// A newer generation confirmed the current mode.
    GenerationUpdated,
    /// This event does not complete a handover.
    Pending,
}

/// Apply a canonical or legacy resolution exactly once per participating
/// session. An unrelated or stale acknowledgment cannot complete a switch.
pub fn resolve_mode(
    pending: &mut Option<DirectionSwitch>,
    driver: &mut (impl RelayDriver + ?Sized),
    config: &mut AppConfig,
    id: RelaySessionId,
    generation: u64,
    mode: Mode,
) -> Resolution {
    if generation < config.relay_mode_generation && pending.is_none() {
        return Resolution::Pending;
    }
    if let Some(switch) = pending {
        if generation == switch.generation && switch.waiting.remove(&id) {
            switch.target = mode;
            if switch.waiting.is_empty() {
                return Resolution::Ready;
            }
        }
    } else if mode != config.relay_mode {
        let from = config.relay_mode;
        config.set_relay_mode(mode, config.relay_mode_generation.max(generation));
        let status = driver.relay_status();
        if let Some(mut switch) = DirectionSwitch::new(&status, from, mode, generation) {
            if let Some(session) = status.sessions.iter().find(|s| s.id == id) {
                switch.peer = session.peer.clone();
                switch.waiting.remove(&id);
            }
            let _ = switch.offer(driver);
            *pending = Some(switch);
        }
        return Resolution::Adopted;
    }
    if mode == config.relay_mode && generation > config.relay_mode_generation {
        config.set_relay_mode(mode, generation);
        return Resolution::GenerationUpdated;
    }
    Resolution::Pending
}

/// Retire only the old sessions and return the handover when they are gone.
/// The service uses the callback to suppress automatic reconnection.
pub fn advance_switch(
    pending: &mut Option<DirectionSwitch>,
    driver: &mut (impl RelayDriver + ?Sized),
    mut disconnecting: impl FnMut(u64),
) -> Option<DirectionSwitch> {
    let switch = pending.as_mut()?;
    if !switch.waiting.is_empty() {
        return None;
    }
    let live = driver.relay_status();
    switch
        .sessions
        .retain(|id| live.sessions.iter().any(|s| s.id == *id));
    if switch.sessions.is_empty() {
        return pending.take();
    }
    for &id in &switch.sessions {
        disconnecting(id.0);
        let _ = driver.relay_disconnect(id);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_graph_backend::{RelayDeviceKind, RelayRoles, RelaySessionStatus};

    #[derive(Default)]
    struct Driver {
        status: RelayEngineStatus,
        offered: Vec<(u64, RelayMode, u64)>,
        disconnected: Vec<u64>,
    }

    impl RelayDriver for Driver {
        fn relay_status(&self) -> RelayEngineStatus {
            self.status.clone()
        }

        fn relay_offer_mode(
            &mut self,
            id: RelaySessionId,
            mode: RelayMode,
            generation: u64,
        ) -> BackendResult<()> {
            self.offered.push((id.0, mode, generation));
            Ok(())
        }

        fn relay_disconnect(&mut self, id: RelaySessionId) -> BackendResult<()> {
            self.disconnected.push(id.0);
            Ok(())
        }
    }

    fn session(id: u64) -> RelaySessionStatus {
        let addr = SocketAddr::from(([192, 0, 2, 1], 5000 + id as u16));
        RelaySessionStatus {
            id: RelaySessionId(id),
            peer: RelayPeerInfo {
                id: format!("peer-{id}"),
                name: String::new(),
                kind: RelayDeviceKind::Other,
                addr,
            },
            roles: RelayRoles::receive_only(),
            codec: RelayCodecKind::Pcm,
            sending: false,
            receiving: true,
            transport: String::new(),
            link: String::new(),
            local_addr: None,
            remote_addr: addr,
            control_state: String::new(),
            audio_channel_state: String::new(),
            trusted: false,
            mode: None,
            flow: None,
        }
    }

    #[test]
    fn host_uses_negotiable_frames_and_both_protocols_agree_on_roles() {
        let config = AppConfig {
            relay_mode: Mode::Emitter,
            relay_frame_ms: 7,
            relay_codec: "PCM".into(),
            ..Default::default()
        };
        let host = host_request(&config, Vec::new());
        assert_eq!(host.frame_ms, 5);
        assert_eq!(host.codec, RelayCodecKind::Pcm);
        assert_eq!(host.mode.roles(), RelayRoles::emit_only());
        assert_eq!(
            config_mode(host.mode),
            direction_mode(RelayDirection::DesktopToMobile)
        );
        assert_eq!(
            direction_mode(RelayDirection::MobileToDesktop),
            Mode::Receiver
        );
        assert_eq!(
            relay_send_source("application:foo:bar"),
            RelaySendSource::Application("foo:bar".into())
        );
        assert_eq!(relay_receive_sink("manual"), RelayReceiveSink::ManualGraph);
    }

    #[test]
    fn votes_are_scoped_to_a_generation_and_teardown_waits_for_old_sessions() {
        let mut driver = Driver::default();
        driver.status.sessions = vec![session(1), session(2)];
        let mut config = AppConfig::default();
        let mut pending = DirectionSwitch::new(&driver.status, Mode::Receiver, Mode::Emitter, 7);
        pending.as_mut().unwrap().offer(&mut driver).unwrap();
        assert_eq!(driver.offered.len(), 2);
        for (id, generation) in [(1, 6), (1, 7), (1, 7), (3, 7)] {
            assert!(matches!(
                resolve_mode(
                    &mut pending,
                    &mut driver,
                    &mut config,
                    RelaySessionId(id),
                    generation,
                    Mode::Emitter
                ),
                Resolution::Pending
            ));
        }
        assert_eq!(
            pending
                .as_ref()
                .unwrap()
                .resolved_sessions()
                .collect::<Vec<_>>(),
            [1]
        );
        assert!(advance_switch(&mut pending, &mut driver, |_| panic!()).is_none());
        assert!(pending.as_mut().unwrap().lost(RelaySessionId(2)));
        driver.status.sessions = vec![session(1), session(3)];
        assert!(advance_switch(&mut pending, &mut driver, |id| assert_eq!(id, 1)).is_none());
        assert_eq!(driver.disconnected, [1]);
        driver.status.sessions.remove(0);
        let finished = advance_switch(&mut pending, &mut driver, |_| panic!()).unwrap();
        assert_eq!(finished.target, Mode::Emitter);
        assert!(pending.is_none());
    }

    #[test]
    fn remote_switch_offers_only_to_other_sessions_and_times_out_without_sleeping() {
        let mut driver = Driver::default();
        driver.status.sessions = vec![session(1), session(2)];
        let mut config = AppConfig::default();
        let mut pending = None;
        assert!(matches!(
            resolve_mode(
                &mut pending,
                &mut driver,
                &mut config,
                RelaySessionId(2),
                8,
                Mode::Emitter
            ),
            Resolution::Adopted
        ));
        assert_eq!(driver.offered, [(1, RelayMode::Emitter, 8)]);
        assert_eq!(config.relay_mode, Mode::Emitter);
        assert_eq!(config.relay_direction_generation, 8);
        let switch = pending.as_mut().unwrap();
        assert_eq!(switch.peer.id, "peer-2");
        let deadline = switch.started + SWITCH_TIMEOUT;
        assert!(!switch.expire(deadline - Duration::from_millis(1)));
        assert!(switch.expire(deadline));
        assert!(!switch.expire(deadline));
        advance_switch(&mut pending, &mut driver, |_| {});
        assert_eq!(driver.disconnected, [1, 2]);
    }

    #[test]
    fn an_old_resolution_cannot_reopen_a_finished_generation() {
        let mut driver = Driver::default();
        let mut config = AppConfig::default();
        config.set_relay_mode(Mode::Emitter, 12);
        let mut pending = None;
        assert!(matches!(
            resolve_mode(
                &mut pending,
                &mut driver,
                &mut config,
                RelaySessionId(1),
                11,
                Mode::Receiver
            ),
            Resolution::Pending
        ));
        assert_eq!(config.relay_mode, Mode::Emitter);
        assert_eq!(config.relay_mode_generation, 12);
        assert!(pending.is_none());
    }

    #[test]
    fn retry_delays_are_bounded_and_scoped_to_an_address() {
        let now = Instant::now();
        let mut retries = RetrySchedule::default();
        let key = ("one".into(), "wifi".into());
        retries.failed("one", "wifi", now);
        assert!(retries.ready(&("one".into(), "usb".into()), now));
        assert!(!retries.ready(&key, now + Duration::from_millis(499)));
        assert!(retries.ready(&key, now + Duration::from_millis(500)));
        for _ in 0..10 {
            retries.failed("one", "wifi", now);
        }
        assert!(!retries.ready(&key, now + Duration::from_secs(29)));
        assert!(retries.ready(&key, now + Duration::from_secs(30)));
        for id in 0..300 {
            retries.failed("one", &id.to_string(), now);
        }
        assert_eq!(retries.0.len(), 256);
    }
}
