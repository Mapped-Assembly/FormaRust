//! Authored display tracks. These never command machines or change physical poses.
use crate::{identifier, Error, Scene};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Deserialize)]
struct Timeline {
    duration: f64,
    #[serde(rename = "loop")]
    _repeat: bool,
    tracks: Vec<Track>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Track {
    id: String,
    instance_id: String,
    part_id: Option<String>,
    keys: Vec<Key>,
}
#[derive(Deserialize)]
struct Key {
    id: String,
    time: f64,
    position: [f64; 3],
    rotation: [f64; 3],
    visible: Option<bool>,
}

fn invalid(message: &str) -> Error {
    Error::new("ANIMATION", "animation", message)
}

pub(crate) fn validate(scene: &Scene, value: &Value) -> Result<(), Error> {
    let timeline: Timeline =
        serde_json::from_value(value.clone()).map_err(|e| invalid(&e.to_string()))?;
    if !(0.5..=120.).contains(&timeline.duration) || timeline.tracks.len() > 1000 {
        return Err(invalid("Invalid duration or track count"));
    }
    let mut targets = HashSet::new();
    let mut count = 0;
    for track in timeline.tracks {
        let instance = scene
            .instances
            .iter()
            .find(|i| i.id == track.instance_id)
            .ok_or_else(|| invalid("Unknown instance"))?;
        let target = format!(
            "{}:{}",
            instance.id,
            track.part_id.as_deref().unwrap_or("instance")
        );
        if track.id != target || !targets.insert(target) || track.keys.is_empty() {
            return Err(invalid("Invalid or duplicate target"));
        }
        if let Some(part) = &track.part_id {
            identifier(part, "animation.partId")?;
            let source = scene
                .source_oi
                .as_ref()
                .ok_or_else(|| invalid("Part tracks require bundled geometry"))?;
            let asset = if let Some(version) = &instance.cloud_version_id {
                source["bundledVersions"]
                    .as_array()
                    .and_then(|rows| rows.iter().find(|r| r["cloudVersionId"] == *version))
                    .map(|r| &r["asset"])
            } else {
                source["bundledAssets"]
                    .as_array()
                    .and_then(|rows| rows.iter().find(|r| r["id"] == instance.asset_id))
            };
            if !asset.is_some_and(|a| {
                a["id"] == instance.asset_id
                    && a["parts"]
                        .as_array()
                        .is_some_and(|parts| parts.iter().any(|p| p["id"] == *part))
            }) {
                return Err(invalid("Unknown bundled component"));
            }
        }
        let mut times = HashSet::new();
        let mut ids = HashSet::new();
        for key in track.keys {
            count += 1;
            identifier(&key.id, "animation.key.id")?;
            if count > 10000
                || !(0.0..=timeline.duration).contains(&key.time)
                || !times.insert(if key.time == 0. {
                    0
                } else {
                    key.time.to_bits()
                })
                || !ids.insert(key.id)
                || (track.part_id.is_some() && key.visible.is_some())
                || key
                    .position
                    .iter()
                    .chain(key.rotation.iter())
                    .any(|n| !n.is_finite() || n.abs() > 1e6)
            {
                return Err(invalid("Invalid or duplicate keyframe"));
            }
        }
    }
    Ok(())
}
