//! Live PipeWire integration tests.
use crate::*;

#[test]
#[ignore = "requires a live PipeWire daemon"]
fn native_backend_refreshes_running_pipewire_registry() {
    let mut driver = PipewireDriver::new().expect("live PipeWire daemon required");
    let nodes = driver
        .refresh()
        .expect("PipeWire registry snapshot should succeed");
    assert!(!nodes.is_empty());
    assert!(!driver.graph().ports.is_empty());
    if let Some(firefox) = driver
        .graph()
        .nodes
        .values()
        .find(|node| node.name == "Firefox")
    {
        assert_eq!(firefox.icon_name.as_deref(), Some("firefox"));
    }
}

/// Regression guard for the startup behaviour users actually noticed: the
/// driver used to open a capture stream against every audio node as soon
/// as the graph was first read, which resumed suspended devices and made
/// the daemon renegotiate their format.
#[test]
#[ignore = "requires a live PipeWire daemon"]
fn native_backend_meters_nothing_until_it_is_asked_to() {
    let mut driver = PipewireDriver::new().expect("live PipeWire daemon required");
    driver.refresh().expect("registry snapshot should succeed");
    assert_eq!(driver.active_meter_count(), 0);
    assert!(driver.audio_meters().unwrap().is_empty());
}

/// Opt-in: this one attaches a real (passive, monitor-flagged) stream to a
/// node in the user's live session, so it is not part of a default run.
#[test]
fn native_backend_attaches_and_releases_a_requested_meter() {
    if std::env::var_os("PW_GRAPH_TEST_METERS").is_none() {
        return;
    }
    let mut driver = PipewireDriver::new().expect("PipeWire daemon should be available");
    driver.refresh().expect("registry snapshot should succeed");
    let target = driver.graph().nodes.values().find(|node| {
        node.ports.iter().any(|port_id| {
            driver
                .graph()
                .port(*port_id)
                .is_some_and(|port| port.direction.is_source() && port.port_type == PortType::Audio)
        })
    });
    let Some(target) = target.map(|node| node.id) else {
        return;
    };

    driver
        .request_meters(&BTreeSet::from([target]))
        .expect("requesting a meter should succeed");
    assert_eq!(driver.active_meter_count(), 1);

    // Regression guard: `process` runs on PipeWire's realtime data thread,
    // which the thread-loop lock does not exclude. Reading meters from
    // this thread while that thread publishes used to hit `RefCell already
    // borrowed` inside a callback that cannot unwind, aborting the
    // process. Polling hard for a second reliably reproduced it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    let mut polls = 0_u32;
    while std::time::Instant::now() < deadline {
        for meter in driver
            .audio_meters()
            .expect("reading meters should succeed")
        {
            assert!(meter.rms.is_finite() && (0.0..=1.0).contains(&meter.rms));
            assert!(meter.peak.is_finite() && (0.0..=1.0).contains(&meter.peak));
        }
        polls += 1;
    }
    assert!(polls > 0);

    driver
        .reset_audio_config()
        .expect("releasing meters should succeed");
    assert_eq!(driver.active_meter_count(), 0);
    assert!(driver.audio_meters().unwrap().is_empty());
}

#[cfg(feature = "relay")]
#[test]
fn native_backend_creates_and_removes_relay_devices_when_enabled() {
    if std::env::var_os("PW_GRAPH_TEST_RELAY").is_none() {
        return;
    }
    let mut driver = PipewireDriver::new().expect("PipeWire daemon should be available");
    driver.refresh().expect("registry snapshot should succeed");

    let port = driver
        .relay_start_host(RelayHostRequest {
            device_id: "backend-test-id".into(),
            trusted_peers: Vec::new(),
            trust_new_peers: true,
            device_name: "qpwgraph-rs-test".into(),
            pin: "123456".into(),
            port: 0,
            codec: RelayCodecKind::Opus,
            frame_ms: 20,
            transport: Default::default(),
            mode: RelayMode::Receiver,
            mode_generation: 0,
        })
        .expect("relay host should start");
    assert!(port > 0);
    assert!(driver.relay_devices_active());
    assert!(driver.relay_status().host_active);

    // The two virtual nodes must be visible in the graph with ports.
    driver.refresh().expect("registry snapshot should succeed");
    let names: Vec<String> = driver
        .graph()
        .nodes
        .values()
        .map(|node| node.name.clone())
        .collect();
    assert!(
        names.iter().any(|name| name.contains("relay.source")),
        "relay microphone node should appear in the graph, got: {names:?}"
    );
    assert!(
        names.iter().any(|name| name.contains("relay.sink")),
        "relay speaker node should appear in the graph, got: {names:?}"
    );

    // `<role>_<channel>`: the canvas groups a stereo pair into one pin by
    // splitting the channel suffix off a base name, so bare "FL"/"FR"
    // would leave these cards ungrouped in Easy mode.
    let port_names: Vec<String> = driver
        .graph()
        .ports
        .values()
        .map(|port| port.name.clone())
        .collect();
    for expected in ["capture_FL", "capture_FR", "playback_FL", "playback_FR"] {
        assert!(
            port_names.iter().any(|name| name == expected),
            "relay device should expose {expected}, got: {port_names:?}"
        );
    }

    driver.relay_stop_host().expect("relay host should stop");
    assert!(!driver.relay_status().host_active);
}

#[test]
fn native_backend_can_create_and_destroy_a_link_when_enabled() {
    if std::env::var_os("PW_GRAPH_TEST_LINKS").is_none() {
        return;
    }
    let mut driver = PipewireDriver::new().expect("PipeWire daemon should be available");
    driver
        .refresh()
        .expect("PipeWire registry snapshot should succeed");
    let existing = existing_connections(&driver);
    let pair = driver.graph().ports.values().find_map(|output| {
        if !output.direction.is_source() {
            return None;
        }
        driver.graph().ports.values().find_map(|input| {
            if !input.direction.is_sink()
                || (output.port_type != input.port_type
                    && output.port_type != PortType::Unknown
                    && input.port_type != PortType::Unknown)
                || existing.contains(&(output.id, input.id))
            {
                return None;
            }
            Some((output.id, input.id))
        })
    });
    let Some((output, input)) = pair else {
        return;
    };
    let link = driver
        .connect(output, input)
        .expect("PipeWire link creation should succeed");
    assert!(driver.graph().link(link.id).is_some());
    driver
        .disconnect(link.id)
        .expect("PipeWire link destruction should succeed");
}

/// Opt-in: exercises a real video filter node against the live daemon —
/// node creation, projection into the graph, and removal. Requires a
/// running PipeWire; never part of a default run.
#[test]
fn native_backend_projects_a_video_filter_node() {
    use crate::video::{VideoDriver, VideoFilterRequest};
    use pw_graph_video::filters::FilterParams;

    if std::env::var_os("PW_GRAPH_TEST_VIDEO").is_none() {
        return;
    }
    let Ok(mut driver) = PipewireDriver::new() else {
        return;
    };
    driver.refresh().expect("registry snapshot should succeed");
    let filter = driver
        .create_video_filter(VideoFilterRequest {
            instance_id: "live-test".into(),
            filter_id: pw_graph_video::filters::FILTER_PASSTHROUGH.into(),
            params: FilterParams::default(),
            position: [100.0, 100.0],
        })
        .expect("video filter should be creatable");
    assert!(driver.graph().node(filter.node_id).is_some());
    assert_eq!(driver.video_filters().len(), 1);
    assert!(driver.video_preview("live-test").is_some());
    driver
        .refresh()
        .expect("reprojection should survive refresh");
    assert!(driver.graph().node(filter.node_id).is_some());
    driver.remove_video_filter("live-test").unwrap();
    assert!(driver.video_filters().is_empty());
}
