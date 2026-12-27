//! Lower editable migration features to Workbench operations.
use super::*;

/// The meridian is a rectangle in radius and elevation.
pub(super) fn sector(p: &Face, degrees: f64) -> R<kernel::Solid> {
    use kernel::Edge;
    let ring = kernel::ring(p, 0.)?.ok_or("Expected rectangular meridian")?;
    if degrees == 360. {
        return Ok(ring);
    }
    if !(0.01..360.).contains(&degrees) {
        return Err("Invalid revolution span".into());
    }
    let [a, b] = bounds(&vec![p.clone()]);
    let at = |r: f64, d: f64| {
        let (s, c) = d.to_radians().sin_cos();
        [r * c, r * s, 0.]
    };
    let mut w = vec![];
    let n = (degrees / 90.).ceil() as usize;
    let angle = |i| degrees * i as f64 / n as f64;
    for i in 0..n {
        w.push(Edge::arc(
            at(b[0], angle(i)),
            at(b[0], angle(i + 1)),
            [0.; 3],
            true,
        ))
    }
    w.push(Edge::line(at(b[0], degrees), at(a[0], degrees)));
    if a[0] > 0. {
        for i in (0..n).rev() {
            w.push(Edge::arc(
                at(a[0], angle(i + 1)),
                at(a[0], angle(i)),
                [0.; 3],
                false,
            ))
        }
    }
    w.push(Edge::line(at(a[0], 0.), at(b[0], 0.)));
    kernel::Solid::new(vec![kernel::Layer {
        lo: a[1],
        hi: b[1],
        loops: vec![w],
    }])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Feature {
    id: Id,
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    CreateSketch {
        plane: Plane,
        origin: P,
        profile: Kind,
        hole_radius: Option<f64>,
    },
    Extrude {
        sketch_id: Id,
        distance: f64,
    },
    Revolve {
        sketch_id: Id,
        angle: f64,
    },
    Sweep {
        sketch_id: Id,
        displacement: P,
    },
    Loft {
        profile_ids: [Id; 2],
    },
    BooleanIntersection {
        left: Id,
        right: Id,
    },
    FilletEdges {
        shape_id: Id,
        edge: Corner,
        radius: f64,
    },
    ChamferEdges {
        shape_id: Id,
        edge: Corner,
        distance: f64,
    },
    LinearPattern {
        shape_id: Id,
        direction: P,
        spacing: f64,
        count: usize,
    },
    CircularPattern {
        shape_id: Id,
        axis_origin: P,
        axis_direction: P,
        count: usize,
        angle: f64,
    },
    Mirror {
        shape_id: Id,
        plane_origin: P,
        plane_normal: P,
    },
    FixedMate {
        shape_id: Id,
        parent: Id,
        offset: P,
    },
}

#[derive(Deserialize, PartialEq, Clone, Copy)]
enum Plane {
    XY,
    XZ,
    YZ,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Corner {
    MinMin,
    MaxMin,
    MaxMax,
    MinMax,
}

fn pose([x, y, z]: P, plane: Plane) -> Pose {
    let mut p = Pose {
        x,
        y,
        z,
        ..Pose::default()
    };
    if plane != Plane::XY {
        p.roll = 90.;
    }
    if plane == Plane::YZ {
        p.yaw = 90.;
    }
    p
}
fn node(id: Id, feature: Kind, pose: Pose) -> Node {
    Node {
        id,
        feature,
        pose,
        step_assembly: None,
        finish: None,
        name: String::new(),
        material: String::new(),
    }
}

struct Sketch {
    plane: Plane,
    origin: P,
    profile: Kind,
    hole: Option<f64>,
}
impl Sketch {
    fn plain(&self) -> R<()> {
        if self.hole.is_some() {
            return Err("Hole requires an extrusion".into());
        }
        Ok(())
    }
    fn rectangle(&self) -> R<()> {
        if !matches!(self.profile, Kind::Rectangle { .. }) {
            return Err("Expected a rectangular sketch".into());
        }
        self.plain()
    }
}

// Reserve 1000..999999 for generated IDs. Changing a count cannot
// renumber the original features or the surviving occurrences.
fn lower(features: Vec<Feature>) -> R<Vec<Node>> {
    use Operation::*;
    let mut sketches = BTreeMap::<Id, Sketch>::new();
    let mut seeds = BTreeMap::<Id, Node>::new();
    let mut nodes = vec![];
    let mut ids = BTreeSet::new();
    for Feature { id, operation } in features {
        if !(1..1000).contains(&id) || !ids.insert(id) {
            return Err("Use unique IDs 1..999".into());
        }
        let sketch = |key: &Id| sketches.get(key).ok_or("Expected earlier sketch");
        let seed = |key: &Id| seeds.get(key).ok_or("Expected a simple extrusion seed");
        let aux = id * 1000;
        let free = Pose::default();
        let item = match operation {
            CreateSketch {
                plane,
                origin,
                profile,
                hole_radius,
            } => {
                if !matches!(
                    profile,
                    Kind::Rectangle { .. } | Kind::Circle { .. } | Kind::Path { .. }
                ) {
                    return Err("Expected sketch profile".into());
                }
                profiles::sketch(&profile)?;
                if let Some(r) = hole_radius {
                    positive(r)?;
                    let Kind::Rectangle {
                        x,
                        y,
                        width,
                        height,
                    } = profile
                    else {
                        return Err("Hole needs rectangular stock".into());
                    };
                    if 2. * r >= width.min(height) {
                        return Err("Hole touches or crosses the profile".into());
                    }
                    nodes.push(node(aux, Kind::Circle { x, y, radius: r }, free));
                }
                sketches.insert(
                    id,
                    Sketch {
                        plane,
                        origin,
                        profile: profile.clone(),
                        hole: hole_radius,
                    },
                );
                node(id, profile, free)
            }
            Extrude {
                sketch_id: profile,
                distance,
            } => {
                let s = sketch(&profile)?;
                let height = distance.abs();
                positive(height)?;
                let mut p = pose(s.origin, s.plane);
                let [x, y, z] = add(s.origin, rotate([0., 0., distance.min(0.)], p));
                p = Pose { x, y, z, ..p };
                let stock = Kind::Extrude { profile, height };
                if s.hole.is_some() {
                    nodes.push(node(aux, stock, p));
                    nodes.push(node(
                        aux + 1,
                        Kind::Extrude {
                            profile: profile * 1000,
                            height,
                        },
                        p,
                    ));
                    node(
                        id,
                        Kind::Boolean {
                            left: aux,
                            right: aux + 1,
                            mode: Mode::Cut,
                            exact: true,
                            preview_steps: None,
                        },
                        free,
                    )
                } else {
                    let n = node(id, stock, p);
                    seeds.insert(id, n.clone());
                    n
                }
            }
            Revolve {
                sketch_id: profile,
                angle,
            } => {
                let s = sketch(&profile)?;
                s.rectangle()?;
                if s.plane != Plane::XZ {
                    return Err("Use a radial XZ sketch about local Z".into());
                }
                node(
                    id,
                    Kind::Sector {
                        profile,
                        degrees: angle,
                    },
                    pose(s.origin, Plane::XY),
                )
            }
            Sweep {
                sketch_id: profile,
                displacement: [dx, dy, height],
            } => {
                let s = sketch(&profile)?;
                s.rectangle()?;
                positive(height)?;
                node(
                    id,
                    Kind::Sweep {
                        profile,
                        dx,
                        dy,
                        height,
                        bend: 0.,
                    },
                    pose(s.origin, s.plane),
                )
            }
            Loft {
                profile_ids: [profile, top],
            } => {
                let (a, b) = (sketch(&profile)?, sketch(&top)?);
                a.rectangle()?;
                b.rectangle()?;
                let [x, y, height] = sub(b.origin, a.origin);
                if a.plane != Plane::XY
                    || b.plane != Plane::XY
                    || x != 0.
                    || y != 0.
                    || height <= 0.
                {
                    return Err("Expected ordered XY stations with a common origin in XY".into());
                }
                node(
                    id,
                    Kind::Loft {
                        profile,
                        top,
                        height,
                    },
                    pose(a.origin, a.plane),
                )
            }
            BooleanIntersection { left, right } => node(
                id,
                Kind::Boolean {
                    left,
                    right,
                    mode: Mode::Intersect,
                    exact: true,
                    preview_steps: None,
                },
                free,
            ),
            FilletEdges {
                shape_id: body,
                edge,
                radius,
            }
            | ChamferEdges {
                shape_id: body,
                edge,
                distance: radius,
            } => {
                let Kind::Extrude { profile, .. } = seed(&body)?.feature else {
                    unreachable!()
                };
                sketch(&profile)?.rectangle()?;
                let corner = edge as usize + 1;
                let kind = if matches!(operation, FilletEdges { .. }) {
                    Kind::Fillet {
                        body,
                        corner,
                        radius,
                        network_radii: None,
                        axial_radii: None,
                        lower_rim_radius: None,
                        edge_ref: None,
                        end_radius: None,
                    }
                } else {
                    Kind::Chamfer {
                        body,
                        corner,
                        distance: radius,
                    }
                };
                node(id, kind, free)
            }
            LinearPattern {
                shape_id, count, ..
            }
            | CircularPattern {
                shape_id, count, ..
            } => {
                let base = seed(&shape_id)?;
                if !(2..=32).contains(&count) {
                    return Err("Use 2..32 occurrences including the seed".into());
                }
                for i in 1..count {
                    let mut p = base.pose;
                    let origin = [p.x, p.y, p.z];
                    let [x, y, z] = match operation {
                        LinearPattern {
                            direction, spacing, ..
                        } => {
                            positive(norm(direction))?;
                            positive(spacing)?;
                            add(origin, mul(unit(direction), spacing * i as f64))
                        }
                        CircularPattern {
                            axis_origin,
                            axis_direction: [0., 0., z],
                            angle,
                            ..
                        } if z != 0. && angle > 0. && angle <= 360. => {
                            let intervals = if angle == 360. { count } else { count - 1 };
                            p.yaw += z.signum() * angle * i as f64 / intervals as f64;
                            add(
                                axis_origin,
                                rotate(
                                    sub(origin, axis_origin),
                                    Pose {
                                        yaw: p.yaw - base.pose.yaw,
                                        ..free
                                    },
                                ),
                            )
                        }
                        _ => return Err("Use a Z axis and span in (0,360]".into()),
                    };
                    nodes.push(node(
                        aux + i as Id,
                        base.feature.clone(),
                        Pose { x, y, z, ..p },
                    ));
                }
                continue;
            }
            Mirror {
                shape_id,
                plane_origin,
                plane_normal,
            } => {
                let base = seed(&shape_id)?;
                let Kind::Extrude { profile, height } = base.feature else {
                    unreachable!()
                };
                let s = sketch(&profile)?;
                if s.plane != Plane::XY || plane_normal[2] != 0. {
                    return Err("Mirror XY stock across a vertical plane".into());
                }
                positive(norm(plane_normal))?;
                let n = unit(plane_normal);
                let mut pts = profiles::sketch(&s.profile)?;
                if !kernel::contour(&s.profile, &pts)
                    .iter()
                    .all(|e| e.center.is_none())
                {
                    return Err("Mirror needs a polygon".into());
                }
                for p in &mut pts {
                    let d = dot(sub(add(*p, s.origin), plane_origin), n);
                    *p = sub(*p, mul(n, 2. * d));
                }
                pts.reverse();
                let segments = pts
                    .windows(2)
                    .map(|pair| {
                        let v = sub(pair[1], pair[0]);
                        Segment {
                            length: norm(v),
                            angle: v[1].atan2(v[0]).to_degrees(),
                            sweep: 0.,
                        }
                    })
                    .collect();
                nodes.push(node(
                    aux,
                    Kind::Path {
                        x: pts[0][0],
                        y: pts[0][1],
                        segments,
                        closing: 0.,
                    },
                    free,
                ));
                node(
                    id,
                    Kind::Extrude {
                        profile: aux,
                        height,
                    },
                    base.pose,
                )
            }
            FixedMate {
                shape_id,
                parent,
                offset: [x, y, z],
            } => {
                let base = seed(&shape_id)?;
                node(
                    id,
                    base.feature.clone(),
                    Pose {
                        x,
                        y,
                        z,
                        mate: Mate::Fixed,
                        parent,
                        ..free
                    },
                )
            }
        };
        nodes.push(item);
    }
    Ok(nodes)
}

/// Regenerate a whole source revision. The Workbench commits only a valid rebuild.
pub fn apply(design: &mut Design, revision: u32, input: &str) -> R<String> {
    if input.len() > 512_000 {
        return Err("Feature input too large".into());
    }
    let raw: Value = serde_json::from_str(input).map_err(|e| e.to_string())?;
    limits(&raw)?;
    let features: Vec<Feature> = serde_json::from_value(raw).map_err(|e| e.to_string())?;
    if features.is_empty() {
        return Err("Empty feature list".into());
    }
    let nodes = lower(features)?;
    design.edit(
        revision,
        &json!({"op":"load","nodes":nodes}).to_string(),
        false,
    )
}
