//! Opt-in adapters for native PCM streams. Open and pump each adapter on
//! its own device worker. Send only the ring endpoint to the router.
//! An I/O error or dropping the worker marks the corresponding endpoint lost.

use std::{ffi::OsStr, io};

use crate::router::{
    ring_sink, ring_source, AudioFormat, RingSink, RingSinkDrain, RingSource, RingSourceFeed,
};
use qpw_native::audio::{Capture, Playback};

const RING_BLOCKS: usize = 3;

fn native_format(format: AudioFormat) -> io::Result<qpw_audio::AudioFormat> {
    qpw_audio::AudioFormat::new(format.sample_rate, format.channels)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))
}

struct Block {
    format: AudioFormat,
    samples: Vec<f32>,
}

impl Block {
    fn new(format: AudioFormat, frames: usize) -> Self {
        Self {
            format,
            samples: vec![0.0; format.samples(frames)],
        }
    }

    fn capture(
        &mut self,
        feed: &mut RingSourceFeed,
        read: impl FnOnce(&mut [f32]) -> io::Result<()>,
    ) -> io::Result<usize> {
        read(&mut self.samples).inspect_err(|_| feed.mark_lost())?;
        Ok(self.format.frames(feed.push(&self.samples)))
    }

    fn play(
        &mut self,
        drain: &mut RingSinkDrain,
        write: impl FnOnce(&[f32]) -> io::Result<()>,
    ) -> io::Result<usize> {
        // Leave incomplete frames in the ring so channels stay aligned.
        let frames = self
            .format
            .frames(drain.available().min(self.samples.len()));
        let count = drain.pull(&mut self.samples[..self.format.samples(frames)]);
        self.samples[count..].fill(0.0);
        write(&self.samples).inspect_err(|_| drain.mark_lost())?;
        Ok(self.format.frames(count))
    }
}

/// Worker side of a native capture device.
pub struct NativeInput {
    stream: Capture,
    feed: RingSourceFeed,
    block: Block,
}

impl NativeInput {
    /// Open a capture stream with a three-block ring. The caller schedules each pump.
    pub fn open(
        device: Option<&OsStr>,
        format: AudioFormat,
        block_frames: usize,
    ) -> io::Result<(RingSource, Self)> {
        let stream = Capture::open(device, native_format(format)?, block_frames)?;
        let (source, feed) = ring_source(format, RING_BLOCKS * block_frames);
        let block = Block::new(format, block_frames);
        let worker = Self {
            stream,
            feed,
            block,
        };
        Ok((source, worker))
    }

    pub(super) fn samples(&self) -> &[f32] {
        &self.block.samples
    }

    /// Capture one block and return the frames accepted by the router ring.
    /// Any remaining frames were dropped due to overflow.
    pub fn pump(&mut self) -> io::Result<usize> {
        self.block
            .capture(&mut self.feed, |samples| self.stream.read(samples))
    }
}

impl Drop for NativeInput {
    fn drop(&mut self) {
        self.feed.mark_lost();
    }
}

/// Worker side of a native playback device.
pub struct NativeOutput {
    stream: Playback,
    drain: RingSinkDrain,
    block: Block,
}

impl NativeOutput {
    /// Open a playback stream with a three-block ring. The caller schedules each pump.
    pub fn open(
        device: Option<&OsStr>,
        format: AudioFormat,
        block_frames: usize,
    ) -> io::Result<(RingSink, Self)> {
        let stream = Playback::open(device, native_format(format)?, block_frames)?;
        let (sink, drain) = ring_sink(format, RING_BLOCKS * block_frames);
        let block = Block::new(format, block_frames);
        let worker = Self {
            stream,
            drain,
            block,
        };
        Ok((sink, worker))
    }

    pub(super) fn samples(&self) -> &[f32] {
        &self.block.samples
    }

    /// Submit one block and return the number of frames pulled from the
    /// router ring. Silence fills any missing frames.
    pub fn pump(&mut self) -> io::Result<usize> {
        self.block
            .play(&mut self.drain, |samples| self.stream.write(samples))
    }

    /// Wait for blocks already submitted to the device. This leaves any
    /// frames still waiting in the router ring untouched.
    pub fn drain(&mut self) -> io::Result<()> {
        self.stream.drain().inspect_err(|_| self.drain.mark_lost())
    }
}

impl Drop for NativeOutput {
    fn drop(&mut self) {
        self.drain.mark_lost();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::{AudioSink, AudioSource, StreamHealth};

    const STEREO: AudioFormat = AudioFormat::new(48_000, 2);

    #[test]
    fn capture_reports_overflow_in_frames() {
        let (mut source, mut feed) = ring_source(STEREO, 1);
        let mut block = Block::new(STEREO, 2);
        let accepted = block.capture(&mut feed, |samples| {
            samples.copy_from_slice(&[0.25, -0.25, 0.5, -0.5]);
            Ok(())
        });
        assert_eq!(accepted.unwrap(), 1);
        let mut frame = [0.0; 2];
        assert_eq!(source.read(&mut frame).frames, 1);
        assert_eq!(frame, [0.25, -0.25]);
        assert_eq!(source.read(&mut frame).health, StreamHealth::Starved);
    }

    #[test]
    fn playback_silences_only_the_missing_frames() {
        let (mut sink, mut drain) = ring_sink(STEREO, 2);
        let mut block = Block::new(STEREO, 2);
        block.samples.fill(0.75);
        sink.write(&[0.25, -0.25, 0.5]);
        let played = block.play(&mut drain, |samples| {
            assert_eq!(samples, [0.25, -0.25, 0.0, 0.0]);
            Ok(())
        });
        assert_eq!(played.unwrap(), 1);
        sink.write(&[-0.5]);
        block
            .play(&mut drain, |samples| {
                assert_eq!(samples, [0.5, -0.5, 0.0, 0.0]);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn failed_transfers_propagate_device_loss() {
        let (mut source, mut feed) = ring_source(STEREO, 1);
        let (mut sink, mut drain) = ring_sink(STEREO, 1);
        let mut block = Block::new(STEREO, 1);
        assert!(block
            .capture(&mut feed, |_| Err(io::ErrorKind::BrokenPipe.into()))
            .is_err());
        assert!(block
            .play(&mut drain, |_| Err(io::ErrorKind::BrokenPipe.into()))
            .is_err());
        assert_eq!(source.read(&mut [0.0; 2]).health, StreamHealth::Lost);
        assert_eq!(sink.write(&[0.0; 2]).health, StreamHealth::Lost);
    }
}
