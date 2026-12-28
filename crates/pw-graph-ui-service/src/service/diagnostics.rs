use crate::service::ServiceState;
use pw_graph_core::NodeId;
use std::fmt::Write;

pub(super) fn node_diagnostics_response(
    state: &ServiceState,
    node_id: NodeId,
) -> Result<String, String> {
    pw_graph_app_core::diagnostics::node_report(state.backend.driver(), node_id)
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
