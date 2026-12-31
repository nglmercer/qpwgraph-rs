//! Read the subset of protobuf used by this specific ModelProto.
//! Structural constants and node attributes are compiled into the execution plan.
use std::{
    collections::HashMap,
    io::{self, ErrorKind::InvalidData},
};

fn invalid(msg: &str) -> io::Error {
    io::Error::new(InvalidData, msg)
}

fn take<'a>(data: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    let (part, rest) = data
        .split_at_checked(n)
        .ok_or_else(|| invalid("truncated protobuf"))?;
    *data = rest;
    Ok(part)
}

fn varint(data: &mut &[u8]) -> io::Result<u64> {
    let mut v = 0;
    for shift in (0..64).step_by(7) {
        let b = take(data, 1)?[0];
        if shift == 63 && b > 1 {
            break;
        }
        v |= u64::from(b & 127) << shift;
        if b < 128 {
            return Ok(v);
        }
    }
    Err(invalid("invalid varint"))
}

enum Value<'a> {
    Bytes(&'a [u8]),
    Int(u64),
    Other,
}
fn field<'a>(data: &mut &'a [u8]) -> io::Result<(u64, Value<'a>)> {
    let tag = varint(data)?;
    if tag >> 3 == 0 || tag >> 3 >= 1 << 29 {
        return Err(invalid("invalid protobuf field number"));
    }
    let v = match tag & 7 {
        0 => Value::Int(varint(data)?),
        1 => {
            take(data, 8)?;
            Value::Other
        }
        2 => {
            let n = usize::try_from(varint(data)?).map_err(|_| invalid("length overflow"))?;
            Value::Bytes(take(data, n)?)
        }
        5 => {
            take(data, 4)?;
            Value::Other
        }
        _ => return Err(invalid("unsupported wire type")),
    };
    Ok((tag >> 3, v))
}

pub(super) struct Weights(HashMap<String, (Vec<u64>, Vec<f32>)>);

impl Weights {
    /// Check the fixed plan and collect its inline FLOAT initializers.
    pub fn load_bytes(mut data: &[u8]) -> io::Result<(Self, super::Plan)> {
        let mut graph = None;
        let mut ir = None;
        let mut opset = None;
        while !data.is_empty() {
            match field(&mut data)? {
                (1, Value::Int(version)) if ir.is_none() => ir = Some(version),
                (7, Value::Bytes(g)) if graph.is_none() => graph = Some(g),
                (8, Value::Bytes(op)) if opset.is_none() => opset = Some(op),
                (1 | 7 | 8, _) => return Err(invalid("invalid or duplicate ONNX model field")),
                _ => (),
            }
        }
        let graph = graph.ok_or_else(|| invalid("missing ONNX graph"))?;
        // Serialized OperatorSetIdProto with empty domain and version 20.
        if ir != Some(10) || opset != Some(&[0x0a, 0, 0x10, 20][..]) {
            return Err(invalid("expected student ONNX IR 10 and opset 20"));
        }
        Self::graph(graph)
    }

    fn graph(mut data: &[u8]) -> io::Result<(Self, super::Plan)> {
        let mut weights = Self(HashMap::new());
        // FNV-1a of serialized NodeProtos and INT64 TensorProtos in graph order.
        // Reject other plans (even when all weight dimensions happen to agree).
        let mut signature = 0xcbf29ce484222325u64;
        while !data.is_empty() {
            let encoded = match field(&mut data)? {
                (1, Value::Bytes(node)) => node,
                (5, Value::Bytes(t)) if !weights.read_float(t)? => t,
                _ => continue,
            };
            for &b in encoded {
                signature = (signature ^ u64::from(b)).wrapping_mul(0x100000001b3);
            }
        }
        // The exporter numbers anonymous tensors differently for each depth.
        // Pin the wiring as well as checking each FLOAT shape at load time.
        use super::Plan;
        let plan = match signature {
            // channels, encoder depth, frequencies, hidden width, GRUs, expansion, exponent
            0xcce5357c07824182 => Plan::new(24, 2, 24, 20, 2, "val_359", "val_377"),
            0x01412a39754b0a0c => Plan::new(48, 2, 36, 36, 3, "val_500", "val_518"),
            0x206c58e50fcce0df => Plan::new(64, 3, 48, 48, 3, "val_501", "val_521"),
            0x31178e3c472ebc3e => Plan::new(96, 3, 72, 72, 4, "val_642", "val_662"),
            _ => return Err(invalid("unsupported student graph signature")),
        };
        Ok((weights, plan))
    }

    fn read_float(&mut self, mut data: &[u8]) -> io::Result<bool> {
        let (mut ty, mut name, mut raw) = (0, "", &[][..]);
        let mut dims = Vec::new();
        while !data.is_empty() {
            match field(&mut data)? {
                (1, Value::Int(d)) => dims.push(d),
                (1, Value::Bytes(mut ds)) => {
                    while !ds.is_empty() {
                        dims.push(varint(&mut ds)?)
                    }
                }
                (2, Value::Int(v)) => ty = v,
                (8, Value::Bytes(s)) => {
                    name = std::str::from_utf8(s).map_err(|_| invalid("invalid tensor name"))?
                }
                (9, Value::Bytes(s)) => raw = s,
                _ => (),
            }
        }
        if ty == 7 {
            return Ok(false);
        }
        if ty != 1 || !raw.len().is_multiple_of(4) {
            return Err(invalid("expected FLOAT raw_data"));
        }
        let values: Vec<_> = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|s| f32::from_le_bytes(*s))
            .collect();
        if values.iter().any(|v| !v.is_finite()) {
            return Err(invalid("non-finite FLOAT initializer"));
        }
        if self.0.insert(name.to_owned(), (dims, values)).is_some() {
            return Err(invalid("duplicate initializer"));
        }
        Ok(true)
    }

    /// Take ownership of a tensor after checking dimensions and element count.
    pub fn get(&mut self, name: &str, dims: &[usize]) -> io::Result<Vec<f32>> {
        match self.0.remove(name) {
            Some((shape, values))
                if shape.iter().copied().eq(dims.iter().map(|&d| d as u64))
                    && values.len() == dims.iter().product::<usize>() =>
            {
                Ok(values)
            }
            _ => Err(invalid(&format!("missing or malformed tensor {name}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_packed_and_unpacked_dimensions_and_little_endian_floats() {
        // dims [1, 2], FLOAT, name "x", values [1.0, -2.5].
        let payload = [16, 1, 66, 1, b'x', 74, 8, 0, 0, 128, 63, 0, 0, 32, 192];
        for dims in [[8, 1, 8, 2], [10, 2, 1, 2]] {
            let tensor = [&dims[..], &payload].concat();
            let mut weights = Weights(HashMap::new());
            assert!(weights.read_float(&tensor).unwrap());
            assert_eq!(weights.get("x", &[1, 2]).unwrap(), [1., -2.5]);
            assert!(weights.get("x", &[1, 2]).is_err());
            weights.read_float(&tensor).unwrap();
            assert!(weights.get("x", &[2, 1]).is_err());
        }
    }

    #[test]
    fn rejects_malformed_or_duplicate_initializers() {
        let mut weights = Weights(HashMap::new());
        for tensor in [
            &[16, 1, 74, 3, 1, 2, 3][..],    // incomplete float
            &[16, 1, 74, 4, 0, 0, 128, 127], // infinity
            &[16, 1, 66, 1, 255],            // invalid UTF-8
            &[16, 11],                       // DOUBLE
        ] {
            assert!(weights.read_float(tensor).is_err());
        }
        let tensor = [16, 1, 66, 1, b'x', 74, 4, 0, 0, 0, 0];
        weights.read_float(&tensor).unwrap();
        assert!(weights.read_float(&tensor).is_err());
        assert!(weights.get("x", &[2]).is_err());
    }

    #[test]
    fn rejects_invalid_fields_and_unrecognized_plans() {
        for mut data in [
            &[0, 0][..],                                          // zero field
            &[8, 128],                                            // truncated varint
            &[10, 2, 1],                                          // short body
            &[15],                                                // reserved wire type
            &[8, 255, 255, 255, 255, 255, 255, 255, 255, 255, 2], // overflow
        ] {
            assert!(field(&mut data).is_err());
        }
        let mut model = [8, 10, 58, 0, 66, 4, 10, 0, 16, 20];
        let err = Weights::load_bytes(&model).err().unwrap();
        assert!(err.to_string().contains("signature"));
        model[9] = 19;
        let err = Weights::load_bytes(&model).err().unwrap();
        assert!(err.to_string().contains("opset"));
    }
}
