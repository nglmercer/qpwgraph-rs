//! Windows application routing and diagnostics.
use super::*;

impl CompositeDriver {
    /// Restore persisted Windows application-route rules against the live
    /// Core Audio snapshot. The backend returns explicit plans; it never
    /// silently guesses a PID or mutates an unrelated process.
    pub fn reconcile_windows_application_routes(
        &mut self,
        routes: Vec<pw_graph_config::WindowsApplicationRoute>,
    ) -> BackendResult<Vec<pw_graph_backend::ApplicationRoutePlan>> {
        self.windows_audio
            .as_mut()
            .ok_or_else(|| Self::unsupported("Windows audio backend is unavailable"))?
            .reconcile_application_routes(routes)
    }

    pub fn windows_application_route_rules(
        &self,
    ) -> Option<Vec<pw_graph_config::WindowsApplicationRoute>> {
        self.windows_audio
            .as_ref()
            .map(WindowsAudioDriver::application_route_rules)
    }

    /// Return the Windows-only audio diagnostics report without exposing the
    /// native driver object to the UI layer.  The report is text-only and
    /// bounded by the backend, so callers can safely place it on a clipboard
    /// or attach it to a support ticket.
    pub fn windows_audio_report(&self) -> String {
        self.windows_audio
            .as_ref()
            .map(WindowsAudioDriver::windows_audio_report)
            .unwrap_or_else(|| "qpwgraph Windows audio backend unavailable\n".into())
    }

    /// Pass the persisted opt-in switch to the single automatic-routing
    /// boundary. The backend performs only its explicit build-matched
    /// activation check here; route calls remain behind the reconciler's
    /// identity and isolation gates.
    pub fn configure_windows_app_routing(&mut self, enabled: bool) {
        if let Some(driver) = self.windows_audio.as_mut() {
            driver.set_experimental_app_routing(enabled);
        }
    }
}
