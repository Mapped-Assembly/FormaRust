//! Live HTML eligibility uses MuJoCo's compiled rows, never source XML defaults.
use serde::Deserialize;
use serde_json::Value;

/// One row in model order. The adapter resolves material color and all texture roles.
#[derive(Deserialize)]
pub struct CompiledGeom {
    /// Compiled visibility group.
    pub group: i32,
    /// Owning body index, zero for the world.
    pub body: i32,
    /// MuJoCo geometry type.
    pub kind: i32,
    /// Compiled half extents in metres.
    pub size: [f64; 3],
    /// Resolved solid RGBA, including material overrides.
    pub color: [f32; 4],
    /// Whether any material texture slot is assigned.
    pub textured: bool,
    /// Compiled triangle count, zero without a mesh.
    pub mesh_faces: i32,
}

/// Keep the original indices for diagnostics and the native delivery recording.
/// A delivery recording has no live viewer kit or indexed mesh payload.
pub fn visible_geoms(
    rows: impl IntoIterator<Item = CompiledGeom>,
    program: bool,
    kit: Option<&Value>,
) -> Result<Vec<(usize, [f32; 4])>, String> {
    let mut visible = Vec::new();
    for (i, g) in rows.into_iter().enumerate() {
        if !(0..=2).contains(&g.group) || g.color[3] == 0. {
            continue;
        }
        let plane = program && g.body == 0 && g.kind == 0 && g.size[0] > 0. && g.size[1] > 0.;
        if !plane && (g.body <= 0 || !matches!(g.kind, 2 | 5 | 6 | 7)) {
            return Err(format!("model.geom[{i}]: unsupported visible geometry (type {}). Use a body-local sphere, cylinder, box or mesh.", g.kind));
        }
        if g.kind == 7 {
            let Some(kit) = kit else {
                return Err(format!("model.geom[{i}]: delivery recordings require primitives. Use live HTML for a mesh."));
            };
            if kit["indexed_mesh"] != true {
                return Err(format!("model.geom[{i}]: this viewer lacks mesh support. Rebuild the live kit with the current Studio."));
            }
            if g.mesh_faces <= 0 {
                return Err(format!(
                    "model.geom[{i}]: missing compiled mesh faces. Supply a triangulated mesh."
                ));
            }
        }
        if g.textured {
            return Err(format!(
                "model.geom[{i}].material: textures are unsupported. Use a solid RGBA color."
            ));
        }
        visible.push((i, g.color));
    }
    if visible.is_empty() {
        return Err(
            "model.geom: no visible geometry. Enable a body-local shape in groups 0 to 2.".into(),
        );
    }
    Ok(visible)
}

/// Bind worker metadata to the exact configuration selected by the verified archive.
#[derive(Deserialize)]
pub struct StudioGeometry {
    configuration_sha256: String,
    geoms: Vec<CompiledGeom>,
}

impl StudioGeometry {
    pub(super) fn check(self, world: &Value, kit: &Value) -> Result<(), String> {
        if world["target"]["configuration_sha256"] != self.configuration_sha256 {
            return Err("model: compiled configuration mismatch. Reopen the checkpoint.".into());
        }
        visible_geoms(
            self.geoms,
            world["profile"] == "interactive-program/1",
            Some(kit),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(kind: i32) -> CompiledGeom {
        CompiledGeom {
            group: 2,
            body: 1,
            kind,
            size: [1., 1., 0.],
            color: [1.; 4],
            textured: false,
            mesh_faces: 12,
        }
    }

    #[test]
    fn only_programs_show_finite_world_planes() {
        let plane = || CompiledGeom { body: 0, ..row(0) };
        assert!(visible_geoms([plane()], true, None).is_ok());
        assert!(visible_geoms([plane()], false, None).is_err());
        assert!(visible_geoms([row(0)], true, None).is_err());
        for size in [[0., 1., 1.], [1., 0., 1.]] {
            assert!(visible_geoms([CompiledGeom { size, ..plane() }], true, None).is_err());
        }
        let kit = json!({"indexed_mesh":true});
        for kind in [2, 5, 6, 7] {
            assert!(visible_geoms(
                [CompiledGeom {
                    body: 0,
                    ..row(kind)
                }],
                true,
                Some(&kit)
            )
            .is_err());
        }
    }

    #[test]
    fn hidden_rows_do_not_renumber_visible_errors() {
        let hidden = || CompiledGeom {
            group: 3,
            textured: true,
            ..row(3)
        };
        let clear = || CompiledGeom {
            color: [0.; 4],
            ..row(7)
        };
        assert!(visible_geoms([hidden(), clear()], false, None).is_err());
        let valid =
            visible_geoms([hidden(), clear(), row(2), row(5), row(6)], false, None).unwrap();
        assert_eq!(valid, vec![(2, [1.; 4]), (3, [1.; 4]), (4, [1.; 4])]);
        let err = visible_geoms([hidden(), clear(), row(3)], false, None).unwrap_err();
        assert!(err.starts_with("model.geom[2]"));
    }

    #[test]
    fn require_compiled_faces_and_a_capable_viewer() {
        let kit = json!({"indexed_mesh":true});
        assert!(visible_geoms([row(7)], false, Some(&kit)).is_ok());
        assert!(visible_geoms([row(7)], false, None).is_err());
        assert!(visible_geoms([row(7)], false, Some(&json!({}))).is_err());
        for bad in [
            CompiledGeom {
                mesh_faces: 0,
                ..row(7)
            },
            CompiledGeom {
                textured: true,
                ..row(7)
            },
        ] {
            assert!(visible_geoms([bad], false, Some(&kit)).is_err());
        }
        let stale = StudioGeometry {
            configuration_sha256: "other".into(),
            geoms: vec![row(7)],
        };
        assert!(stale
            .check(&json!({"target":{"configuration_sha256":"current"}}), &kit)
            .is_err());
    }
}
