//! PCM geometry: what a buffer means before anything touches its samples.
//!
//! Every buffer that crosses the router carries interleaved `f32`, and the
//! only thing that distinguishes one from another is its [`AudioFormat`].
//! Reinterpreting a buffer under a different geometry is the classic Windows
//! audio bug — a 44.1 kHz 7.1 endpoint fed 48 kHz stereo does not fail, it
//! plays fast and in the wrong channels — so the router never infers a
//! format: it is declared by the source or sink and converted explicitly.

/// Interleaved sample geometry.
///
/// `channels` is a count, not a mask. Windows channel masks matter when
/// opening an endpoint; once the PCM is inside the router the only thing that
/// survives is "how many interleaved values make one frame".
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AudioFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

impl AudioFormat {
    pub const fn new(sample_rate: u32, channels: u16) -> Self {
        Self {
            sample_rate,
            channels,
        }
    }

    /// Samples in `frames` frames of this format.
    pub const fn samples(&self, frames: usize) -> usize {
        frames * self.channels as usize
    }

    /// Whole frames in a buffer of `samples` values, ignoring a partial frame.
    ///
    /// A partial frame can only arrive from a broken source; dropping it is
    /// safer than shifting every later frame by one channel.
    pub const fn frames(&self, samples: usize) -> usize {
        if self.channels == 0 {
            0
        } else {
            samples / self.channels as usize
        }
    }

    /// Whether this geometry can carry audio at all.
    pub const fn is_valid(&self) -> bool {
        self.sample_rate > 0 && self.channels > 0
    }
}

impl TryFrom<AudioFormat> for qpw_audio::AudioFormat {
    type Error = qpw_audio::AudioError;

    fn try_from(format: AudioFormat) -> Result<Self, Self::Error> {
        Self::new(format.sample_rate, format.channels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qpw_audio::dsp::ChannelMap;

    #[test]
    fn a_format_converts_between_frames_and_samples() {
        let stereo = AudioFormat::new(48_000, 2);
        assert_eq!(stereo.samples(128), 256);
        assert_eq!(stereo.frames(256), 128);
        // A trailing half frame is dropped rather than shifting the rest of
        // the buffer by one channel.
        assert_eq!(stereo.frames(257), 128);
    }

    #[test]
    fn a_zero_channel_format_is_rejected_rather_than_dividing_by_zero() {
        let broken = AudioFormat::new(48_000, 0);
        assert!(!broken.is_valid());
        assert_eq!(broken.frames(64), 0);
    }

    #[test]
    fn checked_conversion_enforces_portable_limits() {
        let stereo = qpw_audio::AudioFormat::try_from(AudioFormat::new(48_000, 2)).unwrap();
        assert_eq!((stereo.sample_rate(), stereo.channels()), (48_000, 2));
        assert!(qpw_audio::AudioFormat::try_from(AudioFormat::new(48_000, 65)).is_err());
    }

    #[test]
    fn matching_channel_counts_copy_straight_through() {
        let src = [0.25, -0.5, 0.75, -1.0];
        let mut dst = [0.0; 4];
        assert_eq!(ChannelMap::between(2, 2).apply(&src, 2, &mut dst, 2), 2);
        assert_eq!(dst, src);
    }

    #[test]
    fn a_mono_source_is_replicated_across_every_target_channel() {
        let src = [0.5, -0.25];
        let mut dst = [0.0; 6];
        ChannelMap::between(1, 3).apply(&src, 1, &mut dst, 3);
        assert_eq!(dst, [0.5, 0.5, 0.5, -0.25, -0.25, -0.25]);
    }

    #[test]
    fn a_multichannel_source_folds_into_mono_by_averaging() {
        let src = [1.0, 0.0, -1.0, 1.0];
        let mut dst = [0.0; 2];
        ChannelMap::between(2, 1).apply(&src, 2, &mut dst, 1);
        assert_eq!(dst, [0.5, 0.0]);
    }

    #[test]
    fn mismatched_multichannel_counts_copy_positionally_and_silence_the_rest() {
        let src = [1.0, 2.0, 3.0, 4.0];
        let mut dst = [9.0; 8];
        ChannelMap::between(2, 4).apply(&src, 2, &mut dst, 4);
        // The extra target channels are silenced, not left holding whatever
        // the buffer had from the previous block.
        assert_eq!(dst, [1.0, 2.0, 0.0, 0.0, 3.0, 4.0, 0.0, 0.0]);
    }

    #[test]
    fn remapping_stops_at_whichever_buffer_runs_out_first() {
        let src = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let mut dst = [0.0; 2];
        assert_eq!(ChannelMap::between(2, 2).apply(&src, 2, &mut dst, 2), 1);
        assert_eq!(dst, [1.0, 2.0]);
    }
}
