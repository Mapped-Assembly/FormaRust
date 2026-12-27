//! Check coplanar faces of the same shell before section reconstruction.
//! Opposing cap areas can cancel even when the original faces intersect.
use super::*;

const CONTACT: &str = "Self-intersecting STEP caps";

pub(super) struct Trim {
    edge: Edge,
    id: Index,
    start: Option<Index>,
    end: Option<Index>,
}

impl Trim {
    fn vertex(&self, p: P) -> Option<Index> {
        if near(self.edge.a, p) {
            self.start
        } else if near(self.edge.b, p) {
            self.end
        } else {
            None
        }
    }

    fn check(&self, other: &Self) -> R<()> {
        let (a, b) = (self.edge, other.edge);
        // Endpoints and midpoints also catch overlapping coincident supports,
        // for which the analytic support intersection has no isolated roots.
        for p in [a.a, a.b, b.a, b.b, a.at(0.5), b.at(0.5)]
            .into_iter()
            .chain(a.hits(b))
        {
            if a.param(p).is_some() && b.param(p).is_some() {
                let shared = self.vertex(p);
                if shared.is_none() || shared != other.vertex(p) {
                    return Err(CONTACT.into());
                }
            }
        }
        Ok(())
    }
}

// Splitting a circle into shorter arcs must not create shared STEP vertices.
pub(super) fn record(
    out: &mut Vec<Trim>,
    pieces: &[(f64, Edge)],
    id: Index,
    from: Index,
    to: Index,
) {
    for (i, &(_, edge)) in pieces.iter().enumerate() {
        out.push(Trim {
            edge,
            id,
            start: (i == 0).then_some(from),
            end: (i + 1 == pieces.len()).then_some(to),
        });
    }
}

pub(super) struct Face {
    owner: usize,
    z: f64,
    up: bool,
    trims: Vec<Trim>,
    region: Region,
}

impl Face {
    pub(super) fn new(owner: usize, z: f64, signed: f64, trims: Vec<Trim>) -> R<Self> {
        if trims.len() > 1200 {
            return Err("STEP cap edge limit".into());
        }
        let up = signed > 0.;
        let region = chain(
            trims
                .iter()
                .map(|t| if up { t.edge } else { t.edge.reverse() })
                .collect(),
        )?;
        Ok(Self {
            owner,
            z,
            up,
            trims,
            region,
        })
    }

    fn check_pair(&self, other: &Self) -> R<()> {
        for a in &self.trims {
            for b in &other.trims {
                if a.id == b.id {
                    // A genuine subdivision of one planar face has opposite
                    // traversal along the shared edge, but the same normal.
                    if self.up != other.up {
                        return Err(CONTACT.into());
                    }
                } else {
                    a.check(b)?;
                }
            }
        }
        // With no unshared boundary intersections, each open trim lies
        // entirely inside or outside the other face. Check both directions.
        for (a, b) in [(self, other), (other, self)] {
            for t in &a.trims {
                if !b.trims.iter().any(|e| e.id == t.id) && contains(&b.region, t.edge.at(0.5)) {
                    return Err(CONTACT.into());
                }
            }
        }
        Ok(())
    }
}

pub(super) fn check(faces: &mut [Face]) -> R<()> {
    faces.sort_by(|a, b| a.owner.cmp(&b.owner).then_with(|| a.z.total_cmp(&b.z)));
    let mut remaining = 5_000_000usize;
    for (i, a) in faces.iter().enumerate() {
        for b in &faces[i + 1..] {
            if a.owner != b.owner || b.z - a.z > EPS {
                break;
            }
            remaining = remaining
                .checked_sub(a.trims.len() * b.trims.len())
                .ok_or("STEP cap comparison limit")?;
            a.check_pair(b)?;
        }
    }
    Ok(())
}

#[test]
fn step_coplanar_subdivision_requires_shared_topology() {
    fn square(x: f64, vertices: [Index; 4], ids: [Index; 4]) -> Face {
        let points = [xy(x, 0.), xy(x + 1., 0.), xy(x + 1., 1.), xy(x, 1.)];
        let mut trims = Vec::new();
        for i in 0..4 {
            let j = (i + 1) % 4;
            record(
                &mut trims,
                &[(0., Edge::line(points[i], points[j]))],
                ids[i],
                vertices[i],
                vertices[j],
            );
        }
        Face::new(0, 0., 1., trims).unwrap()
    }
    let a = square(0., [1, 2, 3, 4], [11, 12, 13, 14]);
    let mut b = square(1., [2, 5, 6, 3], [15, 16, 17, 12]);
    a.check_pair(&b).unwrap();
    b.trims[3].id = 99;
    assert!(a.check_pair(&b).is_err());
    b.trims[3].id = 12;
    b.trims[0].start = None;
    assert!(a.check_pair(&b).is_err());
}
