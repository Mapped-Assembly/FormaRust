//! Version-one mechanical sidecars. Solve rigid displacements from imported rest frames.
pub(in crate::workbench) mod machine;
use super::*;
type Map<T> = BTreeMap<String, T>;

/// Preserve every binding. Default map decoding silently overwrites duplicate keys.
fn distinct<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Map<T>, D::Error> {
    struct Keys<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Keys<T> {
        type Value = Map<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("unique assembly bindings")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut entries: A,
        ) -> Result<Map<T>, A::Error> {
            let mut values = Map::new();
            while let Some((key, value)) = entries.next_entry()? {
                if values.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("Duplicate binding key"));
                }
            }
            Ok(values)
        }
    }
    d.deserialize_map(Keys(std::marker::PhantomData))
}
fn bindings_map<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Map<[String; 2]>>, D::Error> {
    distinct(d).map(Some)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    mechanical: Identity,
    grounded: Vec<String>,
    #[serde(default)]
    mates: Vec<MateSpec>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    format: String,
    assembly_snapshot: Snapshot,
    kinematic_joints: Vec<Joint>,
    #[serde(default)]
    #[serde(deserialize_with = "bindings_map")]
    joint_components: Option<Map<[String; 2]>>,
    #[serde(deserialize_with = "distinct")]
    axis_joints: Map<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u32,
    assembly: Tree,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tree {
    id: String,
    name: String,
    root_ids: Vec<String>,
    #[serde(deserialize_with = "distinct")]
    components: Map<Component>,
    #[serde(default)]
    metadata: Map<Value>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Component {
    id: String,
    name: String,
    #[serde(default)]
    child_ids: Vec<String>,
    #[serde(default)]
    geometry_refs: Vec<String>,
    #[serde(default)]
    feature_refs: Vec<String>,
    #[serde(default)]
    transform: Transform,
    #[serde(default)]
    metadata: Map<Value>,
}
#[derive(Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Transform {
    translation_mm: P,
    rotation_quaternion_xyzw: [f64; 4],
}
impl Default for Transform {
    fn default() -> Self {
        Self {
            translation_mm: [0.; 3],
            rotation_quaternion_xyzw: [0., 0., 0., 1.],
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Joint {
    id: String,
    r#type: String,
    parent_shape_id: String,
    child_shape_id: String,
    axis: P,
    origin_mm: P,
    lower_limit: f64,
    upper_limit: f64,
    unit: String,
    label: Option<String>,
    #[serde(default)]
    metadata: Map<Value>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MateSpec {
    id: String,
    r#type: String,
    entity_a: String,
    entity_b: String,
    value: Option<f64>,
    #[serde(default)]
    p: P,
    #[serde(default)]
    q: P,
    #[serde(default = "z")]
    u: P,
    #[serde(default = "z")]
    v: P,
    status: Option<String>,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Import,
    ListAssemblyMates,
    ListKinematicJoints,
    CreateAssemblyMate {
        mate: MateSpec,
    },
    DeleteAssemblyMate {
        id: String,
    },
    CreateKinematicJoint {
        joint: Joint,
        axis_id: Option<String>,
    },
    DeleteKinematicJoint {
        id: String,
    },
    EvaluateKinematicJoint {
        id: String,
        value: f64,
    },
    EvaluateKinematicAssembly {
        #[serde(deserialize_with = "distinct")]
        positions: Map<f64>,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    document: Document,
    command: Command,
}

fn valid(v: P) -> bool {
    v.iter().all(|x| x.abs() <= 1e6)
}
fn unique(ids: &[String]) -> bool {
    let mut seen = BTreeSet::new();
    ids.iter().all(|k| !k.is_empty() && seen.insert(k))
}
impl Transform {
    fn place(&self, parent: Frame) -> R<Frame> {
        let q = self.rotation_quaternion_xyzw;
        let length = q.iter().map(|x| x * x).sum::<f64>().sqrt();
        if (length - 1.).abs() > 1e-6 || !valid(self.translation_mm) {
            return Err("Invalid rigid transform".into());
        }
        let [x, y, z, w] = q.map(|x| x / length);
        let v = [x, y, z];
        let r = BASIS.map(|e| {
            let t = mul(cross(v, e), 2.);
            map(parent.r, add(e, add(mul(t, w), cross(v, t))))
        });
        Ok(Frame {
            r,
            p: add(parent.p, map(parent.r, self.translation_mm)),
        })
    }
}
struct Index {
    order: Vec<String>,
    parent: Map<String>,
    owners: Map<String>,
    ids: Map<Id>,
    rest: Map<Frame>,
}
impl Tree {
    fn index(&self) -> R<Index> {
        if self.id.is_empty()
            || self.name.is_empty()
            || !unique(&self.root_ids)
            || self.root_ids.is_empty()
            || self.components.len() > 32
        {
            return Err("Invalid assembly roots or size".into());
        }
        let mut index = Index {
            order: vec![],
            parent: Map::new(),
            owners: Map::new(),
            ids: Map::new(),
            rest: Map::new(),
        };
        let mut stack: Vec<_> = self
            .root_ids
            .iter()
            .rev()
            .map(|k| (k, None::<&String>))
            .collect();
        while let Some((id, parent)) = stack.pop() {
            let part = self.components.get(id).ok_or("Missing component")?;
            if id != &part.id
                || part.name.is_empty()
                || index.ids.contains_key(id)
                || !unique(&part.geometry_refs)
                || !unique(&part.child_ids)
                || !unique(&part.feature_refs)
            {
                return Err("Invalid or repeated component".into());
            }
            let base = if let Some(p) = parent {
                index.parent.insert(id.clone(), p.clone());
                index.rest[p]
            } else {
                Frame {
                    p: [0.; 3],
                    r: BASIS,
                }
            };
            index.rest.insert(id.clone(), part.transform.place(base)?);
            index.order.push(id.clone());
            index.ids.insert(id.clone(), index.order.len() as Id);
            for shape in &part.geometry_refs {
                if index.owners.insert(shape.clone(), id.clone()).is_some() {
                    return Err("Duplicate geometry occurrence".into());
                }
            }
            stack.extend(part.child_ids.iter().rev().map(|child| (child, Some(id))));
        }
        if index.order.len() != self.components.len() {
            return Err("Disconnected assembly or cycle".into());
        }
        Ok(index)
    }
}

fn relation(source: &str, kind: Relation, a: Id, b: Id) -> Constraint {
    Constraint {
        source: Some(source.into()),
        kind,
        a,
        b,
        p: [0.; 3],
        q: [0.; 3],
        u: z(),
        v: z(),
        ref_a: Reference::Center,
        ref_b: Reference::Center,
        value: 0.,
        limits: None,
        drive: None,
    }
}
impl Identity {
    fn bindings(&self, i: &Index) -> R<Map<[String; 2]>> {
        let mut links = Map::new();
        let mut children = BTreeSet::new();
        let mut movable = BTreeSet::new();
        for joint in &self.kinematic_joints {
            let a = i
                .owners
                .get(&joint.parent_shape_id)
                .ok_or("Unknown parent occurrence")?;
            let b = i
                .owners
                .get(&joint.child_shape_id)
                .ok_or("Unknown child occurrence")?;
            if i.parent.get(b) != Some(a)
                || !children.insert(b)
                || joint.id.is_empty()
                || links
                    .insert(joint.id.clone(), [a.clone(), b.clone()])
                    .is_some()
            {
                return Err("Invalid joint binding".into());
            }
            let lo = joint.lower_limit;
            let hi = joint.upper_limit;
            if lo > hi || !valid(joint.origin_mm) || !valid(joint.axis) {
                return Err("Invalid limits or joint frame".into());
            }
            match (joint.r#type.as_str(), joint.unit.as_str()) {
                ("fixed", "none") if lo == 0. && hi == 0. => continue,
                ("revolute", "radian")
                    if lo >= -std::f64::consts::PI && hi <= std::f64::consts::PI => {}
                ("prismatic", "mm") if lo >= -1e6 && hi <= 1e6 => (),
                _ => return Err("Invalid joint type, units or range".into()),
            }
            if norm(joint.axis) <= 1e-12 {
                return Err("Zero joint axis".into());
            }
            movable.insert(&joint.id);
        }
        for (key, id) in &self.axis_joints {
            if key.is_empty() || !movable.remove(id) {
                return Err("Invalid or duplicate drive binding".into());
            }
        }
        if self
            .axis_joints
            .iter()
            .any(|(axis, id)| links.contains_key(axis) && axis != id)
        {
            return Err("Ambiguous axis ID".into());
        }
        Ok(links)
    }
}

impl Document {
    fn solve(&self, i: &Index, positions: &Map<f64>) -> R<Value> {
        let m = &self.mechanical;
        let links = m.bindings(i)?;
        if self.grounded.is_empty()
            || !unique(&self.grounded)
            || self.grounded.iter().any(|k| !i.ids.contains_key(k))
            || self.mates.len() + i.parent.len() > 96
        {
            return Err("Invalid grounding or too many constraints".into());
        }
        let ids: Vec<_> = i
            .order
            .iter()
            .filter(|k| !self.grounded.contains(k))
            .map(|k| i.ids[k])
            .collect();
        if ids.len() > 16 {
            return Err("Maximum 16 moving parts".into());
        }
        let mut commands = Map::new();
        for (key, &v) in positions {
            let id = m.axis_joints.get(key).unwrap_or(key);
            if !links.contains_key(id) || commands.insert(id.clone(), v).is_some() {
                return Err("Unknown or duplicate command".into());
            }
        }
        let by_child: Map<_> = m
            .kinematic_joints
            .iter()
            .map(|j| (links[&j.id][1].clone(), j))
            .collect();
        let mut seed = BTreeMap::new();
        let mut constraints = vec![];
        let mut joint_rows = vec![];
        // Unknown rotations are displacements from world rest axes. This keeps
        // a rotated child's neutral transform independent of the solver tangent.
        for key in &i.order {
            let b = i.ids[key];
            let mut initial = Frame {
                p: i.rest[key].p,
                r: BASIS,
            };
            if let Some(parent) = i.parent.get(key) {
                let a = i.ids[parent];
                let rest = i.rest[parent];
                let prev: Frame = seed[&a];
                let offset = sub(initial.p, rest.p);
                let mut c = relation(&format!("mount.{b}"), Relation::Fixed, a, b);
                c.p = offset;
                initial.p = add(prev.p, map(prev.r, offset));
                initial.r = prev.r;
                if let Some(j) = by_child.get(key) {
                    c.source = Some(j.id.clone());
                    let drive = commands.get(&j.id).copied();
                    let (lo, hi) = (j.lower_limit, j.upper_limit);
                    if drive.is_some_and(|x| x < lo || x > hi || j.r#type == "fixed") {
                        return Err("Joint command outside limits or fixed".into());
                    }
                    if j.r#type != "fixed" {
                        let angular = j.r#type == "revolute";
                        let convert = |x: f64| if angular { x.to_degrees() } else { x };
                        c.kind = if angular {
                            Relation::Revolute
                        } else {
                            Relation::Prismatic
                        };
                        c.limits = Some([convert(lo), convert(hi)]);
                        c.drive = drive.map(convert);
                        c.p = map(rest.r, j.origin_mm);
                        c.q = sub(c.p, offset);
                        c.u = map(rest.r, unit(j.axis));
                        c.v = c.u;
                        let axis = map(prev.r, c.u);
                        let x = drive.unwrap_or(0f64.clamp(lo, hi));
                        if angular {
                            let w = mul(axis, x);
                            initial.advance(&[0., 0., 0., w[0], w[1], w[2]]);
                            initial.p = sub(add(prev.p, map(prev.r, c.p)), map(initial.r, c.q));
                        } else {
                            initial.p = add(initial.p, mul(axis, x));
                        }
                        joint_rows.push((constraints.len(), j, angular));
                    }
                }
                if self.grounded.contains(key) {
                    return Err("Ground roots only".into());
                }
                constraints.push(c);
            }
            seed.insert(b, initial);
        }
        let mut names: BTreeSet<_> = links.keys().collect();
        for mate in &self.mates {
            if mate.id.is_empty() || !names.insert(&mate.id) {
                return Err("Duplicate or empty mate ID".into());
            }
            let a = i
                .owners
                .get(&mate.entity_a)
                .ok_or("Unknown mate endpoint")?;
            let b = i
                .owners
                .get(&mate.entity_b)
                .ok_or("Unknown mate endpoint")?;
            if a == b
                || ![mate.p, mate.q, mate.u, mate.v].into_iter().all(valid)
                || norm(mate.u) < EPS
                || norm(mate.v) < EPS
            {
                return Err("Invalid mate frame".into());
            }
            let value = mate.value.unwrap_or(0.);
            let kind = match mate.r#type.as_str() {
                "coincident" => Relation::Coincident,
                "concentric" => Relation::Concentric,
                "parallel" => Relation::Parallel,
                "perpendicular" => Relation::Perpendicular,
                "distance" if (0.0..=1e6).contains(&value) => Relation::Distance,
                "angle" if (0.0..=std::f64::consts::PI).contains(&value) => Relation::Angle,
                _ => return Err("Invalid mate type or value".into()),
            };
            if value != 0. && !matches!(kind, Relation::Angle | Relation::Distance) {
                return Err("Unexpected mate value".into());
            }
            let mut c = relation(&mate.id, kind, i.ids[a], i.ids[b]);
            c.value = if matches!(kind, Relation::Angle) {
                value.to_degrees()
            } else {
                value
            };
            c.p = map(i.rest[a].r, mate.p);
            c.q = map(i.rest[b].r, mate.q);
            c.u = map(i.rest[a].r, mate.u);
            c.v = map(i.rest[b].r, mate.v);
            constraints.push(c);
        }
        let fit = fit(&seed, &ids, &constraints)
            .map_err(|failure| isolate(&seed, &ids, &constraints, failure))?;
        let rank = mobility_basis(fit.columns, &fit.rows).len();
        let mut world = Map::new();
        for key in &i.order {
            let f = fit.frames[&i.ids[key]];
            if !valid(f.p) {
                return Err("World pose outside range".into());
            }
            world.insert(
                key.clone(),
                json!({"translation_mm":f.p,"axes":i.rest[key].r.map(|v|map(f.r,v))}),
            );
        }
        let mut values = Map::new();
        for (row, j, angular) in joint_rows {
            let x = constraints[row]
                .coordinate(&fit.frames)
                .ok_or("Missing joint coordinate")?;
            values.insert(j.id.clone(), if angular { x.to_radians() } else { x });
        }
        Ok(
            json!({"world":world,"joint_values":values,"dof":6*ids.len()-rank,"max_mm":fit.mm,"max_angular_error":fit.ang}),
        )
    }
}

/// Validate the original and candidate documents. Return a complete replacement only on success.
pub fn assembly_transaction(input: &str) -> R<Value> {
    let Request {
        mut document,
        command,
    } = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let m = &mut document.mechanical;
    if m.format != "opencad-identity" || m.assembly_snapshot.version != 1 {
        return Err("Unsupported mechanical snapshot".into());
    }
    let i = m.assembly_snapshot.assembly.index()?;
    let links = m.bindings(&i)?;
    if m.joint_components.as_ref().is_some_and(|v| *v != links) {
        return Err("Stale joint component map".into());
    }
    let mut positions = Map::new();
    document.solve(&i, &positions)?;
    let m = &mut document.mechanical;
    match command {
        Command::Import | Command::ListAssemblyMates | Command::ListKinematicJoints => (),
        Command::CreateAssemblyMate { mate } => document.mates.push(mate),
        Command::DeleteAssemblyMate { id } => {
            let idx = document
                .mates
                .iter()
                .position(|x| x.id == id)
                .ok_or("Unknown mate")?;
            document.mates.remove(idx);
        }
        Command::CreateKinematicJoint { joint, axis_id } => {
            if let Some(axis) = axis_id {
                if m.axis_joints.insert(axis, joint.id.clone()).is_some() {
                    return Err("Duplicate axis ID".into());
                }
            }
            m.kinematic_joints.push(joint);
        }
        Command::DeleteKinematicJoint { id } => {
            let child = &links.get(&id).ok_or("Unknown joint")?[1];
            if m.axis_joints.values().any(|x| x == &id)
                || links.values().any(|pair| &pair[0] == child)
            {
                return Err("Joint has a drive or dependent joint".into());
            }
            m.kinematic_joints.retain(|j| j.id != id);
        }
        Command::EvaluateKinematicJoint { id, value } => {
            if !links.contains_key(&id) {
                return Err("Unknown joint".into());
            }
            positions.insert(id, value);
        }
        Command::EvaluateKinematicAssembly { positions: p } => positions = p,
    }
    let links = m.bindings(&i)?;
    m.joint_components = Some(links);
    let solution = document.solve(&i, &positions)?;
    for mate in &mut document.mates {
        mate.status = Some("satisfied".into())
    }
    Ok(json!({"document":document,"solution":solution}))
}
