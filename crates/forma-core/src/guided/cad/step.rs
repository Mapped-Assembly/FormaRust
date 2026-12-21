//! AP214 subset for planar extrusions. Each edge curve is shared by the
//! two adjacent face loops. Coordinates and length units are millimetres.
use super::{cross, sub, BTreeMap, Point, Solid};
use std::fmt::Write;

struct File {
    text: String,
    last: usize,
}

impl File {
    fn add(&mut self, entity: String) -> String {
        self.last += 1;
        writeln!(self.text, "#{}={entity};", self.last).unwrap();
        format!("#{}", self.last)
    }

    // Edges and normals of the validated rectangular extrusion are axial.
    fn direction(&mut self, vector: Point) -> String {
        let [x, y, z] = vector.map(|n| if n == 0. { 0. } else { n.signum() });
        self.add(format!("DIRECTION('',({x:?},{y:?},{z:?}))"))
    }
}

pub(super) fn write(id: &str, solid: &Solid) -> String {
    // Fixed exchange timestamp keeps retries byte-identical across platforms.
    let mut file = File {
        last: 14,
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
#4=PRODUCT('{id}','{id}','',(#3));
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
    };
    let points = solid.points.map(|coords| {
        let [x, y, z] = coords.map(|n| format!("{n:.16E}"));
        file.add(format!("CARTESIAN_POINT('',({x},{y},{z}))"))
    });
    let vertices = points
        .each_ref()
        .map(|p| file.add(format!("VERTEX_POINT('',{p})")));
    let mut curves = BTreeMap::new();
    let mut faces = Vec::new();
    for face in solid.faces {
        let mut oriented = Vec::new();
        for i in 0..4 {
            let (a, b) = (face[i], face[(i + 1) % 4]);
            let (u, v) = (a.min(b), a.max(b));
            let edge = curves.entry((u, v)).or_insert_with(|| {
                let dir = file.direction(sub(solid.points[v], solid.points[u]));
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
        let bound = file.add(format!("FACE_OUTER_BOUND('',{boundary},.T.)"));
        let [a, b, _, d] = face.map(|i| solid.points[i]);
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
    let shape = file.add(format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('',({body}),#13)"
    ));
    file.add(format!("SHAPE_DEFINITION_REPRESENTATION(#8,{shape})"));
    file.text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    file.text
}
