//! Pure Rust inference for FastEnhancer Students tiny, base, small and i10.
//! The loader checks graph signatures and initializer shapes. Use trusted
//! weights or the digest-pinned i10 constructor.
//!
//! [`Engine`] buffers arbitrary chunks like the optional FastEnhancer backend.
//! [`FrameEngine`] exposes raw hops and state. Both expect normalized mono PCM.

mod graph;
mod kernels;
#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
mod wasm;

pub use graph::{FrameEngine, State};
use std::{io, path::Path};

/// Native sample rate in Hz.
pub const SAMPLE_RATE: u32 = 48_000;
/// i10 only. Number of new samples consumed and emitted per raw inference call.
pub const HOP: usize = 320;
/// i10 only. Number of leading raw samples discarded to align output to input.
pub const DELAY_SAMPLES: usize = 704;

enum Status {
    Running,
    Finished,
    Failed,
}

/// One causal 48 kHz stream with delay compensation and exact-duration draining.
///
/// Feed normalized mono PCM (nominally -1 to 1) using [`Self::process`], then
/// call [`Self::finish`]. Output is appended without clipping. Delay depends on the export.
pub struct Engine {
    model: FrameEngine,
    frame: Vec<f32>,
    pending: usize,
    remaining: usize,
    skip: usize,
    status: Status,
}

impl Engine {
    /// Load a trusted student ONNX file and start a fresh stream.
    pub fn from_path(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::from_bytes(&std::fs::read(path)?)
    }

    /// Load a trusted student ONNX export from memory and start a fresh stream.
    pub fn from_bytes(bytes: &[u8]) -> io::Result<Self> {
        let model = FrameEngine::from_bytes(bytes)?;
        Ok(Self {
            frame: vec![0.; model.hop()],
            skip: model.delay(),
            model,
            pending: 0,
            remaining: 0,
            status: Status::Running,
        })
    }

    /// Discard buffered audio and clear all caches without reloading the model.
    pub fn reset(&mut self) {
        self.model.state.reset();
        self.pending = 0;
        self.remaining = 0;
        self.skip = self.model.delay();
        self.status = Status::Running;
    }

    /// Append available aligned samples from a chunk of any length.
    ///
    /// Non-finite input is rejected before processing the chunk. After an
    /// inference error, earlier hops may have appended output. Reset before reuse.
    pub fn process(&mut self, mut input: &[f32], output: &mut Vec<f32>) -> io::Result<()> {
        if !matches!(self.status, Status::Running) {
            return Err(io::Error::other(
                "reset the student stream before processing again",
            ));
        }
        if input.iter().any(|x| !x.is_finite()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "non-finite student input",
            ));
        }
        while !input.is_empty() {
            let take = input.len().min(self.frame.len() - self.pending);
            self.frame[self.pending..self.pending + take].copy_from_slice(&input[..take]);
            self.pending += take;
            self.remaining += take;
            input = &input[take..];
            if self.pending == self.frame.len() {
                self.emit(output)?;
            }
        }
        Ok(())
    }

    /// Zero-pad and drain exactly the outstanding samples. Repeated calls are
    /// harmless. Call [`Self::reset`] before starting another stream.
    pub fn finish(&mut self, output: &mut Vec<f32>) -> io::Result<()> {
        if matches!(self.status, Status::Failed) {
            return Err(io::Error::other("reset the failed student stream"));
        }
        while self.remaining > 0 {
            self.frame[self.pending..].fill(0.);
            self.emit(output)?;
        }
        self.status = Status::Finished;
        Ok(())
    }

    fn emit(&mut self, output: &mut Vec<f32>) -> io::Result<()> {
        let wav = &mut [0.; 512][..self.frame.len()];
        self.model.process_frame(&self.frame, wav);
        if wav
            .iter()
            .chain(self.model.state.caches().into_iter().flatten())
            .any(|x| !x.is_finite())
        {
            self.status = Status::Failed;
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "non-finite student output",
            ));
        }
        let skip = self.skip.min(wav.len());
        self.skip -= skip;
        let count = (wav.len() - skip).min(self.remaining);
        output.extend_from_slice(&wav[skip..skip + count]);
        self.remaining -= count;
        self.pending = 0;
        Ok(())
    }
}

/// SHA-256 of the published i10 export this plan was verified against.
pub const I10_SHA256: &str = "1eefebfee4f1f2ce1c8227649d2f4b2873e61323b7c03128cf44762cad828000";

impl Engine {
    /// Load an i10 export pinned to the published SHA-256 digest.
    ///
    /// The plan is fixed to one graph, so a corrupted or substituted model is
    /// not a trusted-model problem but a bug in the supply chain; reject it
    /// before allocating any inference state.
    pub fn from_bytes_verified(bytes: &[u8]) -> io::Result<Self> {
        use sha2::{Digest, Sha256};
        let digest = format!("{:x}", Sha256::digest(bytes));
        if digest != I10_SHA256 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("SHA-256 mismatch: the i10 export pins {I10_SHA256}, got {digest}"),
            ));
        }
        Self::from_bytes(bytes)
    }

    /// Load a pinned i10 export from a file.
    pub fn from_path_verified(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::from_bytes_verified(&std::fs::read(path)?)
    }
}

impl crate::Stream for Engine {
    type Error = io::Error;

    fn sample_rate(&self) -> usize {
        SAMPLE_RATE as usize
    }

    fn latency_samples(&self) -> usize {
        self.model.delay()
    }

    fn process(&mut self, input: &[f32], output: &mut Vec<f32>) -> io::Result<()> {
        Engine::process(self, input, output)
    }

    fn finish(&mut self, output: &mut Vec<f32>) -> io::Result<()> {
        Engine::finish(self, output)
    }

    fn reset(&mut self) {
        Engine::reset(self)
    }
}
