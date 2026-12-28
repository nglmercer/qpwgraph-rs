use super::*;
use crate::{allocations::assert_none, EffectPrepareRequest};

const STEREO: AudioSpec = AudioSpec {
    sample_rate: 48_000,
    channels: 2,
    max_frames: 512,
};

const EFFECTS: [(&str, &str, f32); 6] = [
    (GAIN_ID, "gain-db", -6.0),
    (HIGH_PASS_ID, "frequency-hz", 1_200.0),
    (LOW_PASS_ID, "frequency-hz", 500.0),
    (PARAMETRIC_EQ_ID, "gain-db", 6.0),
    (COMPRESSOR_ID, "attack-ms", 0.0),
    (LIMITER_ID, "ceiling-db", -6.0),
];

#[test]
fn catalog_round_trip_preserves_controls_and_resets_history() {
    let host = EffectHost::new();
    for (id, control, value) in EFFECTS {
        let mut effect = host.create(id).unwrap();
        assert_eq!(effect.process(&mut [], 0), Err(EffectError::NotPrepared));
        effect.set_parameter(control, value).unwrap();
        effect.prepare(STEREO).unwrap();
        let source = [1.0, -0.5, 0.01, -0.02];
        let mut expected = source;
        assert_none(|| effect.process(&mut expected, 2)).unwrap();
        assert_ne!(expected, source, "{id}");
        effect.reset();
        let mut repeated = source;
        assert_none(|| effect.process(&mut repeated, 2)).unwrap();
        assert_eq!(repeated, expected, "{id}");

        let mut restored = EffectHost::new()
            .prepare_instance(EffectPrepareRequest {
                effect_id: id.into(),
                module_path: None,
                spec: STEREO,
                parameters: [(control.to_owned(), value)].into_iter().collect(),
                cancellation: Default::default(),
            })
            .unwrap()
            .processor;
        let mut actual = source;
        assert_none(|| restored.process(&mut actual, 2)).unwrap();
        assert_eq!(actual, expected, "{id}");
    }
}

#[test]
fn every_advertised_control_accepts_its_range() {
    let host = EffectHost::new();
    let catalog = host.descriptors();
    for (id, _, _) in EFFECTS {
        let descriptor = catalog.iter().find(|d| d.id == id).unwrap();
        let mut effect = host.create(id).unwrap();
        effect.prepare(STEREO).unwrap();
        for parameter in &descriptor.parameters {
            for value in [parameter.minimum, parameter.maximum, parameter.default] {
                effect.set_parameter(&parameter.id, value).unwrap();
                let mut signal = [0.2, -0.3, 0.0, 0.0];
                assert_none(|| effect.process(&mut signal, 2)).unwrap();
                assert!(signal.iter().all(|s| s.is_finite()));
            }
        }
    }
}

#[test]
fn bypass_is_transparent_and_validation_precedes_processing() {
    let host = EffectHost::new();
    for (id, control, _) in EFFECTS {
        let mut effect = host.create(id).unwrap();
        effect.prepare(STEREO).unwrap();
        assert!(matches!(
            effect.set_parameter(control, f32::NAN),
            Err(EffectError::InvalidParameter { .. })
        ));
        assert!(matches!(
            effect.set_parameter("unknown", 0.0),
            Err(EffectError::UnsupportedParameter(_))
        ));
        effect.set_parameter("bypass", 1.0).unwrap();
        let mut signal = [2.0, -1.5, f32::NAN, f32::INFINITY];
        assert_none(|| effect.process(&mut signal, 2)).unwrap();
        assert_eq!(signal, [2.0, -1.5, 0.0, 0.0]);
        effect.set_parameter("bypass", 0.0).unwrap();
        assert!(matches!(
            assert_none(|| effect.process(&mut signal, 3)),
            Err(EffectError::InvalidBufferLength { .. })
        ));
        assert!(matches!(
            assert_none(|| effect.process(&mut signal, 513)),
            Err(EffectError::FrameLimitExceeded { .. })
        ));
        assert_eq!(signal, [2.0, -1.5, 0.0, 0.0]);
    }
}

#[test]
fn cutoffs_follow_the_device_rate_without_overwriting_the_requested_value() {
    let host = EffectHost::new();
    for (id, dc) in [(HIGH_PASS_ID, 0.0), (LOW_PASS_ID, 1.0)] {
        let mut effect = host.create(id).unwrap();
        effect.set_parameter("frequency-hz", 12_000.0).unwrap();
        effect
            .prepare(AudioSpec {
                sample_rate: 16_000,
                ..STEREO
            })
            .unwrap();
        effect.process(&mut [1.0; 4], 2).unwrap();
        effect.prepare(STEREO).unwrap();
        let mut signal = [1.0; 1024];
        effect.process(&mut signal, 512).unwrap();
        // At Fs/4 both Butterworth filters have the same first coefficient.
        let first = 1.0 - std::f32::consts::FRAC_1_SQRT_2;
        assert!((signal[0] - first).abs() < 1e-6);
        assert!((signal[1023] - dc).abs() < 1e-6);
    }
}

#[test]
fn dynamics_and_gain_use_the_advertised_decibel_scale() {
    let host = EffectHost::new();
    for (id, parameter) in [
        (GAIN_ID, "gain-db"),
        (LIMITER_ID, "ceiling-db"),
        (COMPRESSOR_ID, "threshold-db"),
    ] {
        let mut effect = host.create(id).unwrap();
        effect.prepare(STEREO).unwrap();
        if id == COMPRESSOR_ID {
            effect.set_parameter("ratio", 2.0).unwrap();
            effect.set_parameter("attack-ms", 0.0).unwrap();
            effect.set_parameter(parameter, -12.0).unwrap();
        } else {
            effect.set_parameter(parameter, -6.0).unwrap();
        }
        let mut block = [1.0, -0.5];
        assert_none(|| effect.process(&mut block, 1)).unwrap();
        assert!((qpw_dsp::rms_db(&block[..1]) + 6.0).abs() < 0.001, "{id}");
        assert_eq!(block[1], -block[0] * 0.5);
    }
}

#[test]
fn parametric_eq_boosts_the_selected_frequency() {
    let mut effect = EffectHost::new().create(PARAMETRIC_EQ_ID).unwrap();
    effect
        .prepare(AudioSpec {
            channels: 1,
            ..STEREO
        })
        .unwrap();
    effect.set_parameter("frequency-hz", 12_000.0).unwrap();
    effect.set_parameter("q", 2.0).unwrap();
    effect.set_parameter("gain-db", 9.0).unwrap();
    let mut tone = [0.25, 0.0, -0.25, 0.0].repeat(100);
    let level = qpw_dsp::rms_db(&tone);
    assert_none(|| effect.process(&mut tone, 400)).unwrap();
    assert!((qpw_dsp::rms_db(&tone[200..]) - level - 9.0).abs() < 0.001);
}
