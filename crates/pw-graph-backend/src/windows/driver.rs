//! The public driver.
//!
//! It owns no COM interface. It sends owned commands to the worker thread
//! and reads back owned snapshots, which is what keeps every COM pointer on
//! the single thread that initialized the apartment.

use super::*;
#[cfg(feature = "relay")]
use crate::api;
use crate::api::EffectTicket;
use crate::router::AudioFormat;

mod effect_events;
mod graph_ops;
mod process_routes;
mod recording;
#[cfg(feature = "relay")]
mod relay_endpoints;
#[cfg(feature = "relay")]
use relay_endpoints::{normalize_windows_receive_sink, normalize_windows_send_source};

#[path = "driver_application_routes.rs"]
mod application_routes;
#[cfg(feature = "relay")]
#[path = "driver_relay.rs"]
mod relay_driver;

/// Highest volume a routed node accepts.
///
/// The same 1.5 PipeWire offers, so the fader has the same top of scale on
/// both platforms when qpwgraph owns the audio. An unrouted Windows endpoint
/// still reports unity, because that is all its own control can do.
pub(super) const ROUTED_VOLUME_MAX: f32 = 1.5;

/// The first Windows recorder format is intentionally fixed to the same
/// geometry used by the existing WASAPI/router path. WASAPI performs endpoint
/// conversion at its boundary, while the router and WAV writer stay f32.
const WINDOWS_RECORDER_FORMAT: AudioFormat = AudioFormat::new(48_000, 2);

/// Read the kernel-reported Windows version for diagnostics.  `GetVersionExW`
/// is compatibility-shimmed for some application manifests; `RtlGetVersion`
/// reports the host build that matters when reproducing Core Audio behavior.
fn windows_os_build() -> String {
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..OSVERSIONINFOW::default()
    };
    // SAFETY: the writable structure is initialized with its ABI size.
    let status = unsafe { RtlGetVersion(&mut version) };
    if status.0 >= 0 {
        format!(
            "{}.{}.{}",
            version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
        )
    } else {
        format!("unavailable (NTSTATUS 0x{:08x})", status.0 as u32)
    }
}

pub(super) const WINDOWS_AUDIO_CAPABILITIES: BackendCapabilities = BackendCapabilities {
    topology: true,
    // True because qpwgraph carries these routes itself: a link between two
    // endpoint ports is a real route in `crate::router`, with WASAPI streams
    // at both ends. Application sessions are captured read-only with the
    // documented process-loopback API; drawing a route never re-points or
    // otherwise mutates the application's Windows audio policy.
    connect: true,
    disconnect: true,
    volume: true,
    mute: true,
    meters: true,
    effects: true,
    // Kept in step with `RelayDriver::relay_available`: the WASAPI relay
    // endpoints exist whenever the feature is compiled in.
    relay: cfg!(feature = "relay"),
    recorders: true,
    video: false,
};

/// Audio state shared between the COM worker, the Core Audio change callbacks,
/// and the public driver.
///
/// Volume and mute arrive on notification threads with the new values already
/// in the payload, so they are written straight in. Nothing about the graph's
/// shape changes when a fader moves, which is why these events deliberately do
/// not mark the topology dirty: a volume change used to force a full endpoint
/// and session re-enumeration.
pub(super) type AudioStateMap = Arc<Mutex<BTreeMap<NodeId, NodeAudioState>>>;

/// A route whose effect processors are being prepared off the UI/control
/// stack. No graph or router mutation occurs until every processor is ready.
#[derive(Debug)]
struct PendingApplicationRoute {
    activation: ApplicationRouteActivation,
    source: PortId,
    destination: PortId,
    prepared: BTreeMap<usize, pw_graph_effects::PreparedEffect>,
}

/// Identifies one private route processor in the shared preparation pool.
#[derive(Debug)]
struct PendingApplicationEffect {
    rule_index: usize,
    effect_index: usize,
}

/// Public Windows audio driver. The COM worker owns all Core Audio objects;
/// this value only owns a graph snapshot, command channel, and lifecycle state.
#[derive(Debug)]
pub struct WindowsAudioDriver {
    pub(super) graph: Graph,
    /// Audio state as Core Audio last reported it, kept current by change
    /// callbacks. The backend owns these values; nothing upstream keeps a copy.
    pub(super) audio_states: AudioStateMap,
    /// Nodes Core Audio can meter: endpoints, and sessions that expose a meter.
    pub(super) meterable: BTreeSet<NodeId>,
    pub(super) positions: BTreeMap<NodeId, [f32; 2]>,
    pub(super) command_tx: Sender<WorkerCommand>,
    pub(super) dirty: Arc<AtomicBool>,
    pub(super) worker: Option<JoinHandle<()>>,
    /// Which ports name a device the router can open a stream for. Rebuilt
    /// with the graph, because an unplugged endpoint takes its ports with it.
    pub(super) endpoint_ports: BTreeMap<PortId, EndpointPort>,
    pub(super) endpoint_selectors: BTreeMap<String, WindowsEndpointSelector>,
    /// Per-session process capabilities. Ordinary stable render sessions can
    /// feed read-only captured-copy routes and effects; mutable Windows audio
    /// policy remains limited to explicitly isolated applications.
    pub(super) process_audio_capabilities: BTreeMap<NodeId, ProcessAudioCapabilities>,
    /// Live candidates and persisted-rule decisions are kept separate from
    /// the graph so a process restart can be reconciled without inventing a
    /// graph edge or persisting a PID.
    pub(super) application_route_candidates: Vec<ApplicationRouteCandidate>,
    pub(super) application_route_ports: BTreeMap<(String, u32), PortId>,
    pub(super) application_routes: ApplicationRouteReconciler,
    /// Links restored from persisted application rules, keyed by rule index.
    /// A route with effects owns a short chain of links rather than one direct
    /// edge; all of them are removed/rebuilt as the live selector changes.
    pub(super) application_route_links: BTreeMap<usize, Vec<LinkId>>,
    /// Private effect instances created for persisted application routes.
    pub(super) application_route_effects: BTreeMap<usize, Vec<String>>,
    /// Pending private route preparation is kept separate from public effect
    /// tickets. A route is not visible in the graph until this map is empty
    /// and the complete chain can be activated transactionally.
    pending_application_routes: BTreeMap<usize, PendingApplicationRoute>,
    pending_application_effects: BTreeMap<EffectTicket, PendingApplicationEffect>,
    /// Last successfully installed activation. Keeping the accepted plan
    /// lets refreshes preserve realtime processors instead of tearing them
    /// down and recreating them when nothing actually changed.
    pub(super) application_route_activations: BTreeMap<usize, ApplicationRouteActivation>,
    pub(super) process_captures: Vec<ProcessCaptureStatus>,
    /// Provider-verified virtual endpoint roles for diagnostics and future
    /// endpoint-specific worker restart decisions.
    pub(super) virtual_endpoint_identities: Vec<QpwVirtualEndpointIdentity>,
    /// Health of the optional four-endpoint qpwgraph driver package.
    pub(super) virtual_driver_health: VirtualAudioDriverHealth,
    /// The sole boundary for the optional, undocumented per-application
    /// endpoint policy. It is disabled until a build-matched ABI is verified.
    pub(super) app_route_policy: VerifiedAudioPolicyConfig,
    /// Runtime-only ownership records for private per-application endpoint
    /// changes. The role is part of the key because AudioPolicyConfig stores
    /// one persisted endpoint per flow/role; neither the key nor the PID is
    /// written to configuration.
    pub(super) application_route_leases: BTreeMap<(usize, AudioRole), AutomaticAppRouteLease>,
    pub(super) application_route_policy_generation: u64,
    /// The routes qpwgraph owns, and the audio behind them.
    ///
    /// Started on the first connect rather than at construction: a session
    /// that never draws a link should not pay for an audio thread.
    pub(super) routing: Option<WindowsRouting>,
    /// Recorder destinations own their bounded sinks for the lifetime of the
    /// graph node. The Windows routing table references those sinks while
    /// links are connected; the writer itself stays on this control side.
    pub(super) recorders: BTreeMap<RecorderId, NativeRecorder>,
    /// Effect instances and the factory that builds them.
    pub(super) effects: WindowsEffects,
    /// Where each effect node sits, by instance id. Kept separately from
    /// `positions` because an effect outlives the node id a rebuild gave it.
    pub(super) effect_positions: BTreeMap<String, [f32; 2]>,
    /// Relay engine plus its WASAPI endpoints, created on first use.
    #[cfg(feature = "relay")]
    pub(super) relay: Option<crate::windows_relay::WindowsRelayDevices>,
    /// Which endpoints the relay should use next time it starts.
    #[cfg(feature = "relay")]
    pub(super) relay_endpoints: crate::windows_relay::RelayEndpoints,
    /// Playback endpoints the relay can be pointed at, refreshed with the graph.
    #[cfg(feature = "relay")]
    pub(super) relay_endpoint_choices: Vec<(String, String)>,
    /// Physical eCapture devices offered to an Emitter.
    #[cfg(feature = "relay")]
    pub(super) relay_input_choices: Vec<(String, String)>,
    /// Live render applications available as read-only process-loopback relay
    /// sources, as `(stable selector, display name, current PID)`. This list
    /// is intentionally independent of virtual-output isolation; isolation is
    /// checked only when a mutable local route is requested.
    #[cfg(feature = "relay")]
    pub(super) relay_application_sources: Vec<(String, String, u32)>,
    /// Current local mode and source/sink selection. These are independent of
    /// the legacy `RelayEndpoints` pair retained for old callers.
    #[cfg(feature = "relay")]
    pub(super) relay_mode: api::RelayMode,
    #[cfg(feature = "relay")]
    pub(super) relay_mode_generation: u64,
    #[cfg(feature = "relay")]
    pub(super) relay_send_source: api::RelaySendSource,
    #[cfg(feature = "relay")]
    pub(super) relay_receive_sink: api::RelayReceiveSink,
    #[cfg(feature = "relay")]
    pub(super) relay_default_generation: u64,
    #[cfg(feature = "relay")]
    pub(super) relay_default_input: Option<String>,
    #[cfg(feature = "relay")]
    pub(super) relay_default_output: Option<String>,
}

impl WindowsAudioDriver {
    pub fn new() -> BackendResult<Self> {
        let (command_tx, command_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let dirty = Arc::new(AtomicBool::new(true));
        let topology_dirty = Arc::new(AtomicBool::new(true));
        let session_dirty_endpoints = Arc::new(Mutex::new(BTreeSet::new()));
        let worker_dirty = Arc::clone(&dirty);
        let worker_topology_dirty = Arc::clone(&topology_dirty);
        let worker_session_dirty_endpoints = Arc::clone(&session_dirty_endpoints);
        let audio_states: AudioStateMap = Arc::new(Mutex::new(BTreeMap::new()));
        let worker_states = Arc::clone(&audio_states);
        let worker = thread::Builder::new()
            .name("qpwgraph-windows-audio".into())
            .spawn(move || {
                worker_thread(
                    command_rx,
                    ready_tx,
                    worker_dirty,
                    worker_topology_dirty,
                    worker_session_dirty_endpoints,
                    worker_states,
                )
            })
            .map_err(|error| {
                BackendError::Native(format!("could not start audio worker: {error}"))
            })?;

        let snapshot = match ready_rx.recv() {
            Ok(Ok(snapshot)) => snapshot,
            Ok(Err(error)) => {
                let _ = worker.join();
                return Err(error);
            }
            Err(_) => {
                let _ = worker.join();
                return Err(BackendError::Native(
                    "Windows audio worker exited during startup".into(),
                ));
            }
        };

        Ok(Self {
            graph: snapshot.graph,
            audio_states,
            meterable: snapshot.meterable,
            positions: BTreeMap::new(),
            command_tx,
            dirty,
            worker: Some(worker),
            endpoint_ports: snapshot.endpoint_ports,
            endpoint_selectors: snapshot.endpoint_selectors,
            process_audio_capabilities: snapshot.process_audio_capabilities,
            application_route_candidates: snapshot.application_route_candidates,
            application_route_ports: snapshot.application_route_ports,
            application_routes: ApplicationRouteReconciler::default(),
            application_route_links: BTreeMap::new(),
            application_route_effects: BTreeMap::new(),
            pending_application_routes: BTreeMap::new(),
            pending_application_effects: BTreeMap::new(),
            application_route_activations: BTreeMap::new(),
            process_captures: snapshot.process_captures,
            virtual_endpoint_identities: snapshot.virtual_endpoint_identities,
            virtual_driver_health: snapshot.virtual_driver_health,
            app_route_policy: VerifiedAudioPolicyConfig::disabled(),
            application_route_leases: BTreeMap::new(),
            application_route_policy_generation: 0,
            routing: None,
            recorders: BTreeMap::new(),
            effects: WindowsEffects::new(),
            effect_positions: BTreeMap::new(),
            #[cfg(feature = "relay")]
            relay: None,
            #[cfg(feature = "relay")]
            relay_endpoints: Default::default(),
            #[cfg(feature = "relay")]
            relay_endpoint_choices: snapshot.playback_endpoints,
            #[cfg(feature = "relay")]
            relay_input_choices: snapshot.capture_endpoints,
            #[cfg(feature = "relay")]
            relay_application_sources: snapshot.application_sources,
            #[cfg(feature = "relay")]
            relay_mode: api::RelayMode::Receiver,
            #[cfg(feature = "relay")]
            relay_mode_generation: 0,
            #[cfg(feature = "relay")]
            relay_send_source: api::RelaySendSource::DefaultInput,
            #[cfg(feature = "relay")]
            relay_receive_sink: api::RelayReceiveSink::DefaultOutput,
            #[cfg(feature = "relay")]
            relay_default_generation: snapshot.default_generation,
            #[cfg(feature = "relay")]
            relay_default_input: snapshot.default_input,
            #[cfg(feature = "relay")]
            relay_default_output: snapshot.default_output,
        })
    }

    /// Send one typed request without exposing worker-owned COM interfaces.
    fn worker_request<T>(
        &self,
        command: impl FnOnce(Sender<BackendResult<T>>) -> WorkerCommand,
    ) -> BackendResult<T> {
        let (sender, receiver) = mpsc::channel();
        self.command_tx
            .send(command(sender))
            .map_err(|_| BackendError::Native("Windows audio worker is unavailable".into()))?;
        Self::response(receiver)
    }

    /// Current optional-driver state for diagnostics and UI capability badges.
    pub fn virtual_audio_driver_health(&self) -> &VirtualAudioDriverHealth {
        &self.virtual_driver_health
    }

    /// Return the safe app-routing capability without attempting any
    /// undocumented Windows ABI calls.  The manual fallback remains
    /// actionable and can be shown even when the optional driver is absent.
    pub fn app_route_policy_support(&self) -> AppRoutePolicySupport {
        self.app_route_policy.support()
    }

    /// Return the privacy-safe diagnostics for automatic application routing.
    /// This never exposes COM pointers, process paths, or endpoint property
    /// blobs.
    pub fn app_route_policy_diagnostics(&self) -> AudioPolicyDiagnostics {
        self.app_route_policy.diagnostics()
    }

    /// Apply the persisted opt-in switch to the isolated policy boundary.
    /// Disabling the switch first stops qpwgraph-owned rerender links, then
    /// gives any live, still-owned lease a chance to restore through the old
    /// policy object. A failed restore is retained for the next live
    /// reconciliation rather than being silently forgotten.
    pub fn set_experimental_app_routing(&mut self, enabled: bool) {
        if !enabled {
            let _ = self.clear_application_route_links();
            self.restore_automatic_application_route_policies(true);
        }
        self.app_route_policy = VerifiedAudioPolicyConfig::new(enabled);
    }

    /// Return the capability split for a live Windows application session.
    /// `None` means that the node is not an application session or has no
    /// stable live process identity to which capture could be attached.
    pub fn process_audio_capabilities(&self, node: NodeId) -> Option<ProcessAudioCapabilities> {
        self.process_audio_capabilities.get(&node).copied()
    }
}

impl Drop for WindowsAudioDriver {
    fn drop(&mut self) {
        // A qpwgraph restart must not abandon a live private policy lease.
        // Restore only while the currently observed endpoint still matches
        // qpwgraph's applied value; user overrides remain untouched. This is
        // best effort because Drop cannot report a native-policy failure.
        if !self.application_route_leases.is_empty() {
            let _ = self.clear_application_route_links();
            self.restore_automatic_application_route_policies(true);
        }
        let _ = self.command_tx.send(WorkerCommand::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
