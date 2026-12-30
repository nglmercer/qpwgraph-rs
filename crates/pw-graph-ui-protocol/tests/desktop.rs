//! Regenerate with UPDATE_PROTOCOL=1 cargo test -p pw-graph-ui-protocol --test desktop
use pw_graph_ui_protocol::{
    ErrorCode, ServerMessage, Success, UiRequest, UiSnapshot, UI_PROTOCOL_VERSION,
};
use serde_json::json;
use std::fmt::Write;

// The match forces new Rust variants to provide a wire sample.
macro_rules! samples {
    ($($variant:ident { $($fields:tt)* }),+ $(,)?) => {{
        let requests = [$(UiRequest::$variant { $($fields)* }),+];
        for request in &requests {
            match request {
                $(UiRequest::$variant { .. } => ()),+
            }
        }
        requests
    }};
}

#[test]
fn desktop_contract() {
    let requests = samples! {
        GetSnapshot { id: 1 },
        GetNodeDiagnostics { id: 2, node: "example".into() },
        GetEffectDiagnostics { id: 3, instance_id: "example".into() },
        GetPatchbayDiagnostics { id: 4 },
        Connect { id: 5, output_port: "example".into(), input_port: "example".into(), patchbay_pinned: Some(true) },
        Disconnect { id: 6, link: "example".into() },
        MoveNode { id: 7, node: "example".into(), x: 1.5, y: 1.5 },
        SetVolume { id: 8, node: "example".into(), value: 1.5 },
        SetMuted { id: 9, node: "example".into(), muted: true },
        CreateEffect { id: 10, effect_id: "example".into(), x: Some(1.5), y: Some(1.5) },
        SetEffectEnabled { id: 11, instance_id: "example".into(), enabled: true },
        SetEffectParameter { id: 12, instance_id: "example".into(), parameter: "example".into(), value: 1.5 },
        RemoveEffect { id: 13, instance_id: "example".into() },
        CreateRecorder { id: 14, x: Some(1.5), y: Some(1.5) },
        RemoveRecorder { id: 15, recorder: "example".into() },
        StartRecording { id: 16, recorder: "example".into() },
        StopRecording { id: 17, recorder: "example".into() },
        DiscardRecording { id: 18, recorder: "example".into() },
        SaveRecording { id: 19, recorder: "example".into(), path: Some("example".into()) },
        SavePatchbay { id: 20, path: Some("example".into()) },
        LoadPatchbay { id: 21, path: Some("example".into()) },
        SetPatchbayDirectory { id: 22, path: "example".into() },
        SnapshotPatchbay { id: 23, pinned: Some(true) },
        SetPatchbayActivated { id: 24, activated: true },
        SetPatchbayRulePinned { id: 25, index: 1, pinned: true },
        AddPatchbayRule { id: 26, output_node: "example".into(), output_port: "example".into(), input_node: "example".into(), input_port: "example".into() },
        SetPatchbayRule { id: 27, index: 1, output_node: "example".into(), output_port: "example".into(), input_node: "example".into(), input_port: "example".into() },
        RemovePatchbayRule { id: 28, index: 1 },
        SavePatchbayProfile { id: 29, name: "example".into() },
        LoadPatchbayProfile { id: 30, name: "example".into() },
        SaveRecoveredRecording { id: 31, index: 1, path: "example".into() },
        DiscardRecoveredRecording { id: 32, index: 1 },
        SaveConfig { id: 33, settings: Box::default() },
        SetNodeAppearance { id: 34, node: "example".into(), custom_name: "example".into(), color: "example".into(), collapsed: Some(true) },
        CreateVideoFilter { id: 35, filter_id: "example".into(), crop: Some([0, 0, 640, 480]), scale: Some([640, 480]), x: Some(1.5), y: Some(1.5) },
        RemoveVideoFilter { id: 36, instance_id: "example".into() },
        SetVideoFilterEnabled { id: 37, instance_id: "example".into(), enabled: true },
        StartScreenCast { id: 38, source: "example".into() },
        StopScreenCast { id: 39 },
        CreateVirtualDisplay { id: 40, width: Some(1), height: Some(1), refresh_hz: Some(1) },
        StopVirtualDisplay { id: 41 },
        StartRelayHost { id: 42, device_name: "example".into(), pin: "example".into(), port: 1, codec: "example".into(), frame_ms: 1, transport: "example".into(), auto_connect_trusted: true },
        StopRelayHost { id: 43 },
        ConnectRelay { id: 44, target: "example".into(), pin: "example".into(), mode: Some("example".into()) },
        CancelRelayConnect { id: 45 },
        DisconnectRelay { id: 46, session: "example".into() },
        StartRelayDiscovery { id: 47 },
        StopRelayDiscovery { id: 48 },
        AcceptRelayEnrollment { id: 49, transaction_id: "example".into() },
        RejectRelayEnrollment { id: 50, transaction_id: "example".into() },
        RemoveRelayTrustedPeer { id: 51, peer_id: "example".into() },
        SetRelaySendSource { id: 52, source: "example".into() },
        SetRelayReceiveSink { id: 53, sink: "example".into() },
        SetRelayPlaybackEnabled { id: 54, enabled: true },
        SetRelayPlaybackGain { id: 55, gain: 1.5 },
        SetRelayPlaybackMuted { id: 56, muted: true },
        GetVideoPreview { id: 57, target: "example".into() },
    };

    // Exercise both omitted optional fields and fields serialized with defaults.
    let snapshot: UiSnapshot = serde_json::from_value(json!({
        "protocolVersion": UI_PROTOCOL_VERSION,
        "backend": "demo",
        "capabilities": {
            "topology": true, "connect": true, "disconnect": true, "volume": true,
            "mute": true, "meters": true, "effects": true, "relay": false,
            "recorders": true, "video": false
        },
        "nodes": [{
            "id": "1", "name": "Speaker", "nodeType": "Audio", "x": 0, "y": 0,
            "audio": {
                "volumeReadable": false, "volumeWritable": false,
                "muteReadable": false, "muteWritable": false
            },
            "ports": [{
                "id": "2", "nodeId": "1", "name": "input", "direction": "Sink",
                "portType": "Audio", "color": "blue"
            }]
        }],
        "links": [],
        "patchbayRules": [{
            "index": 0, "inputNode": "a", "inputPort": "b", "outputNode": "c",
            "outputPort": "d", "pinned": true, "status": "pending"
        }]
    }))
    .unwrap();

    let mut fixture = String::from(
        "// Generated by crates/pw-graph-ui-protocol/tests/desktop.rs\n\
         import type { ServerMessage, UiRequest, UiSnapshot } from \"../types\"\n\n\
         export const requests = [\n",
    );
    for request in requests {
        let text = serde_json::to_string(&request).unwrap();
        let decoded: UiRequest = serde_json::from_str(&text).unwrap();
        assert_eq!(decoded.id(), request.id());
        writeln!(fixture, "  {text},").unwrap();
    }
    fixture.push_str("] satisfies UiRequest[]\n\n");
    let snapshot_json = serde_json::to_string_pretty(&snapshot).unwrap();
    writeln!(
        fixture,
        "const snapshot = {snapshot_json} satisfies UiSnapshot\n"
    )
    .unwrap();
    fixture.push_str("export const messages = [\n");
    for message in [
        ServerMessage::hello("demo"),
        ServerMessage::snapshot_event(&snapshot),
        ServerMessage::success(1, Success::Snapshot(&snapshot)),
        ServerMessage::success(2, Success::Diagnostics("report")),
        ServerMessage::success(
            57,
            Success::Preview {
                image: None,
                status: "waiting",
            },
        ),
        ServerMessage::failure(3, ErrorCode::Backend, "failed"),
        ServerMessage::failure(4, ErrorCode::InvalidRequest, "invalid"),
        ServerMessage::failure(5, ErrorCode::ServiceStopped, "stopped"),
    ] {
        let text = serde_json::to_string(&message).unwrap();
        let text = text.replace(&serde_json::to_string(&snapshot).unwrap(), "snapshot");
        writeln!(fixture, "  {text},").unwrap();
    }
    fixture.push_str("] satisfies ServerMessage[]\n");
    let path = "../../apps/desktop/src/bridge/fixtures/protocol.ts";
    if std::env::var_os("UPDATE_PROTOCOL").is_some() {
        std::fs::write(path, &fixture).unwrap();
    }
    let committed = std::fs::read_to_string(path).unwrap();
    assert_eq!(committed.replace("\r\n", "\n"), fixture);
}
