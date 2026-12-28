//! Deterministic in-memory backend used by demo mode and tests.

mod effects;
mod fixtures;
mod recorder;
#[cfg(test)]
mod tests;
mod video;

use crate::api::{
    BackendCapabilities, BackendError, BackendResult, EffectCreateRequest, EffectInstance,
    GraphDriver, NodeAudioControl, NodeAudioState, NodeCapabilities, RecorderId,
};
use pw_graph_core::{
    Graph, GraphError, Link, LinkId, Node, NodeId, NodeType, Port, PortId, PortKey, PortType,
};
use pw_graph_effects::{EffectComponentManager, EffectHost, EffectProcessor, EffectTicket};
use recorder::DemoRecorder;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;
use video::{DemoScreenCast, DemoVideoFilter};

/// Boost headroom, matching PipeWire so demo mode behaves like the real thing.
const DEMO_MAX_VOLUME: f32 = 1.5;

/// A deterministic demo backend that behaves like a PipeWire registry from
/// the perspective of the application. It is useful for `--demo`, examples,
/// and integration tests where a live PipeWire session is not available.
pub struct DemoDriver {
    meter_epoch: Instant,
    meter_policy: crate::MeterPolicy,
    graph: Graph,
    next_link_id: u64,
    audio_controls: BTreeMap<NodeId, NodeAudioControl>,
    observed_links: BTreeSet<LinkId>,
    effects: BTreeMap<String, EffectInstance>,
    effect_host: EffectHost,
    effect_processors: BTreeMap<String, Box<dyn EffectProcessor>>,
    effect_loader: EffectComponentManager,
    pending_effects: BTreeMap<EffectTicket, EffectCreateRequest>,
    next_resource_id: u64,
    recorders: BTreeMap<RecorderId, DemoRecorder>,
    next_recorder_id: RecorderId,
    video_filters: BTreeMap<String, DemoVideoFilter>,
    screen_cast: Option<DemoScreenCast>,
    virtual_display: Option<crate::video::VirtualDisplayRequest>,
    /// Suppression state used by backends that remember an explicit manual
    /// disconnect. Keeping it in the demo driver makes command rollback tests
    /// able to verify that unrelated pairs are not accidentally unsuppressed.
    suppressed_connections: Vec<(PortKey, PortKey)>,
    /// Operations forced to fail. Boxed and absent by default so the common
    /// driver stays small; see [`DemoDriver::fail_connect_of`].
    forced_failures: Option<Box<ForcedFailures>>,
}

/// Operations a test wants the driver to refuse.
///
/// Real backends reject individual connects and disconnects for reasons a
/// test cannot reproduce — a device disappearing mid-operation, a session
/// manager refusing a route. Without a hook like this, the rollback paths
/// written for exactly those cases could never be exercised.
#[derive(Default)]
struct ForcedFailures {
    connects: BTreeSet<(PortId, PortId)>,
    disconnects: BTreeSet<LinkId>,
    /// Disconnects refused by endpoint rather than by link id, so a test can
    /// arm a failure for a link a command has not created yet.
    disconnect_pairs: BTreeSet<(PortId, PortId)>,
    /// Position writes refused for an exact node/coordinate pair. The bit
    /// representation keeps the test hook deterministic without imposing an
    /// ordering on `f32`.
    positions: Vec<(NodeId, [u32; 2])>,
}

impl DemoDriver {
    pub fn new(graph: Graph) -> Self {
        let next_link_id = graph.links.keys().map(|id| id.0).max().unwrap_or(0) + 1;
        Self {
            meter_epoch: Instant::now(),
            meter_policy: crate::MeterPolicy::default(),
            graph,
            next_link_id,
            audio_controls: BTreeMap::new(),
            observed_links: BTreeSet::new(),
            effects: BTreeMap::new(),
            effect_host: EffectHost::new(),
            effect_processors: BTreeMap::new(),
            effect_loader: EffectComponentManager::new(2, 16),
            pending_effects: BTreeMap::new(),
            next_resource_id: 1000,
            recorders: BTreeMap::new(),
            next_recorder_id: 1,
            video_filters: BTreeMap::new(),
            screen_cast: None,
            virtual_display: None,
            suppressed_connections: Vec::new(),
            forced_failures: None,
        }
    }

    /// Replace the deterministic graph used by integration tests. A real
    /// backend gets this event from its registry; tests use it to model a
    /// destroy/recreate cycle without exposing the driver's private state.
    pub fn replace_graph(&mut self, graph: Graph) {
        self.recorders.clear();
        self.video_filters.clear();
        self.screen_cast = None;
        self.virtual_display = None;
        self.next_link_id = graph.links.keys().map(|id| id.0).max().unwrap_or(0) + 1;
        self.graph = graph;
        self.observed_links.clear();
    }

    pub fn into_graph(self) -> Graph {
        self.graph
    }

    /// Mark a graph relationship as observed rather than user-mutable.
    ///
    /// Demo mode normally models a mutable PipeWire graph. This hook also
    /// lets deterministic tests model backends that expose informational
    /// links, such as Windows audio-session relationships.
    pub fn mark_link_observed(&mut self, link: LinkId) {
        self.observed_links.insert(link);
    }

    /// Make every future `connect` of this port pair fail, so a caller's
    /// rollback path can be tested.
    pub fn fail_connect_of(&mut self, src: PortId, dst: PortId) {
        self.forced_failures
            .get_or_insert_with(Default::default)
            .connects
            .insert((src, dst));
    }

    /// Make every future `disconnect` of this link fail.
    pub fn fail_disconnect_of(&mut self, link: LinkId) {
        self.forced_failures
            .get_or_insert_with(Default::default)
            .disconnects
            .insert(link);
    }

    /// Make every future `disconnect` of this port pair fail.
    ///
    /// The id-keyed variant can only name a link that already exists, which
    /// is no use for testing the rollback of a command that creates its own
    /// links: the id is not known until the command has already run past the
    /// point the test wants to break.
    pub fn fail_disconnect_of_pair(&mut self, src: PortId, dst: PortId) {
        self.forced_failures
            .get_or_insert_with(Default::default)
            .disconnect_pairs
            .insert((src, dst));
    }

    /// Stop refusing this port pair's connects, so a test can let a rollback
    /// succeed after the operation it was rolling back has failed.
    pub fn allow_connect_of(&mut self, src: PortId, dst: PortId) {
        if let Some(forced) = self.forced_failures.as_mut() {
            forced.connects.remove(&(src, dst));
        }
    }

    /// Seed the backend's connection-suppression state for a rollback test.
    pub fn mark_connection_suppressed(&mut self, output: PortKey, input: PortKey) {
        if !self.is_connection_suppressed(&output, &input) {
            self.suppressed_connections.push((output, input));
        }
    }

    /// Inspect whether a stable pair remains suppressed.
    pub fn is_connection_suppressed(&self, output: &PortKey, input: &PortKey) -> bool {
        self.suppressed_connections
            .iter()
            .any(|(out, inp)| out == output && inp == input)
    }

    /// Make a future node-position write fail for an exact coordinate. This
    /// is used to exercise transactional layout rollback, including a failed
    /// restoration of an earlier node.
    pub fn fail_position_at(&mut self, node: NodeId, position: [f32; 2]) {
        let forced = self.forced_failures.get_or_insert_with(Default::default);
        let key = (node, [position[0].to_bits(), position[1].to_bits()]);
        if !forced.positions.contains(&key) {
            forced.positions.push(key);
        }
    }

    fn allocate_link_id(&mut self) -> LinkId {
        let id = LinkId(self.next_link_id);
        self.next_link_id += 1;
        id
    }

    fn resource_id(&mut self) -> u64 {
        let id = self.next_resource_id;
        self.next_resource_id = self.next_resource_id.saturating_add(1);
        id
    }

    fn available_node_id(&mut self) -> NodeId {
        loop {
            let id = NodeId(self.resource_id());
            if !self.graph.nodes.contains_key(&id) {
                return id;
            }
        }
    }

    /// Roll back only ports inserted with this node if a later port collides.
    fn add_media_node(
        &mut self,
        node: Node,
        ports: impl IntoIterator<Item = Port>,
    ) -> BackendResult<()> {
        let id = node.id;
        self.graph.add_node(node)?;
        for port in ports {
            if let Err(error) = self.graph.add_port(port) {
                if let Some(added) = self.graph.nodes.remove(&id) {
                    for port in added.ports {
                        self.graph.ports.remove(&port);
                    }
                }
                return Err(error.into());
            }
        }
        Ok(())
    }

    fn remove_media_node(&mut self, node: NodeId) {
        if let Some(removed) = self.graph.nodes.remove(&node) {
            self.graph.links.retain(|_, link| {
                !removed.ports.contains(&link.output_port)
                    && !removed.ports.contains(&link.input_port)
            });
            for port in removed.ports {
                self.graph.ports.remove(&port);
            }
        }
    }
}

impl GraphDriver for DemoDriver {
    fn set_meter_policy(&mut self, policy: crate::MeterPolicy) -> BackendResult<()> {
        self.meter_policy = policy;
        Ok(())
    }

    fn audio_meters(&mut self) -> BackendResult<Vec<crate::AudioMeter>> {
        if self.meter_policy == crate::MeterPolicy::Disabled {
            return Ok(Vec::new());
        }
        Ok(demo_meters(&self.graph, self.meter_epoch.elapsed()))
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            topology: true,
            connect: true,
            disconnect: true,
            volume: true,
            mute: true,
            meters: true,
            effects: true,
            relay: false,
            recorders: true,
            video: true,
        }
    }

    fn refresh(&mut self) -> BackendResult<Vec<Node>> {
        Ok(self.graph.nodes.values().cloned().collect())
    }

    fn connect(&mut self, src: PortId, dst: PortId) -> BackendResult<Link> {
        if self
            .forced_failures
            .as_ref()
            .is_some_and(|forced| forced.connects.contains(&(src, dst)))
        {
            return Err(BackendError::native("connect refused by the test driver"));
        }
        let link_id = self.allocate_link_id();
        let link = self.graph.add_link(link_id, src, dst)?;
        Ok(link)
    }

    fn disconnect(&mut self, link: LinkId) -> BackendResult<Link> {
        let endpoints = self
            .graph
            .links
            .get(&link)
            .map(|link| (link.output_port, link.input_port));
        if self.forced_failures.as_ref().is_some_and(|forced| {
            forced.disconnects.contains(&link)
                || endpoints.is_some_and(|pair| forced.disconnect_pairs.contains(&pair))
        }) {
            return Err(BackendError::native(
                "disconnect refused by the test driver",
            ));
        }
        Ok(self.graph.remove_link(link)?)
    }

    fn is_link_mutable(&self, link: LinkId) -> bool {
        self.graph.link(link).is_some() && !self.observed_links.contains(&link)
    }

    fn set_node_position(&mut self, node: NodeId, position: [f32; 2]) -> BackendResult<()> {
        if self.forced_failures.as_ref().is_some_and(|forced| {
            forced
                .positions
                .contains(&(node, [position[0].to_bits(), position[1].to_bits()]))
        }) {
            return Err(BackendError::native(
                "node position refused by the test driver",
            ));
        }
        self.graph
            .nodes
            .get_mut(&node)
            .ok_or(GraphError::MissingNode(node))?
            .position = position;
        Ok(())
    }

    fn set_node_mute(&mut self, node: NodeId, muted: bool) -> BackendResult<()> {
        if !self.graph.nodes.contains_key(&node) {
            return Err(GraphError::MissingNode(node).into());
        }
        self.audio_controls.entry(node).or_default().muted = muted;
        Ok(())
    }

    fn set_node_volume(&mut self, node: NodeId, volume: f32) -> BackendResult<()> {
        if !self.graph.nodes.contains_key(&node) {
            return Err(GraphError::MissingNode(node).into());
        }
        self.audio_controls.entry(node).or_default().volume = volume.clamp(0.0, DEMO_MAX_VOLUME);
        Ok(())
    }

    /// The demo driver owns its controls outright, so this is a real read of
    /// backend state rather than a placeholder. Effect nodes carry no audio
    /// controls, exactly as a DSP node would not on a native backend.
    fn node_audio_state(&self, node: NodeId) -> BackendResult<NodeAudioState> {
        let record = self
            .graph
            .nodes
            .get(&node)
            .ok_or(GraphError::MissingNode(node))?;
        if matches!(record.node_type, NodeType::Effect | NodeType::Recorder) {
            return Ok(NodeAudioState::UNSUPPORTED);
        }
        let control = self.audio_controls.get(&node).copied().unwrap_or_default();
        Ok(NodeAudioState::readable(control.volume, control.muted))
    }

    fn node_capabilities(&self, node: NodeId) -> NodeCapabilities {
        let Ok(state) = self.node_audio_state(node) else {
            return NodeCapabilities::NONE;
        };
        let mut capabilities = state.control_capabilities();
        // Effect nodes are pass-through DSP: nothing to meter and nothing to
        // control, so they must not be given a meter either.
        if state.is_supported() {
            capabilities.volume_max = DEMO_MAX_VOLUME;
            capabilities.meter_peak = true;
            capabilities.meter_rms = true;
        }
        capabilities
    }

    fn graph(&self) -> &Graph {
        &self.graph
    }

    fn is_node_type(&self, node_type: NodeType) -> bool {
        matches!(
            node_type,
            NodeType::PipeWire | NodeType::Effect | NodeType::Recorder
        )
    }

    fn allow_connection(&mut self, output: &PortKey, input: &PortKey) {
        self.suppressed_connections
            .retain(|(out, inp)| out != output || inp != input);
    }

    fn suppress_connection(&mut self, output: &PortKey, input: &PortKey) {
        self.mark_connection_suppressed(output.clone(), input.clone());
    }
}

#[cfg(feature = "relay")]
impl crate::api::RelayDriver for DemoDriver {}

fn demo_meters(graph: &Graph, elapsed: std::time::Duration) -> Vec<crate::AudioMeter> {
    let elapsed = elapsed.as_secs_f32();
    graph
        .nodes
        .values()
        .filter(|node| {
            node.ports.iter().any(|port_id| {
                graph
                    .port(*port_id)
                    .is_some_and(|port| port.port_type == PortType::Audio)
            })
        })
        .map(|node| {
            let phase = elapsed * (1.3 + (node.id.0 % 5) as f32 * 0.19) + (node.id.0 % 17) as f32;
            let rms = (0.07 + phase.sin().abs() * 0.58).clamp(0.0, 1.0);
            let peak = (rms + 0.12 + (phase * 1.7).sin().abs() * 0.18).clamp(0.0, 1.0);
            crate::AudioMeter {
                node_id: node.id,
                port_id: None,
                rms,
                peak,
                age_ms: 0,
                available: true,
            }
        })
        .collect()
}
