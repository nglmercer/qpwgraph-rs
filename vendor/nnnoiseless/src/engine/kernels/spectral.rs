//! Fixed-size radix-2 transforms for real analysis and complex synthesis.
use std::ops::{Add, Mul, Sub};

/// Analysis and synthesis transform length.
pub const N: usize = 1024;
/// Real and imaginary components in interleaved order.
pub type Pair<T> = [T; 2];

/// In-place transform with precomputed roots of unity.
pub struct Fft<T> {
    roots: Vec<Pair<T>>,
    /// Bit-reversed input, replaced by natural-order output.
    pub data: Vec<Pair<T>>,
}

impl<T> Fft<T>
where
    T: Copy + Default + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    /// Allocate the work buffer for the supplied twiddles.
    fn new(roots: Vec<Pair<T>>) -> Self {
        Self {
            roots,
            data: vec![[T::default(); 2]; N],
        }
    }

    /// Iterative radix-2 DIT. The caller supplies bit-reversed input.
    pub fn transform(&mut self) {
        let mut half = 1;
        while half < N {
            let stride = N / (half * 2);
            for group in self.data.chunks_exact_mut(half * 2) {
                let (lo, hi) = group.split_at_mut(half);
                for (i, (a, b)) in lo.iter_mut().zip(hi).enumerate() {
                    let [c, s] = self.roots[i * stride];
                    let r = b[0] * c - b[1] * s;
                    let j = b[0] * s + b[1] * c;
                    *b = [a[0] - r, a[1] - j];
                    *a = [a[0] + r, a[1] + j];
                }
            }
            half *= 2;
        }
    }
}

#[cfg(not(all(
    target_arch = "wasm32",
    target_feature = "simd128",
    not(feature = "reference")
)))]
/// Single-precision synthesis transform.
pub type Inverse = Fft<f32>;

#[cfg(all(
    target_arch = "wasm32",
    target_feature = "simd128",
    not(feature = "reference")
))]
pub use inverse::Inverse;

#[cfg(all(
    target_arch = "wasm32",
    target_feature = "simd128",
    not(feature = "reference")
))]
mod inverse {
    use super::super::wasm_simd::{read4, write4};
    use super::{Pair, N};
    use std::arch::wasm32::*;

    /// Paired complex butterflies for SIMD synthesis.
    pub struct Inverse {
        /// Input after the first butterfly, replaced by natural-order output.
        pub data: Vec<Pair<f32>>,
        roots: Vec<[v128; 2]>,
    }

    impl Inverse {
        pub(super) fn new(inverse: Vec<Pair<f32>>) -> Self {
            // Store twiddles in stage order for two interleaved complex pairs.
            let mut roots = Vec::with_capacity(N / 2 - 1);
            let mut half = 2;
            while half < N {
                let stride = N / (2 * half);
                for i in (0..half).step_by(2) {
                    let [c, s] = inverse[i * stride];
                    let [d, t] = inverse[(i + 1) * stride];
                    roots.push([f32x4(c, c, d, d), f32x4(-s, s, -t, t)]);
                }
                half *= 2;
            }
            Self {
                roots,
                data: vec![[0.; 2]; N],
            }
        }

        /// Complete the inverse transform from the second stage onwards.
        pub fn transform(&mut self) {
            // Input preparation already performed the half=1 butterflies.
            let mut half = 2;
            let mut roots = &self.roots[..];
            while half < N {
                let (stage, rest) = roots.split_at(half / 2);
                roots = rest;
                for group in self.data.chunks_exact_mut(2 * half) {
                    let (lo, hi) = group.split_at_mut(half);
                    let lo = lo.as_flattened_mut().as_chunks_mut::<4>().0;
                    let hi = hi.as_flattened_mut().as_chunks_mut::<4>().0;
                    for ((a, b), &[cos, sin]) in lo.iter_mut().zip(hi).zip(stage) {
                        let x = read4(a);
                        let y = read4(b);
                        let swapped = i32x4_shuffle::<1, 0, 3, 2>(y, y);
                        let z = f32x4_add(f32x4_mul(y, cos), f32x4_mul(swapped, sin));
                        write4(a, f32x4_add(x, z));
                        write4(b, f32x4_sub(x, z));
                    }
                }
                half *= 2;
            }
        }
    }
}

/// Return the bit-reversed index for this transform length.
pub fn reversed(i: usize) -> usize {
    i.reverse_bits() >> (usize::BITS - N.ilog2())
}

/// Build the double-precision forward and single-precision inverse transforms.
pub fn transforms() -> (Fft<f64>, Inverse) {
    let roots: Vec<_> = (0..N / 2)
        .map(|i| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / N as f64).sin_cos();
            [c, -s]
        })
        .collect();
    let inverse = roots.iter().map(|&[c, s]| [c as f32, -s as f32]).collect();
    (Fft::new(roots), Inverse::new(inverse))
}
