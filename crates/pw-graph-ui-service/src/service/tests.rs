use crate::service::diagnostics::{
    effect_diagnostics_response, node_diagnostics_response, patchbay_diagnostics_response,
};
use crate::service::relay::direction::begin_relay_mode_switch;
use crate::service::relay::{parse_relay_target, relay_receive_sink, relay_send_source};
use crate::service::requests::process_request;
use crate::service::runtime;
use crate::service::{run, RelayConnectionAttemptState, RelayReconnectPendingState, ServiceState};
use crate::socket::ServiceCommand;
use pw_graph_app_core::{BackendOptions, DesktopBackend};
use pw_graph_backend::{DemoDriver, RecorderDriver, RelayReceiveSink, RelaySendSource};
use pw_graph_config::RelayMode as ConfigRelayMode;
use pw_graph_core::{NodeId, PortId};
use pw_graph_ui_protocol::UiRequest;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

fn test_state() -> ServiceState {
    let (mut state, _) = ServiceState::open(BackendOptions {
        demo: true,
        demo_nodes: 0,
        no_midi: false,
        native_media: false,
    });
    state.patchbay_activated = true;
    state
}

#[test]
fn explicit_demo_ignores_native_backends_and_keeps_the_requested_graph_size() {
    let (state, name) = ServiceState::open(BackendOptions {
        demo: true,
        demo_nodes: 12,
        no_midi: false,
        native_media: true,
    });
    assert!(state.backend.is_demo());
    assert_eq!(name, "demo");
    let snapshot = state.snapshot();
    assert_eq!(snapshot.backend, "demo");
    assert_eq!(snapshot.nodes.len(), 12);
    assert!(state.config_path.is_none());
    assert!(state.patchbay_path.is_none());
    assert!(!snapshot.relay.available);
}

#[test]
fn owner_reconciles_while_idle_and_answers_client_requests() {
    let state = test_state();
    let (commands, incoming) = channel();
    let (peer, events) = channel();
    commands.send(ServiceCommand::Subscribe(peer)).unwrap();
    let client = std::thread::spawn(move || {
        let receive = |rx: &Receiver<String>| {
            let text = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            serde_json::from_str::<serde_json::Value>(&text).unwrap()
        };
        let first = receive(&events);
        assert_eq!(first["event"], "snapshot");
        assert!(first["snapshot"]["nodes"].is_array());

        let ask = |request| {
            let (reply, response) = channel();
            commands
                .send(ServiceCommand::Request { request, reply })
                .unwrap();
            receive(&response)
        };
        let report = ask(UiRequest::GetPatchbayDiagnostics { id: 7 });
        assert_eq!(report["id"], 7);
        assert!(report["diagnostics"].is_string());
        assert!(report.get("snapshot").is_none());
        let invalid = ask(UiRequest::GetNodeDiagnostics {
            id: 8,
            node: "invalid".into(),
        });
        assert_eq!(invalid["ok"], false);
        assert_eq!(invalid["error"]["message"], "invalid node id: invalid");
        assert_eq!(invalid["error"]["requestId"], 8);
        assert_eq!(invalid["error"]["code"], "backend");
        let snapshot = ask(UiRequest::GetSnapshot { id: 9 });
        assert_eq!(snapshot["ok"], true);
        assert_eq!(snapshot["id"], 9);
        assert!(snapshot["snapshot"]["nodes"].is_array());
    });
    run(state, incoming);
    client.join().unwrap();
}

#[test]
fn demo_service_does_not_write_the_live_patchbay_file() {
    let state = test_state();
    assert!(state.patchbay_path.is_none());
}

#[test]
fn snapshot_serializes_ids_as_strings() {
    let state = test_state();
    let snapshot = state.snapshot();
    let json = serde_json::to_value(&snapshot).unwrap();
    assert!(json["nodes"][0]["id"].is_string());
    assert!(json["nodes"][0]["ports"][0]["id"].is_string());
}

#[test]
fn snapshot_embeds_a_resolved_icon_data_url() {
    let directory =
        std::env::temp_dir().join(format!("qpwgraph-node-icon-test-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let icon_path = directory.join("node.png");
    std::fs::write(&icon_path, [1_u8, 2, 3]).unwrap();
    let mut graph = DemoDriver::demo().into_graph();
    let node = graph.nodes.get_mut(&NodeId(1)).unwrap();
    node.icon_name = Some(icon_path.to_string_lossy().into_owned());
    let mut driver = DemoDriver::demo();
    driver.replace_graph(graph);
    let mut state = test_state();
    state.backend = DesktopBackend::Demo(Box::new(driver));
    let snapshot = state.snapshot();
    let icon_data_url = snapshot.nodes[0].icon_data_url.as_deref().unwrap();
    assert!(icon_data_url.starts_with("data:image/png;base64,"));
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn demo_connect_disconnect_round_trip() {
    let mut state = test_state();
    process_request(
        UiRequest::Connect {
            id: 1,
            output_port: "1".into(),
            input_port: "3".into(),
            patchbay_pinned: None,
        },
        &mut state,
    )
    .unwrap();
    assert_eq!(state.backend.driver().graph().links.len(), 1);
    assert_eq!(state.patchbay.connections.len(), 1);
    assert!(!state.snapshot().links[0].patchbay_pinned);
    let link = state
        .backend
        .driver()
        .graph()
        .links
        .keys()
        .next()
        .unwrap()
        .0;
    process_request(
        UiRequest::Disconnect {
            id: 2,
            link: link.to_string(),
        },
        &mut state,
    )
    .unwrap();
    assert!(state.backend.driver().graph().links.is_empty());
    assert!(state.patchbay.connections.is_empty());
    process_request(
        UiRequest::Connect {
            id: 3,
            output_port: "1".into(),
            input_port: "3".into(),
            patchbay_pinned: Some(true),
        },
        &mut state,
    )
    .unwrap();
    let snapshot = state.snapshot();
    assert!(snapshot.patchbay_rules[0].pinned);
    assert!(snapshot.links[0].patchbay_pinned);
}

fn effect_request(id: u64) -> UiRequest {
    UiRequest::CreateEffect {
        id,
        effect_id: "builtin.noise-gate".into(),
        x: Some(240.0),
        y: Some(160.0),
    }
}

fn finish_demo_effect(state: &mut ServiceState, cancel: bool) -> serde_json::Value {
    let (reply, response) = channel();
    let mut pending = Default::default();
    let mut peers = Vec::new();
    runtime::respond(state, effect_request(3), reply, &mut peers, &mut pending);
    assert!(response.try_recv().is_err());
    assert_eq!(pending.len(), 1);
    if cancel {
        let ticket = *pending.keys().next().unwrap();
        state.backend.driver_mut().cancel_effect(ticket).unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while !pending.is_empty() && Instant::now() < deadline {
        runtime::refresh(state, &mut peers, &mut pending);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(pending.is_empty());
    let result = serde_json::from_str(&response.try_recv().unwrap()).unwrap();
    assert!(response.try_recv().is_err());
    result
}

#[test]
fn cancelled_effect_replies_only_to_its_request_and_leaves_no_node() {
    let mut state = test_state();
    let response = finish_demo_effect(&mut state, true);
    assert_eq!(response["id"], 3);
    assert_eq!(response["ok"], false);
    assert_eq!(response["error"]["message"], "effect creation cancelled");
    assert_eq!(response["error"]["requestId"], 3);
    assert!(response.get("snapshot").is_none());
    assert!(state.snapshot().effect_instances.is_empty());
}

#[test]
fn effect_responses_follow_tickets_and_ids_survive_deletions() {
    let (commands, incoming) = channel();
    let client = std::thread::spawn(move || {
        let send = |request| {
            let (reply, response) = channel();
            commands
                .send(ServiceCommand::Request { request, reply })
                .unwrap();
            response
        };
        let receive = |rx: Receiver<String>| {
            let response = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            serde_json::from_str::<serde_json::Value>(&response).unwrap()
        };
        // Two clients can reuse the same protocol ID. Both must receive a
        // complete response after their own effect becomes active.
        let first = send(effect_request(10));
        let second = send(effect_request(10));
        let invalid = send(UiRequest::CreateEffect {
            id: 11,
            effect_id: "unknown".into(),
            x: None,
            y: None,
        });
        assert_eq!(receive(invalid)["ok"], false);
        for (rx, suffix) in [(first, 1), (second, 2)] {
            let response = receive(rx);
            assert_eq!(response["id"], 10);
            assert_eq!(response["ok"], true);
            let instances = response["snapshot"]["effectInstances"].as_array().unwrap();
            assert!(instances
                .iter()
                .any(|i| i["instanceId"] == format!("builtin.noise-gate-{suffix}")));
        }
        let removed = receive(send(UiRequest::RemoveEffect {
            id: 12,
            instance_id: "builtin.noise-gate-1".into(),
        }));
        assert_eq!(removed["ok"], true);
        let result = receive(send(effect_request(13)));
        let instances = result["snapshot"]["effectInstances"].as_array().unwrap();
        assert_eq!(instances.len(), 2);
        assert!(instances
            .iter()
            .any(|i| i["instanceId"] == "builtin.noise-gate-3"));
    });
    run(test_state(), incoming);
    client.join().unwrap();
}

#[test]
fn snapshot_uses_current_node_for_republished_recorder() {
    let mut state = test_state();
    process_request(
        UiRequest::CreateRecorder {
            id: 1,
            x: None,
            y: None,
        },
        &mut state,
    )
    .unwrap();
    let before = state.snapshot().recorders.remove(0);
    // Model the daemon reusing the old node ID for an unrelated node while
    // the logical recorder survives with a new port and node.
    let mut graph = pw_graph_core::Graph::default();
    graph
        .add_node(pw_graph_core::Node::new(
            NodeId(before.node_id.parse().unwrap()),
            "unrelated",
            pw_graph_core::NodeType::PipeWire,
        ))
        .unwrap();
    let mut replacement = DemoDriver::new(graph);
    let instance = replacement.create_recorder(Default::default()).unwrap();
    assert_eq!(before.id, instance.id.to_string());
    assert_ne!(before.node_id, instance.node_id.0.to_string());
    state.backend = DesktopBackend::Demo(Box::new(replacement));
    assert_eq!(
        state.snapshot().recorders[0].node_id,
        instance.node_id.0.to_string()
    );
}

#[test]
fn diagnostics_reports_include_identity_and_effect_state() {
    let mut state = test_state();
    let node_report = node_diagnostics_response(&state, NodeId(1)).unwrap();
    assert!(node_report.contains("Node identity diagnostics"));
    assert!(node_report.contains("backend="));
    assert!(node_report.contains("selector_resolution="));
    let patchbay_report = patchbay_diagnostics_response(&state).unwrap();
    assert!(patchbay_report.contains("Patchbay"));

    assert_eq!(finish_demo_effect(&mut state, false)["ok"], true);
    let instance_id = state.backend.driver().effect_instances()[0]
        .config
        .instance_id
        .clone();
    let effect_report = effect_diagnostics_response(&state, &instance_id).unwrap();
    assert!(effect_report.contains("Effect diagnostics"));
    assert!(effect_report.contains(&format!("instance_id={instance_id}")));
}

#[test]
fn add_and_set_patchbay_rule_requests_use_stable_endpoint_names() {
    let mut state = test_state();
    process_request(
        UiRequest::AddPatchbayRule {
            id: 1,
            output_node: "Audio Capture".into(),
            output_port: "capture_FL".into(),
            input_node: "Audio Playback".into(),
            input_port: "playback_FL".into(),
        },
        &mut state,
    )
    .unwrap();
    {
        assert_eq!(state.patchbay.connections.len(), 1);
        let rule = &state.patchbay.connections[0];
        assert_eq!(rule.output_node, "Audio Capture");
        assert_eq!(rule.output_name, "capture_FL");
        assert!(rule.output_selector.is_some());
        assert!(rule.input_selector.is_some());
    }
    process_request(
        UiRequest::SetPatchbayRule {
            id: 2,
            index: 0,
            output_node: "Audio Capture".into(),
            output_port: "capture_FR".into(),
            input_node: "Audio Playback".into(),
            input_port: "playback_FR".into(),
        },
        &mut state,
    )
    .unwrap();
    {
        let rule = &state.patchbay.connections[0];
        assert_eq!(rule.output_name, "capture_FR");
        assert_eq!(rule.input_name, "playback_FR");
    }
    process_request(
        UiRequest::AddPatchbayRule {
            id: 3,
            output_node: "Audio Playback".into(),
            output_port: "playback_FL".into(),
            input_node: "Audio Capture".into(),
            input_port: "capture_FL".into(),
        },
        &mut state,
    )
    .unwrap_err();
}

#[test]
fn effect_recorder_and_patchbay_requests_update_snapshot_state() {
    let mut state = test_state();
    process_request(
        UiRequest::Connect {
            id: 1,
            output_port: "1".into(),
            input_port: "3".into(),
            patchbay_pinned: None,
        },
        &mut state,
    )
    .unwrap();
    process_request(
        UiRequest::SetPatchbayRulePinned {
            id: 2,
            index: 0,
            pinned: true,
        },
        &mut state,
    )
    .unwrap();
    assert_eq!(finish_demo_effect(&mut state, false)["ok"], true);
    process_request(
        UiRequest::CreateRecorder {
            id: 4,
            x: Some(420.0),
            y: Some(220.0),
        },
        &mut state,
    )
    .unwrap();

    let created_snapshot = state.snapshot();
    assert_eq!(created_snapshot.patchbay_rules.len(), 1);
    assert!(created_snapshot.patchbay_rules[0].pinned);
    assert_eq!(created_snapshot.effect_instances.len(), 1);
    assert_eq!(created_snapshot.recorders.len(), 1);
    assert_eq!(created_snapshot.recorders[0].state, "Idle");

    process_request(
        UiRequest::StartRecording {
            id: 5,
            recorder: created_snapshot.recorders[0].id.clone(),
        },
        &mut state,
    )
    .unwrap();
    let snapshot = state.snapshot();
    assert_eq!(snapshot.recorders[0].state, "Recording");
}

#[test]
fn video_filter_capture_and_virtual_display_requests_update_snapshot_state() {
    let mut state = test_state();
    process_request(
        UiRequest::CreateVideoFilter {
            id: 1,
            filter_id: "grayscale".into(),
            crop: None,
            scale: None,
            x: Some(300.0),
            y: Some(260.0),
        },
        &mut state,
    )
    .unwrap();
    process_request(
        UiRequest::StartScreenCast {
            id: 2,
            source: "monitor".into(),
        },
        &mut state,
    )
    .unwrap();
    process_request(
        UiRequest::CreateVirtualDisplay {
            id: 3,
            width: Some(1280),
            height: Some(720),
            refresh_hz: Some(60),
        },
        &mut state,
    )
    .unwrap();
    let created_snapshot = state.snapshot();
    assert_eq!(created_snapshot.video_filters.len(), 1);
    assert_eq!(created_snapshot.video_filters[0].filter_id, "grayscale");
    assert_eq!(created_snapshot.screen_cast.state, "Active");
    assert!(created_snapshot.screen_cast.node_id.is_some());
    assert_eq!(created_snapshot.virtual_display.supported, Some(true));
    assert!(created_snapshot.virtual_display.active);

    process_request(
        UiRequest::SetVideoFilterEnabled {
            id: 4,
            instance_id: created_snapshot.video_filters[0].instance_id.clone(),
            enabled: false,
        },
        &mut state,
    )
    .unwrap();
    process_request(UiRequest::StopScreenCast { id: 5 }, &mut state).unwrap();
    process_request(UiRequest::StopVirtualDisplay { id: 6 }, &mut state).unwrap();
    let stopped_snapshot = state.snapshot();
    assert!(!stopped_snapshot.video_filters[0].enabled);
    assert_eq!(stopped_snapshot.screen_cast.state, "Idle");
    assert!(!stopped_snapshot.virtual_display.active);
}

#[test]
fn reconciler_recreates_a_saved_link_when_the_node_returns() {
    let mut state = test_state();
    process_request(
        UiRequest::Connect {
            id: 1,
            output_port: "5".into(),
            input_port: "6".into(),
            patchbay_pinned: None,
        },
        &mut state,
    )
    .unwrap();
    assert_eq!(state.patchbay.connections.len(), 1);

    let mut disappeared = DemoDriver::demo().into_graph();
    disappeared.nodes.remove(&NodeId(4));
    disappeared.ports.remove(&PortId(6));
    {
        let DesktopBackend::Demo(driver) = &mut state.backend else {
            panic!("test uses the demo backend");
        };
        driver.replace_graph(disappeared);
    }

    let reappeared = DemoDriver::demo().into_graph();
    {
        let DesktopBackend::Demo(driver) = &mut state.backend else {
            panic!("test uses the demo backend");
        };
        driver.replace_graph(reappeared);
    }
    assert!(state.backend.driver().graph().links.is_empty());

    {
        let report = state
            .reconciler
            .reconcile_if_due(
                &state.patchbay,
                state.backend.driver_mut(),
                false,
                false,
                Instant::now(),
                1,
            )
            .unwrap()
            .expect("scheduled reconcile runs immediately");
        assert_eq!(report.connected, 1);
    }
    assert_eq!(state.backend.driver().graph().links.len(), 1);
}

#[test]
fn appearance_request_updates_snapshot() {
    let mut state = test_state();
    process_request(
        UiRequest::SetNodeAppearance {
            id: 1,
            node: "1".into(),
            custom_name: "Main capture".into(),
            color: "#112233".into(),
            collapsed: Some(true),
        },
        &mut state,
    )
    .unwrap();

    let created_snapshot = state.snapshot();
    let node = created_snapshot
        .nodes
        .iter()
        .find(|node| node.id == "1")
        .unwrap();
    assert!(node.collapsed);
    assert_eq!(node.custom_name.as_deref(), Some("Main capture"));
    assert_eq!(node.custom_color.as_deref(), Some("#112233"));
}

#[test]
fn save_config_request_captures_positions_and_preferences() {
    let mut state = test_state();
    process_request(
        UiRequest::MoveNode {
            id: 1,
            node: "1".into(),
            x: 432.0,
            y: 210.0,
        },
        &mut state,
    )
    .unwrap();
    let settings = {
        let current = state.snapshot();
        pw_graph_ui_protocol::UiSettings {
            minimap_visible: true,
            zoom: 1.4,
            media_filter: "audio".into(),
            ..current.settings
        }
    };
    process_request(
        UiRequest::SaveConfig {
            id: 2,
            settings: Box::new(settings),
        },
        &mut state,
    )
    .unwrap();

    assert!(state.config.minimap_visible);
    assert_eq!(state.config.media_filter, "audio");
    assert!(state
        .config
        .node_positions
        .values()
        .any(|position| *position == [432.0, 210.0]));
    assert!(state
        .config
        .node_positions_by_name
        .values()
        .any(|position| *position == [432.0, 210.0]));
}

#[test]
fn snapshot_embeds_backend_audio_meter_levels() {
    let mut state = test_state();
    state.meter_cache.insert(
        NodeId(1),
        pw_graph_backend::AudioMeter {
            node_id: NodeId(1),
            port_id: None,
            rms: 0.25,
            peak: 0.75,
            age_ms: 8,
            available: true,
        },
    );
    let created_snapshot = state.snapshot();
    let node = created_snapshot
        .nodes
        .iter()
        .find(|node| node.id == "1")
        .unwrap();
    assert!(node.audio.meter_available);
    assert_eq!(node.audio.meter_rms, 0.25);
    assert_eq!(node.audio.meter_peak, 0.75);
}

#[test]
fn relay_qr_target_extracts_endpoint_and_pin() {
    let (target, text, pin) = parse_relay_target("qpw-relay://127.0.0.1:48123?pin=123456").unwrap();
    assert_eq!(target.to_string(), "127.0.0.1:48123");
    assert_eq!(text, "127.0.0.1:48123");
    assert_eq!(pin.as_deref(), Some("123456"));
    let (_, _, pin) =
        parse_relay_target("qpw-relay://127.0.0.1:48123?pinEncoded=abc%26def%3F%25").unwrap();
    assert_eq!(pin.as_deref(), Some("abc&def?%"));
}

#[test]
fn relay_commands_report_unavailable_in_demo_without_generating_state() {
    let mut state = test_state();
    let error = process_request(
        UiRequest::StartRelayHost {
            id: 1,
            device_name: "demo".into(),
            pin: String::new(),
            port: 48123,
            codec: "opus".into(),
            frame_ms: 10,
            transport: "auto".into(),
            auto_connect_trusted: true,
        },
        &mut state,
    )
    .unwrap_err();
    assert!(error.contains("not available"));
    for request in [
        UiRequest::SetRelaySendSource {
            id: 2,
            source: "default-input".into(),
        },
        UiRequest::SetRelayPlaybackEnabled {
            id: 3,
            enabled: true,
        },
    ] {
        assert!(process_request(request, &mut state)
            .unwrap_err()
            .contains("not available"));
    }

    assert!(state.config.relay_host_pin.is_empty());
    assert!(!state.backend.driver().relay_status().host_active);
}

#[test]
fn relay_endpoint_selectors_match_legacy_selector_encoding() {
    assert_eq!(
        relay_send_source("default-input"),
        RelaySendSource::DefaultInput
    );
    assert_eq!(
        relay_send_source("monitor:alsa_output.pci"),
        RelaySendSource::OutputMonitor("alsa_output.pci".into())
    );
    assert_eq!(
        relay_send_source("application:stable-selector"),
        RelaySendSource::Application("stable-selector".into())
    );
    assert_eq!(
        relay_receive_sink("output:alsa_output.pci"),
        RelayReceiveSink::OutputDevice("alsa_output.pci".into())
    );
    assert_eq!(
        relay_receive_sink("virtual-microphone"),
        RelayReceiveSink::VirtualMicrophone
    );
}

#[test]
fn relay_snapshot_shape_is_present_even_when_backend_is_unavailable() {
    let state = test_state();
    let snapshot = state.snapshot();
    let json = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(json["relay"]["available"], false);
    assert_eq!(json["relay"]["mode"], "receiver");
    assert_eq!(json["relay"]["sendSource"], "default-input");
    assert_eq!(json["relay"]["receiveSink"], "default-output");
    assert_eq!(json["relay"]["sendSources"][0]["id"], "default-input");
    assert_eq!(json["relay"]["receiveSinks"][0]["id"], "default-output");
    assert_eq!(json["relay"]["playback"]["state"], "disabled");
    assert!(json["relay"]["sessions"].is_array());
}

#[test]
fn saving_a_demo_profile_derives_a_file_in_the_chosen_directory() {
    let mut state = test_state();
    let directory =
        std::env::temp_dir().join(format!("qpwgraph-demo-profile-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    process_request(
        UiRequest::SetPatchbayDirectory {
            id: 1,
            path: directory.display().to_string(),
        },
        &mut state,
    )
    .unwrap();
    process_request(
        UiRequest::SavePatchbayProfile {
            id: 2,
            name: "demo-profile".into(),
        },
        &mut state,
    )
    .unwrap();
    let expected = directory.join("demo-profile.qpwgraph");

    assert_eq!(state.patchbay_path.as_deref(), Some(expected.as_path()));
    assert!(expected.exists());
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn explicit_patchbay_save_and_load_paths_update_file_state() {
    let mut state = test_state();
    let directory =
        std::env::temp_dir().join(format!("qpwgraph-patchbay-picker-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("chosen.qpwgraph");
    process_request(
        UiRequest::SavePatchbay {
            id: 31,
            path: Some(path.display().to_string()),
        },
        &mut state,
    )
    .unwrap();
    {
        assert_eq!(state.patchbay_path.as_deref(), Some(path.as_path()));
        assert_eq!(
            state.config.recent_patchbay_paths.first(),
            Some(&path.clone())
        );
    }
    process_request(
        UiRequest::LoadPatchbay {
            id: 32,
            path: Some(path.display().to_string()),
        },
        &mut state,
    )
    .unwrap();
    process_request(
        UiRequest::SetPatchbayDirectory {
            id: 33,
            path: directory.display().to_string(),
        },
        &mut state,
    )
    .unwrap();

    assert_eq!(
        state.config.patchbay_dir.as_deref(),
        Some(directory.as_path())
    );
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&directory);
}

#[test]
fn relay_mode_switch_without_sessions_updates_mode_immediately() {
    let mut state = test_state();

    assert_eq!(state.config.relay_mode, ConfigRelayMode::Receiver);
    assert!(begin_relay_mode_switch(&mut state, ConfigRelayMode::Emitter).unwrap());
    assert_eq!(state.config.relay_mode, ConfigRelayMode::Emitter);
    assert_eq!(state.config.relay_mode_generation, 1);
    assert!(state.relay.direction_switch.is_none());
}

#[test]
fn cancel_relay_connect_clears_attempt_and_pending_retry() {
    let mut state = test_state();
    {
        state.relay.connecting = Some(RelayConnectionAttemptState {
            target: "127.0.0.1:48123".into(),
            session: 77,
            peer_id: Some("peer".into()),
            trusted: true,
        });
        state.relay.reconnect_pending = Some(RelayReconnectPendingState {
            peer_id: "peer".into(),
            peer_name: "Peer".into(),
            peer_addr: "127.0.0.1:48123".into(),
            next_retry: Instant::now() + Duration::from_secs(5),
        });
    }
    process_request(UiRequest::CancelRelayConnect { id: 9 }, &mut state).unwrap();

    assert!(state.relay.connecting.is_none());
    assert!(state.relay.reconnect_pending.is_none());
    assert!(state.relay.manual_disconnects.contains(&77));
}

#[test]
fn startup_layout_recovers_stable_keys_and_prefers_explicit_ids() {
    let mut state = test_state();
    let graph = state.backend.driver().graph();
    let node = graph.nodes.values().next().unwrap();
    let key = pw_graph_config::node_layout_key(node);
    state
        .config
        .node_positions_by_name
        .insert(key, [71.0, 42.0]);
    assert_eq!(
        super::restore::positions(graph, &state.config)[&node.id],
        [71.0, 42.0]
    );
    state
        .config
        .node_positions
        .insert(node.id.0.to_string(), [12.0, 34.0]);
    assert_eq!(
        super::restore::positions(graph, &state.config)[&node.id],
        [12.0, 34.0]
    );
}

#[test]
fn saving_another_take_preserves_the_previous_recording() {
    let dir = std::env::temp_dir().join(format!("qpwgraph-takes-{}", std::process::id()));
    let config = pw_graph_config::AppConfig {
        recording_dir: Some(dir.clone()),
        recording_filename_template: "take".to_string(),
        ..Default::default()
    };
    let first = super::requests::recording_destination(&config).unwrap();
    assert_eq!(first.parent(), Some(dir.as_path()));
    std::fs::write(&first, b"first take").unwrap();
    let second = super::requests::recording_destination(&config).unwrap();
    assert_ne!(first, second);
    assert_eq!(std::fs::read(&first).unwrap(), b"first take");
    std::fs::remove_file(first).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn restored_effects_finish_without_an_interactive_request() {
    let mut state = test_state();
    let _ = finish_demo_effect(&mut state, false);
    let effect = state.backend.driver().effect_instances().remove(0);
    let mut restored = test_state();
    restored
        .config
        .effects
        .push(pw_graph_config::PersistedEffect {
            instance: effect.config.clone(),
            source: None,
            destination: None,
            position: [120.0, 255.0],
        });
    super::restore::effects(&mut restored);
    assert_eq!(restored.restoring.len(), 1);
    let mut peers = Vec::new();
    let mut pending = Default::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !restored.restoring.is_empty() && Instant::now() < deadline {
        runtime::refresh(&mut restored, &mut peers, &mut pending);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(restored.restoring.is_empty());
    let restored_effects = restored.backend.driver().effect_instances();
    assert_eq!(restored_effects.len(), 1);
    assert_eq!(
        restored_effects[0].config.instance_id,
        effect.config.instance_id
    );
    assert_eq!(
        restored.backend.driver().graph().nodes[&restored_effects[0].node_id].position,
        [120.0, 255.0]
    );
}
