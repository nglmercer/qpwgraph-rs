//! Serializable contract shared by UI frontends and local UI services.
//!
//! Numeric graph identifiers use strings at the JSON boundary so JavaScript
//! clients do not lose precision in the backend-namespaced `u64` values.

use serde::{Deserialize, Serialize};

pub const UI_PROTOCOL_VERSION: u32 = 1;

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
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiNode {
    pub id: String,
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
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum UiRequest {
    #[serde(rename = "getSnapshot")]
    GetSnapshot { id: u64 },
    #[serde(rename = "connect")]
    Connect {
        id: u64,
        #[serde(rename = "outputPort")]
        output_port: String,
        #[serde(rename = "inputPort")]
        input_port: String,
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
}

impl UiRequest {
    pub fn id(&self) -> u64 {
        match self {
            Self::GetSnapshot { id }
            | Self::Connect { id, .. }
            | Self::Disconnect { id, .. }
            | Self::MoveNode { id, .. }
            | Self::SetVolume { id, .. }
            | Self::SetMuted { id, .. } => *id,
        }
    }
}
