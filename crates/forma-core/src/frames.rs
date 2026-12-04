//! Resolve parent-relative planning geometry in the existing OI coordinate convention.
use crate::{Error, Scene, Transform};

impl Scene {
    /// Transform a point in an instance/region's local frame to scene coordinates.
    /// Fails for invalid graphs, unknown entities and arithmetic overflow.
    pub fn world_point(&self, entity_id: &str, point: [f64; 3]) -> Result<[f64; 3], Error> {
        self.validate()?;
        crate::finite(&point, "point")?;
        let mut current = Some(entity_id);
        let mut result = point;
        while let Some(id) = current {
            let (pose, parent) = if let Some(item) = self.instances.iter().find(|i| i.id == id) {
                (&item.transform, item.parent_id.as_deref())
            } else if let Some(region) = self.regions.iter().find(|r| r.id == id) {
                (&region.transform, region.parent_id.as_deref())
            } else {
                return Err(Error::new("REFERENCE", id, "Unknown frame entity"));
            };
            result = transform_point(pose, result)?;
            current = parent;
        }
        Ok(result)
    }

    /// Four rectangle corners in scene coordinates, preserving local XZ winding.
    pub fn region_world_corners(&self, region_id: &str) -> Result<[[f64; 3]; 4], Error> {
        let region = self
            .regions
            .iter()
            .find(|r| r.id == region_id)
            .ok_or_else(|| Error::new("REFERENCE", region_id, "Unknown region"))?;
        let [x, z] = region.size_xz_m.map(|v| v / 2.0);
        let mut corners = [[-x, 0.0, -z], [x, 0.0, -z], [x, 0.0, z], [-x, 0.0, z]];
        for point in &mut corners {
            *point = self.world_point(region_id, *point)?;
        }
        Ok(corners)
    }
}

fn transform_point(pose: &Transform, point: [f64; 3]) -> Result<[f64; 3], Error> {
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
