//! Detached closed trims on two roofs. Each star-shaped region gets
//! its own fan. Neighboring fans share a cut on the outer roof and base.
use super::*;

#[derive(Clone)]
pub(super) struct Fan {
    pub(super) axis: usize,
    center: P,
    lo: P,
    hi: P,
}

impl Pair {
    // Bernstein subdivision supplies a point on the interior side of a
    // contour. Refine the height extremum in XY, not in control-net space.
    fn extremum(&self, mut q: P) -> R<P> {
        q[2] = 0.;
        let jet = |p| -> R<P> { Ok(sub(self.faces[0].height(p)?, self.faces[1].height(p)?)) };
        for _ in 0..16 {
            let g = jet(q)?;
            let column = |k: usize| -> R<P> {
                let h = (self.hi[k] - self.lo[k]) * 1e-5;
                if q[k] <= self.lo[k] + h || q[k] >= self.hi[k] - h {
                    return Err(BAD.into());
                }
                let d = mul(BASIS[k], h);
                Ok(mul(sub(jet(add(q, d))?, jet(sub(q, d))?), 0.5 / h))
            };
            let (a, b) = (column(0)?, column(1)?);
            let det = cross(a, b)[2];
            if det <= 0. || g[2] * a[0] >= 0. {
                return Err(BAD.into());
            }
            if g[0].hypot(g[1]) < 1e-11 {
                return Ok(q);
            }
            q[0] -= cross(g, b)[2] / det;
            q[1] -= cross(a, g)[2] / det;
        }
        Err(BAD.into())
    }

    pub(super) fn islands(&mut self) -> R<()> {
        let mut centers = vec![];
        for seed in spline::intersection::seeds(&self.faces[0], &self.faces[1])? {
            let q = self.extremum(seed)?;
            if centers.iter().all(|&p| norm(sub(p, q)) > EPS) {
                if centers.len() == 4 {
                    return Err(BAD.into());
                }
                centers.push(q);
            }
        }
        if centers.is_empty() {
            return Err(BAD.into());
        }
        let q = centers[0];
        if (self.faces[0].height(q)?[2] - self.faces[1].height(q)?[2]) * self.sign < 0. {
            self.faces.swap(0, 1);
            self.ids.swap(0, 1);
        }
        self.owners = vec![0, 1];
        for axis in 0..2 {
            centers.sort_by(|a, b| a[axis].total_cmp(&b[axis]));
            if centers
                .windows(2)
                .any(|pair| pair[1][axis] - pair[0][axis] <= 2. * EPS)
            {
                continue;
            }
            let mut lo = self.lo;
            self.fans.clear();
            for (i, &center) in centers.iter().enumerate() {
                let mut hi = self.hi;
                if let Some(next) = centers.get(i + 1) {
                    hi[axis] = (center[axis] + next[axis]) * 0.5;
                }
                self.fans.push(Fan {
                    axis,
                    center,
                    lo,
                    hi,
                });
                lo[axis] = hi[axis];
            }
            let paths = (0..centers.len())
                .map(|i| self.trace_fan(i))
                .collect::<R<Vec<_>>>();
            if let Ok(paths) = paths {
                self.paths = paths;
                return Ok(());
            }
        }
        Err(BAD.into())
    }

    // Parameterize opposite walls in the same direction so shared
    // boundary stations agree even when the centers are not symmetric.
    fn fan_ray(&self, i: usize, side: usize, t: f64) -> Ray<'_> {
        let f = &self.fans[i];
        let mut end = if side < 2 { f.lo } else { f.hi };
        let axis = side % 2;
        end[1 - axis] = f.lo[1 - axis] + t * (f.hi[1 - axis] - f.lo[1 - axis]);
        let v = sub(end, f.center);
        Ray {
            pair: self,
            first_pick: FREE + i,
            start: f.center,
            dir: unit(v),
            len: norm(v),
        }
    }

    fn trace_fan(&self, i: usize) -> R<Vec<P>> {
        let mut path = vec![];
        for side in [1, 2, 3, 0] {
            for j in 0..24 {
                let t = if side == 1 || side == 2 { j } else { 24 - j };
                let ray = self.fan_ray(i, side, t as f64 / 24.);
                let roots = ray.roots()?;
                let &[y] = roots.as_slice() else {
                    return Err(BAD.into());
                };
                path.push(ray.jet(0, y)?.0);
            }
        }
        path.push(path[0]);
        Ok(path)
    }

    pub(super) fn blend_islands(&self, laws: &Laws) -> R<Shell> {
        let mut shell = Shell::default();
        let axis = self.fans[0].axis;
        for i in 0..self.fans.len() {
            for side in 0..4 {
                if side == axis && i > 0 {
                    continue;
                }
                let mut sides = vec![(i, side)];
                if side == axis + 2 && i + 1 < self.fans.len() {
                    sides.push((i + 1, axis));
                }
                for j in 0..4 {
                    self.fan_strip(&mut shell, laws, &sides, j, 4)?;
                }
            }
        }
        Ok(shell)
    }

    // Bisect both sides of an internal cut together and omit the
    // artificial wall. This leaves one shared edge on each skin.
    fn fan_strip(
        &self,
        shell: &mut Shell,
        laws: &Laws,
        sides: &[(usize, usize)],
        j: usize,
        n: usize,
    ) -> R<()> {
        let before = shell.0.len();
        let mut gap = 0_f64;
        for &(i, side) in sides {
            let mut rows = vec![];
            for k in 0..=12 {
                let t = (12 * j + k) as f64 / (12 * n) as f64;
                let ray = self.fan_ray(i, side, t);
                let (mut row, err) = ray.section(laws, (1. - ray.dir[0]) * 0.5, 1)?;
                if err > 2e-7 {
                    return Err("Surface contact fitting tolerance exhausted".into());
                }
                if sides.len() == 2 {
                    row.remove(row.len() - 2);
                }
                rows.push(row);
            }
            gap = gap.max(fit::strip(shell, &rows)?);
        }
        if shell.0.len() > 448 || (gap > 2e-7 && n >= 128) {
            return Err("Surface contact fitting tolerance exhausted".into());
        }
        if gap > 2e-7 {
            shell.0.truncate(before);
            self.fan_strip(shell, laws, sides, 2 * j, n * 2)?;
            self.fan_strip(shell, laws, sides, 2 * j + 1, n * 2)?;
        }
        Ok(())
    }
}
