//! Arithmetic kernels independent of the ONNX loader and stream state.
//! The activation kernels specialize the 72-wide GRU and softmax rows.
pub(super) const D: usize = 72;

pub(super) mod gemm;
#[cfg(all(target_arch = "x86_64", not(feature = "reference")))]
pub(super) mod simd;
pub(super) mod spectral;
#[cfg(all(
    target_arch = "wasm32",
    target_feature = "simd128",
    not(feature = "reference")
))]
pub(super) mod wasm_simd;

pub(super) fn transpose(a: &[f32], out: &mut [f32], cols: usize) {
    let rows = a.len() / cols;
    #[cfg(all(
        target_arch = "wasm32",
        target_feature = "simd128",
        not(feature = "reference")
    ))]
    if rows.is_multiple_of(4) && cols.is_multiple_of(4) {
        use wasm_simd::{read4, transpose4, write4};
        for i in (0..rows).step_by(4) {
            for j in (0..cols).step_by(4) {
                let tile = std::array::from_fn(|r| read4(&a[(i + r) * cols + j..]));
                for (r, v) in transpose4(tile).into_iter().enumerate() {
                    write4(&mut out[(j + r) * rows + i..], v);
                }
            }
        }
        return;
    }
    for i in 0..rows {
        for j in 0..cols {
            out[j * rows + i] = a[i * cols + j]
        }
    }
}
