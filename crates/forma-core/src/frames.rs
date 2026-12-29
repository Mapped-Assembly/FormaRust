//! Resolve parent-relative planning geometry in the existing OI coordinate convention.
use crate::{Error, Region, Scene, Transform};

impl Scene {
    /// Validate the final candidate once, then check composed transforms for overflow.
    /// The immutable borrow keeps the parent graph fixed throughout traversal.
    pub(crate) fn validate_world_frames(&self) -> Result<(), Error> {
        self.validate()?;
        for instance in &self.instances {
            self.world_point_validated(&instance.id, [0.0; 3])?;
        }
        for region in &self.regions {
            self.region_corners_validated(region)?;
        }
        Ok(())
    }

    /// Transform a point in an instance/region's local frame to scene coordinates.
    /// Fails for invalid graphs, unknown entities and arithmetic overflow.
    pub fn world_point(&self, entity_id: &str, point: [f64; 3]) -> Result<[f64; 3], Error> {
        self.validate()?;
        self.world_point_validated(entity_id, point)
    }

    // Only traverse a validated graph: a parent cycle would never terminate.
    fn world_point_validated(&self, entity_id: &str, point: [f64; 3]) -> Result<[f64; 3], Error> {
        crate::finite(&point, "point")?;
        let mut current = Some(entity_id);
        let mut result = point;
        while let Some(id) = current {
            let (pose, parent) = self.frame_step(id)?;
            result = transform_point(pose, result)?;
            current = parent;
        }
        Ok(result)
    }

    // Shared with mesh compilation, which resolves each chain once per surface.
    pub(crate) fn frame_step(&self, id: &str) -> Result<(&Transform, Option<&str>), Error> {
        if let Some(item) = self.instances.iter().find(|i| i.id == id) {
            Ok((&item.transform, item.parent_id.as_deref()))
        } else if let Some(region) = self.regions.iter().find(|r| r.id == id) {
            Ok((&region.transform, region.parent_id.as_deref()))
        } else {
            Err(Error::new("REFERENCE", id, "Unknown frame entity"))
        }
    }

    /// Four rectangle corners in scene coordinates, preserving local XZ winding.
    pub fn region_world_corners(&self, region_id: &str) -> Result<[[f64; 3]; 4], Error> {
        let region = self
            .regions
            .iter()
            .find(|r| r.id == region_id)
            .ok_or_else(|| Error::new("REFERENCE", region_id, "Unknown region"))?;
        self.validate()?;
        self.region_corners_validated(region)
    }

    fn region_corners_validated(&self, region: &Region) -> Result<[[f64; 3]; 4], Error> {
        let [x, z] = region.size_xz_m.map(|v| v / 2.0);
        let mut corners = [[-x, 0.0, -z], [x, 0.0, -z], [x, 0.0, z], [-x, 0.0, z]];
        for point in &mut corners {
            *point = self.world_point_validated(&region.id, *point)?;
        }
        Ok(corners)
    }
}

pub(crate) fn transform_point(pose: &Transform, point: [f64; 3]) -> Result<[f64; 3], Error> {
    // Three.js intrinsic XYZ equals Rx * Ry * Rz; column-vector application is Z, Y, X.
    let [x, y, z] = pose
        .rotation_xyz_deg
        .map(|v| v.rem_euclid(360.0).to_radians());
    let (sz, cz) = z.sin_cos();
    let (sy, cy) = y.sin_cos();
    let (sx, cx) = x.sin_cos();
    let [a, b, c] = point;
    let [a, b, c] = [cz * a - sz * b, sz * a + cz * b, c];
    let [a, b, c] = [cy * a + sy * c, b, -sy * a + cy * c];
    let result = [
        a + pose.translation_m[0],
        cx * b - sx * c + pose.translation_m[1],
        sx * b + cx * c + pose.translation_m[2],
    ];
    crate::finite(&result, "world_point")?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        edit::{Command, Editor, Operation},
        oi,
        publication::{prepare, Placement},
        SCENE_VALIDATIONS, SCHEMA_VERSION,
    };

    fn layout(count: usize, nested: bool, regions: usize) -> Scene {
        let mut scene =
            oi::import(include_str!("../../../fixtures/room-table.oi.json"), "room").unwrap();
        let prototype = scene.instances.pop().unwrap();
        for i in 0..count {
            let mut item = prototype.clone();
            item.id = format!("table-{i}");
            item.parent_id = (nested && i > 0).then(|| format!("table-{}", i - 1));
            scene.instances.push(item);
        }
        for i in 0..regions {
            scene.regions.push(Region {
                id: format!("zone-{i}"),
                name: "Zone".into(),
                parent_id: Some("table-0".into()),
                transform: Transform::default(),
                size_xz_m: [1.0; 2],
            });
        }
        scene
    }

    #[test]
    fn final_validation_count_is_independent_of_layout() {
        for scene in [
            layout(1024, false, 0),
            layout(128, true, 0),
            layout(1, false, 128),
        ] {
            let mut editor = Editor::new(scene.clone()).unwrap();
            SCENE_VALIDATIONS.set(0);
            editor
                .apply(Command {
                    schema_version: SCHEMA_VERSION.into(),
                    command_id: "move".into(),
                    scene_id: scene.id.clone(),
                    expected_scene_revision: scene.revision,
                    action: Operation::SetInstanceTransform {
                        instance_id: "table-0".into(),
                        transform: Transform::default(),
                    },
                })
                .unwrap();
            assert_eq!(SCENE_VALIDATIONS.get(), 1);

            let mut asset = scene.assets[0].clone();
            asset.filesystem_version = Some(1);
            asset.manifest_path = Some("generated/v1/manifest.json".into());
            let mut instance = scene.instances[0].clone();
            instance.id = "inserted".into();
            instance.asset_version = Some(1);
            prepare(
                &scene,
                scene.revision,
                asset,
                &Placement::Insert { instance },
                |_, _| {
                    // Publication separately validates the input before this hook.
                    SCENE_VALIDATIONS.set(0);
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(SCENE_VALIDATIONS.get(), 1);
        }
    }

    #[test]
    fn standalone_queries_validate_even_unrelated_frames() {
        let mut scene = layout(2, false, 1);
        for (parent, code) in [("missing", "REFERENCE"), ("table-1", "CYCLE")] {
            scene.instances[1].parent_id = Some(parent.into());
            assert_eq!(
                scene.world_point("table-0", [0.0; 3]).unwrap_err().code,
                code
            );
            assert_eq!(scene.region_world_corners("zone-0").unwrap_err().code, code);
        }
    }

    #[test]
    fn composed_overflow_in_an_origin_or_later_corner_is_rejected() {
        let mut scene = layout(2, true, 1);
        scene.instances[0].transform = Transform::default();
        scene.instances[0].transform.translation_m[0] = f64::MAX;
        scene.instances[1].transform.translation_m[0] = f64::MAX;
        assert_eq!(
            scene.validate_world_frames().unwrap_err().code,
            "NON_FINITE"
        );
        scene.instances[1].transform = Transform::default();
        scene.validate_world_frames().unwrap();
        // The negative X corner is finite but the positive one overflows.
        scene.regions[0].size_xz_m[0] = f64::MAX;
        assert_eq!(
            scene.validate_world_frames().unwrap_err().code,
            "NON_FINITE"
        );
    }
}
