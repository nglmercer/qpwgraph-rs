//! The desktop holds one audio backend and an optional MIDI driver.
//! Routing and refresh use the same set of active drivers.
use super::*;

mod effects;
#[cfg(target_os = "windows")]
mod platform;
mod recorder;
pub(crate) mod refresh;
#[cfg(feature = "relay")]
mod relay;
mod routing;
mod video;

pub use routing::route_for_ports;

use refresh::RefreshSchedule;

/// A session or direct media graph alongside the platform MIDI graph.
#[derive(Default)]
pub struct CompositeDriver {
    media: Option<Box<dyn pw_graph_backend::video::MediaGraphDriver>>,
    #[cfg(all(target_os = "linux", feature = "pipewire"))]
    pipewire: Option<PipewireDriver>,
    #[cfg(all(target_os = "linux", feature = "alsa"))]
    alsa: Option<AlsaMidiDriver>,
    #[cfg(target_os = "windows")]
    windows_audio: Option<WindowsAudioDriver>,
    #[cfg(target_os = "windows")]
    windows_midi: Option<WindowsMidiDriver>,
    graph: Graph,
    refresh_schedule: RefreshSchedule,
}

impl CompositeDriver {
    /// Direct device I/O replaces the session backend for this run. MIDI
    /// remains independent. Never silently change modes after an open error.
    pub(super) fn open(no_midi: bool, direct: bool) -> (Self, BackendAvailability) {
        let _ = no_midi;
        let mut composite = Self::default();
        let mut availability = BackendAvailability::default();

        if direct {
            match pw_graph_backend::open_native_media() {
                Ok(media) => {
                    composite.media = Some(media);
                    availability.native_media = true;
                }
                Err(error) => availability.failures.push(error.to_string()),
            }
        }
        #[cfg(all(target_os = "linux", feature = "pipewire"))]
        if !direct {
            match PipewireDriver::new() {
                Ok(driver) => {
                    composite.pipewire = Some(driver);
                    availability.pipewire = true;
                }
                Err(error) => availability.failures.push(error.to_string()),
            }
        }

        #[cfg(all(target_os = "linux", feature = "alsa"))]
        if !no_midi {
            match AlsaMidiDriver::new() {
                Ok(driver) => {
                    composite.alsa = Some(driver);
                    availability.alsa = true;
                }
                Err(error) => availability.failures.push(error.to_string()),
            }
        }

        #[cfg(target_os = "windows")]
        if !direct {
            match WindowsAudioDriver::new() {
                Ok(driver) => {
                    composite.windows_audio = Some(driver);
                    availability.windows_audio = true;
                }
                Err(error) => availability.failures.push(error.to_string()),
            }
        }

        #[cfg(target_os = "windows")]
        if !no_midi {
            match WindowsMidiDriver::new() {
                Ok(driver) => {
                    composite.windows_midi = Some(driver);
                    availability.windows_midi = true;
                }
                Err(error) => availability.failures.push(error.to_string()),
            }
        }

        (composite, availability)
    }

    fn unsupported(message: impl Into<String>) -> BackendError {
        BackendError::Unsupported(message.into())
    }

    pub(super) fn name(&self) -> String {
        let names: Vec<_> = BACKENDS
            .into_iter()
            .filter(|&kind| self.child(kind).is_some())
            .map(|kind| match kind {
                BackendKind::PipeWire => "pipewire",
                BackendKind::AlsaMidi => "alsa",
                BackendKind::WindowsAudio => "windows-audio",
                BackendKind::WindowsMidi => "windows-midi",
                BackendKind::NativeMedia => "qpw-media",
                BackendKind::Demo => "demo",
            })
            .collect();
        if names.is_empty() {
            "unavailable".into()
        } else {
            names.join("+")
        }
    }

    pub fn has_alsa(&self) -> bool {
        self.child(BackendKind::AlsaMidi).is_some()
    }

    fn child(&self, kind: BackendKind) -> Option<&dyn GraphDriver> {
        match kind {
            BackendKind::NativeMedia => self.media.as_deref().map(|d| d as _),
            #[cfg(all(target_os = "linux", feature = "pipewire"))]
            BackendKind::PipeWire => self.pipewire.as_ref().map(|d| d as _),
            #[cfg(all(target_os = "linux", feature = "alsa"))]
            BackendKind::AlsaMidi => self.alsa.as_ref().map(|d| d as _),
            #[cfg(target_os = "windows")]
            BackendKind::WindowsAudio => self.windows_audio.as_ref().map(|d| d as _),
            #[cfg(target_os = "windows")]
            BackendKind::WindowsMidi => self.windows_midi.as_ref().map(|d| d as _),
            _ => None,
        }
    }

    fn child_mut(&mut self, kind: BackendKind) -> Option<&mut dyn GraphDriver> {
        match kind {
            BackendKind::NativeMedia => self.media.as_mut().map(|d| d.as_mut() as _),
            #[cfg(all(target_os = "linux", feature = "pipewire"))]
            BackendKind::PipeWire => self.pipewire.as_mut().map(|d| d as _),
            #[cfg(all(target_os = "linux", feature = "alsa"))]
            BackendKind::AlsaMidi => self.alsa.as_mut().map(|d| d as _),
            #[cfg(target_os = "windows")]
            BackendKind::WindowsAudio => self.windows_audio.as_mut().map(|d| d as _),
            #[cfg(target_os = "windows")]
            BackendKind::WindowsMidi => self.windows_midi.as_mut().map(|d| d as _),
            _ => None,
        }
    }

    fn require_child(&mut self, kind: BackendKind) -> BackendResult<&mut dyn GraphDriver> {
        self.child_mut(kind)
            .ok_or_else(|| Self::unsupported(format!("{} backend is unavailable", kind.as_str())))
    }

    fn children(&self) -> impl Iterator<Item = &dyn GraphDriver> {
        BACKENDS.into_iter().filter_map(|kind| self.child(kind))
    }

    // Each OS exposes a single session host. It owns effects, recorder
    // identities, portal operations and relay. MIDI never owns those objects.
    fn session(&self) -> Option<&dyn ApplicationDriver> {
        #[cfg(all(target_os = "linux", feature = "pipewire"))]
        if let Some(driver) = &self.pipewire {
            return Some(driver);
        }
        #[cfg(target_os = "windows")]
        if let Some(driver) = &self.windows_audio {
            return Some(driver);
        }
        None
    }

    fn session_mut(&mut self) -> Option<&mut dyn ApplicationDriver> {
        #[cfg(all(target_os = "linux", feature = "pipewire"))]
        if let Some(driver) = &mut self.pipewire {
            return Some(driver);
        }
        #[cfg(target_os = "windows")]
        if let Some(driver) = &mut self.windows_audio {
            return Some(driver);
        }
        None
    }

    fn require_session(&mut self) -> BackendResult<&mut dyn ApplicationDriver> {
        self.session_mut()
            .ok_or_else(|| Self::unsupported("this operation requires an audio session backend"))
    }

    fn audio_mut(&mut self) -> Option<&mut dyn GraphDriver> {
        if self.media.is_some() {
            return self.child_mut(BackendKind::NativeMedia);
        }
        self.session_mut()
            .map(|driver| driver as &mut dyn GraphDriver)
    }

    fn rebuild_after_native_mutation(&mut self) {
        // A committed device operation cannot be undone by projection failure.
        if let Err(error) = self.rebuild_merged_graph() {
            eprintln!("could not rebuild composite graph: {error}");
        }
    }

    fn mutate_session<T>(
        &mut self,
        change: impl FnOnce(&mut dyn ApplicationDriver) -> BackendResult<T>,
    ) -> BackendResult<T> {
        let value = change(self.require_session()?)?;
        self.rebuild_after_native_mutation();
        Ok(value)
    }
}

const BACKENDS: [BackendKind; 5] = [
    BackendKind::NativeMedia,
    BackendKind::PipeWire,
    BackendKind::AlsaMidi,
    BackendKind::WindowsAudio,
    BackendKind::WindowsMidi,
];
