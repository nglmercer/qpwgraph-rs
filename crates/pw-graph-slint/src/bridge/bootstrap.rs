//! Opening the application state: configuration, localization, the backend
//! driver, and the patchbay and node layout restored onto it.
//!
//! Everything here has to exist before there is a window to show it in,
//! which is why it does not sit in the constructor with the window wiring.

use super::*;
use pw_graph_patchbay::PatchbayReconciler;
use std::collections::BTreeSet;

/// The opened application state, plus the meter policy the window shows.
pub(super) fn bootstrap_application(args: &Args) -> (Rc<RefCell<Application>>, MeterPolicy) {
    let config_file = config_path("qpwgraph-rs");
    // `config` is only mutated on Windows (application routes); keep the
    // binding mutable everywhere to avoid cfg-divergent code.
    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let mut config = AppConfig::load_from(&config_file).unwrap_or_default();
    let language = args
        .language
        .clone()
        .unwrap_or_else(|| config.language.clone());
    let i18n = I18n::from_language(&language);
    let meter_policy = MeterPolicy::parse(&config.audio_meters);
    let (mut source, mut status) = ApplicationDriver::new(args, meter_policy, &i18n);
    let recording_root = config
        .recording_dir
        .clone()
        .unwrap_or_else(|| pw_graph_config::config_dir("qpwgraph-rs").join("recordings"));
    let recovered_recordings = pw_graph_backend::router::scan_pending_recordings(
        pw_graph_backend::router::pending_recording_dir(recording_root),
    )
    .unwrap_or_default();
    if !recovered_recordings.is_empty() {
        status.push_str(" · ");
        status.push_str(&i18n.format(
            "status.recorder_recovered",
            &[("count", recovered_recordings.len().to_string())],
        ));
    }
    // A deferred decision stays deferred: auto-open only for pending files
    // the user has not dismissed yet. Dismissed files are still listed when
    // the dialog opens, so nothing becomes unreachable.
    let unseen_recovery = super::recorders::prune_dismissed_recovery(
        &recovered_recordings,
        &mut config.recovery_dismissed,
    );
    #[cfg(target_os = "windows")]
    source.configure_windows_app_routing(config.windows.experimental_app_routing);
    restore_node_positions(source.driver_mut(), &config);
    let patchbay_file = selected_patchbay_path(&config);
    let patchbay_activated = config.patchbay_activated;
    let mut patchbay = Patchbay::load_from(&patchbay_file)
        .unwrap_or_else(|_| Patchbay::new(patchbay_file.display().to_string()));
    // Merger patterns must be in place before the first activation and the
    // effect-route restore: both resolve rules, and doing either one without
    // the merger list would leave generalized nodes disconnected until some
    // unrelated change triggered another pass.
    patchbay.set_merger_patterns(config.merger_node_patterns.clone());
    restore_standalone_effects(&mut source, &config, &mut status, &i18n);
    if config.patchbay_activated {
        match patchbay.activate(
            source.driver_mut(),
            config.patchbay_exclusive,
            config.patchbay_auto_disconnect,
        ) {
            Ok(report) if report.failed.is_empty() => {}
            Ok(report) => status.push_str(&format!(
                " · {}",
                i18n.format(
                    "status.activation_failed",
                    &[("error", report.failed.join("; "))],
                )
            )),
            Err(error) => status.push_str(&format!(
                " · {}",
                i18n.format("status.activation_failed", &[("error", error.to_string())])
            )),
        }
    }
    restore_inserted_effects(&mut source, &config, &mut status, &i18n);
    if !config.patchbay_activated {
        restore_effect_connections(&mut source, &patchbay, &mut status, &i18n);
    }
    if let Err(error) = source.driver_mut().refresh() {
        status = format!(
            "{status} · {}",
            i18n.format("status.refresh_failed", &[("error", error.to_string())])
        );
    }
    #[cfg(target_os = "windows")]
    if !config.windows_application_routes.is_empty() {
        if let Err(error) =
            source.reconcile_windows_application_routes(config.windows_application_routes.clone())
        {
            status = format!(
                "{status} · {}",
                i18n.format("status.refresh_failed", &[("error", error)])
            );
        } else if let Some(routes) = source.windows_application_route_rules() {
            config.windows_application_routes = routes;
        }
    }
    let view = UiGraphState::from_config(&config);
    let app = Rc::new(RefCell::new(Application {
        source,
        commands: pw_graph_command::CommandStack::new(),
        patchbay,
        patchbay_reconciler: PatchbayReconciler::new(),
        patchbay_graph_generation: 0,
        manually_suppressed_patchbay: Vec::new(),
        patchbay_file,
        config: config.clone(),
        config_file,
        config_saved_snapshot: config,
        config_dirty_since: None,
        i18n,
        view,
        snapshot: GraphSnapshot::default(),
        status,
        toast_message: String::new(),
        toast_until: None,
        toast_error: false,
        pending_connection_pin: None,
        effect_draft_id: None,
        effect_selection_id: None,
        effect_media_tab: EffectMediaTab::Audio,
        effect_draft_enabled: true,
        effect_draft_parameters: BTreeMap::new(),
        effect_sequence: Default::default(),
        pending_effect_tickets: BTreeMap::new(),
        effect_debug_name: String::new(),
        effect_debug_health: String::new(),
        effect_debug_report: String::new(),
        patchbay_debug_report: String::new(),
        node_debug_name: String::new(),
        node_debug_report: String::new(),
        recorders: BTreeMap::new(),
        pending_recorder_stops: BTreeSet::new(),
        recovery_dialog_visible: unseen_recovery,
        recovered_recordings,
        debug: args.debug,
        last_refresh: Instant::now(),
        last_full_sync: Instant::now(),
        config_layout_fingerprint: 0,
        meters: BTreeMap::new(),
        meter_error: None,
        video: super::video::VideoUiState::default(),
        #[cfg(feature = "relay")]
        relay_levels: BTreeMap::new(),
        #[cfg(feature = "relay")]
        relay_connecting: None,
        #[cfg(feature = "relay")]
        relay_discovery_active: false,
        #[cfg(feature = "relay")]
        relay_usb_present: false,
        #[cfg(feature = "relay")]
        relay_usb_last_poll: None,
        #[cfg(feature = "relay")]
        relay_usb_auto_attempted: false,
        #[cfg(feature = "relay")]
        relay_trusted_auto_attempt_at: None,
        #[cfg(feature = "relay")]
        relay_trusted_candidate_failures: Default::default(),
        #[cfg(feature = "relay")]
        relay_trusted_refused: BTreeSet::new(),
        #[cfg(feature = "relay")]
        relay_pending_enrollment: None,
        #[cfg(feature = "relay")]
        relay_reconnect_pending: None,
        #[cfg(feature = "relay")]
        relay_direction_switch: None,
        #[cfg(feature = "relay")]
        relay_direction_ui_sync: None,
        #[cfg(feature = "relay")]
        relay_route_preferences_applied: false,
    }));

    if patchbay_activated {
        app.borrow_mut()
            .patchbay_reconciler
            .schedule_now(Instant::now());
    }
    (app, meter_policy)
}
