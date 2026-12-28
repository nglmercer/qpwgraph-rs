//! The native handles never leave their owning thread. Only ring endpoints,
//! atomic meter snapshots and the startup result cross the thread boundary.

use super::{
    audio::{NativeInput, NativeOutput},
    video::{CameraSource, DisplaySink},
};
use crate::router::{meter::MeterCell, AudioFormat, RingSink, RingSource, RouterConfig};
use qpw_devices::{Device, Kind};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(super) enum Stream {
    Capture(RingSource),
    Playback(RingSink),
    Preview,
}

pub(super) struct Worker {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<io::Result<()>>>,
    meter: Arc<MeterCell>,
    epoch: Instant,
}

impl Worker {
    pub fn start<F, P>(open: F) -> io::Result<(Self, Stream)>
    where
        F: FnOnce() -> io::Result<(Stream, P)> + Send + 'static,
        P: FnMut(&MeterCell, Instant) -> io::Result<bool> + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let epoch = Instant::now();
        let meter = Arc::new(MeterCell::new());
        let levels = meter.clone();
        let (tx, rx) = mpsc::sync_channel(0);
        let handle = thread::Builder::new()
            .name("qpw-media-device".into())
            .spawn(move || {
                let (stream, mut pump) = match open() {
                    Ok(value) => value,
                    Err(error) => {
                        let _ = tx.send(Err(error));
                        return Ok(());
                    }
                };
                if tx.send(Ok(stream)).is_ok() {
                    while !cancelled.load(Ordering::Acquire) && pump(&levels, epoch)? {}
                }
                Ok(())
            })?;
        // If initialization times out, the dropped receiver prevents the
        // pending open from ever entering the capture loop.
        let stream = rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(io::Error::other)??;
        Ok((
            Self {
                stop,
                handle: Some(handle),
                meter,
                epoch,
            },
            stream,
        ))
    }

    pub fn finished(&self) -> bool {
        self.handle.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn close(&mut self) -> io::Result<()> {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            handle
                .join()
                .map_err(|_| io::Error::other("device thread panicked"))??;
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
                    move |meter: &MeterCell, epoch: Instant| {
                        input.pump()?;
                        meter.observe(input.samples(), epoch.elapsed().as_millis() as u64);
                        Ok(true)
                    },
                ))
            }),
            Kind::AudioOutput => Worker::start(move || {
                let (sink, mut output) = NativeOutput::open(Some(&device.path), format, frames)?;
                Ok((
                    Stream::Playback(sink),
                    move |meter: &MeterCell, epoch: Instant| {
                        output.pump()?;
                        meter.observe(output.samples(), epoch.elapsed().as_millis() as u64);
                        Ok(true)
                    },
                ))
            }),
            Kind::Video => Worker::start(move || {
                let mut camera = CameraSource::open(Some(&device.path))?;
                let mut window = DisplaySink::open(camera.spec())?;
                Ok((Stream::Preview, move |_: &MeterCell, _: Instant| {
                    window.show(camera.read()?)
                }))
            }),
        }
    }
}
