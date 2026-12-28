use super::*;
use pw_graph_core::{encode_backend_id, BackendNamespace};
use qpw_midi::{Backend, Device, Direction, Port, Route, Snapshot};
use std::io;

// A second scan fails to model an unrelated hotplug during a route edit.
struct OneScan(Option<Snapshot>);

impl Backend for OneScan {
    fn snapshot(&mut self) -> io::Result<Snapshot> {
        self.0
            .take()
            .ok_or_else(|| io::ErrorKind::Interrupted.into())
    }
    fn connect(&mut self, route: Route) -> io::Result<()> {
        assert_eq!(
            route,
            Route {
                source: 10,
                sink: 20
            }
        );
        Ok(())
    }
    fn disconnect(&mut self, route: Route) -> io::Result<()> {
        assert_eq!(
            route,
            Route {
                source: 10,
                sink: 20
            }
        );
        Ok(())
    }
}

#[test]
fn midi_edits_commit_without_rescanning_the_system() {
    let mut snapshot = Snapshot::default();
    for (id, direction) in [(1, Direction::Source), (2, Direction::Sink)] {
        snapshot.devices.push(Device {
            id,
            name: format!("virtual-{id}"),
        });
        snapshot.ports.push(Port {
            id: 10 * id,
            device: id,
            name: "midi".into(),
            direction,
            connectable: true,
        });
    }
    let midi = MidiDriver::with_backend(OneScan(Some(snapshot))).unwrap();
    let mut driver = CompositeDriver {
        midi: Some(Box::new(midi)),
        ..Default::default()
    };
    driver.rebuild_merged_graph().unwrap();
    let namespace = if cfg!(windows) {
        BackendNamespace::WindowsMidi
    } else {
        BackendNamespace::AlsaMidi
    };
    let source = PortId(encode_backend_id(namespace, 10));
    let sink = PortId(encode_backend_id(namespace, 20));
    let link = driver.connect(source, sink).unwrap();
    assert_eq!(driver.graph().link(link.id), Some(&link));
    assert!(driver.is_link_mutable(link.id));
    assert!(driver.refresh().is_err());
    assert_eq!(driver.graph().link(link.id), Some(&link));
    assert_eq!(driver.disconnect(link.id).unwrap(), link);
    assert!(driver.graph().links.is_empty());
}
