//! Route mutations by the namespace encoded in the original graph ID.
use super::*;
use pw_graph_backend::{AudioMeter, ConnectionSupport};
use pw_graph_core::PortKey;

pub fn route_for_ports(src: PortId, dst: PortId) -> Result<BackendKind, &'static str> {
    let source = backend_for_port(src).ok_or("source port has an unknown backend namespace")?;
    let destination =
        backend_for_port(dst).ok_or("destination port has an unknown backend namespace")?;
    match (source, destination) {
        (a, b) if a == b => Ok(a),
        (BackendKind::PipeWire, BackendKind::AlsaMidi)
        | (BackendKind::AlsaMidi, BackendKind::PipeWire) => {
            Err("connections cannot cross PipeWire and ALSA MIDI backends")
        }
        _ => Err("connections cannot cross native backends"),
    }
}

fn link_owner(link: &Link) -> Option<BackendKind> {
    backend_for_link(link.id).or_else(|| route_for_ports(link.output_port, link.input_port).ok())
}

impl CompositeDriver {
    fn node_driver_mut(&mut self, node: NodeId) -> BackendResult<&mut dyn GraphDriver> {
        let kind =
            backend_for_node(node).ok_or_else(|| Self::unsupported("unknown node namespace"))?;
        self.require_child(kind)
    }

    // Saved keys can outlive the native port IDs. Select a driver that
    // understands both endpoints, even while one is temporarily absent.
    fn key_driver_mut(
        &mut self,
        output: &PortKey,
        input: &PortKey,
    ) -> Option<&mut dyn GraphDriver> {
        let kind = BACKENDS.into_iter().find(|&kind| {
            self.child(kind).is_some_and(|driver| {
                driver.is_port_type(output.port_type) && driver.is_port_type(input.port_type)
            })
        })?;
        self.child_mut(kind)
    }

    fn update_links(&mut self, kind: BackendKind) -> BackendResult<()> {
        // MIDI and direct media commit their own graphs synchronously. A
        // second scan could fail after a successful native edit. Only session
        // backends need to reconcile server-assigned IDs here.
        if matches!(kind, BackendKind::PipeWire | BackendKind::WindowsAudio) {
            self.require_child(kind)?.refresh()?;
        }
        self.rebuild_merged_graph()?;
        Ok(())
    }
}

impl GraphDriver for CompositeDriver {
    fn media_diagnostics(&self) -> Option<pw_graph_backend::MediaDiagnostics> {
        self.media.as_ref()?.media_diagnostics()
    }

    fn capabilities(&self) -> BackendCapabilities {
        self.children()
            .fold(BackendCapabilities::default(), |all, child| {
                all.union(child.capabilities())
            })
    }

    fn graph(&self) -> &Graph {
        &self.graph
    }

    fn refresh(&mut self) -> BackendResult<Vec<Node>> {
        self.refresh_children(true)
    }
    fn refresh_if_needed(&mut self) -> BackendResult<Vec<Node>> {
        self.refresh_children(false)
    }
    fn reports_graph_changes(&self) -> bool {
        let mut children = self.children().peekable();
        children.peek().is_some() && children.all(GraphDriver::reports_graph_changes)
    }
    fn graph_dirty(&self) -> bool {
        self.children().any(GraphDriver::graph_dirty)
    }
    fn is_node_type(&self, ty: NodeType) -> bool {
        self.children().any(|driver| driver.is_node_type(ty))
    }
    fn is_port_type(&self, ty: PortType) -> bool {
        self.children().any(|driver| driver.is_port_type(ty))
    }

    fn connect(&mut self, src: PortId, dst: PortId) -> BackendResult<Link> {
        let kind = route_for_ports(src, dst).map_err(Self::unsupported)?;
        let link = self.require_child(kind)?.connect(src, dst)?;
        self.update_links(kind)?;
        Ok(link)
    }

    fn disconnect(&mut self, id: LinkId) -> BackendResult<Link> {
        let link = self.graph.link(id).ok_or(GraphError::MissingLink(id))?;
        let kind = link_owner(link).ok_or_else(|| Self::unsupported("unknown link namespace"))?;
        let removed = self.require_child(kind)?.disconnect(id)?;
        self.update_links(kind)?;
        Ok(removed)
    }

    fn is_link_mutable(&self, id: LinkId) -> bool {
        self.graph
            .link(id)
            .and_then(link_owner)
            .and_then(|kind| self.child(kind))
            .is_some_and(|driver| driver.is_link_mutable(id))
    }

    fn connection_support(&self, output: PortId, input: PortId) -> ConnectionSupport {
        route_for_ports(output, input)
            .ok()
            .and_then(|kind| self.child(kind))
            .map_or(ConnectionSupport::Unsupported, |driver| {
                driver.connection_support(output, input)
            })
    }

    fn allow_connection(&mut self, output: &PortKey, input: &PortKey) {
        if let Some(driver) = self.key_driver_mut(output, input) {
            driver.allow_connection(output, input);
        }
    }
    fn suppress_connection(&mut self, output: &PortKey, input: &PortKey) {
        if let Some(driver) = self.key_driver_mut(output, input) {
            driver.suppress_connection(output, input);
        }
    }
    fn node_supports_routing(&self, node: NodeId) -> bool {
        backend_for_node(node)
            .and_then(|kind| self.child(kind))
            .is_some_and(|driver| driver.node_supports_routing(node))
    }
    fn set_node_position(&mut self, node: NodeId, position: [f32; 2]) -> BackendResult<()> {
        self.node_driver_mut(node)?
            .set_node_position(node, position)?;
        if let Some(projected) = self.graph.nodes.get_mut(&node) {
            projected.position = position;
        }
        Ok(())
    }
    fn node_audio_state(&self, node: NodeId) -> BackendResult<NodeAudioState> {
        backend_for_node(node)
            .and_then(|kind| self.child(kind))
            .ok_or_else(|| Self::unsupported("node backend is unavailable"))?
            .node_audio_state(node)
    }
    fn node_capabilities(&self, node: NodeId) -> NodeCapabilities {
        backend_for_node(node)
            .and_then(|kind| self.child(kind))
            .map_or(NodeCapabilities::NONE, |driver| {
                driver.node_capabilities(node)
            })
    }
    fn set_node_mute(&mut self, node: NodeId, muted: bool) -> BackendResult<()> {
        self.node_driver_mut(node)?.set_node_mute(node, muted)
    }
    fn set_node_volume(&mut self, node: NodeId, volume: f32) -> BackendResult<()> {
        self.node_driver_mut(node)?.set_node_volume(node, volume)
    }
    fn audio_meters(&mut self) -> BackendResult<Vec<AudioMeter>> {
        self.audio_mut()
            .map_or_else(|| Ok(Vec::new()), |driver| driver.audio_meters())
    }
    fn set_meter_policy(&mut self, policy: MeterPolicy) -> BackendResult<()> {
        self.audio_mut()
            .map_or(Ok(()), |d| d.set_meter_policy(policy))
    }
    fn request_meters(&mut self, nodes: &BTreeSet<NodeId>) -> BackendResult<()> {
        self.audio_mut().map_or(Ok(()), |d| d.request_meters(nodes))
    }
    fn reset_audio_config(&mut self) -> BackendResult<()> {
        self.audio_mut().map_or(Ok(()), |d| d.reset_audio_config())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_graph_backend::DemoDriver;
    use pw_graph_core::{encode_backend_id, BackendNamespace, Direction, Port};

    #[test]
    fn direct_links_and_controls_are_owned_by_the_media_driver() {
        let id = |n| encode_backend_id(BackendNamespace::NativeMedia, n);
        let mut graph = Graph::default();
        let output = PortId(id(1));
        let input = PortId(id(2));
        let monitor = PortId(id(3));
        let node = NodeId(output.0);
        for (port, name, direction) in [
            (output, "Source", Direction::Source),
            (input, "Sink", Direction::Sink),
            (monitor, "Monitor", Direction::Sink),
        ] {
            let node = NodeId(port.0);
            graph
                .add_node(Node::new(node, name, NodeType::NativeMedia))
                .unwrap();
            graph
                .add_port(Port::new(port, node, name, direction, PortType::Audio))
                .unwrap();
        }
        let observed = LinkId(id(4));
        graph.add_link(observed, output, monitor).unwrap();
        let mut media = DemoDriver::new(graph);
        media.mark_link_observed(observed);
        let mut driver = CompositeDriver {
            media: Some(Box::new(media)),
            ..Default::default()
        };
        driver.refresh().unwrap();
        assert!(!driver.is_link_mutable(observed));
        assert!(!driver.supports_recorders());
        let output_key = driver.graph().port_key(output).unwrap();
        let mut input_key = driver.graph().port_key(input).unwrap();
        assert!(driver.key_driver_mut(&output_key, &input_key).is_some());
        input_key.port_type = PortType::MidiAlsa;
        assert!(driver.key_driver_mut(&output_key, &input_key).is_none());
        assert_eq!(
            driver.connection_support(output, input),
            ConnectionSupport::Route
        );
        let link = driver.connect(output, input).unwrap();
        assert!(driver.is_link_mutable(link.id));
        assert!(driver.node_capabilities(node).has_any_control());
        driver.set_node_volume(node, 0.25).unwrap();
        driver.set_node_mute(node, true).unwrap();
        driver.set_node_position(node, [20., 30.]).unwrap();
        assert_eq!(
            driver.node_audio_state(node).unwrap(),
            NodeAudioState::readable(0.25, true)
        );
        assert_eq!(driver.graph().nodes[&node].position, [20., 30.]);
        driver.disconnect(link.id).unwrap();
        assert!(!driver.is_link_mutable(link.id));
        assert_eq!(driver.graph().nodes[&node].position, [20., 30.]);
        assert_eq!(driver.graph().links.len(), 1);
        assert!(driver.graph().link(observed).is_some());
    }
}
