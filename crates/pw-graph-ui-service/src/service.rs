//! The thread that opens the backend also owns it throughout the service lifetime.

use pw_graph_app_core::{BackendOptions, DesktopBackend};
use pw_graph_backend::RecorderId;
use pw_graph_config::{config_path, AppConfig, RelayMode as ConfigRelayMode};
use pw_graph_core::NodeId;
use pw_graph_patchbay::{Patchbay, PatchbayReconciler};
use pw_graph_ui_protocol::UiRelayEnrollment;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

mod diagnostics;
mod patchbay;
mod relay;
mod requests;
mod runtime;
mod settings;
mod snapshot;
#[cfg(test)]
mod tests;
mod video;

pub(crate) use runtime::run;

#[derive(Clone, Debug)]
struct RelayConnectionAttemptState {
    target: String,
    session: u64,
    peer_id: Option<String>,
    trusted: bool,
}

#[derive(Clone, Debug)]
struct RelaySessionPeerState {
    peer_id: String,
    peer_name: String,
    peer_addr: String,
}

#[derive(Clone, Debug)]
struct RelayReconnectPendingState {
    peer_id: String,
    peer_name: String,
    peer_addr: String,
    next_retry: Instant,
}

#[derive(Clone, Debug)]
struct RelayDirectionSwitchState {
    from: ConfigRelayMode,
    target: ConfigRelayMode,
    generation: u64,
    sessions: BTreeSet<u64>,
    resolved_sessions: BTreeSet<u64>,
    resolved: bool,
    peer_id: Option<String>,
    peer_name: Option<String>,
    peer_addr: Option<String>,
    started_at: Instant,
}

#[derive(Default)]
struct RelayState {
    discovery_active: bool,
    pending_enrollment: Option<UiRelayEnrollment>,
    levels: BTreeMap<u64, f32>,
    session_peers: BTreeMap<u64, RelaySessionPeerState>,
    connecting: Option<RelayConnectionAttemptState>,
    reconnect_pending: Option<RelayReconnectPendingState>,
    direction_switch: Option<RelayDirectionSwitchState>,
    manual_disconnects: BTreeSet<u64>,
    trusted_candidate_failures: BTreeMap<(String, String), (u32, Instant)>,
    trusted_refused: BTreeSet<(String, String)>,
    trusted_auto_attempt_at: Option<Instant>,
    usb_last_poll: Option<Instant>,
    usb_present: bool,
    usb_auto_attempted: bool,
    last_status_debug: String,
}

pub(crate) struct ServiceState {
    backend: DesktopBackend,
    patchbay: Patchbay,
    patchbay_path: Option<std::path::PathBuf>,
    reconciler: PatchbayReconciler,
    patchbay_activated: bool,
    graph_generation: u64,
    last_snapshot_fingerprint: Option<u64>,
    recorder_ids: BTreeSet<RecorderId>,
    effect_sequence: u64,
    config: AppConfig,
    config_path: Option<std::path::PathBuf>,
    meter_cache: BTreeMap<NodeId, pw_graph_backend::AudioMeter>,
    last_meter_fingerprint: u64,
    last_meter_broadcast: Instant,
    relay: RelayState,
}

impl ServiceState {
    pub(crate) fn open(options: BackendOptions) -> (Self, String) {
        let (mut backend, _) = DesktopBackend::open(options);
        let _ = backend.driver_mut().refresh();
        let backend_name = backend.name();
        let (config, config_file, patchbay, patchbay_path) = if backend.is_demo() {
            (AppConfig::default(), None, Patchbay::new("demo"), None)
        } else {
            let path = config_path("qpwgraph-rs");
            let config = AppConfig::load_from(&path).unwrap_or_default();
            let (patchbay, patchbay_path) = patchbay::load_patchbay(&config, &path);
            (config, Some(path), patchbay, Some(patchbay_path))
        };
        let _ = backend
            .driver_mut()
            .set_meter_policy(settings::meter_policy(&config));
        let mut reconciler = PatchbayReconciler::new();
        reconciler.schedule_now(Instant::now());
        let mut service = Self {
            backend,
            patchbay,
            patchbay_path,
            reconciler,
            patchbay_activated: config.patchbay_activated,
            graph_generation: 0,
            last_snapshot_fingerprint: None,
            recorder_ids: BTreeSet::new(),
            effect_sequence: 0,
            config,
            config_path: config_file,
            meter_cache: BTreeMap::new(),
            last_meter_fingerprint: 0,
            last_meter_broadcast: Instant::now(),
            relay: RelayState::default(),
        };
        if service.backend.driver().relay_available() {
            if let Err(error) = relay::apply_relay_preferences(&mut service) {
                eprintln!("could not apply relay route preferences: {error}");
            }
        }
        (service, backend_name)
    }

    fn recovered_recordings(
        &self,
    ) -> Result<Vec<pw_graph_backend::router::RecoveredRecording>, String> {
        let recording_root = self
            .config
            .recording_dir
            .clone()
            .unwrap_or_else(|| pw_graph_config::config_dir("qpwgraph-rs").join("recordings"));
        pw_graph_backend::router::scan_pending_recordings(
            pw_graph_backend::router::pending_recording_dir(recording_root),
        )
        .map_err(|error| error.to_string())
    }

    fn save_config(&self) -> Result<(), String> {
        let Some(path) = &self.config_path else {
            return Ok(());
        };
        self.config
            .save_to(path)
            .map_err(|error| format!("could not save config {}: {error}", path.display()))
    }

    fn save_patchbay(&self) {
        let Some(path) = &self.patchbay_path else {
            return;
        };
        if let Err(error) = self.patchbay.save_to(path) {
            eprintln!("could not save patchbay {}: {error}", path.display());
        }
    }
}
