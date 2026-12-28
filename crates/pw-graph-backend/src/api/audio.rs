//! Metering policy, audio controls and capability reporting.
use pw_graph_core::{NodeId, PortId};
use std::collections::BTreeSet;

/// How freely a backend may open helper streams to measure audio levels.
///
/// Measuring a PipeWire node means connecting a real capture stream to it. The
/// session manager links that stream like any other client, which resumes
/// suspended devices and can make the daemon renegotiate the graph rate. Doing
/// that for every audio node continuously can visibly rewrite the user's audio
/// configuration, so metering defaults to [`MeterPolicy::OnDemand`], which is
/// limited to nodes represented by a currently visible application window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MeterPolicy {
    Disabled,
    #[default]
    OnDemand,
    Always,
}

impl MeterPolicy {
    /// All variants, in declaration order.
    pub const ALL: [Self; 3] = [Self::Disabled, Self::OnDemand, Self::Always];

    /// Stable string representation of each variant.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "off",
            Self::OnDemand => "on-demand",
            Self::Always => "always",
        }
    }

    /// Parse with extended aliases per variant. Unknown values fall back to
    /// the default so a hand-edited or older config file still starts.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "disabled" | "none" => Self::Disabled,
            "always" | "all" => Self::Always,
            "on-demand" => Self::OnDemand,
            _ => Self::default(),
        }
    }
}

/// Operations a backend can perform on the resources it exposes.
///
/// Capabilities are advisory for presentation and command routing. Every
/// mutating method still validates the operation and returns
/// [`BackendError::Unsupported`] when a caller reaches an unavailable feature.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BackendCapabilities {
    pub topology: bool,
    pub connect: bool,
    pub disconnect: bool,
    pub volume: bool,
    pub mute: bool,
    pub meters: bool,
    pub effects: bool,
    pub relay: bool,
    pub recorders: bool,
    /// Linux PipeWire video: filter nodes, capture, and previews.
    pub video: bool,
}

impl BackendCapabilities {
    /// Combine capabilities when a composite exposes multiple child drivers.
    pub const fn union(self, other: Self) -> Self {
        Self {
            topology: self.topology || other.topology,
            connect: self.connect || other.connect,
            disconnect: self.disconnect || other.disconnect,
            volume: self.volume || other.volume,
            mute: self.mute || other.mute,
            meters: self.meters || other.meters,
            effects: self.effects || other.effects,
            relay: self.relay || other.relay,
            recorders: self.recorders || other.recorders,
            video: self.video || other.video,
        }
    }
}

/// A normalized, node-level audio reading supplied by a backend.
///
/// PipeWire exposes graph topology separately from audio buffers, so meters
/// are deliberately kept as an optional side channel. An empty collection is
/// a valid result for backends that do not provide runtime audio data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioMeter {
    pub node_id: NodeId,
    /// Port represented by this reading. A node-level fallback is used when
    /// the backend cannot expose a stable port association.
    pub port_id: Option<PortId>,
    /// Root-mean-square level normalized to 0..=1.
    pub rms: f32,
    /// Peak level normalized to 0..=1.
    pub peak: f32,
    /// Milliseconds since the backend received the last audio buffer.
    pub age_ms: u32,
    pub available: bool,
}

/// Whether a media class names a playback device whose output can be observed
/// through its monitor ports.
///
/// PipeWire device sinks (`Audio/Sink`) carry the audio a user actually hears.
/// Application streams (`Stream/Output/Audio`, `Stream/Input/Audio`) never
/// match, because a stream has no monitor of its own.
pub fn media_class_is_playback_sink(media_class: &str) -> bool {
    media_class.to_ascii_lowercase().contains("sink")
}

/// Whether a node can be metered at all.
///
/// A node is measurable when either
/// * it exposes an audio source port -- capture devices and the output side of
///   application streams, which a helper stream can read directly; or
/// * it is a playback sink with audio input ports, which is read through its
///   monitor. Sinks used to be excluded because the check only looked for
///   source ports, so speakers and other output devices never showed a meter
///   even though the meter stream already knew how to capture them.
///
/// Deciding this from plain data keeps the rule testable on every platform,
/// including the ones where the PipeWire driver is not compiled at all.
pub fn is_measurable_audio_node(
    media_class: &str,
    has_audio_source_port: bool,
    has_audio_sink_port: bool,
) -> bool {
    if has_audio_source_port {
        return true;
    }
    media_class_is_playback_sink(media_class) && has_audio_sink_port
}

/// Which nodes should own a meter right now, given a policy.
///
/// Shared by every backend so the three policies mean the same thing
/// everywhere: `Disabled` meters nothing, `Always` meters everything eligible,
/// and `OnDemand` meters only what the UI asked for and is eligible. A request
/// for a node that cannot be measured is ignored rather than honoured.
pub fn nodes_to_meter(
    policy: MeterPolicy,
    measurable: &BTreeSet<NodeId>,
    requested: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    match policy {
        MeterPolicy::Disabled => BTreeSet::new(),
        MeterPolicy::Always => measurable.clone(),
        MeterPolicy::OnDemand => requested.intersection(measurable).copied().collect(),
    }
}

/// Convert a linear gain into the cubed amplitude SPA stores.
///
/// PipeWire keeps `volume` and `channelVolumes` as amplitude cubed, so writing
/// a linear value straight in makes a fader feel wrong at every position but
/// unity and silence. Both directions live here so the pair can be tested on
/// any platform, including ones where the PipeWire driver is not compiled.
pub fn ui_volume_to_spa_volume(volume: f32, max_volume: f32) -> f32 {
    volume.clamp(0.0, max_volume.max(0.0)).powi(3)
}

/// Inverse of [`ui_volume_to_spa_volume`], for reading a level back.
pub fn spa_volume_to_ui_volume(value: f32) -> f32 {
    value.max(0.0).cbrt()
}

/// Audio controls exposed by a graph node when its backend supports them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeAudioControl {
    pub muted: bool,
    pub volume: f32,
}

impl Default for NodeAudioControl {
    fn default() -> Self {
        Self {
            muted: false,
            volume: 1.0,
        }
    }
}

/// What one node can actually do, as opposed to what its backend can do
/// somewhere in the graph.
///
/// [`BackendCapabilities`] answers "does this backend have volume support at
/// all", which is too coarse to drive a card: a Windows endpoint exposes
/// volume and mute while an observed application session may expose neither,
/// and a PipeWire effect node has no audio controls even though the PipeWire
/// backend does. The UI decides which controls to draw from this.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeCapabilities {
    pub volume_read: bool,
    pub volume_write: bool,
    pub mute_read: bool,
    pub mute_write: bool,
    /// Highest volume this node accepts, as a linear scalar where 1.0 is unity.
    ///
    /// Maximum gain is a property of the node, not of its current state, which
    /// is why it lives here. PipeWire allows boost to 1.5; a Windows endpoint
    /// clamps at unity. The fader's top of scale is driven from this, so a
    /// backend that cannot boost never offers a range it would silently clamp.
    pub volume_max: f32,
    pub meter_peak: bool,
    pub meter_rms: bool,
}

/// Unity with no boost headroom. The right answer when nothing is writable.
pub const UNITY_VOLUME: f32 = 1.0;

impl Default for NodeCapabilities {
    fn default() -> Self {
        Self::NONE
    }
}

impl NodeCapabilities {
    /// Nothing is supported. The right answer for a node the backend does not
    /// recognise, and the safe answer while state is still unknown.
    pub const NONE: Self = Self {
        volume_read: false,
        volume_write: false,
        mute_read: false,
        mute_write: false,
        volume_max: UNITY_VOLUME,
        meter_peak: false,
        meter_rms: false,
    };

    /// Full read/write control plus both meter kinds, with boost headroom.
    pub const FULL: Self = Self {
        volume_read: true,
        volume_write: true,
        mute_read: true,
        mute_write: true,
        volume_max: 1.5,
        meter_peak: true,
        meter_rms: true,
    };

    /// Whether any audio control at all should be drawn for this node.
    pub const fn has_any_control(self) -> bool {
        self.volume_read || self.volume_write || self.mute_read || self.mute_write
    }

    /// Whether any meter should be drawn for this node.
    pub const fn has_any_meter(self) -> bool {
        self.meter_peak || self.meter_rms
    }
}

/// The audio state of one node, as reported by the backend that owns it.
///
/// The backend is the source of truth. `None` means "this backend cannot tell
/// you", which is deliberately distinct from a real reading -- the UI must not
/// invent a value to fill the gap, because a fabricated 90%/unmuted card looks
/// exactly like a real one and misreports the system to the user.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NodeAudioState {
    /// Linear scalar where 1.0 is unity gain. Backends that allow boost report
    /// values above 1.0; backends that clamp at unity never do.
    pub volume: Option<f32>,
    pub muted: Option<bool>,
    pub volume_readable: bool,
    pub volume_writable: bool,
    pub mute_readable: bool,
    pub mute_writable: bool,
}

impl NodeAudioState {
    /// A node whose backend exposes no audio controls at all.
    pub const UNSUPPORTED: Self = Self {
        volume: None,
        muted: None,
        volume_readable: false,
        volume_writable: false,
        mute_readable: false,
        mute_writable: false,
    };

    /// A fully controllable node with both values already read.
    pub fn readable(volume: f32, muted: bool) -> Self {
        Self {
            volume: Some(volume),
            muted: Some(muted),
            volume_readable: true,
            volume_writable: true,
            mute_readable: true,
            mute_writable: true,
        }
    }

    /// Whether this node exposes any audio control.
    pub const fn is_supported(&self) -> bool {
        self.volume_readable || self.volume_writable || self.mute_readable || self.mute_writable
    }

    /// The control half of this node's capabilities. Meter capability is not
    /// derivable from audio state, so it is left off here and merged by the
    /// backend's `node_capabilities`.
    ///
    /// `volume_max` describes the node, not its state, so the backend supplies
    /// it here and overrides the unity default when it allows boost.
    pub const fn control_capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            volume_read: self.volume_readable,
            volume_write: self.volume_writable,
            mute_read: self.mute_readable,
            mute_write: self.mute_writable,
            volume_max: UNITY_VOLUME,
            meter_peak: false,
            meter_rms: false,
        }
    }
}
