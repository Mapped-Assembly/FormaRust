//! Resolve authored offsets once per rebuild, before numerical iteration.
//! Never persist the derived offsets or use tessellation indices as identities.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Reference {
    #[default]
    Center,
    Datum,
    Start,
    End,
    Bore,
    Shaft,
}

fn circle(w: &kernel::Loop) -> Option<P> {
    let center = w.first()?.center?;
    let radius = w[0].radius();
    w.iter()
        .all(|e| {
            e.center.is_some_and(|c| norm(sub(c, center)) < EPS)
                && (e.radius() - radius).abs() < EPS
                && e.ccw == w[0].ccw
        })
        .then_some(center)
}

fn cap_center(w: &kernel::Loop) -> Option<P> {
    if let Some(c) = circle(w) {
        return Some(c);
    }
    if w.len() != 4 || w.iter().any(|e| e.center.is_some()) {
        return None;
    }
    let x = sub(w[1].a, w[0].a);
    let y = sub(w[2].a, w[1].a);
    let mid = mul(add(w[0].a, w[2].a), 0.5);
    (norm(sub(mid, mul(add(w[1].a, w[3].a), 0.5))) < EPS && dot(unit(x), unit(y)).abs() < EPS)
        .then_some(mid)
}

impl Reference {
    pub(super) fn is_center(&self) -> bool {
        *self == Self::Center
    }

    fn anchor(self, solid: &kernel::Solid) -> R<P> {
        if self == Self::Datum {
            return Ok([0.; 3]);
        }
        let [layer] = solid.layers.as_slice() else {
            return Err("expected a single extrusion section".into());
        };
        let mut outer = layer.loops.iter().filter(|w| kernel::signed_area(w) > 0.);
        let rim = outer.next().ok_or("missing outer boundary")?;
        if outer.next().is_some() {
            return Err("ambiguous outer boundary".into());
        }
        let mid = (layer.lo + layer.hi) * 0.5;
        let (mut point, z) = match self {
            Self::Start | Self::End => (
                cap_center(rim).ok_or("expected a rectangular or circular rim")?,
                if self == Self::Start {
                    layer.lo
                } else {
                    layer.hi
                },
            ),
            Self::Shaft => (circle(rim).ok_or("missing circular shaft")?, mid),
            Self::Bore => {
                let mut holes = layer
                    .loops
                    .iter()
                    .filter(|w| kernel::signed_area(w) < 0.)
                    .filter_map(circle);
                let hole = holes.next().ok_or("missing circular bore")?;
                if holes.next().is_some() {
                    return Err("ambiguous circular bore".into());
                }
                (hole, mid)
            }
            Self::Center | Self::Datum => unreachable!(),
        };
        point[2] = z;
        Ok(point)
    }

    fn bind(self, bodies: &[Body], id: Id, p: &mut P, u: &mut P) -> R<()> {
        if self.is_center() {
            return Ok(());
        }
        let body = bodies
            .iter()
            .find(|b| b.id == id)
            .ok_or("missing active body")?;
        let solid = body.shape.as_ref().ok_or("exact section unavailable")?;
        let world = solid.world(add(self.anchor(solid)?, *p));
        let local = |v| body.frame.map(|axis| dot(axis, v));
        *p = local(sub(world, centre(body.bounds)));
        *u = local(map(solid.axes, *u));
        Ok(())
    }
}

pub(super) fn resolve(bodies: &[Body], graph: &[Constraint]) -> R<Vec<Constraint>> {
    let mut resolved = graph.to_vec();
    for (i, c) in resolved.iter_mut().enumerate() {
        for (id, key, p, u) in [
            (c.a, c.ref_a, &mut c.p, &mut c.u),
            (c.b, c.ref_b, &mut c.q, &mut c.v),
        ] {
            key.bind(bodies, id, p, u).map_err(|e| {
                format!(
                    "Constraint {} ({}) · body #{id} {key:?} · {e}",
                    i + 1,
                    c.source.as_deref().unwrap_or("unnamed")
                )
            })?;
        }
    }
    Ok(resolved)
}
