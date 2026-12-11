mod icons;

use icons::icon_data_url_with_parent;
use pw_graph_app_core::CompositeDriver;
use pw_graph_backend::{DemoDriver, GraphDriver};
use pw_graph_config::{config_path, AppConfig};
use pw_graph_core::{Graph, LinkId, NodeId, PortId};
use pw_graph_patchbay::{Patchbay, PatchbayReconciler};
use pw_graph_ui_protocol::{
    UiAudioState, UiCapabilities, UiLink, UiNode, UiPort, UiRequest, UiSnapshot,
    UI_PROTOCOL_VERSION,
};
use serde_json::json;
use std::io::ErrorKind;
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

type SharedState = Arc<Mutex<ServiceState>>;
type Peers = Arc<Mutex<Vec<Sender<String>>>>;

enum ServiceBackend {
    Demo(Box<DemoDriver>),
    Live(CompositeDriver),
}

impl ServiceBackend {
    fn open(demo: bool) -> (Self, String) {
        if demo {
            let mut driver = DemoDriver::demo();
            let _ = driver.refresh();
            return (Self::Demo(Box::new(driver)), "demo".to_owned());
        }
        let (mut driver, availability) = CompositeDriver::open(false);
        let _ = driver.refresh();
        let mut names = Vec::new();
        if availability.pipewire {
            names.push("pipewire");
        }
        if availability.alsa {
            names.push("alsa");
        }
        if availability.windows_audio {
            names.push("windows-audio");
        }
        if availability.windows_midi {
            names.push("windows-midi");
        }
        let name = if names.is_empty() {
            "unavailable".to_owned()
        } else {
            names.join("+")
        };
        (Self::Live(driver), name)
    }

    fn backend_name(&self) -> &str {
        match self {
            Self::Demo(_) => "demo",
            Self::Live(_) => "live",
        }
    }

    fn graph(&self) -> &pw_graph_core::Graph {
        match self {
            Self::Demo(driver) => driver.graph(),
            Self::Live(driver) => driver.graph(),
        }
    }

    fn capabilities(&self) -> pw_graph_backend::BackendCapabilities {
        match self {
            Self::Demo(driver) => driver.capabilities(),
            Self::Live(driver) => driver.capabilities(),
        }
    }

    fn connect(
        &mut self,
        output: PortId,
        input: PortId,
    ) -> pw_graph_backend::BackendResult<pw_graph_core::Link> {
        match self {
            Self::Demo(driver) => driver.connect(output, input),
            Self::Live(driver) => driver.connect(output, input),
        }
    }

    fn disconnect(&mut self, link: LinkId) -> pw_graph_backend::BackendResult<pw_graph_core::Link> {
        match self {
            Self::Demo(driver) => driver.disconnect(link),
            Self::Live(driver) => driver.disconnect(link),
        }
    }

    fn is_link_mutable(&self, link: LinkId) -> bool {
        match self {
            Self::Demo(driver) => driver.is_link_mutable(link),
            Self::Live(driver) => driver.is_link_mutable(link),
        }
    }

    fn set_node_position(
        &mut self,
        node: NodeId,
        position: [f32; 2],
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.set_node_position(node, position),
            Self::Live(driver) => driver.set_node_position(node, position),
        }
    }

    fn set_node_volume(
        &mut self,
        node: NodeId,
        volume: f32,
    ) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.set_node_volume(node, volume),
            Self::Live(driver) => driver.set_node_volume(node, volume),
        }
    }

    fn set_node_mute(&mut self, node: NodeId, muted: bool) -> pw_graph_backend::BackendResult<()> {
        match self {
            Self::Demo(driver) => driver.set_node_mute(node, muted),
            Self::Live(driver) => driver.set_node_mute(node, muted),
        }
    }

    fn node_audio_state(
        &self,
        node: NodeId,
    ) -> pw_graph_backend::BackendResult<pw_graph_backend::NodeAudioState> {
        match self {
            Self::Demo(driver) => driver.node_audio_state(node),
            Self::Live(driver) => driver.node_audio_state(node),
        }
    }

    fn refresh_if_needed(&mut self) -> pw_graph_backend::BackendResult<Vec<pw_graph_core::Node>> {
        match self {
            Self::Demo(driver) => driver.refresh_if_needed(),
            Self::Live(driver) => driver.refresh_if_needed(),
        }
    }

    fn as_driver_mut(&mut self) -> &mut dyn GraphDriver {
        match self {
            Self::Demo(driver) => driver.as_mut(),
            Self::Live(driver) => driver,
        }
    }
}

struct ServiceState {
    backend: ServiceBackend,
    patchbay: Patchbay,
    patchbay_path: Option<std::path::PathBuf>,
    reconciler: PatchbayReconciler,
    graph_generation: u64,
    last_snapshot_fingerprint: Option<u64>,
}

impl ServiceState {
    fn open(demo: bool) -> (Self, String) {
        let (backend, backend_name) = ServiceBackend::open(demo);
        let (patchbay, patchbay_path) = if demo {
            (Patchbay::new("demo"), None)
        } else {
            let (patchbay, path) = load_patchbay();
            (patchbay, Some(path))
        };
        let mut reconciler = PatchbayReconciler::new();
        reconciler.schedule_now(Instant::now());
        (
            Self {
                backend,
                patchbay,
                patchbay_path,
                reconciler,
                graph_generation: 0,
                last_snapshot_fingerprint: None,
            },
            backend_name,
        )
    }

    fn save_patchbay(&self) {
        let Some(path) = &self.patchbay_path else {
            return;
        };
        if let Err(error) = self.patchbay.save_to(path) {
            eprintln!("could not save patchbay {}: {error}", path.display());
        }
    }
}

fn load_patchbay() -> (Patchbay, std::path::PathBuf) {
    let config_file = config_path("qpwgraph-rs");
    let config = AppConfig::load_from(&config_file).unwrap_or_default();
    let default_file = config_file.with_file_name("default.qpwgraph");
    let path = config
        .patchbay_profiles
        .get(&config.active_patchbay_profile)
        .cloned()
        .or_else(|| config.patchbay_path.clone())
        .unwrap_or(default_file);
    let patchbay = match Patchbay::load_from(&path) {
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
    (patchbay, path)
}

fn topology_fingerprint(graph: &Graph) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (id, node) in &graph.nodes {
        id.0.hash(&mut hasher);
        node.name.hash(&mut hasher);
        node.serial.hash(&mut hasher);
        node.icon_name.hash(&mut hasher);
    }
    for (id, port) in &graph.ports {
        id.0.hash(&mut hasher);
        port.node_id.0.hash(&mut hasher);
        port.name.hash(&mut hasher);
        port.channel.hash(&mut hasher);
    }
    for (id, link) in &graph.links {
        id.0.hash(&mut hasher);
        link.output_port.0.hash(&mut hasher);
        link.input_port.0.hash(&mut hasher);
    }
    hasher.finish()
}

fn snapshot_fingerprint(driver: &ServiceBackend) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    topology_fingerprint(driver.graph()).hash(&mut hasher);
    for node in driver.graph().nodes.values() {
        node.position[0].to_bits().hash(&mut hasher);
        node.position[1].to_bits().hash(&mut hasher);
        node.identity.application_name.hash(&mut hasher);
        node.identity.process_binary.hash(&mut hasher);
        node.identity.process_id.hash(&mut hasher);
        if let Ok(audio) = driver.node_audio_state(node.id) {
            audio.volume.map(f32::to_bits).hash(&mut hasher);
            audio.muted.hash(&mut hasher);
            audio.volume_readable.hash(&mut hasher);
            audio.volume_writable.hash(&mut hasher);
            audio.mute_readable.hash(&mut hasher);
            audio.mute_writable.hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn main() {
    let mut listen = "127.0.0.1:48124".to_owned();
    let mut demo = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo" => demo = true,
            "--listen" => {
                let Some(value) = args.next() else {
                    eprintln!("--listen requires host:port");
                    std::process::exit(2);
                };
                listen = value;
            }
            "--help" | "-h" => {
                println!("Usage: qpwgraph-ui-service --demo [--listen 127.0.0.1:48124]");
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }
    let listener = match TcpListener::bind(&listen) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("failed to bind {listen}: {error}");
            std::process::exit(1);
        }
    };
    let (service_state, backend_name) = ServiceState::open(demo);
    println!("qpwgraph-ui-service listening on ws://{listen} ({backend_name} backend)");

    let state = Arc::new(Mutex::new(service_state));
    let peers: Peers = Arc::new(Mutex::new(Vec::new()));
    {
        let state = Arc::clone(&state);
        let peers = Arc::clone(&peers);
        std::thread::spawn(move || reconcile_loop(state, peers));
    }
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let state = Arc::clone(&state);
                let peers = Arc::clone(&peers);
                let backend_label = backend_name.clone();
                std::thread::spawn(move || handle_client(stream, state, peers, backend_label));
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => eprintln!("accept failed: {error}"),
        }
    }
}

fn reconcile_loop(state: SharedState, peers: Peers) {
    loop {
        std::thread::sleep(Duration::from_millis(75));
        let changed_text = {
            let mut state = state.lock().unwrap();
            let now = Instant::now();
            let before = topology_fingerprint(state.backend.graph());
            if let Err(error) = state.backend.refresh_if_needed() {
                eprintln!("backend refresh failed: {error}");
            }
            let after_refresh = topology_fingerprint(state.backend.graph());
            if before != after_refresh {
                state.graph_generation = state.graph_generation.wrapping_add(1);
                state.reconciler.mark_dirty(now);
            }

            let reconcile_result = {
                let service_state = &mut *state;
                let patchbay = &service_state.patchbay;
                let backend = &mut service_state.backend;
                let reconciler = &mut service_state.reconciler;
                let graph_generation = service_state.graph_generation;
                reconciler.reconcile_if_due(
                    patchbay,
                    backend.as_driver_mut(),
                    false,
                    false,
                    now,
                    graph_generation,
                )
            };
            match reconcile_result {
                Ok(Some(report)) => {
                    for warning in &report.warnings {
                        eprintln!("patchbay reconcile warning: {warning}");
                    }
                }
                Ok(None) => {}
                Err(error) => eprintln!("patchbay reconcile failed: {error}"),
            }

            let fingerprint = snapshot_fingerprint(&state.backend);
            if state.last_snapshot_fingerprint != Some(fingerprint) {
                state.last_snapshot_fingerprint = Some(fingerprint);
                Some(
                    json!({
                        "type": "event",
                        "event": "snapshot",
                        "snapshot": snapshot(&state.backend),
                    })
                    .to_string(),
                )
            } else {
                None
            }
        };
        if let Some(text) = changed_text {
            broadcast_text(text, &peers);
        }
    }
}

fn handle_client(stream: TcpStream, state: SharedState, peers: Peers, backend_name: String) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(20)));
    let socket = match tungstenite::accept(stream) {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("websocket handshake failed: {error}");
            return;
        }
    };
    let mut socket = socket;
    let (outgoing, incoming) = channel();
    peers.lock().unwrap().push(outgoing);

    let hello = json!({
        "type": "hello",
        "protocolVersion": UI_PROTOCOL_VERSION,
        "backend": backend_name,
    })
    .to_string();
    if !send(&mut socket, hello) {
        return;
    }

    loop {
        let message = match socket.read() {
            Ok(message) => Some(message),
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                None
            }
            Err(tungstenite::Error::ConnectionClosed) | Err(tungstenite::Error::AlreadyClosed) => {
                break;
            }
            Err(error) => {
                eprintln!("websocket read failed: {error}");
                break;
            }
        };
        if !drain_outgoing(&mut socket, &incoming) {
            break;
        }
        let Some(message) = message else {
            continue;
        };
        let Message::Text(text) = message else {
            continue;
        };
        let request = match serde_json::from_str::<UiRequest>(&text) {
            Ok(request) => request,
            Err(error) => {
                send(
                    &mut socket,
                    json!({
                        "type": "response",
                        "id": 0,
                        "ok": false,
                        "error": format!("invalid request: {error}"),
                    })
                    .to_string(),
                );
                continue;
            }
        };
        let request_id = request.id();
        let result = process_request(request, &state);
        match result {
            Ok(()) => {
                let response_snapshot = {
                    let state = state.lock().unwrap();
                    snapshot(&state.backend)
                };
                send(
                    &mut socket,
                    json!({
                        "type": "response",
                        "id": request_id,
                        "ok": true,
                        "snapshot": response_snapshot,
                    })
                    .to_string(),
                );
                broadcast_snapshot(&state, &peers);
            }
            Err(error) => {
                send(
                    &mut socket,
                    json!({
                        "type": "response",
                        "id": request_id,
                        "ok": false,
                        "error": error,
                    })
                    .to_string(),
                );
            }
        }
    }
}

fn process_request(request: UiRequest, state: &SharedState) -> Result<(), String> {
    match request {
        UiRequest::GetSnapshot { .. } => Ok(()),
        UiRequest::Connect {
            output_port,
            input_port,
            ..
        } => {
            let output = parse_port(&output_port)?;
            let input = parse_port(&input_port)?;
            let mut state = state.lock().unwrap();
            match state.backend.connect(output, input) {
                Ok(_) => {
                    let service_state = &mut *state;
                    let patchbay = &mut service_state.patchbay;
                    let backend = &service_state.backend;
                    patchbay.add_graph_connection(backend.graph(), output, input, false);
                    state.save_patchbay();
                    state.reconciler.schedule_now(Instant::now());
                    Ok(())
                }
                Err(error) => Err(error.to_string()),
            }
        }
        UiRequest::Disconnect { link, .. } => {
            let link = parse_link(&link)?;
            let mut state = state.lock().unwrap();
            let stable_pair = state.backend.graph().link(link).and_then(|existing| {
                state
                    .backend
                    .graph()
                    .port_key(existing.output_port)
                    .zip(state.backend.graph().port_key(existing.input_port))
            });
            state
                .backend
                .disconnect(link)
                .map(|_| {
                    if let Some((output, input)) = stable_pair {
                        state.patchbay.remove_stable_connection(&output, &input);
                        state.save_patchbay();
                    }
                })
                .map_err(|error| error.to_string())
        }
        UiRequest::MoveNode { node, x, y, .. } => {
            let node = parse_node(&node)?;
            state
                .lock()
                .unwrap()
                .backend
                .set_node_position(node, [x, y])
                .map_err(|error| error.to_string())
        }
        UiRequest::SetVolume { node, value, .. } => {
            let node = parse_node(&node)?;
            state
                .lock()
                .unwrap()
                .backend
                .set_node_volume(node, value)
                .map_err(|error| error.to_string())
        }
        UiRequest::SetMuted { node, muted, .. } => {
            let node = parse_node(&node)?;
            state
                .lock()
                .unwrap()
                .backend
                .set_node_mute(node, muted)
                .map_err(|error| error.to_string())
        }
    }
}

fn parse_node(value: &str) -> Result<NodeId, String> {
    value
        .parse::<u64>()
        .map(NodeId)
        .map_err(|_| format!("invalid node id: {value}"))
}

fn parse_port(value: &str) -> Result<PortId, String> {
    value
        .parse::<u64>()
        .map(PortId)
        .map_err(|_| format!("invalid port id: {value}"))
}

fn parse_link(value: &str) -> Result<LinkId, String> {
    value
        .parse::<u64>()
        .map(LinkId)
        .map_err(|_| format!("invalid link id: {value}"))
}

fn send(socket: &mut WebSocket<TcpStream>, text: String) -> bool {
    match socket.send(Message::text(text)) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("websocket write failed: {error}");
            false
        }
    }
}

fn drain_outgoing(socket: &mut WebSocket<TcpStream>, incoming: &Receiver<String>) -> bool {
    loop {
        match incoming.try_recv() {
            Ok(text) => {
                if !send(socket, text) {
                    return false;
                }
            }
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => return false,
        }
    }
}

fn broadcast_snapshot(state: &SharedState, peers: &Peers) {
    let text = {
        let mut state = state.lock().unwrap();
        let current_snapshot = snapshot(&state.backend);
        state.last_snapshot_fingerprint = Some(snapshot_fingerprint(&state.backend));
        json!({
            "type": "event",
            "event": "snapshot",
            "snapshot": current_snapshot,
        })
        .to_string()
    };
    broadcast_text(text, peers);
}

fn broadcast_text(text: String, peers: &Peers) {
    let mut disconnected = Vec::new();
    for (index, peer) in peers.lock().unwrap().iter().enumerate() {
        if peer.send(text.clone()).is_err() {
            disconnected.push(index);
        }
    }
    if !disconnected.is_empty() {
        let mut peers = peers.lock().unwrap();
        for index in disconnected.into_iter().rev() {
            peers.remove(index);
        }
    }
}

fn snapshot(driver: &ServiceBackend) -> UiSnapshot {
    let capabilities = driver.capabilities();
    let graph = driver.graph();
    let nodes = graph
        .nodes
        .values()
        .map(|node| {
            let audio = driver
                .node_audio_state(node.id)
                .map(|state| UiAudioState {
                    volume: state.volume,
                    muted: state.muted,
                    volume_readable: state.volume_readable,
                    volume_writable: state.volume_writable,
                    mute_readable: state.mute_readable,
                    mute_writable: state.mute_writable,
                })
                .unwrap_or(UiAudioState {
                    volume: None,
                    muted: None,
                    volume_readable: false,
                    volume_writable: false,
                    mute_readable: false,
                    mute_writable: false,
                });
            let ports = node
                .ports
                .iter()
                .filter_map(|id| graph.port(*id))
                .map(|port| UiPort {
                    id: port.id.0.to_string(),
                    node_id: port.node_id.0.to_string(),
                    name: port.name.clone(),
                    channel: port.channel.clone(),
                    direction: format!("{:?}", port.direction),
                    port_type: format!("{:?}", port.port_type),
                    color: port.port_type.color_hex().to_owned(),
                })
                .collect();
            UiNode {
                id: node.id.0.to_string(),
                name: node.name.clone(),
                node_type: format!("{:?}", node.node_type),
                x: node.position[0],
                y: node.position[1],
                icon_name: node.icon_name.clone(),
                icon_data_url: icon_data_url_with_parent(
                    node.icon_name.as_deref(),
                    node.identity.process_id,
                ),
                application_name: node.identity.application_name.clone(),
                process_binary: node.identity.process_binary.clone(),
                process_id: node.identity.process_id,
                audio,
                ports,
            }
        })
        .collect();
    let links = graph
        .links
        .values()
        .map(|link| UiLink {
            id: link.id.0.to_string(),
            output_port: link.output_port.0.to_string(),
            input_port: link.input_port.0.to_string(),
            mutable: driver.is_link_mutable(link.id),
        })
        .collect();
    UiSnapshot {
        protocol_version: UI_PROTOCOL_VERSION,
        backend: driver.backend_name().to_owned(),
        capabilities: UiCapabilities {
            topology: capabilities.topology,
            connect: capabilities.connect,
            disconnect: capabilities.disconnect,
            volume: capabilities.volume,
            mute: capabilities.mute,
            meters: capabilities.meters,
            effects: capabilities.effects,
            relay: capabilities.relay,
            recorders: capabilities.recorders,
            video: capabilities.video,
        },
        nodes,
        links,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn test_state() -> SharedState {
        static NEXT_TEST_FILE: AtomicU64 = AtomicU64::new(0);
        let backend = ServiceBackend::Demo(Box::new(DemoDriver::demo()));
        let patchbay_path = std::env::temp_dir().join(format!(
            "qpwgraph-ui-service-test-{}-{}.json",
            std::process::id(),
            NEXT_TEST_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        Arc::new(Mutex::new(ServiceState {
            backend,
            patchbay: Patchbay::new("test"),
            patchbay_path: Some(patchbay_path),
            reconciler: PatchbayReconciler::new(),
            graph_generation: 0,
            last_snapshot_fingerprint: None,
        }))
    }

    #[test]
    fn demo_service_does_not_write_the_live_patchbay_file() {
        let (state, _) = ServiceState::open(true);
        assert!(state.patchbay_path.is_none());
    }

    #[test]
    fn snapshot_serializes_ids_as_strings() {
        let driver = ServiceBackend::Demo(Box::new(DemoDriver::demo()));
        let snapshot = snapshot(&driver);
        let json = serde_json::to_value(&snapshot).unwrap();
        assert!(json["nodes"][0]["id"].is_string());
        assert!(json["nodes"][0]["ports"][0]["id"].is_string());
    }

    #[test]
    fn snapshot_embeds_a_resolved_icon_data_url() {
        let directory =
            std::env::temp_dir().join(format!("qpwgraph-node-icon-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let icon_path = directory.join("node.png");
        std::fs::write(&icon_path, [1_u8, 2, 3]).unwrap();
        let mut graph = DemoDriver::demo().into_graph();
        let node = graph.nodes.get_mut(&NodeId(1)).unwrap();
        node.icon_name = Some(icon_path.to_string_lossy().into_owned());
        let mut driver = DemoDriver::demo();
        driver.replace_graph(graph);
        let snapshot = snapshot(&ServiceBackend::Demo(Box::new(driver)));
        let icon_data_url = snapshot.nodes[0].icon_data_url.as_deref().unwrap();
        assert!(icon_data_url.starts_with("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn demo_connect_disconnect_round_trip() {
        let state = test_state();
        process_request(
            UiRequest::Connect {
                id: 1,
                output_port: "1".into(),
                input_port: "3".into(),
            },
            &state,
        )
        .unwrap();
        assert_eq!(state.lock().unwrap().backend.graph().links.len(), 1);
        assert_eq!(state.lock().unwrap().patchbay.connections.len(), 1);
        let link = state
            .lock()
            .unwrap()
            .backend
            .graph()
            .links
            .keys()
            .next()
            .unwrap()
            .0;
        process_request(
            UiRequest::Disconnect {
                id: 2,
                link: link.to_string(),
            },
            &state,
        )
        .unwrap();
        assert!(state.lock().unwrap().backend.graph().links.is_empty());
        assert!(state.lock().unwrap().patchbay.connections.is_empty());
    }

    #[test]
    fn reconciler_recreates_a_saved_link_when_the_node_returns() {
        let state = test_state();
        process_request(
            UiRequest::Connect {
                id: 1,
                output_port: "5".into(),
                input_port: "6".into(),
            },
            &state,
        )
        .unwrap();
        assert_eq!(state.lock().unwrap().patchbay.connections.len(), 1);

        let mut disappeared = DemoDriver::demo().into_graph();
        disappeared.nodes.remove(&NodeId(4));
        disappeared.ports.remove(&PortId(6));
        {
            let mut state = state.lock().unwrap();
            let ServiceBackend::Demo(driver) = &mut state.backend else {
                panic!("test uses the demo backend");
            };
            driver.replace_graph(disappeared);
        }

        let reappeared = DemoDriver::demo().into_graph();
        {
            let mut state = state.lock().unwrap();
            let ServiceBackend::Demo(driver) = &mut state.backend else {
                panic!("test uses the demo backend");
            };
            driver.replace_graph(reappeared);
        }
        assert!(state.lock().unwrap().backend.graph().links.is_empty());

        {
            let mut state = state.lock().unwrap();
            let service_state = &mut *state;
            let report = service_state
                .reconciler
                .reconcile_if_due(
                    &service_state.patchbay,
                    service_state.backend.as_driver_mut(),
                    false,
                    false,
                    Instant::now(),
                    1,
                )
                .unwrap()
                .expect("scheduled reconcile runs immediately");
            assert_eq!(report.connected, 1);
        }
        assert_eq!(state.lock().unwrap().backend.graph().links.len(), 1);
    }
}
