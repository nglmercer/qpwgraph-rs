//! Convert negotiated relay audio to or from the local stream. Each direction
//! keeps a qpw-audio resampler across packets. Only combined channel and rate
//! changes require an intermediate buffer.

use qpw_audio::{dsp::ChannelMap, resample::LinearResampler, AudioFormat};

/// One direction of a relay session. Counts passed to the capacity methods
/// are interleaved samples, while qpw-audio's resampler counts whole frames.
pub struct Converter {
    input: AudioFormat,
    output: AudioFormat,
    channels: ChannelMap,
    resampler: Option<LinearResampler>,
    mapped: Vec<f32>,
}

impl Converter {
    pub fn new(in_rate: u32, in_channels: u16, out_rate: u32, out_channels: u16) -> Self {
        // Session negotiation accepts only 16/24/48 kHz mono or stereo.
        // Keep this infallible constructor bounded even for raw callers.
        let format = |rate: u32, channels: u16| {
            AudioFormat::new(rate.clamp(1, 768_000), channels.clamp(1, 64))
                .expect("bounded audio format")
        };
        let input = format(in_rate, in_channels);
        let output = format(out_rate, out_channels);
        let channels = ChannelMap::between(input.channels(), output.channels());
        let resampler = (input.sample_rate() != output.sample_rate()).then(|| {
            let mapped = format(input.sample_rate(), output.channels());
            LinearResampler::new(mapped, output).expect("channel mapping precedes resampling")
        });
        Self {
            input,
            output,
            channels,
            resampler,
            mapped: Vec::new(),
        }
    }

    /// Allocate the intermediate storage before entering a real-time callback.
    pub fn with_capacity(
        in_rate: u32,
        in_channels: u16,
        out_rate: u32,
        out_channels: u16,
        max_input_samples: usize,
    ) -> Self {
        let mut converter = Self::new(in_rate, in_channels, out_rate, out_channels);
        converter.prepare(max_input_samples);
        converter
    }

    /// Grow the intermediate buffer on the control thread.
    pub fn prepare(&mut self, max_input_samples: usize) {
        let needed = self.mapped_capacity_for(max_input_samples);
        if self.mapped.len() < needed {
            self.mapped.resize(needed, 0.0);
        }
    }

    fn mapped_capacity_for(&self, samples: usize) -> usize {
        if self.channels == ChannelMap::Identity || self.resampler.is_none() {
            return 0;
        }
        (samples / usize::from(self.input.channels()))
            .saturating_mul(usize::from(self.output.channels()))
    }

    /// Bound the output of any packet, including a carried fractional frame.
    pub fn output_capacity_for(&self, max_input_samples: usize) -> usize {
        let frames = (max_input_samples / usize::from(self.input.channels())) as u128 + 1;
        let scaled = (frames * u128::from(self.output.sample_rate()))
            .div_ceil(u128::from(self.input.sample_rate()));
        usize::try_from((scaled + 1) * u128::from(self.output.channels())).unwrap_or(usize::MAX)
    }

    /// Matching geometries allow a direct copy, including a partial last frame.
    pub fn is_identity(&self) -> bool {
        self.input == self.output
    }

    /// Convert an ordinary worker block, growing storage if necessary.
    pub fn convert(&mut self, input: &[f32], out: &mut Vec<f32>) {
        out.clear();
        if input.is_empty() {
            return;
        }
        self.prepare(input.len());
        out.reserve(self.output_capacity_for(input.len()));
        self.convert_block(input, out);
    }

    /// Convert without growing storage. A rejected block leaves the output
    /// empty and the resampling phase unchanged.
    pub fn try_convert_prepared(&mut self, input: &[f32], out: &mut Vec<f32>) -> bool {
        out.clear();
        if input.is_empty() {
            return true;
        }
        if self.mapped_capacity_for(input.len()) > self.mapped.len()
            || self.output_capacity_for(input.len()) > out.capacity()
        {
            return false;
        }
        self.convert_block(input, out);
        true
    }

    fn convert_block(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.is_identity() {
            out.extend_from_slice(input);
            return;
        }
        let src = self.input.channels();
        let dst = self.output.channels();
        let frames = input.len() / usize::from(src);
        let Some(resampler) = &mut self.resampler else {
            out.resize(frames * usize::from(dst), 0.0);
            self.channels.apply(input, src, out, dst);
            return;
        };
        let count = frames * usize::from(dst);
        let mapped = if self.channels == ChannelMap::Identity {
            &input[..count]
        } else {
            self.channels
                .apply(input, src, &mut self.mapped[..count], dst);
            &self.mapped[..count]
        };
        let produced = resampler
            .output_frames(frames)
            .expect("bounded output capacity");
        out.resize(produced * usize::from(dst), 0.0);
        resampler
            .process(mapped, out)
            .expect("whole frames and exact output size");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_geometry_is_a_straight_copy() {
        let mut converter = Converter::new(48_000, 2, 48_000, 2);
        assert!(converter.is_identity());
        let mut out = Vec::new();
        converter.convert(&[1.0, 2.0, 3.0, 4.0], &mut out);
        assert_eq!(out, vec![1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn mono_spreads_to_stereo_and_stereo_folds_to_mono() {
        let mut up = Converter::new(48_000, 1, 48_000, 2);
        let mut out = Vec::new();
        up.convert(&[1.0, -1.0], &mut out);
        assert_eq!(out, vec![1.0, 1.0, -1.0, -1.0]);

        let mut down = Converter::new(48_000, 2, 48_000, 1);
        down.convert(&[1.0, 0.0, 0.5, 0.5], &mut out);
        assert_eq!(out, vec![0.5, 0.5]);
    }

    #[test]
    fn upsampling_produces_the_expected_rate_ratio() {
        // 16 kHz to 48 kHz is the case that used to play back three times too
        // fast, because nothing converted at all.
        let mut converter = Converter::new(16_000, 1, 48_000, 1);
        let input: Vec<f32> = (0..160).map(|i| i as f32).collect();
        let mut out = Vec::new();
        converter.convert(&input, &mut out);
        // The very first buffer is a couple of samples short: there is no
        // previous frame to interpolate the tail against yet. The carried
        // position makes that up on the next call, which is what
        // `total_output_length_tracks_the_ratio_over_many_buffers` pins down.
        assert!(
            (out.len() as i64 - 480).abs() <= 4,
            "10 ms at 16 kHz should become ~480 samples at 48 kHz, got {}",
            out.len()
        );
    }

    #[test]
    fn downsampling_produces_the_expected_rate_ratio() {
        let mut converter = Converter::new(48_000, 1, 24_000, 1);
        let input: Vec<f32> = (0..480).map(|i| i as f32).collect();
        let mut out = Vec::new();
        converter.convert(&input, &mut out);
        assert!((out.len() as i64 - 240).abs() <= 2, "got {}", out.len());
    }

    #[test]
    fn a_ramp_stays_a_ramp_across_buffer_boundaries() {
        // Continuity across calls is the point of the carried state: a
        // per-buffer reset would put a step discontinuity — an audible click —
        // at every frame boundary.
        let mut converter = Converter::new(24_000, 1, 48_000, 1);
        let mut produced = Vec::new();
        let mut out = Vec::new();
        for block in 0..4 {
            let input: Vec<f32> = (0..240).map(|i| (block * 240 + i) as f32).collect();
            converter.convert(&input, &mut out);
            produced.extend_from_slice(&out);
        }
        // Every step of the output ramp should be about half an input step.
        for pair in produced.windows(2) {
            let delta = pair[1] - pair[0];
            assert!(
                (delta - 0.5).abs() < 0.01,
                "discontinuity of {delta} in the resampled ramp"
            );
        }
    }

    #[test]
    fn total_output_length_tracks_the_ratio_over_many_buffers() {
        // The fractional position must carry, or the stream slowly drifts.
        let mut converter = Converter::new(16_000, 1, 48_000, 1);
        let mut total = 0usize;
        let mut out = Vec::new();
        for _ in 0..100 {
            converter.convert(&vec![0.0; 160], &mut out);
            total += out.len();
        }
        assert!(
            (total as i64 - 48_000).abs() < 10,
            "100 buffers of 10 ms should be ~48000 samples, got {total}"
        );
    }

    /// Run `converter` over `blocks` inputs of `input_samples` and assert that
    /// neither the internal nor the destination buffer ever reallocates.
    /// Capacity growth is the observable proxy for a heap allocation on a
    /// path where allocating is the bug.
    fn assert_no_growth(
        converter: &mut Converter,
        out: &mut Vec<f32>,
        input_samples: usize,
        blocks: usize,
    ) {
        let mapped_capacity = converter.mapped.capacity();
        let out_capacity = out.capacity();
        let input = vec![0.25f32; input_samples];
        for block in 0..blocks {
            assert!(converter.try_convert_prepared(&input, out));
            assert_eq!(
                converter.mapped.capacity(),
                mapped_capacity,
                "internal buffer grew on block {block}"
            );
            assert_eq!(
                out.capacity(),
                out_capacity,
                "output buffer grew on block {block}"
            );
        }
    }

    #[test]
    fn prepared_buffers_do_not_grow_for_rate_expansion() {
        // 16 -> 48 kHz is the largest supported ratio, so it is the case that
        // would allocate first if the sizing arithmetic were short.
        let input_samples = 160;
        let mut converter = Converter::with_capacity(16_000, 1, 48_000, 1, input_samples);
        let mut out = Vec::with_capacity(converter.output_capacity_for(input_samples));
        assert_no_growth(&mut converter, &mut out, input_samples, 50);
    }

    #[test]
    fn prepared_buffers_do_not_grow_for_channel_expansion() {
        let input_samples = 480;
        let mut converter = Converter::with_capacity(48_000, 1, 48_000, 2, input_samples);
        let mut out = Vec::with_capacity(converter.output_capacity_for(input_samples));
        assert_no_growth(&mut converter, &mut out, input_samples, 50);
    }

    #[test]
    fn prepared_buffers_do_not_grow_for_combined_expansion() {
        // Mono 16 kHz in, stereo 48 kHz out: six output samples per input one.
        let input_samples = 160;
        let mut converter = Converter::with_capacity(16_000, 1, 48_000, 2, input_samples);
        let mut out = Vec::with_capacity(converter.output_capacity_for(input_samples));
        assert_no_growth(&mut converter, &mut out, input_samples, 50);
    }

    #[test]
    fn prepared_buffers_cover_every_negotiable_geometry_pair() {
        // The session-setup path sizes from one global maximum quantum; this
        // pins that the bound really does hold for every pair it can be
        // asked to serve, including the fractional 48 -> 24 and 24 -> 48 ones.
        let quantum = crate::MAX_REALTIME_QUANTUM_SAMPLES;
        for in_rate in crate::SAMPLE_RATES_HZ {
            for out_rate in crate::SAMPLE_RATES_HZ {
                for in_channels in [1u16, 2] {
                    for out_channels in [1u16, 2] {
                        let mut converter = Converter::with_capacity(
                            in_rate,
                            in_channels,
                            out_rate,
                            out_channels,
                            quantum,
                        );
                        if converter.is_identity() {
                            continue;
                        }
                        let mut out = Vec::with_capacity(converter.output_capacity_for(quantum));
                        // Also exercise short blocks: the carried fractional
                        // position is what makes an occasional block emit one
                        // frame more than the nominal ratio.
                        for samples in [quantum, quantum - in_channels as usize, quantum] {
                            assert_no_growth(&mut converter, &mut out, samples, 8);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn rejected_callback_does_not_advance_the_rate_converter() {
        let mut converter = Converter::with_capacity(16_000, 1, 48_000, 2, 2);
        let mut output = Vec::with_capacity(converter.output_capacity_for(10));
        assert!(converter.try_convert_prepared(&[0.0], &mut output));
        assert_eq!(output, [0.0, 0.0]);
        assert!(!converter.try_convert_prepared(&[8.0; 3], &mut output));
        assert!(output.is_empty());
        assert!(!converter.try_convert_prepared(&[7.0], &mut Vec::new()));
        assert!(converter.try_convert_prepared(&[3.0], &mut output));
        assert_eq!(output, [1.0, 1.0, 2.0, 2.0, 3.0, 3.0]);
    }

    #[test]
    fn fractional_rate_conversion_is_independent_of_packet_boundaries() {
        let mut whole = Converter::new(24_000, 2, 16_000, 1);
        let mut split = Converter::new(24_000, 2, 16_000, 1);
        let input: Vec<_> = (0..37).flat_map(|i| [i as f32, i as f32 + 2.0]).collect();
        let mut reference = Vec::new();
        whole.convert(&input, &mut reference);
        let mut packet = Vec::new();
        let mut combined = Vec::new();
        for block in input.chunks(10) {
            split.convert(block, &mut packet);
            combined.extend_from_slice(&packet);
        }
        assert_eq!(combined, reference);
        assert_eq!(combined.len(), 25);
        assert_eq!(combined[24], 37.0);
    }

    #[test]
    fn preparation_does_not_change_conversion_results() {
        let input: Vec<f32> = (0..160).map(|i| i as f32).collect();
        let mut plain = Converter::new(16_000, 1, 48_000, 2);
        let mut prepared = Converter::with_capacity(16_000, 1, 48_000, 2, 160);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for _ in 0..10 {
            plain.convert(&input, &mut a);
            prepared.convert(&input, &mut b);
            assert_eq!(a, b);
        }
    }
}
