//! Stable picks are resolved against the source solid in its local frame.
//! Numeric handles remain available for old documents and viewport picking.
use super::*;
use kernel::Solid;
use spline::{Patch, Skin};
mod corner;
mod crossings;
mod fit;
mod fold;
mod free;
mod graph;
mod junction;
mod mixed;
mod network;
mod ortho;
mod pipe;
mod prism;
mod rail;
mod reflex;
mod section;
pub(crate) mod shell;
mod turn;
use shell::*;
const RIM: usize = 100_000;
const BALL: usize = 200_000;
const RAIL: usize = 300_000;

pub(super) const NETWORK: usize = 400_000;
const PIPE: usize = 500_000;
const FREE: usize = 600_000;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NetworkRadii {
    edges: Vec<f64>,
    vertices: Vec<f64>,
}
pub(super) struct SupportSet {
    pub frame: Solid,
    body: Source,
}
enum Source {
    Network(network::Network),
    Fold(fold::Fold),
    Pipe(pipe::Joint),
    Free(Box<free::Pair>),
}
impl SupportSet {
    pub fn folded(p: &Patch) -> R<Option<(Self, Mesh, Skin)>> {
        let Some(fold) = fold::Fold::read(p)? else {
            return Ok(None);
        };
        let shell = fold.build(0., None)?;
        let source = Self::new(Source::Fold(fold));
        let mesh = shell.mesh(&source.frame)?;
        Ok(Some((source, mesh, Skin::Blend(shell))))
    }
    fn new(body: Source) -> Self {
        Self {
            body,
            frame: Solid {
                origin: [0.; 3],
                axes: BASIS,
                layers: vec![],
            },
        }
    }
    pub fn loft(rings: &[Face; 2]) -> Option<Self> {
        reflex::Loft::read(rings).map(|n| Self::new(Source::Network(n)))
    }
    pub fn network(mesh: &Mesh) -> Option<Self> {
        network::Network::read(mesh)
            .or_else(|| reflex::Loft::panels(mesh))
            .map(|n| Self::new(Source::Network(n)))
    }
    pub fn planar_boundary(b: &spatial::Boundary) -> Option<Self> {
        // A spatial preview contains arbitrary station splits. Read the
        // analytic plane loops, so sampling density cannot change a pick.
        if b.faces.iter().any(|f| f.surface.radius != 0.)
            || b.edges
                .iter()
                .any(|e| !matches!(e.curve, spatial::Curve::Line))
        {
            return None;
        }
        let faces = b
            .faces
            .iter()
            .map(|f| {
                f.edges
                    .iter()
                    .map(|&(i, forward)| {
                        let edge = &b.edges[i];
                        b.points[if forward { edge.start } else { edge.end }]
                    })
                    .collect()
            })
            .collect();
        Self::network(&faces)
    }
    pub fn pipe(a: &Body, b: &Body) -> Option<Self> {
        pipe::Joint::read(a, b).map(|j| Self::new(Source::Pipe(j)))
    }
    pub fn free(a: &Body, b: &Body, mode: Mode) -> Option<(Self, Mesh, Skin)> {
        if mode == Mode::Cut {
            let joint = pipe::Joint::hollow(a.support.as_ref()?, b.support.as_ref()?)?;
            let shell = joint.blend(0.).ok()?;
            let candidate = Self::new(Source::Pipe(joint));
            let mesh = shell.mesh(&candidate.frame).ok()?;
            return Some((candidate, mesh, Skin::Blend(shell)));
        }
        // Leave the established level-rim Boolean and volume integration
        // untouched. Attach its blend references after that solve.
        if Self::level_pair(a, b) {
            return None;
        }
        let (p, frame) = free::Pair::read(a, b, mode)?;
        let shell = p.blend(&Laws::new()).ok()?;
        let mesh = shell.mesh(&frame).ok()?;
        Some((
            Self {
                frame,
                body: Source::Free(Box::new(p)),
            },
            mesh,
            Skin::Blend(shell),
        ))
    }
    fn level_pair(a: &Body, b: &Body) -> bool {
        [a, b]
            .iter()
            .all(|b| matches!(&b.patch,Some((Skin::Roof(p),_)) if p.level_rim()))
    }
    pub fn trimmed(a: &Body, b: &Body, mode: Mode) -> Option<Self> {
        if !Self::level_pair(a, b) {
            return None;
        }
        let (p, frame) = free::Pair::read(a, b, mode)?;
        Some(Self {
            frame,
            body: Source::Free(Box::new(p)),
        })
    }
    pub fn targets(&self, picks: &mut Picks) -> R<()> {
        match &self.body {
            Source::Fold(f) => f.targets(&self.frame, picks),
            Source::Network(n) => n.targets(&self.frame, picks),
            Source::Pipe(j) => j.targets(&self.frame, picks)?,
            Source::Free(p) => p.targets(&self.frame, picks),
        }
        Ok(())
    }
    pub fn linked_radii(&self) -> Option<(usize, usize)> {
        match &self.body {
            Source::Free(pair) => pair.junction_counts(),
            _ => None,
        }
    }
    pub fn fitted(&self) -> bool {
        matches!(self.body, Source::Free(_) | Source::Pipe(_))
    }
}

// Store local support geometry and accepted laws. Later features re-trim
// the original faces together, never offset the sampled display mesh.
type Laws = BTreeMap<usize, [f64; 2]>;
#[derive(Clone)]
enum Chain {
    Network(Box<network::Network>, f64, Laws),
    Ortho(Box<ortho::Corners>, f64, Laws),
    Prism([f64; 2], Laws),
    Fold(Box<section::Fold>, Laws),
    Graph(Box<graph::Graph>, Laws),
    Junction(Box<junction::Junction>, Laws),
    Turn(Laws),
    Rails(rail::Profile, Laws),
    Free(Box<free::Pair>, Laws),
}
impl Chain {
    fn laws(&self) -> &Laws {
        match self {
            Self::Network(_, _, l)
            | Self::Ortho(_, _, l)
            | Self::Prism(_, l)
            | Self::Fold(_, l)
            | Self::Graph(_, l)
            | Self::Junction(_, l)
            | Self::Turn(l)
            | Self::Rails(_, l)
            | Self::Free(_, l) => l,
        }
    }
    fn build(self, s: &Solid) -> R<(Mesh, (Skin, Solid))> {
        let mut shell = match &self {
            Self::Network(n, r, l) => n.members(*r, l)?,
            Self::Ortho(c, r, l) => c.blend(*r, l)?,
            Self::Prism([r, t], l) => prism::members(s, *r, *t, l)?,
            Self::Turn(l) => turn::Profile::read(s)
                .ok_or("Expected coaxial circular walls")?
                .blend(l)?,
            Self::Fold(f, l) => f.blend(l)?,
            Self::Graph(f, l) => f.blend(l)?,
            Self::Junction(f, l) => f.blend(l)?,
            Self::Rails(p, l) => p.blend(l)?,
            Self::Free(p, l) => p.blend(l)?,
        };
        shell.1 = Some(self);
        Ok((shell.mesh(s)?, (Skin::Blend(shell), s.clone())))
    }
}

#[derive(Default)]
pub(super) struct Picks {
    pub segments: Vec<(usize, P, P)>,
    pub keys: BTreeMap<usize, String>,
    pub legacy: BTreeMap<usize, String>,
}
impl Picks {
    fn push(&mut self, id: usize, key: String, pts: &[P]) {
        self.keys.insert(id, key);
        self.segments
            .extend(pts.windows(2).map(|p| (id, p[0], p[1])))
    }
    fn stock_edges(&mut self, s: &Solid, net: Option<&ortho::Corners>) {
        let edges = s.edges();
        if edges.is_empty() {
            return;
        }
        let local = |p| s.axes.map(|d| dot(sub(p, s.origin), d));
        let [lo, hi] = bounds(&vec![edges
            .iter()
            .flat_map(|&(_, p, q)| [local(p), local(q)])
            .collect()]);
        let normalized = |u: P| -> [i64; 3] {
            std::array::from_fn(|k| {
                ((u[k] - lo[k]) / (hi[k] - lo[k]).max(EPS) * 1e8).round() as i64
            })
        };
        let grid = net.map(ortho::Corners::stock_key);
        for &(id, p, q) in &edges {
            let (a, b) = (local(p), local(q));
            let key = grid.as_ref().and_then(|key| key(a, b)).unwrap_or_else(|| {
                let (a, b) = (normalized(a), normalized(b));
                format!("edge/{}/{:?}/{:?}", edges.len(), a.min(b), a.max(b))
            });
            self.push(id, key, &[p, q]);
        }
    }
    pub fn collect(shape: Option<&Solid>, patch: Option<&(Skin, Solid)>) -> Self {
        let mut picks = Self::default();
        if let Some(s) = shape {
            prism::targets(s, &mut picks);
            let net = ortho::Corners::read(s);
            if let Some(net) = &net {
                net.targets(s, &mut picks, false)
            }
            picks.stock_edges(s, net.as_ref());
            if let Some(profile) = turn::Profile::read(s) {
                profile.targets(s, &mut picks)
            }
            if let Some(limits) = corner::block(s) {
                corner::targets(s, limits, &mut picks)
            }
        }
        if let Some((skin, s)) = patch {
            match skin {
                Skin::Roof(p) => {
                    if let Some(profile) = rail::Profile::read(p) {
                        profile.targets(s, &mut picks)
                    }
                }
                Skin::Blend(shell) => {
                    if let Some(chain) = &shell.1 {
                        match chain {
                            Chain::Network(n, _, _) => n.individual(s, &mut picks),
                            Chain::Ortho(net, _, _) => net.targets(s, &mut picks, true),
                            Chain::Prism(_, _) => prism::individual(s, &mut picks),
                            Chain::Fold(f, _) => f.targets(s, &mut picks),
                            Chain::Graph(f, _) => f.targets(s, &mut picks),
                            Chain::Junction(f, _) => f.targets(s, &mut picks),
                            Chain::Rails(p, _) => p.targets(s, &mut picks),
                            Chain::Free(p, _) => p.targets(s, &mut picks),
                            Chain::Turn(_) => {
                                if let Some(profile) = turn::Profile::read(s) {
                                    profile.targets(s, &mut picks)
                                }
                            }
                        }
                        picks.keys.retain(|key, _| !chain.laws().contains_key(key));
                        picks.legacy.retain(|id, _| picks.keys.contains_key(id));
                        picks
                            .segments
                            .retain(|(key, _, _)| picks.keys.contains_key(key));
                    }
                }
                _ => (),
            }
        }
        picks
    }
}
// A simple four-arm crossing is identified by the stock side it exits,
// the ordered owners across it and the selected Boolean envelope.
// Store traversal direction separately from that identity.
fn branch_key(arm: usize, owners: [Id; 2], sign: f64, inward: bool) -> String {
    let direction = if inward { "in" } else { "out" };
    format!("fork/{arm}/{}/{}/{sign}/{direction}", owners[0], owners[1])
}

pub(super) struct Binding {
    pub index: usize,
    pub key: String,
    pub reverse: bool,
    pub reordered: Option<NetworkRadii>,
}

pub(super) fn resolve(
    body: &Body,
    index: usize,
    saved: Option<&str>,
    law: Option<&NetworkRadii>,
) -> R<Binding> {
    let refs = &body.blend_refs;
    let find = |keys: &BTreeMap<usize, String>, key: &str| -> R<usize> {
        // A ruled saddle walks out from the crossing. A graph walks in
        // on its low sides. Only the traversal suffix may differ.
        let opposite = match (key.split('/').nth(1), key.rsplit_once('/')) {
            (Some("fork"), Some((base, "in"))) => Some(format!("{base}/out")),
            (Some("fork"), Some((base, "out"))) => Some(format!("{base}/in")),
            _ => None,
        };
        let mut hits = keys.iter().filter(|(_, v)| {
            let candidate = format!("{}/{v}", body.id);
            candidate == key || opposite.as_ref() == Some(&candidate)
        });
        let Some((&id, _)) = hits.next() else {
            return Err(format!("Edge {key} changed or split. Reselect the edge"));
        };
        if hits.next().is_some() {
            return Err(format!("Ambiguous edge {key}. Reselect the edge"));
        }
        Ok(id)
    };
    let current = |id: usize| {
        refs.get(&id)
            .map(|v| format!("{}/{v}", body.id))
            .ok_or_else(|| format!("Edge {id} on #{} unavailable. Reselect the edge", body.id))
    };
    let key = match saved {
        // Older uniform networks stored counts alone. Upgrade their binding
        // to the ordered support incidences before allowing local overrides.
        Some(s)
            if index == NETWORK
                && s.split('/').count() == 4
                && refs
                    .get(&index)
                    .is_some_and(|v| format!("{}/{v}", body.id).starts_with(&format!("{s}/"))) =>
        {
            format!("{}/{}", body.id, refs[&index])
        }
        // Upgrade an old endpoint pick only if it still matches exactly once.
        // Never use the numeric handle to recover a missing reference.
        Some(s)
            if s.split('/').nth(1) == Some("edge")
                && !s.contains("/edge/grid/")
                && refs.values().any(|v| v.starts_with("edge/grid/")) =>
        {
            let mut old = Picks::default();
            if let Some(stock) = &body.shape {
                old.stock_edges(stock, None);
            }
            current(find(&old.keys, s)?)?
        }
        // Match the complete old contour or trim key before upgrading.
        // Consumed members have already been removed from both maps.
        Some(s)
            if !body.legacy_blend_refs.is_empty()
                && body
                    .legacy_blend_refs
                    .values()
                    .any(|v| format!("{}/{v}", body.id) == s) =>
        {
            current(find(&body.legacy_blend_refs, s)?)?
        }
        Some(s) => s.to_string(),
        None => current(index)?,
    };
    if refs
        .get(&FREE)
        .is_some_and(|v| v.starts_with("free/linked/"))
    {
        let actual = current(FREE)?;
        if key != actual {
            if let Some(SupportSet {
                body: Source::Free(pair),
                ..
            }) = &body.support
            {
                let reordered = pair.rebind_linked(body.id, &key, law)?;
                return Ok(Binding {
                    index: FREE,
                    key: actual,
                    reverse: false,
                    reordered,
                });
            }
        }
    }
    let index = find(refs, &key)?;
    let actual = current(index)?;
    Ok(Binding {
        index,
        reverse: actual != key,
        reordered: None,
        key: actual,
    })
}
pub(super) fn fork_target(body: &Body, index: usize) -> bool {
    index == FREE
        && matches!(
            body.support.as_ref().map(|s| &s.body),
            Some(Source::Free(p)) if p.is_fork()
        )
}
pub(super) fn build(
    body: &Body,
    index: usize,
    r: f64,
    end: f64,
    radii: Option<&[f64]>,
    lower: Option<f64>,
    network_radii: Option<&NetworkRadii>,
) -> R<(Mesh, (Skin, Solid))> {
    positive(r)?;
    positive(end)?;
    if index == prism::ID {
        let s = body.shape.as_ref().ok_or("Missing prismatic supports")?;
        if radii.is_none() && lower.is_none() {
            return Chain::Prism([r, end], Laws::new()).build(s);
        }
        let shell = prism::blend(s, r, [lower.unwrap_or(end), end], radii)?;
        return Ok((shell.mesh(s)?, (Skin::Blend(shell), s.clone())));
    }
    if radii.is_some() || lower.is_some() {
        return Err("Select a prism network for separate upright or rim radii".into());
    }
    if index == ortho::ALL {
        if r != end {
            return Err("Choose the base radius, then edit each edge individually".into());
        }
        let s = body.shape.as_ref().ok_or("Missing orthogonal stock")?;
        let net = ortho::Corners::read(s).ok_or("Missing corner graph")?;
        return Chain::Ortho(Box::new(net), r, Laws::new()).build(s);
    }
    if matches!(index, NETWORK | PIPE) {
        let support = body.support.as_ref().ok_or("Missing blend supports")?;
        let shell = match &support.body {
            Source::Free(_) => return Err("Reselect the surface trim".into()),
            _ if r != end => return Err("Use one ball radius across a connected network".into()),
            Source::Network(n) => match network_radii {
                Some(law) => n.mixed(law)?,
                None if n.loft.is_none() => {
                    return Chain::Network(Box::new(n.clone()), r, Laws::new())
                        .build(&support.frame)
                }
                None => n.blend(r)?,
            },
            Source::Fold(f) => f.build(r, network_radii)?,
            Source::Pipe(j) => j.blend(r)?,
        };
        return Ok((
            shell.mesh(&support.frame)?,
            (Skin::Blend(shell), support.frame.clone()),
        ));
    }
    if let Some(SupportSet {
        body: Source::Free(p),
        frame,
    }) = &body.support
    {
        let mut laws = Laws::from([(index, [r, end])]);
        if let Some(law) = network_radii {
            if let Some((count, edges)) = p.junction_counts() {
                if law.edges.len() != edges || law.vertices.len() != count {
                    return Err(format!("Expected {edges} arms and {count} junctions"));
                }
                for &value in law.edges.iter().chain(&law.vertices) {
                    positive(value)?;
                }
                for (i, &r) in law.vertices.iter().enumerate() {
                    laws.insert(FREE + law.edges.len() + 1 + i, [r, r]);
                }
                for (i, &r) in law.edges.iter().enumerate() {
                    laws.insert(FREE + 1 + i, [r, r]);
                }
                return Chain::Free(p.clone(), laws).build(frame);
            }
            if !p.is_fork() || law.edges.len() != 3 || law.vertices.len() != 1 {
                return Err("Expected three fork arms and one junction".into());
            }
            let ball = law.vertices[0];
            positive(ball)?;
            laws.insert(FREE, [ball, ball]);
            for (i, &wall) in law.edges.iter().enumerate() {
                positive(wall).map_err(|e| format!("Fork arm {}: {e}", i + 1))?;
                laws.insert(FREE + i + 1, [ball, wall]);
            }
        }
        return Chain::Free(p.clone(), laws).build(frame);
    }
    let (mut chain, s) = match &body.patch {
        Some((Skin::Blend(shell), s)) => (shell.1.clone().ok_or("No remaining blend support")?, s),
        Some((Skin::Roof(p), s)) => (
            Chain::Rails(
                rail::Profile::read(p).ok_or("Expected a spline rail")?,
                Laws::new(),
            ),
            s,
        ),
        _ => {
            let s = body.shape.as_ref().ok_or("Expected analytic stock")?;
            if index >= BALL {
                if r != end {
                    return Err("Use one radius for a rolling ball corner".into());
                }
                let shell = corner::blend(
                    corner::block(s).ok_or("Expected a convex four-sided prism")?,
                    index - BALL,
                    r,
                )?;
                return Ok((shell.mesh(s)?, (Skin::Blend(shell), s.clone())));
            }
            (Chain::Turn(Laws::new()), s)
        }
    };
    let laws = match &mut chain {
        Chain::Network(_, _, l)
        | Chain::Ortho(_, _, l)
        | Chain::Prism(_, l)
        | Chain::Fold(_, l)
        | Chain::Graph(_, l)
        | Chain::Junction(_, l)
        | Chain::Turn(l)
        | Chain::Rails(_, l)
        | Chain::Free(_, l) => l,
    };
    if laws.insert(index, [r, end]).is_some() {
        return Err("Edge already consumed".into());
    }
    chain.build(s)
}

pub(super) fn folded(roof: &Patch, id: Id) -> Option<R<(Mesh, (Skin, Solid))>> {
    let profile = section::Fold::read(roof, id)?;
    Some(
        roof.stock()
            .and_then(|s| Chain::Fold(Box::new(profile), Laws::new()).build(&s)),
    )
}
pub(super) fn section_pair(a: &Body, b: &Body, mode: Mode) -> Option<R<(Mesh, (Skin, Solid))>> {
    if let Some((j, s)) = junction::Junction::read(a, b, mode) {
        return Some(Chain::Junction(Box::new(j), Laws::new()).build(&s));
    }
    if let Some((g, s)) = graph::Graph::read(a, b, mode) {
        return Some(Chain::Graph(Box::new(g), Laws::new()).build(&s));
    }
    let (profile, s) = section::Fold::cross(a, b, mode)?;
    Some(Chain::Fold(Box::new(profile), Laws::new()).build(&s))
}
impl Shell {
    pub(in crate::workbench) fn fitted(&self) -> bool {
        matches!(
            self.1,
            Some(Chain::Fold(..) | Chain::Graph(..) | Chain::Junction(..))
        )
    }
}
pub(super) fn cross_roofs(
    a: &Body,
    b: &Body,
    mode: Mode,
    grid_input: bool,
) -> Option<R<(Mesh, (Skin, Solid))>> {
    let (Skin::Roof(x), s) = a.patch.as_ref()? else {
        return None;
    };
    let (Skin::Roof(y), t) = b.patch.as_ref()? else {
        return None;
    };
    if mode == Mode::Cut || s.origin != t.origin || s.axes != t.axes {
        return None;
    }
    let mut profile = rail::Profile::cross(x, y, a.id, b.id, mode)?;
    if grid_input {
        profile.grid_input = free::Pair::read(a, b, mode).map(|(pair, _)| Box::new(pair));
    }
    Some(Chain::Rails(profile, Laws::new()).build(s))
}
pub(super) fn special(index: usize) -> bool {
    index >= RIM
}

#[cfg(test)]
mod tests;
