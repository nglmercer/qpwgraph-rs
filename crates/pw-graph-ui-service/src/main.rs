mod icons;

use icons::icon_data_url_with_parent;
use pw_graph_app_core::CompositeDriver;
use pw_graph_backend::{
    video::{
        ScreenCastRequest, ScreenCastSource, VideoDriver, VideoFilterRequest, VideoNodeState,
        VirtualDisplayRequest,
    },
    DemoDriver, EffectDriver, EffectNodeRequest, GraphDriver, RecorderCreateRequest,
    RecorderDriver, RecorderId, RelayDriver, RelayHostRequest, RelayReceiveSink, RelaySendSource,
    RelaySessionId,
};
use pw_graph_config::{config_path, node_layout_key, AppConfig, RelayMode as ConfigRelayMode};
use pw_graph_core::{
    decode_backend_local_id, decode_backend_namespace, Direction, EndpointMatchMode,
    EndpointResolution, EndpointSelector, Graph, LinkId, NodeAppearance, NodeId, NodeIdentity,
    NodeType, PortId, PortType,
};
use pw_graph_effects::ChannelPolicy;
use pw_graph_patchbay::{PatchConnection, Patchbay, PatchbayReconciler, ReconcileStatus};
use pw_graph_ui_protocol::{
    UiAudioState, UiCapabilities, UiEffectDescriptor, UiEffectInstance, UiEffectParameter, UiLink,
    UiNode, UiPatchbayReconcile, UiPatchbayRule, UiPort, UiRecorder, UiRecoveredRecording,
    UiRelayConnectionAttempt, UiRelayDirectionSwitch, UiRelayEndpoint, UiRelayEnrollment,
    UiRelayLocalLink, UiRelayPeer, UiRelayPlaybackStatus, UiRelayReconnectPending, UiRelaySession,
    UiRelayStatus, UiRelayTrustedPeer, UiRequest, UiScreenCastStatus, UiSettings, UiSnapshot,
    UiVideoFilter, UiVirtualDisplayStatus, UI_PROTOCOL_VERSION,
};
use pw_graph_utils::hex::{hex_decode, hex_encode};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

// Only the owner thread borrows this state. Native drivers may contain
// thread-affine handles, so socket workers exchange owned messages only.
type SharedState = Mutex<ServiceState>;
type Peers = Vec<Sender<String>>;

enum ServiceCommand {
    Subscribe(Sender<String>),
    Request {
        request: UiRequest,
        reply: Sender<String>,
    },
}

enum ServiceBackend {
    Demo(Box<DemoDriver>),
    Live(Box<CompositeDriver>),
}

impl ServiceBackend {
    fn open(demo: bool, demo_nodes: usize, native_media: bool) -> (Self, String) {
        if demo {
            let mut driver = if demo_nodes > 0 {
                DemoDriver::demo_with_node_count(demo_nodes)
            } else {
                DemoDriver::demo()
            };
            let _ = driver.refresh();
            return (Self::Demo(Box::new(driver)), "demo".to_owned());
        }
        let (mut driver, availability) = CompositeDriver::open_with_media(false, native_media);
        let _ = driver.refresh();
        let mut names = Vec::new();
        if availability.native_media {
            names.push("qpw-media");
        }
        if availability.pipewire {
            names.push("pipewire");
        }
        if availability.alsa {
            names.push("alsa");
        }
        if availability.windows_audio {
            names.push("windows-audio");
        }
        if availability.windows_midi {
            names.push("windows-midi");
        }
        let name = if names.is_empty() {
            "unavailable".to_owned()
        } else {
            names.join("+")
        };
        (Self::Live(Box::new(driver)), name)
    }

    fn backend_name(&self) -> &str {
        match self {
            Self::Demo(_) => "demo",
            Self::Live(_) => "live",
        }
    }

    fn graph(&self) -> &pw_graph_core::Graph {
        match self {
            Self::Demo(driver) => driver.graph(),
            Self::Live(driver) => driver.graph(),
        }
    }

    fn capabilities(&self) -> pw_graph_backend::BackendCapabilities {
        match self {
            Self::Demo(driver) => driver.capabilities(),
            Self::Live(driver) => driver.capabilities(),
        }
    }

    fn connect(
        &mut self,
        output: PortId,
        input: PortId,
    ) -> pw_graph_backend::BackendResult<pw_graph_core::Link> {
        match self {
            Self::Demo(driver) => driver.connect(output, input),
            Self::Live(driver) => driver.connect(output, input),
        }
    }

    fn disconnect(&mut self, link: LinkId) -> pw_graph_backend::BackendResult<pw_graph_core::Link> {
        match self {
            Self::Demo(driver) => driver.disconnect(link),
            Self::Live(driver) => driver.disconnect(link),
        }
    }

    fn is_link_mutable(&self, link: LinkId) -> bool {
        match self {
            Self::Demo(driver) => driver.is_link_mutable(link),
            Self::Live(driver) => driver.is_link_mutable(link),
        }
    }

    fn set_node_position(
        &mut self,
        node: NodeId,
        position: [f32; 2],
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.set_node_position(node, position),
            Self::Live(driver) => driver.set_node_position(node, position),
        }
    }

    fn set_node_volume(
        &mut self,
        node: NodeId,
        volume: f32,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.set_node_volume(node, volume),
            Self::Live(driver) => driver.set_node_volume(node, volume),
        }
    }

    fn set_node_mute(&mut self, node: NodeId, muted: bool) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.set_node_mute(node, muted),
            Self::Live(driver) => driver.set_node_mute(node, muted),
        }
    }

    fn node_audio_state(
        &self,
        node: NodeId,
    ) -> pw_graph_backend::BackendResult<pw_graph_backend::NodeAudioState> {
        match self {
            Self::Demo(driver) => driver.node_audio_state(node),
            Self::Live(driver) => driver.node_audio_state(node),
        }
    }

    fn node_capabilities(&self, node: NodeId) -> pw_graph_backend::NodeCapabilities {
        match self {
            Self::Demo(driver) => driver.node_capabilities(node),
            Self::Live(driver) => driver.node_capabilities(node),
        }
    }

    fn refresh_if_needed(&mut self) -> pw_graph_backend::BackendResult<Vec<pw_graph_core::Node>> {
        match self {
            Self::Demo(driver) => driver.refresh_if_needed(),
            Self::Live(driver) => driver.refresh_if_needed(),
        }
    }

    fn create_effect_node(
        &mut self,
        effect_id: &str,
        x: Option<f32>,
        y: Option<f32>,
    ) -> pw_graph_backend::BackendResult<pw_graph_backend::EffectInstance> {
        let descriptor = self
            .effect_descriptors()
            .into_iter()
            .find(|descriptor| descriptor.id == effect_id)
            .ok_or_else(|| {
                pw_graph_backend::BackendError::Native(format!("unknown effect {effect_id}"))
            })?;
        let parameters = descriptor
            .parameters
            .iter()
            .map(|parameter| (parameter.id.clone(), parameter.default))
            .collect();
        let effect_count = self.effect_instances().len();
        let request = EffectNodeRequest {
            instance_id: format!("{}-{}", effect_id, effect_count + 1),
            effect_id: effect_id.to_owned(),
            module_path: None,
            enabled: true,
            parameters,
            channel_policy: ChannelPolicy::Auto,
            position: [
                x.unwrap_or(160.0 + effect_count as f32 * 48.0),
                y.unwrap_or(120.0),
            ],
        };
        match self {
            Self::Demo(driver) => driver.create_effect_node(request),
            Self::Live(driver) => driver.create_effect_node(request),
        }
    }

    fn effect_descriptors(&self) -> Vec<pw_graph_effects::EffectDescriptor> {
        match self {
            Self::Demo(driver) => driver.effect_descriptors(),
            Self::Live(driver) => driver.effect_descriptors(),
        }
    }

    fn effect_instances(&self) -> Vec<pw_graph_backend::EffectInstance> {
        match self {
            Self::Demo(driver) => driver.effect_instances(),
            Self::Live(driver) => driver.effect_instances(),
        }
    }

    fn effect_diagnostics(
        &self,
        instance_id: &str,
    ) -> pw_graph_backend::BackendResult<Option<String>> {
        match self {
            Self::Demo(driver) => driver.effect_diagnostics(instance_id),
            Self::Live(driver) => driver.effect_diagnostics(instance_id),
        }
    }

    fn set_effect_enabled(
        &mut self,
        instance_id: &str,
        enabled: bool,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.set_effect_enabled(instance_id, enabled),
            Self::Live(driver) => driver.set_effect_enabled(instance_id, enabled),
        }
    }

    fn set_effect_parameter(
        &mut self,
        instance_id: &str,
        parameter: &str,
        value: f32,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.set_effect_parameter(instance_id, parameter, value),
            Self::Live(driver) => driver.set_effect_parameter(instance_id, parameter, value),
        }
    }

    fn remove_effect(&mut self, instance_id: &str) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.remove_effect(instance_id),
            Self::Live(driver) => driver.remove_effect(instance_id),
        }
    }

    fn create_recorder(
        &mut self,
        x: Option<f32>,
        y: Option<f32>,
    ) -> pw_graph_backend::BackendResult<pw_graph_backend::RecorderInstance> {
        let request = RecorderCreateRequest {
            position: [x.unwrap_or(260.0), y.unwrap_or(180.0)],
            ..RecorderCreateRequest::default()
        };
        match self {
            Self::Demo(driver) => driver.create_recorder(request),
            Self::Live(driver) => driver.create_recorder(request),
        }
    }

    fn remove_recorder(&mut self, id: RecorderId) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.remove_recorder(id),
            Self::Live(driver) => driver.remove_recorder(id),
        }
    }

    fn start_recording(&mut self, id: RecorderId) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.start_recording(id),
            Self::Live(driver) => driver.start_recording(id),
        }
    }

    fn stop_recording(
        &mut self,
        id: RecorderId,
    ) -> pw_graph_backend::BackendResult<pw_graph_backend::RecorderResult> {
        match self {
            Self::Demo(driver) => driver.stop_recording(id),
            Self::Live(driver) => driver.stop_recording(id),
        }
    }

    fn discard_recording(&mut self, id: RecorderId) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.discard_recording(id),
            Self::Live(driver) => driver.discard_recording(id),
        }
    }

    fn save_recording(
        &mut self,
        id: RecorderId,
        destination: &std::path::Path,
    ) -> pw_graph_backend::BackendResult<std::path::PathBuf> {
        match self {
            Self::Demo(driver) => driver.save_recording(id, destination),
            Self::Live(driver) => driver.save_recording(id, destination),
        }
    }

    fn recorder_status(
        &self,
        id: RecorderId,
    ) -> pw_graph_backend::BackendResult<pw_graph_backend::RecorderStatus> {
        match self {
            Self::Demo(driver) => driver.recorder_status(id),
            Self::Live(driver) => driver.recorder_status(id),
        }
    }

    fn create_video_filter(
        &mut self,
        request: VideoFilterRequest,
    ) -> pw_graph_backend::BackendResult<pw_graph_backend::video::VideoFilterInstance> {
        match self {
            Self::Demo(driver) => driver.create_video_filter(request),
            Self::Live(driver) => driver.create_video_filter(request),
        }
    }

    fn remove_video_filter(&mut self, instance_id: &str) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.remove_video_filter(instance_id),
            Self::Live(driver) => driver.remove_video_filter(instance_id),
        }
    }

    fn set_video_filter_enabled(
        &mut self,
        instance_id: &str,
        enabled: bool,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.set_video_filter_enabled(instance_id, enabled),
            Self::Live(driver) => driver.set_video_filter_enabled(instance_id, enabled),
        }
    }

    fn video_filters(&self) -> Vec<pw_graph_backend::video::VideoFilterInstance> {
        match self {
            Self::Demo(driver) => driver.video_filters(),
            Self::Live(driver) => driver.video_filters(),
        }
    }

    fn video_preview(
        &self,
        instance_id: &str,
    ) -> Option<pw_graph_backend::video::VideoPreviewHandle> {
        match self {
            Self::Demo(driver) => driver.video_preview(instance_id),
            Self::Live(driver) => driver.video_preview(instance_id),
        }
    }

    fn screen_cast_preview(&self) -> Option<pw_graph_backend::video::VideoPreviewHandle> {
        match self {
            Self::Demo(driver) => driver.screen_cast_preview(),
            Self::Live(driver) => driver.screen_cast_preview(),
        }
    }

    fn screen_cast_node(&self) -> Option<NodeId> {
        match self {
            Self::Demo(driver) => driver.screen_cast_node(),
            Self::Live(driver) => driver.screen_cast_node(),
        }
    }

    fn video_node_info(&self, node: NodeId) -> Option<pw_graph_backend::video::VideoNodeInfo> {
        match self {
            Self::Demo(driver) => driver.video_node_info(node),
            Self::Live(driver) => driver.video_node_info(node),
        }
    }

    fn start_screen_cast(
        &mut self,
        request: ScreenCastRequest,
    ) -> pw_graph_backend::BackendResult<pw_graph_backend::video::ScreenCastStatus> {
        match self {
            Self::Demo(driver) => driver.start_screen_cast(request),
            Self::Live(driver) => driver.start_screen_cast(request),
        }
    }

    fn stop_screen_cast(&mut self) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.stop_screen_cast(),
            Self::Live(driver) => driver.stop_screen_cast(),
        }
    }

    fn screen_cast_status(&self) -> pw_graph_backend::video::ScreenCastStatus {
        match self {
            Self::Demo(driver) => driver.screen_cast_status(),
            Self::Live(driver) => driver.screen_cast_status(),
        }
    }

    fn create_virtual_display(
        &mut self,
        request: VirtualDisplayRequest,
    ) -> pw_graph_backend::BackendResult<pw_graph_backend::video::VirtualDisplayStatus> {
        match self {
            Self::Demo(driver) => driver.create_virtual_display(request),
            Self::Live(driver) => driver.create_virtual_display(request),
        }
    }

    fn stop_virtual_display(&mut self) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.stop_virtual_display(),
            Self::Live(driver) => driver.stop_virtual_display(),
        }
    }

    fn virtual_display_status(&self) -> pw_graph_backend::video::VirtualDisplayStatus {
        match self {
            Self::Demo(driver) => driver.virtual_display_status(),
            Self::Live(driver) => driver.virtual_display_status(),
        }
    }

    fn relay_available(&self) -> bool {
        match self {
            Self::Demo(driver) => driver.relay_available(),
            Self::Live(driver) => driver.relay_available(),
        }
    }

    fn relay_status(&self) -> pw_graph_backend::RelayEngineStatus {
        match self {
            Self::Demo(driver) => driver.relay_status(),
            Self::Live(driver) => driver.relay_status(),
        }
    }

    fn relay_devices_active(&self) -> bool {
        match self {
            Self::Demo(driver) => driver.relay_devices_active(),
            Self::Live(driver) => driver.relay_devices_active(),
        }
    }

    fn relay_start_host(
        &mut self,
        request: RelayHostRequest,
    ) -> pw_graph_backend::BackendResult<u16> {
        match self {
            Self::Demo(driver) => driver.relay_start_host(request),
            Self::Live(driver) => driver.relay_start_host(request),
        }
    }

    fn relay_stop_host(&mut self) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_stop_host(),
            Self::Live(driver) => driver.relay_stop_host(),
        }
    }

    fn relay_connect_mode(
        &mut self,
        target: SocketAddr,
        pin: &str,
        mode: pw_graph_backend::RelayMode,
        generation: u64,
    ) -> pw_graph_backend::BackendResult<RelaySessionId> {
        match self {
            Self::Demo(driver) => driver.relay_connect_mode(target, pin, mode, generation),
            Self::Live(driver) => driver.relay_connect_mode(target, pin, mode, generation),
        }
    }

    fn relay_connect_trusted_mode(
        &mut self,
        target: SocketAddr,
        peer_id: &str,
        secret: [u8; 32],
        mode: pw_graph_backend::RelayMode,
        generation: u64,
    ) -> pw_graph_backend::BackendResult<RelaySessionId> {
        match self {
            Self::Demo(driver) => {
                driver.relay_connect_trusted_mode(target, peer_id, secret, mode, generation)
            }
            Self::Live(driver) => {
                driver.relay_connect_trusted_mode(target, peer_id, secret, mode, generation)
            }
        }
    }

    fn relay_offer_mode(
        &mut self,
        session: RelaySessionId,
        mode: pw_graph_backend::RelayMode,
        generation: u64,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_offer_mode(session, mode, generation),
            Self::Live(driver) => driver.relay_offer_mode(session, mode, generation),
        }
    }

    fn relay_disconnect(&mut self, session: RelaySessionId) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_disconnect(session),
            Self::Live(driver) => driver.relay_disconnect(session),
        }
    }

    fn relay_configure_identity(
        &mut self,
        device_id: String,
        trusted_peers: Vec<pw_graph_backend::RelayTrustedPeer>,
        transport: pw_graph_backend::RelayTransportPreference,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => {
                driver.relay_configure_identity(device_id, trusted_peers, transport)
            }
            Self::Live(driver) => {
                driver.relay_configure_identity(device_id, trusted_peers, transport)
            }
        }
    }

    fn relay_trusted_enrollment_secret(
        &self,
        transaction_id: u64,
    ) -> pw_graph_backend::BackendResult<Option<[u8; 32]>> {
        match self {
            Self::Demo(driver) => driver.relay_trusted_enrollment_secret(transaction_id),
            Self::Live(driver) => driver.relay_trusted_enrollment_secret(transaction_id),
        }
    }

    fn relay_accept_trusted_enrollment(
        &mut self,
        transaction_id: u64,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_accept_trusted_enrollment(transaction_id),
            Self::Live(driver) => driver.relay_accept_trusted_enrollment(transaction_id),
        }
    }

    fn relay_reject_trusted_enrollment(
        &mut self,
        transaction_id: u64,
        reason: &str,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_reject_trusted_enrollment(transaction_id, reason),
            Self::Live(driver) => driver.relay_reject_trusted_enrollment(transaction_id, reason),
        }
    }

    fn relay_remove_trusted_peer(&mut self, peer_id: &str) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_remove_trusted_peer(peer_id),
            Self::Live(driver) => driver.relay_remove_trusted_peer(peer_id),
        }
    }

    fn relay_events(&mut self) -> Vec<pw_graph_backend::RelayEvent> {
        match self {
            Self::Demo(driver) => driver.relay_events(),
            Self::Live(driver) => driver.relay_events(),
        }
    }

    fn relay_discovery_start(&mut self) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_discovery_start(),
            Self::Live(driver) => driver.relay_discovery_start(),
        }
    }

    fn relay_discovery_stop(&mut self) {
        match self {
            Self::Demo(driver) => driver.relay_discovery_stop(),
            Self::Live(driver) => driver.relay_discovery_stop(),
        }
    }

    fn relay_discovery_usb_link_lost(&mut self) {
        match self {
            Self::Demo(driver) => driver.relay_discovery_usb_link_lost(),
            Self::Live(driver) => driver.relay_discovery_usb_link_lost(),
        }
    }

    fn relay_usb_link_present(&self) -> bool {
        match self {
            Self::Demo(driver) => driver.relay_usb_link_present(),
            Self::Live(driver) => driver.relay_usb_link_present(),
        }
    }

    fn relay_peers(&self) -> Vec<pw_graph_backend::RelayPeerInfo> {
        match self {
            Self::Demo(driver) => driver.relay_peers(),
            Self::Live(driver) => driver.relay_peers(),
        }
    }

    fn relay_local_links(&self) -> Vec<pw_graph_backend::RelayLocalLink> {
        match self {
            Self::Demo(driver) => driver.relay_local_links(),
            Self::Live(driver) => driver.relay_local_links(),
        }
    }

    fn relay_send_sources(&self) -> Vec<pw_graph_backend::RelayEndpointInfo> {
        match self {
            Self::Demo(driver) => driver.relay_send_sources(),
            Self::Live(driver) => driver.relay_send_sources(),
        }
    }

    fn relay_receive_sinks(&self) -> Vec<pw_graph_backend::RelayEndpointInfo> {
        match self {
            Self::Demo(driver) => driver.relay_receive_sinks(),
            Self::Live(driver) => driver.relay_receive_sinks(),
        }
    }

    fn relay_set_send_source(
        &mut self,
        source: RelaySendSource,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_set_send_source(source),
            Self::Live(driver) => driver.relay_set_send_source(source),
        }
    }

    fn relay_set_receive_sink(
        &mut self,
        sink: RelayReceiveSink,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_set_receive_sink(sink),
            Self::Live(driver) => driver.relay_set_receive_sink(sink),
        }
    }

    fn relay_playback_status(&self) -> pw_graph_backend::RelayPlaybackStatus {
        match self {
            Self::Demo(driver) => driver.relay_playback_status(),
            Self::Live(driver) => driver.relay_playback_status(),
        }
    }

    fn relay_set_playback_enabled(&mut self, enabled: bool) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_set_playback_enabled(enabled),
            Self::Live(driver) => driver.relay_set_playback_enabled(enabled),
        }
    }

    fn relay_set_playback_gain(&mut self, gain: f32) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_set_playback_gain(gain),
            Self::Live(driver) => driver.relay_set_playback_gain(gain),
        }
    }

    fn relay_set_playback_mute(&mut self, muted: bool) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.relay_set_playback_mute(muted),
            Self::Live(driver) => driver.relay_set_playback_mute(muted),
        }
    }

    fn as_driver(&self) -> &dyn GraphDriver {
        match self {
            Self::Demo(driver) => driver.as_ref(),
            Self::Live(driver) => driver.as_ref(),
        }
    }

    fn as_driver_mut(&mut self) -> &mut dyn GraphDriver {
        match self {
            Self::Demo(driver) => driver.as_mut(),
            Self::Live(driver) => driver.as_mut(),
        }
    }
}

#[derive(Clone, Debug)]
struct RelayConnectionAttemptState {
    target: String,
    session: u64,
    peer_id: Option<String>,
    trusted: bool,
}

#[derive(Clone, Debug)]
struct RelaySessionPeerState {
    peer_id: String,
    peer_name: String,
    peer_addr: String,
}

#[derive(Clone, Debug)]
struct RelayReconnectPendingState {
    peer_id: String,
    peer_name: String,
    peer_addr: String,
    next_retry: Instant,
}

#[derive(Clone, Debug)]
struct RelayDirectionSwitchState {
    from: ConfigRelayMode,
    target: ConfigRelayMode,
    generation: u64,
    sessions: BTreeSet<u64>,
    resolved_sessions: BTreeSet<u64>,
    resolved: bool,
    peer_id: Option<String>,
    peer_name: Option<String>,
    peer_addr: Option<String>,
    started_at: Instant,
}

const RELAY_DIRECTION_SWITCH_TIMEOUT: Duration = Duration::from_secs(5);
const RELAY_RECONNECT_RETRY_INTERVAL: Duration = Duration::from_secs(5);

struct ServiceState {
    backend: ServiceBackend,
    patchbay: Patchbay,
    patchbay_path: Option<std::path::PathBuf>,
    reconciler: PatchbayReconciler,
    patchbay_activated: bool,
    graph_generation: u64,
    last_snapshot_fingerprint: Option<u64>,
    recorder_nodes: BTreeMap<RecorderId, NodeId>,
    config: AppConfig,
    config_path: Option<std::path::PathBuf>,
    meter_cache: BTreeMap<NodeId, pw_graph_backend::AudioMeter>,
    last_meter_fingerprint: u64,
    last_meter_broadcast: Instant,
    relay_discovery_active: bool,
    relay_pending_enrollment: Option<UiRelayEnrollment>,
    relay_levels: BTreeMap<u64, f32>,
    relay_session_peers: BTreeMap<u64, RelaySessionPeerState>,
    relay_connecting: Option<RelayConnectionAttemptState>,
    relay_reconnect_pending: Option<RelayReconnectPendingState>,
    relay_direction_switch: Option<RelayDirectionSwitchState>,
    relay_manual_disconnects: BTreeSet<u64>,
    relay_trusted_candidate_failures: BTreeMap<(String, String), (u32, Instant)>,
    relay_trusted_refused: BTreeSet<(String, String)>,
    relay_trusted_auto_attempt_at: Option<Instant>,
    relay_usb_last_poll: Option<Instant>,
    relay_usb_present: bool,
    relay_usb_auto_attempted: bool,
    last_relay_status_debug: String,
}

impl ServiceState {
    fn open(demo: bool, demo_nodes: usize, native_media: bool) -> (Self, String) {
        let (mut backend, backend_name) = ServiceBackend::open(demo, demo_nodes, native_media);
        let (config, config_file) = if demo {
            (AppConfig::default(), None)
        } else {
            let path = config_path("qpwgraph-rs");
            (AppConfig::load_from(&path).unwrap_or_default(), Some(path))
        };
        let (patchbay, patchbay_path) = if demo {
            (Patchbay::new("demo"), None)
        } else {
            let (patchbay, path) = load_patchbay();
            (patchbay, Some(path))
        };
        let meter_policy = match config.audio_meters.as_str() {
            "off" | "disabled" => pw_graph_backend::MeterPolicy::Disabled,
            "always" => pw_graph_backend::MeterPolicy::Always,
            _ => pw_graph_backend::MeterPolicy::OnDemand,
        };
        let _ = backend.as_driver_mut().set_meter_policy(meter_policy);
        let mut reconciler = PatchbayReconciler::new();
        reconciler.schedule_now(Instant::now());
        let mut service = Self {
            backend,
            patchbay,
            patchbay_path,
            reconciler,
            patchbay_activated: config.patchbay_activated,
            graph_generation: 0,
            last_snapshot_fingerprint: None,
            recorder_nodes: BTreeMap::new(),
            config,
            config_path: config_file,
            meter_cache: BTreeMap::new(),
            last_meter_fingerprint: 0,
            last_meter_broadcast: Instant::now(),
            relay_discovery_active: false,
            relay_pending_enrollment: None,
            relay_levels: BTreeMap::new(),
            relay_session_peers: BTreeMap::new(),
            relay_connecting: None,
            relay_reconnect_pending: None,
            relay_direction_switch: None,
            relay_manual_disconnects: BTreeSet::new(),
            relay_trusted_candidate_failures: BTreeMap::new(),
            relay_trusted_refused: BTreeSet::new(),
            relay_trusted_auto_attempt_at: None,
            relay_usb_last_poll: None,
            relay_usb_present: false,
            relay_usb_auto_attempted: false,
            last_relay_status_debug: String::new(),
        };
        if service.backend.relay_available() {
            if let Err(error) = apply_relay_preferences(&mut service) {
                eprintln!("could not apply relay route preferences: {error}");
            }
        }
        (service, backend_name)
    }

    fn snapshot(&self) -> UiSnapshot {
        snapshot_with_relay_state(
            &self.backend,
            &self.recorder_nodes,
            &self.patchbay,
            self.patchbay_activated,
            self.patchbay_path.as_deref(),
            self.reconciler.last_report(),
            &self.config,
            &self.meter_cache,
            self.relay_discovery_active,
            self.relay_pending_enrollment.clone(),
            &self.relay_levels,
            self.relay_connecting.as_ref(),
            self.relay_reconnect_pending.as_ref(),
            self.relay_direction_switch.as_ref(),
        )
    }

    fn save_config(&self) -> Result<(), String> {
        let Some(path) = &self.config_path else {
            return Ok(());
        };
        self.config
            .save_to(path)
            .map_err(|error| format!("could not save config {}: {error}", path.display()))
    }

    fn save_patchbay(&self) {
        let Some(path) = &self.patchbay_path else {
            return;
        };
        if let Err(error) = self.patchbay.save_to(path) {
            eprintln!("could not save patchbay {}: {error}", path.display());
        }
    }
}

fn select_patchbay_path(state: &mut ServiceState, path: std::path::PathBuf) {
    state.config.patchbay_dir = path.parent().map(std::path::PathBuf::from);
    state
        .config
        .recent_patchbay_paths
        .retain(|item| item != &path);
    state.config.recent_patchbay_paths.insert(0, path.clone());
    state.config.recent_patchbay_paths.truncate(8);
    state.config.patchbay_path = Some(path.clone());
    state
        .config
        .patchbay_profiles
        .insert(state.config.active_patchbay_profile.clone(), path.clone());
    state.patchbay_path = Some(path);
}

fn load_patchbay() -> (Patchbay, std::path::PathBuf) {
    let config_file = config_path("qpwgraph-rs");
    let config = AppConfig::load_from(&config_file).unwrap_or_default();
    let default_file = config_file.with_file_name("default.qpwgraph");
    let path = config
        .patchbay_profiles
        .get(&config.active_patchbay_profile)
        .cloned()
        .or_else(|| config.patchbay_path.clone())
        .unwrap_or(default_file);
    let patchbay = match Patchbay::load_from(&path) {
        Ok(patchbay) => patchbay,
        Err(error) if path.exists() => {
            eprintln!(
                "could not load patchbay {} ({error}); starting with an empty in-memory set",
                path.display()
            );
            Patchbay::new("default")
        }
        Err(_) => Patchbay::new("default"),
    };
    (patchbay, path)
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

fn snapshot_fingerprint(driver: &ServiceBackend) -> u64 {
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
        ((meter.rms.clamp(0.0, 1.0) * 100.0).round() as u32).hash(&mut hasher);
        ((meter.peak.clamp(0.0, 1.0) * 100.0).round() as u32).hash(&mut hasher);
        meter.available.hash(&mut hasher);
    }
    hasher.finish()
}

fn main() {
    let mut listen = "127.0.0.1:48124".to_owned();
    let mut native_media = false;
    let mut demo = false;
    let mut demo_nodes = 0usize;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo" => demo = true,
            "--native-media" => native_media = true,
            "--listen" => {
                let Some(value) = args.next() else {
                    eprintln!("--listen requires host:port");
                    std::process::exit(2);
                };
                listen = value;
            }
            "--demo-nodes" => {
                let Some(value) = args.next() else {
                    eprintln!("--demo-nodes requires a node count");
                    std::process::exit(2);
                };
                demo_nodes = value.parse().unwrap_or_else(|_| {
                    eprintln!("--demo-nodes requires a number");
                    std::process::exit(2);
                });
            }
            "--help" | "-h" => {
                println!("Usage: qpwgraph-ui-service [--demo | --native-media] [--demo-nodes 100] [--listen 127.0.0.1:48124]");
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }
    let listener = match TcpListener::bind(&listen) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("failed to bind {listen}: {error}");
            std::process::exit(1);
        }
    };
    let (service_state, backend_name) = ServiceState::open(demo, demo_nodes, native_media);
    println!("qpwgraph-ui-service listening on ws://{listen} ({backend_name} backend)");

    let (commands, incoming) = channel();
    std::thread::spawn(move || accept_clients(listener, commands, backend_name));
    service_loop(&Mutex::new(service_state), incoming);
}

fn accept_clients(listener: TcpListener, commands: Sender<ServiceCommand>, backend_name: String) {
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let commands = commands.clone();
                let backend_label = backend_name.clone();
                std::thread::spawn(move || handle_client(stream, commands, backend_label));
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => eprintln!("accept failed: {error}"),
        }
    }
}

fn service_loop(state: &SharedState, commands: Receiver<ServiceCommand>) {
    let mut peers = Peers::new();
    loop {
        // Keep the reconciliation deadline even when clients send a steady
        // stream of commands. Waiting for a socket never stalls this thread.
        let deadline = Instant::now() + Duration::from_millis(75);
        while let Some(wait) = deadline.checked_duration_since(Instant::now()) {
            match commands.recv_timeout(wait) {
                Ok(ServiceCommand::Subscribe(peer)) => peers.push(peer),
                Ok(ServiceCommand::Request { request, reply }) => {
                    respond(state, request, reply, &mut peers);
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let changed_text = {
            let mut state = state.lock().unwrap();
            let now = Instant::now();
            let before = topology_fingerprint(state.backend.graph());
            if let Err(error) = state.backend.refresh_if_needed() {
                eprintln!("backend refresh failed: {error}");
            }
            let after_refresh = topology_fingerprint(state.backend.graph());
            if before != after_refresh {
                state.graph_generation = state.graph_generation.wrapping_add(1);
                state.reconciler.mark_dirty(now);
            }

            let reconcile_result = if state.patchbay_activated {
                let service_state = &mut *state;
                let patchbay = &service_state.patchbay;
                let backend = &mut service_state.backend;
                let reconciler = &mut service_state.reconciler;
                let graph_generation = service_state.graph_generation;
                reconciler.reconcile_if_due(
                    patchbay,
                    backend.as_driver_mut(),
                    false,
                    false,
                    now,
                    graph_generation,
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

            if now.duration_since(state.last_meter_broadcast) >= Duration::from_millis(200) {
                let meter_nodes: BTreeSet<NodeId> = state
                    .backend
                    .graph()
                    .nodes
                    .values()
                    .filter(|node| {
                        node.ports.iter().any(|port| {
                            state.backend.graph().port(*port).is_some_and(|port| {
                                port.port_type == pw_graph_core::PortType::Audio
                            })
                        })
                    })
                    .map(|node| node.id)
                    .collect();
                let _ = state.backend.as_driver_mut().request_meters(&meter_nodes);
                if let Ok(meters) = state.backend.as_driver_mut().audio_meters() {
                    state.meter_cache.clear();
                    for meter in meters {
                        if meter.available {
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

            poll_relay_usb_hotplug(&mut state);
            let relay_events_changed = relay_events_pending(&mut state);
            let relay_playback = state.backend.relay_playback_status();
            let relay_status_debug = format!(
                "{:?}|{:?}|{}|{}|{}|{}|{:.2}|{:.2}|{:.2}|{:.2}|{:?}|{:?}|{:?}",
                state.backend.relay_status(),
                relay_playback.state,
                relay_playback.sink_name.as_deref().unwrap_or(""),
                relay_playback.enabled,
                relay_playback.muted,
                relay_playback.gain,
                relay_playback.meters.input_rms,
                relay_playback.meters.input_peak,
                relay_playback.meters.output_rms,
                relay_playback.meters.output_peak,
                state.relay_connecting,
                state.relay_reconnect_pending,
                state.relay_direction_switch,
            );
            let relay_changed =
                relay_events_changed || state.last_relay_status_debug != relay_status_debug;
            if relay_changed {
                state.last_relay_status_debug = relay_status_debug;
            }

            let meter_fingerprint = meter_fingerprint(&state.meter_cache);
            let meter_changed = state.last_meter_fingerprint != meter_fingerprint;
            let fingerprint = snapshot_fingerprint(&state.backend);
            if state.last_snapshot_fingerprint != Some(fingerprint)
                || relay_changed
                || (meter_changed
                    && now.duration_since(state.last_meter_broadcast) >= Duration::from_millis(200))
            {
                state.last_snapshot_fingerprint = Some(fingerprint);
                state.last_meter_fingerprint = meter_fingerprint;
                state.last_meter_broadcast = now;
                Some(
                    json!({
                        "type": "event",
                        "event": "snapshot",
                        "snapshot": state.snapshot(),
                    })
                    .to_string(),
                )
            } else {
                None
            }
        };
        if let Some(text) = changed_text {
            broadcast_text(text, &mut peers);
        }
    }
}

fn handle_client(stream: TcpStream, commands: Sender<ServiceCommand>, backend_name: String) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(20)));
    let socket = match tungstenite::accept(stream) {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("websocket handshake failed: {error}");
            return;
        }
    };
    let mut socket = socket;
    let (outgoing, incoming) = channel();
    if commands.send(ServiceCommand::Subscribe(outgoing)).is_err() {
        return;
    }

    let hello = json!({
        "type": "hello",
        "protocolVersion": UI_PROTOCOL_VERSION,
        "backend": backend_name,
    })
    .to_string();
    if !send(&mut socket, hello) {
        return;
    }

    loop {
        let message = match socket.read() {
            Ok(message) => Some(message),
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                None
            }
            Err(tungstenite::Error::ConnectionClosed) | Err(tungstenite::Error::AlreadyClosed) => {
                break;
            }
            Err(error) => {
                eprintln!("websocket read failed: {error}");
                break;
            }
        };
        if !drain_outgoing(&mut socket, &incoming) {
            break;
        }
        let Some(message) = message else {
            continue;
        };
        let Message::Text(text) = message else {
            continue;
        };
        let request = match serde_json::from_str::<UiRequest>(&text) {
            Ok(request) => request,
            Err(error) => {
                send(
                    &mut socket,
                    json!({
                        "type": "response",
                        "id": 0,
                        "ok": false,
                        "error": format!("invalid request: {error}"),
                    })
                    .to_string(),
                );
                continue;
            }
        };
        // One outstanding request per connection bounds its contribution to
        // the queue. Only this worker ever reads or writes its WebSocket.
        let (reply, response) = channel();
        if commands
            .send(ServiceCommand::Request { request, reply })
            .is_err()
        {
            break;
        }
        let Ok(text) = response.recv() else {
            break;
        };
        if !send(&mut socket, text) {
            break;
        }
    }
}

fn respond(state: &SharedState, request: UiRequest, reply: Sender<String>, peers: &mut Peers) {
    let mut response = json!({"type": "response", "id": request.id(), "ok": true});
    let result = match request {
        UiRequest::GetVideoPreview { target, .. } => {
            preview_response(state, &target).map(|(image, status)| {
                response["preview"] = json!({"image": image, "status": status});
            })
        }
        UiRequest::GetNodeDiagnostics { node, .. } => node_diagnostics_response(state, &node)
            .map(|report| response["diagnostics"] = report.into()),
        UiRequest::GetEffectDiagnostics { instance_id, .. } => {
            effect_diagnostics_response(state, &instance_id)
                .map(|report| response["diagnostics"] = report.into())
        }
        UiRequest::GetPatchbayDiagnostics { .. } => patchbay_diagnostics_response(state)
            .map(|report| response["diagnostics"] = report.into()),
        request => process_request(request, state).map(|()| {
            let mut state = state.lock().unwrap();
            response["snapshot"] = json!(state.snapshot());
            state.last_snapshot_fingerprint = Some(snapshot_fingerprint(&state.backend));
        }),
    };
    if let Err(error) = result {
        response["ok"] = false.into();
        response["error"] = error.into();
    }
    let _ = reply.send(response.to_string());
    if let Some(snapshot) = response.get("snapshot") {
        broadcast_text(
            json!({"type": "event", "event": "snapshot", "snapshot": snapshot}).to_string(),
            peers,
        );
    }
}

fn node_diagnostics_response(state: &SharedState, node_ref: &str) -> Result<String, String> {
    let node_id = parse_node(node_ref)?;
    let state = state.lock().unwrap();
    let graph = state.backend.graph();
    let node = graph
        .node(node_id)
        .ok_or_else(|| "selected node is no longer present".to_owned())?;
    let identity = node.matching_identity();
    let namespace = decode_backend_namespace(node.id.0);
    let mut report = String::new();
    let _ = writeln!(report, "Node identity diagnostics");
    let _ = writeln!(report, "graph_id={}", node.id.0);
    let _ = writeln!(report, "backend={namespace:?}");
    let _ = writeln!(
        report,
        "current_global_id={}",
        decode_backend_local_id(node.id.0)
    );
    let _ = writeln!(report, "node_type={:?}", node.node_type);
    let _ = writeln!(report, "node.name={}", node.name);
    let _ = writeln!(report, "node.description={:?}", identity.description);
    let _ = writeln!(report, "object.serial={:?}", identity.object_serial);
    let _ = writeln!(report, "client.id={:?}", identity.client_id);
    let _ = writeln!(report, "client.name={:?}", identity.client_name);
    let _ = writeln!(report, "client.api={:?}", identity.client_api);
    let _ = writeln!(report, "application.id={:?}", identity.application_id);
    let _ = writeln!(report, "application.name={:?}", identity.application_name);
    let _ = writeln!(
        report,
        "application.process.binary={:?}",
        identity.process_binary
    );
    let _ = writeln!(report, "application.process.id={:?}", identity.process_id);
    let _ = writeln!(report, "media.role={:?}", identity.media_role);
    let _ = writeln!(report, "media.name={:?}", identity.media_name);
    let _ = writeln!(report, "object.path={:?}", identity.object_path);
    let _ = writeln!(
        report,
        "effect.instance_id={:?}",
        identity.effect_instance_id
    );
    let _ = writeln!(report, "\nPorts:");
    for port_id in &node.ports {
        let Some(port) = graph.port(*port_id) else {
            continue;
        };
        let _ = writeln!(
            report,
            "  graph_id={} current_global_id={} name={} channel={:?} direction={:?} type={:?}",
            port.id.0,
            decode_backend_local_id(port.id.0),
            port.name,
            port.channel,
            port.direction,
            port.port_type,
        );
        if let Some(key) = graph.port_key(port.id) {
            let _ = writeln!(
                report,
                "    selector_resolution={}",
                graph.endpoint_resolution_explanation(&key.selector())
            );
        }
    }
    Ok(report)
}

fn patchbay_diagnostics_response(state: &SharedState) -> Result<String, String> {
    let state = state.lock().unwrap();
    Ok(state
        .patchbay
        .debug_report(state.backend.graph(), state.reconciler.last_report()))
}

fn effect_diagnostics_response(state: &SharedState, instance_id: &str) -> Result<String, String> {
    let state = state.lock().unwrap();
    if let Some(report) = state
        .backend
        .effect_diagnostics(instance_id)
        .map_err(|error| error.to_string())?
    {
        return Ok(report);
    }
    let instance = state
        .backend
        .effect_instances()
        .into_iter()
        .find(|candidate| candidate.config.instance_id == instance_id)
        .ok_or_else(|| "effect instance is no longer present".to_owned())?;
    let mut report = String::new();
    let _ = writeln!(report, "Effect diagnostics");
    let _ = writeln!(report, "instance_id={}", instance.config.instance_id);
    let _ = writeln!(report, "effect_id={}", instance.config.effect_id);
    let _ = writeln!(report, "node_id={}", instance.node_id.0);
    let _ = writeln!(report, "lifecycle={:?}", instance.lifecycle);
    let _ = writeln!(report, "health={:?}", instance.health);
    let _ = writeln!(report, "enabled={}", instance.config.enabled);
    if let Some(error) = &instance.error {
        let _ = writeln!(report, "error={error}");
    }
    if let Some(diagnostics) = &instance.diagnostics {
        let _ = writeln!(report, "\nWorker diagnostics:\n{diagnostics}");
    }
    Ok(report)
}

fn preview_response(state: &SharedState, target: &str) -> Result<(Option<String>, String), String> {
    let state = state.lock().unwrap();
    let preview = if target == "capture" {
        state.backend.screen_cast_preview()
    } else {
        state.backend.video_preview(target)
    };
    let Some(preview) = preview else {
        return Err("video preview is not available".to_owned());
    };
    let status = match preview.state() {
        pw_graph_video::preview::PreviewState::Idle => "idle".to_owned(),
        pw_graph_video::preview::PreviewState::Live => preview
            .spec()
            .map(|spec| {
                format!(
                    "{}x{}@{:.0} {}",
                    spec.width,
                    spec.height,
                    spec.fps_f64(),
                    spec.format.as_str()
                )
            })
            .unwrap_or_else(|| "live".to_owned()),
        pw_graph_video::preview::PreviewState::Ended => "ended".to_owned(),
        pw_graph_video::preview::PreviewState::Error(error) => format!("error: {error}"),
    };
    let image = preview.latest().and_then(|frame| bmp_data_url(&frame));
    Ok((image, status))
}

fn bmp_data_url(frame: &pw_graph_video::VideoFrame) -> Option<String> {
    let preview = pw_graph_video::preview::RgbaPreview::thumbnail(frame)?;
    let rgba = preview.to_bytes()?;
    let out_width = preview.width() as usize;
    let out_height = preview.height() as usize;
    let row_size = out_width.checked_mul(3)?.checked_add(3)? & !3;
    let pixel_bytes = row_size.checked_mul(out_height)?;
    let file_size = 54usize.checked_add(pixel_bytes)?;
    let mut bytes = vec![0u8; file_size];
    bytes[0..2].copy_from_slice(b"BM");
    bytes[2..6].copy_from_slice(&(file_size as u32).to_le_bytes());
    bytes[10..14].copy_from_slice(&54u32.to_le_bytes());
    bytes[14..18].copy_from_slice(&40u32.to_le_bytes());
    bytes[18..22].copy_from_slice(&(out_width as i32).to_le_bytes());
    bytes[22..26].copy_from_slice(&(out_height as i32).to_le_bytes());
    bytes[26..28].copy_from_slice(&1u16.to_le_bytes());
    bytes[28..30].copy_from_slice(&24u16.to_le_bytes());
    // Positive-height BMP stores BGR rows bottom-up with zero padding.
    let rows = bytes[54..].chunks_exact_mut(row_size);
    for (src, dst) in rgba.chunks_exact(out_width * 4).rev().zip(rows) {
        for (pixel, bgr) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<3>().0)
        {
            *bgr = [pixel[2], pixel[1], pixel[0]];
        }
    }
    Some(format!(
        "data:image/bmp;base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)
    ))
}

fn recovered_recording_at(
    state: &ServiceState,
    index: usize,
) -> Result<pw_graph_backend::router::RecoveredRecording, String> {
    let recording_root = state
        .config
        .recording_dir
        .clone()
        .unwrap_or_else(|| pw_graph_config::config_dir("qpwgraph-rs").join("recordings"));
    pw_graph_backend::router::scan_pending_recordings(
        pw_graph_backend::router::pending_recording_dir(recording_root),
    )
    .map_err(|error| error.to_string())?
    .into_iter()
    .nth(index)
    .ok_or_else(|| format!("unknown recovered recording {index}"))
}

fn resolve_named_patchbay_endpoint(
    graph: &Graph,
    node_name: &str,
    port_name: &str,
    direction: Direction,
) -> Result<(PortId, NodeType, PortType), String> {
    let selector = EndpointSelector {
        node_type: NodeType::Unknown,
        identity: NodeIdentity::with_node_name(node_name),
        port_name: port_name.to_owned(),
        channel: None,
        direction,
        port_type: PortType::Unknown,
        match_mode: EndpointMatchMode::Instance,
    };
    let resolution = graph.resolve_endpoint(&selector);
    let port_id = resolution.port_id().ok_or_else(|| match resolution {
        EndpointResolution::Ambiguous(candidates) => {
            format!("status.rule_endpoint_ambiguous|count={}", candidates.len())
        }
        _ => "status.rule_endpoint_not_found".to_owned(),
    })?;
    let port = graph
        .port(port_id)
        .ok_or_else(|| "status.rule_endpoint_not_found".to_owned())?;
    let node = graph
        .node(port.node_id)
        .ok_or_else(|| "status.rule_endpoint_not_found".to_owned())?;
    Ok((port_id, node.node_type, port.port_type))
}

fn build_patch_connection(
    graph: &Graph,
    output_node: &str,
    output_port: &str,
    input_node: &str,
    input_port: &str,
) -> Result<PatchConnection, String> {
    let output_node = output_node.trim();
    let output_port = output_port.trim();
    let input_node = input_node.trim();
    let input_port = input_port.trim();
    if output_node.is_empty()
        || output_port.is_empty()
        || input_node.is_empty()
        || input_port.is_empty()
    {
        return Err("status.rule_invalid".to_owned());
    }
    let (output_id, output_node_type, output_type) =
        resolve_named_patchbay_endpoint(graph, output_node, output_port, Direction::Source)?;
    let (input_id, input_node_type, input_type) =
        resolve_named_patchbay_endpoint(graph, input_node, input_port, Direction::Sink)?;
    if output_type != input_type
        && output_type != PortType::Unknown
        && input_type != PortType::Unknown
    {
        return Err("status.rule_endpoint_incompatible".to_owned());
    }
    Ok(PatchConnection {
        output_port: output_id,
        input_port: input_id,
        node_type: output_node_type,
        output_node_type: Some(output_node_type),
        input_node_type: Some(input_node_type),
        port_type: output_type,
        output_node: output_node.to_owned(),
        output_name: output_port.to_owned(),
        input_node: input_node.to_owned(),
        input_name: input_port.to_owned(),
        output_selector: graph.port_key(output_id).map(|key| key.selector()),
        input_selector: graph.port_key(input_id).map(|key| key.selector()),
        ..PatchConnection::default()
    })
}

fn process_request(request: UiRequest, state: &SharedState) -> Result<(), String> {
    match request {
        UiRequest::GetSnapshot { .. }
        | UiRequest::GetNodeDiagnostics { .. }
        | UiRequest::GetEffectDiagnostics { .. }
        | UiRequest::GetPatchbayDiagnostics { .. } => Ok(()),
        UiRequest::Connect {
            output_port,
            input_port,
            ..
        } => {
            let output = parse_port(&output_port)?;
            let input = parse_port(&input_port)?;
            let mut state = state.lock().unwrap();
            match state.backend.connect(output, input) {
                Ok(_) => {
                    let service_state = &mut *state;
                    let patchbay = &mut service_state.patchbay;
                    let backend = &service_state.backend;
                    patchbay.add_graph_connection(backend.graph(), output, input, false);
                    state.save_patchbay();
                    state.reconciler.schedule_now(Instant::now());
                    Ok(())
                }
                Err(error) => Err(error.to_string()),
            }
        }
        UiRequest::Disconnect { link, .. } => {
            let link = parse_link(&link)?;
            let mut state = state.lock().unwrap();
            let stable_pair = state.backend.graph().link(link).and_then(|existing| {
                state
                    .backend
                    .graph()
                    .port_key(existing.output_port)
                    .zip(state.backend.graph().port_key(existing.input_port))
            });
            state
                .backend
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
                .lock()
                .unwrap()
                .backend
                .set_node_position(node, [x, y])
                .map_err(|error| error.to_string())
        }
        UiRequest::SetVolume { node, value, .. } => {
            let node = parse_node(&node)?;
            state
                .lock()
                .unwrap()
                .backend
                .set_node_volume(node, value)
                .map_err(|error| error.to_string())
        }
        UiRequest::SetMuted { node, muted, .. } => {
            let node = parse_node(&node)?;
            state
                .lock()
                .unwrap()
                .backend
                .set_node_mute(node, muted)
                .map_err(|error| error.to_string())
        }
        UiRequest::CreateEffect {
            effect_id, x, y, ..
        } => state
            .lock()
            .unwrap()
            .backend
            .create_effect_node(&effect_id, x, y)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        UiRequest::SetEffectEnabled {
            instance_id,
            enabled,
            ..
        } => state
            .lock()
            .unwrap()
            .backend
            .set_effect_enabled(&instance_id, enabled)
            .map_err(|error| error.to_string()),
        UiRequest::SetEffectParameter {
            instance_id,
            parameter,
            value,
            ..
        } => state
            .lock()
            .unwrap()
            .backend
            .set_effect_parameter(&instance_id, &parameter, value)
            .map_err(|error| error.to_string()),
        UiRequest::RemoveEffect { instance_id, .. } => state
            .lock()
            .unwrap()
            .backend
            .remove_effect(&instance_id)
            .map_err(|error| error.to_string()),
        UiRequest::CreateRecorder { x, y, .. } => {
            let mut state = state.lock().unwrap();
            let instance = state
                .backend
                .create_recorder(x, y)
                .map_err(|error| error.to_string())?;
            state.recorder_nodes.insert(instance.id, instance.node_id);
            Ok(())
        }
        UiRequest::RemoveRecorder { recorder, .. } => {
            let recorder = parse_recorder(&recorder)?;
            let mut state = state.lock().unwrap();
            state
                .backend
                .remove_recorder(recorder)
                .map_err(|error| error.to_string())?;
            state.recorder_nodes.remove(&recorder);
            Ok(())
        }
        UiRequest::StartRecording { recorder, .. } => {
            let recorder = parse_recorder(&recorder)?;
            state
                .lock()
                .unwrap()
                .backend
                .start_recording(recorder)
                .map_err(|error| error.to_string())
        }
        UiRequest::StopRecording { recorder, .. } => {
            let recorder = parse_recorder(&recorder)?;
            state
                .lock()
                .unwrap()
                .backend
                .stop_recording(recorder)
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        UiRequest::DiscardRecording { recorder, .. } => {
            let recorder = parse_recorder(&recorder)?;
            state
                .lock()
                .unwrap()
                .backend
                .discard_recording(recorder)
                .map_err(|error| error.to_string())
        }
        UiRequest::SaveRecording { recorder, path, .. } => {
            let recorder = parse_recorder(&recorder)?;
            let path = path.map(std::path::PathBuf::from).unwrap_or_else(|| {
                std::env::temp_dir().join(format!("qpwgraph-recording-{recorder}.wav"))
            });
            state
                .lock()
                .unwrap()
                .backend
                .save_recording(recorder, &path)
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        UiRequest::SavePatchbay { path, .. } => {
            let mut state = state.lock().unwrap();
            if let Some(path) = path.filter(|path| !path.trim().is_empty()) {
                select_patchbay_path(&mut state, std::path::PathBuf::from(path));
                state.save_config()?;
            }
            state.save_patchbay();
            Ok(())
        }
        UiRequest::LoadPatchbay { path, .. } => {
            let mut state = state.lock().unwrap();
            let explicit_path = path.filter(|path| !path.trim().is_empty());
            let Some(path) = explicit_path
                .clone()
                .map(std::path::PathBuf::from)
                .or_else(|| state.patchbay_path.clone())
            else {
                return Err("demo patchbay has no file backing".to_owned());
            };
            state.patchbay = Patchbay::load_from(&path).map_err(|error| error.to_string())?;
            if explicit_path.is_some() {
                select_patchbay_path(&mut state, path);
                state.save_config()?;
            }
            state.reconciler.schedule_now(Instant::now());
            Ok(())
        }
        UiRequest::SetPatchbayDirectory { path, .. } => {
            let mut state = state.lock().unwrap();
            if path.trim().is_empty() {
                return Err("patchbay directory is empty".to_owned());
            }
            state.config.patchbay_dir = Some(std::path::PathBuf::from(path));
            state.save_config()?;
            Ok(())
        }
        UiRequest::SnapshotPatchbay { pinned, .. } => {
            let mut state = state.lock().unwrap();
            let pinned = pinned.unwrap_or(false);
            let mut patchbay = state.patchbay.clone();
            patchbay.snapshot_driver(state.backend.as_driver(), pinned);
            state.patchbay = patchbay;
            state.save_patchbay();
            state.reconciler.schedule_now(Instant::now());
            Ok(())
        }
        UiRequest::SetPatchbayActivated { activated, .. } => {
            let mut state = state.lock().unwrap();
            state.patchbay_activated = activated;
            if activated {
                state.reconciler.schedule_now(Instant::now());
            }
            Ok(())
        }
        UiRequest::SetPatchbayRulePinned { index, pinned, .. } => {
            let mut state = state.lock().unwrap();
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
        } => {
            let mut state = state.lock().unwrap();
            let connection = build_patch_connection(
                state.backend.graph(),
                &output_node,
                &output_port,
                &input_node,
                &input_port,
            )?;
            state.patchbay.connections.push(connection);
            state.save_patchbay();
            state.reconciler.schedule_now(Instant::now());
            Ok(())
        }
        UiRequest::SetPatchbayRule {
            index,
            output_node,
            output_port,
            input_node,
            input_port,
            ..
        } => {
            let mut state = state.lock().unwrap();
            if index >= state.patchbay.connections.len() {
                return Err("status.rule_not_found".to_owned());
            }
            let connection = build_patch_connection(
                state.backend.graph(),
                &output_node,
                &output_port,
                &input_node,
                &input_port,
            )?;
            let pinned = state.patchbay.connections[index].pinned;
            state.patchbay.connections[index] = PatchConnection {
                pinned,
                ..connection
            };
            state.save_patchbay();
            state.reconciler.schedule_now(Instant::now());
            Ok(())
        }
        UiRequest::RemovePatchbayRule { index, .. } => {
            let mut state = state.lock().unwrap();
            if index >= state.patchbay.connections.len() {
                return Err("status.rule_not_found".to_owned());
            }
            state.patchbay.connections.remove(index);
            state.save_patchbay();
            Ok(())
        }
        UiRequest::SavePatchbayProfile { name, .. } => {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err("profile name is empty".to_owned());
            }
            let mut state = state.lock().unwrap();
            let path = state.patchbay_path.clone().unwrap_or_else(|| {
                state
                    .config
                    .patchbay_dir
                    .clone()
                    .unwrap_or_else(|| std::path::PathBuf::from("."))
                    .join(format!("{trimmed}.qpwgraph"))
            });
            if state.patchbay_path.is_none() {
                select_patchbay_path(&mut state, path.clone());
            }
            state.patchbay.name = trimmed.to_owned();
            state.save_patchbay();
            state
                .config
                .patchbay_profiles
                .insert(trimmed.to_owned(), path.clone());
            state.config.active_patchbay_profile = trimmed.to_owned();
            if let Err(error) = state.save_config() {
                eprintln!("{error}");
            }
            Ok(())
        }
        UiRequest::LoadPatchbayProfile { name, .. } => {
            let mut state = state.lock().unwrap();
            let Some(path) = state.config.patchbay_profiles.get(name.trim()).cloned() else {
                return Err(format!("unknown patchbay profile {name}"));
            };
            let patchbay = Patchbay::load_from(&path).map_err(|error| error.to_string())?;
            state.patchbay = patchbay;
            state.patchbay_path = Some(path);
            state.config.active_patchbay_profile = name.trim().to_owned();
            state.reconciler.schedule_now(Instant::now());
            if let Err(error) = state.save_config() {
                eprintln!("{error}");
            }
            Ok(())
        }
        UiRequest::SaveRecoveredRecording { index, path, .. } => {
            let state = state.lock().unwrap();
            let recording = recovered_recording_at(&state, index)?;
            pw_graph_backend::router::copy_recording(&recording.path, std::path::Path::new(&path))
                .map_err(|error| error.to_string())?;
            Ok(())
        }
        UiRequest::DiscardRecoveredRecording { index, .. } => {
            let state = state.lock().unwrap();
            let recording = recovered_recording_at(&state, index)?;
            std::fs::remove_file(&recording.path).map_err(|error| error.to_string())
        }
        UiRequest::SaveConfig { settings, .. } => {
            let mut state = state.lock().unwrap();
            state.config.language = settings.language.clone();
            state.config.thumbnail_view = settings.thumbnail_view;
            state.config.minimap_visible = settings.minimap_visible;
            state.config.zoom = settings.zoom;
            state.config.ui_text_scale = settings.ui_text_scale;
            state.config.panel_text_scale = settings.panel_text_scale;
            state.config.node_text_scale = settings.node_text_scale;
            state.config.media_filter = settings.media_filter.clone();
            state.config.graph_search = settings.graph_search.clone();
            state.config.sort_type = settings.sort_type.clone();
            state.config.sort_order = settings.sort_order.clone();
            state.config.audio_meters = settings.audio_meters.clone();
            state.config.repel_overlapping_nodes = settings.repel_overlapping_nodes;
            state.config.connect_through_nodes = settings.connect_through_nodes;
            state.config.connect_mode = settings.connect_mode.clone();
            state.config.statusbar = settings.statusbar;
            state.config.toolbar = settings.toolbar;
            state.config.patchbay_toolbar = settings.patchbay_toolbar;
            state.config.patchbay_auto_pin = settings.patchbay_auto_pin;
            state.config.patchbay_auto_disconnect = settings.patchbay_auto_disconnect;
            state.config.patchbay_exclusive = settings.patchbay_exclusive;
            state.config.patchbay_activated = state.patchbay_activated;
            state.config.recording_save_mode = settings.recording_save_mode.clone();
            state.config.recording_filename_template = settings.recording_filename_template.clone();
            state.config.recording_format = settings.recording_format.clone();
            state.config.recording_dir = settings
                .recording_dir
                .as_ref()
                .filter(|path| !path.trim().is_empty())
                .map(std::path::PathBuf::from);
            let meter_policy = match state.config.audio_meters.as_str() {
                "off" | "disabled" => pw_graph_backend::MeterPolicy::Disabled,
                "always" => pw_graph_backend::MeterPolicy::Always,
                _ => pw_graph_backend::MeterPolicy::OnDemand,
            };
            let _ = state.backend.as_driver_mut().set_meter_policy(meter_policy);
            let mut key_counts = BTreeMap::<String, usize>::new();
            for node in state.backend.graph().nodes.values() {
                *key_counts.entry(node_layout_key(node)).or_default() += 1;
            }
            state.config.node_positions = state
                .backend
                .graph()
                .nodes
                .values()
                .map(|node| (node.id.0.to_string(), node.position))
                .collect();
            state.config.node_positions_by_name = state
                .backend
                .graph()
                .nodes
                .values()
                .filter_map(|node| {
                    let key = node_layout_key(node);
                    (key_counts.get(&key) == Some(&1)).then_some((key, node.position))
                })
                .collect();
            if let Err(error) = state.save_config() {
                eprintln!("{error}");
            }
            Ok(())
        }
        UiRequest::SetNodeAppearance {
            node,
            custom_name,
            color,
            collapsed,
            ..
        } => {
            let node_id = parse_node(&node)?;
            let mut state = state.lock().unwrap();
            let Some(graph_node) = state.backend.graph().node(node_id) else {
                return Err(format!("unknown node {node}"));
            };
            let key = node_layout_key(graph_node);
            let color = if color.trim().is_empty() {
                None
            } else {
                let hex = color.trim().trim_start_matches('#');
                if hex.len() != 6 || !hex.chars().all(|character| character.is_ascii_hexdigit()) {
                    return Err("invalid color; use #RRGGBB".to_owned());
                }
                let red = u8::from_str_radix(&hex[0..2], 16).map_err(|error| error.to_string())?;
                let green =
                    u8::from_str_radix(&hex[2..4], 16).map_err(|error| error.to_string())?;
                let blue = u8::from_str_radix(&hex[4..6], 16).map_err(|error| error.to_string())?;
                Some([red, green, blue, 255])
            };
            let existing = state
                .config
                .node_view_by_name
                .get(&key)
                .cloned()
                .unwrap_or_default();
            let appearance = NodeAppearance {
                collapsed: collapsed.unwrap_or(existing.collapsed),
                custom_name: (!custom_name.trim().is_empty())
                    .then(|| custom_name.trim().to_owned()),
                color,
            };
            if appearance == NodeAppearance::default() {
                state.config.node_view_by_name.remove(&key);
            } else {
                state.config.node_view_by_name.insert(key, appearance);
            }
            if let Err(error) = state.save_config() {
                eprintln!("{error}");
            }
            Ok(())
        }
        UiRequest::CreateVideoFilter {
            filter_id,
            crop,
            scale,
            x,
            y,
            ..
        } => {
            let params = pw_graph_video::filters::FilterParams {
                crop: crop.map(|[x, y, width, height]| pw_graph_video::filters::CropRect {
                    x,
                    y,
                    width,
                    height,
                }),
                scale: scale
                    .map(|[width, height]| pw_graph_video::filters::ScaleSize { width, height }),
            };
            let mut state = state.lock().unwrap();
            let existing = state.backend.video_filters().len() + 1;
            let request = VideoFilterRequest {
                instance_id: format!("{filter_id}-{existing}"),
                filter_id,
                params,
                position: [x.unwrap_or(260.0), y.unwrap_or(180.0)],
            };
            state
                .backend
                .create_video_filter(request)
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        UiRequest::RemoveVideoFilter { instance_id, .. } => state
            .lock()
            .unwrap()
            .backend
            .remove_video_filter(&instance_id)
            .map_err(|error| error.to_string()),
        UiRequest::SetVideoFilterEnabled {
            instance_id,
            enabled,
            ..
        } => state
            .lock()
            .unwrap()
            .backend
            .set_video_filter_enabled(&instance_id, enabled)
            .map_err(|error| error.to_string()),
        UiRequest::StartScreenCast { source, .. } => {
            let source = match source.as_str() {
                "window" => ScreenCastSource::Window,
                "virtual" => ScreenCastSource::Virtual,
                _ => ScreenCastSource::Monitor,
            };
            state
                .lock()
                .unwrap()
                .backend
                .start_screen_cast(ScreenCastRequest {
                    source,
                    show_cursor: true,
                    multiple: false,
                })
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        UiRequest::StopScreenCast { .. } => state
            .lock()
            .unwrap()
            .backend
            .stop_screen_cast()
            .map_err(|error| error.to_string()),
        UiRequest::CreateVirtualDisplay {
            width,
            height,
            refresh_hz,
            ..
        } => {
            let default = VirtualDisplayRequest::default();
            state
                .lock()
                .unwrap()
                .backend
                .create_virtual_display(VirtualDisplayRequest {
                    width: width.unwrap_or(default.width),
                    height: height.unwrap_or(default.height),
                    refresh_hz: refresh_hz.unwrap_or(default.refresh_hz),
                })
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        UiRequest::StopVirtualDisplay { .. } => state
            .lock()
            .unwrap()
            .backend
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
            let mut state = state.lock().unwrap();
            if !state.backend.relay_available() {
                return Err("audio relay is not available for this backend".into());
            }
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
                && !begin_relay_mode_switch(&mut state, ConfigRelayMode::Receiver)?
            {
                return Ok(());
            }
            start_relay_host_with_config(&mut state)
        }
        UiRequest::StopRelayHost { .. } => state
            .lock()
            .unwrap()
            .backend
            .relay_stop_host()
            .map_err(|error| error.to_string()),
        UiRequest::ConnectRelay {
            target,
            pin,
            mode: requested_mode,
            ..
        } => {
            let mut state = state.lock().unwrap();
            if !state.backend.relay_available() {
                return Err("audio relay is not available for this backend".into());
            }
            let (target, target_text, qr_pin) = parse_relay_target(&target)?;
            let requested_mode = requested_mode
                .as_deref()
                .map(|mode| {
                    ConfigRelayMode::parse(mode)
                        .ok_or_else(|| format!("invalid relay mode '{mode}'"))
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
                if mode != state.config.relay_mode && !begin_relay_mode_switch(&mut state, mode)? {
                    return Ok(());
                }
            }
            let pin = state.config.relay_client_pin.clone();
            connect_relay_endpoint(&mut state, target, target_text, Some(pin))
        }
        UiRequest::CancelRelayConnect { .. } => {
            let mut state = state.lock().unwrap();
            if let Some(attempt) = state.relay_connecting.take() {
                state.relay_manual_disconnects.insert(attempt.session);
                let _ = state
                    .backend
                    .relay_disconnect(RelaySessionId(attempt.session));
                if let Some(peer_id) = attempt.peer_id {
                    note_trusted_candidate_failure(&mut state, &peer_id, &attempt.target);
                }
            }
            if let Some(pending) = state.relay_reconnect_pending.take() {
                note_trusted_candidate_failure(&mut state, &pending.peer_id, &pending.peer_addr);
            }
            state.relay_trusted_auto_attempt_at = Some(Instant::now());
            Ok(())
        }
        UiRequest::DisconnectRelay { session, .. } => {
            let session = session
                .parse::<u64>()
                .map(RelaySessionId)
                .map_err(|_| format!("invalid relay session id: {session}"))?;
            let mut state = state.lock().unwrap();
            state.relay_manual_disconnects.insert(session.0);
            state
                .backend
                .relay_disconnect(session)
                .map_err(|error| error.to_string())
        }
        UiRequest::StartRelayDiscovery { .. } => {
            let mut state = state.lock().unwrap();
            state
                .backend
                .relay_discovery_start()
                .map_err(|error| error.to_string())?;
            state.relay_discovery_active = true;
            Ok(())
        }
        UiRequest::StopRelayDiscovery { .. } => {
            let mut state = state.lock().unwrap();
            state.backend.relay_discovery_stop();
            state.relay_discovery_active = false;
            Ok(())
        }
        UiRequest::AcceptRelayEnrollment { transaction_id, .. } => {
            let transaction_id = transaction_id
                .parse::<u64>()
                .map_err(|_| format!("invalid relay enrollment transaction: {transaction_id}"))?;
            let mut state = state.lock().unwrap();
            accept_relay_enrollment_transaction(&mut state, transaction_id)
        }
        UiRequest::RejectRelayEnrollment { transaction_id, .. } => {
            let transaction_id = transaction_id
                .parse::<u64>()
                .map_err(|_| format!("invalid relay enrollment transaction: {transaction_id}"))?;
            let mut state = state.lock().unwrap();
            state
                .backend
                .relay_reject_trusted_enrollment(transaction_id, "rejected by the local user")
                .map_err(|error| error.to_string())?;
            state.relay_pending_enrollment = None;
            Ok(())
        }
        UiRequest::RemoveRelayTrustedPeer { peer_id, .. } => {
            let mut state = state.lock().unwrap();
            state
                .backend
                .relay_remove_trusted_peer(&peer_id)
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
            ensure_relay_identity(&mut state)?;
            Ok(())
        }
        UiRequest::SetRelaySendSource { source, .. } => {
            let mut state = state.lock().unwrap();
            if !state.backend.relay_available() {
                return Err("audio relay is not available for this backend".into());
            }
            let source = source.trim().to_owned();
            if source.is_empty() {
                return Err("relay send source is required".into());
            }
            state.config.relay_send_source = source;
            state.save_config()?;
            apply_relay_preferences(&mut state)
        }
        UiRequest::SetRelayReceiveSink { sink, .. } => {
            let mut state = state.lock().unwrap();
            if !state.backend.relay_available() {
                return Err("audio relay is not available for this backend".into());
            }
            let sink = sink.trim().to_owned();
            if sink.is_empty() {
                return Err("relay receive sink is required".into());
            }
            state.config.relay_receive_sink = sink;
            state.save_config()?;
            apply_relay_preferences(&mut state)
        }
        UiRequest::SetRelayPlaybackEnabled { enabled, .. } => {
            let mut state = state.lock().unwrap();
            if !state.backend.relay_available() {
                return Err("audio relay is not available for this backend".into());
            }
            state.config.relay_playback_enabled = enabled;
            state.save_config()?;
            state
                .backend
                .relay_set_playback_enabled(enabled)
                .map_err(|error| error.to_string())
        }
        UiRequest::SetRelayPlaybackGain { gain, .. } => {
            if !gain.is_finite() {
                return Err("relay playback gain must be finite".into());
            }
            let gain = gain.clamp(0.0, 2.0);
            let mut state = state.lock().unwrap();
            if !state.backend.relay_available() {
                return Err("audio relay is not available for this backend".into());
            }
            state.config.relay_playback_gain = gain;
            state.save_config()?;
            state
                .backend
                .relay_set_playback_gain(gain)
                .map_err(|error| error.to_string())
        }
        UiRequest::SetRelayPlaybackMuted { muted, .. } => {
            let mut state = state.lock().unwrap();
            if !state.backend.relay_available() {
                return Err("audio relay is not available for this backend".into());
            }
            state.config.relay_playback_muted = muted;
            state.save_config()?;
            state
                .backend
                .relay_set_playback_mute(muted)
                .map_err(|error| error.to_string())
        }
        UiRequest::GetVideoPreview { .. } => Ok(()),
    }
}

fn parse_recorder(value: &str) -> Result<RecorderId, String> {
    value
        .parse::<u64>()
        .map_err(|_| format!("invalid recorder id: {value}"))
}

fn parse_node(value: &str) -> Result<NodeId, String> {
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

fn send(socket: &mut WebSocket<TcpStream>, text: String) -> bool {
    match socket.send(Message::text(text)) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("websocket write failed: {error}");
            false
        }
    }
}

fn drain_outgoing(socket: &mut WebSocket<TcpStream>, incoming: &Receiver<String>) -> bool {
    loop {
        match incoming.try_recv() {
            Ok(text) => {
                if !send(socket, text) {
                    return false;
                }
            }
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => return false,
        }
    }
}

fn broadcast_text(text: String, peers: &mut Peers) {
    peers.retain(|peer| peer.send(text.clone()).is_ok());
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

fn backend_relay_direction(
    direction: pw_graph_config::AudioDirection,
) -> pw_graph_backend::RelayDirection {
    match direction {
        pw_graph_config::AudioDirection::MobileToDesktop => {
            pw_graph_backend::RelayDirection::MobileToDesktop
        }
        pw_graph_config::AudioDirection::DesktopToMobile => {
            pw_graph_backend::RelayDirection::DesktopToMobile
        }
    }
}

fn relay_send_source(selector: &str) -> RelaySendSource {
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

fn relay_receive_sink(selector: &str) -> RelayReceiveSink {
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

fn apply_relay_preferences(state: &mut ServiceState) -> Result<(), String> {
    if !state.backend.relay_available() {
        return Err("audio relay is not available for this backend".into());
    }
    state
        .backend
        .relay_set_send_source(relay_send_source(&state.config.relay_send_source))
        .map_err(|error| error.to_string())?;
    state
        .backend
        .relay_set_receive_sink(relay_receive_sink(&state.config.relay_receive_sink))
        .map_err(|error| error.to_string())?;
    state
        .backend
        .relay_set_playback_enabled(state.config.relay_playback_enabled)
        .map_err(|error| error.to_string())?;
    state
        .backend
        .relay_set_playback_gain(state.config.relay_playback_gain)
        .map_err(|error| error.to_string())?;
    state
        .backend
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

fn start_relay_host_with_config(state: &mut ServiceState) -> Result<(), String> {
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
        direction: backend_relay_direction(state.config.relay_mode.audio_direction()),
        direction_generation: state.config.relay_mode_generation,
        mode: backend_relay_mode(state.config.relay_mode),
        mode_generation: state.config.relay_mode_generation,
    };
    state
        .backend
        .relay_start_host(request)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn connect_relay_endpoint(
    state: &mut ServiceState,
    target: SocketAddr,
    target_text: String,
    pin: Option<String>,
) -> Result<(), String> {
    ensure_relay_identity(state)?;
    let trusted = state
        .backend
        .relay_peers()
        .into_iter()
        .find(|peer| peer.addr == target)
        .and_then(|peer| {
            trusted_secret_for(&state.config, &peer.id).map(|secret| (peer.id, secret))
        });
    let mode = backend_relay_mode(state.config.relay_mode);
    let generation = state.config.relay_mode_generation;
    let result = if let Some((peer_id, secret)) = trusted {
        state
            .backend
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
            .relay_connect_mode(target, &pin, mode, generation)
            .map(|session| (session, None, false))
    };
    match result {
        Ok((session, peer_id, trusted)) => {
            state.relay_connecting = Some(RelayConnectionAttemptState {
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
    state.backend.relay_status().sessions.iter().any(|session| {
        (!peer.id.is_empty() && session.peer.id == peer.id) || session.peer.addr == peer.addr
    }) || state.relay_connecting.as_ref().is_some_and(|attempt| {
        attempt.peer_id.as_deref() == Some(peer.id.as_str())
            || attempt.target == peer.addr.to_string()
    })
}

fn trusted_candidate_allowed(
    state: &mut ServiceState,
    peer: &pw_graph_backend::RelayPeerInfo,
) -> bool {
    let key = (peer.id.clone(), peer.addr.to_string());
    if state.relay_trusted_refused.contains(&key) {
        return false;
    }
    let Some((_, retry_at)) = state.relay_trusted_candidate_failures.get(&key) else {
        return true;
    };
    if *retry_at <= Instant::now() {
        state.relay_trusted_candidate_failures.remove(&key);
        true
    } else {
        false
    }
}

fn note_trusted_candidate_refused(state: &mut ServiceState, peer_id: &str, address: &str) {
    if peer_id.is_empty() || address.is_empty() {
        return;
    }
    state
        .relay_trusted_refused
        .insert((peer_id.to_owned(), address.to_owned()));
}

fn clear_trusted_candidate_refused(state: &mut ServiceState, peer_id: &str, address: &str) {
    state
        .relay_trusted_refused
        .remove(&(peer_id.to_owned(), address.to_owned()));
}

fn note_trusted_candidate_failure(state: &mut ServiceState, peer_id: &str, address: &str) {
    const MAX_FAILURES: usize = 256;
    let now = Instant::now();
    let key = (peer_id.to_owned(), address.to_owned());
    if !state.relay_trusted_candidate_failures.contains_key(&key)
        && state.relay_trusted_candidate_failures.len() >= MAX_FAILURES
    {
        state
            .relay_trusted_candidate_failures
            .retain(|_, (_, retry_at)| *retry_at > now);
        if state.relay_trusted_candidate_failures.len() >= MAX_FAILURES {
            if let Some(oldest) = state
                .relay_trusted_candidate_failures
                .iter()
                .min_by_key(|(_, (_, retry_at))| *retry_at)
                .map(|(key, _)| key.clone())
            {
                state.relay_trusted_candidate_failures.remove(&oldest);
            }
        }
    }
    let count = state
        .relay_trusted_candidate_failures
        .get(&key)
        .map(|(count, _)| count.saturating_add(1))
        .unwrap_or(1)
        .min(7);
    let delay = Duration::from_millis(500u64.saturating_mul(1u64 << (count - 1)));
    state
        .relay_trusted_candidate_failures
        .insert(key, (count, now + delay.min(Duration::from_secs(30))));
}

fn trusted_candidate_rank(
    state: &ServiceState,
    peer: &pw_graph_backend::RelayPeerInfo,
) -> (u8, SocketAddr) {
    if state
        .config
        .relay_trusted_peers
        .iter()
        .find(|stored| stored.peer_id == peer.id)
        .and_then(|stored| stored.address.parse::<SocketAddr>().ok())
        == Some(peer.addr)
    {
        return (0, peer.addr);
    }
    if let IpAddr::V4(address) = peer.addr.ip() {
        let octets = address.octets();
        if (octets[0] == 192 && octets[1] == 168 && octets[2] == 42)
            || (octets[0] == 10 && octets[1] == 42)
        {
            return (1, peer.addr);
        }
        if state
            .backend
            .relay_local_links()
            .iter()
            .any(|link| link.contains(address))
        {
            return (2, peer.addr);
        }
    }
    (3, peer.addr)
}

fn connection_refused(error: &str) -> bool {
    error.contains("refused")
        || error.contains("Connection refused")
        || error.contains("os error 111")
        || error.contains("unreachable")
        || error.contains("No route to host")
        || error.contains("os error 113")
        || error.contains("os error 101")
        || error.contains("os error 10061")
        || error.contains("os error 10051")
}

fn connect_trusted_peer(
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
        state.relay_trusted_auto_attempt_at = Some(Instant::now());
    }
    if session_or_attempt_for_peer(state, peer) {
        return true;
    }
    if ensure_relay_identity(state).is_err() {
        return true;
    }
    let mode = preferred_mode_for_peer(&state.config, &peer.id);
    let generation = state.config.relay_mode_generation;
    match state.backend.relay_connect_trusted_mode(
        peer.addr,
        &peer.id,
        secret,
        backend_relay_mode(mode),
        generation,
    ) {
        Ok(session) => {
            remember_preferred_mode(state, &peer.id, mode);
            state.relay_connecting = Some(RelayConnectionAttemptState {
                target: peer.addr.to_string(),
                session: session.0,
                peer_id: Some(peer.id.clone()),
                trusted: true,
            });
        }
        Err(error) => {
            let error = error.to_string();
            if automatic {
                note_trusted_candidate_failure(state, &peer.id, &peer.addr.to_string());
                if connection_refused(&error) {
                    note_trusted_candidate_refused(state, &peer.id, &peer.addr.to_string());
                }
            }
            eprintln!("trusted relay connect failed: {error}");
        }
    }
    true
}

fn begin_relay_mode_switch(
    state: &mut ServiceState,
    target: ConfigRelayMode,
) -> Result<bool, String> {
    if state.config.relay_mode == target {
        return Ok(true);
    }
    let status = state.backend.relay_status();
    let live_sessions = status
        .sessions
        .iter()
        .map(|session| session.id.0)
        .collect::<BTreeSet<_>>();
    if live_sessions.is_empty() {
        if let Some(attempt) = state.relay_connecting.take() {
            state.relay_manual_disconnects.insert(attempt.session);
            let _ = state
                .backend
                .relay_disconnect(RelaySessionId(attempt.session));
        }
        if state.config.relay_mode == ConfigRelayMode::Receiver
            && target == ConfigRelayMode::Emitter
            && status.host_active
        {
            let _ = state.backend.relay_stop_host();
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
    let switch = if let Some(switch) = state.relay_direction_switch.as_mut() {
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
        match state.backend.relay_offer_mode(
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
        state.relay_direction_switch = Some(switch);
        advance_relay_direction_switch(state);
        if let Some(error) = last_error {
            eprintln!("relay mode offer failed; falling back to local switch: {error}");
        }
    } else {
        state.relay_direction_switch = Some(switch);
    }
    Ok(false)
}

fn advance_relay_direction_switch(state: &mut ServiceState) {
    let live = state
        .backend
        .relay_status()
        .sessions
        .into_iter()
        .map(|session| session.id.0)
        .collect::<BTreeSet<_>>();
    let mut disconnect = Vec::new();
    let mut finish = None;
    let mut take_switch = false;
    if let Some(switch) = state.relay_direction_switch.as_mut() {
        switch.sessions.retain(|session| live.contains(session));
        if switch.resolved {
            disconnect.extend(switch.sessions.iter().copied());
            take_switch = switch.sessions.is_empty();
        }
    }
    if take_switch {
        finish = state.relay_direction_switch.take();
    }
    for session in disconnect {
        state.relay_manual_disconnects.insert(session);
        let _ = state.backend.relay_disconnect(RelaySessionId(session));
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
            if state.backend.relay_status().host_active {
                let _ = state.backend.relay_stop_host();
            }
            if let Err(error) = start_relay_host_with_config(state) {
                eprintln!("could not restart relay host after mode switch: {error}");
            }
        }
        ConfigRelayMode::Emitter => {
            if state.backend.relay_status().host_active {
                let _ = state.backend.relay_stop_host();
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
                            state.relay_connecting = Some(RelayConnectionAttemptState {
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

    let status = state.backend.relay_status();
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
    state.relay_direction_switch = Some(RelayDirectionSwitchState {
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
        let _ = state.backend.relay_offer_mode(
            RelaySessionId(session),
            backend_relay_mode(mode),
            generation,
        );
    }
    advance_relay_direction_switch(state);
}

fn poll_relay_direction_switch_timeout(state: &mut ServiceState) {
    let expired = state
        .relay_direction_switch
        .as_ref()
        .is_some_and(|switch| switch.started_at.elapsed() >= RELAY_DIRECTION_SWITCH_TIMEOUT);
    if !expired {
        return;
    }
    if let Some(switch) = state.relay_direction_switch.as_mut() {
        switch.resolved = true;
        switch.resolved_sessions = switch.sessions.clone();
    }
    advance_relay_direction_switch(state);
}

fn trusted_peer_candidates(
    state: &ServiceState,
    peer_id_filter: Option<&str>,
) -> Vec<pw_graph_backend::RelayPeerInfo> {
    let mut peers = state.backend.relay_peers();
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

fn retry_pending_relay_reconnect(state: &mut ServiceState) {
    if let Some(pending) = state.relay_reconnect_pending.clone() {
        if Instant::now() < pending.next_retry || state.relay_connecting.is_some() {
            return;
        }
        if !state.config.relay_auto_connect_trusted
            || trusted_secret_for(&state.config, &pending.peer_id).is_none()
        {
            state.relay_reconnect_pending = None;
            return;
        }
        let mut peers = trusted_peer_candidates(state, Some(&pending.peer_id));
        peers.retain(|peer| {
            peer.id == pending.peer_id && trusted_secret_for(&state.config, &peer.id).is_some()
        });
        let all_refused = !peers.is_empty()
            && peers.iter().all(|peer| {
                state
                    .relay_trusted_refused
                    .contains(&(peer.id.clone(), peer.addr.to_string()))
            });
        if all_refused {
            state.relay_reconnect_pending = None;
            return;
        }
        peers.retain(|peer| trusted_candidate_allowed(state, peer));
        peers.sort_by_key(|peer| trusted_candidate_rank(state, peer));
        if let Some(peer) = peers.into_iter().next() {
            state.relay_reconnect_pending = None;
            let _ = connect_trusted_peer(state, &peer, true);
        } else if let Some(pending) = state.relay_reconnect_pending.as_mut() {
            pending.next_retry = Instant::now() + RELAY_RECONNECT_RETRY_INTERVAL;
        }
        return;
    }

    if !state.config.relay_auto_connect_trusted
        || state.relay_connecting.is_some()
        || state.backend.relay_status().sessions.iter().any(|session| {
            state
                .config
                .relay_trusted_peers
                .iter()
                .any(|trusted| trusted.peer_id == session.peer.id)
        })
        || state
            .relay_trusted_auto_attempt_at
            .is_some_and(|last| last.elapsed() < RELAY_RECONNECT_RETRY_INTERVAL)
    {
        return;
    }

    let mut peers = trusted_peer_candidates(state, None);
    peers.retain(|peer| {
        trusted_secret_for(&state.config, &peer.id).is_some()
            && trusted_candidate_allowed(state, peer)
    });
    peers.sort_by_key(|peer| trusted_candidate_rank(state, peer));
    if let Some(peer) = peers.into_iter().next() {
        let _ = connect_trusted_peer(state, &peer, true);
    }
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

#[allow(clippy::too_many_arguments)]
fn ui_relay_status(
    driver: &ServiceBackend,
    config: &AppConfig,
    discovery_active: bool,
    pending_enrollment: Option<UiRelayEnrollment>,
    levels: &BTreeMap<u64, f32>,
    connecting: Option<&RelayConnectionAttemptState>,
    reconnect_pending: Option<&RelayReconnectPendingState>,
    direction_switch: Option<&RelayDirectionSwitchState>,
) -> UiRelayStatus {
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

fn handle_relay_mode_resolved(
    state: &mut ServiceState,
    id: RelaySessionId,
    generation: u64,
    mode: ConfigRelayMode,
) {
    let mut ready = false;
    if let Some(switch) = state.relay_direction_switch.as_mut() {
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
    } else if state.relay_direction_switch.is_none() && mode != state.config.relay_mode {
        adopt_remote_relay_mode(state, id, generation, mode);
    } else if generation > state.config.relay_mode_generation && mode == state.config.relay_mode {
        state.config.relay_mode_generation = generation;
        state.config.relay_direction_generation = generation;
        if let Err(error) = state.save_config() {
            eprintln!("{error}");
        }
    }
}

fn schedule_relay_reconnect(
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
    state.relay_reconnect_pending = Some(RelayReconnectPendingState {
        peer_id,
        peer_name,
        peer_addr,
        next_retry: Instant::now() + RELAY_RECONNECT_RETRY_INTERVAL,
    });
}

fn poll_relay_usb_hotplug(state: &mut ServiceState) {
    const POLL_INTERVAL: Duration = Duration::from_secs(1);
    if state
        .relay_usb_last_poll
        .is_some_and(|last| last.elapsed() < POLL_INTERVAL)
    {
        return;
    }
    state.relay_usb_last_poll = Some(Instant::now());
    let present = state.backend.relay_usb_link_present();
    let appeared = present && !state.relay_usb_present;
    let disappeared = !present && state.relay_usb_present;
    state.relay_usb_present = present;
    if disappeared {
        state.backend.relay_discovery_usb_link_lost();
        state.relay_usb_auto_attempted = false;
    }
    if appeared {
        state.relay_usb_auto_attempted = false;
    }
    if appeared && !state.relay_usb_auto_attempted {
        state.relay_usb_auto_attempted = true;
        if !state.relay_discovery_active {
            match state.backend.relay_discovery_start() {
                Ok(()) => state.relay_discovery_active = true,
                Err(error) => eprintln!("relay USB discovery failed: {error}"),
            }
        }
    }
}

fn relay_events_pending(state: &mut ServiceState) -> bool {
    let mut changed = false;
    let runtime_before = (
        state.relay_connecting.is_some(),
        state.relay_reconnect_pending.is_some(),
        state.relay_direction_switch.is_some(),
    );
    for event in state.backend.relay_events() {
        changed = true;
        match event {
            pw_graph_backend::RelayEvent::HostStarted { .. }
            | pw_graph_backend::RelayEvent::HostStopped
            | pw_graph_backend::RelayEvent::PeerLost { .. } => {}
            pw_graph_backend::RelayEvent::PeerDiscovered { peer } => {
                clear_trusted_candidate_refused(state, &peer.id, &peer.addr.to_string());
                let pending_for_peer = state
                    .relay_reconnect_pending
                    .as_ref()
                    .is_some_and(|pending| pending.peer_id == peer.id);
                let should_auto_connect = state.config.relay_auto_connect_trusted
                    && state.relay_direction_switch.is_none()
                    && trusted_secret_for(&state.config, &peer.id).is_some();
                if should_auto_connect && (pending_for_peer || state.relay_connecting.is_none()) {
                    if pending_for_peer {
                        state.relay_reconnect_pending = None;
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
                state.relay_pending_enrollment = Some(enrollment);
                if already_trusted {
                    let _ = accept_relay_enrollment_transaction(state, transaction_id);
                }
            }
            pw_graph_backend::RelayEvent::SessionEstablished { id, peer, .. } => {
                state.relay_session_peers.insert(
                    id.0,
                    RelaySessionPeerState {
                        peer_id: peer.id.clone(),
                        peer_name: peer.name.clone(),
                        peer_addr: peer.addr.to_string(),
                    },
                );
                if state.relay_connecting.as_ref().is_some_and(|attempt| {
                    attempt.session == id.0
                        || attempt.peer_id.as_deref() == Some(peer.id.as_str())
                        || attempt.target == peer.addr.to_string()
                }) {
                    state.relay_connecting = None;
                }
                if state
                    .relay_reconnect_pending
                    .as_ref()
                    .is_some_and(|pending| pending.peer_id == peer.id)
                {
                    state.relay_reconnect_pending = None;
                }
                state.relay_manual_disconnects.remove(&id.0);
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
                state.relay_levels.remove(&id.0);
                let manual = state.relay_manual_disconnects.remove(&id.0);
                let session_peer = state.relay_session_peers.remove(&id.0);
                let mut advance_switch = false;
                if let Some(switch) = state.relay_direction_switch.as_mut() {
                    if switch.sessions.remove(&id.0) {
                        if switch.sessions.is_empty() && !switch.resolved {
                            switch.resolved = true;
                        }
                        advance_switch = switch.resolved;
                    }
                }
                if state
                    .relay_connecting
                    .as_ref()
                    .is_some_and(|attempt| attempt.session == id.0)
                {
                    if let Some(attempt) = state.relay_connecting.take() {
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
                state.relay_levels.insert(id.0, rms.clamp(0.0, 1.0));
            }
            pw_graph_backend::RelayEvent::Error { message } => {
                eprintln!("relay error: {message}");
                state.relay_connecting = None;
            }
        }
    }
    poll_relay_direction_switch_timeout(state);
    retry_pending_relay_reconnect(state);
    let runtime_after = (
        state.relay_connecting.is_some(),
        state.relay_reconnect_pending.is_some(),
        state.relay_direction_switch.is_some(),
    );
    changed || runtime_before != runtime_after
}

fn accept_relay_enrollment_transaction(
    state: &mut ServiceState,
    transaction_id: u64,
) -> Result<(), String> {
    let Some(pending) = state.relay_pending_enrollment.clone() else {
        return Err("relay enrollment transaction is not pending".into());
    };
    if pending.transaction_id != transaction_id.to_string() {
        return Err("relay enrollment transaction does not match the pending request".into());
    }
    let secret = state
        .backend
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
        .relay_accept_trusted_enrollment(transaction_id)
    {
        Ok(()) => {
            state.relay_pending_enrollment = None;
            Ok(())
        }
        Err(error) => {
            state.config = before;
            if let Err(save_error) = state.save_config() {
                eprintln!("{save_error}");
            }
            let _ = state.backend.relay_reject_trusted_enrollment(
                transaction_id,
                "trusted credential could not be accepted after persistence rollback",
            );
            Err(error.to_string())
        }
    }
}

fn parse_relay_target(raw_target: &str) -> Result<(SocketAddr, String, Option<String>), String> {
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

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn snapshot(
    driver: &ServiceBackend,
    recorder_nodes: &BTreeMap<RecorderId, NodeId>,
    patchbay: &Patchbay,
    patchbay_activated: bool,
    patchbay_path: Option<&std::path::Path>,
    reconcile_report: &pw_graph_patchbay::ReconcileReport,
    config: &AppConfig,
    meter_cache: &BTreeMap<NodeId, pw_graph_backend::AudioMeter>,
    relay_discovery_active: bool,
    relay_pending_enrollment: Option<UiRelayEnrollment>,
    relay_levels: &BTreeMap<u64, f32>,
) -> UiSnapshot {
    snapshot_with_relay_state(
        driver,
        recorder_nodes,
        patchbay,
        patchbay_activated,
        patchbay_path,
        reconcile_report,
        config,
        meter_cache,
        relay_discovery_active,
        relay_pending_enrollment,
        relay_levels,
        None,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn snapshot_with_relay_state(
    driver: &ServiceBackend,
    recorder_nodes: &BTreeMap<RecorderId, NodeId>,
    patchbay: &Patchbay,
    patchbay_activated: bool,
    patchbay_path: Option<&std::path::Path>,
    reconcile_report: &pw_graph_patchbay::ReconcileReport,
    config: &AppConfig,
    meter_cache: &BTreeMap<NodeId, pw_graph_backend::AudioMeter>,
    relay_discovery_active: bool,
    relay_pending_enrollment: Option<UiRelayEnrollment>,
    relay_levels: &BTreeMap<u64, f32>,
    relay_connecting: Option<&RelayConnectionAttemptState>,
    relay_reconnect_pending: Option<&RelayReconnectPendingState>,
    relay_direction_switch: Option<&RelayDirectionSwitchState>,
) -> UiSnapshot {
    let capabilities = driver.capabilities();
    let graph = driver.graph();
    let mut layout_key_counts = BTreeMap::<String, usize>::new();
    for node in graph.nodes.values() {
        *layout_key_counts.entry(node_layout_key(node)).or_default() += 1;
    }
    let nodes = graph
        .nodes
        .values()
        .map(|node| {
            let volume_max = driver.node_capabilities(node.id).volume_max;
            let audio = driver
                .node_audio_state(node.id)
                .map(|state| UiAudioState {
                    volume: state.volume,
                    muted: state.muted,
                    volume_readable: state.volume_readable,
                    volume_writable: state.volume_writable,
                    mute_readable: state.mute_readable,
                    mute_writable: state.mute_writable,
                    volume_max,
                    meter_rms: meter_cache
                        .get(&node.id)
                        .map(|meter| meter.rms)
                        .unwrap_or(0.0),
                    meter_peak: meter_cache
                        .get(&node.id)
                        .map(|meter| meter.peak)
                        .unwrap_or(0.0),
                })
                .unwrap_or(UiAudioState {
                    volume: None,
                    muted: None,
                    volume_readable: false,
                    volume_writable: false,
                    mute_readable: false,
                    mute_writable: false,
                    volume_max,
                    meter_rms: meter_cache
                        .get(&node.id)
                        .map(|meter| meter.rms)
                        .unwrap_or(0.0),
                    meter_peak: meter_cache
                        .get(&node.id)
                        .map(|meter| meter.peak)
                        .unwrap_or(0.0),
                });
            let ports = node
                .ports
                .iter()
                .filter_map(|id| graph.port(*id))
                .map(|port| UiPort {
                    id: port.id.0.to_string(),
                    node_id: port.node_id.0.to_string(),
                    name: port.name.clone(),
                    channel: port.channel.clone(),
                    direction: format!("{:?}", port.direction),
                    port_type: format!("{:?}", port.port_type),
                    color: port.port_type.color_hex().to_owned(),
                })
                .collect();
            let layout_key = node_layout_key(node);
            let appearance = if layout_key_counts.get(&layout_key) == Some(&1) {
                config.node_view_by_name.get(&layout_key)
            } else {
                None
            };
            UiNode {
                id: node.id.0.to_string(),
                name: node.name.clone(),
                node_type: format!("{:?}", node.node_type),
                x: node.position[0],
                y: node.position[1],
                icon_name: node.icon_name.clone(),
                icon_data_url: icon_data_url_with_parent(
                    node.icon_name.as_deref(),
                    node.identity.process_id,
                ),
                application_name: node.identity.application_name.clone(),
                process_binary: node.identity.process_binary.clone(),
                process_id: node.identity.process_id,
                collapsed: appearance.map(|value| value.collapsed).unwrap_or(false),
                custom_name: appearance.and_then(|value| value.custom_name.clone()),
                custom_color: appearance
                    .and_then(|value| value.color)
                    .map(|[red, green, blue, _]| format!("#{red:02x}{green:02x}{blue:02x}")),
                audio,
                ports,
            }
        })
        .collect();
    let links = graph
        .links
        .values()
        .map(|link| UiLink {
            id: link.id.0.to_string(),
            output_port: link.output_port.0.to_string(),
            input_port: link.input_port.0.to_string(),
            mutable: driver.is_link_mutable(link.id),
        })
        .collect();
    let effect_descriptors = driver
        .effect_descriptors()
        .into_iter()
        .map(|descriptor| UiEffectDescriptor {
            id: descriptor.id,
            name: descriptor.name,
            vendor: descriptor.vendor,
            version: descriptor.version,
            parameters: descriptor
                .parameters
                .into_iter()
                .map(|parameter| UiEffectParameter {
                    id: parameter.id,
                    name: parameter.name,
                    minimum: parameter.minimum,
                    maximum: parameter.maximum,
                    default: parameter.default,
                    unit: parameter.unit,
                })
                .collect(),
        })
        .collect();
    let effect_instances = driver
        .effect_instances()
        .into_iter()
        .map(|instance| UiEffectInstance {
            instance_id: instance.config.instance_id,
            effect_id: instance.config.effect_id,
            node_id: instance.node_id.0.to_string(),
            enabled: instance.config.enabled,
            parameters: instance.config.parameters,
            lifecycle: format!("{:?}", instance.lifecycle),
            health: format!("{:?}", instance.health),
            error: instance.error,
            diagnostics: instance.diagnostics,
        })
        .collect();
    let patchbay_rules = patchbay
        .connections
        .iter()
        .enumerate()
        .map(|(index, rule)| {
            let reconcile_rule = reconcile_report
                .rules
                .iter()
                .find(|candidate| candidate.rule_index == index);
            let (status, status_key) = reconcile_rule
                .map(|candidate| {
                    let key = match candidate.status {
                        ReconcileStatus::Satisfied => "satisfied",
                        ReconcileStatus::WaitingForEndpoint => "waiting_for_endpoint",
                        ReconcileStatus::Ambiguous => "ambiguous",
                        ReconcileStatus::Retrying => "retrying",
                        ReconcileStatus::Failed => "failed",
                    };
                    (candidate.status.label().to_owned(), key.to_owned())
                })
                .unwrap_or_else(|| ("Saved".to_owned(), "saved".to_owned()));
            let detail = reconcile_rule
                .map(|candidate| candidate.detail.clone())
                .unwrap_or_default();
            UiPatchbayRule {
                index,
                output_node: rule.output_node.clone(),
                output_port: rule.output_name.clone(),
                input_node: rule.input_node.clone(),
                input_port: rule.input_name.clone(),
                pinned: rule.pinned,
                status,
                status_key,
                detail,
            }
        })
        .collect();
    let recorders = recorder_nodes
        .iter()
        .filter_map(|(id, node_id)| {
            driver.recorder_status(*id).ok().map(|status| UiRecorder {
                id: id.to_string(),
                node_id: node_id.0.to_string(),
                state: format!("{:?}", status.state),
                writer_state: format!("{:?}", status.writer_state),
                elapsed_frames: status.elapsed_frames,
                sample_rate: status.sample_rate,
                channels: status.channels,
                dropped_frames: status.dropped_frames,
                frames_written: status.frames_written,
                file_bytes: status.file_bytes,
                temporary_path: status
                    .temporary_path
                    .map(|path| path.to_string_lossy().into_owned()),
                final_path: status
                    .final_path
                    .map(|path| path.to_string_lossy().into_owned()),
                error: status.error,
            })
        })
        .collect();
    let video_filters = driver
        .video_filters()
        .into_iter()
        .map(|filter| {
            let info = driver.video_node_info(filter.node_id);
            let state = info
                .as_ref()
                .map(|info| info.state)
                .unwrap_or(VideoNodeState::Idle);
            let counters = info.as_ref().and_then(|info| info.counters.as_ref());
            let summary = info.as_ref().map(|_info| {
                let format = counters
                    .map(|counters| {
                        if counters.width > 0 && counters.height > 0 {
                            format!(
                                "{}x{} · {} frames · {}",
                                counters.width,
                                counters.height,
                                counters.frames_processed,
                                counters.format
                            )
                        } else {
                            format!("{} frames", counters.frames_processed)
                        }
                    })
                    .unwrap_or_else(|| state.as_str().to_owned());
                format!("{} · {}", state.as_str(), format)
            });
            UiVideoFilter {
                instance_id: filter.instance_id,
                node_id: filter.node_id.0.to_string(),
                filter_id: filter.filter_id,
                enabled: state != VideoNodeState::Bypassed,
                state: state.as_str().to_owned(),
                preview_state: info
                    .as_ref()
                    .map(|info| format!("{:?}", info.preview_state))
                    .unwrap_or_else(|| "Idle".to_owned()),
                summary,
            }
        })
        .collect();
    let screen_cast_status = driver.screen_cast_status();
    let screen_cast = UiScreenCastStatus {
        state: format!("{:?}", screen_cast_status.state),
        node_id: driver.screen_cast_node().map(|node| node.0.to_string()),
        source: screen_cast_status
            .source
            .map(|source| source.as_str().to_owned()),
        error: screen_cast_status.error,
    };
    let virtual_display_status = driver.virtual_display_status();
    let virtual_display = UiVirtualDisplayStatus {
        supported: virtual_display_status.supported,
        active: virtual_display_status.active,
        error: virtual_display_status.error,
    };
    let settings = UiSettings {
        language: config.language.clone(),
        thumbnail_view: config.thumbnail_view,
        minimap_visible: config.minimap_visible,
        zoom: config.zoom,
        ui_text_scale: config.ui_text_scale,
        panel_text_scale: config.panel_text_scale,
        node_text_scale: config.node_text_scale,
        media_filter: config.media_filter.clone(),
        graph_search: config.graph_search.clone(),
        sort_type: config.sort_type.clone(),
        sort_order: config.sort_order.clone(),
        audio_meters: config.audio_meters.clone(),
        repel_overlapping_nodes: config.repel_overlapping_nodes,
        connect_through_nodes: config.connect_through_nodes,
        connect_mode: config.connect_mode.clone(),
        statusbar: config.statusbar,
        toolbar: config.toolbar,
        patchbay_toolbar: config.patchbay_toolbar,
        patchbay_auto_pin: config.patchbay_auto_pin,
        patchbay_auto_disconnect: config.patchbay_auto_disconnect,
        patchbay_exclusive: config.patchbay_exclusive,
        recording_save_mode: config.recording_save_mode.clone(),
        recording_filename_template: config.recording_filename_template.clone(),
        recording_format: config.recording_format.clone(),
        recording_dir: config
            .recording_dir
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
    };
    let recording_root = config
        .recording_dir
        .clone()
        .unwrap_or_else(|| pw_graph_config::config_dir("qpwgraph-rs").join("recordings"));
    let recovered_recordings = pw_graph_backend::router::scan_pending_recordings(
        pw_graph_backend::router::pending_recording_dir(recording_root),
    )
    .unwrap_or_default()
    .into_iter()
    .map(|recording| UiRecoveredRecording {
        path: recording.path.to_string_lossy().into_owned(),
        sample_rate: recording.header.sample_rate,
        channels: recording.header.channels,
        frames: recording.header.frames,
        file_bytes: recording.header.file_bytes,
        modified_unix_ms: recording
            .modified
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as u64),
    })
    .collect();
    let relay = ui_relay_status(
        driver,
        config,
        relay_discovery_active,
        relay_pending_enrollment,
        relay_levels,
        relay_connecting,
        relay_reconnect_pending,
        relay_direction_switch,
    );
    UiSnapshot {
        protocol_version: UI_PROTOCOL_VERSION,
        backend: driver.backend_name().to_owned(),
        capabilities: UiCapabilities {
            topology: capabilities.topology,
            connect: capabilities.connect,
            disconnect: capabilities.disconnect,
            volume: capabilities.volume,
            mute: capabilities.mute,
            meters: capabilities.meters,
            effects: capabilities.effects,
            relay: capabilities.relay,
            recorders: capabilities.recorders,
            video: capabilities.video,
        },
        nodes,
        links,
        effect_descriptors,
        effect_instances,
        recorders,
        patchbay_activated,
        patchbay_path: patchbay_path.map(|path| path.to_string_lossy().into_owned()),
        patchbay_active_profile: config.active_patchbay_profile.clone(),
        patchbay_profiles: {
            let mut profiles: Vec<_> = config.patchbay_profiles.keys().cloned().collect();
            profiles.sort();
            if !profiles
                .iter()
                .any(|name| name == &config.active_patchbay_profile)
            {
                profiles.insert(0, config.active_patchbay_profile.clone());
            }
            profiles
        },
        patchbay_recent_paths: config
            .recent_patchbay_paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        patchbay_reconcile: UiPatchbayReconcile {
            connected: reconcile_report.connected,
            already_present: reconcile_report.already_present,
            disconnected: reconcile_report.disconnected,
            warnings: reconcile_report.warnings.clone(),
        },
        patchbay_rules,
        video_filters,
        screen_cast,
        virtual_display,
        settings,
        recovered_recordings,
        relay,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn preview_bmp_uses_thumbnail_size_and_padded_bottom_up_rows() {
        use pw_graph_video::{VideoFrame, VideoPixelFormat, VideoSpec};
        let spec = VideoSpec::new(643, 5, 30, 1, VideoPixelFormat::Rgba).unwrap();
        let mut frame = VideoFrame::allocate(spec).unwrap();
        frame.bytes_mut()[..4].copy_from_slice(&[10, 20, 30, 40]);
        let bottom = 2 * 643 * 4;
        frame.bytes_mut()[bottom..bottom + 4].copy_from_slice(&[24, 42, 125, 55]);
        let data = bmp_data_url(&frame).unwrap();
        let image = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            data.strip_prefix("data:image/bmp;base64,").unwrap(),
        )
        .unwrap();
        assert_eq!(&image[..2], b"BM");
        assert_eq!(&image[18..22], &321u32.to_le_bytes());
        assert_eq!(&image[22..26], &2u32.to_le_bytes());
        assert_eq!(image.len(), 54 + 2 * 964);
        assert_eq!(&image[54..57], &[125, 42, 24]);
        assert_eq!(image[54 + 963], 0);
        assert_eq!(&image[54 + 964..57 + 964], &[30, 20, 10]);
    }

    fn test_state() -> SharedState {
        static NEXT_TEST_FILE: AtomicU64 = AtomicU64::new(0);
        let backend = ServiceBackend::Demo(Box::new(DemoDriver::demo()));
        let patchbay_path = std::env::temp_dir().join(format!(
            "qpwgraph-ui-service-test-{}-{}.json",
            std::process::id(),
            NEXT_TEST_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        Mutex::new(ServiceState {
            backend,
            patchbay: Patchbay::new("test"),
            patchbay_path: Some(patchbay_path),
            reconciler: PatchbayReconciler::new(),
            patchbay_activated: true,
            graph_generation: 0,
            last_snapshot_fingerprint: None,
            recorder_nodes: BTreeMap::new(),
            config: AppConfig::default(),
            config_path: None,
            meter_cache: BTreeMap::new(),
            last_meter_fingerprint: 0,
            last_meter_broadcast: Instant::now(),
            relay_discovery_active: false,
            relay_pending_enrollment: None,
            relay_levels: BTreeMap::new(),
            relay_session_peers: BTreeMap::new(),
            relay_connecting: None,
            relay_reconnect_pending: None,
            relay_direction_switch: None,
            relay_manual_disconnects: BTreeSet::new(),
            relay_trusted_candidate_failures: BTreeMap::new(),
            relay_trusted_refused: BTreeSet::new(),
            relay_trusted_auto_attempt_at: None,
            relay_usb_last_poll: None,
            relay_usb_present: false,
            relay_usb_auto_attempted: false,
            last_relay_status_debug: String::new(),
        })
    }

    #[test]
    fn owner_reconciles_while_idle_and_answers_client_requests() {
        let state = test_state();
        let (commands, incoming) = channel();
        let (peer, events) = channel();
        commands.send(ServiceCommand::Subscribe(peer)).unwrap();
        let client = std::thread::spawn(move || {
            let receive = |rx: &Receiver<String>| {
                let text = rx.recv_timeout(Duration::from_secs(5)).unwrap();
                serde_json::from_str::<serde_json::Value>(&text).unwrap()
            };
            let first = receive(&events);
            assert_eq!(first["event"], "snapshot");
            assert!(first["snapshot"]["nodes"].is_array());

            let ask = |request| {
                let (reply, response) = channel();
                commands
                    .send(ServiceCommand::Request { request, reply })
                    .unwrap();
                receive(&response)
            };
            let report = ask(UiRequest::GetPatchbayDiagnostics { id: 7 });
            assert_eq!(report["id"], 7);
            assert!(report["diagnostics"].is_string());
            assert!(report.get("snapshot").is_none());
            let invalid = ask(UiRequest::GetNodeDiagnostics {
                id: 8,
                node: "invalid".into(),
            });
            assert_eq!(invalid["ok"], false);
            assert_eq!(invalid["error"], "invalid node id: invalid");
            let snapshot = ask(UiRequest::GetSnapshot { id: 9 });
            assert_eq!(snapshot["ok"], true);
            assert_eq!(snapshot["id"], 9);
            assert!(snapshot["snapshot"]["nodes"].is_array());
        });
        service_loop(&state, incoming);
        client.join().unwrap();
    }

    #[test]
    fn demo_service_does_not_write_the_live_patchbay_file() {
        let (state, _) = ServiceState::open(true, 0, false);
        assert!(state.patchbay_path.is_none());
    }

    #[test]
    fn snapshot_serializes_ids_as_strings() {
        let driver = ServiceBackend::Demo(Box::new(DemoDriver::demo()));
        let snapshot = snapshot(
            &driver,
            &BTreeMap::new(),
            &Patchbay::new("test"),
            true,
            None,
            &pw_graph_patchbay::ReconcileReport::default(),
            &AppConfig::default(),
            &BTreeMap::new(),
            false,
            None,
            &BTreeMap::new(),
        );
        let json = serde_json::to_value(&snapshot).unwrap();
        assert!(json["nodes"][0]["id"].is_string());
        assert!(json["nodes"][0]["ports"][0]["id"].is_string());
    }

    #[test]
    fn snapshot_embeds_a_resolved_icon_data_url() {
        let directory =
            std::env::temp_dir().join(format!("qpwgraph-node-icon-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let icon_path = directory.join("node.png");
        std::fs::write(&icon_path, [1_u8, 2, 3]).unwrap();
        let mut graph = DemoDriver::demo().into_graph();
        let node = graph.nodes.get_mut(&NodeId(1)).unwrap();
        node.icon_name = Some(icon_path.to_string_lossy().into_owned());
        let mut driver = DemoDriver::demo();
        driver.replace_graph(graph);
        let snapshot = snapshot(
            &ServiceBackend::Demo(Box::new(driver)),
            &BTreeMap::new(),
            &Patchbay::new("test"),
            true,
            None,
            &pw_graph_patchbay::ReconcileReport::default(),
            &AppConfig::default(),
            &BTreeMap::new(),
            false,
            None,
            &BTreeMap::new(),
        );
        let icon_data_url = snapshot.nodes[0].icon_data_url.as_deref().unwrap();
        assert!(icon_data_url.starts_with("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn demo_connect_disconnect_round_trip() {
        let state = test_state();
        process_request(
            UiRequest::Connect {
                id: 1,
                output_port: "1".into(),
                input_port: "3".into(),
            },
            &state,
        )
        .unwrap();
        assert_eq!(state.lock().unwrap().backend.graph().links.len(), 1);
        assert_eq!(state.lock().unwrap().patchbay.connections.len(), 1);
        let link = state
            .lock()
            .unwrap()
            .backend
            .graph()
            .links
            .keys()
            .next()
            .unwrap()
            .0;
        process_request(
            UiRequest::Disconnect {
                id: 2,
                link: link.to_string(),
            },
            &state,
        )
        .unwrap();
        assert!(state.lock().unwrap().backend.graph().links.is_empty());
        assert!(state.lock().unwrap().patchbay.connections.is_empty());
    }

    #[test]
    fn diagnostics_reports_include_identity_and_effect_state() {
        let state = test_state();
        let node_report = node_diagnostics_response(&state, "1").unwrap();
        assert!(node_report.contains("Node identity diagnostics"));
        assert!(node_report.contains("backend="));
        assert!(node_report.contains("selector_resolution="));
        let patchbay_report = patchbay_diagnostics_response(&state).unwrap();
        assert!(patchbay_report.contains("Patchbay"));

        process_request(
            UiRequest::CreateEffect {
                id: 1,
                effect_id: "builtin.noise-gate".into(),
                x: None,
                y: None,
            },
            &state,
        )
        .unwrap();
        let instance_id = {
            let state = state.lock().unwrap();
            state.backend.effect_instances()[0]
                .config
                .instance_id
                .clone()
        };
        let effect_report = effect_diagnostics_response(&state, &instance_id).unwrap();
        assert!(effect_report.contains("Effect diagnostics"));
        assert!(effect_report.contains(&format!("instance_id={instance_id}")));
    }

    #[test]
    fn add_and_set_patchbay_rule_requests_use_stable_endpoint_names() {
        let state = test_state();
        process_request(
            UiRequest::AddPatchbayRule {
                id: 1,
                output_node: "Audio Capture".into(),
                output_port: "capture_FL".into(),
                input_node: "Audio Playback".into(),
                input_port: "playback_FL".into(),
            },
            &state,
        )
        .unwrap();
        {
            let state = state.lock().unwrap();
            assert_eq!(state.patchbay.connections.len(), 1);
            let rule = &state.patchbay.connections[0];
            assert_eq!(rule.output_node, "Audio Capture");
            assert_eq!(rule.output_name, "capture_FL");
            assert!(rule.output_selector.is_some());
            assert!(rule.input_selector.is_some());
        }
        process_request(
            UiRequest::SetPatchbayRule {
                id: 2,
                index: 0,
                output_node: "Audio Capture".into(),
                output_port: "capture_FR".into(),
                input_node: "Audio Playback".into(),
                input_port: "playback_FR".into(),
            },
            &state,
        )
        .unwrap();
        {
            let state = state.lock().unwrap();
            let rule = &state.patchbay.connections[0];
            assert_eq!(rule.output_name, "capture_FR");
            assert_eq!(rule.input_name, "playback_FR");
        }
        process_request(
            UiRequest::AddPatchbayRule {
                id: 3,
                output_node: "Audio Playback".into(),
                output_port: "playback_FL".into(),
                input_node: "Audio Capture".into(),
                input_port: "capture_FL".into(),
            },
            &state,
        )
        .unwrap_err();
    }

    #[test]
    fn effect_recorder_and_patchbay_requests_update_snapshot_state() {
        let state = test_state();
        process_request(
            UiRequest::Connect {
                id: 1,
                output_port: "1".into(),
                input_port: "3".into(),
            },
            &state,
        )
        .unwrap();
        process_request(
            UiRequest::SetPatchbayRulePinned {
                id: 2,
                index: 0,
                pinned: true,
            },
            &state,
        )
        .unwrap();
        process_request(
            UiRequest::CreateEffect {
                id: 3,
                effect_id: "builtin.noise-gate".into(),
                x: Some(240.0),
                y: Some(160.0),
            },
            &state,
        )
        .unwrap();
        process_request(
            UiRequest::CreateRecorder {
                id: 4,
                x: Some(420.0),
                y: Some(220.0),
            },
            &state,
        )
        .unwrap();

        let created_snapshot = {
            let state = state.lock().unwrap();
            snapshot(
                &state.backend,
                &state.recorder_nodes,
                &state.patchbay,
                state.patchbay_activated,
                state.patchbay_path.as_deref(),
                state.reconciler.last_report(),
                &state.config,
                &state.meter_cache,
                state.relay_discovery_active,
                state.relay_pending_enrollment.clone(),
                &state.relay_levels,
            )
        };
        assert_eq!(created_snapshot.patchbay_rules.len(), 1);
        assert!(created_snapshot.patchbay_rules[0].pinned);
        assert_eq!(created_snapshot.effect_instances.len(), 1);
        assert_eq!(created_snapshot.recorders.len(), 1);
        assert_eq!(created_snapshot.recorders[0].state, "Idle");

        process_request(
            UiRequest::StartRecording {
                id: 5,
                recorder: created_snapshot.recorders[0].id.clone(),
            },
            &state,
        )
        .unwrap();
        let snapshot = {
            let state = state.lock().unwrap();
            snapshot(
                &state.backend,
                &state.recorder_nodes,
                &state.patchbay,
                state.patchbay_activated,
                state.patchbay_path.as_deref(),
                state.reconciler.last_report(),
                &state.config,
                &state.meter_cache,
                state.relay_discovery_active,
                state.relay_pending_enrollment.clone(),
                &state.relay_levels,
            )
        };
        assert_eq!(snapshot.recorders[0].state, "Recording");
    }

    #[test]
    fn video_filter_capture_and_virtual_display_requests_update_snapshot_state() {
        let state = test_state();
        process_request(
            UiRequest::CreateVideoFilter {
                id: 1,
                filter_id: "grayscale".into(),
                crop: None,
                scale: None,
                x: Some(300.0),
                y: Some(260.0),
            },
            &state,
        )
        .unwrap();
        process_request(
            UiRequest::StartScreenCast {
                id: 2,
                source: "monitor".into(),
            },
            &state,
        )
        .unwrap();
        process_request(
            UiRequest::CreateVirtualDisplay {
                id: 3,
                width: Some(1280),
                height: Some(720),
                refresh_hz: Some(60),
            },
            &state,
        )
        .unwrap();
        let created_snapshot = {
            let state = state.lock().unwrap();
            snapshot(
                &state.backend,
                &state.recorder_nodes,
                &state.patchbay,
                state.patchbay_activated,
                state.patchbay_path.as_deref(),
                state.reconciler.last_report(),
                &state.config,
                &state.meter_cache,
                state.relay_discovery_active,
                state.relay_pending_enrollment.clone(),
                &state.relay_levels,
            )
        };
        assert_eq!(created_snapshot.video_filters.len(), 1);
        assert_eq!(created_snapshot.video_filters[0].filter_id, "grayscale");
        assert_eq!(created_snapshot.screen_cast.state, "Active");
        assert!(created_snapshot.screen_cast.node_id.is_some());
        assert_eq!(created_snapshot.virtual_display.supported, Some(true));
        assert!(created_snapshot.virtual_display.active);

        process_request(
            UiRequest::SetVideoFilterEnabled {
                id: 4,
                instance_id: created_snapshot.video_filters[0].instance_id.clone(),
                enabled: false,
            },
            &state,
        )
        .unwrap();
        process_request(UiRequest::StopScreenCast { id: 5 }, &state).unwrap();
        process_request(UiRequest::StopVirtualDisplay { id: 6 }, &state).unwrap();
        let stopped_snapshot = {
            let state = state.lock().unwrap();
            snapshot(
                &state.backend,
                &state.recorder_nodes,
                &state.patchbay,
                state.patchbay_activated,
                state.patchbay_path.as_deref(),
                state.reconciler.last_report(),
                &state.config,
                &state.meter_cache,
                state.relay_discovery_active,
                state.relay_pending_enrollment.clone(),
                &state.relay_levels,
            )
        };
        assert!(!stopped_snapshot.video_filters[0].enabled);
        assert_eq!(stopped_snapshot.screen_cast.state, "Idle");
        assert!(!stopped_snapshot.virtual_display.active);
    }

    #[test]
    fn reconciler_recreates_a_saved_link_when_the_node_returns() {
        let state = test_state();
        process_request(
            UiRequest::Connect {
                id: 1,
                output_port: "5".into(),
                input_port: "6".into(),
            },
            &state,
        )
        .unwrap();
        assert_eq!(state.lock().unwrap().patchbay.connections.len(), 1);

        let mut disappeared = DemoDriver::demo().into_graph();
        disappeared.nodes.remove(&NodeId(4));
        disappeared.ports.remove(&PortId(6));
        {
            let mut state = state.lock().unwrap();
            let ServiceBackend::Demo(driver) = &mut state.backend else {
                panic!("test uses the demo backend");
            };
            driver.replace_graph(disappeared);
        }

        let reappeared = DemoDriver::demo().into_graph();
        {
            let mut state = state.lock().unwrap();
            let ServiceBackend::Demo(driver) = &mut state.backend else {
                panic!("test uses the demo backend");
            };
            driver.replace_graph(reappeared);
        }
        assert!(state.lock().unwrap().backend.graph().links.is_empty());

        {
            let mut state = state.lock().unwrap();
            let service_state = &mut *state;
            let report = service_state
                .reconciler
                .reconcile_if_due(
                    &service_state.patchbay,
                    service_state.backend.as_driver_mut(),
                    false,
                    false,
                    Instant::now(),
                    1,
                )
                .unwrap()
                .expect("scheduled reconcile runs immediately");
            assert_eq!(report.connected, 1);
        }
        assert_eq!(state.lock().unwrap().backend.graph().links.len(), 1);
    }
    #[test]
    fn appearance_request_updates_snapshot() {
        let state = test_state();
        process_request(
            UiRequest::SetNodeAppearance {
                id: 1,
                node: "1".into(),
                custom_name: "Main capture".into(),
                color: "#112233".into(),
                collapsed: Some(true),
            },
            &state,
        )
        .unwrap();
        let state = state.lock().unwrap();
        let created_snapshot = snapshot(
            &state.backend,
            &state.recorder_nodes,
            &state.patchbay,
            state.patchbay_activated,
            state.patchbay_path.as_deref(),
            state.reconciler.last_report(),
            &state.config,
            &state.meter_cache,
            state.relay_discovery_active,
            state.relay_pending_enrollment.clone(),
            &state.relay_levels,
        );
        let node = created_snapshot
            .nodes
            .iter()
            .find(|node| node.id == "1")
            .unwrap();
        assert!(node.collapsed);
        assert_eq!(node.custom_name.as_deref(), Some("Main capture"));
        assert_eq!(node.custom_color.as_deref(), Some("#112233"));
    }

    #[test]
    fn save_config_request_captures_positions_and_preferences() {
        let state = test_state();
        process_request(
            UiRequest::MoveNode {
                id: 1,
                node: "1".into(),
                x: 432.0,
                y: 210.0,
            },
            &state,
        )
        .unwrap();
        let settings = {
            let state = state.lock().unwrap();
            let current = snapshot(
                &state.backend,
                &state.recorder_nodes,
                &state.patchbay,
                state.patchbay_activated,
                state.patchbay_path.as_deref(),
                state.reconciler.last_report(),
                &state.config,
                &state.meter_cache,
                state.relay_discovery_active,
                state.relay_pending_enrollment.clone(),
                &state.relay_levels,
            );
            pw_graph_ui_protocol::UiSettings {
                minimap_visible: true,
                zoom: 1.4,
                media_filter: "audio".into(),
                ..current.settings
            }
        };
        process_request(
            UiRequest::SaveConfig {
                id: 2,
                settings: Box::new(settings),
            },
            &state,
        )
        .unwrap();
        let state = state.lock().unwrap();
        assert!(state.config.minimap_visible);
        assert_eq!(state.config.media_filter, "audio");
        assert!(state
            .config
            .node_positions
            .values()
            .any(|position| *position == [432.0, 210.0]));
        assert!(state
            .config
            .node_positions_by_name
            .values()
            .any(|position| *position == [432.0, 210.0]));
    }
    #[test]
    fn snapshot_embeds_backend_audio_meter_levels() {
        let driver = ServiceBackend::Demo(Box::new(DemoDriver::demo()));
        let mut meters = BTreeMap::new();
        meters.insert(
            NodeId(1),
            pw_graph_backend::AudioMeter {
                node_id: NodeId(1),
                port_id: None,
                rms: 0.25,
                peak: 0.75,
                age_ms: 8,
                available: true,
            },
        );
        let created_snapshot = snapshot(
            &driver,
            &BTreeMap::new(),
            &Patchbay::new("test"),
            true,
            None,
            &pw_graph_patchbay::ReconcileReport::default(),
            &AppConfig::default(),
            &meters,
            false,
            None,
            &BTreeMap::new(),
        );
        let node = created_snapshot
            .nodes
            .iter()
            .find(|node| node.id == "1")
            .unwrap();
        assert_eq!(node.audio.meter_rms, 0.25);
        assert_eq!(node.audio.meter_peak, 0.75);
    }

    #[test]
    fn relay_qr_target_extracts_endpoint_and_pin() {
        let (target, text, pin) =
            parse_relay_target("qpw-relay://127.0.0.1:48123?pin=123456").unwrap();
        assert_eq!(target.to_string(), "127.0.0.1:48123");
        assert_eq!(text, "127.0.0.1:48123");
        assert_eq!(pin.as_deref(), Some("123456"));
    }

    #[test]
    fn relay_commands_report_unavailable_in_demo_without_generating_state() {
        let state = test_state();
        let error = process_request(
            UiRequest::StartRelayHost {
                id: 1,
                device_name: "demo".into(),
                pin: String::new(),
                port: 48123,
                codec: "opus".into(),
                frame_ms: 10,
                transport: "auto".into(),
                auto_connect_trusted: true,
            },
            &state,
        )
        .unwrap_err();
        assert!(error.contains("not available"));
        for request in [
            UiRequest::SetRelaySendSource {
                id: 2,
                source: "default-input".into(),
            },
            UiRequest::SetRelayPlaybackEnabled {
                id: 3,
                enabled: true,
            },
        ] {
            assert!(process_request(request, &state)
                .unwrap_err()
                .contains("not available"));
        }
        let state = state.lock().unwrap();
        assert!(state.config.relay_host_pin.is_empty());
        assert!(!state.backend.relay_status().host_active);
    }

    #[test]
    fn relay_endpoint_selectors_match_slint_selector_encoding() {
        assert_eq!(
            relay_send_source("default-input"),
            RelaySendSource::DefaultInput
        );
        assert_eq!(
            relay_send_source("monitor:alsa_output.pci"),
            RelaySendSource::OutputMonitor("alsa_output.pci".into())
        );
        assert_eq!(
            relay_send_source("application:stable-selector"),
            RelaySendSource::Application("stable-selector".into())
        );
        assert_eq!(
            relay_receive_sink("output:alsa_output.pci"),
            RelayReceiveSink::OutputDevice("alsa_output.pci".into())
        );
        assert_eq!(
            relay_receive_sink("virtual-microphone"),
            RelayReceiveSink::VirtualMicrophone
        );
    }

    #[test]
    fn relay_snapshot_shape_is_present_even_when_backend_is_unavailable() {
        let driver = ServiceBackend::Demo(Box::new(DemoDriver::demo()));
        let snapshot = snapshot(
            &driver,
            &BTreeMap::new(),
            &Patchbay::new("test"),
            true,
            None,
            &pw_graph_patchbay::ReconcileReport::default(),
            &AppConfig::default(),
            &BTreeMap::new(),
            false,
            None,
            &BTreeMap::new(),
        );
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["relay"]["available"], false);
        assert_eq!(json["relay"]["mode"], "receiver");
        assert_eq!(json["relay"]["sendSource"], "default-input");
        assert_eq!(json["relay"]["receiveSink"], "default-output");
        assert_eq!(json["relay"]["sendSources"][0]["id"], "default-input");
        assert_eq!(json["relay"]["receiveSinks"][0]["id"], "default-output");
        assert_eq!(json["relay"]["playback"]["state"], "disabled");
        assert!(json["relay"]["sessions"].is_array());
    }

    #[test]
    fn saving_a_demo_profile_derives_a_file_in_the_chosen_directory() {
        let (service, _) = ServiceState::open(true, 0, false);
        let state = Mutex::new(service);
        let directory =
            std::env::temp_dir().join(format!("qpwgraph-demo-profile-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        process_request(
            UiRequest::SetPatchbayDirectory {
                id: 1,
                path: directory.display().to_string(),
            },
            &state,
        )
        .unwrap();
        process_request(
            UiRequest::SavePatchbayProfile {
                id: 2,
                name: "demo-profile".into(),
            },
            &state,
        )
        .unwrap();
        let expected = directory.join("demo-profile.qpwgraph");
        let state = state.lock().unwrap();
        assert_eq!(state.patchbay_path.as_deref(), Some(expected.as_path()));
        assert!(expected.exists());
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn explicit_patchbay_save_and_load_paths_update_file_state() {
        let state = test_state();
        let directory =
            std::env::temp_dir().join(format!("qpwgraph-patchbay-picker-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("chosen.qpwgraph");
        process_request(
            UiRequest::SavePatchbay {
                id: 31,
                path: Some(path.display().to_string()),
            },
            &state,
        )
        .unwrap();
        {
            let state = state.lock().unwrap();
            assert_eq!(state.patchbay_path.as_deref(), Some(path.as_path()));
            assert_eq!(
                state.config.recent_patchbay_paths.first(),
                Some(&path.clone())
            );
        }
        process_request(
            UiRequest::LoadPatchbay {
                id: 32,
                path: Some(path.display().to_string()),
            },
            &state,
        )
        .unwrap();
        process_request(
            UiRequest::SetPatchbayDirectory {
                id: 33,
                path: directory.display().to_string(),
            },
            &state,
        )
        .unwrap();
        let state = state.lock().unwrap();
        assert_eq!(
            state.config.patchbay_dir.as_deref(),
            Some(directory.as_path())
        );
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&directory);
    }

    #[test]
    fn relay_mode_switch_without_sessions_updates_mode_immediately() {
        let state = test_state();
        let mut state = state.lock().unwrap();
        assert_eq!(state.config.relay_mode, ConfigRelayMode::Receiver);
        assert!(begin_relay_mode_switch(&mut state, ConfigRelayMode::Emitter).unwrap());
        assert_eq!(state.config.relay_mode, ConfigRelayMode::Emitter);
        assert_eq!(state.config.relay_mode_generation, 1);
        assert!(state.relay_direction_switch.is_none());
    }

    #[test]
    fn cancel_relay_connect_clears_attempt_and_pending_retry() {
        let state = test_state();
        {
            let mut state = state.lock().unwrap();
            state.relay_connecting = Some(RelayConnectionAttemptState {
                target: "127.0.0.1:48123".into(),
                session: 77,
                peer_id: Some("peer".into()),
                trusted: true,
            });
            state.relay_reconnect_pending = Some(RelayReconnectPendingState {
                peer_id: "peer".into(),
                peer_name: "Peer".into(),
                peer_addr: "127.0.0.1:48123".into(),
                next_retry: Instant::now() + Duration::from_secs(5),
            });
        }
        process_request(UiRequest::CancelRelayConnect { id: 9 }, &state).unwrap();
        let state = state.lock().unwrap();
        assert!(state.relay_connecting.is_none());
        assert!(state.relay_reconnect_pending.is_none());
        assert!(state.relay_manual_disconnects.contains(&77));
    }
}
