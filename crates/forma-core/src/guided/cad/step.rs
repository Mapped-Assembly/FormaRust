//! AP214 subset for planar and cylindrical faces. Each edge curve is shared by the
//! two adjacent face loops. Coordinates and length units are millimetres.
use super::{cross, sub, BTreeMap, Point, Solid};
use std::fmt::Write;
mod curved;
pub(crate) mod rotary;
mod wire;
pub(super) use curved::{
    extrusion, placed_profile, placed_turning, profile, revolve, revolve_with_angle,
};
pub(super) use wire::Wire;

/// Orthonormal local axes in assembly coordinates, and translation in mm.
#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub axes: [Point; 3],
    pub origin: Point,
}
impl Placement {
    pub fn vector(self, v: Point) -> Point {
        std::array::from_fn(|i| {
            self.axes[0][i] * v[0] + self.axes[1][i] * v[1] + self.axes[2][i] * v[2]
        })
    }
    pub fn point(self, p: Point) -> Point {
        let v = self.vector(p);
        std::array::from_fn(|i| self.origin[i] + v[i])
    }
}

pub(crate) struct File {
    pub(crate) text: String,
    pub(crate) last: usize,
    placement: Option<Placement>,
}

impl File {
    pub(crate) fn add(&mut self, entity: String) -> String {
        self.last += 1;
        writeln!(self.text, "#{}={entity};", self.last).unwrap();
        format!("#{}", self.last)
    }

    // Preserve legacy axial output while retaining oblique edge and plane directions.
    fn direction(&mut self, vector: Point) -> String {
        if self.placement.is_some() || vector.iter().filter(|&&v| v != 0.).count() > 1 {
            return self.unit_direction(vector);
        }
        let [x, y, z] = vector.map(|n| if n == 0. { 0. } else { n.signum() });
        self.add(format!("DIRECTION('',({x:?},{y:?},{z:?}))"))
    }
}

pub(crate) fn header(id: &str) -> File {
    product_header(id, id, id)
}

pub(crate) fn product_header(id: &str, product: &str, name: &str) -> File {
    // Fixed exchange timestamp keeps retries byte-identical across platforms.
    File {
        last: 14,
        placement: None,
        text: format!(
            "ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Forma rectangular solid, mm'),'2;1');
FILE_NAME('{id}.step','1970-01-01T00:00:00',('Forma'),('Forma'),'FormaRust','FormaRust','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));
ENDSEC;
DATA;
#1=APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#2=APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#1);
#3=PRODUCT_CONTEXT('',#1,'mechanical');
#4=PRODUCT('{product}','{name}','',(#3));
#5=PRODUCT_DEFINITION_FORMATION('','',#4);
#6=PRODUCT_DEFINITION_CONTEXT('part definition',#1,'design');
#7=PRODUCT_DEFINITION('design','',#5,#6);
#8=PRODUCT_DEFINITION_SHAPE('','',#7);
#9=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));
#10=(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.));
#11=(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT());
#12=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-7),#9,'distance_accuracy_value','');
#13=(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#12))
GLOBAL_UNIT_ASSIGNED_CONTEXT((#9,#10,#11)) REPRESENTATION_CONTEXT('3D',''));
#14=PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#4));
"
        ),
    }
}

pub(super) fn write(id: &str, solid: &Solid) -> String {
    render(id, 0, &solid.points, &solid.faces, &[])
}

// Reserve a separate entity range per part. The final STEP can reuse the
// accepted topology verbatim even after a restart.
const STRIDE: usize = 1000;
// Keep old checkpoint bytes stable. Large grids use a distinct entity range.
fn extended_base(index: usize) -> usize {
    1_000_000 + 5_000 * index
}

pub(super) fn render(
    id: &str,
    index: usize,
    coords: &[Point],
    loops: &[[usize; 4]],
    holes: &[[usize; 4]],
) -> String {
    let trims: Vec<_> = holes.iter().map(|h| vec![*h]).collect();
    trimmed(id, index, coords, loops, &trims)
}

pub(super) fn trimmed(
    id: &str,
    index: usize,
    coords: &[Point],
    loops: &[[usize; 4]],
    holes: &[Vec<[usize; 4]>],
) -> String {
    let mut file = header(id);
    let large = coords.len() > 48;
    file.last += if large {
        extended_base(index)
    } else {
        STRIDE * index
    };
    let points: Vec<_> = coords
        .iter()
        .map(|coords| {
            let [x, y, z] = coords.map(|n| format!("{n:.16E}"));
            file.add(format!("CARTESIAN_POINT('',({x},{y},{z}))"))
        })
        .collect();
    let vertices: Vec<_> = points
        .iter()
        .map(|p| file.add(format!("VERTEX_POINT('',{p})")))
        .collect();
    let mut curves = BTreeMap::new();
    let mut faces = Vec::new();
    for (index, face) in loops.iter().enumerate() {
        let mut bounds = Vec::new();
        for (ring, kind) in std::iter::once((face, "FACE_OUTER_BOUND")).chain(
            holes
                .get(index)
                .into_iter()
                .flatten()
                .map(|r| (r, "FACE_BOUND")),
        ) {
            let mut oriented = Vec::new();
            for i in 0..4 {
                let (a, b) = (ring[i], ring[(i + 1) % 4]);
                let (u, v) = (a.min(b), a.max(b));
                let edge = curves.entry((u, v)).or_insert_with(|| {
                    let dir = file.direction(sub(coords[v], coords[u]));
                    let vector = file.add(format!("VECTOR('',{dir},1.)"));
                    let line = file.add(format!("LINE('',{},{vector})", points[u]));
                    file.add(format!(
                        "EDGE_CURVE('',{},{},{line},.T.)",
                        vertices[u], vertices[v]
                    ))
                });
                let sense = if a == u { ".T." } else { ".F." };
                oriented.push(file.add(format!("ORIENTED_EDGE('',*,*,{edge},{sense})")));
            }
            let boundary = file.add(format!("EDGE_LOOP('',({}))", oriented.join(",")));
            bounds.push(file.add(format!("{kind}('',{boundary},.T.)")));
        }
        let bound = bounds.join(",");
        let [a, b, _, d] = face.map(|i| coords[i]);
        let normal = file.direction(cross(sub(b, a), sub(d, a)));
        let reference = file.direction(sub(b, a));
        let axes = file.add(format!(
            "AXIS2_PLACEMENT_3D('',{},{normal},{reference})",
            points[face[0]]
        ));
        let plane = file.add(format!("PLANE('',{axes})"));
        faces.push(file.add(format!("ADVANCED_FACE('',({bound}),{plane},.T.)")));
    }
    let shell = file.add(format!("CLOSED_SHELL('',({}))", faces.join(",")));
    let body = file.add(format!("MANIFOLD_SOLID_BREP('{id}',{shell})"));
    debug_assert!(
        file.last
            < if large {
                extended_base(index + 1)
            } else {
                (index + 1) * STRIDE
            }
    );
    finish(file, &body)
}

fn finish(mut file: File, body: &str) -> String {
    let shape = file.add(format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('',({body}),#13)"
    ));
    file.add(format!("SHAPE_DEFINITION_REPRESENTATION(#8,{shape})"));
    file.text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    file.text
}

/// Combine our checked part files without rebuilding their faces or curves.
pub(super) fn bundle(parts: &[String]) -> Result<String, String> {
    let mut file = header("assembly");
    let mut ids = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let start = format!("#{}=CARTESIAN_POINT(", 15 + STRIDE * i);
        let from = part
            .find(&start)
            .or_else(|| part.find(&format!("#{}=CARTESIAN_POINT(", 15 + wire::base(i))))
            .or_else(|| part.find(&format!("#{}=CARTESIAN_POINT(", 15 + extended_base(i))))
            .ok_or("Missing component geometry")?;
        let mut found = false;
        for line in part[from..].lines() {
            writeln!(file.text, "{line}").unwrap();
            if let Some((id, _)) = line.split_once("=MANIFOLD_SOLID_BREP(") {
                ids.push(id);
                found = true;
                break;
            }
        }
        if !found {
            return Err("Missing component solid".into());
        }
    }
    file.last = STRIDE * parts.len();
    Ok(finish(file, &ids.join(",")))
}

mod planar;
mod spatial;
#[cfg(test)]
pub(crate) use planar::workbench;

mod analytic;
pub(crate) use analytic::emit as emit_stock;
pub(crate) use analytic::{knots, stock_measures};
pub(crate) use planar::mixed;

/// Verify incidence and count connected material shells before committing edits.
pub(crate) fn validate_section(shape: &crate::workbench::kernel::Solid) -> Result<usize, String> {
    analytic::emit(&mut header("validate"), shape, 0, None).map(|parts| parts.len())
}
