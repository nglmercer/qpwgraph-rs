//! Synthetic backend contracts. Live checks are isolated by platform.
#[cfg(all(target_os = "linux", feature = "pipewire"))]
mod live_linux;
#[cfg(target_os = "windows")]
mod live_windows;

use super::*;
use pw_graph_core::{NodeType, PortId, PortType};
use std::collections::BTreeMap;

#[test]
fn meter_policy_round_trips_and_defaults_safely() {
    for policy in MeterPolicy::ALL {
        assert_eq!(MeterPolicy::parse(policy.as_str()), policy);
    }
    assert_eq!(MeterPolicy::parse("OFF"), MeterPolicy::Disabled);
    assert_eq!(MeterPolicy::parse("all"), MeterPolicy::Always);
    // An unreadable or older config must not silently start metering
    // everything, so anything unrecognized lands on the default.
    assert_eq!(MeterPolicy::parse("nonsense"), MeterPolicy::default());
    assert_eq!(MeterPolicy::default(), MeterPolicy::OnDemand);
}

#[cfg(feature = "relay")]
#[test]
#[allow(deprecated)]
fn local_mode_drives_roles_and_wire_direction_for_the_same_generation() {
    let mut config = RelayHostRequest {
        device_id: "test-id".into(),
        device_name: "test".into(),
        pin: String::new(),
        port: 0,
        codec: RelayCodecKind::Opus,
        frame_ms: 10,
        transport: RelayTransportPreference::Auto,
        trusted_peers: Vec::new(),
        trust_new_peers: false,
        mode: RelayMode::Receiver,
        mode_generation: 7,
    }
    .into_config();
    assert_eq!(config.direction, RelayDirection::MobileToDesktop);
    assert_eq!(config.client_roles, RelayRoles::receive_only());
    assert_eq!(config.direction_generation, 7);
    apply_relay_mode(&mut config, RelayMode::Emitter, 8);
    assert_eq!(config.direction, RelayDirection::DesktopToMobile);
    assert_eq!(config.client_roles, RelayRoles::emit_only());
    assert_eq!(config.mode_generation, 8);
    assert_eq!(config.direction_generation, 8);
}

/// Regression: metering eligibility used to require an audio *source*
/// port, so a playback sink -- speakers, headphones, any output device --
/// was never measurable and silently showed no meter, even though the
/// meter stream already knew how to read a sink through its monitor.
#[test]
fn playback_sinks_are_measurable_through_their_monitor() {
    // Speakers: input ports only, no source port anywhere.
    assert!(is_measurable_audio_node("Audio/Sink", false, true));
    // A capture device keeps working exactly as before.
    assert!(is_measurable_audio_node("Audio/Source", true, false));
    // So does an application playing audio.
    assert!(is_measurable_audio_node("Stream/Output/Audio", true, false));
}

#[test]
fn nodes_without_measurable_audio_are_left_alone() {
    // A recording application is not a sink and has no source port, so
    // there is nothing to capture and no stream should be opened for it.
    assert!(!is_measurable_audio_node("Stream/Input/Audio", false, true));
    // Video and MIDI nodes report neither audio direction.
    assert!(!is_measurable_audio_node("Video/Sink", false, false));
    assert!(!is_measurable_audio_node("Midi/Bridge", false, false));
    // A sink with no audio ports at all is not measurable either.
    assert!(!is_measurable_audio_node("Audio/Sink", false, false));
}

#[test]
fn playback_sink_detection_matches_the_meter_stream_rule() {
    // `create_meter_locked` sets `stream.capture.sink` on the same test,
    // so the two must agree or a meter would capture the wrong side.
    assert!(media_class_is_playback_sink("Audio/Sink"));
    assert!(media_class_is_playback_sink("audio/sink"));
    assert!(!media_class_is_playback_sink("Audio/Source"));
    assert!(!media_class_is_playback_sink("Stream/Output/Audio"));
    assert!(!media_class_is_playback_sink(""));
}

#[test]
fn demo_backend_connects_and_disconnects() {
    let mut driver = DemoDriver::demo();
    let link = driver.connect(PortId(1), PortId(3)).unwrap();
    assert_eq!(driver.graph().links.len(), 1);
    driver.disconnect(link.id).unwrap();
    assert!(driver.graph().links.is_empty());
}

#[test]
fn recorder_connection_support_requires_compatible_audio_ports() {
    let mut driver = DemoDriver::demo();
    let recorder = driver
        .create_recorder(RecorderCreateRequest::default())
        .expect("demo recorder should be creatable");

    assert_eq!(
        driver.connection_support(PortId(1), recorder.input_port),
        ConnectionSupport::Route
    );
    assert_eq!(
        driver.connection_support(PortId(5), recorder.input_port),
        ConnectionSupport::Unsupported
    );
    assert_eq!(
        driver.connection_support(PortId(5), PortId(3)),
        ConnectionSupport::Unsupported
    );
}

#[test]
fn effect_chain_routes_endpoint_through_effect_into_recorder() {
    let mut driver = DemoDriver::demo();
    let effect = driver
        .create_demo_effect(EffectCreateRequest {
            instance_id: "chain-effect".into(),
            effect_id: pw_graph_effects::NOISE_GATE_ID.into(),
            module_path: None,
            enabled: true,
            parameters: BTreeMap::new(),
            channel_policy: pw_graph_effects::ChannelPolicy::Auto,
            target: EffectTarget::Standalone {
                position: [250.0, 180.0],
            },
        })
        .expect("demo effect should be creatable");
    let recorder = driver
        .create_recorder(RecorderCreateRequest::default())
        .expect("demo recorder should be creatable");

    // 1. Physical endpoint output into the effect input is a route.
    assert_eq!(
        driver.connection_support(PortId(1), effect.input_port),
        ConnectionSupport::Route
    );
    // 2. Effect output into the recorder input is a route.
    assert_eq!(
        driver.connection_support(effect.output_port, recorder.input_port),
        ConnectionSupport::Route
    );
    // Unsupported pairs stay unsupported: connection gating must remain
    // destination-aware rather than blanket-allowing audio ports.
    assert_eq!(
        driver.connection_support(PortId(5), recorder.input_port),
        ConnectionSupport::Unsupported
    );
    assert_eq!(
        driver.connection_support(PortId(5), PortId(3)),
        ConnectionSupport::Unsupported
    );
}

#[test]
fn demo_backend_has_a_stable_graph_for_demo_runs() {
    let driver = DemoDriver::demo();
    assert_eq!(driver.graph().nodes.len(), 4);
    assert_eq!(driver.graph().ports.len(), 6);
    assert!(driver
        .graph()
        .nodes
        .values()
        .all(|node| node.node_type == NodeType::PipeWire));
}

#[test]
fn demo_backend_inserts_and_removes_an_effect_transactionally() {
    let mut driver = DemoDriver::demo();
    driver.connect(PortId(1), PortId(3)).unwrap();
    let source = driver.graph().port_key(PortId(1)).unwrap();
    let destination = driver.graph().port_key(PortId(3)).unwrap();
    let instance = driver
        .create_demo_effect(EffectCreateRequest {
            instance_id: "test-effect".into(),
            effect_id: pw_graph_effects::NOISE_GATE_ID.into(),
            module_path: None,
            enabled: true,
            parameters: BTreeMap::new(),
            channel_policy: pw_graph_effects::ChannelPolicy::Auto,
            target: EffectTarget::Insert {
                source,
                destination,
                position: [250.0, 180.0],
            },
        })
        .unwrap();
    assert_eq!(driver.effect_instances().len(), 1);
    assert_eq!(
        driver.graph().nodes[&instance.node_id].node_type,
        NodeType::Effect
    );
    assert_eq!(driver.graph().links.len(), 2);
    driver.remove_effect("test-effect").unwrap();
    assert!(driver.effect_instances().is_empty());
    assert_eq!(driver.graph().links.len(), 1);
    assert_eq!(driver.graph().nodes.len(), 4);
}

#[test]
fn demo_backend_manages_video_filters() {
    use crate::video::{VideoDriver, VideoFilterRequest, VideoNodeState};
    use pw_graph_video::filters::FilterParams;

    let mut driver = DemoDriver::demo();
    assert!(driver.video_supported());
    let filter = driver
        .create_video_filter(VideoFilterRequest {
            instance_id: "gray-1".into(),
            filter_id: pw_graph_video::filters::FILTER_GRAYSCALE.into(),
            params: FilterParams::default(),
            position: [300.0, 200.0],
        })
        .expect("demo video filter should be creatable");
    assert_eq!(driver.video_filters().len(), 1);
    assert_eq!(
        driver.graph().port(filter.input_port).unwrap().port_type,
        PortType::Video
    );
    let info = driver.video_node_info(filter.node_id).unwrap();
    assert_eq!(info.instance_id.as_deref(), Some("gray-1"));
    assert_eq!(info.state, VideoNodeState::Idle);
    assert!(info.counters.is_some());
    assert!(driver.video_preview("gray-1").is_some());
    assert!(driver.video_preview("missing").is_none());

    // Duplicates and unknown filters are errors, not panics.
    assert!(driver
        .create_video_filter(VideoFilterRequest {
            instance_id: "gray-1".into(),
            filter_id: pw_graph_video::filters::FILTER_GRAYSCALE.into(),
            params: FilterParams::default(),
            position: [0.0, 0.0],
        })
        .is_err());
    assert!(driver
        .create_video_filter(VideoFilterRequest {
            instance_id: "nope".into(),
            filter_id: "bloom".into(),
            params: FilterParams::default(),
            position: [0.0, 0.0],
        })
        .is_err());

    driver.set_video_filter_enabled("gray-1", false).unwrap();
    assert_eq!(
        driver.video_node_info(filter.node_id).unwrap().state,
        VideoNodeState::Bypassed
    );
    assert!(driver.set_video_filter_enabled("missing", true).is_err());

    driver.remove_video_filter("gray-1").unwrap();
    assert!(driver.video_filters().is_empty());
    assert!(driver.graph().node(filter.node_id).is_none());
    assert!(driver.remove_video_filter("gray-1").is_err());
}

#[test]
fn demo_backend_validates_video_links() {
    use crate::video::{VideoDriver, VideoFilterRequest};
    use pw_graph_video::filters::FilterParams;

    let mut driver = DemoDriver::demo();
    let first = driver
        .create_video_filter(VideoFilterRequest {
            instance_id: "a".into(),
            filter_id: pw_graph_video::filters::FILTER_PASSTHROUGH.into(),
            params: FilterParams::default(),
            position: [0.0, 0.0],
        })
        .unwrap();
    let second = driver
        .create_video_filter(VideoFilterRequest {
            instance_id: "b".into(),
            filter_id: pw_graph_video::filters::FILTER_HFLIP.into(),
            params: FilterParams::default(),
            position: [0.0, 0.0],
        })
        .unwrap();

    // Video -> Video routes.
    assert_eq!(
        driver.connection_support(first.output_port, second.input_port),
        ConnectionSupport::Route
    );
    let link = driver
        .connect(first.output_port, second.input_port)
        .unwrap();
    assert!(driver.graph().link(link.id).is_some());
    driver.disconnect(link.id).unwrap();

    // Audio <-> Video never routes: demo audio ports are 1..4.
    assert_eq!(
        driver.connection_support(PortId(1), second.input_port),
        ConnectionSupport::Unsupported
    );
    assert_eq!(
        driver.connection_support(first.output_port, PortId(3)),
        ConnectionSupport::Unsupported
    );
    assert!(driver.connect(PortId(1), second.input_port).is_err());
    assert!(driver.connect(first.output_port, PortId(3)).is_err());
}

#[test]
fn virtual_display_requests_are_bounded() {
    use crate::video::{validate_virtual_display, VirtualDisplayRequest};

    assert!(validate_virtual_display(&VirtualDisplayRequest::default()).is_ok());
    assert!(validate_virtual_display(&VirtualDisplayRequest {
        width: 0,
        height: 1080,
        refresh_hz: 60,
    })
    .is_err());
    assert!(validate_virtual_display(&VirtualDisplayRequest {
        width: 9000,
        height: 1080,
        refresh_hz: 60,
    })
    .is_err());
    assert!(validate_virtual_display(&VirtualDisplayRequest {
        width: 1920,
        height: 1080,
        refresh_hz: 0,
    })
    .is_err());
    assert!(validate_virtual_display(&VirtualDisplayRequest {
        width: 1920,
        height: 1080,
        refresh_hz: 1000,
    })
    .is_err());
}

#[test]
fn demo_capture_adds_and_removes_a_resolvable_stream_node() {
    use crate::video::{ScreenCastRequest, ScreenCastSource, ScreenCastState, VideoDriver};

    let mut driver = DemoDriver::demo();
    assert!(driver.screen_cast_node().is_none());
    assert!(!driver.screen_cast_status().state.is_active());

    let status = driver
        .start_screen_cast(ScreenCastRequest {
            source: ScreenCastSource::Monitor,
            show_cursor: true,
            multiple: false,
        })
        .unwrap();
    assert_eq!(status.state, ScreenCastState::Active);
    // A second start reports the still-active session instead of
    // duplicating the node.
    let again = driver
        .start_screen_cast(ScreenCastRequest {
            source: ScreenCastSource::Window,
            show_cursor: true,
            multiple: false,
        })
        .unwrap();
    assert_eq!(again.state, ScreenCastState::Active);

    let node_id = driver.screen_cast_node().expect("capture node");
    let node = driver.graph().node(node_id).expect("capture node in graph");
    assert_eq!(node.serial, status.object_serial);
    assert!(node.ports.iter().any(|port| matches!(
        driver.graph().port(*port).map(|port| port.port_type),
        Some(PortType::Video)
    )));
    let info = driver.video_node_info(node_id).expect("capture info");
    assert!(info.instance_id.is_none());

    driver.stop_screen_cast().unwrap();
    assert!(driver.screen_cast_node().is_none());
    assert!(driver.graph().node(node_id).is_none());
    assert!(!driver.screen_cast_status().state.is_active());
    // Stopping an idle capture is a no-op, not an error.
    driver.stop_screen_cast().unwrap();
}
