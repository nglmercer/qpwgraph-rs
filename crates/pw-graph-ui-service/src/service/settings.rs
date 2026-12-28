use crate::service::requests::parse_node;
use crate::service::ServiceState;
use pw_graph_config::{node_layout_key, AppConfig};
use pw_graph_core::{Graph, NodeAppearance};
use pw_graph_ui_protocol::UiSettings;
use std::collections::BTreeMap;

pub(super) fn meter_policy(config: &AppConfig) -> pw_graph_backend::MeterPolicy {
    match config.audio_meters.as_str() {
        "off" | "disabled" => pw_graph_backend::MeterPolicy::Disabled,
        "always" => pw_graph_backend::MeterPolicy::Always,
        _ => pw_graph_backend::MeterPolicy::OnDemand,
    }
}

pub(super) fn layout_key_counts(graph: &Graph) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for node in graph.nodes.values() {
        *counts.entry(node_layout_key(node)).or_default() += 1;
    }
    counts
}

pub(super) fn save_settings(state: &mut ServiceState, settings: UiSettings) -> Result<(), String> {
    state.config.language = settings.language;
    state.config.thumbnail_view = settings.thumbnail_view;
    state.config.minimap_visible = settings.minimap_visible;
    state.config.zoom = settings.zoom;
    state.config.ui_text_scale = settings.ui_text_scale;
    state.config.panel_text_scale = settings.panel_text_scale;
    state.config.node_text_scale = settings.node_text_scale;
    state.config.media_filter = settings.media_filter;
    state.config.graph_search = settings.graph_search;
    state.config.sort_type = settings.sort_type;
    state.config.sort_order = settings.sort_order;
    state.config.audio_meters = settings.audio_meters;
    state.config.repel_overlapping_nodes = settings.repel_overlapping_nodes;
    state.config.connect_through_nodes = settings.connect_through_nodes;
    state.config.connect_mode = settings.connect_mode;
    state.config.statusbar = settings.statusbar;
    state.config.toolbar = settings.toolbar;
    state.config.patchbay_toolbar = settings.patchbay_toolbar;
    state.config.patchbay_auto_pin = settings.patchbay_auto_pin;
    state.config.patchbay_auto_disconnect = settings.patchbay_auto_disconnect;
    state.config.patchbay_exclusive = settings.patchbay_exclusive;
    state.config.patchbay_activated = state.patchbay_activated;
    state.config.recording_save_mode = settings.recording_save_mode;
    state.config.recording_filename_template = settings.recording_filename_template;
    state.config.recording_format = settings.recording_format;
    state.config.recording_dir = settings
        .recording_dir
        .filter(|path| !path.trim().is_empty())
        .map(std::path::PathBuf::from);

    let _ = state
        .backend
        .driver_mut()
        .set_meter_policy(meter_policy(&state.config));
    let graph = state.backend.driver().graph();
    let key_counts = layout_key_counts(graph);
    state.config.node_positions = graph
        .nodes
        .values()
        .map(|node| (node.id.0.to_string(), node.position))
        .collect();
    state.config.node_positions_by_name = graph
        .nodes
        .values()
        .filter_map(|node| {
            let key = node_layout_key(node);
            (key_counts.get(&key) == Some(&1)).then_some((key, node.position))
        })
        .collect();
    if let Err(error) = state.save_config() {
        eprintln!("{error}");
    }
    Ok(())
}

pub(super) fn set_node_appearance(
    state: &mut ServiceState,
    node: &str,
    custom_name: &str,
    color: &str,
    collapsed: Option<bool>,
) -> Result<(), String> {
    let node_id = parse_node(node)?;

    let Some(graph_node) = state.backend.driver().graph().node(node_id) else {
        return Err(format!("unknown node {node}"));
    };
    let key = node_layout_key(graph_node);
    let color = if color.trim().is_empty() {
        None
    } else {
        let hex = color.trim().trim_start_matches('#');
        if hex.len() != 6 || !hex.chars().all(|character| character.is_ascii_hexdigit()) {
            return Err("invalid color; use #RRGGBB".to_owned());
        }
        let red = u8::from_str_radix(&hex[0..2], 16).map_err(|error| error.to_string())?;
        let green = u8::from_str_radix(&hex[2..4], 16).map_err(|error| error.to_string())?;
        let blue = u8::from_str_radix(&hex[4..6], 16).map_err(|error| error.to_string())?;
        Some([red, green, blue, 255])
    };
    let existing = state
        .config
        .node_view_by_name
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let appearance = NodeAppearance {
        collapsed: collapsed.unwrap_or(existing.collapsed),
        custom_name: (!custom_name.trim().is_empty()).then(|| custom_name.trim().to_owned()),
        color,
    };
    if appearance == NodeAppearance::default() {
        state.config.node_view_by_name.remove(&key);
    } else {
        state.config.node_view_by_name.insert(key, appearance);
    }
    if let Err(error) = state.save_config() {
        eprintln!("{error}");
    }
    Ok(())
}

pub(super) fn ui_settings(config: &AppConfig) -> UiSettings {
    UiSettings {
        language: config.language.clone(),
        thumbnail_view: config.thumbnail_view,
        minimap_visible: config.minimap_visible,
        zoom: config.zoom,
        ui_text_scale: config.ui_text_scale,
        panel_text_scale: config.panel_text_scale,
        node_text_scale: config.node_text_scale,
        media_filter: config.media_filter.clone(),
        graph_search: config.graph_search.clone(),
        sort_type: config.sort_type.clone(),
        sort_order: config.sort_order.clone(),
        audio_meters: config.audio_meters.clone(),
        repel_overlapping_nodes: config.repel_overlapping_nodes,
        connect_through_nodes: config.connect_through_nodes,
        connect_mode: config.connect_mode.clone(),
        statusbar: config.statusbar,
        toolbar: config.toolbar,
        patchbay_toolbar: config.patchbay_toolbar,
        patchbay_auto_pin: config.patchbay_auto_pin,
        patchbay_auto_disconnect: config.patchbay_auto_disconnect,
        patchbay_exclusive: config.patchbay_exclusive,
        recording_save_mode: config.recording_save_mode.clone(),
        recording_filename_template: config.recording_filename_template.clone(),
        recording_format: config.recording_format.clone(),
        recording_dir: config
            .recording_dir
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
    }
}
