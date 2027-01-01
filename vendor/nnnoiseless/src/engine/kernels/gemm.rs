//! SGEMM for the fixed row-major shapes in the student plans. Each SIMD lane accumulates
//! one output in increasing K order. No horizontal reduction or temporary C.

/// Convolution weights occupy the left operand. On wasm, group six output
/// channels per tap so each inner iteration broadcasts six adjacent floats.
pub struct ConvWeights {
    data: Vec<f32>,
    k: usize,
}

impl ConvWeights {
    /// Pack the left matrix once at load time when SIMD convolution needs it.
    pub fn new(data: Vec<f32>, k: usize) -> Self {
        #[cfg(all(
            target_arch = "wasm32",
            target_feature = "simd128",
            not(feature = "reference")
        ))]
        let data = {
            // The smaller exports have projections without complete SIMD tiles.
            if !(data.len() / k).is_multiple_of(6) {
                return Self { data, k };
            }
            let mut packed = vec![0.; data.len()];
            for (src, dst) in data.chunks_exact(6 * k).zip(packed.chunks_exact_mut(6 * k)) {
                super::transpose(src, dst, k);
            }
            packed
        };
        Self { data, k }
    }

    /// TAPS is 1 for ordinary matrices (including pre-lowered inputs).
    /// TAPS=3 consumes one padded input row per channel on wasm.
    pub fn apply<const TAPS: usize>(&self, x: &[f32], out: &mut [f32]) {
        #[cfg(all(
            target_arch = "wasm32",
            target_feature = "simd128",
            not(feature = "reference")
        ))]
        {
            assert!(TAPS == 1 || TAPS == 3);
            let channels = self.k / TAPS;
            let rows = self.data.len() / self.k;
            let n = out.len() / rows;
            if !rows.is_multiple_of(6) {
                if TAPS == 1 {
                    return gemm(&self.data, x, out, self.k);
                }
                // Unpacked width-three convolution for non-tiled channel counts.
                for (weights, row) in self.data.chunks_exact(self.k).zip(out.chunks_exact_mut(n)) {
                    row.fill(0.);
                    for (i, &weight) in weights.iter().enumerate() {
                        let start = (i / TAPS) * (n + TAPS - 1) + i % TAPS;
                        for (v, &sample) in row.iter_mut().zip(&x[start..]) {
                            *v += weight * sample;
                        }
                    }
                }
                return;
            }
            assert_eq!(self.k, channels * TAPS);
            assert_eq!(channels.checked_mul(n + TAPS - 1), Some(x.len()));
            assert!(n.is_multiple_of(4) && out.len() == rows * n);
            // SAFETY: new packs complete six-row tiles. The TAPS-1 extra
            // elements per input row cover the last shifted vector load.
            unsafe { wasm::wide::<true, TAPS>(&self.data, x, out, self.k, n) }
        }
        #[cfg(not(all(
            target_arch = "wasm32",
            target_feature = "simd128",
            not(feature = "reference")
        )))]
        gemm(&self.data, x, out, self.k)
    }
}

/// Multiply row-major M×K and K×N matrices, overwriting all M×N outputs.
pub fn gemm(a: &[f32], b: &[f32], c: &mut [f32], k: usize) {
    let (m, n) = (a.len() / k, b.len() / k);
    assert!(a.len() == m * k && b.len() == k * n && c.len() == m.checked_mul(n).unwrap());
    #[cfg(all(target_arch = "x86_64", not(feature = "reference")))]
    if n.is_multiple_of(8)
        && m >= 6
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("avx2")
    {
        // Small has 64 channels. Use the same SIMD kernel for the first
        // 60 rows and leave only the partial tile to the scalar path.
        let tiled = m - m % 6;
        let (lhs, tail) = a.split_at(tiled * k);
        let (dst, rest) = c.split_at_mut(tiled * n);
        // SAFETY: complete six-row tiles and vectors, CPU features checked above.
        unsafe {
            if is_x86_feature_detected!("avx512f") {
                x86::wide(lhs, b, dst, k, n);
            } else {
                x86::narrow(lhs, b, dst, k, n);
            }
        }
        if !tail.is_empty() {
            scalar(tail, b, rest, k, n);
        }
        return;
    }
    #[cfg(all(
        target_arch = "wasm32",
        target_feature = "simd128",
        not(feature = "reference")
    ))]
    if n.is_multiple_of(4) && m.is_multiple_of(6) {
        // SAFETY: dimensions checked above; simd128 intrinsics are safe to
        // execute on wasm32 with the simd128 target feature enabled.
        return unsafe { wasm::wide::<false, 1>(a, b, c, k, n) };
    }
    scalar(a, b, c, k, n);
}

#[cfg(all(
    target_arch = "wasm32",
    target_feature = "simd128",
    not(feature = "reference")
))]
pub(super) mod wasm {
    use std::arch::wasm32::*;

    /// Use relaxed multiply-add when available, otherwise round each operation.
    #[inline(always)]
    pub fn madd(a: v128, b: v128, sum: v128) -> v128 {
        #[cfg(target_feature = "relaxed-simd")]
        return f32x4_relaxed_madd(a, b, sum);
        #[cfg(not(target_feature = "relaxed-simd"))]
        f32x4_add(f32x4_mul(a, b), sum)
    }

    /// Both 4x12 and 6x8 tiles use 12 independent vector accumulators.
    /// A final 6x4 tile handles widths not divisible by eight.
    ///
    /// SAFETY: the caller supplies ROWS rows of K weights and enough space
    /// for V vectors in each output row. Each RHS row has N + TAPS - 1
    /// entries so the last load, shifted by TAPS - 1, stays within the row.
    unsafe fn block128<const ROWS: usize, const V: usize, const PACKED: bool, const TAPS: usize>(
        a: *const f32,
        b: *const f32,
        c: *mut f32,
        k: usize,
        n: usize,
    ) {
        let mut sums = [[f32x4_splat(0.); V]; ROWS];
        for ch in 0..k / TAPS {
            for tap in 0..TAPS {
                let p = ch * TAPS + tap;
                let offset = ch * (n + TAPS - 1) + tap;
                let mut rhs = [f32x4_splat(0.); V];
                for j in 0..V {
                    rhs[j] = v128_load(b.add(offset + j * 4) as *const v128)
                }
                for i in 0..ROWS {
                    let lhs = f32x4_splat(*a.add(if PACKED { p * ROWS + i } else { i * k + p }));
                    for j in 0..V {
                        sums[i][j] = madd(lhs, rhs[j], sums[i][j])
                    }
                }
            }
        }
        for i in 0..ROWS {
            for j in 0..V {
                v128_store(c.add(i * n + j * 4) as *mut v128, sums[i][j])
            }
        }
    }

    pub(super) unsafe fn wide<const PACKED: bool, const TAPS: usize>(
        a: &[f32],
        b: &[f32],
        c: &mut [f32],
        k: usize,
        n: usize,
    ) {
        // For the 24-, 72- and 216-wide attention and GRU matrices,
        // reuse each broadcast across three vectors. Packed convolution
        // weights must retain the six-row grouping used by ConvWeights.
        let m = a.len() / k;
        if !PACKED && m.is_multiple_of(4) && n.is_multiple_of(12) {
            for i in (0..m).step_by(4) {
                for j in (0..n).step_by(12) {
                    block128::<4, 3, false, TAPS>(
                        a.as_ptr().add(i * k),
                        b.as_ptr().add(j),
                        c.as_mut_ptr().add(i * n + j),
                        k,
                        n,
                    );
                }
            }
            return;
        }
        for i in (0..m).step_by(6) {
            let (a, c) = (a.as_ptr().add(i * k), c.as_mut_ptr().add(i * n));
            let mut j = 0;
            while j + 8 <= n {
                block128::<6, 2, PACKED, TAPS>(a, b.as_ptr().add(j), c.add(j), k, n);
                j += 8;
            }
            while j + 4 <= n {
                block128::<6, 1, PACKED, TAPS>(a, b.as_ptr().add(j), c.add(j), k, n);
                j += 4;
            }
        }
    }
}

fn scalar(a: &[f32], b: &[f32], c: &mut [f32], k: usize, n: usize) {
    for (ar, cr) in a.chunks_exact(k).zip(c.chunks_exact_mut(n)) {
        cr.fill(0.);
        for (&x, br) in ar.iter().zip(b.chunks_exact(n)) {
            for (v, &y) in cr.iter_mut().zip(br) {
                *v += x * y
            }
        }
    }
}

#[cfg(all(target_arch = "x86_64", not(feature = "reference")))]
mod x86 {
    use std::arch::x86_64::*;

    macro_rules! kernel {
        ($name:ident,$features:literal,$zero:ident,$load:ident,$splat:ident,$fma:ident,$store:ident) => {
            #[target_feature(enable=$features)]
            #[inline]
            unsafe fn $name<const V: usize, const STEP: usize>(
                a: *const f32,
                b: *const f32,
                c: *mut f32,
                k: usize,
                n: usize,
            ) {
                let mut sums = [[$zero(); V]; 6];
                for p in 0..k {
                    let mut rhs = [$zero(); V];
                    for j in 0..V {
                        rhs[j] = $load(b.add(p * n + j * STEP))
                    }
                    for i in 0..6 {
                        let lhs = $splat(*a.add(i * k + p));
                        for j in 0..V {
                            sums[i][j] = $fma(lhs, rhs[j], sums[i][j])
                        }
                    }
                }
                for i in 0..6 {
                    for j in 0..V {
                        $store(c.add(i * n + j * STEP), sums[i][j])
                    }
                }
            }
        };
    }
    kernel!(
        block512,
        "avx512f",
        _mm512_setzero_ps,
        _mm512_loadu_ps,
        _mm512_set1_ps,
        _mm512_fmadd_ps,
        _mm512_storeu_ps
    );
    kernel!(
        block256,
        "avx2,fma",
        _mm256_setzero_ps,
        _mm256_loadu_ps,
        _mm256_set1_ps,
        _mm256_fmadd_ps,
        _mm256_storeu_ps
    );

    #[target_feature(enable = "avx512f,avx2,fma")]
    pub(super) unsafe fn wide(a: &[f32], b: &[f32], c: &mut [f32], k: usize, n: usize) {
        // Reuse each 64-column panel of B across all six-row tiles of A.
        // For the 72x216 projections a panel takes 18 KiB, fitting in L1.
        let m = a.len() / k;
        let mut j = 0;
        while j + 64 <= n {
            for i in (0..m).step_by(6) {
                block512::<4, 16>(
                    a.as_ptr().add(i * k),
                    b.as_ptr().add(j),
                    c.as_mut_ptr().add(i * n + j),
                    k,
                    n,
                );
            }
            j += 64;
        }
        if j == n {
            return;
        }
        for i in (0..m).step_by(6) {
            let (a, c) = (a.as_ptr().add(i * k), c.as_mut_ptr().add(i * n));
            // Widths 24 and 216 end in 24 columns. Overlap the two loads
            // and stores by eight lanes to cover them in one pass over K.
            // Both copies of each shared lane see the same ordered FMAs.
            if j + 24 == n {
                block512::<2, 8>(a, b.as_ptr().add(j), c.add(j), k, n);
                continue;
            }
            let mut j = j;
            while j + 16 <= n {
                block512::<1, 16>(a, b.as_ptr().add(j), c.add(j), k, n);
                j += 16;
            }
            if j < n {
                block256::<1, 8>(a, b.as_ptr().add(j), c.add(j), k, n)
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn narrow(a: &[f32], b: &[f32], c: &mut [f32], k: usize, n: usize) {
        for i in (0..a.len() / k).step_by(6) {
            let (a, c) = (a.as_ptr().add(i * k), c.as_mut_ptr().add(i * n));
            let mut j = 0;
            while j + 16 <= n {
                block256::<2, 8>(a, b.as_ptr().add(j), c.add(j), k, n);
                j += 16;
            }
            if j < n {
                block256::<1, 8>(a, b.as_ptr().add(j), c.add(j), k, n)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_and_tails() {
        for (m, k, n) in [
            (64, 192, 128),
            (12, 18, 72),
            (6, 7, 12),
            (6, 72, 216),
            (18, 96, 128),
            (72, 72, 24),
            (5, 7, 11),
        ] {
            let data = |len| {
                (0..len)
                    .map(|i| ((i * 37 % 113) as f32 - 56.) / 64.)
                    .collect::<Vec<_>>()
            };
            let a = data(m * k);
            let b = data(k * n);
            let mut expect = vec![0.; m * n];
            let mut out = vec![0.; m * n];
            // Binary fractions make all sums exact in f32.
            scalar(&a, &b, &mut expect, k, n);
            gemm(&a, &b, &mut out, k);
            assert_eq!(out, expect);
            #[cfg(all(target_arch = "x86_64", not(feature = "reference")))]
            if m.is_multiple_of(6)
                && n.is_multiple_of(8)
                && is_x86_feature_detected!("avx2")
                && is_x86_feature_detected!("fma")
            {
                out.fill(f32::NAN);
                // SAFETY: same tile constraints as gemm.
                unsafe { x86::narrow(&a, &b, &mut out, k, n) };
                assert_eq!(out, expect);
            }
        }
    }
}
