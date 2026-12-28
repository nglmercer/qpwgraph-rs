//! Resolve the locally selected relay route against the current graph.

use super::*;
use crate::pipewire::registry::DefaultDevice;

/// Desired route: link pairs plus source/sink ids and a human description.
pub type RelayLocalDesiredRoute = Option<(Vec<(PortId, PortId)>, String, String, String)>;

#[derive(Clone, Debug)]
pub struct RelayLocalRouter {
    pub mode: Option<RelayMode>,
    pub send_source: RelaySendSource,
    pub receive_sink: RelayReceiveSink,
    pub enabled: bool,
    pub link_ids: Vec<u64>,
    pub state: RelayLocalRouteState,
}

impl Default for RelayLocalRouter {
    fn default() -> Self {
        Self {
            mode: None,
            send_source: RelaySendSource::DefaultInput,
            receive_sink: RelayReceiveSink::DefaultOutput,
            enabled: true,
            link_ids: Vec::new(),
            state: RelayLocalRouteState::default(),
        }
    }
}

impl RelayLocalRouter {
    pub fn playback_state(&self) -> RelayPlaybackState {
        if !self.enabled || self.state.mode != Some(RelayMode::Receiver) {
            RelayPlaybackState::Disabled
        } else if self.state.active {
            RelayPlaybackState::Connected
        } else {
            RelayPlaybackState::WaitingForSink
        }
    }

    pub fn set_mode(&mut self, mode: RelayMode) {
        self.mode = Some(mode);
    }

    pub fn set_send_source(&mut self, source: RelaySendSource) {
        self.send_source = source;
    }

    pub fn set_receive_sink(&mut self, sink: RelayReceiveSink) {
        self.receive_sink = sink;
    }

    fn node_has_audio_direction(graph: &Graph, node_id: NodeId, source: bool) -> bool {
        graph.node(node_id).is_some_and(|node| {
            node.ports.iter().any(|port_id| {
                graph.port(*port_id).is_some_and(|port| {
                    (source && port.direction.is_source() || !source && port.direction.is_sink())
                        && (port.port_type == PortType::Audio
                            || port.port_type == PortType::Unknown)
                })
            })
        })
    }

    fn find_node(
        graph: &Graph,
        registry: &BTreeMap<u32, NodeRecord>,
        selector: &str,
        source: bool,
    ) -> Option<(NodeId, String)> {
        // Endpoint ids are kind-qualified (`input:`, `monitor:`, or
        // `output:`) so the UI cannot accidentally feed a receive selector
        // into the send list. The graph lookup still targets the underlying
        // PipeWire node name/serial.
        let selector = selector
            .strip_prefix("input:")
            .or_else(|| selector.strip_prefix("monitor:"))
            .or_else(|| selector.strip_prefix("output:"))
            .unwrap_or(selector);
        let serial = selector
            .strip_prefix("serial:")
            .and_then(|id| id.parse().ok());
        Self::find_endpoint(graph, registry, selector, serial, source)
    }

    fn find_default_node(
        graph: &Graph,
        registry: &BTreeMap<u32, NodeRecord>,
        default: Option<&DefaultDevice>,
        source: bool,
    ) -> Option<(NodeId, String)> {
        let default = default?;
        Self::find_endpoint(graph, registry, &default.name, default.serial, source)
    }

    fn find_endpoint(
        graph: &Graph,
        registry: &BTreeMap<u32, NodeRecord>,
        name: &str,
        serial: Option<u64>,
        source: bool,
    ) -> Option<(NodeId, String)> {
        graph
            .nodes
            .values()
            .filter(|node| node.name != RELAY_SOURCE_NAME && node.name != RELAY_SINK_NAME)
            .find(|node| {
                let matches = node.name == name
                    || serial.is_some_and(|serial| node.serial == Some(serial))
                    || registry
                        .get(&native_node_id(node.id))
                        .is_some_and(|record| record.name == name);
                matches && Self::node_has_audio_direction(graph, node.id, source)
            })
            .map(|node| (node.id, node.name.clone()))
    }

    fn find_audio_ports(
        graph: &Graph,
        node_id: NodeId,
        source: bool,
        monitor: bool,
    ) -> Option<(PortId, PortId)> {
        let node = graph.node(node_id)?;
        let all: Vec<_> = node
            .ports
            .iter()
            .filter_map(|id| graph.port(*id))
            .filter(|port| {
                let matches_direction = if source {
                    port.direction.is_source()
                } else {
                    port.direction.is_sink()
                };
                matches_direction
                    && matches!(port.port_type, PortType::Audio | PortType::Unknown)
                    && (!monitor || port.name.to_ascii_lowercase().contains("monitor"))
            })
            .collect();
        if all.is_empty() && monitor {
            // Some PipeWire versions omit "monitor" from the port name but
            // expose monitor output ports on the sink node. The node was
            // selected from default sink metadata, so a source port here is
            // still the monitor rather than an unrelated physical input.
            return Self::find_audio_ports(graph, node_id, source, false);
        }
        if let [mono] = all.as_slice() {
            return Some((mono.id, mono.id));
        }
        let channel = |name: &str| {
            all.iter()
                .find(|port| port.channel.as_deref() == Some(name) || port.name.contains(name))
                .map(|port| port.id)
        };
        let (fl, fr) = (channel("FL")?, channel("FR")?);
        (fl != fr).then_some((fl, fr))
    }

    fn relay_sink_ports(graph: &Graph) -> Option<(PortId, PortId)> {
        let node_id = graph
            .nodes
            .values()
            .find(|node| node.name == RELAY_SINK_NAME)
            .map(|node| node.id)?;
        Self::find_audio_ports(graph, node_id, false, false)
    }

    fn relay_source_ports(graph: &Graph) -> Option<(PortId, PortId)> {
        let node_id = graph
            .nodes
            .values()
            .find(|node| node.name == RELAY_SOURCE_NAME)
            .map(|node| node.id)?;
        Self::find_audio_ports(graph, node_id, true, false)
    }

    /// Calculate the only automatic route allowed for [self]. Manual graph
    /// choices intentionally return `None`, leaving ordinary patchbay links
    /// under user control.
    pub fn desired_links(
        &self,
        graph: &Graph,
        registry: &BTreeMap<u32, NodeRecord>,
        default_source: Option<&DefaultDevice>,
        default_sink: Option<&DefaultDevice>,
    ) -> RelayLocalDesiredRoute {
        if !self.enabled {
            return None;
        }
        match self.mode? {
            RelayMode::Emitter => {
                let source = match &self.send_source {
                    RelaySendSource::DefaultInput => {
                        Self::find_default_node(graph, registry, default_source, true)?
                    }
                    RelaySendSource::InputDevice(selector)
                    | RelaySendSource::OutputMonitor(selector) => {
                        Self::find_node(graph, registry, selector, true)?
                    }
                    RelaySendSource::DefaultOutputMonitor => {
                        // The default sink metadata names the playback node;
                        // the route consumes that node's source monitor
                        // ports.
                        Self::find_default_node(graph, registry, default_sink, true)?
                    }
                    // Application selectors are a Windows process-loopback
                    // concept. PipeWire already exposes application streams
                    // as graph nodes, so an opaque Windows selector cannot be
                    // resolved here.
                    RelaySendSource::Application(_) | RelaySendSource::ManualGraph => return None,
                };
                let monitor = matches!(
                    &self.send_source,
                    RelaySendSource::DefaultOutputMonitor | RelaySendSource::OutputMonitor(_)
                );
                let (source_fl, source_fr) =
                    Self::find_audio_ports(graph, source.0, true, monitor)?;
                let (sink_fl, sink_fr) = Self::relay_sink_ports(graph)?;
                Some((
                    vec![(source_fl, sink_fl), (source_fr, sink_fr)],
                    source.1.clone(),
                    RELAY_SINK_NAME.to_owned(),
                    format!("{} -> Relay Speaker", source.1),
                ))
            }
            RelayMode::Receiver => {
                let sink = match &self.receive_sink {
                    RelayReceiveSink::DefaultOutput => {
                        Self::find_default_node(graph, registry, default_sink, false)?
                    }
                    RelayReceiveSink::OutputDevice(selector) => {
                        Self::find_node(graph, registry, selector, false)?
                    }
                    RelayReceiveSink::ManualGraph | RelayReceiveSink::VirtualMicrophone => {
                        return None
                    }
                };
                let (source_fl, source_fr) = Self::relay_source_ports(graph)?;
                let (sink_fl, sink_fr) = Self::find_audio_ports(graph, sink.0, false, false)?;
                Some((
                    vec![(source_fl, sink_fl), (source_fr, sink_fr)],
                    RELAY_SOURCE_NAME.to_owned(),
                    sink.1.clone(),
                    format!("Relay Microphone -> {}", sink.1),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_status_tracks_only_the_active_receiver() {
        let mut router = RelayLocalRouter::default();
        assert_eq!(router.playback_state(), RelayPlaybackState::Disabled);
        router.state.mode = Some(RelayMode::Receiver);
        assert_eq!(router.playback_state(), RelayPlaybackState::WaitingForSink);
        router.state.active = true;
        assert_eq!(router.playback_state(), RelayPlaybackState::Connected);
        router.enabled = false;
        assert_eq!(router.playback_state(), RelayPlaybackState::Disabled);
        router.enabled = true;
        router.state.mode = Some(RelayMode::Emitter);
        assert_eq!(router.playback_state(), RelayPlaybackState::Disabled);
    }

    #[test]
    fn saved_receiver_selector_links_the_right_channels_after_renumbering() {
        let mut graph = Graph::default();
        graph
            .add_node(Node::new(NodeId(4), RELAY_SOURCE_NAME, NodeType::PipeWire))
            .unwrap();
        graph
            .add_node(Node::new(NodeId(8), "output", NodeType::PipeWire).with_serial(101))
            .unwrap();
        for (id, node, direction, channel) in [
            (11, 4, Direction::Source, "FR"),
            (12, 4, Direction::Source, "FL"),
            (13, 8, Direction::Sink, "FL"),
            (14, 8, Direction::Sink, "FR"),
        ] {
            graph
                .add_port(
                    Port::new(
                        PortId(id),
                        NodeId(node),
                        channel,
                        direction,
                        PortType::Audio,
                    )
                    .with_channel(channel),
                )
                .unwrap();
        }
        let mut router = RelayLocalRouter::default();
        router.set_mode(RelayMode::Receiver);
        router.set_receive_sink(RelayReceiveSink::OutputDevice("output:serial:101".into()));
        let registry = BTreeMap::new();
        let route = router.desired_links(&graph, &registry, None, None).unwrap();
        assert_eq!(
            route.0,
            [(PortId(12), PortId(13)), (PortId(11), PortId(14))]
        );
        assert_eq!(
            router.desired_links(&graph, &registry, None, None),
            Some(route)
        );
        router.set_receive_sink(RelayReceiveSink::ManualGraph);
        assert!(router
            .desired_links(&graph, &registry, None, None)
            .is_none());
    }

    #[test]
    fn missing_endpoints_never_produce_links() {
        let mut router = RelayLocalRouter::default();
        for mode in [RelayMode::Emitter, RelayMode::Receiver] {
            router.set_mode(mode);
            assert!(router
                .desired_links(&Graph::default(), &BTreeMap::new(), None, None)
                .is_none());
        }
    }
}
