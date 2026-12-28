//! Only discovery and the native PCM/window boundary are substituted. Audio
//! goes through the real worker handoff, device rings and paced router.

use super::*;
use crate::router::{
    meter::MeterCell, ring_sink, ring_source, AudioFormat, RingSinkDrain, RingSourceFeed,
};
use std::{
    io,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const PREVIEW: &str = "qpw-media Preview";

#[derive(Default)]
struct State {
    devices: Vec<(Kind, &'static str)>,
    attempts: Vec<String>,
    fail: Option<&'static str>,
    close_window: bool,
    interrupt: Option<String>,
    heard: BTreeMap<String, [f32; 2]>,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<State>>);

enum Pump {
    Input(RingSourceFeed),
    Output(RingSinkDrain),
    Window,
}

impl Devices for Fake {
    fn list(&self, kind: Kind) -> io::Result<Vec<Device>> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .devices
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, name)| Device {
                name: name.to_string(),
                path: format!("fake/{name}").into(),
            })
            .collect())
    }

    fn start(&self, kind: Kind, device: Device) -> io::Result<(Worker, Stream)> {
        let fake = self.clone();
        Worker::start(move || {
            let name = device.name;
            {
                let mut state = fake.0.lock().unwrap();
                state.attempts.push(name.clone());
                if state.fail == Some(name.as_str()) {
                    return Err(io::Error::other("simulated open failure"));
                }
            }
            let config = RouterConfig::default();
            let format = AudioFormat::new(config.clock_rate, if name == "Line" { 1 } else { 2 });
            let mut block = vec![0.125; format.samples(config.block_frames)];
            if name == "Mic" {
                for frame in block.chunks_exact_mut(2) {
                    frame.copy_from_slice(&[0.5, -0.5]);
                }
            }
            let capacity = 4 * config.block_frames;
            let (stream, mut pump) = match kind {
                Kind::AudioInput => {
                    let (source, feed) = ring_source(format, capacity);
                    (Stream::Capture(source), Pump::Input(feed))
                }
                Kind::AudioOutput => {
                    let (sink, drain) = ring_sink(format, capacity);
                    (Stream::Playback(sink), Pump::Output(drain))
                }
                Kind::Video => {
                    use pw_graph_video::{VideoFrame, VideoPixelFormat, VideoSpec};
                    let preview = VideoPreviewHandle::new();
                    let spec = VideoSpec::new(1, 1, 30, 1, VideoPixelFormat::Rgba).unwrap();
                    let frame = VideoFrame::new(spec, vec![30, 60, 90, 255]).unwrap();
                    preview.publish_shared(Arc::new(frame));
                    (Stream::Preview(preview), Pump::Window)
                }
            };
            Ok((
                stream,
                move |meter: &MeterCell, epoch: Instant, _: &std::sync::atomic::AtomicU64| {
                    {
                        let mut state = fake.0.lock().unwrap();
                        if state.interrupt.as_ref() == Some(&name) {
                            state.interrupt = None;
                            return Err(io::Error::other("synthetic stream loss"));
                        }
                    }
                    thread::sleep(Duration::from_millis(1));
                    let count = match &mut pump {
                        Pump::Input(feed) => feed.push(&block),
                        Pump::Output(drain) => {
                            let count = drain.pull(&mut block);
                            // A silent routed frame is observable. An empty ring is not.
                            if count >= 2 {
                                fake.0
                                    .lock()
                                    .unwrap()
                                    .heard
                                    .insert(name.clone(), [block[0], block[1]]);
                            }
                            count
                        }
                        Pump::Window => return Ok(!fake.0.lock().unwrap().close_window),
                    };
                    if count > 0 {
                        meter.observe(&block[..count], epoch.elapsed().as_millis() as u64);
                    }
                    Ok(true)
                },
            ))
        })
    }
}

fn setup() -> (MediaDriver, Fake) {
    let fake = Fake::default();
    fake.0.lock().unwrap().devices = vec![
        (Kind::AudioInput, "Mic"),
        (Kind::AudioInput, "Line"),
        (Kind::AudioOutput, "Monitor"),
        (Kind::AudioOutput, "Phones"),
        (Kind::Video, "Lens"),
    ];
    let mut driver = MediaDriver::new(Box::new(fake.clone()));
    driver.refresh().unwrap();
    assert!(fake.0.lock().unwrap().attempts.is_empty());
    (driver, fake)
}

fn port(driver: &MediaDriver, name: &str) -> PortId {
    let node = driver
        .graph()
        .nodes
        .values()
        .find(|node| node.name == name)
        .unwrap();
    assert_eq!(node.ports, [PortId(node.id.0)]);
    node.ports[0]
}

fn eventually(message: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {message}");
        thread::sleep(Duration::from_millis(2));
    }
}

impl Fake {
    fn expect_audio(&self, output: &str, frame: [f32; 2]) {
        self.0.lock().unwrap().heard.remove(output);
        eventually(&format!("{output} to receive {frame:?}"), || {
            self.0.lock().unwrap().heard.get(output) == Some(&frame)
        });
    }
}

#[test]
fn shares_workers_across_fanout_and_mix_and_applies_endpoint_controls() {
    let (mut driver, fake) = setup();
    let mic = port(&driver, "Mic");
    let line = port(&driver, "Line");
    let monitor = port(&driver, "Monitor");
    let phones = port(&driver, "Phones");
    let direct = driver.connect(mic, monitor).unwrap();
    let copy = driver.connect(mic, phones).unwrap();
    let second = driver.connect(line, monitor).unwrap();

    fake.expect_audio("Monitor", [0.625, -0.375]);
    fake.expect_audio("Phones", [0.5, -0.5]);
    driver.set_node_volume(NodeId(mic.0), 0.5).unwrap();
    driver.set_node_volume(NodeId(phones.0), 0.5).unwrap();
    fake.expect_audio("Phones", [0.125, -0.125]);
    fake.expect_audio("Monitor", [0.375, -0.125]);
    driver.set_node_mute(NodeId(mic.0), true).unwrap();
    fake.expect_audio("Monitor", [0.125, 0.125]);
    fake.expect_audio("Phones", [0.0, 0.0]);
    let muted = driver.node_audio_state(NodeId(mic.0)).unwrap();
    assert_eq!(muted.muted, Some(true));
    assert_eq!(muted.volume, Some(0.5));
    driver.set_node_mute(NodeId(monitor.0), true).unwrap();
    driver.set_node_mute(NodeId(mic.0), false).unwrap();
    fake.expect_audio("Monitor", [0.0, 0.0]);
    fake.expect_audio("Phones", [0.125, -0.125]);
    assert_eq!(fake.0.lock().unwrap().attempts.len(), 4);

    driver.disconnect(direct.id).unwrap();
    assert_eq!(driver.workers.len(), 4);
    driver.disconnect(copy.id).unwrap();
    assert_eq!(driver.workers.len(), 2);
    driver.disconnect(second.id).unwrap();
    assert!(driver.workers.is_empty());
}

#[test]
fn requesting_a_meter_only_observes_already_connected_streams() {
    let (mut driver, fake) = setup();
    let mic = port(&driver, "Mic");
    let monitor = port(&driver, "Monitor");
    driver.set_meter_policy(MeterPolicy::OnDemand).unwrap();
    driver
        .request_meters(&BTreeSet::from([NodeId(mic.0)]))
        .unwrap();
    assert!(driver.audio_meters().unwrap().is_empty());
    assert!(fake.0.lock().unwrap().attempts.is_empty());

    let link = driver.connect(mic, monitor).unwrap();
    fake.expect_audio("Monitor", [0.5, -0.5]);
    eventually("the requested meter", || {
        let meters = driver.audio_meters().unwrap();
        assert_eq!(meters.len(), 1);
        assert_eq!(meters[0].port_id, Some(mic));
        meters[0].available && meters[0].rms == 0.5
    });
    driver.set_meter_policy(MeterPolicy::Disabled).unwrap();
    assert!(driver.audio_meters().unwrap().is_empty());
    driver.disconnect(link.id).unwrap();
    assert_eq!(fake.0.lock().unwrap().attempts.len(), 2);
}

#[test]
fn refresh_keeps_links_on_reorder_and_retires_only_the_unplugged_route() {
    let (mut driver, fake) = setup();
    let mic = port(&driver, "Mic");
    let line = port(&driver, "Line");
    let monitor = port(&driver, "Monitor");
    let unplugged = driver.connect(mic, monitor).unwrap();
    let remaining = driver.connect(line, monitor).unwrap();
    fake.0.lock().unwrap().devices.reverse();
    driver.refresh().unwrap();
    assert_eq!(port(&driver, "Mic"), mic);
    assert_eq!(port(&driver, "Monitor"), monitor);
    assert_eq!(driver.graph().link(unplugged.id), Some(&unplugged));
    assert_eq!(fake.0.lock().unwrap().attempts.len(), 3);

    fake.0
        .lock()
        .unwrap()
        .devices
        .retain(|(_, name)| *name != "Mic");
    driver.refresh().unwrap();
    assert!(driver.graph().port(mic).is_none());
    assert!(driver.graph().link(unplugged.id).is_none());
    assert_eq!(driver.graph().link(remaining.id), Some(&remaining));
    assert_eq!(driver.workers.len(), 2);
    fake.expect_audio("Monitor", [0.125, 0.125]);
}

#[test]
fn invalid_pairs_never_open_devices_or_leave_links() {
    let (mut driver, fake) = setup();
    let mic = port(&driver, "Mic");
    let monitor = port(&driver, "Monitor");
    let camera = port(&driver, "Lens");
    let preview = port(&driver, PREVIEW);
    for (src, dst) in [
        (mic, camera),
        (camera, monitor),
        (mic, preview),
        (monitor, mic),
        (PortId(0), monitor),
    ] {
        assert!(driver.connect(src, dst).is_err());
    }
    assert!(driver.graph().links.is_empty());
    assert!(fake.0.lock().unwrap().attempts.is_empty());
    let link = driver.connect(mic, monitor).unwrap();
    assert!(driver.connect(mic, monitor).is_err());
    assert_eq!(driver.graph().links.len(), 1);
    assert_eq!(fake.0.lock().unwrap().attempts.len(), 2);
    driver.disconnect(link.id).unwrap();
    assert!(driver.disconnect(link.id).is_err());
}

#[test]
fn failed_start_rolls_back_the_new_pair_and_allows_retry() {
    let (mut driver, fake) = setup();
    let mic = port(&driver, "Mic");
    let line = port(&driver, "Line");
    let monitor = port(&driver, "Monitor");
    let phones = port(&driver, "Phones");
    let working = driver.connect(mic, monitor).unwrap();
    fake.0.lock().unwrap().fail = Some("Phones");
    let error = driver.connect(line, phones).unwrap_err();
    assert!(error.to_string().contains("simulated open failure"));
    assert_eq!(driver.workers.len(), 2);
    assert_eq!(driver.graph().links.len(), 1);
    assert_eq!(driver.graph().link(working.id), Some(&working));
    fake.expect_audio("Monitor", [0.5, -0.5]);

    fake.0.lock().unwrap().fail = None;
    driver.connect(line, phones).unwrap();
    fake.expect_audio("Phones", [0.125, 0.125]);
    assert_eq!(driver.workers.len(), 4);
}

#[test]
fn camera_readers_follow_one_link_and_do_not_reopen_the_device() {
    let (mut driver, fake) = setup();
    let camera = port(&driver, "Lens");
    let sink = port(&driver, PREVIEW);
    let node = NodeId(camera.0);
    assert!(driver.camera_preview(node).is_none());
    assert!(fake.0.lock().unwrap().attempts.is_empty());
    let link = driver.connect(camera, sink).unwrap();
    let first = driver.camera_preview(node).unwrap();
    let frame = first.latest().unwrap();
    assert_eq!(frame.bytes(), [30, 60, 90, 255]);
    assert!(driver.camera_preview(NodeId(sink.0)).is_none());
    assert!(driver
        .camera_preview(NodeId(port(&driver, "Mic").0))
        .is_none());
    assert_eq!(
        driver.video_node_info(node).unwrap().state,
        VideoNodeState::Live
    );
    driver.refresh().unwrap();
    let other = driver.camera_preview(node).unwrap();
    assert!(Arc::ptr_eq(&frame, &other.latest().unwrap()));
    assert_eq!(fake.0.lock().unwrap().attempts, ["Lens"]);

    driver.disconnect(link.id).unwrap();
    assert!(driver.camera_preview(node).is_none());
    assert_eq!(first.state(), PreviewState::Ended);
    driver.connect(camera, sink).unwrap();
    let reopened = driver.camera_preview(node).unwrap();
    assert!(!Arc::ptr_eq(&frame, &reopened.latest().unwrap()));
    assert_eq!(other.state(), PreviewState::Ended);
    assert_eq!(fake.0.lock().unwrap().attempts, ["Lens", "Lens"]);
}

#[test]
fn closing_a_preview_retires_the_camera_worker_and_preserves_audio() {
    let (mut driver, fake) = setup();
    let mic = port(&driver, "Mic");
    let monitor = port(&driver, "Monitor");
    let camera = port(&driver, "Lens");
    let preview = port(&driver, PREVIEW);
    let audio = driver.connect(mic, monitor).unwrap();
    let video = driver.connect(camera, preview).unwrap();
    assert_eq!(driver.workers.len(), 3);
    fake.0.lock().unwrap().close_window = true;
    eventually("closed preview to disappear", || {
        driver.refresh().unwrap();
        driver.graph().link(video.id).is_none()
    });
    assert_eq!(driver.workers.len(), 2);
    assert_eq!(driver.graph().link(audio.id), Some(&audio));
    fake.expect_audio("Monitor", [0.5, -0.5]);
    fake.0.lock().unwrap().close_window = false;
    let reopened = driver.connect(camera, preview).unwrap();
    driver.disconnect(reopened.id).unwrap();
    assert_eq!(driver.workers.len(), 2);
}

#[test]
fn a_transient_error_reopens_only_the_failed_endpoint_once() {
    for device in ["Mic", "Monitor"] {
        let (mut driver, fake) = setup();
        let mic = port(&driver, "Mic");
        let monitor = port(&driver, "Monitor");
        let link = driver.connect(mic, monitor).unwrap();
        fake.expect_audio("Monitor", [0.5, -0.5]);
        let fault = |driver: &mut MediaDriver| {
            fake.0.lock().unwrap().interrupt = Some(device.to_string());
            eventually("lost worker", || driver.graph_dirty());
            driver.refresh().unwrap();
        };
        fault(&mut driver);
        assert_eq!(driver.graph().link(link.id), Some(&link));
        fake.0.lock().unwrap().heard.clear();
        fake.expect_audio("Monitor", [0.5, -0.5]);
        let stats = driver.media_diagnostics().unwrap();
        assert!(stats.timing.blocks > 0);
        assert_eq!(stats.restarted, 1);
        assert_eq!(stats.ports.len(), 2);
        fault(&mut driver);
        assert!(driver.graph().links.is_empty());
        assert!(driver.workers.is_empty());
        let attempts = &fake.0.lock().unwrap().attempts;
        assert_eq!(attempts.len(), 3);
        assert_eq!(attempts.last().unwrap(), device);
    }
}
