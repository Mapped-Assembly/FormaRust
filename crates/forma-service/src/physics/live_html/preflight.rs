//! Copy the same compiled MuJoCo metadata as the Studio worker.
use super::super::Engine;
use forma_core::html::geometry::{self, CompiledGeom};
use serde_json::Value;
use std::{error::Error, slice};

// MuJoCo 4.1.0 mjNTEXROLE, the width of one compiled material's texture row.
const TEXTURE_ROLES: usize = 10;
type Visible = (usize, [f32; 4]);

pub(in crate::physics) fn visible_geoms(
    engine: &Engine,
    program: bool,
    kit: Option<&Value>,
) -> Result<Vec<Visible>, Box<dyn Error>> {
    // SAFETY: engine owns the compiled 4.1.0 model throughout iteration.
    // Each row has one group, body, type, material and data index, three
    // sizes and four colors. MuJoCo validates material indices.
    unsafe {
        let m = &*engine.model;
        let rows = (0..m.ngeom as usize).map(|i| {
            let material = *m.geom_matid.add(i);
            let rgba = if material < 0 {
                m.geom_rgba.add(i * 4)
            } else {
                m.mat_rgba.add(material as usize * 4)
            };
            let kind = *m.geom_type.add(i);
            let mesh = *m.geom_dataid.add(i) as usize;
            CompiledGeom {
                group: *m.geom_group.add(i),
                body: *m.geom_bodyid.add(i),
                kind,
                size: std::array::from_fn(|j| *m.geom_size.add(3 * i + j)),
                color: std::array::from_fn(|j| *rgba.add(j)),
                textured: material >= 0
                    && slice::from_raw_parts(
                        m.mat_texid.add(material as usize * TEXTURE_ROLES),
                        TEXTURE_ROLES,
                    )
                    .iter()
                    .any(|id| *id >= 0),
                mesh_faces: if kind == 7 && mesh < m.nmesh as usize {
                    *m.mesh_facenum.add(mesh)
                } else {
                    0
                },
            }
        });
        Ok(geometry::visible_geoms(rows, program, kit)?)
    }
}
