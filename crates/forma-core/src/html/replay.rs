//! Recorded comparison is a display capability. Only a trusted run can supply
//! the commitment. The exporter neither simulates a world nor awards credit.
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Maximum uncompressed size of an inspectable recording, before base64 encoding.
pub const MAX_RECORDING: usize = 16 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recording {
    schema: String,
    revision: String,
    service_sha256: String,
    projects: Vec<Project>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    id: String,
    title: String,
    scope: String,
    measure: String,
    unit: String,
    clock_unit: String,
    trials: Vec<Trial>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trial {
    id: String,
    title: String,
    summary: String,
    entities: Vec<Entity>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entity {
    id: String,
    verdict: String,
    details: BTreeMap<String, Value>,
    samples: Vec<Sample>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    time: f64,
    value: f64,
    label: String,
}

fn present(fields: &[&str]) -> bool {
    fields.iter().all(|s| !s.trim().is_empty())
}

fn hex(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Project {
    fn validate(&self) -> Result<(), String> {
        if !present(&[
            &self.id,
            &self.title,
            &self.scope,
            &self.measure,
            &self.unit,
            &self.clock_unit,
        ]) || !(2..=256).contains(&self.trials.len())
        {
            return Err("Expected a labeled measurement and at least two comparable trials".into());
        }
        let mut trials = BTreeSet::new();
        let mut reference = BTreeSet::new();
        for trial in &self.trials {
            if !present(&[&trial.id, &trial.title, &trial.summary])
                || !trials.insert(&trial.id)
                || !(1..=4096).contains(&trial.entities.len())
            {
                return Err("Missing or duplicate recorded trial".into());
            }
            let mut ids = BTreeSet::new();
            for entity in &trial.entities {
                if !present(&[&entity.id, &entity.verdict])
                    || !ids.insert(&entity.id)
                    || entity.details.is_empty()
                    || entity.samples.is_empty()
                {
                    return Err("Missing evidence or duplicate entity".into());
                }
                let mut previous = -1.0;
                for sample in &entity.samples {
                    if !sample.time.is_finite()
                        || sample.time < 0.0
                        || sample.time <= previous
                        || !sample.value.is_finite()
                        || sample.label.trim().is_empty()
                    {
                        return Err("Expected ordered, labeled observations".into());
                    }
                    previous = sample.time;
                }
            }
            if reference.is_empty() {
                reference = ids;
            } else if ids != reference {
                return Err("Compared trials must identify the same entities".into());
            }
        }
        Ok(())
    }
}

/// Package already committed data using the installed HTML target. The caller
/// supplies the digest from the trusted recording step and the actual binary
/// fingerprint. Neither value may be inferred from the input document.
pub fn export_replay_html(
    bytes: &[u8],
    expected_sha256: &str,
    service_sha256: &str,
) -> Result<(String, Value), String> {
    if bytes.len() > MAX_RECORDING || format!("{:x}", Sha256::digest(bytes)) != expected_sha256 {
        return Err("Recording too large or digest mismatch".into());
    }
    let data: Recording = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if data.schema != "forma.recording/1"
        || !hex(&data.revision, 40)
        || !hex(service_sha256, 64)
        || data.service_sha256 != service_sha256
        || !(1..=64).contains(&data.projects.len())
    {
        return Err("Missing projects or incompatible recording and host".into());
    }
    let mut ids = BTreeSet::new();
    for project in &data.projects {
        if !ids.insert(&project.id) {
            return Err("Duplicate project identity".into());
        }
        project.validate()?;
    }
    let capabilities = super::capabilities::recording();
    let manifest = json!({
        "format":"forma.replay-html/1", "revision":data.revision, "service_sha256":service_sha256,
        "record_sha256":expected_sha256, "projects":ids,
        "modes":capabilities["modes"],"capabilities":capabilities,
    });
    let mut assets = String::new();
    super::embed(&mut assets, "record", bytes);
    super::embed(&mut assets, "manifest", manifest.to_string().as_bytes());
    let html = include_str!("../replay_viewer.html").replace("<!--payloads-->", &assets);
    Ok((html, manifest))
}
