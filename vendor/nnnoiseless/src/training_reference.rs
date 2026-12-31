//! Exercise the private recurrent state directly without exposing a training API.
use super::{RnnModel, RnnState};
use std::borrow::Cow;
use std::io::{BufWriter, Write};

#[test]
#[ignore = "requires a feature cache from the nnnoiseless-training repo and NNN_MODEL"]
fn predict_cache() {
    let bytes = std::fs::read(std::env::var("NNN_MODEL").unwrap()).unwrap();
    let model = RnnModel::from_bytes(&bytes).expect("invalid model");
    if bytes.starts_with(b"NNNM") {
        assert_eq!(model.to_bytes(), bytes);
    }
    let output = std::env::var("NNN_OUTPUT_DIR").unwrap_or_else(|_| "cache".into());
    let input = std::env::var("NNN_CACHE_DIR").unwrap_or_else(|_| "cache".into());
    let selected = std::env::var("NNN_SPLIT").ok();
    for split in ["val", "test"] {
        if selected.as_deref().is_some_and(|s| s != split) {
            continue;
        }
        let path = format!("{input}/{split}");
        let data = std::fs::read(format!("{path}.f32")).unwrap();
        assert_eq!(data.len() % (65 * 4 * 2000), 0);
        let file = std::fs::File::create(format!("{output}/{split}.pred")).unwrap();
        let mut out = BufWriter::new(file);
        let mut net = RnnState::new(Cow::Borrowed(&model));
        for seq in data.as_chunks::<{ 65 * 4 * 2000 }>().0 {
            net.reset();
            for frame in seq.as_chunks::<{ 65 * 4 }>().0 {
                let value = |i: usize| f32::from_le_bytes(frame[i * 4..][..4].try_into().unwrap());
                let features: [f32; 42] = std::array::from_fn(value);
                let mut gains = [0.; 22];
                let mut vad = [0.];
                if value(64) >= 0. {
                    net.compute(&mut gains, &mut vad, &features);
                }
                for x in gains.into_iter().chain(vad) {
                    assert!(x.is_finite());
                    out.write_all(&x.to_le_bytes()).unwrap();
                }
            }
        }
        out.flush().unwrap();
    }
}
