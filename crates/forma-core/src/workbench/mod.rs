//! Interactive CAD document. The same transactions drive manual and model edits.
pub(crate) mod blend;
mod detail;
mod drag;
pub mod editable;
mod finish;
pub(crate) mod flow;
pub mod generators;
mod geometry;
pub mod inspection;
pub mod instance_asset;
pub(crate) mod kernel;
mod machine;
mod mesh;
mod profiles;
mod reconstruct;
pub mod solid_asset;
mod solver;
pub use solver::assembly::assembly_transaction;
pub use solver::assembly::machine::compile_machine;
pub(crate) use solver::{fit_faces, FaceMate};
pub(crate) mod spatial;
pub(crate) mod spline;
use mesh::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

type R<T> = Result<T, String>;
type Id = u32;
fn positive(x: f64) -> R<()> {
    if x < 0.001 {
        Err("Dimension must be at least 0.001 mm".into())
    } else {
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Segment {
    length: f64,
    angle: f64,
    sweep: f64,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Union,
    Cut,
    Intersect,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Kind {
    Assembly {
        grounded: Vec<Id>,
        constraints: Vec<solver::Constraint>,
    },
    Curve {
        curve: Box<spline::path::Curve>,
    },
    Surface {
        surface: Box<spline::sheet::Surface>,
    },
    Nurbs {
        patch: spline::Patch,
    },
    Mesh {
        vertices: Vec<P>,
        triangles: Vec<[usize; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cylinder_tolerance_mm: Option<f64>,
    },
    Imported {
        layers: Vec<kernel::Layer>,
    },
    Rectangle {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    Circle {
        x: f64,
        y: f64,
        radius: f64,
    },
    Path {
        x: f64,
        y: f64,
        segments: Vec<Segment>,
        closing: f64,
    },
    Detail {
        body: Id,
        pattern: detail::Pattern,
    },
    Pocket {
        body: Id,
        width: f64,
        height: f64,
        depth: f64,
        x: f64,
        y: f64,
    },
    Opening {
        body: Id,
        width: f64,
        height: f64,
        x: f64,
        y: f64,
    },
    Extrude {
        profile: Id,
        height: f64,
    },
    Geometry {
        geometry: geometry::Geometry,
    },
    Engraved {
        profile: Id,
        height: f64,
    },
    Sector {
        profile: Id,
        degrees: f64,
    },
    Revolve {
        profile: Id,
        offset: f64,
    },
    Loft {
        profile: Id,
        top: Id,
        height: f64,
    },
    Sweep {
        profile: Id,
        height: f64,
        dx: f64,
        dy: f64,
        bend: f64,
    },
    Fillet {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        network_radii: Option<blend::NetworkRadii>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axial_radii: Option<Vec<f64>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lower_rim_radius: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edge_ref: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_radius: Option<f64>,
        body: Id,
        radius: f64,
        corner: usize,
    },
    Chamfer {
        body: Id,
        distance: f64,
        corner: usize,
    },
    Boolean {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        exact: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview_steps: Option<usize>,
        left: Id,
        right: Id,
        mode: Mode,
    },
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mate {
    #[default]
    Free,
    Stack,
    Coaxial,
    Flush,
    Fixed,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Pose {
    x: f64,
    y: f64,
    z: f64,
    yaw: f64,
    pitch: f64,
    roll: f64,
    mate: Mate,
    parent: Id,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    step_assembly: Option<Box<kernel::Tree>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    finish: Option<finish::Recipe>,
    id: Id,
    feature: Kind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    material: String,
    #[serde(default)]
    pose: Pose,
}
#[derive(Serialize)]
struct Body {
    // Face-aligned support flags for cut finish transfer. A flat chord
    // can have every vertex on the original cylinder.
    #[serde(skip)]
    curved: Vec<bool>,
    #[serde(skip)]
    support: Option<blend::SupportSet>,
    #[serde(skip)]
    shape: Option<kernel::Solid>,
    #[serde(skip)]
    spatial: Option<spatial::Boundary>,
    #[serde(skip)]
    ruled: Option<spatial::Model>,
    #[serde(skip)]
    field: Option<flow::Field>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    recovered_supports: BTreeMap<Id, Value>,
    boolean_result: Option<Value>,
    spline_step: bool,
    #[serde(skip)]
    patch: Option<(spline::Skin, kernel::Solid)>,
    #[serde(skip)]
    program: Option<spline::intersection::arrange::Program>,
    analytic_volume: Option<f64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    blend_refs: BTreeMap<usize, String>,
    #[serde(skip)]
    legacy_blend_refs: BTreeMap<usize, String>,
    // Junctions, then independent arms including shared bridges, in solver order.
    #[serde(skip_serializing_if = "Option::is_none")]
    linked_radii: Option<(usize, usize)>,
    blend_edges: Vec<(usize, P, P)>,
    id: Id,
    mesh: Mesh,
    bounds: [P; 2],
    volume: f64,
    #[serde(skip)]
    frame: [P; 3],
    #[serde(skip)]
    source: Option<(Face, f64, Pose)>,
}
#[derive(Serialize)]
struct Scene {
    #[serde(skip)]
    geometry_step: Option<String>,
    #[serde(skip)]
    bindings: BTreeMap<Id, blend::Binding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    surfaces: Vec<spline::sheet::Display>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    paths: Vec<spline::path::Drawing>,
    solver: Option<solver::Report>,
    profiles: BTreeMap<Id, Face>,
    bodies: Vec<Body>,
    clashes: Vec<(Id, Id, f64)>,
}
fn rotate([x, y, z]: P, a: Pose) -> P {
    let (s, c) = a.roll.to_radians().sin_cos();
    let (y, z) = (c * y - s * z, s * y + c * z);
    let (s, c) = a.pitch.to_radians().sin_cos();
    let (x, z) = (c * x + s * z, c * z - s * x);
    let (s, c) = a.yaw.to_radians().sin_cos();
    [c * x - s * y, s * x + c * y, z]
}
const BASIS: [P; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
fn map(frame: [P; 3], v: P) -> P {
    add(
        add(mul(frame[0], v[0]), mul(frame[1], v[1])),
        mul(frame[2], v[2]),
    )
}
fn centre(b: [P; 2]) -> P {
    mul(add(b[0], b[1]), 0.5)
}
fn place(m: &mut Mesh, a: Pose, bodies: &BTreeMap<Id, Body>, input: [P; 3]) -> R<[P; 3]> {
    let frame = input.map(|p| rotate(p, a));
    let mut delta = [a.x, a.y, a.z];
    if matches!(a.mate, Mate::Coaxial | Mate::Fixed) {
        let parent = bodies.get(&a.parent).ok_or("Mate needs an earlier solid")?;
        if matches!(a.mate, Mate::Coaxial)
            && (a.pitch != 0. || a.roll != 0. || a.x != 0. || a.y != 0.)
        {
            return Err(
                "Coaxial mates allow Z offset and yaw only. Clear X, Y, pitch and roll.".into(),
            );
        }
        let origin = centre(bounds(m));
        let destination = add(centre(parent.bounds), map(parent.frame, delta));
        // Input axes are orthogonal. Undo the incoming orientation before
        // applying relative rotation followed by the complete parent frame.
        for p in m.iter_mut().flatten() {
            let v = input.map(|axis| dot(sub(*p, origin), axis));
            *p = add(destination, map(parent.frame, rotate(v, a)));
        }
        return Ok(BASIS.map(|axis| map(parent.frame, rotate(axis, a))));
    }
    for p in m.iter_mut().flatten() {
        *p = rotate(*p, a)
    }
    if !matches!(a.mate, Mate::Free) {
        let target = bodies
            .get(&a.parent)
            .ok_or("Mate needs an earlier solid")?
            .bounds;
        let own = bounds(m);
        if matches!(a.mate, Mate::Stack) {
            let offset = sub(centre(target), centre(own));
            delta = add(delta, [offset[0], offset[1], target[1][2] - own[0][2]]);
        } else {
            delta[2] += target[0][2] - own[0][2];
        }
    }
    for p in m.iter_mut().flatten() {
        *p = add(*p, delta)
    }
    Ok(frame)
}
impl Node {
    // A Boolean continues its left stock. Neither the tool, the sketch
    // nor a placement parent supplies material to a new solid.
    fn stock_input(&self) -> Option<Id> {
        match self.feature {
            Kind::Detail { body, .. }
            | Kind::Fillet { body, .. }
            | Kind::Chamfer { body, .. }
            | Kind::Pocket { body, .. }
            | Kind::Opening { body, .. } => Some(body),
            Kind::Boolean { left, .. } => Some(left),
            _ => None,
        }
    }
}

// Keep a consumed body alive for forks in the history, Boolean operands
// and placement references, even when it is no longer displayed.
fn references_body(node: &Node, id: Id) -> bool {
    node.pose.parent == id
        || node.stock_input() == Some(id)
        || matches!(node.feature, Kind::Boolean { right, .. } if right == id)
}
fn build(nodes: &[Node]) -> R<Scene> {
    build_scene(nodes, None)
}
fn build_scene(nodes: &[Node], mut snapshot: Option<&mut drag::Snapshot>) -> R<Scene> {
    if nodes.len() > 383 {
        return Err("Maximum 383 features".into());
    }
    let mut bindings = BTreeMap::new();
    let mut geometry_step = None;
    let mut profiles = BTreeMap::new();
    let mut surfaces = vec![];
    let mut paths = vec![];
    let mut curves = BTreeMap::<Id, kernel::Loop>::new();
    let mut bodies: BTreeMap<Id, Body> = BTreeMap::new();
    let mut used = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut count = 0;
    for (index, node) in nodes.iter().enumerate() {
        let id = node.id;
        if id == 0 || id > 1_000_000 || !ids.insert(id) {
            return Err("Expected a unique positive feature ID".into());
        }
        let get = |n: &Id| profiles.get(n).ok_or("Select an earlier sketch");
        let body = |n: &Id| bodies.get(n).ok_or("Select an earlier solid");
        let mut source = None;
        let mut measures = None;
        let mut shape = None;
        let mut spatial = None;
        let mut ruled = None;
        let mut field = None;
        let mut support = None;
        let mut patch = None;
        let mut program = None;
        let mut frame = BASIS;
        let mut recovered_supports = BTreeMap::new();
        let mut curved = vec![];
        let mut mesh = match &node.feature {
            Kind::Assembly { .. } => {
                if nodes.last().map(|n| n.id) != Some(id) {
                    return Err("Assembly constraints must follow all solid features".into());
                }
                continue;
            }
            Kind::Curve { curve } => {
                if paths.len() >= 32 {
                    return Err("Maximum 32 spatial curves".into());
                }
                paths.push(curve.draw(id, node.pose)?);
                continue;
            }
            Kind::Surface { surface } => {
                if surfaces.len() >= 16 {
                    return Err("Maximum 16 surface sheets".into());
                }
                let view = surface.display(id, node.pose)?;
                count += view.mesh.len();
                if count > 100_000 {
                    return Err("Surface scene budget exceeded".into());
                }
                surfaces.push(view);
                continue;
            }
            Kind::Nurbs { patch: roof } => {
                let sweep = roof.sweep();
                if roof.net.len() >= 4
                    && roof.net.first() == roof.net.last()
                    && roof.u.degree >= 2
                    && !matches!(sweep, Ok(Some(_)))
                {
                    let history = spline::intersection::arrange::Program::wrapped(roof, id)?;
                    let pair = history.solve()?;
                    let m = spline::intersection::mesh(&pair, 40)?;
                    patch = Some(pair);
                    program = Some(history);
                    m
                } else if let Some((source, m, skin)) = blend::SupportSet::folded(roof)? {
                    patch = Some((skin, source.frame.clone()));
                    support = Some(source);
                    m
                } else if let Some(result) = blend::folded(roof, id) {
                    let (m, pair) = result?;
                    patch = Some(pair);
                    m
                } else if let Some(solid) = sweep? {
                    frame = solid.axes;
                    let m = solid.mesh()?;
                    shape = Some(solid);
                    m
                } else {
                    let m = roof.mesh()?;
                    let stock = roof.stock()?;
                    if !roof.level_rim() {
                        for &e in stock.layers[0].loops.iter().flatten() {
                            spline::intersection::window::rim(roof, e)?;
                        }
                    }
                    patch = Some((spline::Skin::Roof(roof.clone()), stock));
                    m
                }
            }
            Kind::Detail { body: n, pattern } => {
                let parent = body(n)?;
                let solid = pattern.build(nodes, parent)?;
                let m = solid.mesh()?;
                crate::guided::cad::step::validate_section(&solid)?;
                frame = parent.frame;
                shape = Some(solid);
                used.insert(*n);
                m
            }
            Kind::Mesh {
                vertices,
                triangles,
                cylinder_tolerance_mm,
            } => {
                let recovered =
                    reconstruct::recover(id, vertices, triangles, *cylinder_tolerance_mm)?;
                recovered_supports.insert(id, recovered.report);
                shape = recovered.shape;
                ruled = recovered.planes;
                recovered.mesh
            }
            Kind::Imported { layers } => {
                let solid = kernel::Solid::new(layers.clone())?;
                let m = solid.mesh()?;
                shape = Some(solid);
                m
            }
            Kind::Extrude { profile, height } => {
                let p: &Face = get(profile)?;
                source = Some((p.clone(), *height, node.pose));
                let solid = kernel::Solid::extrude(curves[profile].clone(), *height)?;
                let m = solid.mesh()?;
                shape = Some(solid);
                m
            }
            Kind::Pocket {
                body: n,
                width,
                height,
                x,
                y,
                ..
            }
            | Kind::Opening {
                body: n,
                width,
                height,
                x,
                y,
            } => {
                let parent = body(n)?;
                let [lo, hi] = parent.bounds;
                let mid = centre(parent.bounds);
                let depth = match node.feature {
                    Kind::Pocket { depth, .. } => {
                        positive(depth)?;
                        if depth >= hi[2] - lo[2] - EPS {
                            return Err("Pocket must leave a floor".into());
                        }
                        depth
                    }
                    _ => hi[2] - lo[2] + 1.,
                };
                if x.abs() + width / 2. >= (hi[0] - lo[0]) / 2. - EPS
                    || y.abs() + height / 2. >= (hi[1] - lo[1]) / 2. - EPS
                {
                    return Err("Cut breaks through a side wall".into());
                }
                let p = profiles::sketch(&Kind::Rectangle {
                    x: mid[0] + x,
                    y: mid[1] + y,
                    width: *width,
                    height: *height,
                })?;
                let mut cutter = profiles::extrude(&p, depth + 1.)?;
                for v in cutter.iter_mut().flatten() {
                    v[2] += hi[2] - depth
                }
                let m = if let Some(a) = &parent.shape {
                    let mut tool = kernel::Solid::extrude(kernel::polygon(&p), depth + 1.)?;
                    tool.origin[2] = hi[2] - depth;
                    if a.compatible(&tool) {
                        let solid = a.boolean(&tool, Mode::Cut)?;
                        let m = solid.mesh_with_curves(&mut curved)?;
                        shape = Some(solid);
                        m
                    } else {
                        boolean(&parent.mesh, &cutter, Mode::Cut)?
                    }
                } else {
                    boolean(&parent.mesh, &cutter, Mode::Cut)?
                };
                let expected = width * height * depth.min(hi[2] - lo[2]);
                if (parent.volume - volume(&m) - expected).abs() > 1e-6 * expected.max(1.) {
                    return Err("Cut overlaps another cut or misses the stock".into());
                }
                used.insert(*n);
                frame = parent.frame;
                m
            }
            Kind::Loft {
                profile,
                top,
                height,
            } => {
                let rings = profiles::loft_rings(get(profile)?, get(top)?, *height)?;
                if [profile, top]
                    .iter()
                    .all(|i| curves[*i].iter().all(|e| e.center.is_none()))
                {
                    ruled = spatial::Model::ruled(id, &rings[0], &rings[1]);
                    support = blend::SupportSet::loft(&rings);
                }
                if ruled.is_none() {
                    if let Some(m) =
                        flow::Motion::loft(&curves[profile], &curves[top], &rings, *height)
                    {
                        if curves[profile].iter().all(|e| e.center.is_none()) && m.safe() {
                            program = spline::intersection::arrange::Program::twisted(
                                id, &rings, *height,
                            );
                        }
                        field = Some(flow::Field::new(flow::Source::Moving(m)));
                    }
                }
                profiles::skin(&rings)?
            }
            Kind::Geometry { geometry } => {
                if nodes.len() != 1
                    || id != 1
                    || !matches!(node.pose.mate, Mate::Free)
                    || [
                        node.pose.x,
                        node.pose.y,
                        node.pose.z,
                        node.pose.roll,
                        node.pose.pitch,
                        node.pose.yaw,
                    ] != [0.; 6]
                {
                    return Err("Use the geometry origin and axis on a standalone body".into());
                }
                let g = geometry.build()?;
                geometry_step = Some(g.step);
                measures = Some((g.volume, g.bounds));
                g.mesh
            }
            Kind::Engraved { profile, height } => solid_asset::engrave(get(profile)?, *height)?,
            Kind::Sector { profile, degrees } => {
                let solid = editable::sector(get(profile)?, *degrees)?;
                let m = solid.mesh_with_curves(&mut curved)?;
                shape = Some(solid);
                m
            }
            Kind::Revolve { profile, offset } => {
                let p = get(profile)?;
                if let Some(s) = kernel::ring(p, *offset)? {
                    let m = s.mesh()?;
                    shape = Some(s);
                    m
                } else {
                    field = Some(flow::Field::new(flow::Source::Turn(
                        curves[profile].clone(),
                        *offset,
                    )));
                    profiles::revolve(p, *offset)?
                }
            }
            Kind::Sweep {
                profile,
                height,
                dx,
                dy,
                bend,
            } => {
                let base = get(profile)?;
                if *bend == 0. && curves[profile].iter().all(|e| e.center.is_none()) {
                    let top = base.iter().map(|&p| add(p, [*dx, *dy, *height])).collect();
                    ruled = spatial::Model::ruled(id, base, &top);
                }
                if ruled.is_none() {
                    field = Some(flow::Field::new(flow::Source::Moving(flow::Motion::sweep(
                        &curves[profile],
                        *height,
                        *dx,
                        *dy,
                        *bend,
                    ))));
                }
                if *bend != 0. {
                    program = spline::intersection::arrange::Program::bent(
                        id,
                        &curves[profile],
                        [*dx, *dy, *height],
                        *bend,
                    );
                }
                profiles::sweep(base, *height, *dx, *dy, *bend)?
            }
            Kind::Fillet {
                body: n,
                radius: r,
                network_radii,
                axial_radii,
                lower_rim_radius,
                corner,
                end_radius,
                edge_ref,
            } if body(n)?.shape.is_some()
                || body(n)?.patch.is_some()
                || body(n)?.support.is_some() =>
            {
                let parent = body(n)?;
                let mut index = *corner;
                let (mut start, mut end) = (*r, end_radius.unwrap_or(*r));
                if index != 0 || edge_ref.is_some() {
                    let binding =
                        blend::resolve(parent, index, edge_ref.as_deref(), network_radii.as_ref())?;
                    index = binding.index;
                    if binding.reverse {
                        std::mem::swap(&mut start, &mut end);
                    }
                    bindings.insert(id, binding);
                }
                let label = |e: String| format!("Edge {index} on #{n}: {e}");
                frame = parent.frame;
                used.insert(*n);
                if network_radii.is_some()
                    && index != blend::NETWORK
                    && !blend::fork_target(parent, index)
                {
                    return Err(label(
                        "Select an edge network or three-arm fork for network radii".into(),
                    ));
                }
                if (axial_radii.is_some() || lower_rim_radius.is_some()) && !blend::special(index) {
                    return Err("Select a prism network for separate upright or rim radii".into());
                }
                if blend::special(index) || end != *r {
                    let (m, skin) = if blend::special(index) {
                        blend::build(
                            parent,
                            index,
                            start,
                            end,
                            axial_radii.as_deref(),
                            *lower_rim_radius,
                            bindings
                                .get(&id)
                                .and_then(|b| b.reordered.as_ref())
                                .or(network_radii.as_ref()),
                        )
                    } else {
                        spline::taper(
                            parent
                                .shape
                                .as_ref()
                                .ok_or("Select a supported spline edge")?,
                            *r,
                            end,
                            index,
                        )
                    }
                    .map_err(label)?;
                    patch = Some(skin);
                    m
                } else {
                    let s = parent
                        .shape
                        .as_ref()
                        .ok_or("Select a supported spline edge")?
                        .rounded(*r, index)
                        .map_err(label)?;
                    let m = s.mesh()?;
                    shape = Some(s);
                    m
                }
            }
            Kind::Fillet {
                body: n,
                radius: r,
                corner,
                edge_ref: None,
                end_radius: None,
                network_radii: None,
                axial_radii: None,
                lower_rim_radius: None,
            }
            | Kind::Chamfer {
                body: n,
                distance: r,
                corner,
            } => {
                let (p, h, pose) = body(n)?
                    .source
                    .as_ref()
                    .ok_or("Select an extrusion for vertical edge treatment")?;
                let q =
                    profiles::corners(p, *r, *corner, matches!(node.feature, Kind::Fillet { .. }))?;
                let mut m = profiles::extrude(&q, *h)?;
                frame = place(&mut m, *pose, &bodies, BASIS)?;
                used.insert(*n);
                m
            }
            Kind::Fillet { body, corner, .. } => {
                return Err(format!(
                    "Edge {corner} on #{body} no longer available. Reselect the edge"
                ))
            }
            Kind::Boolean {
                left,
                right,
                mode,
                exact,
                preview_steps,
            } => {
                const UNAVAILABLE: &str =
                    "Exact Boolean unavailable for these surfaces or orientations";
                if left == right {
                    return Err("Choose two different solids".into());
                }
                frame = body(left)?.frame;
                used.extend([*left, *right]);
                let (a, b) = (body(left)?, body(right)?);
                recovered_supports.extend(a.recovered_supports.clone());
                recovered_supports.extend(b.recovered_supports.clone());
                if preview_steps.is_some_and(|n| !(4..=64).contains(&n)) {
                    return Err("Use 4–64 Boolean preview steps".into());
                }
                let passage = flow::through(a, b, *mode).or_else(|| {
                    if *mode != Mode::Cut {
                        flow::through(b, a, *mode)
                    } else {
                        None
                    }
                });
                if a.field.is_some() || b.field.is_some() {
                    field = flow::Field::from(a)
                        .zip(flow::Field::from(b))
                        .map(|(x, y)| flow::Field::new(flow::Source::Pair(*mode, x, y)));
                }
                if a.patch.is_some()
                    || b.patch.is_some()
                    || a.program.is_some()
                    || b.program.is_some()
                {
                    program = spline::intersection::arrange::Program::join(a, b, *mode).ok();
                }
                if *mode == Mode::Union {
                    support = blend::SupportSet::pipe(a, b);
                }
                let grid_input = nodes[index + 1..].iter().any(|next| {
                    matches!(next.feature, Kind::Boolean { left, right, exact: false, .. }
                        if left == id || right == id)
                });
                if let Some(pair) = passage {
                    let m = spline::intersection::mesh(&pair, 24)?;
                    patch = Some(pair);
                    m
                } else if let Some(result) = blend::cross_roofs(a, b, *mode, grid_input) {
                    let (m, pair) = result?;
                    patch = Some(pair);
                    m
                } else if let Some(result) = (!*exact)
                    .then(|| blend::section_pair(a, b, *mode))
                    .flatten()
                {
                    let (m, pair) = result?;
                    patch = Some(pair);
                    m
                } else if let Some((candidate, m, skin)) = (!*exact)
                    .then(|| blend::SupportSet::free(a, b, *mode))
                    .flatten()
                {
                    patch = Some((skin, candidate.frame.clone()));
                    support = Some(candidate);
                    m
                } else {
                    let simple = spline::intersection::boolean(a, b, *mode, *exact);
                    let result = match simple {
                        Some(Ok(pair)) => Some(Ok(pair)),
                        other if *exact || program.is_none() => other,
                        Some(Err(e)) if e.starts_with("Empty") => Some(Err(e)),
                        None if a.patch.is_none() && b.patch.is_none() => {
                            program.as_ref().and_then(|p| p.solve().ok().map(Ok))
                        }
                        _ => program.as_ref().map(|p| p.solve()),
                    };
                    if let Some(result) = result {
                        let pair = result?;
                        if matches!(pair.0, spline::Skin::Trimmed(_)) {
                            support = blend::SupportSet::trimmed(a, b, *mode)
                        }
                        let m = spline::intersection::mesh(&pair, 40)?;
                        patch = Some(pair);
                        m
                    } else {
                        match (&a.shape, &b.shape) {
                            (Some(x), Some(y)) if x.compatible(y) => {
                                let solid = x.boolean(y, *mode).map_err(|e| {
                                    if e == "Boolean has no solid volume" {
                                        "Empty Boolean result (disjoint, touching or fully removed)"
                                            .to_string()
                                    } else {
                                        e
                                    }
                                })?;
                                let m = solid.mesh_with_curves(&mut curved)?;
                                shape = Some(solid);
                                m
                            }
                            _ => match spatial::boolean(a, b, *mode, *exact) {
                                Ok(s) => {
                                    let m = if matches!(mode, Mode::Cut) {
                                        s.mesh_with_curves(24, &mut curved)?
                                    } else {
                                        s.mesh(24)?
                                    };
                                    spatial = Some(s);
                                    m
                                }
                                Err(e) if e == "Unsupported spatial Boolean" && !exact => {
                                    boolean(&a.mesh, &b.mesh, *mode)?
                                }
                                Err(e) if e == "Unsupported spatial Boolean" => {
                                    return Err(UNAVAILABLE.into())
                                }
                                Err(e) => return Err(e),
                            },
                        }
                    }
                }
            }
            k => {
                let p = profiles::sketch(k)?;
                curves.insert(id, kernel::contour(k, &p));
                profiles.insert(id, p);
                continue;
            }
        };
        // A linear sewing tolerance is not a minimum volume in mm³.
        // Spatial shells already passed signed integration and incidence checks.
        if mesh.is_empty() || volume(&mesh) <= if spatial.is_some() { 0. } else { EPS } {
            return Err(format!("Feature {id} has no positive volume"));
        }
        count += mesh.len();
        if count > 100_000 || mesh.len() > 20_000 {
            return Err("Too many faces. Simplify the design".into());
        }
        if let Some(boundary) = spatial
            .as_ref()
            .filter(|s| s.faces.iter().all(|f| f.surface.radius == 0.))
        {
            support = blend::SupportSet::planar_boundary(boundary);
        } else if matches!(node.feature, Kind::Loft { .. })
            || shape.as_ref().is_some_and(|s| {
                s.layers
                    .iter()
                    .flat_map(|l| l.loops.iter().flatten())
                    .all(|e| e.center.is_none())
            })
        {
            support = support.or_else(|| blend::SupportSet::network(&mesh));
        }
        if index + 1 == nodes.len() && matches!(patch, Some((spline::Skin::Blend(_), _))) {
            if let Some(cache) = snapshot.as_deref_mut() {
                cache.capture_fillet(nodes, node, &mesh);
            }
        }
        let input = frame;
        let anchor = mesh[0][0];
        frame = place(&mut mesh, node.pose, &bodies, frame)?;
        if let Some(extra) = support.as_mut() {
            let rotate = |p| map(frame, input.map(|u| dot(p, u)));
            extra
                .frame
                .align(BASIS.map(rotate), sub(mesh[0][0], rotate(anchor)));
        }
        if let Some(p) = program.as_mut() {
            let rotate = |p| map(frame, input.map(|u| dot(p, u)));
            p.align(BASIS.map(rotate), sub(mesh[0][0], rotate(anchor)));
        }
        if let Some(f) = &mut field {
            let rotate = |p| map(frame, input.map(|u| dot(p, u)));
            f.place(BASIS.map(rotate), sub(mesh[0][0], rotate(anchor)));
        }
        if let Some(model) = &mut ruled {
            let rotate = |p| map(frame, input.map(|u| dot(p, u)));
            let delta = sub(mesh[0][0], rotate(anchor));
            for s in &mut model.surfaces {
                s.origin = add(rotate(s.origin), delta);
                s.axis = rotate(s.axis);
            }
        }
        if let Some(s) = spatial.as_mut() {
            let rotate = |p| map(frame, input.map(|u| dot(p, u)));
            s.align(BASIS.map(rotate), sub(mesh[0][0], rotate(anchor)));
        }
        if let Some(s) = shape
            .as_mut()
            .or_else(|| patch.as_mut().map(|pair| &mut pair.1))
        {
            let rotate = |p| map(frame, input.map(|u| dot(p, u)));
            // Preserve the established stock placement. Only subsequent member
            // overrides reuse the same frame through long chains of edits.
            if !matches!(
                node.feature,
                Kind::Fillet {
                    corner: 410_000..=499_999,
                    ..
                }
            ) || frame != input
                || mesh[0][0] != anchor
            {
                s.align(BASIS.map(rotate), sub(mesh[0][0], rotate(anchor)));
            }
        }
        if mesh
            .iter()
            .flatten()
            .any(|v| v.iter().any(|x| !x.is_finite() || x.abs() > 1e6))
            || mesh.iter().any(|f| !norm(normal(f)).is_finite())
        {
            return Err("Invalid or out-of-range face".into());
        }
        let mut boolean_result = if let Kind::Boolean {
            left, right, mode, ..
        } = node.feature
        {
            let operands = [left, right];

            let mass = |v: &Body| {
                v.analytic_volume
                    .or_else(|| v.spatial.as_ref().map(|r| r.volume))
                    .unwrap_or(v.volume)
            };
            let (a, b) = (mass(body(&left)?), mass(body(&right)?));
            let status = |v: f64, n: usize| {
                let common = match mode {
                    Mode::Union => a + b - v,
                    Mode::Cut => a - v,
                    Mode::Intersect => v,
                };
                if (mode == Mode::Cut || n > 1) && common.abs() < 64. * f64::EPSILON * (a + b) {
                    if spatial::touching(&bodies[&left], &bodies[&right]) {
                        return "touching";
                    }
                    "disjoint"
                } else if n > 1 {
                    "multi-solid"
                } else {
                    "solid"
                }
            };
            Some(if let Some((skin, stock)) = &patch {
                match skin {
                    spline::Skin::Flow(f) => {
                        json!({"quality":"exact","operands":operands,"status":"solid","solid_count":1,"volume_mm3":f.volume(stock)})
                    }
                    spline::Skin::Blend(shell)
                        if shell.fitted()
                            || support.as_ref().is_some_and(blend::SupportSet::fitted) =>
                    {
                        json!({"quality":"fitted","operands":operands,"status":"solid","solid_count":1,"sample_tolerance_mm":2e-7,"mesh_volume_mm3":volume(&mesh)})
                    }
                    spline::Skin::Blend(_) => {
                        json!({"quality":"exact","operands":operands,"status":"solid","solid_count":1,"trim_tolerance_mm":0.,"mesh_volume_mm3":volume(&mesh)})
                    }
                    spline::Skin::Arrangement(r) => {
                        json!({"quality":"fitted","operands":operands,"surfaces":r.sources,"status":if r.shells.len()>1{"multi-solid"}else{"solid"},"solid_count":r.shells.len(),"trim_loops":r.faces.iter().map(|f| f.rings.len()).sum::<usize>(),"trim_tolerance_mm":1e-6,"volume_mm3":r.volume})
                    }
                    spline::Skin::Window(w) => {
                        json!({"quality":"fitted","operands":operands,"surfaces":w.sources,"status":if w.count>1{"multi-solid"}else{"solid"},"solid_count":w.count,"trim_loops":w.loops,"trim_tolerance_mm":1e-6,"volume_mm3":w.volume})
                    }
                    spline::Skin::Trimmed(s) => {
                        json!({"quality":"fitted","operands":operands,"surfaces":s.ids,"status":if s.count()>1{"multi-solid"}else{"solid"},"solid_count":s.count(),"trim_loops":s.curves.len(),"trim_tolerance_mm":1e-6,"volume_mm3":s.volume})
                    }
                    spline::Skin::Roof(p) => {
                        json!({"quality":"exact","operands":operands,"status":"retained","solid_count":1,"volume_mm3":p.integral()})
                    }
                    _ => unreachable!(),
                }
            } else if let Some(s) = &spatial {
                let sources = s
                    .faces
                    .iter()
                    .map(|f| (f.surface.source, f.surface.index))
                    .collect::<BTreeSet<_>>();
                json!({"quality":if s.bounded{"bounded"}else{"exact"},"operands":operands,
                       "surfaces":sources,"status":status(s.volume,s.shells.len()),"void_count":s.holes.iter().map(Vec::len).sum::<usize>(),"solid_count":s.shells.len(),"trim_tolerance_mm":if s.bounded{1e-6}else{0.},
                       "volume_mm3":s.volume})
            } else if let Some(s) = &shape {
                let count = crate::guided::cad::step::validate_section(s)?;
                json!({"quality":"exact","operands":operands,"volume_mm3":s.volume(),"solid_count":count,"status":status(s.volume(),count)})
            } else {
                json!({"quality":"faceted","operands":operands,"coverage":if field.is_some(){"source"}else{"faceted"}})
            })
        } else {
            None
        };
        if let Some(result) = &mut boolean_result {
            if recovered_supports
                .values()
                .any(|r| r["support"] == "cylinder")
            {
                result["solver_quality"] = result["quality"].clone();
                result["quality"] = json!("reconstructed");
            }
        }
        let mut picks = blend::Picks::collect(shape.as_ref(), patch.as_ref());
        if let Some(extra) = &support {
            extra.targets(&mut picks)?
        }
        // Each fillet already owns its rebuilt support chain. Release
        // spent input meshes after placement and before the next edit.
        // Both the live scene and the current build peak stay bounded.
        if let Kind::Fillet { body: parent, .. } = node.feature {
            if !nodes[index + 1..]
                .iter()
                .any(|next| references_body(next, parent))
            {
                if let Some(previous) = bodies.remove(&parent) {
                    count -= previous.mesh.len();
                }
            }
        }
        bodies.insert(
            id,
            Body {
                ruled,
                field,
                curved,
                id,
                linked_radii: support.as_ref().and_then(blend::SupportSet::linked_radii),
                support,
                blend_edges: picks.segments,
                blend_refs: picks.keys,
                legacy_blend_refs: picks.legacy,
                spline_step: patch.is_some(),
                program,
                analytic_volume: measures
                    .map(|m| m.0)
                    .or_else(|| shape.as_ref().map(kernel::Solid::volume))
                    .or_else(|| spatial.as_ref().filter(|s| !s.bounded).map(|s| s.volume))
                    .or_else(|| match &patch {
                        Some((spline::Skin::Flow(f), s)) => Some(f.volume(s)),
                        _ => None,
                    }),
                patch,
                spatial,
                boolean_result,
                recovered_supports,
                shape,
                bounds: measures.map(|m| m.1).unwrap_or_else(|| bounds(&mesh)),
                volume: volume(&mesh),
                mesh,
                source,
                frame,
            },
        );
    }
    let mut bodies: Vec<_> = bodies
        .into_values()
        .filter(|b| !used.contains(&b.id))
        .collect();
    if bodies.len() > 32 {
        return Err("Maximum 32 active solids".into());
    }
    let solver = if let Some(Kind::Assembly {
        grounded,
        constraints,
    }) = nodes.last().map(|n| &n.feature)
    {
        if nodes.iter().any(|n| !matches!(n.pose.mate, Mate::Free)) {
            return Err("Clear parent mates before using simultaneous constraints".into());
        }
        Some(solver::solve(&mut bodies, grounded, constraints)?)
    } else {
        None
    };
    let mut clashes = vec![];
    for (i, a) in bodies.iter().enumerate() {
        for b in &bodies[..i] {
            if overlap(a.bounds, b.bounds) {
                let v = match (&a.shape, &b.shape) {
                    (Some(x), Some(y)) if x.compatible(y) => match x.boolean(y, Mode::Intersect) {
                        Ok(s) => s.volume(),
                        Err(e) if e == "Boolean has no solid volume" => 0.,
                        Err(e) => return Err(e),
                    },
                    _ => volume(&boolean(&a.mesh, &b.mesh, Mode::Intersect)?),
                };
                if v > 1e-5 {
                    clashes.push((b.id, a.id, v))
                }
            }
        }
    }
    Ok(Scene {
        geometry_step,
        bindings,
        paths,
        surfaces,
        solver,
        profiles,
        bodies,
        clashes,
    })
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Action {
    // Graph-only proposals cannot replace the generated solids.
    Solve {
        id: Id,
        grounded: Vec<Id>,
        constraints: Vec<solver::Constraint>,
    },
    Move {
        #[serde(default)]
        incremental: bool,
        #[serde(default)]
        rigid: bool,
        id: Id,
        x: f64,
        y: f64,
    },
    Finish {
        id: Id,
        recipe: finish::Recipe,
    },
    #[serde(rename = "clear_finish")]
    ClearFinish {
        id: Id,
    },
    Add {
        node: Node,
    },
    Replace {
        node: Node,
    },
    Delete {
        id: Id,
    },
    Set {
        id: Id,
        field: String,
        value: f64,
    },
    #[serde(rename = "insert_knot")]
    InsertKnot {
        id: Id,
        axis: spline::Direction,
        value: f64,
    },
    Load {
        nodes: Vec<Node>,
    },
    Trim {
        id: Id,
        loop_id: Id,
        points: Vec<[f64; 2]>,
        #[serde(default)]
        handles: Vec<Option<P>>,
    },
    #[serde(rename = "remove_trim")]
    RemoveTrim {
        id: Id,
        loop_id: Id,
    },
    Undo,
    Redo,
}
const RELOAD_BYTES: usize = 512_000;

fn size_error() -> String {
    format!(
        "Design exceeds the {RELOAD_BYTES}-byte reload limit. Simplify meshes or split the design."
    )
}

// Count the complete command a fresh Design must accept, including defaults and
// resolved edge references. Serialize borrowed nodes without cloning the tree.
fn check_reload(nodes: &[Node]) -> R<()> {
    #[derive(Serialize)]
    struct Load<'a> {
        op: &'static str,
        nodes: &'a [Node],
    }
    let command = serde_json::to_vec(&Load { op: "load", nodes }).map_err(|e| e.to_string())?;
    if command.len() > RELOAD_BYTES {
        return Err(size_error());
    }
    Ok(())
}

fn limits(v: &Value) -> R<()> {
    match v {
        Value::Number(n) if n.as_f64().is_none_or(|x| x.abs() > 1e6) => {
            Err("Parameter outside ±1,000,000".into())
        }
        Value::Object(o) => o.values().try_for_each(limits),
        Value::Array(a) => a.iter().try_for_each(limits),
        _ => Ok(()),
    }
}
/// Revision-checked document with bounded undo history. Invalid transactions are atomic.
#[derive(Default)]
pub struct Design {
    drag: drag::Snapshot,
    nodes: Vec<Node>,
    revision: u32,
    undo: Vec<Vec<Node>>,
    redo: Vec<Vec<Node>>,
}
impl Design {
    /// Execute a JSON command without committing when preview is set.
    /// A move preview can return a translation relative to the committed
    /// revision instead of a full scene. Move commits opting into `incremental`
    /// may return `patch` with clashes and a replacement body. Passing
    /// `rigid: true` as well allows a rigid update instead of a body.
    /// Apply rigid.delta to the base mesh (provided once if
    /// the loaded pose was offset), never to previously translated points.
    pub fn edit(&mut self, revision: u32, request: &str, preview: bool) -> R<String> {
        if revision != self.revision {
            return Err("Stale edit. Review the current design.".into());
        }
        // JSON.stringify can expand short exponents (1e-6 becomes 0.000001).
        // Allow bounded spelling differences only for loads. The normalized
        // command still has to fit the same budget as every accepted edit.
        if request.len() > 2 * RELOAD_BYTES {
            return Err(size_error());
        }
        let raw: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
        if request.len() > RELOAD_BYTES && raw["op"] != "load" {
            return Err(size_error());
        }
        limits(&raw)?;
        let action: Action = serde_json::from_value(raw).map_err(|e| e.to_string())?;
        if let (true, Action::Move { id, x, y, .. }) = (preview, &action) {
            if let Some(translation) = self.drag.preview(&self.nodes, *id, *x, *y) {
                return Ok(json!({ "revision": revision, "translation": translation }).to_string());
            }
        }
        let mut next = self.nodes.clone();
        let find = |id| {
            self.nodes
                .iter()
                .position(|n| n.id == id)
                .ok_or("Unknown feature")
        };
        let undo = matches!(action, Action::Undo);
        let redo = matches!(action, Action::Redo);
        match action {
            Action::Solve {
                id,
                grounded,
                constraints,
            } => {
                let feature = Kind::Assembly {
                    grounded,
                    constraints,
                };
                if let Some(last) = next
                    .last_mut()
                    .filter(|n| matches!(n.feature, Kind::Assembly { .. }))
                {
                    if last.id != id {
                        return Err("Assembly ID mismatch".into());
                    }
                    last.feature = feature;
                } else {
                    next.push(Node {
                        id,
                        feature,
                        pose: Pose::default(),
                        name: String::new(),
                        material: String::new(),
                        finish: None,
                        step_assembly: None,
                    });
                }
            }
            Action::Finish { id, recipe } => next[find(id)?].finish = Some(recipe),
            Action::ClearFinish { id } => next[find(id)?].finish = None,
            Action::Add { node } => {
                let end = next.len();
                let insert =
                    if matches!(next.last().map(|n| &n.feature), Some(Kind::Assembly { .. })) {
                        end - 1
                    } else {
                        end
                    };
                next.insert(insert, node)
            }
            Action::Move {
                id,
                x,
                y,
                incremental,
                rigid,
            } => {
                let pose = &mut next[find(id)?].pose;
                pose.x = x;
                pose.y = y;
                if incremental && !preview {
                    // rebuild can mutate cached bounds and consume a rigid mesh.
                    check_reload(&next)?;
                    if let Some(patch) = self.drag.rebuild(&next, id, rigid)? {
                        self.record(next, false, false);
                        return Ok(json!({"nodes": self.nodes, "revision": self.revision,
                            "undo": true, "redo": false, "patch": patch})
                        .to_string());
                    }
                }
            }
            Action::Replace { node } => {
                let i = find(node.id)?;
                next[i] = node
            }
            Action::Delete { id } => {
                next.remove(find(id)?);
            }
            Action::Load { nodes } => next = nodes,
            Action::Trim {
                id,
                loop_id,
                points,
                handles,
            } => {
                let Kind::Surface { surface } = &mut next[find(id)?].feature else {
                    return Err("Select an editable surface".into());
                };
                surface.trim(loop_id, Some(points), handles)?;
            }
            Action::RemoveTrim { id, loop_id } => {
                let Kind::Surface { surface } = &mut next[find(id)?].feature else {
                    return Err("Select an editable surface".into());
                };
                surface.trim(loop_id, None, vec![])?;
            }
            Action::InsertKnot { id, axis, value } => match &mut next[find(id)?].feature {
                Kind::Nurbs { patch } => patch.insert_knot(axis, value)?,
                Kind::Curve { curve } if matches!(axis, spline::Direction::U) => {
                    curve.insert(value)?
                }
                _ => return Err("Select a NURBS patch or a curve U parameter".into()),
            },
            Action::Set { id, field, value } => {
                let i = find(id)?;
                let mut node = json!(next[i]);
                let target = node.pointer_mut(&field).ok_or("Unknown dimension")?;
                if !target.is_f64() {
                    return Err("Only driving dimensions can be set".into());
                }
                *target = json!(value);
                next[i] = serde_json::from_value(node).map_err(|e| e.to_string())?;
            }
            Action::Undo => next = self.undo.last().ok_or("Nothing to undo")?.clone(),
            Action::Redo => next = self.redo.last().ok_or("Nothing to redo")?.clone(),
        }
        // Avoid building an oversized import. A fillet can still acquire new
        // references during the build, so check its final representation too.
        check_reload(&next)?;
        finish::validate(&next)?;
        let mut drag = (!preview).then(drag::Snapshot::default);
        let mut scene = build_scene(&next, drag.as_mut())?;
        finish::check_owners(&next, &scene)?;
        for node in &mut next {
            if let Kind::Fillet {
                corner,
                edge_ref,
                network_radii,
                radius,
                end_radius,
                ..
            } = &mut node.feature
            {
                if let Some(binding) = scene.bindings.remove(&node.id) {
                    *corner = binding.index;
                    *edge_ref = Some(binding.key);
                    if let Some(law) = binding.reordered {
                        *network_radii = Some(law);
                    }
                    if binding.reverse {
                        if let Some(end) = end_radius {
                            std::mem::swap(radius, end);
                        }
                    }
                }
            }
        }
        // Capture the collision bounds before display remeshing. Install
        // them only if all remaining checks succeed.
        if let Some(snapshot) = &mut drag {
            snapshot.capture(&scene);
        }
        // Remesh only after all placements, dependent features, and solver
        // constraints used the canonical geometry. STEP rebuilds independently.
        let mut shown: usize = scene.surfaces.iter().map(|s| s.mesh.len()).sum();
        for b in &mut scene.bodies {
            if let Some(s) = &b.spatial {
                if let Some(Kind::Boolean {
                    preview_steps: Some(n),
                    ..
                }) = next.iter().find(|v| v.id == b.id).map(|v| &v.feature)
                {
                    b.mesh = s.mesh(*n)?;
                }
            }
            if let Some(
                pair @ (
                    spline::Skin::Trimmed(_)
                    | spline::Skin::Flow(_)
                    | spline::Skin::Window(_)
                    | spline::Skin::Arrangement(_),
                    _,
                ),
            ) = &b.patch
            {
                if let Some(Kind::Boolean {
                    preview_steps: Some(n),
                    ..
                }) = next.iter().find(|v| v.id == b.id).map(|v| &v.feature)
                {
                    b.mesh = spline::intersection::mesh(pair, 16 + *n / 2)?;
                }
            }
            shown += b.mesh.len();
            if b.mesh.len() > 20_000 || shown > 100_000 {
                return Err("Reduce Boolean preview steps".into());
            }
        }
        if next
            .iter()
            .any(|n| matches!(n.feature, Kind::Fillet { .. }))
        {
            check_reload(&next)?;
        }
        if let Some(snapshot) = drag {
            self.drag = snapshot;
            self.record(next.clone(), undo, redo);
        }
        Ok(json!({"nodes":next,"revision":self.revision,"undo":!self.undo.is_empty(),"redo":!self.redo.is_empty(),"scene":scene}).to_string())
    }
    fn record(&mut self, next: Vec<Node>, undo: bool, redo: bool) {
        let old = std::mem::replace(&mut self.nodes, next);
        if undo {
            self.undo.pop();
            self.redo.push(old)
        } else {
            if redo {
                self.redo.pop();
            } else {
                self.redo.clear()
            }
            self.undo.push(old);
            if self.undo.len() > 64 {
                self.undo.remove(0);
            }
        }
        self.revision += 1;
    }
    /// Export an assembly of solids or a shell-based surface model.
    pub fn step(&self) -> R<String> {
        let scene = build(&self.nodes)?;
        if let Some(file) = scene.geometry_step {
            return Ok(file);
        }
        if !scene.paths.is_empty() {
            if !scene.surfaces.is_empty() || !scene.bodies.is_empty() {
                return Err("Export spatial curves separately".into());
            }
            return spline::path::write(&self.nodes);
        }
        if !scene.surfaces.is_empty() {
            if !scene.bodies.is_empty() {
                return Err("Export sheets and solids separately".into());
            }
            return spline::sheet::write(&self.nodes);
        }
        if let Some(tree) = self.nodes.first().and_then(|n| n.step_assembly.as_ref()) {
            if let Some(file) = tree.write(&self.nodes)? {
                return Ok(file);
            }
        }
        crate::guided::cad::step::mixed(
            &scene
                .bodies
                .iter()
                .map(|b| {
                    (
                        b.id,
                        &b.mesh,
                        b.shape.as_ref(),
                        b.patch.as_ref(),
                        b.spatial.as_ref(),
                    )
                })
                .collect::<Vec<_>>(),
        )
    }
}
#[cfg(test)]
mod tests;
