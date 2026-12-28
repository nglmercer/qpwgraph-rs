//! Graph driver contracts and implementations for direct devices, desktop
//! sessions, MIDI and deterministic tests.

// Fixed-width byte parsing intentionally uses `chunks_exact` for clarity.
#![allow(clippy::chunks_exact_to_as_chunks)]

mod api;
mod demo;
#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(all(
    feature = "native-media",
    target_pointer_width = "64",
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "windows")
))]
pub mod native;
#[cfg(all(target_os = "linux", feature = "pipewire"))]
mod pipewire;
/// PCM routing, processing, metering and recording.
pub mod router;
/// Video contracts: filters, screen capture, previews.
pub mod video;

pub use api::*;
pub use demo::DemoDriver;

#[cfg(all(target_os = "linux", feature = "pipewire"))]
pub use pipewire::PipewireDriver;

#[cfg(any(windows, all(target_os = "linux", feature = "alsa")))]
mod midi;
#[cfg(target_os = "windows")]
mod windows;
/// WASAPI endpoints that drive the relay engine on Windows.
#[cfg(all(target_os = "windows", feature = "relay"))]
mod windows_relay;

#[cfg(any(windows, all(target_os = "linux", feature = "alsa")))]
pub use midi::MidiDriver;
#[cfg(windows)]
pub use midi::MidiDriver as WindowsMidiDriver;
#[cfg(target_os = "windows")]
pub use windows::{
    classify_driver_owned_endpoint, classify_virtual_endpoint, AppRoutePolicy,
    AppRoutePolicySupport, ApplicationRouteActivation, ApplicationRouteCandidate,
    ApplicationRouteEnvironment, ApplicationRoutePlan, ApplicationRouteReconciler,
    ApplicationRouteState, AudioFlow, AudioPolicyDiagnostics, AudioRole, AutomaticAppRouteLease,
    ProcessAudioCapabilities, ProcessCaptureConsumer, ProcessCaptureKey, ProcessCaptureManager,
    ProcessCaptureReadiness, ProcessCaptureRequest, ProcessCaptureState, ProcessCaptureStatus,
    ProcessIdentity, ProcessLoopbackCapability, ProcessLoopbackMode, ProcessLoopbackSource,
    ProcessMeterReading, ProcessMeterTarget, QpwVirtualEndpointIdentity, QpwVirtualEndpointRole,
    UnsupportedAppRoutePolicy, VerifiedAudioPolicyAbi, VerifiedAudioPolicyConfig,
    VirtualAudioDriverHealth, WindowsAudioDriver, WindowsEndpointSelector,
    AUDIO_POLICY_CONFIG_FACTORY_IID_WIN10, AUDIO_POLICY_CONFIG_FACTORY_IID_WIN11,
    VERIFIED_AUDIO_POLICY_ABIS,
};
#[cfg(all(target_os = "windows", feature = "relay"))]
pub use windows_relay::RelayEndpoints;

// The native driver and its focused submodules use these graph types in their
// internal implementation. Keep the imports at the façade boundary so those
// modules do not need to depend on the public API module's implementation
// details.
#[allow(unused_imports)]
pub(crate) use pw_graph_core::{
    decode_backend_local_id, decode_backend_namespace, encode_backend_id, BackendNamespace,
    Direction, Graph, GraphError, Link, LinkId, Node, NodeId, NodeType, Port, PortId, PortKey,
    PortType,
};

use std::collections::BTreeSet;

/// Used by patchbay activation to avoid reconnecting identical links.
pub fn existing_connections(driver: &dyn GraphDriver) -> BTreeSet<(PortId, PortId)> {
    driver
        .graph()
        .links
        .values()
        .map(|link| (link.output_port, link.input_port))
        .collect()
}

/// Create an idle direct driver. Opening a physical stream requires a link.
pub fn open_native_media() -> BackendResult<Box<dyn video::MediaGraphDriver>> {
    #[cfg(all(
        feature = "native-media",
        target_pointer_width = "64",
        any(target_arch = "x86_64", target_arch = "aarch64"),
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        Ok(Box::new(native::MediaDriver::default()))
    }
    #[cfg(not(all(
        feature = "native-media",
        target_pointer_width = "64",
        any(target_arch = "x86_64", target_arch = "aarch64"),
        any(target_os = "linux", target_os = "windows")
    )))]
    {
        Err(BackendError::unsupported(
            "qpw-media direct I/O is unavailable in this build",
        ))
    }
}

#[cfg(test)]
mod tests;
