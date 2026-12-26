//! Expand product occurrences into independently placed imported stock.
//! The representation graph is shared. Only the final instances are copied.
use super::*;
use std::collections::BTreeSet;

const BAD: &str = "Invalid or unsupported STEP assembly relationship";
const TRANSFORM: &str = "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(";
const USAGE: &str = "NEXT_ASSEMBLY_USAGE_OCCURRENCE";

#[derive(Clone, Copy)]
struct Frame {
    origin: P,
    axes: [P; 3],
}
impl Frame {
    fn compose(self, local: Self) -> Self {
        Self {
            origin: add(self.origin, map(self.axes, local.origin)),
            axes: local.axes.map(|v| map(self.axes, v)),
        }
    }
    fn inverse(self) -> Self {
        let axes = BASIS.map(|e| self.axes.map(|v| dot(e, v)));
        Self {
            axes,
            origin: map(axes, mul(self.origin, -1.)),
        }
    }
    fn place(self, pose: Pose) -> Pose {
        // Stock decoding may have already chosen a local extrusion frame.
        let Self {
            origin: [x, y, z],
            axes: [u, v, w],
        } = self.compose(Self {
            origin: [pose.x, pose.y, pose.z],
            axes: BASIS.map(|p| rotate(p, pose)),
        });
        let h = u[0].hypot(u[1]);
        let (yaw, roll) = if h < 1e-10 {
            ((-v[0]).atan2(v[1]), 0.)
        } else {
            (u[1].atan2(u[0]), v[2].atan2(w[2]))
        };
        Pose {
            x,
            y,
            z,
            yaw: yaw.to_degrees(),
            pitch: (-u[2]).atan2(h).to_degrees(),
            roll: roll.to_degrees(),
            ..Pose::default()
        }
    }
}

#[derive(Default)]
struct Part {
    items: BTreeSet<Index>,
    solids: Vec<Index>,
    children: Vec<(Index, Frame)>,
}

impl Entity<'_> {
    fn single(&self) -> R<Index> {
        match self.refs.as_slice() {
            &[id] => Ok(id),
            _ => Err(BAD.into()),
        }
    }

    fn pair(&self) -> R<[Index; 2]> {
        self.refs.as_slice().try_into().map_err(|_| BAD.into())
    }
}

impl Model<'_> {
    pub(super) fn has_assembly(&self) -> bool {
        self.0.values().any(|e| {
            e.raw.contains(TRANSFORM)
                || e.raw.contains(USAGE)
                || e.kind == "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION"
        })
    }

    fn placement(&self, id: Index) -> R<Frame> {
        let axis = self.get(id, "AXIS2_PLACEMENT_3D")?;
        let &[point, z, x] = axis.refs.as_slice() else {
            return Err(BAD.into());
        };
        let z = self.point(z, "DIRECTION")?;
        let x = self.point(x, "DIRECTION")?;
        if norm(z) < EPS || norm(x) < EPS || norm(cross(unit(z), unit(x))) < EPS {
            return Err("Degenerate STEP assembly placement".into());
        }
        let z = unit(z);
        let y = unit(cross(z, x));
        Ok(Frame {
            origin: self.point(point, "CARTESIAN_POINT")?,
            axes: [cross(y, z), y, z],
        })
    }

    pub(super) fn assembly(&self) -> R<Vec<Node>> {
        let mut products = BTreeMap::new();
        let mut parts = BTreeMap::new();
        let mut solids = BTreeSet::new();
        for binding in self
            .0
            .values()
            .filter(|e| e.kind == "SHAPE_DEFINITION_REPRESENTATION")
        {
            let [shape, rep] = binding.pair()?;
            let product = self.get(shape, "PRODUCT_DEFINITION_SHAPE")?.single()?;
            self.get(product, "PRODUCT_DEFINITION")?;
            let entity = self.get(rep, "")?;
            if !matches!(
                entity.kind,
                "SHAPE_REPRESENTATION" | "ADVANCED_BREP_SHAPE_REPRESENTATION"
            ) || products.insert(product, rep).is_some()
                || parts.contains_key(&rep)
            {
                return Err(BAD.into());
            }
            let (&context, items) = entity.refs.split_last().ok_or(BAD)?;
            if !self
                .get(context, "")?
                .raw
                .contains("GLOBAL_UNIT_ASSIGNED_CONTEXT((")
            {
                return Err("Missing STEP assembly unit context".into());
            }
            let mut part = Part::default();
            for &item in items {
                if !part.items.insert(item) {
                    return Err(BAD.into());
                }
                match self.get(item, "")?.kind {
                    "AXIS2_PLACEMENT_3D" => (),
                    "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS" => {
                        part.solids.push(item);
                        solids.insert(item);
                    }
                    _ => return Err("Unsupported STEP assembly item".into()),
                }
            }
            parts.insert(rep, part);
        }
        let mut roots: BTreeSet<_> = parts.keys().copied().collect();
        let mut used = BTreeSet::new();
        for link in self
            .0
            .values()
            .filter(|e| e.kind == "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION")
        {
            let [relation, shape] = link.pair()?;
            let usage = self.get(shape, "PRODUCT_DEFINITION_SHAPE")?.single()?;
            let [parent, child] = self.get(usage, USAGE)?.pair()?;
            let rel = self.get(relation, "")?;
            let &[from, to, transform] = rel.refs.as_slice() else {
                return Err(BAD.into());
            };
            // Require the product hierarchy and geometry hierarchy to agree.
            if rel.raw != format!("(REPRESENTATION_RELATIONSHIP('','',#{from},#{to}){TRANSFORM}#{transform})SHAPE_REPRESENTATION_RELATIONSHIP())")
                || products.get(&parent) != Some(&to)
                || products.get(&child) != Some(&from)
                || !used.insert(usage)
                || !used.insert(relation)
            {
                return Err(BAD.into());
            }
            let [source, target] = self.get(transform, "ITEM_DEFINED_TRANSFORMATION")?.pair()?;
            used.insert(transform);
            if !parts[&from].items.contains(&source) || !parts[&to].items.contains(&target) {
                return Err(BAD.into());
            }
            let frame = self
                .placement(target)?
                .compose(self.placement(source)?.inverse());
            parts.get_mut(&to).ok_or(BAD)?.children.push((from, frame));
            roots.remove(&from);
        }
        for (&id, e) in &self.0 {
            if ((e.kind == "ITEM_DEFINED_TRANSFORMATION"
                || e.raw.contains(USAGE)
                || e.raw.contains("REPRESENTATION_RELATIONSHIP(")
                || e.raw.contains(TRANSFORM))
                && !used.contains(&id))
                || (matches!(e.kind, "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS")
                    && !solids.contains(&id))
                || (matches!(
                    e.kind,
                    "SHAPE_REPRESENTATION" | "ADVANCED_BREP_SHAPE_REPRESENTATION"
                ) && !parts.contains_key(&id))
            {
                return Err(BAD.into());
            }
        }
        if roots.len() != 1 || used.is_empty() {
            return Err(BAD.into());
        }
        self.expand(&parts, roots.pop_first().ok_or(BAD)?)
    }

    fn expand(&self, parts: &BTreeMap<Index, Part>, root: Index) -> R<Vec<Node>> {
        let mut stack = vec![(
            root,
            Frame {
                origin: [0.; 3],
                axes: BASIS,
            },
            Vec::new(),
        )];
        let mut visited = BTreeSet::new();
        let mut cache = BTreeMap::new();
        let mut nodes = Vec::new();
        let mut visits = 1;
        while let Some((rep, world, mut path)) = stack.pop() {
            if path.contains(&rep) {
                return Err("Cyclic STEP assembly".into());
            }
            path.push(rep);
            visited.insert(rep);
            let part = &parts[&rep];
            visits += part.children.len();
            if path.len() > 16 || visits > 1024 {
                return Err("STEP assembly expansion limit".into());
            }
            if part.solids.is_empty() && part.children.is_empty() {
                return Err("Empty STEP assembly part".into());
            }
            for &solid in &part.solids {
                if nodes.len() >= 32 {
                    return Err("Too many STEP solids".into());
                }
                let id = nodes.len() as Id + 1;
                if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(solid) {
                    slot.insert(self.solid(self.get(solid, "")?, id)?);
                }
                let mut node = cache[&solid].clone();
                node.id = id;
                node.name = format!("Imported {id} (#{solid})");
                node.pose = world.place(node.pose);
                nodes.push(node);
            }
            for &(child, local) in part.children.iter().rev() {
                stack.push((child, world.compose(local), path.clone()));
            }
        }
        if visited.len() != parts.len() {
            return Err("Disconnected STEP assembly".into());
        }
        Ok(nodes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FILE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/step179/nested-blocks.step"
    ));

    fn check(text: &str) -> Vec<Node> {
        let doc: serde_json::Value =
            serde_json::from_str(&Design::import_step(text).unwrap()).unwrap();
        let nodes: Vec<Node> = serde_json::from_value(doc["nodes"].clone()).unwrap();
        let scene = build(&nodes).unwrap();
        assert_eq!(scene.bodies.len(), 4);
        assert!(scene.clashes.is_empty());
        let c = 3_f64.sqrt() / 2.;
        let expected = [
            [[0., 4., 6.], [8., 8., 9.]],
            [[26., 4., 6.], [30., 12., 9.]],
            [
                [30., 30. + 2. * c, 6. + c],
                [38., 31.5 + 6. * c, 8. + 4. * c],
            ],
            [
                [56., 30. + 2. * c, 6. + c],
                [60., 31.5 + 10. * c, 10. + 4. * c],
            ],
        ];
        for (body, bounds) in scene.bodies.iter().zip(expected) {
            assert!((body.volume - 96.).abs() < 1e-6);
            for (got, want) in body.bounds.iter().zip(bounds) {
                assert!(norm(sub(*got, want)) < 1e-6, "{got:?} != {want:?}");
            }
        }
        nodes
    }

    #[test]
    fn step_nested_instances() {
        let nodes = check(FILE);
        assert_eq!(nodes.iter().map(|n| n.id).collect::<Vec<_>>(), [1, 2, 3, 4]);
        let mut d = Design::default();
        d.edit(0, &json!({"op":"load","nodes":nodes}).to_string(), false)
            .unwrap();
        let step = d.step().unwrap();
        check(&step);
    }

    #[test]
    fn step_assembly_source_frame() {
        // Use the second child's rotated, translated frame as the first pair's datum.
        let shifted = FILE.replace("#11,#15);", "#41,#15);");
        assert_ne!(shifted, FILE);
        let doc: serde_json::Value =
            serde_json::from_str(&Design::import_step(&shifted).unwrap()).unwrap();
        let scene =
            build(&serde_json::from_value::<Vec<Node>>(doc["nodes"].clone()).unwrap()).unwrap();
        assert!(norm(sub(centre(scene.bodies[1].bounds), [4., 4., 6.5])) < 1e-6);
    }

    #[test]
    fn step_assembly_rejects_partial_or_invalid_graphs() {
        let file = compact(FILE).unwrap();
        for (old, new) in [
            ("#11,#15);", "#11,#9999);"),
            ("#11,#15);", "#11,#37);"),
            ("#5,#31,$", "#31,#5,$"),
            ("#51,#53);", "#51,#233);"),
            ("#20,#21,#22", "#20,#21,#21"),
            ("#36,#10)REPRESENTATION", "#36)#10REPRESENTATION"),
            ("#5);", "#5,#31);"),
            ("#11,#64)", "#11)"),
            ("#11,#64)", "#11,#64,#64)"),
            ("#11,#64)", "#11,#64,#65)"),
            (
                "#215=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.",
                "#215=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($",
            ),
            ("#50=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#51,#53);", ""),
        ] {
            let bad = file.replacen(old, new, 1);
            assert_ne!(file, bad, "{old}");
            assert!(Design::import_step(&bad).is_err(), "{old}");
        }
        let cycle = file
            .replace(
                "#226=(REPRESENTATION_RELATIONSHIP('','',#63,#36)",
                "#226=(REPRESENTATION_RELATIONSHIP('','',#36,#36)",
            )
            .replace(
                "#229=NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#31,#58,$)",
                "#229=NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#31,#31,$)",
            );
        assert!(Design::import_step(&cycle).unwrap_err().contains("Cyclic"));
    }

    #[test]
    fn step_assembly_limits_expanded_count() {
        let file = compact(FILE).unwrap();
        let mut links = String::new();
        for i in 0..15 {
            let n = 300 + 4 * i;
            let [rel, shape, usage] = [n + 1, n + 2, n + 3];
            links += &format!(
                "#{n}=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{rel},#{shape});
                 #{rel}=(REPRESENTATION_RELATIONSHIP('','',#63,#36)
                 REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#221)
                 SHAPE_REPRESENTATION_RELATIONSHIP());
                 #{shape}=PRODUCT_DEFINITION_SHAPE('','',#{usage});
                 #{usage}=NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#31,#58,$);"
            );
        }
        let bad = file.replace("ENDSEC;END-ISO", &(links + "ENDSEC;END-ISO"));
        assert!(Design::import_step(&bad)
            .unwrap_err()
            .contains("Too many STEP solids"));
    }
}
