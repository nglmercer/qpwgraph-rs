//! Shared backend selection for the GUI and the WebSocket service.
//! Direct audio/video discovery waits for refresh. Live MIDI discovery is
//! independent and runs on open unless disabled. Demo never opens devices.

use super::{BackendAvailability, CompositeDriver};
use pw_graph_backend::{video::VideoDriver, DemoDriver, GraphDriver, RecorderDriver};

#[cfg(feature = "relay")]
pub trait ApplicationDriver:
    GraphDriver + RecorderDriver + VideoDriver + pw_graph_backend::RelayDriver
{
}
#[cfg(feature = "relay")]
impl<T> ApplicationDriver for T where
    T: GraphDriver + RecorderDriver + VideoDriver + pw_graph_backend::RelayDriver
{
}

#[cfg(not(feature = "relay"))]
pub trait ApplicationDriver: GraphDriver + RecorderDriver + VideoDriver {}
#[cfg(not(feature = "relay"))]
impl<T> ApplicationDriver for T where T: GraphDriver + RecorderDriver + VideoDriver {}

#[derive(Clone, Copy, Debug, Default)]
pub struct BackendOptions {
    pub demo: bool,
    pub demo_nodes: usize,
    pub no_midi: bool,
    pub native_media: bool,
}

pub enum DesktopBackend {
    Demo(Box<DemoDriver>),
    Live(Box<CompositeDriver>),
}

impl DesktopBackend {
    pub fn open(options: BackendOptions) -> (Self, BackendAvailability) {
        // Demo wins even when another mode is specified on the command line.
        if options.demo {
            let demo = if options.demo_nodes == 0 {
                DemoDriver::demo()
            } else {
                DemoDriver::demo_with_node_count(options.demo_nodes)
            };
            return (Self::Demo(Box::new(demo)), BackendAvailability::default());
        }
        let (driver, availability) = CompositeDriver::open(options.no_midi, options.native_media);
        (Self::Live(Box::new(driver)), availability)
    }

    pub fn driver(&self) -> &dyn ApplicationDriver {
        match self {
            Self::Demo(driver) => driver.as_ref(),
            Self::Live(driver) => driver.as_ref(),
        }
    }

    pub fn driver_mut(&mut self) -> &mut dyn ApplicationDriver {
        match self {
            Self::Demo(driver) => driver.as_mut(),
            Self::Live(driver) => driver.as_mut(),
        }
    }

    pub fn is_demo(&self) -> bool {
        matches!(self, Self::Demo(_))
    }

    /// Stable protocol label used in snapshots.
    pub fn backend_name(&self) -> &'static str {
        if self.is_demo() {
            "demo"
        } else {
            "live"
        }
    }

    /// Human-readable list of the drivers that actually opened.
    pub fn name(&self) -> String {
        let Self::Live(driver) = self else {
            return "demo".into();
        };
        driver.name()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_graph_core::{PortId, PortType};

    #[test]
    fn demo_wins_over_direct_and_preserves_mutations_through_the_shared_driver() {
        let (mut backend, state) = DesktopBackend::open(BackendOptions {
            demo: true,
            native_media: true,
            ..Default::default()
        });
        assert_eq!(state, BackendAvailability::default());
        assert_eq!(backend.name(), "demo");
        let link = backend.driver_mut().connect(PortId(1), PortId(3)).unwrap();
        assert_eq!(backend.driver().graph().link(link.id), Some(&link));
        backend.driver_mut().disconnect(link.id).unwrap();
        assert!(backend.driver().graph().links.is_empty());
    }

    #[test]
    fn both_frontends_can_select_an_idle_direct_backend() {
        let (backend, state) = DesktopBackend::open(BackendOptions {
            no_midi: true,
            native_media: true,
            ..Default::default()
        });
        assert_eq!(backend.backend_name(), "live");
        assert!(backend.driver().graph().nodes.is_empty());
        assert!(!state.windows_audio && !state.pipewire);
        assert!(!state.alsa && !state.windows_midi);
        if cfg!(all(
            target_pointer_width = "64",
            any(target_arch = "aarch64", target_arch = "x86_64"),
            any(target_os = "windows", target_os = "linux")
        )) {
            assert_eq!(backend.name(), "qpw-media");
            assert!(backend.driver().is_port_type(PortType::Video));
        } else {
            assert!(!state.failures.is_empty());
        }
    }
}
