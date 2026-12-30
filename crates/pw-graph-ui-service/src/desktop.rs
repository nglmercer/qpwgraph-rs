use crate::{service, socket::ServiceCommand, BackendOptions, ServiceState};
use include_dir::{include_dir, Dir};
use remakelive_host::{
    rpc,
    webview::{
        http,
        native::{DesktopWindow, ViewConfig, WebView},
    },
    HostBuilder,
};
use std::{borrow::Cow, cell::OnceCell, rc::Rc, sync::mpsc};

static DIST: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../apps/desktop/dist");

fn asset(request: http::Request<Vec<u8>>) -> http::Response<Cow<'static, [u8]>> {
    let path = request.uri().path().trim_start_matches('/');
    let Some(file) = DIST.get_file(path) else {
        return http::Response::builder()
            .status(404)
            .body(Cow::Borrowed(&[][..]))
            .unwrap();
    };
    let mime = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    };
    http::Response::builder().header("Content-Type", mime)
        .header("Content-Security-Policy", "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; frame-src 'none'; object-src 'none'")
        .body(Cow::Borrowed(file.contents())).unwrap()
}

pub fn run(options: BackendOptions) -> Result<(), Box<dyn std::error::Error>> {
    let window = DesktopWindow::new("QPWGraph", 1280, 800)?;
    let (commands, incoming) = mpsc::channel();
    let (reply, messages) = mpsc::channel();
    commands.send(ServiceCommand::Subscribe(reply.clone()))?;
    let worker = std::thread::spawn(move || {
        let (state, _) = ServiceState::open(options);
        service::run(state, incoming);
    });
    let host = HostBuilder::new((commands, reply))
        .command("graph", |state, params| async move {
            let request = serde_json::from_value(params).map_err(|e| e.to_string())?;
            state
                .0
                .send(ServiceCommand::Request {
                    request,
                    reply: state.1.clone(),
                })
                .map_err(|_| "graph service stopped".to_string())?;
            Ok(serde_json::Value::Null)
        })
        .build();
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    let view = Rc::new(OnceCell::<WebView>::new());
    let weak = Rc::downgrade(&view);
    let url = if cfg!(windows) {
        "http://remake-qpwgraph.app/index.html"
    } else {
        "remake-qpwgraph://app/index.html"
    };
    let config = ViewConfig::new(url)
        .allow_navigation(move |origin| origin == url)
        .on_message(
            move |origin| origin == url,
            move |request| {
                let body = request.body();
                if body != "poll" {
                    let result = runtime.block_on(rpc::handle(&host, body.as_bytes()));
                    if result.get("error").is_some() {
                        eprintln!("graph IPC failed: {result}");
                    }
                    return;
                }
                let batch: Vec<_> = messages.try_iter().take(64).collect();
                if let Some(cell) = weak.upgrade() {
                    if let Some(webview) = cell.get() {
                        let script = format!(
                            "window.receiveGraph({})",
                            serde_json::to_string(&batch).unwrap()
                        );
                        let _ = webview.evaluate_script(&script);
                    }
                }
            },
        )
        .protocol("remake-qpwgraph", asset)?;
    view.set(WebView::new(&window, config)?)
        .ok()
        .expect("first view");
    window.run();
    drop(view);
    worker.join().map_err(|_| "graph worker panicked")?;
    Ok(())
}
