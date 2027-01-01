//! Model selection and per-channel inference for the asynchronous neural effects.
use nnnoiseless::engine;
use sha2::{Digest, Sha256};

pub(crate) struct Student {
    pub alias: &'static str,
    pub name: &'static str,
    bytes: &'static [u8],
    checksum: &'static str,
    delay: usize,
}

pub(crate) static STUDENTS: &[Student] = &[
    Student {
        alias: "nano",
        name: "Nano",
        bytes: include_bytes!("../resources/fastenhancer/nano.onnx"),
        checksum: "e1cbd1ee493dd5ee3a2168925b197769d8a287cc5bfd403a1961bf92769af81e",
        delay: 512,
    },
    Student {
        alias: "base",
        name: "Base",
        bytes: include_bytes!("../resources/fastenhancer/base.onnx"),
        checksum: "1875884b9643d5e41024cd108cf180a6223e7a499d3252f03fd9afa9d8ea703d",
        delay: 512,
    },
    Student {
        alias: "large",
        name: "Large (i10)",
        bytes: include_bytes!("../resources/fastenhancer/large.onnx"),
        checksum: "1eefebfee4f1f2ce1c8227649d2f4b2873e61323b7c03128cf44762cad828000",
        delay: 704,
    },
];

#[derive(Debug, Default)]
pub(crate) struct ModelInfo {
    pub name: &'static str,
    pub checksum: &'static str,
    pub bytes: usize,
}

impl Student {
    pub fn verify(&self) -> Result<(), String> {
        if format!("{:x}", Sha256::digest(self.bytes)) != self.checksum {
            return Err(format!("FastEnhancer {} checksum mismatch", self.name));
        }
        Ok(())
    }

    pub fn info(&self) -> ModelInfo {
        ModelInfo {
            name: self.name,
            checksum: self.checksum,
            bytes: self.bytes.len(),
        }
    }

    pub fn synthesis_frames(&self, host_rate: u32) -> usize {
        (host_rate as usize * self.delay).div_ceil(engine::SAMPLE_RATE as usize)
    }

    pub fn channel(&self) -> Result<engine::FrameEngine, String> {
        let engine = engine::FrameEngine::from_bytes(self.bytes).map_err(|e| e.to_string())?;
        if engine.delay() != self.delay {
            return Err(format!("FastEnhancer {} delay mismatch", self.name));
        }
        Ok(engine)
    }
}
