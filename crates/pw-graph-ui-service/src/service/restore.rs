//! Restore live graph state before the first UI snapshot and reconciliation.
use super::{settings, ServiceState};
use pw_graph_backend::{EffectCreateRequest, EffectTarget};
use pw_graph_config::{node_layout_key, AppConfig};
use pw_graph_core::{Graph, NodeId};
use std::collections::BTreeMap;

pub(super) fn positions(graph: &Graph, config: &AppConfig) -> BTreeMap<NodeId, [f32; 2]> {
    let counts = settings::layout_key_counts(graph);
    let mut legacy_counts = BTreeMap::new();
    let legacy = |node: &pw_graph_core::Node| format!("{:?}:{}", node.node_type, node.name);
    for node in graph.nodes.values() {
        *legacy_counts.entry(legacy(node)).or_insert(0usize) += 1;
    }
    graph
        .nodes
        .values()
        .filter_map(|node| {
            let key = node_layout_key(node);
            let old = legacy(node);
            let position = config
                .node_positions
                .get(&node.id.0.to_string())
                .or_else(|| {
                    if counts.get(&key) != Some(&1) {
                        return None;
                    }
                    config.node_positions_by_name.get(&key).or_else(|| {
                        if legacy_counts.get(&old) == Some(&1) {
                            config.node_positions_by_name.get(&old)
                        } else {
                            None
                        }
                    })
                })?;
            Some((node.id, *position))
        })
        .collect()
}

pub(super) fn startup(state: &mut ServiceState) {
    if state.backend.is_demo() {
        return;
    }
    #[cfg(target_os = "windows")]
    if let super::DesktopBackend::Live(driver) = &mut state.backend {
        let config = &state.config;
        driver.configure_windows_app_routing(config.windows.experimental_app_routing);
        if !config.windows_application_routes.is_empty() {
            if let Err(error) = driver
                .reconcile_windows_application_routes(config.windows_application_routes.clone())
            {
                eprintln!("could not restore application routing: {error}");
            } else if let Some(routes) = driver.windows_application_route_rules() {
                state.config.windows_application_routes = routes;
            }
        }
    }
    let driver = state.backend.driver_mut();
    for (id, position) in positions(driver.graph(), &state.config) {
        if let Err(error) = driver.set_node_position(id, position) {
            eprintln!("could not restore node position: {error}");
        }
    }
    effects(state);
}

pub(super) fn effects(state: &mut ServiceState) {
    let driver = state.backend.driver_mut();
    if !driver.supports_effect_nodes() {
        return;
    }
    for inserted in [false, true] {
        for saved in &state.config.effects {
            let position = saved.position;
            let target = match (&saved.source, &saved.destination) {
                (None, None) if !inserted => EffectTarget::Standalone { position },
                (Some(source), Some(destination)) if inserted => {
                    if let Err(error) = driver.connect_by_key_if_missing(source, destination) {
                        eprintln!("could not restore effect endpoints: {error}");
                        continue;
                    }
                    EffectTarget::Insert {
                        source: source.clone(),
                        destination: destination.clone(),
                        position,
                    }
                }
                _ => continue,
            };
            let instance = saved.instance.clone();
            match driver.begin_create_effect(EffectCreateRequest {
                instance_id: instance.instance_id,
                effect_id: instance.effect_id,
                module_path: instance.module_path,
                enabled: instance.enabled,
                parameters: instance.parameters,
                channel_policy: instance.channel_policy,
                target,
            }) {
                Ok(ticket) => {
                    state.restoring.insert(ticket);
                }
                Err(error) => eprintln!("could not restore effect: {error}"),
            }
        }
    }
}
