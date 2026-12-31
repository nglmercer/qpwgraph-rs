//! Model selection and per-channel inference for the asynchronous neural effects.
use crate::hush_model::{hush_model_load_info, shared_hush_model, HushModelLoadInfo};
use nnnoiseless::{engine, HushDenoiser, HushError, HushModel};
use sha2::{Digest, Sha256};
use std::sync::Arc;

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
        alias: "mini",
        name: "Mini",
        bytes: include_bytes!("../resources/fastenhancer/mini.onnx"),
        checksum: "02986810bd4ecfa0b1faf3d69cf874739068ab8579f6e8ebf0671cd102f0bf86",
        delay: 512,
    },
    Student {
        alias: "large",
        name: "Large (i10)",
        bytes: include_bytes!("../resources/fastenhancer/large.onnx"),
        checksum: "1eefebfee4f1f2ce1c8227649d2f4b2873e61323b7c03128cf44762cad828000",
        delay: 704,
    },
    Student {
        alias: "rb50",
        name: "RB50",
        bytes: include_bytes!("../resources/fastenhancer/rb50.onnx"),
        checksum: "1228ab7860fcc03eb436ebcca21dc9b90a5e9cc1bff026aff5ddaec68328a880",
        delay: 704,
    },
    Student {
        alias: "rc05",
        name: "RC05",
        bytes: include_bytes!("../resources/fastenhancer/rc05.onnx"),
        checksum: "e46321769b5e76e44f35a95536a7c0cf3353f08d9cafa5cdc445acff0ec9b7b2",
        delay: 704,
    },
];

pub(crate) enum WorkerModel {
    Hush(Arc<HushModel>),
    Student(&'static Student),
}

impl WorkerModel {
    pub fn load(student: Option<&'static Student>) -> Result<Self, String> {
        let Some(student) = student else {
            return shared_hush_model().map(Self::Hush);
        };
        if format!("{:x}", Sha256::digest(student.bytes)) != student.checksum {
            return Err(format!("FastEnhancer {} checksum mismatch", student.name));
        }
        Ok(Self::Student(student))
    }

    pub fn info(&self) -> HushModelLoadInfo {
        match self {
            Self::Hush(_) => hush_model_load_info(),
            Self::Student(model) => HushModelLoadInfo {
                name: format!("{}.onnx", model.alias),
                source: "embedded".into(),
                embedded: true,
                compressed_bytes: model.bytes.len() as u64,
                checksum: model.checksum.into(),
                load_started: true,
                load_completed: true,
                ..Default::default()
            },
        }
    }

    pub fn rate(&self) -> usize {
        match self {
            Self::Hush(_) => nnnoiseless::HUSH_SAMPLE_RATE,
            Self::Student(_) => engine::SAMPLE_RATE as usize,
        }
    }

    pub fn synthesis_frames(&self, host_rate: u32) -> usize {
        let delay = match self {
            Self::Hush(_) => nnnoiseless::HUSH_SYNTHESIS_DELAY_SAMPLES,
            Self::Student(model) => model.delay,
        };
        (host_rate as usize * delay).div_ceil(self.rate())
    }

    pub fn channel(&self, attenuation: f32) -> Result<Denoiser, String> {
        match self {
            Self::Hush(model) => model
                .denoiser_with_attenuation_db(attenuation)
                .map(Box::new)
                .map(Denoiser::Hush)
                .map_err(|e| e.to_string()),
            Self::Student(model) => {
                let engine =
                    engine::FrameEngine::from_bytes(model.bytes).map_err(|e| e.to_string())?;
                if engine.delay() != model.delay {
                    return Err(format!("FastEnhancer {} delay mismatch", model.name));
                }
                Ok(Denoiser::Student(Box::new(engine)))
            }
        }
    }
}

pub(crate) enum Denoiser {
    Hush(Box<HushDenoiser>),
    Student(Box<engine::FrameEngine>),
}

impl Denoiser {
    pub fn hop(&self) -> usize {
        match self {
            Self::Hush(_) => nnnoiseless::HUSH_FRAME_SIZE,
            Self::Student(engine) => engine.hop(),
        }
    }

    pub fn reset(&mut self) -> Result<(), HushError> {
        match self {
            Self::Hush(hush) => hush.reset(),
            Self::Student(engine) => {
                engine.state.reset();
                Ok(())
            }
        }
    }

    pub fn process_frame(&mut self, output: &mut [f32], input: &[f32]) -> Result<(), HushError> {
        match self {
            Self::Hush(hush) => hush.process_frame(output, input).map(|_| ()),
            Self::Student(engine) => {
                engine.process_frame(input, output);
                Ok(())
            }
        }
    }
}
