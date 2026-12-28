//! Effect creation, activation and lifecycle.
use super::{BackendError, BackendResult};
use pw_graph_core::{NodeId, PortId, PortKey};
use pw_graph_effects::{
    ChannelPolicy, EffectDescriptor, EffectHealth, EffectInstanceConfig, EffectLifecycle,
};
pub use pw_graph_effects::{EffectLoadStage, EffectTicket};
use std::collections::BTreeMap;

/// Where a prepared effect will be activated. Preparation itself does not
/// mutate the graph, which keeps insertion transactional until the processor
/// is ready.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum EffectTarget {
    Standalone {
        position: [f32; 2],
    },
    Insert {
        source: PortKey,
        destination: PortKey,
        position: [f32; 2],
    },
}

/// Unified request used by asynchronous creation and restore paths.
#[derive(Clone, Debug)]
pub struct EffectCreateRequest {
    pub instance_id: String,
    pub effect_id: String,
    pub module_path: Option<String>,
    pub enabled: bool,
    pub parameters: BTreeMap<String, f32>,
    pub channel_policy: ChannelPolicy,
    pub target: EffectTarget,
}

/// Lifecycle notifications emitted by a backend after a heavyweight effect
/// has been queued.  The UI/control thread consumes these rather than
/// waiting inside the Create action.
#[derive(Clone, Debug)]
pub enum EffectEvent {
    Loading {
        ticket: EffectTicket,
        stage: EffectLoadStage,
    },
    Ready {
        ticket: EffectTicket,
        instance: Box<EffectInstance>,
    },
    Failed {
        ticket: EffectTicket,
        error: String,
    },
    Cancelled {
        ticket: EffectTicket,
    },
}

/// Parameters used to create a free-standing effect node. The node has one
/// audio input and one audio output, so callers can patch it like any other
/// node in the graph.
#[derive(Clone, Debug)]
pub(crate) struct EffectNodeRequest {
    pub instance_id: String,
    pub effect_id: String,
    pub module_path: Option<String>,
    pub enabled: bool,
    pub parameters: BTreeMap<String, f32>,
    /// Persisted channel intent.  Runtime negotiation resolves this policy
    /// against topology; an unresolved `Auto` must never be rewritten as a
    /// fixed channel count.
    pub channel_policy: ChannelPolicy,
    /// Initial canvas position in logical scene coordinates. Backends that do
    /// not persist layouts may still use it for their in-memory graph model.
    pub position: [f32; 2],
}

impl EffectCreateRequest {
    /// Split presentation and routing once, after preparation succeeds.
    pub(crate) fn into_node(self) -> (EffectNodeRequest, Option<(PortKey, PortKey)>) {
        let (position, endpoints) = match self.target {
            EffectTarget::Standalone { position } => (position, None),
            EffectTarget::Insert {
                source,
                destination,
                position,
            } => (position, Some((source, destination))),
        };
        (
            EffectNodeRequest {
                instance_id: self.instance_id,
                effect_id: self.effect_id,
                module_path: self.module_path,
                enabled: self.enabled,
                parameters: self.parameters,
                channel_policy: self.channel_policy,
                position,
            },
            endpoints,
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EffectInstance {
    pub config: EffectInstanceConfig,
    pub node_id: NodeId,
    pub input_port: PortId,
    pub output_port: PortId,
    /// Original endpoints when this instance was inserted into an existing
    /// link. Free-standing nodes leave both endpoints unset and can be wired
    /// through the regular graph canvas.
    pub source: Option<PortKey>,
    pub destination: Option<PortKey>,
    pub error: Option<String>,
    /// Control-thread worker status, separate from an effect failure.
    pub diagnostics: Option<String>,
    /// Generic lifecycle state. Heavyweight effects are not `Active` until
    /// preparation and PipeWire activation have both completed.
    pub lifecycle: EffectLifecycle,
    /// Generic health state suitable for UI severity styling. Provider
    /// diagnostics remain available in `diagnostics` for detailed inspection.
    pub health: EffectHealth,
}

/// Effect operations are intentionally separate from topology operations. A
/// backend that cannot host realtime processing can still implement the graph
/// API and return a precise Unsupported error here.
pub trait EffectDriver {
    fn effect_descriptors(&self) -> Vec<EffectDescriptor> {
        Vec::new()
    }

    fn effect_instances(&self) -> Vec<EffectInstance> {
        Vec::new()
    }

    /// Build a full provider report on demand. Normal effect snapshots must
    /// remain cheap enough for routine UI synchronization.
    fn effect_diagnostics(&self, _instance_id: &str) -> BackendResult<Option<String>> {
        Ok(None)
    }

    /// Whether the backend can create a processing node. Exposing an effect
    /// descriptor is not enough: the app uses this capability to avoid
    /// presenting an enabled Create action on a backend that cannot host DSP.
    fn supports_effect_nodes(&self) -> bool {
        false
    }

    /// Begin preparation without mutating the graph. Backends with a
    /// heavyweight loader return a ticket immediately; lightweight backends
    /// may implement this by queueing an already-completed Ready event.
    fn begin_create_effect(
        &mut self,
        _request: EffectCreateRequest,
    ) -> BackendResult<EffectTicket> {
        Err(unsupported_effect())
    }

    fn poll_effect_events(&mut self) -> BackendResult<Vec<EffectEvent>> {
        Ok(Vec::new())
    }

    fn cancel_effect(&mut self, _ticket: EffectTicket) -> BackendResult<()> {
        Err(unsupported_effect())
    }

    fn set_effect_enabled(&mut self, _instance_id: &str, _enabled: bool) -> BackendResult<()> {
        Err(unsupported_effect())
    }

    fn set_effect_parameter(
        &mut self,
        _instance_id: &str,
        _parameter: &str,
        _value: f32,
    ) -> BackendResult<()> {
        Err(unsupported_effect())
    }

    fn remove_effect(&mut self, _instance_id: &str) -> BackendResult<()> {
        Err(unsupported_effect())
    }
}

fn unsupported_effect() -> BackendError {
    BackendError::unsupported("effect processing is not available for this backend")
}
