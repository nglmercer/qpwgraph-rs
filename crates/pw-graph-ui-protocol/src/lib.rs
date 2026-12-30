//! Serializable contract shared by UI frontends and local UI services.
//!
//! Numeric graph identifiers use strings at the JSON boundary so JavaScript
//! clients do not lose precision in the backend-namespaced `u64` values.

use serde::{Deserialize, Serialize};

pub const UI_PROTOCOL_VERSION: u32 = 1;

mod messages;
pub use messages::{ErrorCode, ServerMessage, Success};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiCapabilities {
    pub topology: bool,
    pub connect: bool,
    pub disconnect: bool,
    pub volume: bool,
    pub mute: bool,
    pub meters: bool,
    pub effects: bool,
    pub relay: bool,
    pub recorders: bool,
    pub video: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSnapshot {
    pub protocol_version: u32,
    pub backend: String,
    pub capabilities: UiCapabilities,
    pub nodes: Vec<UiNode>,
    pub links: Vec<UiLink>,
    #[serde(default)]
    pub effect_descriptors: Vec<UiEffectDescriptor>,
    #[serde(default)]
    pub effect_instances: Vec<UiEffectInstance>,
    #[serde(default)]
    pub recorders: Vec<UiRecorder>,
    #[serde(default)]
    pub patchbay_activated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patchbay_path: Option<String>,
    #[serde(default)]
    pub patchbay_active_profile: String,
    #[serde(default)]
    pub patchbay_profiles: Vec<String>,
    #[serde(default)]
    pub patchbay_recent_paths: Vec<String>,
    #[serde(default)]
    pub patchbay_reconcile: UiPatchbayReconcile,
    #[serde(default)]
    pub patchbay_rules: Vec<UiPatchbayRule>,
    #[serde(default)]
    pub video_filters: Vec<UiVideoFilter>,
    #[serde(default)]
    pub screen_cast: UiScreenCastStatus,
    #[serde(default)]
    pub virtual_display: UiVirtualDisplayStatus,
    #[serde(default)]
    pub settings: UiSettings,
    #[serde(default)]
    pub recovered_recordings: Vec<UiRecoveredRecording>,
    #[serde(default)]
    pub relay: UiRelayStatus,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelayStatus {
    pub available: bool,
    pub devices_active: bool,
    pub discovery_active: bool,
    pub host_active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_address: Option<String>,
    pub device_name: String,
    pub auto_connect_trusted: bool,
    pub client_target: String,
    pub codec: String,
    pub frame_ms: u16,
    pub transport: String,
    pub mode: String,
    /// Ephemeral host PIN, shown only on the local owner's UI. It is never
    /// persisted by the service and is omitted while empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub host_pin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qr_payload: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qr_image_data_url: Option<String>,
    #[serde(default)]
    pub local_links: Vec<UiRelayLocalLink>,
    #[serde(default)]
    pub peers: Vec<UiRelayPeer>,
    #[serde(default)]
    pub sessions: Vec<UiRelaySession>,
    #[serde(default)]
    pub trusted_peers: Vec<UiRelayTrustedPeer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_enrollment: Option<UiRelayEnrollment>,
    #[serde(default)]
    pub send_source: String,
    #[serde(default)]
    pub receive_sink: String,
    #[serde(default)]
    pub send_sources: Vec<UiRelayEndpoint>,
    #[serde(default)]
    pub receive_sinks: Vec<UiRelayEndpoint>,
    #[serde(default)]
    pub playback: UiRelayPlaybackStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connecting: Option<UiRelayConnectionAttempt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconnect_pending: Option<UiRelayReconnectPending>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction_switch: Option<UiRelayDirectionSwitch>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelayConnectionAttempt {
    pub target: String,
    pub session: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_id: Option<String>,
    pub trusted: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelayReconnectPending {
    pub peer_id: String,
    pub peer_name: String,
    pub peer_address: String,
    pub retry_in_ms: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelayDirectionSwitch {
    pub from: String,
    pub target: String,
    pub generation: u64,
    pub pending_sessions: Vec<String>,
    pub resolved_sessions: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelayEndpoint {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelayPlaybackStatus {
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sink_name: Option<String>,
    pub gain: f32,
    pub muted: bool,
    pub enabled: bool,
    pub input_rms: f32,
    pub input_peak: f32,
    pub output_rms: f32,
    pub output_peak: f32,
    pub input_dbfs: f32,
    pub output_dbfs: f32,
    pub peak_dbfs: f32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelayPeer {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub address: String,
    pub trusted: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelaySession {
    pub id: String,
    pub peer_id: String,
    pub peer_name: String,
    pub peer_kind: String,
    pub peer_address: String,
    pub sending: bool,
    pub receiving: bool,
    pub trusted: bool,
    pub transport: String,
    pub link: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_address: Option<String>,
    pub remote_address: String,
    pub control_state: String,
    pub audio_channel_state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default)]
    pub level: f32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelayLocalLink {
    pub kind: String,
    pub address: String,
    pub interface: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelayTrustedPeer {
    pub peer_id: String,
    pub name: String,
    pub address: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRelayEnrollment {
    pub transaction_id: String,
    pub peer_id: String,
    pub peer_name: String,
    pub peer_address: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiScreenCastStatus {
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiVirtualDisplayStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supported: Option<bool>,
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSettings {
    pub language: String,
    pub thumbnail_view: bool,
    pub minimap_visible: bool,
    pub zoom: f32,
    pub ui_text_scale: f32,
    pub panel_text_scale: f32,
    pub node_text_scale: f32,
    pub media_filter: String,
    pub graph_search: String,
    pub sort_type: String,
    pub sort_order: String,
    pub audio_meters: String,
    pub repel_overlapping_nodes: bool,
    pub connect_through_nodes: bool,
    pub connect_mode: String,
    pub statusbar: bool,
    pub toolbar: bool,
    pub patchbay_toolbar: bool,
    pub patchbay_auto_pin: bool,
    pub patchbay_auto_disconnect: bool,
    pub patchbay_exclusive: bool,
    pub recording_save_mode: String,
    pub recording_filename_template: String,
    pub recording_format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording_dir: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiVideoFilter {
    pub instance_id: String,
    pub node_id: String,
    pub filter_id: String,
    pub enabled: bool,
    pub state: String,
    pub preview_state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiPatchbayRule {
    pub index: usize,
    pub output_node: String,
    pub output_port: String,
    pub input_node: String,
    pub input_port: String,
    pub pinned: bool,
    pub status: String,
    #[serde(default)]
    pub status_key: String,
    #[serde(default)]
    pub detail: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiPatchbayReconcile {
    pub connected: usize,
    pub already_present: usize,
    pub disconnected: usize,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRecoveredRecording {
    pub path: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub file_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_unix_ms: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiRecorder {
    pub id: String,
    pub node_id: String,
    pub state: String,
    pub writer_state: String,
    pub elapsed_frames: u64,
    pub sample_rate: u32,
    pub channels: u16,
    pub dropped_frames: u64,
    pub frames_written: u64,
    pub file_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temporary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiEffectParameter {
    pub id: String,
    pub name: String,
    pub minimum: f32,
    pub maximum: f32,
    pub default: f32,
    pub unit: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiEffectDescriptor {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub parameters: Vec<UiEffectParameter>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiEffectInstance {
    pub instance_id: String,
    pub effect_id: String,
    pub node_id: String,
    pub enabled: bool,
    pub parameters: std::collections::BTreeMap<String, f32>,
    pub lifecycle: String,
    pub health: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiNode {
    pub id: String,
    /// Opaque target for `getVideoPreview` on an already available stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_preview_target: Option<String>,
    pub name: String,
    pub node_type: String,
    pub x: f32,
    pub y: f32,
    pub icon_name: Option<String>,
    /// Ready-to-render image data resolved by the local service. This is
    /// presentation-only cache data; `iconName` remains the durable backend
    /// reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_data_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_binary: Option<String>,
    /// Runtime-only operating-system process id used to resolve a parent
    /// application's icon when a subprocess publishes no usable icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_id: Option<u32>,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_color: Option<String>,
    pub audio: UiAudioState,
    pub ports: Vec<UiPort>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiAudioState {
    pub volume: Option<f32>,
    pub muted: Option<bool>,
    pub volume_readable: bool,
    pub volume_writable: bool,
    pub mute_readable: bool,
    pub mute_writable: bool,
    #[serde(default = "default_volume_max")]
    pub volume_max: f32,
    #[serde(default)]
    pub meter_rms: f32,
    #[serde(default)]
    pub meter_peak: f32,
    #[serde(default)]
    pub meter_available: bool,
}

fn default_volume_max() -> f32 {
    1.0
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiPort {
    pub id: String,
    pub node_id: String,
    pub name: String,
    pub channel: Option<String>,
    pub direction: String,
    pub port_type: String,
    pub color: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiLink {
    pub id: String,
    pub output_port: String,
    pub input_port: String,
    pub mutable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub patchbay_pinned: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum UiRequest {
    #[serde(rename = "getSnapshot")]
    GetSnapshot { id: u64 },
    #[serde(rename = "getNodeDiagnostics")]
    GetNodeDiagnostics { id: u64, node: String },
    #[serde(rename = "getEffectDiagnostics")]
    GetEffectDiagnostics {
        id: u64,
        #[serde(rename = "instanceId")]
        instance_id: String,
    },
    #[serde(rename = "getPatchbayDiagnostics")]
    GetPatchbayDiagnostics { id: u64 },
    #[serde(rename = "connect")]
    Connect {
        id: u64,
        #[serde(rename = "outputPort")]
        output_port: String,
        #[serde(rename = "inputPort")]
        input_port: String,
        #[serde(
            rename = "patchbayPinned",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        patchbay_pinned: Option<bool>,
    },
    #[serde(rename = "disconnect")]
    Disconnect { id: u64, link: String },
    #[serde(rename = "moveNode")]
    MoveNode {
        id: u64,
        node: String,
        x: f32,
        y: f32,
    },
    #[serde(rename = "setVolume")]
    SetVolume { id: u64, node: String, value: f32 },
    #[serde(rename = "setMuted")]
    SetMuted { id: u64, node: String, muted: bool },
    #[serde(rename = "createEffect")]
    CreateEffect {
        id: u64,
        #[serde(rename = "effectId")]
        effect_id: String,
        x: Option<f32>,
        y: Option<f32>,
    },
    #[serde(rename = "setEffectEnabled")]
    SetEffectEnabled {
        id: u64,
        #[serde(rename = "instanceId")]
        instance_id: String,
        enabled: bool,
    },
    #[serde(rename = "setEffectParameter")]
    SetEffectParameter {
        id: u64,
        #[serde(rename = "instanceId")]
        instance_id: String,
        parameter: String,
        value: f32,
    },
    #[serde(rename = "removeEffect")]
    RemoveEffect {
        id: u64,
        #[serde(rename = "instanceId")]
        instance_id: String,
    },
    #[serde(rename = "createRecorder")]
    CreateRecorder {
        id: u64,
        x: Option<f32>,
        y: Option<f32>,
    },
    #[serde(rename = "removeRecorder")]
    RemoveRecorder { id: u64, recorder: String },
    #[serde(rename = "startRecording")]
    StartRecording { id: u64, recorder: String },
    #[serde(rename = "stopRecording")]
    StopRecording { id: u64, recorder: String },
    #[serde(rename = "discardRecording")]
    DiscardRecording { id: u64, recorder: String },
    #[serde(rename = "saveRecording")]
    SaveRecording {
        id: u64,
        recorder: String,
        path: Option<String>,
    },
    #[serde(rename = "savePatchbay")]
    SavePatchbay {
        id: u64,
        #[serde(default)]
        path: Option<String>,
    },
    #[serde(rename = "loadPatchbay")]
    LoadPatchbay {
        id: u64,
        #[serde(default)]
        path: Option<String>,
    },
    #[serde(rename = "setPatchbayDirectory")]
    SetPatchbayDirectory { id: u64, path: String },
    #[serde(rename = "snapshotPatchbay")]
    SnapshotPatchbay { id: u64, pinned: Option<bool> },
    #[serde(rename = "setPatchbayActivated")]
    SetPatchbayActivated { id: u64, activated: bool },
    #[serde(rename = "setPatchbayRulePinned")]
    SetPatchbayRulePinned { id: u64, index: usize, pinned: bool },
    #[serde(rename = "addPatchbayRule")]
    AddPatchbayRule {
        id: u64,
        #[serde(rename = "outputNode")]
        output_node: String,
        #[serde(rename = "outputPort")]
        output_port: String,
        #[serde(rename = "inputNode")]
        input_node: String,
        #[serde(rename = "inputPort")]
        input_port: String,
    },
    #[serde(rename = "setPatchbayRule")]
    SetPatchbayRule {
        id: u64,
        index: usize,
        #[serde(rename = "outputNode")]
        output_node: String,
        #[serde(rename = "outputPort")]
        output_port: String,
        #[serde(rename = "inputNode")]
        input_node: String,
        #[serde(rename = "inputPort")]
        input_port: String,
    },
    #[serde(rename = "removePatchbayRule")]
    RemovePatchbayRule { id: u64, index: usize },
    #[serde(rename = "savePatchbayProfile")]
    SavePatchbayProfile { id: u64, name: String },
    #[serde(rename = "loadPatchbayProfile")]
    LoadPatchbayProfile { id: u64, name: String },
    #[serde(rename = "saveRecoveredRecording")]
    SaveRecoveredRecording { id: u64, index: usize, path: String },
    #[serde(rename = "discardRecoveredRecording")]
    DiscardRecoveredRecording { id: u64, index: usize },
    #[serde(rename = "saveConfig")]
    SaveConfig { id: u64, settings: Box<UiSettings> },
    #[serde(rename = "setNodeAppearance")]
    SetNodeAppearance {
        id: u64,
        node: String,
        #[serde(rename = "customName")]
        custom_name: String,
        color: String,
        collapsed: Option<bool>,
    },
    #[serde(rename = "createVideoFilter")]
    CreateVideoFilter {
        id: u64,
        #[serde(rename = "filterId")]
        filter_id: String,
        crop: Option<[u32; 4]>,
        scale: Option<[u32; 2]>,
        x: Option<f32>,
        y: Option<f32>,
    },
    #[serde(rename = "removeVideoFilter")]
    RemoveVideoFilter {
        id: u64,
        #[serde(rename = "instanceId")]
        instance_id: String,
    },
    #[serde(rename = "setVideoFilterEnabled")]
    SetVideoFilterEnabled {
        id: u64,
        #[serde(rename = "instanceId")]
        instance_id: String,
        enabled: bool,
    },
    #[serde(rename = "startScreenCast")]
    StartScreenCast { id: u64, source: String },
    #[serde(rename = "stopScreenCast")]
    StopScreenCast { id: u64 },
    #[serde(rename = "createVirtualDisplay")]
    CreateVirtualDisplay {
        id: u64,
        width: Option<u32>,
        height: Option<u32>,
        #[serde(rename = "refreshHz")]
        refresh_hz: Option<u32>,
    },
    #[serde(rename = "stopVirtualDisplay")]
    StopVirtualDisplay { id: u64 },
    #[serde(rename = "startRelayHost")]
    StartRelayHost {
        id: u64,
        #[serde(rename = "deviceName")]
        device_name: String,
        pin: String,
        port: u16,
        codec: String,
        #[serde(rename = "frameMs")]
        frame_ms: u16,
        transport: String,
        #[serde(rename = "autoConnectTrusted")]
        auto_connect_trusted: bool,
    },
    #[serde(rename = "stopRelayHost")]
    StopRelayHost { id: u64 },
    #[serde(rename = "connectRelay")]
    ConnectRelay {
        id: u64,
        target: String,
        pin: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
    },
    #[serde(rename = "cancelRelayConnect")]
    CancelRelayConnect { id: u64 },
    #[serde(rename = "disconnectRelay")]
    DisconnectRelay { id: u64, session: String },
    #[serde(rename = "startRelayDiscovery")]
    StartRelayDiscovery { id: u64 },
    #[serde(rename = "stopRelayDiscovery")]
    StopRelayDiscovery { id: u64 },
    #[serde(rename = "acceptRelayEnrollment")]
    AcceptRelayEnrollment {
        id: u64,
        #[serde(rename = "transactionId")]
        transaction_id: String,
    },
    #[serde(rename = "rejectRelayEnrollment")]
    RejectRelayEnrollment {
        id: u64,
        #[serde(rename = "transactionId")]
        transaction_id: String,
    },
    #[serde(rename = "removeRelayTrustedPeer")]
    RemoveRelayTrustedPeer {
        id: u64,
        #[serde(rename = "peerId")]
        peer_id: String,
    },
    #[serde(rename = "setRelaySendSource")]
    SetRelaySendSource { id: u64, source: String },
    #[serde(rename = "setRelayReceiveSink")]
    SetRelayReceiveSink { id: u64, sink: String },
    #[serde(rename = "setRelayPlaybackEnabled")]
    SetRelayPlaybackEnabled { id: u64, enabled: bool },
    #[serde(rename = "setRelayPlaybackGain")]
    SetRelayPlaybackGain { id: u64, gain: f32 },
    #[serde(rename = "setRelayPlaybackMuted")]
    SetRelayPlaybackMuted { id: u64, muted: bool },
    #[serde(rename = "getVideoPreview")]
    GetVideoPreview { id: u64, target: String },
}

impl UiRequest {
    pub fn id(&self) -> u64 {
        match self {
            Self::GetSnapshot { id }
            | Self::GetNodeDiagnostics { id, .. }
            | Self::GetEffectDiagnostics { id, .. }
            | Self::GetPatchbayDiagnostics { id }
            | Self::Connect { id, .. }
            | Self::Disconnect { id, .. }
            | Self::MoveNode { id, .. }
            | Self::SetVolume { id, .. }
            | Self::SetMuted { id, .. }
            | Self::CreateEffect { id, .. }
            | Self::SetEffectEnabled { id, .. }
            | Self::SetEffectParameter { id, .. }
            | Self::RemoveEffect { id, .. }
            | Self::CreateRecorder { id, .. }
            | Self::RemoveRecorder { id, .. }
            | Self::StartRecording { id, .. }
            | Self::StopRecording { id, .. }
            | Self::DiscardRecording { id, .. }
            | Self::SaveRecording { id, .. }
            | Self::SavePatchbay { id, .. }
            | Self::LoadPatchbay { id, .. }
            | Self::SetPatchbayDirectory { id, .. }
            | Self::SnapshotPatchbay { id, .. }
            | Self::SetPatchbayActivated { id, .. }
            | Self::SetPatchbayRulePinned { id, .. }
            | Self::AddPatchbayRule { id, .. }
            | Self::SetPatchbayRule { id, .. }
            | Self::RemovePatchbayRule { id, .. }
            | Self::SavePatchbayProfile { id, .. }
            | Self::LoadPatchbayProfile { id, .. }
            | Self::SaveRecoveredRecording { id, .. }
            | Self::DiscardRecoveredRecording { id, .. }
            | Self::SaveConfig { id, .. }
            | Self::SetNodeAppearance { id, .. }
            | Self::CreateVideoFilter { id, .. }
            | Self::RemoveVideoFilter { id, .. }
            | Self::SetVideoFilterEnabled { id, .. }
            | Self::StartScreenCast { id, .. }
            | Self::StopScreenCast { id, .. }
            | Self::CreateVirtualDisplay { id, .. }
            | Self::StopVirtualDisplay { id, .. }
            | Self::StartRelayHost { id, .. }
            | Self::StopRelayHost { id, .. }
            | Self::ConnectRelay { id, .. }
            | Self::CancelRelayConnect { id, .. }
            | Self::DisconnectRelay { id, .. }
            | Self::StartRelayDiscovery { id, .. }
            | Self::StopRelayDiscovery { id, .. }
            | Self::AcceptRelayEnrollment { id, .. }
            | Self::RejectRelayEnrollment { id, .. }
            | Self::RemoveRelayTrustedPeer { id, .. }
            | Self::SetRelaySendSource { id, .. }
            | Self::SetRelayReceiveSink { id, .. }
            | Self::SetRelayPlaybackEnabled { id, .. }
            | Self::SetRelayPlaybackGain { id, .. }
            | Self::SetRelayPlaybackMuted { id, .. }
            | Self::GetVideoPreview { id, .. } => *id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::UiRequest;

    #[test]
    fn patchbay_rule_commands_parse_camel_case_fields() {
        let request: UiRequest = serde_json::from_str(
            r#"{"type":"addPatchbayRule","id":7,"outputNode":"Audio Capture","outputPort":"capture_FL","inputNode":"Audio Playback","inputPort":"playback_FL"}"#,
        )
        .unwrap();
        let UiRequest::AddPatchbayRule {
            id,
            output_node,
            input_port,
            ..
        } = request
        else {
            panic!("expected addPatchbayRule");
        };
        assert_eq!(id, 7);
        assert_eq!(output_node, "Audio Capture");
        assert_eq!(input_port, "playback_FL");
    }

    #[test]
    fn diagnostics_commands_parse_camel_case_fields() {
        let node: UiRequest =
            serde_json::from_str(r#"{"type":"getNodeDiagnostics","id":8,"node":"42"}"#).unwrap();
        assert!(matches!(node, UiRequest::GetNodeDiagnostics { id: 8, .. }));

        let effect: UiRequest =
            serde_json::from_str(r#"{"type":"getEffectDiagnostics","id":9,"instanceId":"gate-1"}"#)
                .unwrap();
        let UiRequest::GetEffectDiagnostics { instance_id, .. } = effect else {
            panic!("expected getEffectDiagnostics");
        };
        assert_eq!(instance_id, "gate-1");

        let patchbay: UiRequest =
            serde_json::from_str(r#"{"type":"getPatchbayDiagnostics","id":10}"#).unwrap();
        assert!(matches!(
            patchbay,
            UiRequest::GetPatchbayDiagnostics { id: 10 }
        ));
    }
}
