//! Emit one STEP edge for both incident faces of a spatial Boolean.
use super::*;
use crate::workbench::spatial::{Boundary, Curve};
fn len(v: Point) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}
pub(super) fn emit(file: &mut File, s: &Boundary, id: u32) -> Vec<String> {
    file.placement = Some(Placement {
        axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        origin: [0.; 3],
    });
    let vertices: Vec<_> = s
        .points
        .iter()
        .map(|&p| {
            let p = file.point(p);
            file.add(format!("VERTEX_POINT('',{p})"))
        })
        .collect();
    let edges: Vec<_> = s
        .edges
        .iter()
        .map(|e| {
            let a = s.points[e.start];
            let geometry = match &e.curve {
                Curve::Line => {
                    let pt = file.point(a);
                    let dir = file.unit_direction(sub(s.points[e.end], a));
                    let vector = file.add(format!("VECTOR('',{dir},1.)"));
                    file.add(format!("LINE('',{pt},{vector})"))
                }
                Curve::Conic {
                    center,
                    normal,
                    major,
                    minor,
                } => {
                    let r = len(*major);
                    if (r - minor).abs() < 1e-10 {
                        let frame = file.frame(*center, *normal, sub(a, *center));
                        file.add(format!("CIRCLE('',{frame},{r:.16E})"))
                    } else {
                        let frame = file.frame(*center, *normal, *major);
                        file.add(format!("ELLIPSE('',{frame},{r:.16E},{minor:.16E})"))
                    }
                }
                Curve::Cubic(net) => {
                    let points = net
                        .iter()
                        .map(|&p| file.point(p))
                        .collect::<Vec<_>>()
                        .join(",");
                    let n = (net.len() - 1) / 3;
                    let mult = (0..=n)
                        .map(|i| if i == 0 || i == n { "4" } else { "3" })
                        .collect::<Vec<_>>()
                        .join(",");
                    let knots = (0..=n)
                        .map(|i| format!("{i}."))
                        .collect::<Vec<_>>()
                        .join(",");
                    file.add(format!(
                        "B_SPLINE_CURVE_WITH_KNOTS('',3,({points}),.UNSPECIFIED.,.F.,.F.,\
                    ({mult}),({knots}),.UNSPECIFIED.)"
                    ))
                }
            };
            file.add(format!(
                "EDGE_CURVE('',{},{},{geometry},.T.)",
                vertices[e.start], vertices[e.end]
            ))
        })
        .collect();
    let mut reversed = vec![false; s.faces.len()];
    for &i in s.holes.iter().flatten().flatten() {
        reversed[i] = true
    }
    let faces: Vec<_> = s
        .faces
        .iter()
        .zip(reversed)
        .map(|(f, inner)| {
            let ring = f
                .edges
                .iter()
                .map(|&(i, up)| (edges[i].as_str(), up))
                .collect::<Vec<_>>();
            let bound = file.bound(&ring, true, inner);
            let surf = f.surface;
            let axis = surf.axis;
            let x = if axis[0].abs() < 0.8 {
                [1., 0., 0.]
            } else {
                [0., 1., 0.]
            };
            let frame = file.frame(surf.origin, axis, cross(axis, x));
            let geometry = if surf.radius > 0. {
                file.add(format!(
                    "CYLINDRICAL_SURFACE('',{frame},{:.16E})",
                    surf.radius
                ))
            } else {
                file.add(format!("PLANE('',{frame})"))
            };
            let sense = if f.forward != inner { "T" } else { "F" };
            file.add(format!(
                "ADVANCED_FACE('Feature {} face {}',({bound}),{geometry},.{sense}.)",
                surf.source, surf.index
            ))
        })
        .collect();
    file.placement = None;
    let shell = |file: &mut File, indices: &Vec<usize>| {
        let members = indices
            .iter()
            .map(|&i| faces[i].as_str())
            .collect::<Vec<_>>()
            .join(",");
        file.add(format!("CLOSED_SHELL('',({members}))"))
    };
    s.shells
        .iter()
        .zip(&s.holes)
        .map(|(indices, holes)| {
            let outer = shell(file, indices);
            if holes.is_empty() {
                file.add(format!("MANIFOLD_SOLID_BREP('Part {id}',{outer})"))
            } else {
                let voids = holes
                    .iter()
                    .map(|group| {
                        let h = shell(file, group);
                        file.add(format!("ORIENTED_CLOSED_SHELL('',*,{h},.F.)"))
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                file.add(format!("BREP_WITH_VOIDS('Part {id}',{outer},({voids}))"))
            }
        })
        .collect()
}
