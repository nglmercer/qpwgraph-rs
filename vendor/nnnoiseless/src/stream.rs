//! Common lifecycle for causal streaming denoise backends.
//!
//! Every neural backend in this crate streams mono floating-point PCM: the caller pushes
//! chunks of any length and receives output aligned to the input timeline, delayed by the
//! backend's algorithmic latency. [`Stream`] captures that lifecycle so backends are
//! interchangeable behind one interface — in particular the ONNX Runtime reference backend
//! and the hand-written engine, which must produce comparable streams to be swappable in
//! the web runtime.
//!
//! RNNoise [`DenoiseState`](crate::DenoiseState) exposes a separate frame-level interface.

use std::error::Error;

/// A causal streaming denoiser consuming normalized mono PCM at its native sample rate.
///
/// Output lags input by [`latency_samples`](Stream::latency_samples): the first samples a
/// stream produces correspond to the beginning of the input, so a fresh stream may yield
/// nothing until enough input has arrived. Implementations buffer internally, so input
/// chunks may have any length.
pub trait Stream {
    /// The backend's error type.
    type Error: Error + Send + Sync + 'static;

    /// Native sample rate of the stream, in Hz.
    fn sample_rate(&self) -> usize;

    /// Algorithmic latency in samples at the native rate.
    ///
    /// This is the number of input samples that must arrive before the first output sample
    /// is meaningful; `finish` accounts for it so the drained stream preserves the exact
    /// input duration.
    fn latency_samples(&self) -> usize;

    /// Accept a chunk of any length and append the available aligned audio to `output`.
    ///
    /// Implementations may produce fewer samples than they were given — or none — while
    /// latency is being covered. After an error the stream may be in an undefined state;
    /// call [`reset`](Stream::reset) before using it again.
    fn process(&mut self, input: &[f32], output: &mut Vec<f32>) -> Result<(), Self::Error>;

    /// Zero-pad internally and drain the delayed input, preserving exact input duration.
    ///
    /// Calling `finish` again is a no-op. Call [`reset`](Stream::reset) before starting
    /// another stream on the same instance.
    fn finish(&mut self, output: &mut Vec<f32>) -> Result<(), Self::Error>;

    /// Clear the recurrent state and discard buffered audio without reloading the model.
    fn reset(&mut self);
}
