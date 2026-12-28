use crate::service::ServiceState;
use pw_graph_core::NodeId;
use pw_graph_core::{decode_backend_local_id, decode_backend_namespace};
use std::fmt::Write;

pub(super) fn node_diagnostics_response(
    state: &ServiceState,
    node_id: NodeId,
) -> Result<String, String> {
    let graph = state.backend.driver().graph();
    let node = graph
        .node(node_id)
        .ok_or_else(|| "selected node is no longer present".to_owned())?;
    let identity = node.matching_identity();
    let namespace = decode_backend_namespace(node.id.0);
    let mut report = String::new();
    let _ = writeln!(report, "Node identity diagnostics");
    let _ = writeln!(report, "graph_id={}", node.id.0);
    let _ = writeln!(report, "backend={namespace:?}");
    let _ = writeln!(
        report,
        "current_global_id={}",
        decode_backend_local_id(node.id.0)
    );
    let _ = writeln!(report, "node_type={:?}", node.node_type);
    let _ = writeln!(report, "node.name={}", node.name);
    let _ = writeln!(report, "node.description={:?}", identity.description);
    let _ = writeln!(report, "object.serial={:?}", identity.object_serial);
    let _ = writeln!(report, "client.id={:?}", identity.client_id);
    let _ = writeln!(report, "client.name={:?}", identity.client_name);
    let _ = writeln!(report, "client.api={:?}", identity.client_api);
    let _ = writeln!(report, "application.id={:?}", identity.application_id);
    let _ = writeln!(report, "application.name={:?}", identity.application_name);
    let _ = writeln!(
        report,
        "application.process.binary={:?}",
        identity.process_binary
    );
    let _ = writeln!(report, "application.process.id={:?}", identity.process_id);
    let _ = writeln!(report, "media.role={:?}", identity.media_role);
    let _ = writeln!(report, "media.name={:?}", identity.media_name);
    let _ = writeln!(report, "object.path={:?}", identity.object_path);
    let _ = writeln!(
        report,
        "effect.instance_id={:?}",
        identity.effect_instance_id
    );
    let _ = writeln!(report, "\nPorts:");
    for port_id in &node.ports {
        let Some(port) = graph.port(*port_id) else {
            continue;
        };
        let _ = writeln!(
            report,
            "  graph_id={} current_global_id={} name={} channel={:?} direction={:?} type={:?}",
            port.id.0,
            decode_backend_local_id(port.id.0),
            port.name,
            port.channel,
            port.direction,
            port.port_type,
        );
        if let Some(key) = graph.port_key(port.id) {
            let _ = writeln!(
                report,
                "    selector_resolution={}",
                graph.endpoint_resolution_explanation(&key.selector())
            );
        }
    }
    Ok(report)
}

pub(super) fn patchbay_diagnostics_response(state: &ServiceState) -> Result<String, String> {
    Ok(state.patchbay.debug_report(
        state.backend.driver().graph(),
        state.reconciler.last_report(),
    ))
}

pub(super) fn effect_diagnostics_response(
    state: &ServiceState,
    instance_id: &str,
) -> Result<String, String> {
    if let Some(report) = state
        .backend
        .driver()
        .effect_diagnostics(instance_id)
        .map_err(|error| error.to_string())?
    {
        return Ok(report);
    }
    let instance = state
        .backend
        .driver()
        .effect_instances()
        .into_iter()
        .find(|candidate| candidate.config.instance_id == instance_id)
        .ok_or_else(|| "effect instance is no longer present".to_owned())?;
    let mut report = String::new();
    let _ = writeln!(report, "Effect diagnostics");
    let _ = writeln!(report, "instance_id={}", instance.config.instance_id);
    let _ = writeln!(report, "effect_id={}", instance.config.effect_id);
    let _ = writeln!(report, "node_id={}", instance.node_id.0);
    let _ = writeln!(report, "lifecycle={:?}", instance.lifecycle);
    let _ = writeln!(report, "health={:?}", instance.health);
    let _ = writeln!(report, "enabled={}", instance.config.enabled);
    if let Some(error) = &instance.error {
        let _ = writeln!(report, "error={error}");
    }
    if let Some(diagnostics) = &instance.diagnostics {
        let _ = writeln!(report, "\nWorker diagnostics:\n{diagnostics}");
    }
    Ok(report)
}
