#[cfg(feature = "desktop")]
mod desktop;
mod icons;
mod service;
mod socket;

use pw_graph_app_core::BackendOptions;
use service::ServiceState;
use std::net::TcpListener;

/// Start the desktop shell or standalone service with the process arguments.
pub fn run(desktop_default: bool) {
    #[cfg(feature = "desktop")]
    let mut desktop = desktop_default;
    let mut listen = "127.0.0.1:48124".to_owned();
    let mut native_media = false;
    let mut no_midi = false;
    let mut demo = false;
    let mut demo_nodes = 0usize;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            #[cfg(feature = "desktop")]
            "--desktop" => desktop = true,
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
                let program = if desktop_default {
                    "qpwgraph-rs"
                } else {
                    "qpwgraph-ui-service [--desktop]"
                };
                println!("Usage: {program} [--demo | --native-media] [--no-midi] [--demo-nodes 100] [--listen 127.0.0.1:48124]");
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }
    let options = BackendOptions {
        demo,
        demo_nodes,
        no_midi,
        native_media,
    };
    #[cfg(feature = "desktop")]
    if desktop {
        if let Err(error) = desktop::run(options) {
            eprintln!("desktop failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    let listener = match TcpListener::bind(&listen) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("failed to bind {listen}: {error}");
            std::process::exit(1);
        }
    };

    let (state, backend_name) = ServiceState::open(options);
    println!("qpwgraph-ui-service listening on ws://{listen} ({backend_name} backend)");

    let commands = socket::listen(listener, backend_name);
    service::run(state, commands);
}
