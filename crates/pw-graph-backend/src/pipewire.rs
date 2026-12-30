//! Native PipeWire graph driver implemented with the official Rust bindings.
//!
//! PipeWire objects are deliberately kept on a dedicated `ThreadLoop`. The
//! public driver remains synchronous for the rest of the application, while
//! every registry, link, and stream operation is protected by the loop lock.

use super::*;
use ::pipewire as pw;
use pw::proxy::ProxyT;
use pw::spa::param::audio::{AudioFormat, AudioInfoRaw};
use pw::spa::param::ParamType;
use pw::spa::pod::serialize::PodSerializer;
use pw::spa::pod::{Pod, Value};
use pw::spa::utils::Direction as SpaDirection;
use pw_graph_core::NodeIdentity;
use pw_graph_effects::{
    AudioSpec, EffectComponentManager, EffectHost, EffectPreparationEvent, EffectPrepareRequest,
    EffectTicket, PreparedEffect,
};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Cursor;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod effect_graph;
mod effect_lifecycle;
mod effect_topology;
mod effects;
mod filter_runtime;
mod graph_driver;
mod links;
mod metering;
mod properties;
mod readback;
mod recorder;
mod recorder_driver;
mod registry;
#[cfg(all(target_os = "linux", feature = "relay"))]
mod relay;
#[cfg(all(target_os = "linux", feature = "relay"))]
mod relay_driver;
mod snapshot;
mod video;
mod video_driver;

use effect_topology::active_channel_mask;
use effects::NativeEffect;
use metering::MeterHandle;
use recorder_driver::NativeRecorder;
use registry::{
    classify_port_type, install_default_metadata_listener, install_registry_listener,
    MetadataBindings, NodeRecord, RegistryState,
};

const NODE_NAME: &str = "node.name";
const NODE_DESCRIPTION: &str = "node.description";
const OBJECT_PATH: &str = "object.path";
const MEDIA_CLASS: &str = "media.class";
const MEDIA_NAME: &str = "media.name";
const MEDIA_TYPE: &str = "media.type";
const FORMAT_DSP: &str = "format.dsp";
const NODE_ID: &str = "node.id";
const OBJECT_SERIAL: &str = "object.serial";
const CLIENT_ID: &str = "client.id";
const CLIENT_NAME: &str = "client.name";
const CLIENT_API: &str = "client.api";
const APPLICATION_ID: &str = "application.id";
const APPLICATION_NAME: &str = "application.name";
const APPLICATION_ICON_NAME: &str = "application.icon-name";
const APPLICATION_PROCESS_BINARY: &str = "application.process.binary";
const APPLICATION_PROCESS_ID: &str = "application.process.id";
const DEVICE_ID: &str = "device.id";
const DEVICE_ICON_NAME: &str = "device.icon-name";
const MEDIA_ICON_NAME: &str = "media.icon-name";
const PORT_NAME: &str = "port.name";
const AUDIO_CHANNEL: &str = "audio.channel";
const PORT_DIRECTION: &str = "port.direction";
const LINK_OUTPUT_PORT: &str = "link.output.port";
const LINK_INPUT_PORT: &str = "link.input.port";
const NODE_INTERFACE_VERSION: u32 = 3;

/// Property keys for the client-owned helper nodes (`pw_filter`s and meter
/// streams). Shared by the effect, relay, and metering runtimes so a property
/// name only needs to be spelled once.
const PROP_NODE_VIRTUAL: &str = "node.virtual";
const PROP_NODE_AUTOCONNECT: &str = "node.autoconnect";
const PROP_NODE_GROUP: &str = "node.group";
const PROP_MEDIA_CATEGORY: &str = "media.category";
const PROP_MEDIA_ROLE: &str = "media.role";
const PROP_FORMAT_DSP_VALUE: &str = "32 bit float mono audio";

/// Media classes and roles shared by the virtual nodes the backend creates.
const MEDIA_CLASS_AUDIO_FILTER: &str = "Audio/Filter";
const MEDIA_ROLE_DSP: &str = "DSP";
const MEDIA_TYPE_AUDIO: &str = "Audio";
const MEDIA_CATEGORY_FILTER: &str = "Filter";

/// Node name given to our own metering streams. They are helper objects, so
/// they are filtered back out of the graph the UI renders.
const METER_NODE_PREFIX: &str = "qpwgraph-rs meter";
const RECORDER_NODE_PREFIX: &str = "qpwgraph-rs recorder";

/// PipeWire object properties and classes for client-owned video streams.
pub(super) const MEDIA_TYPE_VIDEO: &str = "Video";
pub(super) const MEDIA_CATEGORY_CAPTURE: &str = "Capture";
pub(super) const MEDIA_CATEGORY_PLAYBACK: &str = "Playback";
pub(super) const MEDIA_ROLE_VIDEO: &str = "Video";
pub(super) const MEDIA_CLASS_VIDEO_CAPTURE: &str = "Stream/Input/Video";
pub(super) const MEDIA_CLASS_VIDEO_OUTPUT: &str = "Stream/Output/Video";
/// Bounded per-filter queue depth: low latency with room for one hiccup.
use pw_graph_video::format::DEFAULT_QUEUE_DEPTH as DEFAULT_VIDEO_QUEUE_DEPTH;
/// Prefix for client-owned video helper streams. Like meter streams, these
/// are filtered out of the rendered graph; the synthetic filter node
/// represents them.
pub(super) const VIDEO_STREAM_PREFIX: &str = "qpwgraph-video-";
/// Base of the synthetic local-id range for video filter nodes, ports, and
/// links. Daemon global ids are small sequential integers; synthetic ids
/// live far above them and never collide in practice.
pub(super) const VIDEO_SYNTHETIC_BASE: u64 = 0x4000_0000;

/// Boost ceiling applied by `set_node_volume_locked`; the fader matches it.
pub(super) const PIPEWIRE_MAX_VOLUME: f32 = 1.5;

fn graph_id(native_id: u64) -> u64 {
    encode_backend_id(BackendNamespace::PipeWire, native_id)
}

fn native_id(graph_id: u64) -> u32 {
    decode_backend_local_id(graph_id) as u32
}

fn native_node_id(node_id: NodeId) -> u32 {
    native_id(node_id.0)
}

fn native_port_id(port_id: PortId) -> u32 {
    native_id(port_id.0)
}

fn native_link_id(link_id: LinkId) -> u32 {
    native_id(link_id.0)
}

pub struct PipewireDriver {
    thread_loop: pw::thread_loop::ThreadLoop,
    context: Option<pw::context::Context>,
    core: Option<pw::core::Core>,
    registry: Option<pw::registry::Registry>,
    registry_listener: Option<pw::registry::Listener>,
    /// Listener for WirePlumber's `default` metadata object plus the bound
    /// proxy/listener pairs it creates when the metadata global appears.
    metadata_listener: Option<pw::registry::Listener>,
    metadata_bindings: MetadataBindings,
    state: Arc<Mutex<RegistryState>>,
    registry_dirty: Arc<AtomicBool>,
    meters: BTreeMap<NodeId, MeterHandle>,
    /// Client-owned input streams and their asynchronous WAV writers.
    recorders: BTreeMap<RecorderId, NativeRecorder>,
    meter_policy: MeterPolicy,
    /// Nodes the UI asked to measure, with the time of the last request so a
    /// stream can linger briefly instead of dying the moment a tooltip closes.
    meter_requests: BTreeMap<NodeId, Instant>,
    /// Zero point for the millisecond timestamps meters publish atomically.
    epoch: Instant,
    graph: Graph,
    positions: BTreeMap<NodeId, [f32; 2]>,
    audio_controls: BTreeMap<NodeId, NodeAudioState>,
    channel_balance: BTreeMap<NodeId, Vec<f32>>,
    effect_host: EffectHost,
    /// Live `pw_filter` owners.  Keeping them in the driver makes their
    /// lifecycle match the PipeWire thread loop and lets graph snapshots map
    /// transient global IDs back to stable effect instance IDs.
    effects: BTreeMap<String, NativeEffect>,
    /// Heavyweight effect preparation is deliberately separate from
    /// PipeWire publication.  The loader owns no graph state; completed
    /// processors are activated on the driver/control thread.
    effect_loader: EffectComponentManager,
    pending_effects: BTreeMap<EffectTicket, EffectCreateRequest>,
    /// Manual disconnects are kept as stable endpoint pairs. WirePlumber may
    /// recreate an application's link when it resumes; the next synchronized
    /// snapshot removes only those links the user explicitly deleted.
    blocked_connections: Vec<(PortKey, PortKey)>,
    /// Linux video filter bridges by instance id, plus the synthetic link
    /// projections that involve them. See `video_driver`.
    video_bridges: BTreeMap<String, video::bridge::VideoBridge>,
    video_links: BTreeMap<LinkId, video_driver::VideoLinkProjection>,
    video_id_seq: u64,
    /// XDG ScreenCast capture session (monitor/window) and its preview tap.
    screen_cast: crate::linux::screencast::ScreenCastManager,
    screen_cast_preview: Option<video::capture::VideoCaptureHandle>,
    screen_cast_preview_slot: pw_graph_video::preview::VideoPreview,
    screen_cast_preview_sequence: u64,
    /// Virtual-display session plus cached support probe (`None` = unprobed).
    virtual_cast: crate::linux::screencast::ScreenCastManager,
    virtual_support: Option<bool>,
    /// Relay engine plus the two virtual devices. Created on first relay use
    /// and kept until the driver drops so reconnects stay cheap.
    #[cfg(all(target_os = "linux", feature = "relay"))]
    relay: Option<relay::RelayRuntimeSet>,
    /// Keep generic endpoint selections even before the relay runtime is
    /// created. The UI applies persisted preferences during startup, while
    /// discovery or a first connection may create the runtime later.
    #[cfg(all(target_os = "linux", feature = "relay"))]
    relay_send_source: RelaySendSource,
    #[cfg(all(target_os = "linux", feature = "relay"))]
    relay_receive_sink: RelayReceiveSink,
    /// Playback preferences are likewise durable driver state because the
    /// runtime and its shared atomics only exist after the first relay use.
    #[cfg(all(target_os = "linux", feature = "relay"))]
    relay_playback_enabled: bool,
    #[cfg(all(target_os = "linux", feature = "relay"))]
    relay_playback_gain: f32,
    #[cfg(all(target_os = "linux", feature = "relay"))]
    relay_playback_muted: bool,
}

impl PipewireDriver {
    pub fn new() -> BackendResult<Self> {
        pw::init();

        let thread_loop = unsafe { pw::thread_loop::ThreadLoop::new(Some("qpwgraph-rs"), None) }
            .map_err(|error| native_error("PipeWire thread loop creation", error))?;
        let context = pw::context::Context::new(&thread_loop)
            .map_err(|error| native_error("PipeWire context creation", error))?;
        let core = context
            .connect(None)
            .map_err(|error| native_error("PipeWire core connection", error))?;
        let registry = core
            .get_registry()
            .map_err(|error| native_error("PipeWire registry creation", error))?;
        let state = Arc::new(Mutex::new(RegistryState::default()));
        let registry_dirty = Arc::new(AtomicBool::new(true));

        let registry_listener = install_registry_listener(&registry, &state, &registry_dirty);
        let (metadata_listener, metadata_bindings) =
            install_default_metadata_listener(&registry, &state, &registry_dirty);

        thread_loop.start();

        let driver = Self {
            thread_loop,
            context: Some(context),
            core: Some(core),
            registry: Some(registry),
            registry_listener: Some(registry_listener),
            metadata_listener: Some(metadata_listener),
            metadata_bindings,
            state,
            registry_dirty,
            meters: BTreeMap::new(),
            recorders: BTreeMap::new(),
            meter_policy: MeterPolicy::default(),
            meter_requests: BTreeMap::new(),
            epoch: Instant::now(),
            graph: Graph::default(),
            positions: BTreeMap::new(),
            audio_controls: BTreeMap::new(),
            channel_balance: BTreeMap::new(),
            effect_host: EffectHost::new(),
            effects: BTreeMap::new(),
            effect_loader: EffectComponentManager::new(2, 16),
            pending_effects: BTreeMap::new(),
            blocked_connections: Vec::new(),
            video_bridges: BTreeMap::new(),
            video_links: BTreeMap::new(),
            video_id_seq: 0,
            screen_cast: crate::linux::screencast::ScreenCastManager::new(
                video_driver::new_portal_connector(),
            ),
            screen_cast_preview: None,
            screen_cast_preview_slot: pw_graph_video::preview::VideoPreview::new(),
            screen_cast_preview_sequence: 0,
            virtual_cast: crate::linux::screencast::ScreenCastManager::new(
                video_driver::new_portal_connector(),
            ),
            virtual_support: None,
            #[cfg(all(target_os = "linux", feature = "relay"))]
            relay: None,
            #[cfg(all(target_os = "linux", feature = "relay"))]
            relay_send_source: RelaySendSource::DefaultInput,
            #[cfg(all(target_os = "linux", feature = "relay"))]
            relay_receive_sink: RelayReceiveSink::DefaultOutput,
            #[cfg(all(target_os = "linux", feature = "relay"))]
            relay_playback_enabled: true,
            #[cfg(all(target_os = "linux", feature = "relay"))]
            relay_playback_gain: 1.0,
            #[cfg(all(target_os = "linux", feature = "relay"))]
            relay_playback_muted: false,
        };

        let loop_for_initial_sync = driver.thread_loop.clone();
        let _guard = loop_for_initial_sync.lock();
        driver.roundtrip_locked()?;
        Ok(driver)
    }

    fn core(&self) -> BackendResult<&pw::core::Core> {
        self.core
            .as_ref()
            .ok_or_else(|| BackendError::Native("PipeWire core is closed".into()))
    }

    fn registry(&self) -> BackendResult<&pw::registry::Registry> {
        self.registry
            .as_ref()
            .ok_or_else(|| BackendError::Native("PipeWire registry is closed".into()))
    }

    /// Wait for all registry events queued before the sync request.
    /// The caller must hold the thread-loop lock.
    fn roundtrip_locked(&self) -> BackendResult<()> {
        let core = self.core()?.clone();
        let pending = core
            .sync(0)
            .map_err(|error| native_error("PipeWire registry synchronization", error))?;
        let done = Rc::new(Cell::new(false));
        let failure = Rc::new(RefCell::new(None::<String>));
        let done_for_callback = done.clone();
        let loop_for_done_callback = self.thread_loop.clone();
        let loop_for_error_callback = self.thread_loop.clone();
        let failure_for_callback = failure.clone();
        let listener = core
            .add_listener_local()
            .done(move |id, sequence| {
                if id == pw::core::PW_ID_CORE && sequence == pending {
                    done_for_callback.set(true);
                    loop_for_done_callback.signal(false);
                }
            })
            .error(move |_id, _sequence, result, message| {
                *failure_for_callback.borrow_mut() = Some(format!("{message} ({result})"));
                loop_for_error_callback.signal(false);
            })
            .register();

        while !done.get() && failure.borrow().is_none() {
            self.thread_loop.wait();
        }
        drop(listener);

        if let Some(error) = failure.borrow_mut().take() {
            return Err(BackendError::Native(format!(
                "PipeWire registry synchronization failed: {error}"
            )));
        }
        if !done.get() {
            return Err(BackendError::Native(
                "PipeWire registry synchronization ended unexpectedly".into(),
            ));
        }
        Ok(())
    }

    /// Run an operation with the thread loop locked, releasing the guard
    /// before returning so nested lock acquisition cannot deadlock.
    fn with_loop<T>(&mut self, op: impl FnOnce(&mut Self) -> BackendResult<T>) -> BackendResult<T> {
        let loop_for_op = self.thread_loop.clone();
        let _guard = loop_for_op.lock();
        op(self)
    }

    /// Synchronize with the daemon and rebuild the graph snapshot. The caller
    /// must hold the thread-loop lock.
    fn sync(&mut self) -> BackendResult<()> {
        self.roundtrip_locked()?;
        self.rebuild_graph_locked()
    }

    /// Run a bounded number of round-trips until `ready` reports the expected
    /// globals are visible. A single synchronization normally observes objects
    /// published by another client, but a bounded second pass covers the
    /// cross-client publication race without ever waiting in a loop. The
    /// caller must hold the thread-loop lock.
    fn wait_for_publication(
        &mut self,
        mut ready: impl FnMut(&mut Self) -> bool,
    ) -> BackendResult<()> {
        for _ in 0..2 {
            self.sync()?;
            if ready(self) {
                return Ok(());
            }
        }
        Ok(())
    }
}

impl Drop for PipewireDriver {
    fn drop(&mut self) {
        let guard = self.thread_loop.lock();
        self.meters.clear();
        self.recorders.clear();
        // Each raw `pw_filter` owns callbacks on this loop, so destroy them
        // before releasing the registry/core that created their globals.
        #[cfg(all(target_os = "linux", feature = "relay"))]
        self.relay.take();
        self.effects.clear();
        self.registry_listener.take();
        self.metadata_listener.take();
        self.metadata_bindings.borrow_mut().clear();
        self.registry.take();
        self.core.take();
        self.context.take();
        drop(guard);
        self.thread_loop.stop();
    }
}

/// Relay filters expose local gain instead of PipeWire Props.
fn is_relay_device_node(name: &str) -> bool {
    #[cfg(all(target_os = "linux", feature = "relay"))]
    {
        matches!(name, relay::RELAY_SOURCE_NAME | relay::RELAY_SINK_NAME)
    }
    #[cfg(not(all(target_os = "linux", feature = "relay")))]
    {
        let _ = name;
        false
    }
}

fn native_error(operation: &str, error: impl std::fmt::Display) -> BackendError {
    BackendError::Native(format!("{operation} failed: {error}"))
}

/// PipeWire's conventional UI volume curve is cubic: a displayed 50% is sent
/// as 0.5³, which corresponds to roughly −18 dB. Sending the UI percentage
/// directly made the control much louder than its displayed value implied.
/// The driver's own wrapper so call sites do not repeat the boost ceiling.
fn ui_volume_to_spa_volume(volume: f32) -> f32 {
    crate::api::ui_volume_to_spa_volume(volume, PIPEWIRE_MAX_VOLUME)
}

#[cfg(test)]
mod tests;
