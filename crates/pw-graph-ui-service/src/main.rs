use pw_graph_app_core::CompositeDriver;
use pw_graph_backend::{DemoDriver, GraphDriver};
use pw_graph_core::{LinkId, NodeId, PortId};
use pw_graph_ui_protocol::{
    UiAudioState, UiCapabilities, UiLink, UiNode, UiPort, UiRequest, UiSnapshot,
    UI_PROTOCOL_VERSION,
};
use serde_json::json;
use std::io::ErrorKind;
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tungstenite::{Message, WebSocket};

type SharedState = Arc<Mutex<ServiceBackend>>;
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
    let (backend, backend_name) = ServiceBackend::open(demo);
    println!("qpwgraph-ui-service listening on ws://{listen} ({backend_name} backend)");

    let state = Arc::new(Mutex::new(backend));
    let peers: Peers = Arc::new(Mutex::new(Vec::new()));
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
                    let driver = state.lock().unwrap();
                    snapshot(&driver)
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
            state
                .lock()
                .unwrap()
                .connect(output, input)
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        UiRequest::Disconnect { link, .. } => {
            let link = parse_link(&link)?;
            state
                .lock()
                .unwrap()
                .disconnect(link)
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        UiRequest::MoveNode { node, x, y, .. } => {
            let node = parse_node(&node)?;
            state
                .lock()
                .unwrap()
                .set_node_position(node, [x, y])
                .map_err(|error| error.to_string())
        }
        UiRequest::SetVolume { node, value, .. } => {
            let node = parse_node(&node)?;
            state
                .lock()
                .unwrap()
                .set_node_volume(node, value)
                .map_err(|error| error.to_string())
        }
        UiRequest::SetMuted { node, muted, .. } => {
            let node = parse_node(&node)?;
            state
                .lock()
                .unwrap()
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
    let snapshot = {
        let driver = state.lock().unwrap();
        snapshot(&driver)
    };
    let text = json!({
        "type": "event",
        "event": "snapshot",
        "snapshot": snapshot,
    })
    .to_string();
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

    #[test]
    fn snapshot_serializes_ids_as_strings() {
        let driver = ServiceBackend::Demo(Box::new(DemoDriver::demo()));
        let snapshot = snapshot(&driver);
        let json = serde_json::to_value(&snapshot).unwrap();
        assert!(json["nodes"][0]["id"].is_string());
        assert!(json["nodes"][0]["ports"][0]["id"].is_string());
    }

    #[test]
    fn demo_connect_disconnect_round_trip() {
        let state = Arc::new(Mutex::new(ServiceBackend::Demo(Box::new(
            DemoDriver::demo(),
        ))));
        process_request(
            UiRequest::Connect {
                id: 1,
                output_port: "1".into(),
                input_port: "3".into(),
            },
            &state,
        )
        .unwrap();
        assert_eq!(state.lock().unwrap().graph().links.len(), 1);
        let link = state.lock().unwrap().graph().links.keys().next().unwrap().0;
        process_request(
            UiRequest::Disconnect {
                id: 2,
                link: link.to_string(),
            },
            &state,
        )
        .unwrap();
        assert!(state.lock().unwrap().graph().links.is_empty());
    }
}
