//! Synthetic graph fixtures for ordinary sessions and large renderer tests.

use super::DemoDriver;
use pw_graph_core::{Direction, Graph, LinkId, Node, NodeId, NodeType, Port, PortId, PortType};

impl DemoDriver {
    pub fn demo() -> Self {
        let mut graph = Graph::default();
        let nodes = [
            (1, "Audio Capture", [80.0, 100.0]),
            (2, "Audio Playback", [520.0, 100.0]),
            (3, "MIDI Controller", [80.0, 360.0]),
            (4, "MIDI Monitor", [520.0, 360.0]),
        ];
        for (id, name, position) in nodes {
            let mut node = Node::new(NodeId(id), name, NodeType::PipeWire);
            node.position = position;
            graph.add_node(node).expect("demo node ids are unique");
        }

        for (id, node, name, direction, kind) in [
            (1, 1, "capture_FL", Direction::Source, PortType::Audio),
            (2, 1, "capture_FR", Direction::Source, PortType::Audio),
            (3, 2, "playback_FL", Direction::Sink, PortType::Audio),
            (4, 2, "playback_FR", Direction::Sink, PortType::Audio),
            (5, 3, "midi_out", Direction::Source, PortType::MidiJack),
            (6, 4, "midi_in", Direction::Sink, PortType::MidiJack),
        ] {
            add_demo_port(&mut graph, id, node, name, direction, kind);
        }
        Self::new(graph)
    }

    /// Demo graph scaled for renderer/performance validation. The first four
    /// nodes keep the normal demo names and port IDs; additional synthetic
    /// nodes use high IDs so they cannot collide with the base fixture.
    pub fn demo_with_node_count(total_nodes: usize) -> Self {
        let mut driver = Self::demo();
        let extra_nodes = total_nodes.saturating_sub(4);
        for index in 0..extra_nodes {
            let index = index as u64;
            let node_id = 1_000 + index;
            let is_source = index.is_multiple_of(2);
            let mut node = Node::new(
                NodeId(node_id),
                format!(
                    "Stress {} {:03}",
                    if is_source { "Source" } else { "Sink" },
                    index / 2 + 1
                ),
                NodeType::PipeWire,
            );
            node.position = [
                80.0 + (index % 10) as f32 * 280.0,
                620.0 + (index / 10) as f32 * 180.0,
            ];
            driver
                .graph
                .add_node(node)
                .expect("stress node ids are unique");
            let port_base = 10_000 + index * 4;

            let (direction, names) = if is_source {
                (Direction::Source, ["out_FL", "out_FR"])
            } else {
                (Direction::Sink, ["in_FL", "in_FR"])
            };
            for (channel, name) in names.into_iter().enumerate() {
                add_demo_port(
                    &mut driver.graph,
                    port_base + channel as u64,
                    node_id,
                    name,
                    direction,
                    PortType::Audio,
                );
            }
            if !is_source {
                let source_base = port_base - 4;
                for channel in 0..2 {
                    let link_id = LinkId(20_000 + index * 2 + channel);
                    driver.graph.links.insert(
                        link_id,
                        pw_graph_core::Link {
                            id: link_id,
                            output_port: PortId(source_base + channel),
                            input_port: PortId(port_base + channel),
                        },
                    );
                }
            }
        }
        driver
    }
}

fn add_demo_port(
    graph: &mut Graph,
    id: u64,
    node_id: u64,
    name: &str,
    direction: Direction,
    port_type: PortType,
) {
    graph
        .add_port(Port::new(
            PortId(id),
            NodeId(node_id),
            name,
            direction,
            port_type,
        ))
        .expect("demo port ids are unique");
}
