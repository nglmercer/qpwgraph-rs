//! Generate identical reports on demand in the desktop and service.
use pw_graph_backend::GraphDriver;
use pw_graph_core::{decode_backend_local_id, decode_backend_namespace, NodeId};
use std::fmt::Write;

pub fn node_report(driver: &dyn GraphDriver, node_id: NodeId) -> Result<String, String> {
    let graph = driver.graph();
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
    if let Some(media) = driver.media_diagnostics() {
        for port in &node.ports {
            let Some(missing) = media.ports.get(port) else {
                continue;
            };
            let t = media.timing;
            let _ = writeln!(report, "\nNative audio");
            let _ = writeln!(report, "port={} dropped_or_silent_frames={missing}", port.0);
            let _ = writeln!(
                report,
                "router_blocks={} skipped={} overruns={} restarted_ports={}",
                t.blocks, t.skipped, t.overruns, media.restarted
            );
            let _ = writeln!(
                report,
                "block_us={} processing_us={} peak_processing_us={} budget_percent={:.1}",
                media.block_period.as_micros(),
                t.processing.as_micros(),
                t.max_processing.as_micros(),
                t.utilization * 100.0
            );
            let _ = writeln!(
                report,
                "wake_delay_us={} max_wake_delay_us={}",
                t.late_by.as_micros(),
                t.max_late_by.as_micros()
            );
            if let Some(cpu) = media.thread_cpu {
                let _ = writeln!(report, "router_thread_cpu_us={}", cpu.as_micros());
            }
        }
    }
    Ok(report)
}
