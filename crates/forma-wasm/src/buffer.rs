//! Typed hot path. Schema and pair names cross once. A step returns f64 words:
//! time, fault code, axis positions, limited joints (4 each), dense observations,
//! then zero or more sparse (pair slot, value) records. JS and Rust each own
//! their storage so a WASM memory growth or a recorder cannot alias live data.
use super::{Error, Feedback};
use js_sys::{Array, Float64Array, Function, Reflect};
use std::collections::BTreeMap;
use wasm_bindgen::{JsCast, JsValue};

fn invalid(message: &str) -> Error {
    Error::new("PHYSICS", "buffer", message)
}
fn field(value: &JsValue, name: &str) -> Result<JsValue, Error> {
    Reflect::get(value, &JsValue::from_str(name)).map_err(|_| invalid("Unreadable layout"))
}
fn array(value: &JsValue, name: &str) -> Result<Array, Error> {
    field(value, name)?
        .dyn_into()
        .map_err(|_| invalid("Expected slot array"))
}
fn names(value: &JsValue, name: &str) -> Result<Vec<String>, Error> {
    array(value, name)?
        .iter()
        .map(|v| v.as_string().ok_or_else(|| invalid("Invalid slot name")))
        .collect()
}

pub(super) struct Buffer {
    axes: Vec<String>,
    slots: BTreeMap<String, usize>,
    joint_words: usize,
    pair_names: Array,
    pairs: Vec<String>,
    commands: Float64Array,
    words: Vec<f64>,
    spare: Option<Feedback>,
}

impl Buffer {
    pub(super) fn layout(step: &Function) -> Result<Option<Self>, Error> {
        let layout = field(step, "formaBufferV1")?;
        if layout.is_undefined() {
            return Ok(None);
        }
        let axes = names(&layout, "axes")?;
        let obs = names(&layout, "observations")?;
        let count = obs.len();
        let slots: BTreeMap<_, _> = obs.into_iter().enumerate().map(|(i, k)| (k, i)).collect();
        let joints = field(&layout, "joints")?
            .as_f64()
            .ok_or_else(|| invalid("Invalid joint count"))?;
        if slots.len() != count || !(0.0..=1_000_000.).contains(&joints) || joints.fract() != 0. {
            return Err(invalid("Invalid dense layout"));
        }
        Ok(Some(Self {
            commands: Float64Array::new_with_length(axes.len() as u32),
            axes,
            slots,
            joint_words: joints as usize * 4,
            pair_names: array(&layout, "pairs")?,
            pairs: Vec::new(),
            words: Vec::new(),
            spare: None,
        }))
    }

    pub(super) fn recycle(&mut self, mut f: Feedback) {
        // A disappearing contact must be absent, never stale or reported as zero.
        f.observations.retain(|k, _| !is_pair(k));
        self.spare = Some(f);
    }

    pub(super) fn step(
        &mut self,
        callback: &Function,
        controls: &BTreeMap<String, f64>,
    ) -> Result<Feedback, Error> {
        if controls.len() != self.axes.len() {
            return Err(invalid("Wrong control count"));
        }
        for (i, key) in self.axes.iter().enumerate() {
            let value = controls.get(key).ok_or_else(|| invalid("Missing axis"))?;
            self.commands.set_index(i as u32, *value);
        }
        let packet = callback
            .call1(&JsValue::NULL, &self.commands)
            .map_err(|e| invalid(&format!("{e:?}")))?
            .dyn_into::<Float64Array>()
            .map_err(|_| invalid("Expected Float64Array"))?;
        let joints = 2 + self.axes.len();
        let observations = joints + self.joint_words;
        let sparse = observations + self.slots.len();
        let length = packet.length() as usize;
        if length < sparse || !(length - sparse).is_multiple_of(2) {
            return Err(invalid("Truncated feedback buffer"));
        }
        self.words.resize(length, 0.);
        packet.copy_to(&mut self.words);
        let w = &self.words;
        let mut f = self.spare.take().unwrap_or_else(|| Feedback {
            time_s: 0.,
            fault: None,
            positions: BTreeMap::new(),
            joints: Vec::new(),
            observations: self.slots.keys().map(|k| (k.clone(), 0.)).collect(),
        });
        f.time_s = w[0];
        f.fault = match w[1] {
            0. => None,
            1. => Some("Nonfinite native state".into()),
            2. => Some("MuJoCo solver warning".into()),
            _ => return Err(invalid("Unknown physics fault code")),
        };
        for (i, key) in self.axes.iter().enumerate() {
            f.positions.insert(key.clone(), w[2 + i]);
        }
        f.joints.clear();
        f.joints
            .extend_from_slice(w[joints..observations].as_chunks::<4>().0);
        if f.observations.keys().ne(self.slots.keys()) {
            return Err(invalid("Unexpected recycled observation layout"));
        }
        for (value, slot) in f.observations.values_mut().zip(self.slots.values()) {
            *value = w[observations + slot];
        }
        for record in w[sparse..].as_chunks::<2>().0 {
            let i = record[0] as usize;
            if record[0] != i as f64 || i >= self.pair_names.length() as usize {
                return Err(invalid("Invalid pair slot"));
            }
            while self.pairs.len() <= i {
                let name = self
                    .pair_names
                    .get(self.pairs.len() as u32)
                    .as_string()
                    .filter(|s| is_pair(s))
                    .ok_or_else(|| invalid("Invalid pair name"))?;
                self.pairs.push(name);
            }
            if f.observations
                .insert(self.pairs[i].clone(), record[1])
                .is_some()
            {
                return Err(invalid("Duplicate pair"));
            }
        }
        Ok(f)
    }
}

fn is_pair(k: &str) -> bool {
    k.starts_with("contact:")
        || k.starts_with("body_contact:")
        || k.starts_with("penetration_pair_mm:")
}
