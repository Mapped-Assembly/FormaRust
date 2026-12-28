//! AP214 sheet models. The support surface and trimming pcurves remain
//! independent of display tolerance. Opposite seam uses share an edge.
use super::curve::Arc;
use super::*;
use crate::guided::cad::step::{header, knots, File};
fn flag(b: bool) -> &'static str {
    if b {
        ".T."
    } else {
        ".F."
    }
}
fn real(x: f64) -> String {
    format!("{x:.16E}")
}
fn point(f: &mut File, p: &[f64]) -> String {
    let q = p.iter().copied().map(real).collect::<Vec<_>>().join(",");
    f.add(format!("CARTESIAN_POINT('',({q}))"))
}
fn curve(f: &mut File, axis: &Spline, points: Vec<String>, weights: Vec<f64>) -> String {
    let (m, k) = knots(axis);
    let d = axis.degree;
    let pts = points.join(",");
    let weights = weights.into_iter().map(real).collect::<Vec<_>>().join(",");
    f.add(format!("(BOUNDED_CURVE() B_SPLINE_CURVE({d},({pts}),.UNSPECIFIED.,.F.,.F.) B_SPLINE_CURVE_WITH_KNOTS(({m}),({k}),.UNSPECIFIED.) CURVE() GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE(({weights})) REPRESENTATION_ITEM(''))"))
}
fn support(f: &mut File, p: &Patch, periodic: [bool; 2]) -> String {
    let mut rows = vec![];
    let mut weights = vec![];
    for row in &p.net {
        let pts = row
            .iter()
            .map(|v| point(f, &v[..3]))
            .collect::<Vec<_>>()
            .join(",");
        let w = row.iter().map(|v| real(v[3])).collect::<Vec<_>>().join(",");
        rows.push(format!("({pts})"));
        weights.push(format!("({w})"));
    }
    let (a, b) = knots(&p.u);
    let (c, d) = knots(&p.v);
    let basis = format!(
        "{},{},({}),.UNSPECIFIED.,{},{},.F.",
        p.u.degree,
        p.v.degree,
        rows.join(","),
        flag(periodic[0]),
        flag(periodic[1])
    );
    let spans = format!("({a}),({c}),({b}),({d}),.UNSPECIFIED.");
    if p.net.iter().flatten().all(|q| q[3] == 1.) {
        f.add(format!("B_SPLINE_SURFACE_WITH_KNOTS('',{basis},{spans})"))
    } else {
        f.add(format!("(BOUNDED_SURFACE() B_SPLINE_SURFACE({basis}) B_SPLINE_SURFACE_WITH_KNOTS({spans}) GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_SURFACE(({})) REPRESENTATION_ITEM('') SURFACE())",weights.join(",")))
    }
}
fn pcurve(f: &mut File, s: &str, ctx: &str, arc: Arc) -> String {
    let mut pts = vec![point(f, &arc.0)];
    let mut weights = vec![1.];
    if let Some([x, y, w]) = arc.1 {
        pts.push(point(f, &[x, y]));
        weights.push(w)
    }
    pts.push(point(f, &arc.2));
    weights.push(1.);
    let mut k = vec![0.; pts.len()];
    k.extend(vec![1.; pts.len()]);
    let line = curve(
        f,
        &Spline {
            degree: pts.len() - 1,
            knots: k,
        },
        pts,
        weights,
    );
    let rep = f.add(format!("DEFINITIONAL_REPRESENTATION('',({line}),{ctx})"));
    f.add(format!("PCURVE('',{s},{rep})"))
}
impl Surface {
    // Rotate a cyclic net to put the cut outside all lifted trims. No
    // approximation or pole insertion is needed for a simple knot seam.
    fn rebase(&mut self, k: usize) -> R<()> {
        let axis = if k == 0 { &mut self.u } else { &mut self.v };
        if !axis.periodic {
            return Ok(());
        }
        let n = if k == 0 {
            self.net.len()
        } else {
            self.net[0].len()
        };
        let knots = axis.basis(n)?.knots;
        let d = axis.degree;
        for i in 0..n {
            let t = knots[d + i];
            let mut wires = self.trims.clone();
            let mut ok = true;
            for w in &mut wires {
                let delta = t + (w.points[0][k] - t).floor();
                for x in w
                    .points
                    .iter_mut()
                    .map(|v| &mut v[k])
                    .chain(w.handles.iter_mut().flatten().map(|v| &mut v[k]))
                {
                    *x -= delta;
                    ok &= *x > 1e-9 && *x < 1. - 1e-9;
                }
            }
            if !ok {
                continue;
            }
            self.trims = wires;
            if i == 0 {
                return Ok(());
            }
            axis.knots = (0..knots.len())
                .map(|j| {
                    let index = i + j;
                    knots[index % n] + (index / n) as f64 - t
                })
                .collect();
            axis.knots[d] = 0.;
            axis.knots[n + d] = 1.;
            if k == 0 {
                self.net.rotate_left(i)
            } else {
                for row in &mut self.net {
                    row.rotate_left(i)
                }
            }
            return Ok(());
        }
        Err("No free knot seam for STEP export".into())
    }
    fn face(&self, f: &mut File, ctx: &str, pose: Pose) -> R<String> {
        let mut sheet = self.clone();
        sheet.rebase(0)?;
        sheet.rebase(1)?;
        let p = sheet.world_patch(pose)?;
        let periodic = [self.u.periodic, self.v.periodic];
        let surface = support(f, &p, periodic);
        let outer = Trim {
            id: 0,
            points: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            handles: vec![],
        };
        let mut bounds = vec![];
        for w in std::iter::once(&outer).chain(&sheet.trims) {
            let rim = w.id == 0;
            let mut vertices = Vec::<String>::new();
            for &[u, v] in &w.points {
                let q = sheet.wrap([u, v]);
                if rim {
                    if let Some(i) = w.points[..vertices.len()]
                        .iter()
                        .position(|&z| sheet.wrap(z) == q)
                    {
                        vertices.push(vertices[i].clone());
                        continue;
                    }
                }
                let pt = point(f, &p.jet(q[0], q[1])[0]);
                vertices.push(f.add(format!("VERTEX_POINT('',{pt})")));
            }
            let mut edges = Vec::<String>::new();
            let mut oriented = vec![];
            let mut area = 0.;
            for (i, arc) in w.arcs().enumerate() {
                let seam = rim && periodic[(i + 1) % 2];
                let rev = seam && i >= 2;
                let edge = if rev {
                    edges[i - 2].clone()
                } else {
                    let (axis, net) = arc.lift(&p)?;
                    let pts = net.iter().map(|v| point(f, &v[..3])).collect();
                    let c = curve(f, &axis, pts, net.iter().map(|v| v[3]).collect());
                    let mut uv = pcurve(f, &surface, ctx, arc);
                    let kind = if seam {
                        let other = outer.arcs().nth(i + 2).unwrap();
                        uv.push(',');
                        uv.push_str(&pcurve(f, &surface, ctx, Arc(other.2, None, other.0)));
                        "SEAM_CURVE"
                    } else {
                        "SURFACE_CURVE"
                    };
                    let geom = f.add(format!("{kind}('',{c},({uv}),.PCURVE_S1.)"));
                    f.add(format!(
                        "EDGE_CURVE('',{},{},{geom},.T.)",
                        vertices[i],
                        vertices[(i + 1) % vertices.len()]
                    ))
                };
                let mut a = arc.0;
                for j in 1..=16 {
                    let b = arc.eval(j as f64 / 16.);
                    area += a[0] * b[1] - a[1] * b[0];
                    a = b
                }
                oriented.push(f.add(format!("ORIENTED_EDGE('',*,*,{edge},{})", flag(!rev))));
                edges.push(edge);
            }
            let wire = f.add(format!("EDGE_LOOP('',({}))", oriented.join(",")));
            let kind = if rim {
                "FACE_OUTER_BOUND"
            } else {
                "FACE_BOUND"
            };
            bounds.push(f.add(format!("{kind}('',{wire},{})", flag(rim || area < 0.))));
        }
        let face = f.add(format!(
            "ADVANCED_FACE('',({}),{surface},.T.)",
            bounds.join(",")
        ));
        let kind = if periodic == [true, true] && sheet.trims.is_empty() {
            "CLOSED_SHELL"
        } else {
            "OPEN_SHELL"
        };
        Ok(f.add(format!("{kind}('',({face}))")))
    }
}

pub(in crate::workbench) fn write(nodes: &[Node]) -> R<String> {
    let mut file = header("sheets");
    let ctx=file.add("(GEOMETRIC_REPRESENTATION_CONTEXT(2) PARAMETRIC_REPRESENTATION_CONTEXT() REPRESENTATION_CONTEXT('2D',''))".into());
    let mut shells = vec![];
    for n in nodes {
        if let Kind::Surface { surface } = &n.feature {
            shells.push(surface.face(&mut file, &ctx, n.pose)?);
            if file.text.len() > 7_990_000 || file.last > 119_990 {
                return Err("STEP sheet budget exceeded".into());
            }
        }
    }
    let body = file.add(format!(
        "SHELL_BASED_SURFACE_MODEL('',({}))",
        shells.join(",")
    ));
    let rep = file.add(format!(
        "MANIFOLD_SURFACE_SHAPE_REPRESENTATION('',({body}),#13)"
    ));
    file.add(format!("SHAPE_DEFINITION_REPRESENTATION(#8,{rep})"));
    file.text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    Ok(file
        .text
        .replace("Forma rectangular solid, mm", "Forma spline sheets, mm"))
}
