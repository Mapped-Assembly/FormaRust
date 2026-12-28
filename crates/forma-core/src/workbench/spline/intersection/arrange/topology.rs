//! Weld independently solved crossings and assemble oriented edge loops.
//! A regular point has one successor per incident oriented support.
use super::*;

struct Chain {
    path: Vec<usize>,
    sides: [Side; 2],
}
struct Graph {
    points: Vec<P>,
    chains: Vec<Chain>,
}
fn vertex(points: &mut Vec<P>, p: P) -> usize {
    if let Some(i) = points.iter().position(|&q| norm(sub(p, q)) < SNAP) {
        return i;
    }
    points.push(p);
    points.len() - 1
}
impl Graph {
    fn new(spans: Vec<Span>) -> R<Self> {
        let mut points = vec![];
        let mut groups = BTreeMap::<_, BTreeMap<usize, usize>>::new();
        let mut degree = BTreeMap::<usize, usize>::new();
        for span in spans {
            let mut sides = span.sides;
            let [mut a, mut b] = [span.a, span.b].map(|p| vertex(&mut points, p));
            if a == b {
                continue;
            }
            if sides[1] < sides[0] {
                sides.reverse();
                std::mem::swap(&mut a, &mut b)
            }
            if groups.entry(sides).or_default().insert(a, b).is_some() {
                return Err(BAD.into());
            }
            for v in [a, b] {
                *degree.entry(v).or_default() += 1
            }
        }
        let mut chains = vec![];
        for (sides, mut next) in groups {
            let ends = next.values().copied().collect::<BTreeSet<_>>();
            let mut starts = next
                .keys()
                .copied()
                .filter(|p| !ends.contains(p) || degree[p] != 2)
                .collect::<Vec<_>>();
            while !next.is_empty() {
                let start = starts
                    .pop()
                    .unwrap_or_else(|| *next.first_key_value().unwrap().0);
                let mut path = vec![start];
                let mut cur = start;
                while let Some(v) = next.remove(&cur) {
                    path.push(v);
                    cur = v;
                    if cur == start || degree[&cur] != 2 {
                        break;
                    }
                }
                if path.len() < 2 {
                    return Err(BAD.into());
                }
                if start == cur {
                    if path.len() < 5 {
                        return Err(BAD.into());
                    }
                    let n = path.len() - 1;
                    for i in 0..4 {
                        chains.push(Chain {
                            path: path[i * n / 4..=(i + 1) * n / 4].to_vec(),
                            sides,
                        });
                    }
                } else {
                    chains.push(Chain { path, sides })
                }
            }
        }
        if chains.len() > 1000 {
            return Err(LIMIT.into());
        }
        Ok(Self { points, chains })
    }
    fn signature(&self) -> BTreeMap<[Side; 2], usize> {
        let mut s = BTreeMap::new();
        for c in &self.chains {
            *s.entry(c.sides).or_default() += 1
        }
        s
    }
}

impl Scene<'_> {
    pub(super) fn build(&self) -> R<Boundary> {
        let coarse = Graph::new(self.spans(24)?)?;
        let g = Graph::new(self.spans(43)?)?;
        if coarse.signature() != g.signature() {
            return Err("Freeform topology changed under refinement".into());
        }
        if g.chains.is_empty() {
            return Err(EMPTY.into());
        }
        let mut boundary = Boundary {
            supports: self.supports[..self.count].to_vec(),
            points: vec![],
            edges: vec![],
            faces: vec![],
            sources: self.supports[..self.count]
                .iter()
                .map(|s| s.id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            volume: 0.,
            shells: vec![],
            holes: vec![],
        };
        let mut uses = BTreeMap::<Side, BTreeMap<usize, (usize, bool, usize)>>::new();
        let mut budget = 0;
        for chain in g.chains {
            let first = g.points[chain.path[0]];
            let last = g.points[*chain.path.last().unwrap()];
            let ends = [first, last].map(|p| vertex(&mut boundary.points, p));
            let mut net = vec![first];
            let straight = chain.sides.iter().all(|side| {
                let s = &self.supports[side.index];
                s.radius == 0. && s.sheet.is_none()
            });
            if straight {
                net.push(last)
            } else {
                for pair in chain.path.windows(2) {
                    self.fit(
                        chain.sides,
                        g.points[pair[0]],
                        g.points[pair[1]],
                        0,
                        &mut net,
                    )?;
                }
            }
            budget += net.len();
            if budget > 60000 {
                return Err(LIMIT.into());
            }
            for (k, side) in chain.sides.iter().enumerate() {
                let link = (boundary.edges.len(), k == 0, ends[1 - k]);
                if uses
                    .entry(*side)
                    .or_default()
                    .insert(ends[k], link)
                    .is_some()
                {
                    return Err("Ambiguous material sectors at freeform vertex".into());
                }
            }
            boundary.edges.push(Edge { net, ends });
        }
        for (side, mut next) in uses {
            let mut loops = vec![];
            while let Some((&start, _)) = next.first_key_value() {
                let mut at = start;
                let mut ring = vec![];
                loop {
                    let (e, f, v) = next.remove(&at).ok_or("Open freeform wire")?;
                    ring.push((e, f));
                    if v == start {
                        break;
                    }
                    at = v;
                }
                let poly = boundary.polygon(side, &ring, 48);
                let area = poly
                    .iter()
                    .zip(poly.iter().cycle().skip(1))
                    .map(|(&p, &q)| cross(p, q)[2])
                    .sum::<f64>()
                    * 0.5;
                if area.abs() < 1e-10 {
                    return Err(BAD.into());
                }
                loops.push((ring, poly, if side.up { area } else { -area }));
            }
            loops.sort_by(|a, b| a.2.total_cmp(&b.2));
            let mut assigned = vec![false; loops.len()];
            for (ring, poly, area) in &loops {
                if *area < 0. {
                    continue;
                }
                let mut rings = vec![ring.clone()];
                for (i, (hole, q, sign)) in loops.iter().enumerate() {
                    if *sign < 0. && !assigned[i] && contains(poly, q[0]) {
                        assigned[i] = true;
                        rings.push(hole.clone());
                    }
                }
                boundary.faces.push(Panel {
                    surface: side.index,
                    up: side.up,
                    second: side.second,
                    rings,
                })
            }
            if loops
                .iter()
                .enumerate()
                .any(|(i, r)| r.2 < 0. && !assigned[i])
            {
                return Err("Uncontained freeform hole".into());
            }
        }
        boundary.sew(self.center)?;
        Ok(boundary)
    }
}
fn contains(poly: &[P], p: P) -> bool {
    let mut inside = false;
    for (&a, &b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1])
        {
            inside = !inside
        }
    }
    inside
}
impl Boundary {
    fn sew(&mut self, center: P) -> R<()> {
        let mut uses = vec![vec![]; self.edges.len()];
        let mut adj = vec![vec![]; self.faces.len()];
        for (i, f) in self.faces.iter().enumerate() {
            for &(k, sense) in f.rings.iter().flatten() {
                uses[k].push((i, sense))
            }
        }
        for u in uses {
            let &[(a, u), (b, v)] = u.as_slice() else {
                return Err("Open freeform shell".into());
            };
            if a == b || u == v {
                return Err("Invalid freeform edge orientation".into());
            }
            adj[a].push(b);
            adj[b].push(a);
        }
        let mut seen = vec![false; adj.len()];
        let mut voids = vec![];
        for i in 0..self.faces.len() {
            if seen[i] {
                continue;
            }
            let mut group = vec![];
            let mut stack = vec![i];
            let mut volume = 0.;
            while let Some(k) = stack.pop() {
                if seen[k] {
                    continue;
                }
                seen[k] = true;
                stack.extend(&adj[k]);
                group.push(k);
                volume += self.flux(&self.faces[k], center)?;
            }
            if !volume.is_finite() || volume.abs() < 1e-10 {
                return Err(BAD.into());
            }
            self.volume += volume;
            if volume > 0. {
                self.shells.push(group)
            } else {
                voids.push(group)
            }
        }
        if self.volume <= 0. || self.shells.is_empty() {
            return Err(BAD.into());
        }
        self.holes = vec![vec![]; self.shells.len()];
        if !voids.is_empty() {
            if self.shells.len() != 1 {
                return Err("Ambiguous freeform cavity owner".into());
            }
            self.holes[0] = voids
        }
        Ok(())
    }
}
