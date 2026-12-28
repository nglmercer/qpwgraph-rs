//! Networked audio relay.
use super::{BackendError, BackendResult};

/// Networked audio relay (phone-as-microphone / phone-as-speaker).
///
/// Like [`super::EffectDriver`], relay support is layered beside the graph API: a
/// backend without networking keeps the default `Unsupported` answers. The
/// PipeWire backend implements it with two client-owned virtual nodes —
/// `Relay Microphone` (a Source fed by peer audio) and `Relay Speaker` (a
/// Sink whose input is transmitted to peers) — plus the [`pw_graph_relay`]
/// engine for transport.
pub use pw_graph_relay::{
    generate_device_id as relay_generate_device_id,
    netlink::{listen_bind_addr as relay_listen_bind_addr, select_links as relay_select_links},
    normalize_frame_ms as relay_normalize_frame_ms,
    pairing::{
        build_qr_payload as relay_build_qr_payload, generate_pin as relay_generate_pin,
        parse_qr_payload as relay_parse_qr_payload, QrPayload as RelayQrPayload,
    },
    qr as relay_qr, CodecKind as RelayCodecKind, DeviceKind as RelayDeviceKind,
    EngineStatus as RelayEngineStatus, LinkKind as RelayLinkKind, LocalLink as RelayLocalLink,
    PeerInfo as RelayPeerInfo, RelayDirection, RelayEvent, RelayMode, Roles as RelayRoles,
    SessionId as RelaySessionId, SessionStatus as RelaySessionStatus,
    TransportPreference as RelayTransportPreference, TrustedPeer as RelayTrustedPeer,
    FRAME_DURATIONS_MS as RELAY_FRAME_DURATIONS_MS,
};

/// Only the wire format and older peers need the direction pair.
#[cfg(any(
    all(target_os = "linux", feature = "pipewire"),
    target_os = "windows",
    test
))]
#[allow(deprecated)]
pub(crate) fn apply_relay_mode(
    config: &mut pw_graph_relay::EngineConfig,
    mode: RelayMode,
    generation: u64,
) {
    config.mode = mode;
    config.mode_generation = generation;
    config.client_roles = mode.roles();
    config.direction = match mode {
        RelayMode::Emitter => RelayDirection::DesktopToMobile,
        RelayMode::Receiver => RelayDirection::MobileToDesktop,
    };
    config.direction_generation = generation;
}

/// Parameters for starting the relay host.
#[derive(Clone)]
pub struct RelayHostRequest {
    /// Stable identity and previously enrolled credentials for this host.
    pub device_id: String,
    pub trusted_peers: Vec<RelayTrustedPeer>,
    pub trust_new_peers: bool,
    pub device_name: String,
    /// Pairing PIN clients must present.
    pub pin: String,
    /// TCP control port; 0 picks an ephemeral port.
    pub port: u16,
    pub codec: RelayCodecKind,
    pub frame_ms: u16,
    /// Preferred transport link for advertising and selection.
    pub transport: RelayTransportPreference,
    pub mode: RelayMode,
    pub mode_generation: u64,
}

#[cfg(any(
    all(target_os = "linux", feature = "pipewire"),
    target_os = "windows",
    test
))]
impl RelayHostRequest {
    pub(crate) fn into_config(self) -> pw_graph_relay::EngineConfig {
        let mut config = pw_graph_relay::EngineConfig {
            device_id: self.device_id,
            device_name: self.device_name,
            pin: self.pin,
            port: self.port,
            codec: self.codec,
            frame_ms: self.frame_ms,
            transport: self.transport,
            trusted_peers: self.trusted_peers,
            trust_new_peers: self.trust_new_peers,
            ..Default::default()
        };
        apply_relay_mode(&mut config, self.mode, self.mode_generation);
        config
    }
}

impl std::fmt::Debug for RelayHostRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RelayHostRequest")
            .field("device_id", &self.device_id)
            .field("trusted_peers", &self.trusted_peers)
            .field("trust_new_peers", &self.trust_new_peers)
            .field("device_name", &self.device_name)
            .field("pin", &"<redacted>")
            .field("port", &self.port)
            .field("codec", &self.codec)
            .field("frame_ms", &self.frame_ms)
            .field("transport", &self.transport)
            .field("mode", &self.mode)
            .field("mode_generation", &self.mode_generation)
            .finish()
    }
}

pub trait RelayDriver {
    /// Whether this backend can relay audio at all.
    fn relay_available(&self) -> bool {
        false
    }

    /// Snapshot of host/session state for the UI.
    fn relay_status(&self) -> RelayEngineStatus {
        RelayEngineStatus::default()
    }

    /// Whether the virtual relay microphone/speaker nodes currently exist.
    fn relay_devices_active(&self) -> bool {
        false
    }

    /// Start listening for peers and return the bound control port.
    fn relay_start_host(&mut self, _request: RelayHostRequest) -> BackendResult<u16> {
        Err(BackendError::unsupported(
            "audio relay is not available for this backend",
        ))
    }

    /// Stop listening while preserving sessions and virtual devices.
    fn relay_stop_host(&mut self) -> BackendResult<()> {
        Err(BackendError::unsupported(
            "audio relay is not available for this backend",
        ))
    }

    /// Start a client handshake. The returned ID identifies the attempt
    /// in subsequent events, even when the handshake fails.
    fn relay_connect_mode(
        &mut self,
        _target: std::net::SocketAddr,
        _pin: &str,
        _mode: RelayMode,
        _generation: u64,
    ) -> BackendResult<RelaySessionId> {
        Err(BackendError::unsupported(
            "audio relay is not available for this backend",
        ))
    }

    /// Reconnect using a credential obtained from an explicit pairing.
    fn relay_connect_trusted_mode(
        &mut self,
        _target: std::net::SocketAddr,
        _peer_id: &str,
        _secret: [u8; 32],
        _mode: RelayMode,
        _generation: u64,
    ) -> BackendResult<RelaySessionId> {
        Err(BackendError::unsupported(
            "trusted relay auto-connect is not available for this backend",
        ))
    }

    /// Update the stable client identity and imported credentials before a
    /// client connection is attempted.
    fn relay_configure_identity(
        &mut self,
        _device_id: String,
        _trusted_peers: Vec<RelayTrustedPeer>,
        _transport: RelayTransportPreference,
    ) -> BackendResult<()> {
        Ok(())
    }

    /// Propose a new local role for an authenticated session.
    fn relay_offer_mode(
        &mut self,
        session: RelaySessionId,
        mode: RelayMode,
        generation: u64,
    ) -> BackendResult<()> {
        let _ = (session, mode, generation);
        Err(BackendError::Unsupported(
            "audio relay mode switching is not available for this backend".into(),
        ))
    }

    fn relay_disconnect(&mut self, _session: RelaySessionId) -> BackendResult<()> {
        Err(BackendError::Unsupported(
            "audio relay is not available for this backend".into(),
        ))
    }

    /// Read a pending enrollment secret only for the durable host-store
    /// callback. The default keeps this capability unavailable on non-relay
    /// backends.
    fn relay_trusted_enrollment_secret(
        &self,
        _transaction_id: u64,
    ) -> BackendResult<Option<[u8; 32]>> {
        Err(BackendError::Unsupported(
            "trusted enrollment is not available for this backend".into(),
        ))
    }

    fn relay_accept_trusted_enrollment(&mut self, _transaction_id: u64) -> BackendResult<()> {
        Err(BackendError::Unsupported(
            "trusted enrollment is not available for this backend".into(),
        ))
    }

    fn relay_reject_trusted_enrollment(
        &mut self,
        _transaction_id: u64,
        _reason: &str,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported(
            "trusted enrollment is not available for this backend".into(),
        ))
    }

    fn relay_remove_trusted_peer(&mut self, _peer_id: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported(
            "trusted-device management is not available for this backend".into(),
        ))
    }

    /// Drain pending relay events. Call once per UI update.
    fn relay_events(&mut self) -> Vec<RelayEvent> {
        Vec::new()
    }

    fn relay_discovery_start(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported(
            "audio relay discovery is not available for this backend".into(),
        ))
    }

    fn relay_discovery_stop(&mut self) {}

    /// Forget direct USB-probe results when the tether link disappears.
    /// Backends without relay discovery keep this as a no-op.
    fn relay_discovery_usb_link_lost(&mut self) {}

    /// Whether an active USB/RNDIS/NCM relay-capable link is currently up.
    /// This is separate from `relay_local_links`, whose display fallback may
    /// include a physical interface without a carrier.
    fn relay_usb_link_present(&self) -> bool {
        false
    }

    fn relay_peers(&self) -> Vec<RelayPeerInfo> {
        Vec::new()
    }

    /// Local IPv4 links to display as relay endpoints, ranked best-first.
    /// Active links are preferred; a physical/default-interface fallback keeps
    /// the endpoint and QR visible when interface state flags are incomplete.
    fn relay_local_links(&self) -> Vec<RelayLocalLink> {
        Vec::new()
    }

    // ---- Relay playback / monitoring (spec 5,6,7,10,12,13,14) ----

    fn relay_playback_status(&self) -> RelayPlaybackStatus {
        RelayPlaybackStatus::default()
    }

    fn relay_set_playback_enabled(&mut self, _enabled: bool) -> BackendResult<()> {
        Ok(())
    }

    fn relay_set_playback_gain(&mut self, _gain: f32) -> BackendResult<()> {
        Ok(())
    }

    fn relay_set_playback_mute(&mut self, _muted: bool) -> BackendResult<()> {
        Ok(())
    }

    fn relay_set_playback_sink(&mut self, _sink: Option<String>) -> BackendResult<()> {
        Ok(())
    }

    fn relay_playback_sinks(&self) -> Vec<RelaySinkInfo> {
        Vec::new()
    }

    fn relay_ensure_playback_route(&mut self) -> BackendResult<RelayPlaybackState> {
        Ok(RelayPlaybackState::Disabled)
    }

    // ---- Generic local Emitter/Receiver routing ----

    fn relay_send_sources(&self) -> Vec<RelayEndpointInfo> {
        Vec::new()
    }

    fn relay_receive_sinks(&self) -> Vec<RelayEndpointInfo> {
        Vec::new()
    }

    fn relay_set_send_source(&mut self, _source: RelaySendSource) -> BackendResult<()> {
        Err(BackendError::Unsupported(
            "relay send-source selection is not available for this backend".into(),
        ))
    }

    fn relay_set_receive_sink(&mut self, _sink: RelayReceiveSink) -> BackendResult<()> {
        Err(BackendError::Unsupported(
            "relay receive-sink selection is not available for this backend".into(),
        ))
    }

    fn relay_ensure_local_route(
        &mut self,
        _mode: RelayMode,
    ) -> BackendResult<RelayLocalRouteState> {
        Ok(RelayLocalRouteState::default())
    }
}

/// A local source that can feed an Emitter endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelaySendSource {
    DefaultInput,
    InputDevice(String),
    DefaultOutputMonitor,
    OutputMonitor(String),
    /// Capture a live application with documented process loopback. Windows
    /// resolves the stable process selector to a PID only at activation time;
    /// the selector never contains or persists a PID. The application may be
    /// on an ordinary endpoint or on QPWGraph Virtual Output.
    Application(String),
    ManualGraph,
}

/// A local sink that can receive PCM from a Receiver endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayReceiveSink {
    DefaultOutput,
    OutputDevice(String),
    /// Render peer PCM into the optional driver's Relay Sink so third-party
    /// applications can consume it from QPWGraph Relay Microphone.
    VirtualMicrophone,
    ManualGraph,
}

/// An endpoint choice shown by the platform UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayEndpointInfo {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// Result of reconciling the qpwgraph-owned local route for one mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RelayLocalRouteState {
    pub mode: Option<RelayMode>,
    pub active: bool,
    pub source_id: Option<String>,
    pub sink_id: Option<String>,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum RelayPlaybackState {
    #[default]
    Disabled,
    WaitingForSink,
    Connected,
    Error(String),
}

impl std::fmt::Display for RelayPlaybackState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disabled => write!(f, "Disabled"),
            Self::WaitingForSink => write!(f, "Waiting for output device"),
            Self::Connected => write!(f, "Connected"),
            Self::Error(msg) => write!(f, "Error: {msg}"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RelayMeterSnapshot {
    pub input_rms: f32,
    pub input_peak: f32,
    pub output_rms: f32,
    pub output_peak: f32,
    pub input_dbfs: f32,
    pub output_dbfs: f32,
    pub peak_dbfs: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RelayPlaybackStatus {
    pub state: RelayPlaybackState,
    pub sink_name: Option<String>,
    pub gain: f32,
    pub muted: bool,
    pub enabled: bool,
    pub meters: RelayMeterSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelaySinkInfo {
    pub name: String,
    pub description: String,
    pub serial: Option<u64>,
}
