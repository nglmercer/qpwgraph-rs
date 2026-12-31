//! Recurrent frequency blocks and four-head attention in the student exports.
#[cfg(any(
    test,
    all(
        not(feature = "reference"),
        any(
            target_arch = "x86_64",
            all(target_arch = "wasm32", target_feature = "simd128")
        )
    )
))]
use super::D;
use super::{gemm, onnx::Weights, transpose};
use std::io;

const HEADS: usize = 4;
#[cfg(any(
    test,
    all(
        target_arch = "wasm32",
        target_feature = "simd128",
        not(feature = "reference")
    )
))]
const WIDTH: usize = D / HEADS;
#[cfg(any(
    test,
    all(
        target_arch = "wasm32",
        target_feature = "simd128",
        not(feature = "reference")
    )
))]
const STRIDE: usize = 24; // V rows padded to a multiple of 8 lanes

pub(super) struct Block {
    input: Vec<f32>,
    recurrent: Vec<f32>,
    bias: Vec<f32>,
    rnn_fc: Vec<f32>,
    rnn_bias: Vec<f32>,
    position: Option<Vec<f32>>,
    qkv: Vec<f32>,
    scale: f32,
    attn_fc: Vec<f32>,
    attn_bias: Vec<f32>,
}

pub(super) struct Workspace {
    gates: Vec<f32>,
    rec: Vec<f32>,
    linear: Vec<f32>,
    q: Vec<f32>,
    kt: Vec<f32>,
    v: Vec<f32>,
    scores: Vec<f32>,
    head: Vec<f32>,
    merged: Vec<f32>,
}
impl Workspace {
    /// Scratch shared by all blocks. Pad V to complete SIMD lanes.
    pub fn new(f: usize, d: usize) -> Self {
        let width = d / HEADS;
        let stride = width.next_multiple_of(8);
        Self {
            gates: vec![0.; f * 3 * d],
            rec: vec![0.; f * 3 * d],
            linear: vec![0.; f * d],
            q: vec![0.; f * width],
            kt: vec![0.; f * width],
            v: vec![0.; f * stride],
            scores: vec![0.; f * f],
            head: vec![0.; f * stride],
            merged: vec![0.; f * d],
        }
    }

    fn pack_head(&mut self, head: usize, scale: f32, f: usize, d: usize) {
        #[cfg(all(
            target_arch = "wasm32",
            target_feature = "simd128",
            not(feature = "reference")
        ))]
        if d == D {
            return self.pack_i10(head, scale);
        }
        let width = d / HEADS;
        let stride = width.next_multiple_of(8);
        for (i, row) in self.gates.chunks_exact(3 * d).enumerate() {
            let p = &row[head * 3 * width..][..3 * width];
            for j in 0..width {
                self.q[i * width + j] = p[j] * scale;
                self.kt[j * f + i] = p[width + j] * scale;
            }
            self.v[i * stride..i * stride + width].copy_from_slice(&p[2 * width..]);
        }
    }

    #[cfg(all(
        target_arch = "wasm32",
        target_feature = "simd128",
        not(feature = "reference")
    ))]
    fn pack_i10(&mut self, head: usize, scale: f32) {
        use super::wasm_simd::{read4, transpose4, write4};
        use std::arch::wasm32::{f32x4_mul, f32x4_splat};

        let factor = f32x4_splat(scale);
        let start = head * 3 * WIDTH;
        let rows = self.gates.as_chunks::<{ 3 * D }>().0;
        for i in (0..D).step_by(4) {
            let group = &rows[i..i + 4];
            // Transpose K in 4x4 tiles. Q and K each have two trailing lanes.
            for j in (0..WIDTH - 2).step_by(4) {
                let keys = std::array::from_fn(|r| {
                    let p = &group[r][start + j..];
                    let dst = (i + r) * WIDTH + j;
                    write4(&mut self.q[dst..], f32x4_mul(read4(p), factor));
                    f32x4_mul(read4(&p[WIDTH..]), factor)
                });
                for (r, key) in transpose4(keys).into_iter().enumerate() {
                    write4(&mut self.kt[(j + r) * D + i..], key);
                }
            }
            for (r, row) in group.iter().enumerate() {
                let p = &row[start..];
                let dst = i + r;
                for j in WIDTH - 2..WIDTH {
                    self.q[dst * WIDTH + j] = p[j] * scale;
                    self.kt[j * D + dst] = p[WIDTH + j] * scale;
                }
                self.v[dst * STRIDE..dst * STRIDE + WIDTH]
                    .copy_from_slice(&p[2 * WIDTH..3 * WIDTH]);
            }
        }
    }
}

#[inline]
pub(super) fn sigmoid(x: f32) -> f32 {
    1. / (1. + (-x).exp())
}

fn softmax(scores: &mut [f32], f: usize) {
    #[cfg(all(target_arch = "x86_64", not(feature = "reference")))]
    if f == D && is_x86_feature_detected!("avx512f") {
        // SAFETY: AVX-512F is available and the kernel checks its input sizes.
        return unsafe { super::simd::softmax(scores) };
    }
    #[cfg(all(
        target_arch = "wasm32",
        target_feature = "simd128",
        not(feature = "reference")
    ))]
    // SAFETY: simd128 is enabled and the kernel checks its input sizes.
    if f == D {
        return unsafe { super::wasm_simd::softmax(scores) };
    }
    for row in scores.chunks_exact_mut(f) {
        let max = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut sum = 0.;
        for x in &mut *row {
            *x = (*x - max).exp();
            sum += *x
        }
        let scale = 1. / sum;
        for x in row {
            *x *= scale
        }
    }
}

fn gru(h: &mut [f32], gates: &[f32], rec: &[f32], b: &[f32], d: usize) {
    #[cfg(all(target_arch = "x86_64", not(feature = "reference")))]
    if d == D && is_x86_feature_detected!("avx512f") {
        // SAFETY: AVX-512F is available and the kernel checks its input sizes.
        return unsafe { super::simd::gru(h, gates, rec, b) };
    }
    #[cfg(all(
        target_arch = "wasm32",
        target_feature = "simd128",
        not(feature = "reference")
    ))]
    // SAFETY: simd128 is enabled and the kernel checks its input sizes.
    if d == D {
        return unsafe { super::wasm_simd::gru(h, gates, rec, b) };
    }
    // layout=0, T=1, one batch element per frequency. Gate order z,r,h.
    for ((state, x), r) in h
        .chunks_exact_mut(d)
        .zip(gates.chunks_exact(3 * d))
        .zip(rec.chunks_exact(3 * d))
    {
        for j in 0..d {
            let z = sigmoid(x[j] + r[j] + (b[j] + b[3 * d + j]));
            let reset = sigmoid(x[d + j] + r[d + j] + (b[d + j] + b[4 * d + j]));
            let candidate =
                (x[2 * d + j] + reset * (r[2 * d + j] + b[5 * d + j]) + b[2 * d + j]).tanh();
            state[j] = (1. - z) * candidate + z * state[j];
        }
    }
}

impl Block {
    /// Resolve the export-specific initializer IDs for block i.
    pub fn load(w: &mut Weights, i: usize, scale: f32, plan: super::Plan) -> io::Result<Self> {
        let (f, d) = (plan.freq, plan.hidden);
        let [wi, ri, bi, fc, att, out] = [
            [89, 90, 106, 126, 133, 212],
            [235, 236, 252, 270, 277, 353],
            [376, 377, 393, 411, 418, 494],
            [517, 518, 534, 552, 559, 635],
        ][i]
            .map(|id| id - (3 - plan.depth));
        let mut matrix = |id| -> io::Result<Vec<f32>> {
            let mut dst = vec![0.; d * 3 * d];
            transpose(&w.get(&format!("val_{id}"), &[1, 3 * d, d])?, &mut dst, d);
            Ok(dst)
        };
        Ok(Self {
            input: matrix(wi)?,
            recurrent: matrix(ri)?,
            bias: w.get(&format!("val_{bi}"), &[1, 6 * d])?,
            rnn_fc: w.get(&format!("val_{fc}"), &[d, d])?,
            rnn_bias: w.get(&format!("model.rf_block.{i}.rnn_fc.bias"), &[d])?,
            position: if i == 0 {
                Some(w.get("model.rf_block.0.pe", &[f, d])?)
            } else {
                None
            },
            qkv: w.get(&format!("val_{att}"), &[d, 3 * d])?,
            scale,
            attn_fc: w.get(&format!("val_{out}"), &[d, d])?,
            attn_bias: w.get(&format!("model.rf_block.{i}.attn_fc.bias"), &[d])?,
        })
    }

    /// Update the temporal state and add both residual projections in place.
    pub fn apply(&self, x: &mut [f32], h: &mut [f32], w: &mut Workspace) {
        let d = self.rnn_bias.len();
        let f = x.len() / d;
        let width = d / HEADS;
        let stride = width.next_multiple_of(8);
        gemm(x, &self.input, &mut w.gates, d);
        gemm(h, &self.recurrent, &mut w.rec, d);
        gru(h, &w.gates, &w.rec, &self.bias, d);
        gemm(h, &self.rnn_fc, &mut w.linear, d);
        residual(x, &w.linear, &self.rnn_bias);
        if let Some(pe) = &self.position {
            for (v, &p) in x.iter_mut().zip(pe) {
                *v += p
            }
        }

        // Reuse the input gate buffer for [frequency, head, Q|K|V, component].
        gemm(x, &self.qkv, &mut w.gates, d);
        for head in 0..HEADS {
            w.pack_head(head, self.scale, f, d);
            gemm(&w.q, &w.kt, &mut w.scores, width);
            softmax(&mut w.scores, f);
            gemm(&w.scores, &w.v, &mut w.head, f);
            for i in 0..f {
                let dst = i * d + head * width;
                w.merged[dst..dst + width].copy_from_slice(&w.head[i * stride..i * stride + width]);
            }
        }
        gemm(&w.merged, &self.attn_fc, &mut w.linear, d);
        residual(x, &w.linear, &self.attn_bias);
    }
}

fn residual(x: &mut [f32], linear: &[f32], bias: &[f32]) {
    let d = bias.len();
    for (row, y) in x.chunks_exact_mut(d).zip(linear.chunks_exact(d)) {
        for i in 0..d {
            row[i] += y[i] + bias[i]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_packing_scales_q_and_kt_and_keeps_v_padding_zero() {
        let mut w = Workspace::new(D, D);
        for (i, v) in w.gates.iter_mut().enumerate() {
            *v = i as f32 + 1.;
        }
        for head in 0..HEADS {
            w.pack_head(head, 0.25, D, D);
            for i in 0..D {
                let base = i * 3 * D + head * 3 * WIDTH;
                for j in 0..WIDTH {
                    assert_eq!(w.q[i * WIDTH + j], w.gates[base + j] * 0.25);
                    assert_eq!(w.kt[j * D + i], w.gates[base + WIDTH + j] * 0.25);
                    assert_eq!(w.v[i * STRIDE + j], w.gates[base + 2 * WIDTH + j]);
                }
                assert!(w.v[i * STRIDE + WIDTH..(i + 1) * STRIDE]
                    .iter()
                    .all(|&v| v == 0.));
            }
        }
    }

    #[test]
    fn reset_includes_recurrent_bias_and_excludes_input_bias() {
        let mut state = vec![0.25; D * D];
        let mut inputs = vec![0.; 3 * D * D];
        let mut rec = inputs.clone();
        let mut bias = vec![0.; 6 * D];
        // Last component of last row also exercises SIMD masks.
        let j = D - 1;
        let last = (D - 1) * 3 * D + j;
        inputs[last] = 3f32.ln(); // z=0.75
        rec[last + D] = -3f32.ln(); // r=0.25
        rec[last + 2 * D] = 0.5;
        bias[2 * D + j] = 0.5;
        bias[5 * D + j] = 1.5;
        gru(&mut state, &inputs, &rec, &bias, D);
        assert!((state[D * D - 1] - (0.75 * 0.25 + 0.25 * 1f32.tanh())).abs() < 2e-7);
        assert_eq!(state[0], 0.125);
    }

    #[test]
    fn softmax_is_stable_and_row_local() {
        let mut scores = [-1000.; 2 * D];
        scores[D - 1] = 1000.;
        softmax(&mut scores, D);
        assert_eq!(scores[D - 1], 1.);
        assert_eq!(scores[0], 0.);
        assert!(scores[D..].iter().all(|&v| (v - 1. / 72.).abs() < 1e-8));
    }
}
