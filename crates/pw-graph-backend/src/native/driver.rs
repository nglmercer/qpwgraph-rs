//! Direct I/O control plane. Each device has one interleaved port.
use super::worker::{Devices, Stream, System, Worker};
use crate::{
    nodes_to_meter,
    router::{
        DestinationSpec, RouteId, RouteSpec, RouterConfig, RouterCore, RouterError, RouterThread,
        SinkId, SourceId,
    },
    AudioMeter, BackendCapabilities, BackendError, BackendResult, EffectDriver, GraphDriver,
    MeterPolicy, NodeAudioState, NodeCapabilities,
};
use pw_graph_core::{
    encode_backend_id, BackendNamespace, Direction, Graph, GraphError, Link, LinkId, Node, NodeId,
    NodeType, Port, PortId, PortType,
};
use qpw_devices::{Device, Kind};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

type Inventory = BTreeMap<PortId, (Kind, Device)>;

fn id(local: u64) -> u64 {
    encode_backend_id(BackendNamespace::NativeMedia, local)
}

#[derive(Clone, Copy)]
struct Control {
    volume: f32,
    muted: bool,
}

impl Control {
    fn gain(self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.volume
        }
    }
}

/// Physical streams open only on connection.
pub struct MediaDriver {
    devices: Box<dyn Devices>,
    graph: Graph,
    inventory: Inventory,
    controls: BTreeMap<NodeId, Control>,
    router: Option<RouterThread>,
    workers: BTreeMap<PortId, Worker>,
    next_id: u64,
    scanned: Option<Instant>,
    policy: MeterPolicy,
    requested: BTreeSet<NodeId>,
}

impl Default for MediaDriver {
    fn default() -> Self {
        Self::new(Box::new(System))
    }
}

impl MediaDriver {
    fn new(devices: Box<dyn Devices>) -> Self {
        Self {
            devices,
            graph: Graph::default(),
            inventory: Inventory::new(),
            controls: BTreeMap::new(),
            router: None,
            workers: BTreeMap::new(),
            next_id: 1,
            scanned: None,
            policy: MeterPolicy::default(),
            requested: BTreeSet::new(),
        }
    }

    fn allocate(&mut self) -> u64 {
        self.next_id += 1;
        id(self.next_id)
    }

    fn scan(&mut self) -> BackendResult<()> {
        let mut graph = Graph::default();
        let mut inventory = Inventory::new();
        let mut controls = BTreeMap::new();
        for kind in [Kind::AudioInput, Kind::AudioOutput, Kind::Video] {
            for device in self.devices.list(kind).map_err(BackendError::native)? {
                // Preserve IDs across reordering. A new path never inherits an existing link.
                let port = self
                    .inventory
                    .iter()
                    .find(|(_, (k, d))| *k == kind && d.path == device.path)
                    .map(|(p, _)| *p)
                    .unwrap_or_else(|| PortId(self.allocate()));
                let node = NodeId(port.0);
                let (class, direction, ty, label) = match kind {
                    Kind::AudioInput => (
                        "Audio/Source",
                        Direction::Source,
                        PortType::Audio,
                        "Capture",
                    ),
                    Kind::AudioOutput => {
                        ("Audio/Sink", Direction::Sink, PortType::Audio, "Playback")
                    }
                    Kind::Video => ("Video/Source", Direction::Source, PortType::Video, "Camera"),
                };
                let mut item = Node::new(node, &device.name, NodeType::NativeMedia);
                item.identity.media_class = class.into();
                item.identity.object_path = Some(device.path.to_string_lossy().into_owned());
                item.position = self.graph.node(node).map_or([0.0; 2], |n| n.position);
                graph.add_node(item)?;
                graph.add_port(Port::new(port, node, label, direction, ty))?;
                if ty == PortType::Audio {
                    controls.insert(
                        node,
                        self.controls.get(&node).copied().unwrap_or(Control {
                            volume: 1.0,
                            muted: false,
                        }),
                    );
                }
                inventory.insert(port, (kind, device));
            }
        }
        // Each connected camera gets its own preview window.
        let preview = NodeId(id(1));
        let mut display = Node::new(preview, "qpw-media Preview", NodeType::NativeMedia);
        display.identity.media_class = "Video/Sink".into();
        display.position = self.graph.node(preview).map_or([0.0; 2], |n| n.position);
        graph.add_node(display)?;
        graph.add_port(Port::new(
            PortId(preview.0),
            preview,
            "Display",
            Direction::Sink,
            PortType::Video,
        ))?;
        for link in self.graph.links.values() {
            if graph.port(link.output_port).is_some() && graph.port(link.input_port).is_some() {
                graph.insert_existing_link(link.clone())?;
            }
        }
        if graph.links != self.graph.links {
            self.apply(&graph)?;
        }
        self.graph = graph;
        self.inventory = inventory;
        self.controls = controls;
        self.scanned = Some(Instant::now());
        Ok(())
    }

    fn routes(&self, graph: &Graph) -> Vec<RouteSpec> {
        let mut specs = BTreeMap::new();
        for link in graph.links.values() {
            let source = &graph.ports[&link.output_port];
            if source.port_type != PortType::Audio {
                continue;
            }
            let sink = &graph.ports[&link.input_port];
            let destination = DestinationSpec {
                sink: SinkId(sink.id.0),
                gain: self.controls[&sink.node_id].gain(),
            };
            // Group destinations so every source is consumed exactly once per block.
            let route = specs.entry(source.id).or_insert_with(|| RouteSpec {
                id: RouteId(source.id.0),
                source: SourceId(source.id.0),
                gain: self.controls[&source.node_id].gain(),
                branches: vec![crate::router::engine::BranchSpec::to(Vec::new())],
            });
            route.branches[0].destinations.push(destination);
        }
        specs.into_values().collect()
    }

    fn apply(&mut self, graph: &Graph) -> BackendResult<()> {
        let wanted: BTreeSet<_> = graph
            .links
            .values()
            .flat_map(|l| [l.output_port, l.input_port])
            .filter(|p| self.inventory.contains_key(p))
            .collect();
        let mut pending = BTreeMap::new();
        let mut streams = Vec::new();
        for &port in &wanted {
            if self.workers.contains_key(&port) {
                continue;
            }
            let (kind, device) = &self.inventory[&port];
            let (worker, stream) = self
                .devices
                .start(*kind, device.clone())
                .map_err(|e| BackendError::native(format!("{}: {e}", device.name)))?;
            pending.insert(port, worker);
            streams.push((port, stream));
        }
        let routes = self.routes(graph);
        if routes.is_empty() {
            self.router = None;
        } else {
            let removed: Vec<_> = self
                .workers
                .keys()
                .filter(|p| !wanted.contains(p))
                .map(|p| (*p, self.inventory[p].0))
                .collect();
            if self.router.is_none() {
                self.router = Some(
                    RouterThread::start(RouterConfig::default()).map_err(BackendError::native)?,
                );
            }
            self.router
                .as_ref()
                .unwrap()
                .with(move |core| install(core, streams, &routes, &removed))
                .map_err(BackendError::native)?
                .map_err(BackendError::native)?;
        }
        self.workers.retain(|port, _| wanted.contains(port));
        self.workers.append(&mut pending);
        Ok(())
    }

    fn set_control(
        &mut self,
        node: NodeId,
        update: impl FnOnce(&mut Control),
    ) -> BackendResult<()> {
        let control = self
            .controls
            .get_mut(&node)
            .ok_or_else(|| BackendError::unsupported("not a PCM device"))?;
        let old = *control;
        update(control);
        if let Some(router) = &self.router {
            let routes = self.routes(&self.graph);
            if let Err(error) = router
                .with(move |core| core.set_routes(&routes))
                .map_err(BackendError::native)
                .and_then(|r| r.map_err(BackendError::native))
            {
                self.controls.insert(node, old);
                return Err(error);
            }
        }
        Ok(())
    }

    fn reap(&mut self) -> BackendResult<()> {
        if !self.graph_dirty() {
            return Ok(());
        }
        let mut graph = self.graph.clone();
        let mut finished = BTreeSet::new();
        for (&port, worker) in &mut self.workers {
            if worker.finished() {
                finished.insert(port);
                if let Err(error) = worker.close() {
                    eprintln!("qpw-media stream {}: {error}", port.0);
                }
            }
        }
        graph
            .links
            .retain(|_, l| !finished.contains(&l.input_port) && !finished.contains(&l.output_port));
        self.apply(&graph)?;
        self.graph = graph;
        Ok(())
    }
}

// Register new rings before switching the route table. On failure, detach
// only the new rings, leaving the previous links intact.
fn install(
    core: &mut RouterCore,
    streams: Vec<(PortId, Stream)>,
    routes: &[RouteSpec],
    removed: &[(PortId, Kind)],
) -> Result<(), RouterError> {
    let mut added = Vec::new();
    let result = (|| {
        for (port, stream) in streams {
            match stream {
                Stream::Capture(source) => {
                    core.add_source(SourceId(port.0), Box::new(source))?;
                    added.push((port, Kind::AudioInput));
                }
                Stream::Playback(sink) => {
                    core.add_sink(SinkId(port.0), Box::new(sink))?;
                    added.push((port, Kind::AudioOutput));
                }
                Stream::Preview => {}
            }
        }
        core.set_routes(routes)
    })();
    let retired = if result.is_err() { &added[..] } else { removed };
    for (port, kind) in retired {
        match kind {
            Kind::AudioInput => {
                core.remove_source(SourceId(port.0))?;
            }
            Kind::AudioOutput => {
                core.remove_sink(SinkId(port.0))?;
            }
            Kind::Video => {}
        }
    }
    core.forget_retired_routes();
    result
}

impl EffectDriver for MediaDriver {}
impl GraphDriver for MediaDriver {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            topology: true,
            connect: true,
            disconnect: true,
            volume: true,
            mute: true,
            meters: true,
            ..BackendCapabilities::default()
        }
    }

    fn graph(&self) -> &Graph {
        &self.graph
    }

    fn refresh(&mut self) -> BackendResult<Vec<Node>> {
        self.reap()?;
        self.scan()?;
        Ok(self.graph.nodes.values().cloned().collect())
    }

    fn refresh_if_needed(&mut self) -> BackendResult<Vec<Node>> {
        if self
            .scanned
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(2))
        {
            return self.refresh();
        }
        self.reap()?;
        Ok(self.graph.nodes.values().cloned().collect())
    }

    fn graph_dirty(&self) -> bool {
        self.workers.values().any(Worker::finished)
    }

    fn connect(&mut self, src: PortId, dst: PortId) -> BackendResult<Link> {
        let mut graph = self.graph.clone();
        let link = graph.add_link(LinkId(self.allocate()), src, dst)?;
        self.apply(&graph)?;
        self.graph = graph;
        Ok(link)
    }

    fn disconnect(&mut self, link: LinkId) -> BackendResult<Link> {
        let mut graph = self.graph.clone();
        let removed = graph.remove_link(link)?;
        self.apply(&graph)?;
        self.graph = graph;
        Ok(removed)
    }

    fn set_node_position(&mut self, node: NodeId, position: [f32; 2]) -> BackendResult<()> {
        self.graph
            .nodes
            .get_mut(&node)
            .ok_or(GraphError::MissingNode(node))?
            .position = position;
        Ok(())
    }

    fn is_node_type(&self, ty: NodeType) -> bool {
        ty == NodeType::NativeMedia
    }

    fn is_port_type(&self, ty: PortType) -> bool {
        matches!(ty, PortType::Audio | PortType::Video)
    }

    fn node_audio_state(&self, node: NodeId) -> BackendResult<NodeAudioState> {
        Ok(self
            .controls
            .get(&node)
            .map_or(NodeAudioState::UNSUPPORTED, |v| {
                NodeAudioState::readable(v.volume, v.muted)
            }))
    }

    fn node_capabilities(&self, node: NodeId) -> NodeCapabilities {
        if self.controls.contains_key(&node) {
            NodeCapabilities::FULL
        } else {
            NodeCapabilities::NONE
        }
    }

    fn set_node_mute(&mut self, node: NodeId, muted: bool) -> BackendResult<()> {
        self.set_control(node, |control| control.muted = muted)
    }

    fn set_node_volume(&mut self, node: NodeId, volume: f32) -> BackendResult<()> {
        if !volume.is_finite() {
            return Err(BackendError::unsupported("invalid gain"));
        }
        self.set_control(node, |control| {
            control.volume = volume.clamp(0.0, NodeCapabilities::FULL.volume_max)
        })
    }

    fn set_meter_policy(&mut self, policy: MeterPolicy) -> BackendResult<()> {
        self.policy = policy;
        Ok(())
    }

    fn request_meters(&mut self, nodes: &BTreeSet<NodeId>) -> BackendResult<()> {
        self.requested.clone_from(nodes);
        Ok(())
    }

    fn audio_meters(&mut self) -> BackendResult<Vec<AudioMeter>> {
        let measurable = self.controls.keys().copied().collect();
        let requested = nodes_to_meter(self.policy, &measurable, &self.requested);
        Ok(self
            .workers
            .iter()
            .filter_map(|(&port, worker)| {
                let node_id = self.graph.ports[&port].node_id;
                if !requested.contains(&node_id) {
                    return None;
                }
                let level = worker.reading();
                Some(AudioMeter {
                    node_id,
                    port_id: Some(port),
                    rms: level.rms.min(1.0),
                    peak: level.peak.min(1.0),
                    age_ms: level.age_ms,
                    available: level.available,
                })
            })
            .collect())
    }

    fn reset_audio_config(&mut self) -> BackendResult<()> {
        self.requested.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
