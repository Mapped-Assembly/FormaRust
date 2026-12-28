//! Material tests in rigid local frames. World bounds only reject distant pairs.
use super::super::dot;
use super::*;

impl Block {
    fn center(self) -> Point {
        scale(add(self.lo, self.hi), 0.5)
    }
    fn radius(self, pose: Pose, axis: Point) -> f64 {
        dot(
            scale(sub(self.hi, self.lo), 0.5),
            pose.axes.map(|v| dot(v, axis).abs()),
        )
    }
    pub(super) fn world(self, pose: Pose) -> Self {
        let c = pose.point(self.center());
        let r = IDENTITY.axes.map(|axis| self.radius(pose, axis));
        Self {
            lo: sub(c, r),
            hi: add(c, r),
        }
    }
    // Separating axes for two boxes are the six normals and nine edge crosses.
    fn intersects(self, a: Pose, other: Self, b: Pose) -> bool {
        let delta = sub(a.point(self.center()), b.point(other.center()));
        let crosses = a.axes.into_iter().flat_map(|u| b.axes.map(|v| cross(u, v)));
        a.axes.into_iter().chain(b.axes).chain(crosses).all(|axis| {
            let len = dot(axis, axis).sqrt();
            len < 1e-14
                || self.radius(a, axis) + other.radius(b, axis) - dot(axis, delta).abs() > EPS * len
        })
    }
}

impl Body {
    pub(super) fn interferes(&self, other: &Self) -> bool {
        self.cells.iter().zip(&self.shape.cells).any(|(bounds, a)| {
            other.cells.iter().zip(&other.shape.cells).any(|(bb, b)| {
                bounds.overlap(*bb).iter().all(|v| *v > EPS)
                    && a.intersects(self.pose, *b, other.pose)
            })
        })
    }
    fn surface(&self, face: Face) -> impl Iterator<Item = Block> + '_ {
        let n = face.normal();
        let plane = dot(face.center(self.dims), n);
        self.shape.cells.iter().copied().filter(move |cell| {
            (dot(cell.center(), n) + cell.radius(IDENTITY, n) - plane).abs() < EPS
        })
    }
}

// Clip a convex polygon in parent coordinates against one material half-space.
fn clip(poly: &mut Vec<Point>, axis: Point, limit: f64) {
    let Some(mut prev) = poly.last().copied() else {
        return;
    };
    let mut d = dot(prev, axis) - limit;
    for p in std::mem::take(poly) {
        let e = dot(p, axis) - limit;
        if (d > 0.) != (e > 0.) {
            poly.push(add(prev, scale(sub(p, prev), d / (d - e))));
        }
        if e <= 0. {
            poly.push(p)
        }
        prev = p;
        d = e;
    }
}

impl Mate {
    pub(super) fn patch(&self, parent: &Body, child: &Body) -> (f64, f64) {
        let n = self.parent_face.normal();
        let u = self.parent_face.tangent();
        let v = cross(n, u);
        let local = |p| parent.pose.axes.map(|axis| dot(axis, p));
        let normal = self.child_face.normal();
        let x = self.child_face.tangent();
        let y = cross(normal, x);
        let width = local(child.pose.vector(x));
        let mut area = 0.;
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for b in child.surface(self.child_face) {
            let center = add(b.center(), scale(normal, b.radius(IDENTITY, normal)));
            let dx = scale(x, b.radius(IDENTITY, x));
            let dy = scale(y, b.radius(IDENTITY, y));
            let corners = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(i, j)| {
                let p = add(center, add(scale(dx, i), scale(dy, j)));
                local(sub(child.pose.point(p), parent.pose.origin_mm))
            });
            for a in parent.surface(self.parent_face) {
                let mut poly = corners.to_vec();
                for axis in [u, v, scale(u, -1.), scale(v, -1.)] {
                    clip(
                        &mut poly,
                        axis,
                        dot(a.center(), axis) + a.radius(IDENTITY, axis),
                    );
                }
                if poly.len() < 3 {
                    continue;
                }
                let patch = poly[1..]
                    .windows(2)
                    .map(|edge| dot(n, cross(sub(edge[0], poly[0]), sub(edge[1], poly[0]))))
                    .sum::<f64>()
                    .abs()
                    * 0.5;
                if patch > EPS * EPS {
                    area += patch;
                    for p in poly {
                        let t = dot(p, width);
                        low = low.min(t);
                        high = high.max(t);
                    }
                }
            }
        }
        (area, high - low)
    }
}
