//! Windowing, power-law compression, encoder layout and overlap-add for FastEnhancer.
use super::super::kernels::spectral::{reversed, transforms, Fft, Inverse, Pair, N};
use super::{onnx::Weights, State, DELAY_SAMPLES, HOP};
use std::io;

const _: () = assert!(N == DELAY_SAMPLES + HOP);
const BINS: usize = N / 2;

pub(super) struct Spectral {
    analysis: Fft<f64>,
    synthesis: Inverse,
    window: Vec<f32>,
    window_inv: Vec<f32>,
    bins: Vec<Pair<f32>>,
    floor: f32,
    compress: f32,
    expand: f32,
    scale: f32,
    divisor: f32,
}

impl Spectral {
    /// Resolve both windows and the scalar constants used by the exported DFTs.
    pub fn load(w: &mut Weights, exponent: &str) -> io::Result<Self> {
        let (analysis, synthesis) = transforms();
        Ok(Self {
            analysis,
            synthesis,
            window: w.get("model.stft.window", &[N])?,
            window_inv: w.get("model.stft.window_istft", &[N])?,
            bins: vec![[0.; 2]; BINS],
            floor: w.get("val_35", &[])?[0],
            compress: w.get("val_36", &[])?[0],
            expand: w.get(exponent, &[])?[0],
            scale: w.get("scalar_tensor_default", &[])?[0],
            divisor: w.get("scalar_tensor_default_1", &[])?[0],
        })
    }

    /// Fold Pad, Reshape and Transpose into the im2col for enc_pre.
    pub fn analyze(&mut self, state: &mut State, input: &[f32], cols: &mut [f32]) {
        for (i, (&sample, &win)) in state
            .history
            .iter()
            .chain(input)
            .zip(&self.window)
            .enumerate()
        {
            self.analysis.data[reversed(i)] = [f64::from(sample * win), 0.];
        }
        let hop = input.len();
        let delay = state.history.len();
        state.history.copy_within(hop.., 0);
        state.history[delay - hop..].copy_from_slice(input);
        self.analysis.transform();
        for (bin, &[r, j]) in self.bins.iter_mut().zip(&self.analysis.data) {
            let (r, j) = (r as f32, j as f32);
            let gain = (r * r + j * j).sqrt().max(self.floor).powf(self.compress);
            *bin = [r * gain, j * gain];
        }
        for ch in 0..8 {
            for tap in 0..2 {
                let row = (ch * 2 + tap) * 128;
                for i in 0..128 {
                    let padded = 4 * (i + tap) + ch / 2;
                    cols[row + i] = if (2..514).contains(&padded) {
                        self.bins[padded - 2][ch % 2]
                    } else {
                        0.
                    };
                }
            }
        }
    }

    /// Nyquist and all negative-frequency bins are zero.
    pub fn synthesize(&mut self, state: &mut State, mask: &[f32], out: &mut [f32]) {
        #[cfg(not(all(
            target_arch = "wasm32",
            target_feature = "simd128",
            not(feature = "reference")
        )))]
        self.synthesis.data.fill([0.; 2]);
        for (k, &[r, j]) in self.bins.iter().enumerate() {
            let x = r * mask[k] - j * mask[k + BINS];
            let y = r * mask[k + BINS] + j * mask[k];
            let gain = (x * x + y * y).sqrt().powf(self.expand);
            let i = reversed(k);
            let value = [x * gain, y * gain];
            self.synthesis.data[i] = value;
            // Bit reversal puts the zero upper half at odd indices. The
            // first butterfly against zero produces two identical values.
            #[cfg(all(
                target_arch = "wasm32",
                target_feature = "simd128",
                not(feature = "reference")
            ))]
            {
                self.synthesis.data[i + 1] = value;
            }
        }
        let dc = self.synthesis.data[0][0] / self.divisor;
        self.synthesis.transform();
        // Both ScatterNDs overwrite the same prefix. Read old overlap before
        // writing the new tail (its destination is always HOP samples earlier).
        #[cfg(all(
            target_arch = "wasm32",
            target_feature = "simd128",
            not(feature = "reference")
        ))]
        {
            use super::wasm_simd::{read4, write4};
            use std::arch::wasm32::*;
            let scale = f32x4_splat(self.scale / N as f32);
            let dc = f32x4_splat(dc);
            for (block, src) in self
                .synthesis
                .data
                .as_flattened()
                .as_chunks::<8>()
                .0
                .iter()
                .enumerate()
            {
                let i = block * 4;
                let real = i32x4_shuffle::<0, 2, 4, 6>(read4(src), read4(&src[4..]));
                let x = f32x4_sub(f32x4_mul(real, scale), dc);
                let mut y = f32x4_mul(x, read4(&self.window_inv[i..]));
                if i < state.overlap.len() {
                    y = f32x4_add(y, read4(&state.overlap[i..]));
                }
                if i < out.len() {
                    write4(&mut out[i..], y);
                } else {
                    write4(&mut state.overlap[i - out.len()..], y);
                }
            }
        }
        #[cfg(not(all(
            target_arch = "wasm32",
            target_feature = "simd128",
            not(feature = "reference")
        )))]
        for (i, (&[r, _], &win)) in self.synthesis.data.iter().zip(&self.window_inv).enumerate() {
            let mut y = (r / (N as f32) * self.scale - dc) * win;
            if i < state.overlap.len() {
                y += state.overlap[i]
            }
            if i < out.len() {
                out[i] = y
            } else {
                state.overlap[i - out.len()] = y
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_mask_restores_impulse_without_nyquist() {
        let (analysis, synthesis) = transforms();
        let mut spectral = Spectral {
            analysis,
            synthesis,
            window: vec![1.; N],
            window_inv: vec![1.; N],
            bins: vec![[0.; 2]; BINS],
            floor: 1e-5,
            compress: -0.7,
            expand: 2.3333333,
            scale: 2.,
            divisor: N as f32,
        };
        let mut state = State::default();
        state.history[3] = 1.;
        state.overlap.fill(0.5);
        let mut cols = [0.; 16 * 128];
        spectral.analyze(&mut state, &[0.; HOP], &mut cols);
        let mut mask = [0.; N];
        mask[..BINS].fill(1.);
        let mut out = [0.; HOP];
        spectral.synthesize(&mut state, &mask, &mut out);
        for (i, &v) in out.iter().chain(&state.overlap).enumerate() {
            // The missing Nyquist coefficient of the impulse at index 3 is -1.
            let impulse = if i == 3 { 1. } else { 0. };
            let nyquist = if i.is_multiple_of(2) { -1. } else { 1. } / N as f32;
            let previous = if i < state.overlap.len() { 0.5 } else { 0. };
            assert!(
                (v - (impulse - nyquist + previous)).abs() < 5e-7,
                "index {i}"
            );
        }
    }
}
