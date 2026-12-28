use super::*;
use qpw_midi::{Device, Direction as MidiDirection, Port as MidiPort};
use std::{cell::RefCell, io, rc::Rc};

#[derive(Default)]
struct State {
    snapshot: Snapshot,
    fail: bool,
    edits: usize,
}

#[derive(Clone, Default)]
struct VirtualMidi(Rc<RefCell<State>>);

impl VirtualMidi {
    fn new() -> Self {
        let mut snapshot = Snapshot::default();
        for id in 1..=4 {
            snapshot.devices.push(Device {
                id,
                name: "Controller".into(),
            });
            snapshot.ports.push(MidiPort {
                id: id + 10,
                device: id,
                name: "midi".into(),
                direction: if id < 3 {
                    MidiDirection::Source
                } else {
                    MidiDirection::Sink
                },
                connectable: true,
            });
        }
        Self(Rc::new(RefCell::new(State {
            snapshot,
            ..State::default()
        })))
    }

    fn edit(&self, op: impl FnOnce(&mut Vec<Route>)) -> io::Result<()> {
        let mut state = self.0.borrow_mut();
        state.edits += 1;
        if state.fail {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        op(&mut state.snapshot.routes);
        Ok(())
    }
}

impl Backend for VirtualMidi {
    fn snapshot(&mut self) -> io::Result<Snapshot> {
        Ok(self.0.borrow().snapshot.clone())
    }

    fn connect(&mut self, route: Route) -> io::Result<()> {
        self.edit(|routes| routes.push(route))
    }

    fn disconnect(&mut self, route: Route) -> io::Result<()> {
        self.edit(|routes| routes.retain(|r| *r != route))
    }
}

fn port(local: u64) -> PortId {
    PortId(encode_backend_id(PLATFORM.0, local))
}

#[test]
fn projects_native_ids_and_read_only_subscriptions() {
    let backend = VirtualMidi::new();
    {
        let view = &mut backend.0.borrow_mut().snapshot;
        view.ports[0].connectable = false;
        view.routes.push(Route {
            source: 11,
            sink: 13,
        });
    }
    let mut driver = MidiDriver::with_backend(backend.clone()).unwrap();
    let node = NodeId(encode_backend_id(PLATFORM.0, 1));
    assert_eq!(driver.graph().node(node).unwrap().node_type, PLATFORM.1);
    assert_eq!(driver.graph().port(port(11)).unwrap().port_type, PLATFORM.2);
    assert!(!driver.node_supports_routing(node));
    assert_eq!(
        driver.connection_support(port(11), port(14)),
        ConnectionSupport::Unsupported
    );
    let id = *driver.graph().links.keys().next().unwrap();
    assert!(!driver.is_link_mutable(id));
    assert!(driver.disconnect(id).is_err());
    assert!(driver.connect(port(11), port(14)).is_err());
    assert_eq!(backend.0.borrow().edits, 0);
    assert_eq!(driver.graph().links.len(), 1);
}

#[test]
fn failed_native_edits_are_retryable_and_do_not_diverge() {
    let backend = VirtualMidi::new();
    let mut driver = MidiDriver::with_backend(backend.clone()).unwrap();
    backend.0.borrow_mut().fail = true;
    assert!(driver.connect(port(11), port(13)).is_err());
    assert!(driver.graph().links.is_empty());
    backend.0.borrow_mut().fail = false;
    let link = driver.connect(port(11), port(13)).unwrap();
    backend.0.borrow_mut().fail = true;
    assert!(driver.disconnect(link.id).is_err());
    assert_eq!(driver.graph().link(link.id), Some(&link));
    backend.0.borrow_mut().fail = false;
    assert_eq!(driver.disconnect(link.id).unwrap(), link);
    assert!(driver.graph().links.is_empty());
    assert_eq!(backend.0.borrow().edits, 4);
}

#[test]
fn rejects_foreign_reversed_and_duplicate_pairs_before_native_calls() {
    let backend = VirtualMidi::new();
    let mut driver = MidiDriver::with_backend(backend.clone()).unwrap();
    let foreign = PortId(encode_backend_id(BackendNamespace::NativeMedia, 11));
    for source in [foreign, port(13), port(99)] {
        assert_eq!(
            driver.connection_support(source, port(14)),
            ConnectionSupport::Unsupported
        );
        assert!(driver.connect(source, port(14)).is_err());
    }
    assert_eq!(
        driver.connection_support(port(11), port(14)),
        ConnectionSupport::Route
    );
    driver.connect(port(11), port(14)).unwrap();
    assert!(matches!(
        driver.connect(port(11), port(14)),
        Err(BackendError::Graph(GraphError::DuplicateConnection(..)))
    ));
    assert_eq!(backend.0.borrow().edits, 1);
}

#[test]
fn reorder_and_unplug_preserve_positions_and_unaffected_links() {
    let backend = VirtualMidi::new();
    let mut driver = MidiDriver::with_backend(backend.clone()).unwrap();
    let node = NodeId(graph_id(1).unwrap());
    driver.set_node_position(node, [20.0, 40.0]).unwrap();
    let a = driver.connect(port(11), port(13)).unwrap();
    let b = driver.connect(port(11), port(14)).unwrap();
    let c = driver.connect(port(12), port(14)).unwrap();
    {
        let view = &mut backend.0.borrow_mut().snapshot;
        view.devices.reverse();
        view.ports.reverse();
        view.routes.reverse();
    }
    driver.refresh().unwrap();
    for link in [&a, &b, &c] {
        assert_eq!(driver.graph().link(link.id), Some(link));
    }
    {
        let view = &mut backend.0.borrow_mut().snapshot;
        view.devices.retain(|d| d.id != 4);
        view.ports.retain(|p| p.device != 4);
        view.routes.retain(|r| r.sink != 14);
    }
    driver.refresh().unwrap();
    assert_eq!(driver.graph().node(node).unwrap().position, [20.0, 40.0]);
    assert_eq!(driver.graph().links.len(), 1);
    assert_eq!(driver.graph().link(a.id), Some(&a));
}

#[test]
fn invalid_refresh_preserves_last_good_graph() {
    let backend = VirtualMidi::new();
    let mut driver = MidiDriver::with_backend(backend.clone()).unwrap();
    let old = driver.graph().clone();
    backend.0.borrow_mut().snapshot.devices.clear();
    assert!(driver.refresh().is_err());
    assert_eq!(driver.graph(), &old);
    assert!(graph_id(LOCAL_ID_MASK + 1).is_err());
}

#[cfg(windows)]
#[test]
fn saved_key_resolves_identically_named_windows_inputs() {
    let driver = MidiDriver::with_backend(VirtualMidi::new()).unwrap();
    for id in [port(11), port(12)] {
        let key = driver.graph().port_key(id).unwrap();
        assert_eq!(driver.graph().resolve_port_key(&key), Some(id));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn duplex_sink_and_source_keep_distinct_linux_ids() {
    let backend = VirtualMidi::new();
    let sink = (1_u64 << 32) | 11;
    backend.0.borrow_mut().snapshot.ports.push(MidiPort {
        id: sink,
        device: 1,
        name: "midi".into(),
        direction: MidiDirection::Sink,
        connectable: true,
    });
    let mut driver = MidiDriver::with_backend(backend).unwrap();
    let link = driver.connect(port(12), port(sink)).unwrap();
    assert_eq!(route(link.output_port, link.input_port).sink, sink);
    assert_eq!(
        driver.graph().port(port(11)).unwrap().direction,
        Direction::Source
    );
}
