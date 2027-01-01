//! WASM simd128 activations mirroring simd.rs. D=72 spans exactly 18
//! four-lane vectors, so no masking is needed. Compile with
//! +simd128,+relaxed-simd to use explicit relaxed FMAs.
use super::gemm::wasm::madd;
use super::D;
const _: () = assert!(D == 72); // Vector counts and tail masks assume this width.
use std::arch::wasm32::*;

// exp(x) for x in [-88, 0]: reduced to x = n ln(2) + r, polynomial degree 8,
// scaled by 2^n through exponent bits. At n = -127 the scale is zero,
// so very negative softmax logits underflow instead of sharing a floor.
// Also returns expm1(x), using the polynomial directly when n == 0.
#[inline]
fn exponential(x: v128) -> (v128, v128) {
    let zero = f32x4_splat(0.);
    let x = f32x4_pmax(x, f32x4_splat(-88.));
    let n = f32x4_nearest(f32x4_mul(x, f32x4_splat(std::f32::consts::LOG2_E)));
    let hi = f32x4_sub(x, f32x4_mul(n, f32x4_splat(0.6933594)));
    let r = madd(n, f32x4_splat(0.00021219444), hi);
    let one = f32x4_splat(1.);
    let mut p = f32x4_splat(1. / 40320.);
    for c in [1. / 5040., 1. / 720., 1. / 120., 1. / 24., 1. / 6., 0.5] {
        p = madd(p, r, f32x4_splat(c));
    }
    // pm1 = expm1(r) = r + r^2 p(r)
    let pm1 = madd(f32x4_mul(p, r), r, r);
    // The clamp bounds the rounded exponent to [-127, 0].
    #[cfg(target_feature = "relaxed-simd")]
    let exponent = i32x4_relaxed_trunc_f32x4(n);
    #[cfg(not(target_feature = "relaxed-simd"))]
    let exponent = i32x4_trunc_sat_f32x4(n);
    let ni = i32x4_add(exponent, i32x4_splat(127));
    // v128 is untyped: the integer shift result is the 2^n bit pattern.
    let scale = i32x4_shl(ni, 23);
    let e = f32x4_mul(f32x4_add(one, pm1), scale);
    // expm1(x) = e - 1; when n == 0 use the exact polynomial instead.
    let em1 = v128_bitselect(pm1, f32x4_sub(e, one), f32x4_eq(n, zero));
    (e, em1)
}

#[inline]
fn sigmoid_v(x: v128) -> v128 {
    let one = f32x4_splat(1.);
    let e = exponential(f32x4_mul(f32x4_abs(x), f32x4_splat(-1.))).0;
    // negative x: e/(1+e); positive: 1/(1+e)
    let num = v128_bitselect(e, one, f32x4_lt(x, f32x4_splat(0.)));
    f32x4_div(num, f32x4_add(one, e))
}

#[inline]
fn tanh_v(x: v128) -> v128 {
    let u = exponential(f32x4_mul(f32x4_abs(x), f32x4_splat(-2.))).1;
    let y = f32x4_div(u, f32x4_add(f32x4_splat(2.), u));
    // negate for negative x: y or -y
    // y = -tanh(|x|); positive x takes -y, negative x keeps y (tanh is odd).
    v128_bitselect(
        y,
        f32x4_sub(f32x4_splat(0.), y),
        f32x4_lt(x, f32x4_splat(0.)),
    )
}

#[inline]
unsafe fn load(p: *const f32) -> v128 {
    v128_load(p as *const v128)
}
#[inline]
unsafe fn store(p: *mut f32, v: v128) {
    v128_store(p as *mut v128, v)
}

/// Fuse the bias broadcast with SiLU to visit each output vector once.
pub fn bias_activation(values: &mut [f32], bias: &[f32], silu: bool) {
    let width = values.len() / bias.len();
    assert!(width.is_multiple_of(4) && width * bias.len() == values.len());
    for (row, &b) in values.chunks_exact_mut(width).zip(bias) {
        let b = f32x4_splat(b);
        for v in row.as_chunks_mut::<4>().0 {
            // SAFETY: v is one complete vector.
            unsafe {
                let x = f32x4_add(load(v.as_ptr()), b);
                let y = if silu { f32x4_mul(x, sigmoid_v(x)) } else { x };
                store(v.as_mut_ptr(), y);
            }
        }
    }
}

/// Normalize each complete 72-element row independently.
///
/// # Safety
/// The target must support simd128.
pub unsafe fn softmax(scores: &mut [f32]) {
    for row in scores.as_chunks_mut::<D>().0 {
        let p = row.as_mut_ptr();
        let mut v = [f32x4_splat(0.); 18];
        let mut max = f32x4_splat(f32::NEG_INFINITY);
        for (i, item) in v.iter_mut().enumerate() {
            *item = load(p.add(i * 4));
            max = f32x4_pmax(max, *item);
        }
        // horizontal max across lanes
        let pairs = f32x4_pmax(max, i32x4_shuffle::<2, 3, 0, 1>(max, max));
        let peak = f32x4_pmax(pairs, i32x4_shuffle::<1, 0, 3, 2>(pairs, pairs));
        let mut sum = f32x4_splat(0.);
        for x in &mut v {
            *x = exponential(f32x4_sub(*x, peak)).0;
            sum = f32x4_add(sum, *x);
        }
        let total = f32x4_extract_lane::<0>(sum)
            + f32x4_extract_lane::<1>(sum)
            + f32x4_extract_lane::<2>(sum)
            + f32x4_extract_lane::<3>(sum);
        let inv = f32x4_splat(1. / total);
        for (i, item) in v.iter_mut().enumerate() {
            store(p.add(i * 4), f32x4_mul(*item, inv));
        }
    }
}

/// Apply the z, r and candidate gates with linear-before-reset semantics.
///
/// # Safety
/// The target must support simd128.
pub unsafe fn gru(h: &mut [f32], gates: &[f32], rec: &[f32], b: &[f32]) {
    assert!(
        h.len() == D * D && gates.len() == 3 * D * D && rec.len() == 3 * D * D && b.len() == 6 * D
    );
    for i in 0..D {
        for j in (0..D).step_by(4) {
            let p = h.as_mut_ptr().add(i * D + j);
            let x = gates.as_ptr().add(i * 3 * D + j);
            let r = rec.as_ptr().add(i * 3 * D + j);
            let b = b.as_ptr().add(j);
            macro_rules! loadm {
                ($ptr:ident, $idx:expr) => {
                    load($ptr.add($idx * D))
                };
            }
            let z = sigmoid_v(f32x4_add(
                f32x4_add(loadm!(x, 0), loadm!(r, 0)),
                f32x4_add(loadm!(b, 0), loadm!(b, 3)),
            ));
            let reset = sigmoid_v(f32x4_add(
                f32x4_add(loadm!(x, 1), loadm!(r, 1)),
                f32x4_add(loadm!(b, 1), loadm!(b, 4)),
            ));
            let rh = f32x4_add(loadm!(r, 2), loadm!(b, 5));
            let candidate = tanh_v(f32x4_add(
                f32x4_add(f32x4_mul(reset, rh), loadm!(x, 2)),
                loadm!(b, 2),
            ));
            let y = f32x4_add(
                f32x4_mul(f32x4_sub(f32x4_splat(1.), z), candidate),
                f32x4_mul(z, load(p)),
            );
            store(p, y);
        }
    }
}

/// Each access covers four lanes. Use slices at call sites so bounds are
/// checked even when the source starts at a non-aligned column.
#[inline]
pub fn read4(src: &[f32]) -> v128 {
    assert!(src.len() >= 4);
    unsafe { load(src.as_ptr()) }
}

/// Write four lanes to the beginning of a possibly unaligned slice.
#[inline]
pub fn write4(dst: &mut [f32], x: v128) {
    assert!(dst.len() >= 4);
    unsafe { store(dst.as_mut_ptr(), x) }
}

/// Transpose a 4×4 tile of single-precision values.
#[inline]
pub fn transpose4([a, b, c, d]: [v128; 4]) -> [v128; 4] {
    let ab = i32x4_shuffle::<0, 4, 1, 5>(a, b);
    let cd = i32x4_shuffle::<0, 4, 1, 5>(c, d);
    let ef = i32x4_shuffle::<2, 6, 3, 7>(a, b);
    let gh = i32x4_shuffle::<2, 6, 3, 7>(c, d);
    [
        i64x2_shuffle::<0, 2>(ab, cd),
        i64x2_shuffle::<1, 3>(ab, cd),
        i64x2_shuffle::<0, 2>(ef, gh),
        i64x2_shuffle::<1, 3>(ef, gh),
    ]
}

/// A stride of four leaves two single-tap samples at each cropped edge.
/// In between, taps 0..4 of position i+1 overlap taps 4..8 of position i.
pub fn sum_taps(cols: &[f32], row: &mut [f32; 512], bias: f32) {
    const F: usize = 128;
    let taps = cols.as_chunks::<F>().0;
    for j in 0..2 {
        row[j] = taps[2 + j][0] + bias;
        row[4 * F - 2 + j] = taps[4 + j][F - 1] + bias;
    }
    let b = f32x4_splat(bias);
    for start in (0..F - 1).step_by(4) {
        // The last four-wide tile repeats one position to stay in bounds.
        let i = start.min(F - 5);
        let sums = std::array::from_fn(|j| {
            let lo = read4(&taps[j][i + 1..]);
            let hi = read4(&taps[j + 4][i..]);
            f32x4_add(f32x4_add(lo, hi), b)
        });
        for (j, v) in transpose4(sums).into_iter().enumerate() {
            write4(&mut row[2 + 4 * (i + j)..], v);
        }
    }
}
