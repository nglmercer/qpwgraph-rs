//! AVX-512 activations. All non-tail loads/stores span 16 f32 values.
//! Tails of 72-wide rows are masked, including the last row of each array.
use super::D;
const _: () = assert!(D == 72); // Vector counts and tail masks assume this width.
use std::arch::x86_64::*;

// Reduce x <= 0 to x = n ln(2) + r, |r| <= ln(2)/2. Splitting ln(2)
// preserves the low bits of r. The degree-8 remainder is < 2.9e-10.
// Also return expm1 for small arguments, avoiding cancellation in tanh.
#[target_feature(enable = "avx512f")]
#[inline]
fn exponential(x: __m512) -> (__m512, __m512) {
    let x = _mm512_max_ps(_mm512_set1_ps(-110.), x);
    let n = _mm512_roundscale_ps::<0>(_mm512_mul_ps(x, _mm512_set1_ps(std::f32::consts::LOG2_E)));
    let hi = _mm512_fnmadd_ps(n, _mm512_set1_ps(0.6933594), x);
    let r = _mm512_fnmadd_ps(n, _mm512_set1_ps(-0.00021219444), hi);
    let one = _mm512_set1_ps(1.);
    let mut p = _mm512_set1_ps(1. / 40320.);
    for c in [1. / 5040., 1. / 720., 1. / 120., 1. / 24., 1. / 6., 0.5] {
        p = _mm512_fmadd_ps(p, r, _mm512_set1_ps(c));
    }
    let minus_one = _mm512_fmadd_ps(_mm512_mul_ps(p, r), r, r);
    let e = _mm512_scalef_ps(_mm512_add_ps(one, minus_one), n);
    let near = _mm512_cmp_ps_mask::<_CMP_EQ_OQ>(n, _mm512_setzero_ps());
    (e, _mm512_mask_sub_ps(minus_one, !near, e, one))
}

#[target_feature(enable = "avx512f")]
#[inline]
fn sigmoid(x: __m512) -> __m512 {
    let e = exponential(_mm512_sub_ps(_mm512_setzero_ps(), _mm512_abs_ps(x))).0;
    let one = _mm512_set1_ps(1.);
    let neg = _mm512_cmp_ps_mask::<_CMP_LT_OQ>(x, _mm512_setzero_ps());
    _mm512_div_ps(_mm512_mask_blend_ps(neg, one, e), _mm512_add_ps(one, e))
}

#[target_feature(enable = "avx512f")]
#[inline]
fn tanh(x: __m512) -> __m512 {
    let u = exponential(_mm512_mul_ps(_mm512_set1_ps(-2.), _mm512_abs_ps(x))).1;
    let y = _mm512_div_ps(u, _mm512_add_ps(_mm512_set1_ps(2.), u));
    let neg = _mm512_cmp_ps_mask::<_CMP_LT_OQ>(x, _mm512_setzero_ps());
    _mm512_mask_sub_ps(y, !neg, _mm512_setzero_ps(), y)
}

/// Apply channel bias and SiLU together for rows of complete vectors.
///
/// # Safety
/// The target must support AVX-512F.
#[target_feature(enable = "avx512f")]
pub unsafe fn silu(values: &mut [f32], bias: &[f32]) {
    let n = values.len() / bias.len();
    assert!(n.is_multiple_of(16) && n * bias.len() == values.len());
    for (row, &b) in values.chunks_exact_mut(n).zip(bias) {
        let b = _mm512_set1_ps(b);
        for v in row.as_chunks_mut::<16>().0 {
            let x = _mm512_add_ps(_mm512_loadu_ps(v.as_ptr()), b);
            _mm512_storeu_ps(v.as_mut_ptr(), _mm512_mul_ps(x, sigmoid(x)));
        }
    }
}

/// Normalize each complete 72-element row independently.
///
/// # Safety
/// The target must support AVX-512F.
#[target_feature(enable = "avx512f")]
pub unsafe fn softmax(scores: &mut [f32]) {
    for row in scores.as_chunks_mut::<D>().0 {
        let mut v = [_mm512_setzero_ps(); 5];
        let p = row.as_mut_ptr();
        let mut max = _mm512_set1_ps(f32::NEG_INFINITY);
        for (i, item) in v.iter_mut().enumerate() {
            let mask = if i == 4 { 0xff } else { 0xffff };
            *item = _mm512_mask_loadu_ps(_mm512_set1_ps(f32::NEG_INFINITY), mask, p.add(i * 16));
            max = _mm512_max_ps(max, *item);
        }
        let peak = _mm512_set1_ps(_mm512_reduce_max_ps(max));
        let mut sum = _mm512_setzero_ps();
        for (i, x) in v.iter_mut().enumerate() {
            let mask = if i == 4 { 0xff } else { 0xffff };
            // Inactive lanes need -infinity for max but zero for sum.
            // Avoid underflow in scalef by evaluating exp(0) there.
            let shifted = _mm512_maskz_sub_ps(mask, *x, peak);
            *x = _mm512_maskz_mov_ps(mask, exponential(shifted).0);
            sum = _mm512_add_ps(sum, *x);
        }
        let inv = _mm512_set1_ps(1. / _mm512_reduce_add_ps(sum));
        for (i, item) in v.iter_mut().enumerate() {
            let mask = if i == 4 { 0xff } else { 0xffff };
            _mm512_mask_storeu_ps(p.add(i * 16), mask, _mm512_mul_ps(*item, inv));
        }
    }
}

/// Apply the z, r and candidate gates with linear-before-reset semantics.
///
/// # Safety
/// The target must support AVX-512F.
#[target_feature(enable = "avx512f")]
pub unsafe fn gru(h: &mut [f32], gates: &[f32], rec: &[f32], b: &[f32]) {
    assert!(
        h.len() == D * D && gates.len() == 3 * D * D && rec.len() == 3 * D * D && b.len() == 6 * D
    );
    for i in 0..D {
        for j in (0..D).step_by(16) {
            let mask = if j == 64 { 0xff } else { 0xffff };
            let p = h.as_mut_ptr().add(i * D + j);
            let x = gates.as_ptr().add(i * 3 * D + j);
            let r = rec.as_ptr().add(i * 3 * D + j);
            let b = b.as_ptr().add(j);
            macro_rules! load {
                ($ptr:ident,$idx:expr) => {
                    _mm512_maskz_loadu_ps(mask, $ptr.add($idx * D))
                };
            }
            let z = sigmoid(_mm512_add_ps(
                _mm512_add_ps(load!(x, 0), load!(r, 0)),
                _mm512_add_ps(load!(b, 0), load!(b, 3)),
            ));
            let reset = sigmoid(_mm512_add_ps(
                _mm512_add_ps(load!(x, 1), load!(r, 1)),
                _mm512_add_ps(load!(b, 1), load!(b, 4)),
            ));
            let rh = _mm512_add_ps(load!(r, 2), load!(b, 5));
            let candidate = tanh(_mm512_add_ps(
                _mm512_fmadd_ps(reset, rh, load!(x, 2)),
                load!(b, 2),
            ));
            let y = _mm512_fmadd_ps(
                _mm512_sub_ps(_mm512_set1_ps(1.), z),
                candidate,
                _mm512_mul_ps(z, load!(p, 0)),
            );
            _mm512_mask_storeu_ps(p, mask, y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activation_accuracy() {
        if !is_x86_feature_detected!("avx512f") {
            return;
        }
        for i in -4096..4096 {
            let x: [f32; 16] = std::array::from_fn(|j| (16 * i + j as i32) as f32 / 512.);
            let (mut sig, mut t, mut e) = ([0f32; 16], [0f32; 16], [0f32; 16]);
            // SAFETY: the CPU supports AVX-512F and each array has 16 lanes.
            unsafe {
                let v = _mm512_loadu_ps(x.as_ptr());
                _mm512_storeu_ps(sig.as_mut_ptr(), sigmoid(v));
                _mm512_storeu_ps(t.as_mut_ptr(), tanh(v));
                if i < 0 {
                    _mm512_storeu_ps(e.as_mut_ptr(), exponential(v).0)
                }
            }
            for j in 0..16 {
                let a = f64::from(x[j]);
                let expected = (1. / (1. + (-a).exp())) as f32;
                assert!(
                    sig[j].to_bits().abs_diff(expected.to_bits()) <= 3,
                    "sigmoid({a})"
                );
                assert!(
                    t[j].to_bits().abs_diff((a.tanh() as f32).to_bits()) <= 3,
                    "tanh({a})"
                );
                if i < 0 {
                    assert!(
                        e[j].to_bits().abs_diff((a.exp() as f32).to_bits()) <= 1,
                        "exp({a})"
                    )
                }
            }
        }
    }
}
