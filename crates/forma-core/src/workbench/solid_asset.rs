//! Lower OpenForma's validated, centred primitives into editable workbench nodes.
//! No Python source or faceted Boolean fallback participates in authoring.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Specification {
    schema_id: String,
    operations: Vec<Operation>,
    #[serde(default)]
    material: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Coordinates {
    x_mm: f64,
    y_mm: f64,
    z_mm: f64,
}

#[derive(Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
enum OperationKind {
    #[default]
    Add,
    Cut,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shape {
    Box,
    Cylinder,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    shape: Shape,
    #[serde(default)]
    operation: OperationKind,
    size: Coordinates,
    #[serde(default)]
    center: Coordinates,
    #[serde(default)]
    axis_labels: bool,
}

fn lower(spec: Specification) -> R<Vec<Node>> {
    if spec.schema_id != "forma.solid-asset/1" {
        return Err("Expected forma.solid-asset/1".into());
    }
    // Two nodes for the first shape, three for each following Boolean.
    if !(1..=32).contains(&spec.operations.len()) {
        return Err("Expected 1–32 operations within the workbench feature limit".into());
    }
    if spec.material.len() > 128 || spec.material.chars().any(char::is_control) {
        return Err("Invalid material label".into());
    }
    let mut nodes = Vec::new();
    let mut result = None;
    for (index, op) in spec.operations.into_iter().enumerate() {
        if op.axis_labels {
            return Err("axis_labels engraving is unsupported by forma-solid".into());
        }
        if index == 0 && op.operation != OperationKind::Add {
            return Err("First operation must add a solid".into());
        }
        let Coordinates {
            x_mm: x,
            y_mm: y,
            z_mm: z,
        } = op.center;
        let Coordinates {
            x_mm: width,
            y_mm: depth,
            z_mm: height,
        } = op.size;
        if [width, depth, height]
            .iter()
            .any(|d| *d <= 0. || *d > 10_000.)
            || [x, y, z].iter().any(|v| v.abs() > 10_000.)
        {
            return Err("Dimensions or coordinates outside OpenForma limits".into());
        }
        let outline = match op.shape {
            Shape::Box => Kind::Rectangle {
                x,
                y,
                width,
                height: depth,
            },
            Shape::Cylinder if width == depth => Kind::Circle {
                x,
                y,
                radius: width / 2.,
            },
            Shape::Cylinder => return Err("Cylinder diameters must match".into()),
        };
        let mut add = |name: &str, feature, z| {
            let id = nodes.len() as Id + 1;
            nodes.push(Node {
                step_assembly: None,
                finish: None,
                id,
                feature,
                name: format!("Operation {index} {name}"),
                material: spec.material.clone(),
                pose: Pose {
                    z,
                    ..Pose::default()
                },
            });
            id
        };
        let profile = add("profile", outline, 0.);
        let right = add(
            "extrusion",
            Kind::Extrude { profile, height },
            z - height / 2.,
        );
        result = Some(match result {
            None => right,
            Some(left) => add(
                "Boolean",
                Kind::Boolean {
                    exact: true,
                    preview_steps: None,
                    left,
                    right,
                    mode: match op.operation {
                        OperationKind::Add => Mode::Union,
                        OperationKind::Cut => Mode::Cut,
                    },
                },
                0.,
            ),
        });
    }
    Ok(nodes)
}

/// Geometry and reloadable design prepared entirely before publication.
pub struct SolidAsset {
    /// Authoritative STEP geometry.
    pub step: String,
    /// Binary preview in millimetres.
    pub stl: Vec<u8>,
    /// Workbench load transaction to regenerate the same geometry.
    pub tree: String,
    /// Analytic measurements and kernel version for the manifest.
    pub receipt: Value,
}

/// Author one supported OpenForma specification in millimetres.
pub fn author(input: &[u8]) -> R<SolidAsset> {
    let spec: Specification = serde_json::from_slice(input).map_err(|e| e.to_string())?;
    let nodes = lower(spec)?;
    let scene = build(&nodes)?;
    let [body] = scene.bodies.as_slice() else {
        return Err("Expected one final Boolean result".into());
    };
    let shape = body
        .shape
        .as_ref()
        .ok_or("Expected an analytic sectional solid")?;
    let measures = crate::guided::cad::step::stock_measures(shape)?;
    let count = measures.len();
    let volume = shape.volume();
    if count == 0 || !volume.is_finite() || volume <= 0. {
        return Err("Expected positive-volume solid geometry".into());
    }
    let step = crate::guided::cad::step::mixed(&[(body.id, &body.mesh, Some(shape), None, None)])?;
    let [lo, hi] = section_bounds(shape);
    inspection::verify_export(&step, &measures, volume, [lo, hi])?;
    let receipt = json!({
        "schema_id": "forma.solid-result/1",
        "kernel_version": env!("CARGO_PKG_VERSION"),
        "geometry": {
            "bounds_min_xyz_mm": lo, "bounds_max_xyz_mm": hi,
            "dimensions_xyz_mm": sub(hi, lo),
            "volume_mm3": volume, "solid_count": count
        }
    });
    Ok(SolidAsset {
        step,
        receipt,
        tree: json!({"op":"load", "nodes": nodes}).to_string(),
        stl: binary_stl(&body.mesh)?,
    })
}

// The only supported transforms are translations. Each circular cross-section
// starts as four quadrant arcs, and sectional Booleans only subdivide them.
// Their remaining endpoints therefore include all coordinate extrema.
fn section_bounds(shape: &kernel::Solid) -> [P; 2] {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for layer in &shape.layers {
        for edge in layer.loops.iter().flatten() {
            for z in [layer.lo, layer.hi] {
                let p = shape.world([edge.a[0], edge.a[1], z]);
                for axis in 0..3 {
                    lo[axis] = lo[axis].min(p[axis]);
                    hi[axis] = hi[axis].max(p[axis]);
                }
            }
        }
    }
    [lo, hi]
}

// Sectional preview faces are convex trapezoids or triangles. Binary STL
// uses f32, so reject faces that collapse when converted to preview units.
fn binary_stl(mesh: &Mesh) -> R<Vec<u8>> {
    let mut bytes = vec![0; 80];
    let count: usize = mesh.iter().map(|f| f.len() - 2).sum();
    bytes.extend_from_slice(&(count as u32).to_le_bytes());
    for face in mesh {
        for edge in face[1..].windows(2) {
            let tri = [face[0], edge[0], edge[1]].map(|p| p.map(|v| f64::from(v as f32)));
            let n = unit(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0])));
            if !norm(n).is_finite() || dot(n, normal(face)) <= 0. {
                return Err("STL triangle collapsed or inverted at preview precision".into());
            }
            for p in [n, tri[0], tri[1], tri[2]] {
                for coord in p {
                    bytes.extend_from_slice(&(coord as f32).to_le_bytes());
                }
            }
            bytes.extend_from_slice(&[0, 0]);
        }
    }
    Ok(bytes)
}
