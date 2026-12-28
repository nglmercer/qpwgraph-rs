use qpw_audio::resample::VariableResampler;

fn drain(resampler: &mut VariableResampler, input: &[f32], channels: usize) -> Vec<f32> {
    let mut output = vec![0.0; input.len() * 4 + 64];
    let converted = resampler.process(input, &mut output);
    output.truncate(converted.produced * channels);
    output
}

#[test]
fn matching_rates_are_reported_as_passthrough() {
    let resampler = VariableResampler::new(48_000, 48_000, 2);
    assert!(resampler.is_passthrough());
    assert_eq!(resampler.ratio(), 1.0);
}

#[test]
fn matching_rates_reproduce_the_input_frame_for_frame() {
    let mut resampler = VariableResampler::new(48_000, 48_000, 2);
    let input = [0.0, 1.0, 0.25, 0.75, 0.5, 0.5, 0.75, 0.25];
    let output = drain(&mut resampler, &input, 2);
    // The last frame has nothing to interpolate towards yet, so it is held
    // back rather than duplicated.
    assert_eq!(output, input[..6]);
}

#[test]
fn doubling_the_rate_puts_a_midpoint_between_every_pair_of_frames() {
    let mut resampler = VariableResampler::new(24_000, 48_000, 1);
    let output = drain(&mut resampler, &[0.0, 1.0, 0.0], 1);
    assert_eq!(output, vec![0.0, 0.5, 1.0, 0.5]);
}

#[test]
fn halving_the_rate_keeps_every_other_frame() {
    let mut resampler = VariableResampler::new(48_000, 24_000, 1);
    let output = drain(&mut resampler, &[0.0, 0.25, 0.5, 0.75, 1.0], 1);
    // The fifth frame is held back: it is the left-hand side of the next
    // interpolation and has nothing yet to interpolate towards.
    assert_eq!(output, vec![0.0, 0.5]);
}

#[test]
fn a_stream_split_into_blocks_converts_the_same_as_the_whole_stream() {
    let whole: Vec<f32> = (0..64).map(|n| n as f32 / 64.0).collect();
    let mut one_shot = VariableResampler::new(44_100, 48_000, 1);
    let expected = drain(&mut one_shot, &whole, 1);

    let mut blocked = VariableResampler::new(44_100, 48_000, 1);
    let mut staging: Vec<f32> = Vec::new();
    let mut actual = Vec::new();
    let mut output = vec![0.0; 256];
    for chunk in whole.chunks(7) {
        staging.extend_from_slice(chunk);
        let converted = blocked.process(&staging, &mut output);
        actual.extend_from_slice(&output[..converted.produced]);
        staging.drain(..converted.consumed);
    }
    // Phase and history carry across calls, so block boundaries are not
    // observable in the result.
    assert_eq!(actual, expected);
}

#[test]
fn drift_is_clamped_so_a_wild_error_term_cannot_shift_pitch() {
    let mut resampler = VariableResampler::new(48_000, 48_000, 2);
    resampler.set_drift(1.0);
    assert!((resampler.drift_ppm() - 200.0).abs() < 1e-9);
    resampler.set_drift(-1.0);
    assert!((resampler.drift_ppm() + 200.0).abs() < 1e-9);
}

#[test]
fn positive_drift_consumes_input_slightly_faster_than_nominal() {
    let mut resampler = VariableResampler::new(48_000, 48_000, 2);
    resampler.set_drift(0.0002);
    assert!(resampler.ratio() > 1.0);
    assert!(!resampler.is_passthrough());
}

#[test]
fn resetting_clears_the_phase_so_a_restart_does_not_smear_across_the_gap() {
    let mut resampler = VariableResampler::new(24_000, 48_000, 1);
    let before = drain(&mut resampler, &[0.0, 1.0, 0.0], 1);
    resampler.reset();
    let after = drain(&mut resampler, &[0.0, 1.0, 0.0], 1);
    assert_eq!(before, after);
}

#[test]
fn a_short_output_buffer_stops_early_and_reports_what_it_consumed() {
    let mut resampler = VariableResampler::new(48_000, 48_000, 2);
    let input = [1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 4.0, 4.0];
    let mut output = [0.0; 4];
    let converted = resampler.process(&input, &mut output);
    assert_eq!(converted.produced, 2);
    // Only the frames it is finished with are reported, so the caller
    // keeps the rest for the next call rather than dropping audio.
    assert_eq!(converted.consumed, 2);
    assert_eq!(output, [1.0, 1.0, 2.0, 2.0]);
}
