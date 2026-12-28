//! Expand product occurrences into independently placed imported stock.
//! The representation graph is shared. Only the final instances are copied.
use super::*;
use std::collections::BTreeSet;

mod export;
pub(in crate::workbench) use export::Tree;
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
    context: Index,
    items: BTreeSet<Index>,
    solids: Vec<Index>,
    mapped: Vec<Index>,
    product: Option<Index>,
    children: Vec<(Index, Frame, Index)>,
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
                || e.raw.contains("MAPPED_ITEM(")
                || e.raw.contains("REPRESENTATION_MAP(")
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

    fn in_context(&self, context: Index) -> R<Self> {
        let scale = *self
            .2
            .get(&context)
            .ok_or("Missing STEP assembly unit context")?;
        Ok(Self(self.0.clone(), scale, self.2.clone()))
    }

    fn relative(&self, child: &Part, parent: &Part, source: Index, target: Index) -> R<Frame> {
        // Convert each origin in its own length context before composing.
        // Direction ratios are dimensionless, even across a unit boundary.
        let source = self.in_context(child.context)?.placement(source)?;
        let target = self.in_context(parent.context)?.placement(target)?;
        Ok(target.compose(source.inverse()))
    }

    fn parts(&self) -> R<BTreeMap<Index, Part>> {
        let mut parts = BTreeMap::new();
        for (&rep, entity) in self.0.iter().filter(|(_, e)| {
            matches!(
                e.kind,
                "SHAPE_REPRESENTATION" | "ADVANCED_BREP_SHAPE_REPRESENTATION"
            )
        }) {
            let (&context, items) = entity.refs.split_last().ok_or(BAD)?;
            self.in_context(context)?;
            let mut part = Part {
                context,
                ..Part::default()
            };
            for &item in items {
                if !part.items.insert(item) {
                    return Err(BAD.into());
                }
                match self.get(item, "")?.kind {
                    "AXIS2_PLACEMENT_3D" => (),
                    "MAPPED_ITEM" => part.mapped.push(item),
                    "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS" => part.solids.push(item),
                    _ => return Err("Unsupported STEP assembly item".into()),
                }
            }
            parts.insert(rep, part);
        }
        Ok(parts)
    }

    pub(super) fn assembly(&self, labels: &Labels, healing: &mut Healing) -> R<Vec<Node>> {
        let mut parts = self.parts()?;
        let mut products = BTreeMap::new();
        let mut bound = BTreeSet::new();
        for binding in self
            .0
            .values()
            .filter(|e| e.kind == "SHAPE_DEFINITION_REPRESENTATION")
        {
            let [shape, rep] = binding.pair()?;
            let product = self.get(shape, "PRODUCT_DEFINITION_SHAPE")?.single()?;
            let definition = self.get(product, "PRODUCT_DEFINITION")?;
            let formation = self.get(definition.id(0)?, "")?;
            if !matches!(
                formation.kind,
                "PRODUCT_DEFINITION_FORMATION"
                    | "PRODUCT_DEFINITION_FORMATION_WITH_SPECIFIED_SOURCE"
            ) {
                return Err(BAD.into());
            }
            let item = formation.id(0)?;
            self.get(item, "PRODUCT")?;
            parts.get_mut(&rep).ok_or(BAD)?.product = Some(item);
            if products.insert(product, rep).is_some() || !bound.insert(rep) {
                return Err(BAD.into());
            }
        }
        let mut roots: BTreeSet<_> = parts.keys().copied().collect();
        let mut used = BTreeSet::new();
        let solids: BTreeSet<_> = parts
            .values()
            .flat_map(|p| p.solids.iter().copied())
            .collect();
        // A mapped source may have no product binding of its own. Only
        // occurrences in the parent's item list instantiate that definition.
        for to in parts.keys().copied().collect::<Vec<_>>() {
            let parent = &parts[&to];
            if parent.mapped.is_empty() {
                continue;
            }
            let mut children = Vec::with_capacity(parent.mapped.len());
            for &item in &parent.mapped {
                let [mapping, target] = self.get(item, "MAPPED_ITEM")?.pair()?;
                let [source, from] = self.get(mapping, "REPRESENTATION_MAP")?.pair()?;
                let child = parts.get(&from).ok_or(BAD)?;
                if !child.items.contains(&source) || !used.insert(item) {
                    return Err(BAD.into());
                }
                used.insert(mapping);
                children.push((from, self.relative(child, parent, source, target)?, item));
                roots.remove(&from);
            }
            parts.get_mut(&to).ok_or(BAD)?.children = children;
        }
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
            let frame = self.relative(&parts[&from], &parts[&to], source, target)?;
            parts
                .get_mut(&to)
                .ok_or(BAD)?
                .children
                .push((from, frame, usage));
            roots.remove(&from);
        }
        for (&id, e) in self.0.iter() {
            if ((e.kind == "ITEM_DEFINED_TRANSFORMATION"
                || e.raw.contains("MAPPED_ITEM(")
                || e.raw.contains("REPRESENTATION_MAP(")
                || e.raw.contains(USAGE)
                || e.raw.contains("REPRESENTATION_RELATIONSHIP(")
                || e.raw.contains(TRANSFORM))
                && !used.contains(&id))
                || (matches!(e.kind, "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS")
                    && !solids.contains(&id))
            {
                return Err(BAD.into());
            }
        }
        if roots.len() != 1 || used.is_empty() || !roots.is_subset(&bound) {
            return Err(BAD.into());
        }
        self.expand(&parts, roots.pop_first().ok_or(BAD)?, labels, healing)
    }

    fn expand(
        &self,
        parts: &BTreeMap<Index, Part>,
        root: Index,
        labels: &Labels,
        healing: &mut Healing,
    ) -> R<Vec<Node>> {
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
                if let std::collections::btree_map::Entry::Vacant(slot) =
                    cache.entry((part.context, solid))
                {
                    slot.insert(self.in_context(part.context)?.solid(
                        self.get(solid, "")?,
                        id,
                        healing,
                    )?);
                }
                let mut node = cache[&(part.context, solid)].clone();
                node.id = id;
                node.name = format!("Imported {id} (#{solid})");
                node.pose = world.place(node.pose);
                nodes.push(node);
            }
            for &(child, local, _) in part.children.iter().rev() {
                stack.push((child, world.compose(local), path.clone()));
            }
        }
        if visited.len() != parts.len() {
            return Err("Disconnected STEP assembly".into());
        }
        if let Some(first) = nodes.first_mut() {
            first.step_assembly = Some(Box::new(Tree::capture(parts, root, labels, &cache)?));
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

    const PINS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/step179/mapped-pins.step"
    ));

    fn imported(text: &str) -> Vec<Node> {
        let doc: serde_json::Value =
            serde_json::from_str(&Design::import_step(text).unwrap()).unwrap();
        serde_json::from_value(doc["nodes"].clone()).unwrap()
    }

    fn export(nodes: Vec<Node>) -> String {
        let mut design = Design::default();
        design
            .edit(0, &json!({"op":"load","nodes":nodes}).to_string(), false)
            .unwrap();
        design.step().unwrap()
    }

    #[test]
    fn step_shared_product_labels_survive_save_and_reopen() {
        let text = FILE
            .replace("Open CASCADE STEP translator 7.8 1.1.1", "Part #7; O''Neil")
            .replace("OCCURRENCE('3','',''", "OCCURRENCE('ABC-3','Left; #4',''");
        let first = export(imported(&text));
        let second = export(imported(&first));
        for s in [first, second] {
            assert!(s.contains("PRODUCT('Part #7; O''Neil','Part #7; O''Neil'"));
            assert!(s.contains("OCCURRENCE('ABC-3','Left; #4',''"));
            assert_eq!(s.matches("=PRODUCT(").count(), 3);
            assert_eq!(s.matches("=NEXT_ASSEMBLY_USAGE_OCCURRENCE(").count(), 4);
            assert_eq!(s.matches("=MANIFOLD_SOLID_BREP(").count(), 1);
            check(&s);
        }
    }

    #[test]
    fn step_mapped_occurrence_can_move_without_copying_geometry() {
        let mut nodes = imported(PINS);
        nodes[1].pose.x += 7.;
        let step = export(nodes);
        assert!(step.contains("'Horizontal'"));
        assert_eq!(step.matches("=MANIFOLD_SOLID_BREP(").count(), 1);
        let scene = build(&imported(&step)).unwrap();
        assert!(norm(sub(centre(scene.bodies[0].bounds), [20., 10., 11.35])) < 1e-6);
        assert!(norm(sub(centre(scene.bodies[1].bounds), [63.35, 30., 8.])) < 1e-6);
    }

    #[test]
    fn step_divergent_instances_export_current_geometry() {
        let mut nodes = imported(FILE);
        nodes[3].pose.x += 17.;
        let moved = export(nodes);
        assert_eq!(moved.matches("=MANIFOLD_SOLID_BREP(").count(), 4);
        let scene = build(&imported(&moved)).unwrap();
        assert!((scene.bodies[3].bounds[0][0] - 73.).abs() < 1e-6);
        let mut nodes = imported(FILE);
        let Kind::Imported { layers } = &mut nodes[1].feature else {
            panic!()
        };
        layers[0].hi += 1.;
        let edited = export(nodes);
        let scene = build(&imported(&edited)).unwrap();
        for (b, want) in scene.bodies.iter().zip([96., 128., 96., 96.]) {
            assert!((b.volume - want).abs() < 1e-6);
        }
    }

    #[test]
    fn step_untrusted_graph_cannot_drop_stock() {
        let mut nodes = serde_json::to_value(imported(FILE)).unwrap();
        for invalid in [0, 999] {
            nodes[0]["step_assembly"][0]["children"][0]["child"] = json!(invalid);
            let s = export(serde_json::from_value(nodes.clone()).unwrap());
            assert_eq!(s.matches("=MANIFOLD_SOLID_BREP(").count(), 4);
            check(&s);
        }
    }

    #[test]
    fn step_mapped_pins() {
        let nodes = imported(PINS);
        let mut d = Design::default();
        d.edit(0, &json!({"op":"load","nodes":nodes}).to_string(), false)
            .unwrap();
        let reopened = imported(&d.step().unwrap());
        for design in [&nodes, &reopened] {
            let scene = build(design).unwrap();
            assert_eq!(scene.bodies.len(), 2);
            assert!(scene.clashes.is_empty());
            let bounds = [
                [[16.825, 6.825, 5.], [23.175, 13.175, 17.7]],
                [[50., 26.825, 4.825], [62.7, 33.175, 11.175]],
            ];
            for (body, expected) in scene.bodies.iter().zip(bounds) {
                let volume = std::f64::consts::PI * 3.175_f64.powi(2) * 12.7;
                assert!((body.analytic_volume.unwrap() - volume).abs() < 1e-6);
                for (got, want) in body.bounds.iter().zip(expected) {
                    assert!(norm(sub(*got, want)) < 1e-6, "{got:?} != {want:?}");
                }
            }
        }
    }

    #[test]
    fn step_nested_maps_keep_parent_units_and_detect_cycles() {
        // Reuse the metric pair twice inside another metric representation.
        let nested = PINS
            .replace("#4,#80);", "#4,#90);")
            .replace("(#81,#82)", "(#11,#81,#82)")
            .replace(
                "ENDSEC;\nEND-ISO",
                "#90=SHAPE_REPRESENTATION('',(#11,#91,#92),#83);
                #91=MAPPED_ITEM('',#93,#11);
                #92=MAPPED_ITEM('',#93,#85);
                #93=REPRESENTATION_MAP(#11,#80);
                ENDSEC;\nEND-ISO",
            );
        let scene = build(&imported(&nested)).unwrap();
        assert_eq!(scene.bodies.len(), 4);
        for (body, expected) in scene.bodies.iter().zip([
            [20., 10., 11.35],
            [56.35, 30., 8.],
            [40., 20., 16.35],
            [76.35, 40., 13.],
        ]) {
            assert!(norm(sub(centre(body.bounds), expected)) < 1e-6);
        }
        // Keep the root but make the pair point back to itself.
        let cyclic = nested
            .replace("REPRESENTATION_MAP(#11,#10)", "REPRESENTATION_MAP(#11,#80)")
            .replace("(#11,#81,#82)", "(#11,#81,#82,#94)")
            .replace(
                "#93=REPRESENTATION_MAP",
                "#94=MAPPED_ITEM('',#95,#11);
                #95=REPRESENTATION_MAP(#11,#10);
                #93=REPRESENTATION_MAP",
            );
        assert!(Design::import_step(&cyclic).unwrap_err().contains("Cyclic"));
    }

    #[test]
    fn step_mapping_offsets_use_child_units_before_rotation() {
        let shifted = PINS.replace(
            "#12 = CARTESIAN_POINT('',(0.,0.,0.));",
            "#12 = CARTESIAN_POINT('',(0.,0.,0.125));",
        );
        let scene = build(&imported(&shifted)).unwrap();
        // Move the mapping datum 1/8 inch along local Z, which becomes
        // world X for the second pin. Parent translations stay in mm.
        for (body, expected) in scene
            .bodies
            .iter()
            .zip([[20., 10., 8.175], [53.175, 30., 8.]])
        {
            assert!(norm(sub(centre(body.bounds), expected)) < 1e-6);
        }
    }

    #[test]
    fn step_product_contexts_scale_geometry_independently() {
        let mixed = compact(FILE).unwrap().replace(
            "#215=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.",
            "#215=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.CENTI.",
        );
        let scene = build(&imported(&mixed)).unwrap();
        // The block is in cm, but both parent placements are still in mm.
        assert_eq!(scene.bodies.len(), 4);
        assert!(norm(sub(centre(scene.bodies[0].bounds), [40., 24., 21.])) < 1e-6);
        assert!(norm(sub(centre(scene.bodies[1].bounds), [10., 44., 21.])) < 1e-6);
    }

    #[test]
    fn step_rejects_broken_maps_and_ambiguous_units() {
        for (old, new) in [
            ("#84,#85", "#84,#87"),
            ("#11,#10", "#12,#10"),
            ("#11,#10", "#11,#80"),
            ("#81,#82", "#81"),
            ("#81,#82", "#81,#81,#82"),
            ("#72,#73,#74", "#69,#72,#73,#74"),
            ("#72,#73,#74", "#73,#74"),
            ("25.4,#72", "0.,#72"),
            ("25.4,#72", "25.4,#69"),
            ("#84,#85", "#84,#85,#86"),
        ] {
            let bad = PINS.replace(old, new);
            assert_ne!(bad, PINS, "{old}");
            assert!(Design::import_step(&bad).is_err(), "{old}");
        }
    }

    fn check(text: &str) -> Vec<Node> {
        let nodes = imported(text);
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
                "#215=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.INVALID.",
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
