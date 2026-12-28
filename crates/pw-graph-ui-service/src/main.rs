mod icons;
mod service;
mod socket;

use pw_graph_app_core::BackendOptions;
use service::ServiceState;
use std::net::TcpListener;

fn main() {
    let mut listen = "127.0.0.1:48124".to_owned();
    let mut native_media = false;
    let mut no_midi = false;
    let mut demo = false;
    let mut demo_nodes = 0usize;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo" => demo = true,
            "--native-media" => native_media = true,
            "--no-midi" => no_midi = true,
            "--listen" => {
                let Some(value) = args.next() else {
                    eprintln!("--listen requires host:port");
                    std::process::exit(2);
                };
                listen = value;
            }
            "--demo-nodes" => {
                let Some(value) = args.next() else {
                    eprintln!("--demo-nodes requires a node count");
                    std::process::exit(2);
                };
                demo_nodes = value.parse().unwrap_or_else(|_| {
                    eprintln!("--demo-nodes requires a number");
                    std::process::exit(2);
                });
            }
            "--help" | "-h" => {
                println!("Usage: qpwgraph-ui-service [--demo | --native-media] [--no-midi] [--demo-nodes 100] [--listen 127.0.0.1:48124]");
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

    let (state, backend_name) = ServiceState::open(BackendOptions {
        demo,
        demo_nodes,
        no_midi,
        native_media,
    });
    println!("qpwgraph-ui-service listening on ws://{listen} ({backend_name} backend)");

    let commands = socket::listen(listener, backend_name);
    service::run(state, commands);
}
