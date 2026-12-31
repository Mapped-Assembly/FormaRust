//! Match the standalone viewer's geometry after MJCF defaults, inheritance
//! and body compilation. A native-only model may use additional geometry.
use super::super::Engine;
use std::{error::Error, slice};

// MuJoCo 4.1.0 mjNTEXROLE, the width of one compiled material's texture row.
const TEXTURE_ROLES: usize = 10;
type Visible = (usize, [f32; 4]);

/// Geometry indices and resolved colors for the browser and recorded poses.
pub(in crate::physics) fn visible_geoms(
    engine: &Engine,
    program: bool,
) -> Result<Vec<Visible>, Box<dyn Error>> {
    let mut visible = Vec::new();
    // SAFETY: engine owns the compiled 4.1.0 model throughout the copy.
    // Each geometry has one group, body, type and material index. MuJoCo
    // validates material indices, whose rows have 4 colors and 10 textures.
    unsafe {
        let m = &*engine.model;
        for i in 0..m.ngeom as usize {
            if !(0..=2).contains(&*m.geom_group.add(i)) {
                continue;
            }
            let material = *m.geom_matid.add(i);
            let rgba = if material < 0 {
                m.geom_rgba.add(i * 4)
            } else {
                m.mat_rgba.add(material as usize * 4)
            };
            let color: [f32; 4] = std::array::from_fn(|j| *rgba.add(j));
            if color[3] == 0. {
                continue;
            }
            // Interactive Cartesian scenes include the static world in their
            // pose stream. Plane extents are for display only, as in MJCF.
            let world = *m.geom_bodyid.add(i) == 0;
            let kind = *m.geom_type.add(i);
            let plane = program
                && world
                && kind == 0
                && *m.geom_size.add(3 * i) > 0.
                && *m.geom_size.add(3 * i + 1) > 0.;
            if !plane && (world || !matches!(kind, 2 | 5 | 6)) {
                return Err(format!("model.geom[{i}]: unsupported visible geometry. Use a body-local sphere, cylinder or box.").into());
            }
            if material >= 0
                && slice::from_raw_parts(
                    m.mat_texid.add(material as usize * TEXTURE_ROLES),
                    TEXTURE_ROLES,
                )
                .iter()
                .any(|id| *id >= 0)
            {
                return Err(format!(
                    "model.geom[{i}].material: textures are unsupported. Use a solid RGBA color."
                )
                .into());
            }
            visible.push((i, color));
        }
    }
    if visible.is_empty() {
        return Err(
            "model.geom: no visible geometry. Enable a body-local primitive in groups 0 to 2."
                .into(),
        );
    }
    Ok(visible)
}
