//! Live WASAPI integration tests.
use crate::*;

/// Opt-in: opens real WASAPI endpoints on the default playback device and
/// binds a TCP control port, so it is not part of a default run.
///
/// `relay_start_host` only returns once both endpoints have reported that
/// WASAPI accepted them, so a successful call proves the loopback capture
/// client and the render client both opened -- which is the part that
/// cannot be checked without real hardware.
#[cfg(feature = "relay")]
#[test]
fn windows_relay_hosts_through_wasapi_endpoints() {
    if std::env::var_os("PW_GRAPH_TEST_RELAY").is_none() {
        return;
    }
    let Ok(mut driver) = WindowsAudioDriver::new() else {
        return;
    };
    driver.refresh().expect("registry snapshot should succeed");
    assert!(driver.relay_available());
    assert!(!driver.relay_devices_active());

    let port = driver
        .relay_start_host(RelayHostRequest {
            device_id: "backend-test-id".into(),
            trusted_peers: Vec::new(),
            trust_new_peers: true,
            device_name: "qpwgraph-rs-test".into(),
            pin: "123456".into(),
            port: 0,
            codec: RelayCodecKind::Opus,
            frame_ms: 10,
            transport: Default::default(),
            mode: RelayMode::Receiver,
            mode_generation: 0,
        })
        .expect("relay host should start");
    assert!(port > 0, "an ephemeral control port should be bound");
    assert!(driver.relay_devices_active());

    let status = driver.relay_status();
    assert!(status.host_active);
    assert_eq!(status.host_port, Some(port));

    // Give the endpoint threads a moment to run so a COM or format failure
    // after start-up still shows up here.
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(driver.relay_status().host_active);

    driver.relay_stop_host().expect("relay host should stop");
    assert!(!driver.relay_status().host_active);
}

/// Regression: both public directions must prepare the Windows endpoint
/// pair. The backend receives a direction, never an arbitrary role set,
/// and derives the exact one-way role internally.
#[cfg(feature = "relay")]
#[test]
fn windows_relay_accepts_each_direction() {
    if std::env::var_os("PW_GRAPH_TEST_RELAY").is_none() {
        return;
    }
    let Ok(mut driver) = WindowsAudioDriver::new() else {
        return;
    };
    // Port 9 (discard) never completes a pairing, which is fine: the
    // assertion is that the role is accepted and the endpoints come up, not
    // that a peer answers.
    let target = "127.0.0.1:9".parse().expect("a valid address");

    for mode in [RelayMode::Receiver, RelayMode::Emitter] {
        driver
            .relay_connect_mode(target, "123456", mode, 0)
            .expect("every relay direction is carried by the WASAPI endpoints");
        assert!(driver.relay_devices_active());
    }
}

/// The relay can be pointed at a chosen playback endpoint instead of
/// always following the default, and switching it while hosting must not
/// silently drop the host -- which it did before the restart was handled.
#[cfg(feature = "relay")]
#[test]
fn windows_relay_endpoints_are_selectable_and_survive_a_switch() {
    if std::env::var_os("PW_GRAPH_TEST_RELAY").is_none() {
        return;
    }
    let Ok(mut driver) = WindowsAudioDriver::new() else {
        return;
    };
    if driver.refresh().is_err() {
        return;
    }
    let choices = driver.relay_endpoint_choices();
    if choices.len() < 2 {
        // Selection needs somewhere to switch to.
        return;
    }
    assert_eq!(
        driver.relay_endpoints(),
        &RelayEndpoints::default(),
        "the relay follows the default endpoint until told otherwise"
    );

    let pick = |index: usize| RelayEndpoints {
        capture: Some(choices[index].0.clone()),
        playback: Some(choices[index].0.clone()),
    };
    driver
        .set_relay_endpoints(pick(1))
        .expect("a listed endpoint is selectable");
    let port = driver
        .relay_start_host(RelayHostRequest {
            device_id: "backend-test-id".into(),
            trusted_peers: Vec::new(),
            trust_new_peers: true,
            device_name: "qpwgraph-rs-test".into(),
            pin: "123456".into(),
            port: 0,
            codec: RelayCodecKind::Opus,
            frame_ms: 10,
            transport: Default::default(),
            mode: RelayMode::Receiver,
            mode_generation: 0,
        })
        .expect("hosting works on a non-default endpoint");
    assert!(port > 0);

    driver
        .set_relay_endpoints(pick(0))
        .expect("switching endpoints while hosting");
    let status = driver.relay_status();
    assert!(
        status.host_active,
        "the host must survive the endpoint switch"
    );
    assert!(status.host_port.is_some());

    driver.relay_stop_host().expect("relay host should stop");
}

/// Volume changed *outside* this process must reach the cached state
/// through the Core Audio change callback, without a graph refresh.
///
/// Opt-in: it moves the real system volume (and puts it back). The write
/// goes through a separate `IAudioEndpointVolume` instance so the driver's
/// own optimistic update cannot mask a broken callback.
#[test]
fn windows_follows_external_volume_changes_without_a_refresh() {
    use ::windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use ::windows::Win32::Media::Audio::{
        eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use ::windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    if std::env::var_os("PW_GRAPH_TEST_VOLUME").is_none() {
        return;
    }
    let Ok(mut driver) = WindowsAudioDriver::new() else {
        return;
    };
    if driver.refresh().is_err() {
        return;
    }
    // The default playback endpoint is the one the raw control below moves.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let control = (|| -> Option<IAudioEndpointVolume> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()?;
        unsafe { device.Activate(CLSCTX_ALL, None) }.ok()
    })();
    let Some(control) = control else {
        unsafe { CoUninitialize() };
        return;
    };

    let original = unsafe { control.GetMasterVolumeLevelScalar() }.unwrap_or(1.0);
    let target = if original > 0.5 { 0.25 } else { 0.75 };
    let node = driver.graph().nodes.keys().copied().find(|node| {
        driver
            .node_audio_state(*node)
            .is_ok_and(|state| (state.volume.unwrap_or(-1.0) - original).abs() < 0.01)
            && driver.node_capabilities(*node).volume_write
    });
    let Some(node) = node else {
        unsafe { CoUninitialize() };
        return;
    };

    // Clear the dirty flag immediately before the write, so the check
    // below is about this volume change and not about whatever the system
    // did earlier. Other audio activity on the machine can still race it,
    // which is why the hardware tests want `--test-threads=1`.
    let _ = driver.refresh();
    unsafe { control.SetMasterVolumeLevelScalar(target, std::ptr::null()) }
        .expect("the external write should succeed");
    // The callback lands on a Core Audio notification thread.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut followed = false;
    while std::time::Instant::now() < deadline {
        let state = driver.node_audio_state(node).expect("state stays readable");
        if (state.volume.unwrap_or(-1.0) - target).abs() < 0.01 {
            followed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }

    let _ = unsafe { control.SetMasterVolumeLevelScalar(original, std::ptr::null()) };
    let dirty = driver.graph_dirty();
    unsafe { CoUninitialize() };

    assert!(followed, "an external volume change must reach the cache");
    assert!(
        !dirty,
        "a volume change must not mark the topology dirty: the graph did not change"
    );
}

/// Per-application metering, without process loopback.
///
/// `IAudioMeterInformation` is documented as an endpoint facility, but a
/// session control implements it as well -- which matters because process
/// loopback capture, the other route to a per-app level, needs Windows
/// build 20348. This works on any build that has sessions at all.
///
/// Opt-in: it plays a tone through the default playback device, which
/// creates the session it then measures.
#[test]
fn windows_meters_a_single_application_through_its_session() {
    use ::windows::Win32::Media::Audio;
    use ::windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    if std::env::var_os("PW_GRAPH_TEST_METERS").is_none() {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let playing = Arc::clone(&stop);
    // A full-scale-ish sine, so the expected peak is unambiguous.
    const AMPLITUDE: f32 = 0.4;
    let tone = std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let run = || -> ::windows::core::Result<()> {
            let enumerator: Audio::IMMDeviceEnumerator =
                CoCreateInstance(&Audio::MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(Audio::eRender, Audio::eConsole)?;
            let client: Audio::IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            client.Initialize(
                Audio::AUDCLNT_SHAREMODE_SHARED,
                Default::default(),
                2_000_000,
                0,
                format,
                None,
            )?;
            let render: Audio::IAudioRenderClient = client.GetService()?;
            let buffer_frames = client.GetBufferSize()?;
            let channels = (*format).nChannels as usize;
            let rate = (*format).nSamplesPerSec as f32;
            client.Start()?;
            let mut phase = 0.0f32;
            while !playing.load(Ordering::Acquire) {
                let available =
                    buffer_frames.saturating_sub(client.GetCurrentPadding().unwrap_or(0));
                if available > 0 {
                    let data = render.GetBuffer(available)?;
                    let out = std::slice::from_raw_parts_mut(
                        data.cast::<f32>(),
                        available as usize * channels,
                    );
                    for frame in 0..available as usize {
                        phase += 440.0 * std::f32::consts::TAU / rate;
                        let value = phase.sin() * AMPLITUDE;
                        for channel in 0..channels {
                            out[frame * channels + channel] = value;
                        }
                    }
                    let _ = render.ReleaseBuffer(available, 0);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let _ = client.Stop();
            Ok(())
        };
        let _ = run();
        CoUninitialize();
    });
    std::thread::sleep(std::time::Duration::from_millis(700));

    let measured = (|| {
        let mut driver = WindowsAudioDriver::new().ok()?;
        driver.refresh().ok()?;
        let sessions: BTreeSet<NodeId> = driver
            .graph()
            .nodes
            .values()
            .filter(|node| node.node_type == NodeType::WindowsAudioSession)
            .map(|node| node.id)
            .collect();
        if sessions.is_empty() {
            return None;
        }
        // Every session reports meter capability, and at least one of them
        // is the tone.
        assert!(sessions
            .iter()
            .all(|node| driver.node_capabilities(*node).meter_peak));
        driver.set_meter_policy(MeterPolicy::Always).ok()?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            let peak = driver
                .audio_meters()
                .ok()?
                .into_iter()
                .filter(|meter| sessions.contains(&meter.node_id))
                .map(|meter| meter.peak)
                .fold(0.0f32, f32::max);
            if peak > 0.05 {
                return Some(peak);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Some(0.0)
    })();

    stop.store(true, Ordering::Release);
    let _ = tone.join();

    let Some(peak) = measured else {
        return;
    };
    assert!(
        (peak - AMPLITUDE).abs() < 0.05,
        "the playing application's session should meter about {AMPLITUDE}, got {peak}"
    );
}

/// `IAudioMeterInformation` is an endpoint peak meter with no RMS reading,
/// and `audio_meters` reports `rms: 0.0`. Claiming RMS capability would
/// make the UI draw a permanently silent RMS bar beside a working peak one.
#[test]
#[ignore = "requires live Windows audio endpoints"]
fn windows_endpoints_report_peak_metering_but_not_rms() {
    let Ok(mut driver) = WindowsAudioDriver::new() else {
        return;
    };
    if driver.refresh().is_err() {
        return;
    }
    let endpoint_metered = driver
        .graph()
        .nodes
        .values()
        .filter(|node| node.node_type == NodeType::WindowsAudioEndpoint)
        .map(|node| driver.node_capabilities(node.id))
        .filter(|capabilities| capabilities.has_any_meter())
        .collect::<Vec<_>>();
    if endpoint_metered.is_empty() {
        return;
    }
    assert!(endpoint_metered
        .iter()
        .all(|capabilities| capabilities.meter_peak));
    assert!(
        endpoint_metered
            .iter()
            .all(|capabilities| !capabilities.meter_rms),
        "Core Audio exposes no endpoint RMS"
    );
}
