//! Project each trim onto a canonical pair coordinate. Adjacent surfaces can
//! split at different events, so insert all incident vertices before matching.
use super::*;

fn trace(model: &Model, i: usize, j: usize, mid: P, y: P) -> R<Rail> {
    let mut first: Option<Root> = None;
    let mut lines = vec![];
    for face in [i.min(j), i.max(j)] {
        let s = model.surfaces[face];
        let line = if s.radius == 0. {
            let v = radial(s.axis, y);
            let k = norm(v);
            Line {
                face,
                n: unit(v),
                base: dot(s.axis, s.origin) / k,
                slope: -dot(s.axis, y) / k,
                root: None,
            }
        } else {
            let mut n = unit(cross(y, s.axis));
            if dot(n, sub(mid, s.origin)) < 0. {
                n = mul(n, -1.)
            }
            let mut r = Root {
                mid: dot(y, s.origin),
                r: s.radius,
            };
            if let Some(old) = first {
                if (old.mid - r.mid).abs() < 1e-10 && (old.r - r.r).abs() < 1e-10 {
                    r = old
                }
            }
            first = Some(r);
            Line {
                face,
                n,
                base: dot(n, s.origin),
                slope: 0.,
                root: Some(r),
            }
        };
        lines.push(line)
    }
    Rail::between(lines[0], lines[1], y).ok_or_else(|| "Degenerate shared trim".into())
}

impl Boundary {
    fn trim(&mut self, p: &Panel, top: bool, from: usize, to: usize, strict: bool) -> R<()> {
        let cut = if top { p.high } else { p.low };
        let Some(y) = parameter(&self.model, p.chart.id, cut.index) else {
            return self.station(from, to, strict);
        };
        let mid = p.ends((p.lo + p.hi) * 0.5)?[usize::from(top)];
        let rail = trace(&self.model, p.chart.id, cut.index, mid, y)?;
        let t0 = dot(y, self.points[from]);
        let t1 = dot(y, self.points[to]);
        let (lo, hi, start, end) = if t0 < t1 {
            (t0, t1, from, to)
        } else {
            (t1, t0, to, from)
        };
        if hi <= lo
            || norm(sub(rail.at(lo), self.points[start])) > EPS
            || norm(sub(rail.at(hi), self.points[end])) > EPS
        {
            return Err("Mismatched endpoints on spatial trim".into());
        }
        let mut chain = vec![(lo, start), (hi, end)];
        for (i, &q) in self.points.iter().enumerate() {
            let t = dot(y, q);
            if t > lo && t < hi && norm(sub(q, rail.at(t))) < EPS {
                chain.push((t, i))
            }
        }
        chain.sort_by(|a, b| a.0.total_cmp(&b.0));
        if t0 > t1 {
            chain.reverse()
        }
        for pair in chain.windows(2) {
            let [(l, a), (h, b)] = [pair[0], pair[1]];
            self.edge(a, b, Some((&rail, l.min(h), l.max(h))), l < h, strict)?
        }
        Ok(())
    }
}

// Ray parity uses the analytic ruling intervals, including when assigning
// a tilted cavity to one of several disconnected shells.
fn encloses(panels: &[Panel], hole: usize, group: &[usize]) -> bool {
    let panel = &panels[hole];
    let Ok([a, b]) = panel.ends((panel.lo + panel.hi) * 0.5) else {
        return false;
    };
    let p = mul(add(a, b), 0.5);
    let mut votes = 0;
    for ray in [
        [0.313, 0.713, 0.191],
        [0.571, -0.127, 0.739],
        [-0.213, 0.819, 0.431],
    ] {
        let mut count = 0;
        for &i in group {
            let part = &panels[i];
            let c = part.chart;
            let surface = Surface {
                origin: c.center,
                axis: if c.radius == 0. { c.v } else { c.z },
                radius: c.radius,
                source: 0,
                index: 0,
            };
            let line = Chart { z: unit(ray), ..c };
            let Some((lo, hi)) = line.cut(surface, p) else {
                continue;
            };
            for h in [lo, hi].into_iter().take(if lo == hi { 1 } else { 2 }) {
                if h <= 0. {
                    continue;
                }
                let hit = add(p, mul(line.z, h));
                let t = c.t(hit);
                if !(part.lo..part.hi).contains(&t) {
                    continue;
                }
                let Ok([a, b]) = part.ends(t) else { continue };
                if dot(c.z, sub(hit, a)) >= 0. && dot(c.z, sub(hit, b)) < 0. {
                    count += 1
                }
            }
        }
        votes += count % 2;
    }
    votes >= 2
}

pub(super) fn join(model: Model, panels: Vec<Panel>, origin: P, strict: bool) -> R<Boundary> {
    let mut s = Boundary::empty(model, [0.; 3]);
    let mut vertices = vec![];
    for p in &panels {
        let [a, d] = p.ends(p.lo)?.map(|q| s.vertex(q));
        let [b, c] = p.ends(p.hi)?.map(|q| s.vertex(q));
        vertices.push([a, b, c, d]);
    }
    let mut flux = vec![];
    for (p, [a, b, c, d]) in panels.iter().zip(vertices) {
        s.faces.push(shell::Side {
            surface: s.model.surfaces[p.chart.id],
            forward: p.forward,
            edges: vec![],
        });
        if p.forward {
            s.trim(p, false, a, b, strict)?;
            s.station(b, c, strict)?;
            s.trim(p, true, c, d, strict)?;
            s.station(d, a, strict)?;
        } else {
            s.trim(p, false, b, a, strict)?;
            s.station(a, d, strict)?;
            s.trim(p, true, d, c, strict)?;
            s.station(c, b, strict)?;
        }
        flux.push(p.flux()?);
    }
    s.group(&flux, |i, g| encloses(&panels, i, g))?;
    s.panels = panels;
    s.align(BASIS, origin);
    Ok(s)
}
