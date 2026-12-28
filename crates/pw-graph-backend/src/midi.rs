//! Project qpw-midi endpoints into the platform's existing graph namespace.
//! All native handles and subscriptions live in the MIDI library.
use crate::{
    BackendCapabilities, BackendError, BackendResult, ConnectionSupport, EffectDriver, GraphDriver,
};
use pw_graph_core::{
    decode_backend_local_id, encode_backend_id, BackendNamespace, Direction, Graph, GraphError,
    Link, LinkId, Node, NodeId, NodeType, Port, PortId, PortType, LOCAL_ID_MASK,
};
use qpw_midi::{Backend, Native, Patchbay, Route, Snapshot};
use std::collections::BTreeMap;

#[cfg(target_os = "linux")]
const PLATFORM: (BackendNamespace, NodeType, PortType) = (
    BackendNamespace::AlsaMidi,
    NodeType::AlsaMidi,
    PortType::MidiAlsa,
);
#[cfg(windows)]
const PLATFORM: (BackendNamespace, NodeType, PortType) = (
    BackendNamespace::WindowsMidi,
    NodeType::WindowsMidi,
    PortType::MidiJack,
);

fn graph_id(local: u64) -> BackendResult<u64> {
    if local > LOCAL_ID_MASK {
        return Err(BackendError::native("MIDI ID exceeds the graph namespace"));
    }
    Ok(encode_backend_id(PLATFORM.0, local))
}
fn route(source: PortId, sink: PortId) -> Route {
    Route {
        source: decode_backend_local_id(source.0),
        sink: decode_backend_local_id(sink.0),
    }
}

/// One application-owned patchbay. Tests substitute only the MIDI session.
#[derive(Debug)]
pub struct MidiDriver<B = Native> {
    bay: Patchbay<B>,
    graph: Graph,
    positions: BTreeMap<NodeId, [f32; 2]>,
    #[cfg(windows)]
    next_link: u64,
}

impl MidiDriver<Native> {
    pub fn new() -> BackendResult<Self> {
        let native = Native::open()
            .map_err(|e| BackendError::native(format!("MIDI initialization failed: {e}")))?;
        Self::with_backend(native)
    }
}

impl<B: Backend> MidiDriver<B> {
    pub fn with_backend(backend: B) -> BackendResult<Self> {
        let bay = Patchbay::new(backend).map_err(BackendError::native)?;
        let mut driver = Self {
            bay,
            graph: Graph::default(),
            positions: BTreeMap::new(),
            #[cfg(windows)]
            next_link: 1,
        };
        driver.project()?;
        Ok(driver)
    }

    #[cfg(target_os = "linux")]
    fn new_link_id(&mut self, pair: Route) -> BackendResult<LinkId> {
        // Retain the old ALSA subscription key. A duplex sink has an additional
        // direction bit above the two original 16-bit fields.
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in (pair.source as u32)
            .to_le_bytes()
            .into_iter()
            .chain((pair.sink as u32).to_le_bytes())
        {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x1000_0000_01b3);
        }
        Ok(LinkId(graph_id(
            (hash ^ (pair.sink >> 32)) & LOCAL_ID_MASK,
        )?))
    }

    #[cfg(windows)]
    fn new_link_id(&mut self, _pair: Route) -> BackendResult<LinkId> {
        let id = graph_id(self.next_link)?;
        self.next_link += 1;
        Ok(LinkId(id))
    }

    fn endpoints(view: &Snapshot, positions: &BTreeMap<NodeId, [f32; 2]>) -> BackendResult<Graph> {
        let mut graph = Graph::default();
        for device in &view.devices {
            let id = NodeId(graph_id(device.id)?);
            let node = Node::new(id, &device.name, PLATFORM.1);
            // Use the WinMM interface identity as a hint for equally named devices.
            // ALSA client numbers can be reused and are only session addresses.
            #[cfg(windows)]
            let node = node.with_serial(device.id);
            graph.add_node(node)?;
        }
        for port in &view.ports {
            let direction = match port.direction {
                qpw_midi::Direction::Source => Direction::Source,
                qpw_midi::Direction::Sink => Direction::Sink,
            };
            graph.add_port(Port::new(
                PortId(graph_id(port.id)?),
                NodeId(graph_id(port.device)?),
                &port.name,
                direction,
                PLATFORM.2,
            ))?;
        }
        for (id, default) in graph.default_node_positions() {
            if let Some(node) = graph.nodes.get_mut(&id) {
                node.position = positions.get(&id).copied().unwrap_or(default);
            }
        }
        Ok(graph)
    }

    fn project(&mut self) -> BackendResult<()> {
        let mut next = Self::endpoints(self.bay.view(), &self.positions)?;
        let existing: BTreeMap<_, _> = self
            .graph
            .links
            .values()
            .map(|l| (route(l.output_port, l.input_port), l.id))
            .collect();
        for i in 0..self.bay.view().routes.len() {
            let pair = self.bay.view().routes[i];
            let id = match existing.get(&pair) {
                Some(&id) => id,
                None => self.new_link_id(pair)?,
            };
            next.insert_existing_link(Link {
                id,
                output_port: PortId(graph_id(pair.source)?),
                input_port: PortId(graph_id(pair.sink)?),
            })?;
        }
        self.graph = next;
        Ok(())
    }
}

impl<B: Backend> EffectDriver for MidiDriver<B> {}
#[cfg(feature = "relay")]
impl<B: Backend> crate::RelayDriver for MidiDriver<B> {}

impl<B: Backend> GraphDriver for MidiDriver<B> {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            topology: true,
            connect: true,
            disconnect: true,
            ..Default::default()
        }
    }

    fn refresh(&mut self) -> BackendResult<Vec<Node>> {
        self.bay.refresh().map_err(BackendError::native)?;
        self.project()?;
        Ok(self.graph.nodes.values().cloned().collect())
    }

    fn graph(&self) -> &Graph {
        &self.graph
    }

    fn set_node_position(&mut self, node: NodeId, position: [f32; 2]) -> BackendResult<()> {
        self.graph
            .nodes
            .get_mut(&node)
            .ok_or(GraphError::MissingNode(node))?
            .position = position;
        self.positions.insert(node, position);
        Ok(())
    }

    fn node_supports_routing(&self, node: NodeId) -> bool {
        self.graph.node(node).is_some_and(|n| {
            n.ports.iter().any(|p| {
                self.bay
                    .view()
                    .port(decode_backend_local_id(p.0))
                    .is_some_and(|port| port.connectable)
            })
        })
    }

    fn connection_support(&self, source: PortId, sink: PortId) -> ConnectionSupport {
        if self.graph.port(source).is_some()
            && self.graph.port(sink).is_some()
            && self.bay.view().editable(route(source, sink))
        {
            ConnectionSupport::Route
        } else {
            ConnectionSupport::Unsupported
        }
    }

    fn is_link_mutable(&self, id: LinkId) -> bool {
        self.graph
            .link(id)
            .is_some_and(|l| self.bay.view().editable(route(l.output_port, l.input_port)))
    }

    fn connect(&mut self, src: PortId, dst: PortId) -> BackendResult<Link> {
        let pair = route(src, dst);
        if self
            .graph
            .links
            .values()
            .any(|l| l.output_port == src && l.input_port == dst)
        {
            return Err(GraphError::DuplicateConnection(src, dst).into());
        }
        let id = self.new_link_id(pair)?;
        // Validate graph IDs before asking the OS. Undo the local entry
        // when the device disappears or declines the connection.
        let link = self.graph.add_link(id, src, dst)?;
        if let Err(error) = self.bay.connect(pair) {
            self.graph.remove_link(id)?;
            return Err(BackendError::native(error));
        }
        Ok(link)
    }

    fn disconnect(&mut self, id: LinkId) -> BackendResult<Link> {
        let link = self.graph.link(id).ok_or(GraphError::MissingLink(id))?;
        self.bay
            .disconnect(route(link.output_port, link.input_port))
            .map_err(BackendError::native)?;
        Ok(self.graph.remove_link(id)?)
    }

    fn is_node_type(&self, ty: NodeType) -> bool {
        ty == PLATFORM.1
    }
    fn is_port_type(&self, ty: PortType) -> bool {
        ty == PLATFORM.2
    }
}

#[cfg(test)]
mod tests;
