//! Topology, connections and graph mutation.
use super::{
    AudioMeter, BackendCapabilities, BackendError, BackendResult, EffectDriver, MeterPolicy,
    NodeAudioState, NodeCapabilities,
};
use pw_graph_core::{
    Graph, GraphError, Link, LinkId, Node, NodeId, NodeType, PortId, PortKey, PortType,
};
use std::collections::BTreeSet;

/// Whether a source/destination pair represents a normal route, a read-only
/// capture operation, or an unsupported mutation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ConnectionSupport {
    #[default]
    Unsupported,
    Route,
    CaptureOnly,
}

fn unsupported_node_op(operation: &str) -> BackendError {
    BackendError::unsupported(format!("node {operation} is not supported by this backend"))
}

/// On-demand snapshot of connected direct audio ports and their shared clock.
#[derive(Clone, Debug)]
pub struct MediaDiagnostics {
    pub timing: qpw_runtime::Timing,
    pub thread_cpu: Option<std::time::Duration>,
    pub block_period: std::time::Duration,
    pub restarted: usize,
    /// Frames discarded on capture or padded with silence during playback.
    pub ports: std::collections::BTreeMap<PortId, u64>,
}

/// Common operations needed by commands, patchbay activation, and the UI.
pub trait GraphDriver: EffectDriver {
    /// Read counters without opening devices or starting the router.
    fn media_diagnostics(&self) -> Option<MediaDiagnostics> {
        None
    }

    /// Capabilities shared by the resources of this driver.
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::default()
    }

    fn refresh(&mut self) -> BackendResult<Vec<Node>>;

    /// Refresh only when this driver's change-detection policy says it is
    /// needed. Native drivers with an event-driven registry can keep the
    /// default, while a composite can use this hook to poll only the child
    /// whose topology needs reconciliation.
    fn refresh_if_needed(&mut self) -> BackendResult<Vec<Node>> {
        self.refresh()
    }

    fn connect(&mut self, src: PortId, dst: PortId) -> BackendResult<Link>;
    fn disconnect(&mut self, link: LinkId) -> BackendResult<Link>;

    /// Whether a link is a user-mutable native connection.
    ///
    /// Most graph backends expose only mutable links, so the default is true
    /// for links present in the driver's graph. Backends that project an
    /// observed relationship (for example a Windows application session's
    /// current endpoint) can override this and keep the relationship visible
    /// without allowing it into patchbay mutation or persistence flows.
    fn is_link_mutable(&self, link: LinkId) -> bool {
        self.graph().link(link).is_some()
    }

    /// Whether this node's ports can take part in a new link.
    ///
    /// A backend-wide `connect` capability is a union. The canvas asks per
    /// node so it offers a connect gesture only where one can actually
    /// succeed; on Windows a stable application session can be a documented
    /// process-loopback source without being re-pointed to another endpoint.
    ///
    /// The default follows the backend-wide capability, which is right for
    /// every backend whose nodes are uniform.
    fn node_supports_routing(&self, _node: NodeId) -> bool {
        self.capabilities().connect
    }

    /// Decide what a connection gesture means for this particular pair.
    ///
    /// The default is a normal route for uniform backends. Windows overrides
    /// this to distinguish read-only application process capture from normal
    /// endpoint routes.
    fn connection_support(&self, output: PortId, input: PortId) -> ConnectionSupport {
        let Some(output_port) = self.graph().port(output) else {
            return ConnectionSupport::Unsupported;
        };
        let Some(input_port) = self.graph().port(input) else {
            return ConnectionSupport::Unsupported;
        };
        if !output_port.direction.is_source() || !input_port.direction.is_sink() {
            return ConnectionSupport::Unsupported;
        }
        if output_port.port_type != input_port.port_type
            && output_port.port_type != PortType::Unknown
            && input_port.port_type != PortType::Unknown
        {
            return ConnectionSupport::Unsupported;
        }
        let Some(output_node) = self.graph().node(output_port.node_id) else {
            return ConnectionSupport::Unsupported;
        };
        let Some(input_node) = self.graph().node(input_port.node_id) else {
            return ConnectionSupport::Unsupported;
        };
        if input_node.node_type == NodeType::Recorder && self.capabilities().recorders {
            if input_port.port_type != PortType::Audio {
                return ConnectionSupport::Unsupported;
            }
            return if self.node_supports_routing(output_node.id) {
                ConnectionSupport::Route
            } else {
                ConnectionSupport::Unsupported
            };
        }
        if self.capabilities().connect
            && self.node_supports_routing(output_node.id)
            && self.node_supports_routing(input_node.id)
        {
            ConnectionSupport::Route
        } else {
            ConnectionSupport::Unsupported
        }
    }

    /// Connect a stable pair, returning `None` when it is already present.
    /// The refresh is deliberately part of this helper: a UI action can be
    /// based on the previous frame while a PipeWire stream is being recreated.
    fn connect_by_key_if_missing(
        &mut self,
        output: &PortKey,
        input: &PortKey,
    ) -> BackendResult<Option<Link>> {
        self.refresh()?;
        if self.graph().find_link_by_keys(output, input).is_some() {
            return Ok(None);
        }
        // Clearing a stale manual-disconnect rule is part of an actual new
        // connection attempt. Do it only after the existing-link check so a
        // no-op command cannot alter suppression state belonging to a pair
        // that was already present before the command ran.
        self.allow_connection(output, input);
        let output_id = self.graph().resolve_port_key(output).ok_or_else(|| {
            BackendError::Native(format!(
                "source port {}:{} is no longer available",
                output.node_name, output.port_name
            ))
        })?;
        let input_id = self.graph().resolve_port_key(input).ok_or_else(|| {
            BackendError::Native(format!(
                "destination port {}:{} is no longer available",
                input.node_name, input.port_name
            ))
        })?;
        match self.connect(output_id, input_id) {
            Ok(link) => Ok(Some(link)),
            Err(BackendError::Graph(GraphError::DuplicateConnection(_, _))) => {
                self.refresh()?;
                if self.graph().find_link_by_keys(output, input).is_some() {
                    Ok(None)
                } else {
                    Err(BackendError::Graph(GraphError::DuplicateConnection(
                        output_id, input_id,
                    )))
                }
            }
            Err(error) => Err(error),
        }
    }

    /// Disconnect a stable pair, returning `None` when it already vanished.
    fn disconnect_by_key_if_present(
        &mut self,
        output: &PortKey,
        input: &PortKey,
    ) -> BackendResult<Option<Link>> {
        self.refresh()?;
        let link = self.graph().find_link_by_keys(output, input);
        let Some(link) = link else {
            self.suppress_connection(output, input);
            return Ok(None);
        };
        match self.disconnect(link.id) {
            Ok(link) => Ok(Some(link)),
            Err(BackendError::Graph(GraphError::MissingLink(_))) => {
                self.suppress_connection(output, input);
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Rollback variant of [`Self::disconnect_by_key_if_present`]. A missing
    /// link is not an intentional user disconnect during rollback, so it must
    /// not create a new suppression rule as a side effect. This keeps a race
    /// with another graph owner from changing the pair's pre-existing policy.
    fn disconnect_by_key_if_present_without_suppression(
        &mut self,
        output: &PortKey,
        input: &PortKey,
    ) -> BackendResult<Option<Link>> {
        self.refresh()?;
        let Some(link) = self.graph().find_link_by_keys(output, input) else {
            return Ok(None);
        };
        match self.disconnect(link.id) {
            Ok(link) => Ok(Some(link)),
            Err(BackendError::Graph(GraphError::MissingLink(_))) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Native drivers may keep a short-lived suppression rule after a manual
    /// disconnect. An explicit connect/undo clears that rule.
    fn allow_connection(&mut self, _output: &PortKey, _input: &PortKey) {}

    /// Remember a manual deletion even if the link vanished during the
    /// refresh that preceded the operation.
    fn suppress_connection(&mut self, _output: &PortKey, _input: &PortKey) {}

    fn set_node_position(
        &mut self,
        node: pw_graph_core::NodeId,
        position: [f32; 2],
    ) -> BackendResult<()> {
        let _ = (node, position);
        Err(unsupported_node_op("layout"))
    }

    fn set_node_mute(&mut self, node: NodeId, muted: bool) -> BackendResult<()> {
        let _ = (node, muted);
        Err(unsupported_node_op("mute"))
    }

    fn set_node_volume(&mut self, node: NodeId, volume: f32) -> BackendResult<()> {
        let _ = (node, volume);
        Err(unsupported_node_op("volume"))
    }

    /// Current audio state of one node, read from the backend.
    ///
    /// The backend owns this: callers must render what is returned rather than
    /// remembering a value of their own. A backend that cannot read a node
    /// returns [`NodeAudioState::UNSUPPORTED`] rather than an error, so a graph
    /// containing one uncontrollable node still renders. An error is reserved
    /// for a node that does not exist or a backend that failed to answer.
    ///
    /// The default is `UNSUPPORTED`, which keeps every existing backend honest
    /// until it implements a real reader.
    fn node_audio_state(&self, node: NodeId) -> BackendResult<NodeAudioState> {
        let _ = node;
        Ok(NodeAudioState::UNSUPPORTED)
    }

    /// What this specific node supports, for deciding which controls to draw.
    ///
    /// The default derives the control half from [`Self::node_audio_state`] and
    /// the meter half from the backend-wide meter capability, which is right
    /// for backends that meter uniformly. Backends whose nodes differ (for
    /// example Windows endpoints and sessions can expose different native
    /// meter interfaces) override this.
    fn node_capabilities(&self, node: NodeId) -> NodeCapabilities {
        let mut capabilities = self
            .node_audio_state(node)
            .map(|state| state.control_capabilities())
            .unwrap_or(NodeCapabilities::NONE);
        if self.capabilities().meters {
            capabilities.meter_peak = true;
            capabilities.meter_rms = true;
        }
        capabilities
    }

    fn graph(&self) -> &Graph;

    /// Returns whether registry state changed since the last `refresh`.
    /// Backends without event-driven registries may keep the default `false`.
    fn graph_dirty(&self) -> bool {
        false
    }

    /// Whether [`Self::graph_dirty`] is a trustworthy signal.
    ///
    /// A backend that watches its registry reports every topology change, so
    /// the application can refresh on the signal and treat its timer as a rare
    /// safety net. A backend that cannot must be polled, which is why the
    /// default is `false`: polling something that does report changes only
    /// wastes work, but trusting a flag that is never set would freeze the
    /// graph.
    fn reports_graph_changes(&self) -> bool {
        false
    }

    fn is_node_type(&self, node_type: NodeType) -> bool {
        matches!(node_type, NodeType::PipeWire | NodeType::Effect)
    }

    fn is_port_type(&self, port_type: PortType) -> bool {
        matches!(
            port_type,
            PortType::Audio | PortType::Video | PortType::MidiJack
        )
    }

    /// Resolve the two endpoints of a link that an effect is about to replace,
    /// failing if either port vanished or no direct link exists between them.
    /// Both drivers share this preamble for `insert_effect`.
    fn effect_link_endpoints(
        &self,
        source: &PortKey,
        destination: &PortKey,
    ) -> BackendResult<(PortId, PortId, Link)> {
        let (output, input) = self.effect_resolve_and_validate_endpoints(
            source,
            destination,
            BackendError::effect_source_unavailable(),
            BackendError::effect_destination_unavailable(),
        )?;
        let link = self
            .graph()
            .links
            .values()
            .find(|link| link.output_port == output && link.input_port == input)
            .cloned()
            .ok_or_else(BackendError::effect_not_linked)?;
        Ok((output, input, link))
    }

    /// Resolve and validate the saved endpoints of an inserted effect. Both
    /// drivers call this while removing an effect so its original routing can
    /// still be restored after the effect node has been destroyed.
    fn effect_restore_endpoints(
        &self,
        source: &PortKey,
        destination: &PortKey,
    ) -> BackendResult<(PortId, PortId)> {
        self.effect_resolve_and_validate_endpoints(
            source,
            destination,
            BackendError::effect_source_disappeared(),
            BackendError::effect_destination_disappeared(),
        )
    }

    /// Shared endpoint resolution: resolve both ports by key, validate their
    /// directions, and return their numeric IDs.
    fn effect_resolve_and_validate_endpoints(
        &self,
        source: &PortKey,
        destination: &PortKey,
        source_error: BackendError,
        destination_error: BackendError,
    ) -> BackendResult<(PortId, PortId)> {
        let output = self.graph().resolve_port_key(source).ok_or(source_error)?;
        let input = self
            .graph()
            .resolve_port_key(destination)
            .ok_or(destination_error)?;
        let output_port = self
            .graph()
            .port(output)
            .ok_or(GraphError::MissingPort(output))?;
        let input_port = self
            .graph()
            .port(input)
            .ok_or(GraphError::MissingPort(input))?;
        if !output_port.direction.is_source() {
            return Err(GraphError::NotSource(output).into());
        }
        if !input_port.direction.is_sink() {
            return Err(GraphError::NotSink(input).into());
        }
        Ok((output, input))
    }

    fn audio_meters(&mut self) -> BackendResult<Vec<AudioMeter>> {
        Ok(Vec::new())
    }

    /// Choose how aggressively the backend may attach metering streams.
    fn set_meter_policy(&mut self, policy: MeterPolicy) -> BackendResult<()> {
        let _ = policy;
        Ok(())
    }

    /// Declare the nodes the UI currently wants a meter for.
    ///
    /// Under [`MeterPolicy::OnDemand`] this is the only thing that makes a
    /// backend open a helper stream. Callers are expected to repeat the
    /// request while the meter stays visible; backends may keep a stream alive
    /// briefly after the last request so minimizing/restoring a window does
    /// not thrash streams.
    fn request_meters(&mut self, nodes: &BTreeSet<NodeId>) -> BackendResult<()> {
        let _ = nodes;
        Ok(())
    }

    /// Release every helper stream this backend owns.
    ///
    /// This is the escape hatch for a session whose devices were resumed or
    /// renegotiated by metering: dropping the streams lets the session manager
    /// suspend and restore the nodes to their configured defaults.
    fn reset_audio_config(&mut self) -> BackendResult<()> {
        Ok(())
    }
}
