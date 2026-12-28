//! Catalog entries for portable DSP. Only setup and control changes build
//! kernels. The callback sees a prepared kernel and no parameter lookups.

use super::{
    bypass_block, AudioSpec, EffectDescriptor, EffectError, EffectHost, EffectParameter,
    EffectProcessor, EffectProvider,
};
use qpw_dsp::{Biquad, Compressor, Filter};
use std::{collections::BTreeMap, sync::Arc};

pub const GAIN_ID: &str = "builtin.gain";
pub const HIGH_PASS_ID: &str = "builtin.high-pass";
pub const LOW_PASS_ID: &str = "builtin.low-pass";
pub const PARAMETRIC_EQ_ID: &str = "builtin.parametric-eq";
pub const COMPRESSOR_ID: &str = "builtin.compressor";
pub const LIMITER_ID: &str = "builtin.limiter";

fn control(
    id: &str,
    name: &str,
    unit: &str,
    minimum: f32,
    maximum: f32,
    default: f32,
) -> EffectParameter {
    EffectParameter {
        id: id.into(),
        name: name.into(),
        minimum,
        maximum,
        default,
        unit: unit.into(),
    }
}

pub(super) fn register(host: &mut EffectHost) {
    let mut add = |id: &str, name: &str, mut parameters: Vec<EffectParameter>| {
        parameters.push(control("bypass", "Bypass", "boolean", 0.0, 1.0, 0.0));
        host.register(Box::new(Factory(Arc::new(EffectDescriptor {
            id: id.into(),
            name: name.into(),
            vendor: "qpw-media".into(),
            version: "1.0.0".into(),
            parameters,
        }))));
    };
    let frequency = |hz| control("frequency-hz", "Frequency", "Hz", 20.0, 20_000.0, hz);
    let quality = || control("q", "Q", "", 0.1, 20.0, std::f32::consts::FRAC_1_SQRT_2);
    let release = || control("release-ms", "Release", "ms", 0.0, 2_000.0, 100.0);
    add(
        GAIN_ID,
        "Gain",
        vec![control("gain-db", "Gain", "dB", -60.0, 24.0, 0.0)],
    );
    add(HIGH_PASS_ID, "High Pass", vec![frequency(80.0), quality()]);
    add(LOW_PASS_ID, "Low Pass", vec![frequency(8_000.0), quality()]);
    add(
        PARAMETRIC_EQ_ID,
        "Parametric EQ",
        vec![
            frequency(1_000.0),
            quality(),
            control("gain-db", "Gain", "dB", -24.0, 24.0, 0.0),
        ],
    );
    add(
        COMPRESSOR_ID,
        "Compressor",
        vec![
            control("threshold-db", "Threshold", "dB", -60.0, 0.0, -18.0),
            control("ratio", "Ratio", ":1", 1.0, 20.0, 4.0),
            control("attack-ms", "Attack", "ms", 0.0, 500.0, 10.0),
            release(),
        ],
    );
    add(
        LIMITER_ID,
        "Limiter",
        vec![
            control("ceiling-db", "Ceiling", "dB", -24.0, 0.0, -1.0),
            release(),
        ],
    );
}

struct Factory(Arc<EffectDescriptor>);

impl EffectProvider for Factory {
    fn descriptor(&self) -> &EffectDescriptor {
        &self.0
    }

    fn create(&self) -> Box<dyn EffectProcessor> {
        Box::new(Processor {
            descriptor: self.0.clone(),
            values: self
                .0
                .parameters
                .iter()
                .map(|p| (p.id.clone(), p.default))
                .collect(),
            prepared: None,
            bypass: false,
        })
    }
}

enum Kernel {
    Gain(f32),
    Band(Biquad),
    Dynamics(Compressor),
}

struct Processor {
    descriptor: Arc<EffectDescriptor>,
    values: BTreeMap<String, f32>,
    prepared: Option<(AudioSpec, Kernel)>,
    bypass: bool,
}

impl EffectProcessor for Processor {
    fn descriptor(&self) -> &EffectDescriptor {
        &self.descriptor
    }

    fn prepare(&mut self, spec: AudioSpec) -> Result<(), EffectError> {
        let format = spec.dsp_format()?;
        let p = &self.values;
        let band = |filter| {
            // Retain the requested cutoff when reopening on a lower-rate device.
            let hz = p["frequency-hz"].min(spec.sample_rate as f32 * 0.499);
            Biquad::new(format, filter, hz, p["q"])
                .map(Kernel::Band)
                .map_err(EffectError::Dsp)
        };
        let kernel = match self.descriptor.id.as_str() {
            GAIN_ID => Kernel::Gain(p["gain-db"]),
            HIGH_PASS_ID => band(Filter::HighPass)?,
            LOW_PASS_ID => band(Filter::LowPass)?,
            PARAMETRIC_EQ_ID => band(Filter::Peak {
                gain_db: p["gain-db"],
            })?,
            COMPRESSOR_ID => Kernel::Dynamics(Compressor::new(
                format,
                p["threshold-db"],
                p["ratio"],
                p["attack-ms"],
                p["release-ms"],
            )?),
            LIMITER_ID => Kernel::Dynamics(Compressor::limiter(
                format,
                p["ceiling-db"],
                p["release-ms"],
            )?),
            id => return Err(EffectError::UnknownEffect(id.into())),
        };
        self.prepared = Some((spec, kernel));
        Ok(())
    }

    fn process(&mut self, block: &mut [f32], frames: u32) -> Result<(), EffectError> {
        let (spec, kernel) = self.prepared.as_mut().ok_or(EffectError::NotPrepared)?;
        spec.validate_block(block, frames)?;
        if self.bypass {
            bypass_block(block);
            return Ok(());
        }
        match kernel {
            Kernel::Gain(db) => qpw_dsp::apply_gain_db(block, *db),
            Kernel::Band(band) => band.process(block),
            Kernel::Dynamics(dynamics) => dynamics.process(block),
        }
        .map_err(EffectError::Dsp)
    }

    fn set_parameter(&mut self, id: &str, value: f32) -> Result<(), EffectError> {
        let p = self
            .descriptor
            .parameters
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| EffectError::UnsupportedParameter(id.into()))?;
        if !value.is_finite() {
            return Err(EffectError::InvalidParameter {
                id: id.into(),
                value,
            });
        }
        let value = value.clamp(p.minimum, p.maximum);
        if id == "bypass" {
            if self.bypass != (value >= 0.5) {
                self.bypass = value >= 0.5;
                self.reset();
            }
        } else if self.values[id] != value {
            *self.values.get_mut(id).expect("registered parameter") = value;
            if let Some((spec, _)) = &self.prepared {
                self.prepare(*spec)?;
            }
        }
        Ok(())
    }

    fn reset(&mut self) {
        match &mut self.prepared {
            Some((_, Kernel::Band(band))) => band.reset(),
            Some((_, Kernel::Dynamics(dynamics))) => dynamics.reset(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
