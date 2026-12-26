//! Sew exact rational patch boundaries by sharing one edge entity between
//! opposite oriented uses, including the curves trimming sphere and planes.
use super::*;
use crate::workbench::blend::shell::{Pole, Rail, Shell as Blend, Support};
fn point([x, y, z, _]: Pole) -> Point {
    [x, y, z]
}
fn curve(file: &mut File, shape: &Shape, rail: &Rail) -> String {
    let degree = rail.len() - 1;
    let poles = rail
        .iter()
        .map(|&p| file.point(shape.world(point(p))))
        .collect::<Vec<_>>()
        .join(",");
    let weights = rail
        .iter()
        .map(|p| format!("{:.16E}", p[3]))
        .collect::<Vec<_>>()
        .join(",");
    let n = degree + 1;
    file.add(format!("(BOUNDED_CURVE() B_SPLINE_CURVE({degree},({poles}),.UNSPECIFIED.,.F.,.F.) B_SPLINE_CURVE_WITH_KNOTS(({n},{n}),(0.,1.),.UNSPECIFIED.) CURVE() GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE(({weights})) REPRESENTATION_ITEM(''))"))
}
fn frame(file: &mut File, s: &Shape, p: Point, n: Point, x: Point) -> String {
    let vector = |v: Point| {
        // STEP direction ratios need not be unit length. Use one explicit
        // norm here so platform hypot implementations cannot change the
        // final bit of the same blend frame across native and WASM.
        let q: Point = std::array::from_fn(|i| {
            s.axes[0][i] * v[0] + s.axes[1][i] * v[1] + s.axes[2][i] * v[2]
        });
        let len = q.iter().map(|x| x * x).sum::<f64>().sqrt();
        if len.is_normal() {
            q.map(|x| x / len)
        } else {
            q
        }
    };
    let a = file.point(s.world(p));
    let b = file.direction_ratios(vector(n));
    let c = file.direction_ratios(vector(x));
    file.add(format!("AXIS2_PLACEMENT_3D('',{a},{b},{c})"))
}
// Separate evaluations of the same junction can straddle a rounding
// boundary. Probe only the bins that touch a 1e-10 mm neighborhood and
// compare the unrounded positions. Reversed rails still have to match
// at every pole and weight before they can share an EDGE_CURVE.
fn vertex_key(points: &mut BTreeMap<Key, Point>, p: Point) -> Key {
    let k = key(p);
    if points.contains_key(&k) {
        return k;
    }
    let lo = key(p.map(|x| x - 1e-10));
    let hi = key(p.map(|x| x + 1e-10));
    if lo != hi {
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let candidate = [x, y, z];
                    if let Some(&q) = points.get(&candidate) {
                        let d = sub(p, q);
                        if d.iter().map(|v| v * v).sum::<f64>() <= 1e-20 {
                            return candidate;
                        }
                    }
                }
            }
        }
    }
    points.insert(k, p);
    k
}

// The rectangular stock is axis aligned in the local roof chart even
// when the solid has a world transform. Bound vertices, not spline poles,
// which can lie outside the trimmed face.
fn stock_bounds(shell: &Blend) -> [[f64; 2]; 2] {
    let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    for edge in shell.0.iter().flat_map(|piece| &piece.edges) {
        for (axis, span) in bounds.iter_mut().enumerate() {
            span[0] = span[0].min(edge[0][axis]);
            span[1] = span[1].max(edge[0][axis]);
        }
    }
    bounds
}

fn stock_corner(bounds: [[f64; 2]; 2], tip: Pole) -> bool {
    bounds
        .iter()
        .enumerate()
        .all(|(axis, span)| span.iter().any(|x| (x - tip[axis]).abs() < 1e-10))
}

// OCCT is sensitive to the collapsed edge of a triangular roof. Rotate
// the clamped parameter square a quarter turn at stock corners (u=0)
// and a half turn at intermediate cuts (v=0). Both maps have determinant
// +1, so all poles, oriented normals and trimming curves are preserved.
fn blend_surface(file: &mut File, shape: &Shape, s: &Patch, bounds: [[f64; 2]; 2]) -> String {
    if (s.u.degree, s.v.degree) == (6, 6)
        && s.net.len() == 7
        && s.net
            .iter()
            .all(|row| row.len() == 7 && row[6] == s.net[0][6])
        && s.net.iter().flatten().all(|p| p[3] == 1.)
    {
        let mut fan = s.clone();
        if stock_corner(bounds, s.net[0][6]) {
            for (i, row) in fan.net.iter_mut().enumerate() {
                for (j, pole) in row.iter_mut().enumerate() {
                    *pole = s.net[j][6 - i];
                }
            }
        } else {
            fan.net.reverse();
            for row in &mut fan.net {
                row.reverse();
            }
        }
        return roof(file, shape, &fan);
    }
    roof(file, shape, s)
}

pub(super) fn emit(
    file: &mut File,
    shape: &Shape,
    id: u32,
    shell: &Blend,
) -> Result<Vec<String>, String> {
    let bounds = stock_bounds(shell);
    let mut points = BTreeMap::new();
    let mut vertices = BTreeMap::new();
    let mut pending: BTreeMap<(Key, Key), (String, Rail)> = BTreeMap::new();
    let mut faces = vec![];
    for piece in &shell.0 {
        let mut ring = vec![];
        for e in &piece.edges {
            let (a, b) = (point(e[0]), point(*e.last().unwrap()));
            let (u, v) = (vertex_key(&mut points, a), vertex_key(&mut points, b));
            if let Some((edge, other)) = pending.remove(&(v, u)) {
                if e.len() != other.len()
                    || e.iter()
                        .rev()
                        .zip(&other)
                        .any(|(a, b)| a.iter().zip(b).any(|(x, y)| (x - y).abs() > 1e-9))
                {
                    return Err("Inconsistent blend rail".into());
                }
                ring.push((edge, false));
            } else {
                let mut vertex = |k, p| {
                    vertices
                        .entry(k)
                        .or_insert_with(|| {
                            let x = file.point(shape.world(p));
                            file.add(format!("VERTEX_POINT('',{x})"))
                        })
                        .clone()
                };
                let (start, end) = (vertex(u, a), vertex(v, b));
                let c = curve(file, shape, e);
                let edge = file.add(format!("EDGE_CURVE('',{start},{end},{c},.T.)"));
                if u == v || pending.insert((u, v), (edge.clone(), e.clone())).is_some() {
                    return Err("Duplicate blend rail".into());
                }
                ring.push((edge, true));
            }
        }
        let surface = match &piece.support {
            Support::Patch(s) => blend_surface(file, shape, s, bounds),
            Support::Plane(n) => {
                let a = point(piece.edges[0][0]);
                let f = frame(file, shape, a, *n, sub(point(piece.edges[1][0]), a));
                file.add(format!("PLANE('',{f})"))
            }
            Support::Sphere {
                center,
                radius,
                axis,
                reference,
                ..
            } => {
                let f = frame(file, shape, *center, *axis, *reference);
                file.add(format!("SPHERICAL_SURFACE('',{f},{radius:.16E})"))
            }
        };
        faces.push(
            FaceSpec {
                rings: vec![ring],
                surface,
                forward: !matches!(piece.support, Support::Sphere { inward: true, .. }),
            }
            .emit(file, false),
        );
    }
    if !pending.is_empty() {
        return Err("Open blend shell".into());
    }
    let shell = file.add(format!("CLOSED_SHELL('',({}))", faces.join(",")));
    Ok(vec![
        file.add(format!("MANIFOLD_SOLID_BREP('Part {id}',{shell})"))
    ])
}

#[test]
fn roof_tip_distinguishes_a_stock_corner_from_an_edge_cut() {
    let bounds = [[-20., 20.], [-30., 10.]];
    assert!(stock_corner(bounds, [-20. - 1e-14, 10., 25., 1.]));
    assert!(stock_corner(bounds, [20., -30., 45., 1.]));
    assert!(!stock_corner(bounds, [13.74, 10., 57., 1.]));
    assert!(!stock_corner(bounds, [20., 0., 57., 1.]));
}
