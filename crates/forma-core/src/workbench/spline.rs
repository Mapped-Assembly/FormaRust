//! Tensor-product rational B-splines over a rectangular stock. The four
//! wall curves may follow a varying rim.
use super::*;
pub(crate) mod intersection;
pub(super) mod path;
mod refine;
pub(super) mod sheet;
mod sweep;
pub(super) use refine::Direction;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Spline {
    pub degree: usize,
    pub knots: Vec<f64>,
}
impl Spline {
    pub(super) fn validate(&self, count: usize) -> R<()> {
        let p = self.degree;
        let k = &self.knots;
        if !(1..=6).contains(&p)
            || count <= p
            || count > 16
            || k.len() != count + p + 1
            || k[..=p].iter().any(|&q| q != 0.)
            || k[count..].iter().any(|&q| q != 1.)
            || k.windows(2).any(|w| w[1] < w[0])
            || (1..count).any(|i| k[i + p] - k[i] < 1e-9)
        {
            return Err(
                "Expected clamped, nondecreasing knots from 0 to 1 and valid multiplicities".into(),
            );
        }
        Ok(())
    }
    // Basis functions on one non-empty span, including the upper endpoint.
    pub(super) fn basis(&self, t: f64) -> Vec<f64> {
        let k = &self.knots;
        let n = k.len() - self.degree - 1;
        let span = k.partition_point(|&x| x <= t).min(n) - 1;
        let mut b = vec![0.; n];
        b[span] = 1.;
        for d in 1..=self.degree {
            let mut carry = 0.;
            for i in span + 1 - d..=span {
                let f = b[i] / (k[i + d] - k[i]);
                b[i - 1] = carry + (k[i + d] - t) * f;
                carry = (t - k[i]) * f;
            }
            b[span] = carry;
        }
        b
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Patch {
    pub u: Spline,
    pub v: Spline,
    pub net: Vec<Vec<[f64; 4]>>,
    pub steps: usize,
}
impl Patch {
    pub(super) fn validate(&self) -> R<()> {
        let m = self.net.len();
        let n = self.net.first().map_or(0, Vec::len);
        self.u.validate(m)?;
        self.v.validate(n)?;
        if !(4..=56).contains(&self.steps) || self.net.iter().any(|r| r.len() != n) {
            return Err("Use a rectangular control net and 4–56 subdivisions".into());
        }
        for (i, row) in self.net.iter().enumerate() {
            for (j, &[x, y, z, w]) in row.iter().enumerate() {
                positive(z)?;
                if !(0.001..=1000.).contains(&w)
                    // Rational refinement moves interior XY controls off the
                    // original grid. Only the four outside rails must be straight.
                    || ((i == 0 || i + 1 == m) && x != row[0][0])
                    || ((j == 0 || j + 1 == n) && y != self.net[0][j][1])
                    || (i > 0 && x - self.net[i - 1][j][0] < 0.001)
                    || (j > 0 && y - row[j - 1][1] < 0.001)
                {
                    return Err(
                        "Patch needs an ordered XY net, rectangular rim and positive weights"
                            .into(),
                    );
                }
            }
        }
        // Reject local inversions, even between coarse preview samples.
        for rows in self.net.windows(2) {
            for j in 1..n {
                let xy = |r: usize, c: usize| {
                    let q = rows[r][c];
                    [q[0], q[1], 0.]
                };
                let u = [j - 1, j].map(|c| sub(xy(1, c), xy(0, c)));
                let v = [0, 1].map(|r| sub(xy(r, j), xy(r, j - 1)));
                if u.iter().any(|&a| v.iter().any(|&b| cross(a, b)[2] <= 0.)) {
                    return Err("Folded spline control cell".into());
                }
            }
        }
        Ok(())
    }
    pub(crate) fn level_rim(&self) -> bool {
        let h = self.net[0][0][2];
        self.net.iter().enumerate().all(|(i, row)| {
            row.iter().enumerate().all(|(j, q)| {
                (i > 0 && j > 0 && i + 1 < self.net.len() && j + 1 < row.len()) || q[2] == h
            })
        })
    }
    pub(super) fn at(&self, u: f64, v: f64) -> P {
        let mut p = [0.; 3];
        let mut weight = 0.;
        let bv = self.v.basis(v);
        for (row, bu) in self.net.iter().zip(self.u.basis(u)) {
            for (&[x, y, z, w], &b) in row.iter().zip(&bv) {
                let f = bu * b * w;
                p = add(p, mul([x, y, z], f));
                weight += f;
            }
        }
        mul(p, 1. / weight)
    }
    pub(super) fn mesh(&self) -> R<Mesh> {
        self.validate()?;
        let mut m = vec![];
        let n = self.steps;
        let at = |i, j| self.at(i as f64 / n as f64, j as f64 / n as f64);
        let mut rim = vec![];
        for i in 0..n {
            for j in 0..n {
                let a = at(i, j);
                let b = at(i + 1, j);
                let c = at(i + 1, j + 1);
                let d = at(i, j + 1);
                for tri in [[a, b, c], [a, c, d]] {
                    if cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]))[2] < EPS {
                        return Err("Folded or degenerate patch cell".into());
                    }
                    m.push(tri.to_vec())
                }
            }
        }
        for i in 0..n {
            rim.push(at(i, 0))
        }
        for j in 0..n {
            rim.push(at(n, j))
        }
        for i in (1..=n).rev() {
            rim.push(at(i, n))
        }
        for j in (1..=n).rev() {
            rim.push(at(0, j))
        }
        let floor = |p: P| [p[0], p[1], 0.];
        let mid = floor(mul(add(at(0, 0), at(n, n)), 0.5));
        for i in 0..rim.len() {
            let (a, b) = (rim[i], rim[(i + 1) % rim.len()]);
            m.push(vec![floor(a), floor(b), b, a]);
            m.push(vec![mid, floor(b), floor(a)])
        }
        Ok(m)
    }
    pub(crate) fn stock(&self) -> R<kernel::Solid> {
        let [x, y, z] = self.at(0., 0.);
        let [u, v, _] = self.at(1., 1.);
        kernel::Solid::extrude(
            kernel::polygon(&vec![[x, y, 0.], [u, y, 0.], [u, v, 0.], [x, v, 0.]]),
            z,
        )
    }
}

pub(crate) enum Skin {
    Flow(Box<super::flow::Flow>),
    Blend(super::blend::shell::Shell),
    Arrangement(Box<intersection::arrange::Boundary>),
    Window(Box<intersection::window::Window>),
    Trimmed(Box<intersection::Trimmed>),
    Roof(Patch),
    Taper(kernel::Loop),
}

/// Rational quadratic arcs joined by straight generators. Matching endpoint
/// angles give a linear radius law and tangency to the two planar flanks.
pub(crate) fn ruled_arc(a: kernel::Edge, b: kernel::Edge, lo: f64, hi: f64) -> R<Patch> {
    let row = |e: kernel::Edge, z: f64| -> R<[[f64; 4]; 3]> {
        let center = e.center.ok_or("Missing arc support")?;
        let w = (e.sweep() / 2.).cos();
        if w < 1e-5 {
            return Err("Blend angle too close to 180 degrees".into());
        }
        let mid = add(center, mul(sub(e.at(0.5), center), 1. / w));
        Ok([
            [e.a[0], e.a[1], z, 1.],
            [mid[0], mid[1], z, w],
            [e.b[0], e.b[1], z, 1.],
        ])
    };
    let bottom = row(a, lo)?;
    let top = row(b, hi)?;
    Ok(Patch {
        u: Spline {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
        },
        v: Spline {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
        },
        net: (0..3).map(|i| vec![bottom[i], top[i]]).collect(),
        steps: 24,
    })
}

pub(super) fn taper(
    stock: &kernel::Solid,
    r: f64,
    end: f64,
    corner: usize,
) -> R<(Mesh, (Skin, kernel::Solid))> {
    let [layer] = stock.layers.as_slice() else {
        return Err("Variable fillets need one extrusion".into());
    };
    let [outline] = layer.loops.as_slice() else {
        return Err("Variable fillets need a single contour".into());
    };
    if corner > outline.len() || outline.iter().any(|e| e.center.is_some()) {
        return Err("Select axial edges of a polygonal prism for a variable fillet".into());
    }
    let base = stock.rounded(r, corner)?;
    let top = stock.rounded(end, corner)?.layers.remove(0).loops.remove(0);
    let bottom = &base.layers[0].loops[0];
    let mut low = vec![];
    let mut high = vec![];
    if bottom.len() != top.len() {
        return Err("Incompatible blend sections".into());
    }
    for (&a, &b) in bottom.iter().zip(&top) {
        if a.center.is_some() {
            let arc = ruled_arc(a, b, layer.lo, layer.hi)?;
            for i in 0..arc.steps {
                let t = i as f64 / arc.steps as f64;
                low.push(arc.at(t, 0.));
                high.push(arc.at(t, 1.));
            }
        } else {
            low.push([a.a[0], a.a[1], layer.lo]);
            high.push([b.a[0], b.a[1], layer.hi]);
        }
    }
    let mut mesh = profiles::skin(&[low, high])?;
    for p in mesh.iter_mut().flatten() {
        *p = stock.world(*p)
    }
    Ok((mesh, (Skin::Taper(top), base)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rational_quadrant_and_repeated_knot() {
        let s = Spline {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
        };
        s.validate(3).unwrap();
        for i in 0..=80 {
            let b = s.basis(i as f64 / 80.);
            let w = b[1] * std::f64::consts::FRAC_1_SQRT_2;
            let r = (b[0] + w).hypot(b[2] + w) / (b[0] + w + b[2]);
            assert!((r - 1.).abs() < 1e-12);
        }
        let quadratic = Spline {
            degree: 2,
            knots: vec![0., 0., 0., 0.5, 0.5, 1., 1., 1.],
        };
        quadratic.validate(5).unwrap();
        assert_eq!(quadratic.basis(0.5), vec![0., 0., 1., 0., 0.]);
    }
}
