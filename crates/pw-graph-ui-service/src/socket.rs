//! Socket workers own the network I/O and send only owned messages to the service.

use pw_graph_ui_protocol::{ErrorCode, ServerMessage, UiRequest};
use std::io::ErrorKind;
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::Duration;
use tungstenite::{Message, WebSocket};

pub(crate) fn encode(message: ServerMessage<'_>) -> String {
    serde_json::to_string(&message).expect("server messages contain JSON-compatible fields")
}

fn decode_request(text: &str) -> Result<UiRequest, String> {
    serde_json::from_str(text).map_err(|error| {
        // Recover the correlation ID even if the command or its payload is invalid.
        let id = serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|value| value["id"].as_u64())
            .unwrap_or_default();
        encode(ServerMessage::failure(
            id,
            ErrorCode::InvalidRequest,
            &format!("invalid request: {error}"),
        ))
    })
}

pub(crate) enum ServiceCommand {
    Subscribe(Sender<String>),
    Request {
        request: UiRequest,
        reply: Sender<String>,
    },
}

pub(crate) fn listen(listener: TcpListener, backend_name: String) -> Receiver<ServiceCommand> {
    let (commands, incoming) = channel();
    std::thread::spawn(move || accept_clients(listener, commands, backend_name));

    incoming
}

fn accept_clients(listener: TcpListener, commands: Sender<ServiceCommand>, backend_name: String) {
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let commands = commands.clone();
                let backend_label = backend_name.clone();
                std::thread::spawn(move || handle_client(stream, commands, backend_label));
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => eprintln!("accept failed: {error}"),
        }
    }
}

fn handle_client(stream: TcpStream, commands: Sender<ServiceCommand>, backend_name: String) {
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
    if commands.send(ServiceCommand::Subscribe(outgoing)).is_err() {
        return;
    }

    let hello = encode(ServerMessage::hello(&backend_name));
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
        let request = match decode_request(&text) {
            Ok(request) => request,
            Err(error) => {
                if !send(&mut socket, error) {
                    break;
                }
                continue;
            }
        };
        // One outstanding request per connection bounds its contribution to
        // the queue. Only this worker ever reads or writes its WebSocket.
        let (reply, response) = channel();
        if commands
            .send(ServiceCommand::Request { request, reply })
            .is_err()
        {
            break;
        }
        let Ok(text) = response.recv() else {
            break;
        };
        if !send(&mut socket, text) {
            break;
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_request_preserves_any_recoverable_id() {
        for (text, id) in [(r#"{"id":42,"type":"moveNode"}"#, 42), ("{", 0)] {
            let reply = decode_request(text).unwrap_err();
            let message: serde_json::Value = serde_json::from_str(&reply).unwrap();
            assert_eq!(message["id"], id);
            assert_eq!(message["ok"], false);
            assert_eq!(message["error"]["requestId"], id);
            assert_eq!(message["error"]["code"], "invalid_request");
        }
    }
}
