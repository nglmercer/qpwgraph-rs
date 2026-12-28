//! Slint state and error translation. Backend selection, command dispatch
//! and media processing belong to the shared application driver.
use crate::args::Args;
use pw_graph_app_core::{ApplicationDriver as Driver, BackendOptions, DesktopBackend};
use pw_graph_backend::{BackendResult, ConnectionSupport, MeterPolicy};
use pw_graph_core::NodeId;
use pw_graph_i18n::I18n;

pub(crate) struct ApplicationDriver {
    backend: DesktopBackend,
    backend_name: String,
    meter_policy: MeterPolicy,
}

impl ApplicationDriver {
    pub(crate) fn new(args: &Args, meter_policy: MeterPolicy, i18n: &I18n) -> (Self, String) {
        let (backend, availability) = DesktopBackend::open(BackendOptions {
            no_midi: args.no_midi,
            native_media: args.native_media,
            demo: args.demo,
            ..Default::default()
        });
        let mut source = Self {
            backend_name: backend.name(),
            backend,
            meter_policy,
        };
        let mut status = if source.is_demo() {
            i18n.text("status.demo_ready")
        } else if source.backend_name == "unavailable" {
            i18n.text("status.backend_unavailable")
        } else {
            i18n.format(
                "status.live_ready",
                &[("backend", source.backend_name.clone())],
            )
        };
        if !availability.failures.is_empty() {
            status.push_str(" · ");
            status.push_str(
                &availability
                    .failures
                    .iter()
                    .map(|error| i18n.format("status.backend_failed", &[("error", error.clone())]))
                    .collect::<Vec<_>>()
                    .join(" · "),
            );
        }
        if let Err(error) = source.set_meter_policy(meter_policy) {
            status.push_str(" · ");
            status.push_str(&i18n.format(
                "status.meter_policy_failed",
                &[("error", error.to_string())],
            ));
        }
        if let Err(error) = source.driver_mut().refresh() {
            status.push_str(" · ");
            status.push_str(&i18n.format("status.refresh_failed", &[("error", error.to_string())]));
        }
        (source, status)
    }

    pub(crate) fn driver(&self) -> &dyn Driver {
        self.backend.driver()
    }

    pub(crate) fn driver_mut(&mut self) -> &mut dyn Driver {
        self.backend.driver_mut()
    }

    pub(crate) fn backend_name(&self) -> &str {
        &self.backend_name
    }

    /// Text-only Windows audio diagnostics for the support/clipboard path.
    /// Non-Windows and demo backends return an explicit, non-sensitive
    /// availability line rather than pretending a native report exists.
    #[cfg(target_os = "windows")]
    pub(crate) fn windows_audio_report(&self) -> String {
        match &self.backend {
            DesktopBackend::Demo(_) => {
                "qpwgraph Windows audio backend unavailable (demo mode)\n".into()
            }
            DesktopBackend::Live(driver) => driver.windows_audio_report(),
        }
    }

    /// Configure the single Windows automatic-routing boundary. Demo mode
    /// deliberately ignores the setting because it has no native backend.
    #[cfg(target_os = "windows")]
    pub(crate) fn configure_windows_app_routing(&mut self, enabled: bool) {
        if let DesktopBackend::Live(driver) = &mut self.backend {
            driver.configure_windows_app_routing(enabled);
        }
    }

    pub(crate) fn has_alsa(&self) -> bool {
        match &self.backend {
            DesktopBackend::Demo(_) => false,
            DesktopBackend::Live(driver) => driver.has_alsa(),
        }
    }

    pub(crate) fn is_demo(&self) -> bool {
        self.backend.is_demo()
    }

    pub(crate) fn meter_policy(&self) -> MeterPolicy {
        self.meter_policy
    }

    /// Restore persisted Windows application routes and return their explicit
    /// state-machine plans for diagnostics. Other backends reject the request
    /// instead of pretending that a route was applied.
    #[cfg(target_os = "windows")]
    pub(crate) fn reconcile_windows_application_routes(
        &mut self,
        routes: Vec<pw_graph_config::WindowsApplicationRoute>,
    ) -> Result<Vec<pw_graph_backend::ApplicationRoutePlan>, String> {
        match &mut self.backend {
            DesktopBackend::Demo(_) => {
                Err("Windows application routes are unavailable in demo mode".into())
            }
            DesktopBackend::Live(driver) => driver
                .reconcile_windows_application_routes(routes)
                .map_err(|error| error.to_string()),
        }
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn windows_application_route_rules(
        &self,
    ) -> Option<Vec<pw_graph_config::WindowsApplicationRoute>> {
        match &self.backend {
            DesktopBackend::Demo(_) => None,
            DesktopBackend::Live(driver) => driver.windows_application_route_rules(),
        }
    }

    pub(crate) fn set_meter_policy(&mut self, policy: MeterPolicy) -> BackendResult<()> {
        self.meter_policy = policy;
        self.driver_mut().set_meter_policy(policy)
    }

    /// A backend may allow a node to feed an effect or recorder even when
    /// it cannot route that node to an arbitrary endpoint.
    pub(crate) fn node_connectable(&self, node: NodeId) -> bool {
        let driver = self.driver();
        if driver.node_supports_routing(node) {
            return true;
        }

        // Destination-aware support remains useful for backends that expose a
        // capture-only source without marking its whole node connectable.
        let graph = driver.graph();
        let Some(node_record) = graph.node(node) else {
            return false;
        };
        if node_record.node_type == pw_graph_core::NodeType::Recorder {
            return driver.capabilities().recorders
                && node_record.ports.iter().any(|port| {
                    graph
                        .port(*port)
                        .is_some_and(|port| port.direction.is_sink())
                });
        }
        // Effect nodes are qpwgraph-owned routing intermediates.
        // The node must be connectable so its input/output pins can start
        // connection gestures. Actual source/destination compatibility is
        // still validated later by connection_support().
        if node_record.node_type == pw_graph_core::NodeType::Effect {
            return driver.supports_effect_nodes();
        }
        if node_record.node_type != pw_graph_core::NodeType::WindowsAudioSession {
            return false;
        }
        node_record.ports.iter().copied().any(|output| {
            graph
                .port(output)
                .is_some_and(|port| port.direction.is_source())
                && graph.nodes.values().any(|candidate| {
                    candidate.node_type == pw_graph_core::NodeType::Recorder
                        && candidate.ports.iter().copied().any(|input| {
                            matches!(
                                driver.connection_support(output, input),
                                ConnectionSupport::CaptureOnly | ConnectionSupport::Route
                            )
                        })
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_graph_backend::{DemoDriver, GraphDriver};
    use pw_graph_patchbay::Patchbay;

    #[test]
    fn observed_link_stays_immutable_through_application_driver() {
        let mut backend = DemoDriver::demo();
        let link = backend
            .connect(pw_graph_core::PortId(1), pw_graph_core::PortId(3))
            .unwrap();
        backend.mark_link_observed(link.id);

        let application = ApplicationDriver {
            backend: DesktopBackend::Demo(Box::new(backend)),
            backend_name: "test".into(),
            meter_policy: MeterPolicy::Disabled,
        };

        assert!(!application.driver().is_link_mutable(link.id));

        let mut patchbay = Patchbay::new("observed");
        patchbay.snapshot_driver(application.driver(), true);
        assert!(patchbay.connections.is_empty());
    }
}
