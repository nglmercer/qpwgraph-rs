//! Native handles stay on their owning thread. Audio rings, meter snapshots
//! and a shared preview slot connect the worker to the graph.

use super::{
    audio::{NativeInput, NativeOutput},
    video::{CameraSource, DisplaySink},
};
use crate::router::{meter::MeterCell, AudioFormat, RingSink, RingSource, RouterConfig};
use pw_graph_video::preview::VideoPreview;
use qpw_devices::{Device, Kind};
use std::{
    io,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub(super) enum Stream {
    Capture(RingSource),
    Playback(RingSink),
    Preview(VideoPreview),
}

pub(super) struct Worker {
    pub(super) preview: Option<VideoPreview>,
    task: Option<qpw_runtime::Worker>,
    meter: Arc<MeterCell>,
    epoch: Instant,
    missing: Arc<AtomicU64>,
}

impl Worker {
    pub fn start<F, P>(open: F) -> io::Result<(Self, Stream)>
    where
        F: FnOnce() -> io::Result<(Stream, P)> + Send + 'static,
        P: FnMut(&MeterCell, Instant, &AtomicU64) -> io::Result<bool> + 'static,
    {
        let epoch = Instant::now();
        let meter = Arc::new(MeterCell::new());
        let levels = meter.clone();
        let missing = Arc::new(AtomicU64::new(0));
        let counter = missing.clone();
        let (task, stream) =
            qpw_runtime::Worker::start("qpw-media-device", Duration::from_secs(5), move || {
                let (stream, mut pump) = open()?;
                Ok((stream, move || pump(&levels, epoch, &counter)))
            })?;
        let preview = match &stream {
            Stream::Preview(preview) => Some(preview.clone()),
            _ => None,
        };
        Ok((
            Self {
                preview,
                task: Some(task),
                missing,
                meter,
                epoch,
            },
            stream,
        ))
    }

    pub fn missing(&self) -> u64 {
        self.missing.load(Ordering::Relaxed)
    }

    pub fn finished(&self) -> bool {
        self.task.as_ref().is_none_or(qpw_runtime::Worker::finished)
    }

    pub fn close(&mut self) -> io::Result<()> {
        if let Some(mut task) = self.task.take() {
            let result = task.close();
            if let Some(preview) = &self.preview {
                match &result {
                    Ok(()) => preview.mark_ended(),
                    Err(error) => preview.mark_error(error.to_string()),
                }
            }
            return result;
        }
        Ok(())
    }

    pub fn reading(&self) -> crate::router::MeterReading {
        self.meter
            .read(self.epoch.elapsed().as_millis() as u64, 1000)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

pub(super) trait Devices {
    fn list(&self, kind: Kind) -> io::Result<Vec<Device>>;
    fn start(&self, kind: Kind, device: Device) -> io::Result<(Worker, Stream)>;
}

pub(super) struct System;

impl Devices for System {
    fn list(&self, kind: Kind) -> io::Result<Vec<Device>> {
        qpw_devices::list(kind)
    }

    fn start(&self, kind: Kind, device: Device) -> io::Result<(Worker, Stream)> {
        let config = RouterConfig::default();
        let format = AudioFormat::new(config.clock_rate, 2);
        let frames = config.block_frames;
        match kind {
            Kind::AudioInput => Worker::start(move || {
                let path = Some(device.path.as_os_str());
                let (source, mut input) =
                    NativeInput::open(path, format, frames).or_else(|_| {
                        NativeInput::open(path, AudioFormat::new(config.clock_rate, 1), frames)
                    })?;
                Ok((
                    Stream::Capture(source),
                    move |meter: &MeterCell, epoch: Instant, missing: &AtomicU64| {
                        let count = input.pump()?;
                        if count < frames {
                            missing.fetch_add((frames - count) as u64, Ordering::Relaxed);
                        }
                        meter.observe(input.samples(), epoch.elapsed().as_millis() as u64);
                        Ok(true)
                    },
                ))
            }),
            Kind::AudioOutput => Worker::start(move || {
                let (sink, mut output) = NativeOutput::open(Some(&device.path), format, frames)?;
                Ok((
                    Stream::Playback(sink),
                    move |meter: &MeterCell, epoch: Instant, missing: &AtomicU64| {
                        let count = output.pump()?;
                        if count < frames {
                            missing.fetch_add((frames - count) as u64, Ordering::Relaxed);
                        }
                        meter.observe(output.samples(), epoch.elapsed().as_millis() as u64);
                        Ok(true)
                    },
                ))
            }),
            Kind::Video => Worker::start(move || {
                let mut camera = CameraSource::open(Some(&device.path))?;
                let mut window = DisplaySink::open(camera.spec())?;
                let preview = VideoPreview::new();
                Ok((
                    Stream::Preview(preview.clone()),
                    move |_: &MeterCell, _: Instant, _: &AtomicU64| {
                        camera.present(&mut window, &preview)
                    },
                ))
            }),
        }
    }
}
