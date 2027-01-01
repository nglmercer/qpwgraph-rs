use super::{classify_port_type, ui_volume_to_spa_volume, PipewireDriver};
use crate::{EffectCreateRequest, EffectDriver, EffectEvent, GraphDriver};
use pw_graph_core::{Direction, NodeType, PortType};
use std::collections::BTreeMap;
use std::thread;
use std::time::{Duration, Instant};

fn wait_for_effect(
    driver: &mut PipewireDriver,
    request: EffectCreateRequest,
) -> crate::BackendResult<crate::EffectInstance> {
    let ticket = driver.begin_create_effect(request)?;
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        for event in driver.poll_effect_events()? {
            match event {
                EffectEvent::Ready {
                    ticket: ready_ticket,
                    instance,
                } if ready_ticket == ticket => return Ok(*instance),
                EffectEvent::Failed {
                    ticket: failed_ticket,
                    error,
                } if failed_ticket == ticket => {
                    return Err(crate::BackendError::native(error));
                }
                _ => {}
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    Err(crate::BackendError::native(
        "timed out waiting for effect preparation",
    ))
}

#[test]
fn classifies_media_types_without_case_sensitive_metadata() {
    assert_eq!(classify_port_type("Audio", None), PortType::Audio);
    assert_eq!(classify_port_type("video/raw", None), PortType::Video);
    assert_eq!(
        classify_port_type("", Some("Midi/Source")),
        PortType::MidiJack
    );
}

#[test]
fn prefers_explicit_port_media_metadata() {
    assert_eq!(
        classify_port_type("audio/raw", Some("Video/Source")),
        PortType::Audio
    );
    assert_eq!(
        classify_port_type("midi/raw", Some("Audio/Source")),
        PortType::MidiJack
    );
    assert_eq!(
        classify_port_type("", Some("Stream/Output")),
        PortType::Unknown
    );
}

#[test]
fn converts_ui_volume_to_pipewire_cubic_scale() {
    assert!((ui_volume_to_spa_volume(1.0) - 1.0).abs() < f32::EPSILON);
    assert!((ui_volume_to_spa_volume(0.5) - 0.125).abs() < f32::EPSILON);
    assert!((ui_volume_to_spa_volume(1.5) - 3.375).abs() < f32::EPSILON);
}

#[test]
fn channel_policy_negotiation_is_shared_by_all_creation_paths() {
    let host = pw_graph_effects::EffectHost::new();
    let id = pw_graph_effects::NANO_ID;
    assert_eq!(
        host.negotiate_channels(id, pw_graph_effects::ChannelPolicy::Auto, None)
            .unwrap(),
        1
    );
    assert_eq!(
        host.negotiate_channels(id, pw_graph_effects::ChannelPolicy::Auto, Some(1))
            .unwrap(),
        1
    );
    assert_eq!(
        host.negotiate_channels(id, pw_graph_effects::ChannelPolicy::Auto, Some(2))
            .unwrap(),
        2
    );
    // An explicit saved/API layout wins over topology inference.
    assert_eq!(
        host.negotiate_channels(id, pw_graph_effects::ChannelPolicy::Fixed(1), Some(2))
            .unwrap(),
        1
    );
    assert_eq!(
        host.negotiate_channels(id, pw_graph_effects::ChannelPolicy::Fixed(2), Some(1))
            .unwrap(),
        2
    );
}

#[test]
fn fastenhancer_layout_rejects_invalid_channel_counts_instead_of_defaulting() {
    let host = pw_graph_effects::EffectHost::new();
    for requested in [0, 3, u16::MAX] {
        let error = host
            .negotiate_channels(
                pw_graph_effects::NANO_ID,
                pw_graph_effects::ChannelPolicy::Fixed(requested),
                None,
            )
            .unwrap_err();
        assert!(error.to_string().contains("does not support"));
    }
}

/// Opt-in because it creates a real PipeWire node in the user's session.
/// The node has no links, so it cannot alter a live audio route; the test
/// exists to exercise the raw `pw_filter` lifetime and registry mapping on
/// a machine with PipeWire available.
#[test]
fn native_backend_creates_and_removes_a_standalone_effect_when_enabled() {
    if std::env::var_os("PW_GRAPH_TEST_EFFECTS").is_none() {
        return;
    }
    let mut driver = PipewireDriver::new().expect("PipeWire daemon should be available");
    driver
        .refresh()
        .expect("PipeWire registry snapshot should succeed");
    let instance = wait_for_effect(
        &mut driver,
        EffectCreateRequest {
            instance_id: "qpwgraph-rs-test-effect".into(),
            effect_id: pw_graph_effects::NOISE_SUPPRESSOR_ID.into(),
            module_path: None,
            enabled: true,
            parameters: BTreeMap::new(),
            channel_policy: pw_graph_effects::ChannelPolicy::Auto,
            target: crate::EffectTarget::Standalone {
                position: [12.0, 34.0],
            },
        },
    )
    .expect("the raw PipeWire filter should publish a node and ports");
    let node = driver
        .graph()
        .node(instance.node_id)
        .expect("effect node should be present in the rebuilt graph");
    assert_eq!(node.node_type, NodeType::Effect);
    assert_eq!(
        node.effect_instance_id.as_deref(),
        Some("qpwgraph-rs-test-effect")
    );
    assert!(driver.graph().port(instance.input_port).is_some());
    assert!(driver.graph().port(instance.output_port).is_some());
    let effect_ports: BTreeMap<_, _> = node
        .ports
        .iter()
        .filter_map(|port_id| driver.graph().port(*port_id))
        .map(|port| {
            (
                port.name.as_str(),
                (port.direction, port.channel.as_deref()),
            )
        })
        .collect();
    assert_eq!(
        effect_ports,
        BTreeMap::from([
            ("input_FL", (Direction::Sink, Some("FL"))),
            ("input_FR", (Direction::Sink, Some("FR"))),
            ("output_FL", (Direction::Source, Some("FL"))),
            ("output_FR", (Direction::Source, Some("FR"))),
        ])
    );

    driver
        .set_effect_enabled("qpwgraph-rs-test-effect", false)
        .expect("bypass should update the callback-safe state");
    driver
        .remove_effect("qpwgraph-rs-test-effect")
        .expect("destroying the raw filter should remove its node");
    assert!(driver.effect_instances().is_empty());
    assert!(driver.graph().node(instance.node_id).is_none());
}

/// Opt-in FastEnhancer-specific lifecycle coverage. This keeps the model-backed
/// worker on the same raw PipeWire node path used by the legacy effect.
#[test]
fn native_backend_creates_and_removes_a_standalone_fastenhancer_effect_when_enabled() {
    if std::env::var_os("PW_GRAPH_TEST_EFFECTS").is_none() {
        return;
    }
    let mut driver = PipewireDriver::new().expect("PipeWire daemon should be available");
    driver
        .refresh()
        .expect("PipeWire registry snapshot should succeed");
    let instance_id = "qpwgraph-rs-test-fastenhancer-effect";
    let instance = wait_for_effect(
        &mut driver,
        EffectCreateRequest {
            instance_id: instance_id.into(),
            effect_id: pw_graph_effects::NANO_ID.into(),
            module_path: None,
            enabled: true,
            parameters: BTreeMap::new(),
            channel_policy: pw_graph_effects::ChannelPolicy::Auto,
            target: crate::EffectTarget::Standalone {
                position: [56.0, 78.0],
            },
        },
    )
    .expect("the FastEnhancer PipeWire filter should publish a node and ports");
    assert_eq!(
        instance.config.channel_policy,
        pw_graph_effects::ChannelPolicy::Auto
    );
    let node = driver
        .graph()
        .node(instance.node_id)
        .expect("FastEnhancer node should be present in the rebuilt graph");
    let port_names: Vec<_> = node
        .ports
        .iter()
        .filter_map(|port_id| driver.graph().port(*port_id))
        .map(|port| port.name.as_str())
        .collect();
    assert_eq!(
        port_names,
        ["input_FL", "output_FL", "input_FR", "output_FR"]
    );
    assert_eq!(
        driver
            .graph()
            .node(instance.node_id)
            .and_then(|node| node.effect_instance_id.as_deref()),
        Some(instance_id)
    );
    driver
        .remove_effect(instance_id)
        .expect("destroying the FastEnhancer filter should remove its worker and node");
    assert!(driver.effect_instances().is_empty());
    assert!(driver.graph().node(instance.node_id).is_none());
}
