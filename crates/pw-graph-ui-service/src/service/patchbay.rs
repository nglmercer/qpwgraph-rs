use crate::service::ServiceState;
use pw_graph_config::AppConfig;
use pw_graph_core::{
    Direction, EndpointMatchMode, EndpointResolution, EndpointSelector, Graph, NodeIdentity,
    NodeType, PortId, PortType,
};
use pw_graph_patchbay::{PatchConnection, Patchbay};
use std::time::Instant;

fn select_patchbay_path(state: &mut ServiceState, path: std::path::PathBuf) {
    state.config.patchbay_dir = path.parent().map(std::path::PathBuf::from);
    state
        .config
        .recent_patchbay_paths
        .retain(|item| item != &path);
    state.config.recent_patchbay_paths.insert(0, path.clone());
    state.config.recent_patchbay_paths.truncate(8);
    state.config.patchbay_path = Some(path.clone());
    state
        .config
        .patchbay_profiles
        .insert(state.config.active_patchbay_profile.clone(), path.clone());
    state.patchbay_path = Some(path);
}

pub(super) fn load_patchbay(
    config: &AppConfig,
    config_file: &std::path::Path,
) -> (Patchbay, std::path::PathBuf) {
    let default_file = config_file.with_file_name("default.qpwgraph");
    let path = config
        .patchbay_profiles
        .get(&config.active_patchbay_profile)
        .cloned()
        .or_else(|| config.patchbay_path.clone())
        .unwrap_or(default_file);
    let mut patchbay = match Patchbay::load_from(&path) {
        Ok(patchbay) => patchbay,
        Err(error) if path.exists() => {
            eprintln!(
                "could not load patchbay {} ({error}); starting with an empty in-memory set",
                path.display()
            );
            Patchbay::new("default")
        }
        Err(_) => Patchbay::new("default"),
    };
    patchbay.set_merger_patterns(config.merger_node_patterns.clone());
    (patchbay, path)
}

fn resolve_named_patchbay_endpoint(
    graph: &Graph,
    node_name: &str,
    port_name: &str,
    direction: Direction,
) -> Result<(PortId, NodeType, PortType), String> {
    let selector = EndpointSelector {
        node_type: NodeType::Unknown,
        identity: NodeIdentity::with_node_name(node_name),
        port_name: port_name.to_owned(),
        channel: None,
        direction,
        port_type: PortType::Unknown,
        match_mode: EndpointMatchMode::Instance,
    };
    let resolution = graph.resolve_endpoint(&selector);
    let port_id = resolution.port_id().ok_or_else(|| match resolution {
        EndpointResolution::Ambiguous(candidates) => {
            format!("status.rule_endpoint_ambiguous|count={}", candidates.len())
        }
        _ => "status.rule_endpoint_not_found".to_owned(),
    })?;
    let port = graph
        .port(port_id)
        .ok_or_else(|| "status.rule_endpoint_not_found".to_owned())?;
    let node = graph
        .node(port.node_id)
        .ok_or_else(|| "status.rule_endpoint_not_found".to_owned())?;
    Ok((port_id, node.node_type, port.port_type))
}

fn build_patch_connection(
    graph: &Graph,
    output_node: &str,
    output_port: &str,
    input_node: &str,
    input_port: &str,
) -> Result<PatchConnection, String> {
    let output_node = output_node.trim();
    let output_port = output_port.trim();
    let input_node = input_node.trim();
    let input_port = input_port.trim();
    if output_node.is_empty()
        || output_port.is_empty()
        || input_node.is_empty()
        || input_port.is_empty()
    {
        return Err("status.rule_invalid".to_owned());
    }
    let (output_id, output_node_type, output_type) =
        resolve_named_patchbay_endpoint(graph, output_node, output_port, Direction::Source)?;
    let (input_id, input_node_type, input_type) =
        resolve_named_patchbay_endpoint(graph, input_node, input_port, Direction::Sink)?;
    if output_type != input_type
        && output_type != PortType::Unknown
        && input_type != PortType::Unknown
    {
        return Err("status.rule_endpoint_incompatible".to_owned());
    }
    Ok(PatchConnection {
        output_port: output_id,
        input_port: input_id,
        node_type: output_node_type,
        output_node_type: Some(output_node_type),
        input_node_type: Some(input_node_type),
        port_type: output_type,
        output_node: output_node.to_owned(),
        output_name: output_port.to_owned(),
        input_node: input_node.to_owned(),
        input_name: input_port.to_owned(),
        output_selector: graph.port_key(output_id).map(|key| key.selector()),
        input_selector: graph.port_key(input_id).map(|key| key.selector()),
        ..PatchConnection::default()
    })
}

pub(super) fn save_file(state: &mut ServiceState, path: Option<String>) -> Result<(), String> {
    if let Some(path) = path.filter(|path| !path.trim().is_empty()) {
        select_patchbay_path(state, std::path::PathBuf::from(path));
        state.save_config()?;
    }
    state.save_patchbay();
    Ok(())
}

pub(super) fn save_profile(state: &mut ServiceState, name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("profile name is empty".to_owned());
    }

    let path = state.patchbay_path.clone().unwrap_or_else(|| {
        state
            .config
            .patchbay_dir
            .clone()
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join(format!("{trimmed}.qpwgraph"))
    });
    if state.patchbay_path.is_none() {
        select_patchbay_path(state, path.clone());
    }
    state.patchbay.name = trimmed.to_owned();
    state.save_patchbay();
    state
        .config
        .patchbay_profiles
        .insert(trimmed.to_owned(), path.clone());
    state.config.active_patchbay_profile = trimmed.to_owned();
    if let Err(error) = state.save_config() {
        eprintln!("{error}");
    }
    Ok(())
}

pub(super) fn load_file(state: &mut ServiceState, path: Option<String>) -> Result<(), String> {
    let explicit_path = path.filter(|path| !path.trim().is_empty());
    let Some(path) = explicit_path
        .clone()
        .map(std::path::PathBuf::from)
        .or_else(|| state.patchbay_path.clone())
    else {
        return Err("demo patchbay has no file backing".to_owned());
    };
    state.patchbay = Patchbay::load_from(&path).map_err(|error| error.to_string())?;
    state
        .patchbay
        .set_merger_patterns(state.config.merger_node_patterns.clone());
    if explicit_path.is_some() {
        select_patchbay_path(state, path);
        state.save_config()?;
    }
    state.reconciler.schedule_now(Instant::now());
    Ok(())
}

pub(super) fn load_profile(state: &mut ServiceState, name: &str) -> Result<(), String> {
    let Some(path) = state.config.patchbay_profiles.get(name.trim()).cloned() else {
        return Err(format!("unknown patchbay profile {name}"));
    };
    let patchbay = Patchbay::load_from(&path).map_err(|error| error.to_string())?;
    state.patchbay = patchbay;
    state
        .patchbay
        .set_merger_patterns(state.config.merger_node_patterns.clone());
    state.patchbay_path = Some(path);
    state.config.active_patchbay_profile = name.trim().to_owned();
    state.reconciler.schedule_now(Instant::now());
    if let Err(error) = state.save_config() {
        eprintln!("{error}");
    }
    Ok(())
}

pub(super) fn edit_rule(
    state: &mut ServiceState,
    index: Option<usize>,
    output_node: &str,
    output_port: &str,
    input_node: &str,
    input_port: &str,
) -> Result<(), String> {
    let existing = index
        .map(|i| {
            state
                .patchbay
                .connections
                .get_mut(i)
                .ok_or_else(|| "status.rule_not_found".to_owned())
        })
        .transpose()?;
    let mut connection = build_patch_connection(
        state.backend.driver().graph(),
        output_node,
        output_port,
        input_node,
        input_port,
    )?;
    if let Some(rule) = existing {
        connection.pinned = rule.pinned;
        *rule = connection;
    } else {
        state.patchbay.connections.push(connection);
    }
    state.save_patchbay();
    state.reconciler.schedule_now(Instant::now());
    Ok(())
}
