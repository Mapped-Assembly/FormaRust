//! Check the closures of constant-profile slabs before flattening STEP
//! shells into stock. A shared cap has zero volume and escapes a flux test.
use super::*;

pub(super) struct Wall {
    pub lo: f64,
    pub hi: f64,
    pub owner: usize,
    pub edge: Edge,
}

struct Section {
    lo: f64,
    hi: f64,
    outer: Region,
    cavities: BTreeMap<usize, Region>,
}

// Disjoint boundaries make membership constant along each connected wire.
// Check in both directions: a void can completely surround a through-hole
// without crossing its boundary or placing a vertex outside the stock.
fn enclosed(outer: &Region, cavity: &Region) -> R<()> {
    if boundary_contact(outer, cavity)
        || cavity.iter().any(|w| !contains(outer, w[0].a))
        || outer.iter().any(|w| contains(cavity, w[0].a))
    {
        return Err("STEP cavity touches or leaves the outer shell".into());
    }
    Ok(())
}

fn separate(a: &Region, b: &Region) -> R<()> {
    if contact(a, b) {
        return Err("STEP cavities touch or overlap".into());
    }
    Ok(())
}

impl Section {
    fn new(lo: f64, hi: f64, walls: &[Wall]) -> R<Self> {
        let mid = 0.5 * (lo + hi);
        let mut pieces = BTreeMap::<usize, Loop>::new();
        for (i, wall) in walls
            .iter()
            .filter(|w| w.lo < mid && mid < w.hi)
            .enumerate()
        {
            if i >= 600 {
                return Err("Too many STEP profile edges".into());
            }
            pieces.entry(wall.owner).or_default().push(wall.edge);
        }
        let outer = chain(pieces.remove(&0).ok_or("Missing STEP exterior section")?)?;
        let mut cavities = BTreeMap::new();
        for (owner, edges) in pieces {
            let cavity = chain(edges)?;
            enclosed(&outer, &cavity)?;
            for other in cavities.values() {
                separate(&cavity, other)?;
            }
            cavities.insert(owner, cavity);
        }
        Ok(Self {
            lo,
            hi,
            outer,
            cavities,
        })
    }

    fn check_station(&self, above: &Self) -> R<()> {
        // At a shoulder the exterior can shrink or expose a new hole.
        // Both limiting profiles must contain the closure of each void.
        for (id, below) in &self.cavities {
            enclosed(&above.outer, below)?;
            for (other, upper) in &above.cavities {
                if id != other {
                    separate(below, upper)?;
                }
            }
        }
        for upper in above.cavities.values() {
            enclosed(&self.outer, upper)?;
        }
        Ok(())
    }

    fn layer(self) -> Layer {
        let mut loops = self.outer;
        for cavity in self.cavities.into_values() {
            loops.extend(cavity);
        }
        Layer {
            lo: self.lo,
            hi: self.hi,
            loops,
        }
    }
}

pub(super) fn solid(heights: &[f64], walls: &[Wall]) -> R<Solid> {
    let mut layers = Vec::new();
    let mut previous: Option<Section> = None;
    for pair in heights.windows(2) {
        let next = Section::new(pair[0], pair[1], walls)?;
        if let Some(below) = previous {
            below.check_station(&next)?;
            layers.push(below.layer());
        }
        previous = Some(next);
    }
    if let Some(last) = previous {
        layers.push(last.layer())
    }
    Solid::new(layers)
}
