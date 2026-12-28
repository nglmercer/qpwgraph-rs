use super::DemoDriver;
use crate::{GraphDriver, MeterPolicy};
use pw_graph_core::{Direction, Node, NodeId, NodeType, Port, PortId, PortType};

#[test]
fn stress_demo_scales_nodes_ports_and_links() {
    let driver = DemoDriver::demo_with_node_count(100);
    assert_eq!(driver.graph().nodes.len(), 100);
    assert_eq!(driver.graph().ports.len(), 198);
    assert_eq!(driver.graph().links.len(), 96);
}

#[test]
fn stress_demo_never_shrinks_the_base_fixture() {
    let driver = DemoDriver::demo_with_node_count(1);
    assert_eq!(driver.graph().nodes.len(), 4);
    assert_eq!(driver.graph().ports.len(), 6);
}

#[test]
fn disabling_meters_suppresses_all_synthetic_readings() {
    let mut driver = DemoDriver::demo();
    driver.set_meter_policy(MeterPolicy::Always).unwrap();
    assert!(!driver.audio_meters().unwrap().is_empty());
    driver.set_meter_policy(MeterPolicy::Disabled).unwrap();
    assert!(driver.audio_meters().unwrap().is_empty());
}

#[test]
fn enabled_meters_report_only_audio_nodes_with_bounded_levels() {
    let mut driver = DemoDriver::demo();
    driver.set_meter_policy(MeterPolicy::Disabled).unwrap();
    driver.set_meter_policy(MeterPolicy::Always).unwrap();
    let meters = driver.audio_meters().unwrap();
    assert_eq!(
        meters.iter().map(|meter| meter.node_id).collect::<Vec<_>>(),
        [NodeId(1), NodeId(2)]
    );
    for reading in meters {
        assert!(reading.available);
        assert_eq!(reading.age_ms, 0);
        assert!(reading.port_id.is_none());
        assert!(reading.rms > 0.0 && reading.rms <= reading.peak && reading.peak <= 1.0);
    }
}

#[test]
fn failed_media_node_preserves_the_conflicting_port_and_existing_graph() {
    let mut driver = DemoDriver::demo();
    let node_id = NodeId(1000);
    let before = driver.graph().ports.len();
    let ports = [
        Port::new(
            PortId(1001),
            node_id,
            "in",
            Direction::Sink,
            PortType::Audio,
        ),
        Port::new(
            PortId(1),
            node_id,
            "out",
            Direction::Source,
            PortType::Audio,
        ),
    ];
    let result = driver.add_media_node(Node::new(node_id, "test", NodeType::Effect), ports);
    assert!(result.is_err());
    assert!(driver.graph().node(node_id).is_none());
    assert!(driver.graph().port(PortId(1001)).is_none());
    assert_eq!(driver.graph().port(PortId(1)).unwrap().node_id, NodeId(1));
    assert_eq!(driver.graph().ports.len(), before);
}

#[test]
fn removing_synthetic_capture_cleans_only_its_own_links_and_ports() {
    use crate::video::{VideoDriver, VideoFilterRequest};

    let mut driver = DemoDriver::demo();
    let audio = driver.connect(PortId(1), PortId(3)).unwrap();
    driver.start_screen_cast(Default::default()).unwrap();
    let screen = driver.screen_cast_node().unwrap();
    let output = driver.graph().node(screen).unwrap().ports[0];
    let filter = driver
        .create_video_filter(VideoFilterRequest {
            instance_id: "demo-filter".into(),
            filter_id: "grayscale".into(),
            params: Default::default(),
            position: [0.0; 2],
        })
        .unwrap();
    driver.connect(output, filter.input_port).unwrap();
    driver.stop_screen_cast().unwrap();
    assert!(driver.graph().node(screen).is_none());
    assert!(driver.graph().port(output).is_none());
    assert_eq!(driver.graph().links.len(), 1);
    assert!(driver.graph().link(audio.id).is_some());
    assert!(driver.graph().port(filter.input_port).is_some());
    driver.remove_video_filter(&filter.instance_id).unwrap();
    assert_eq!(driver.graph().ports.len(), 6);
}
