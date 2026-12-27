//! Keep the compact definition graph once on the first stock node. Geometry
//! always comes from the current nodes, never from cached STEP records.
use super::*;
use crate::guided::cad::step;

#[derive(Clone, Serialize, Deserialize)]
pub(in crate::workbench) struct Tree(Vec<Definition>);

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    product: [String; 2],
    stock: Vec<Pose>,
    children: Vec<Occurrence>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    usage: [String; 2],
    child: usize,
    placement: Pose,
}

fn frame(p: Pose) -> Frame {
    Frame {
        origin: [p.x, p.y, p.z],
        axes: BASIS.map(|v| rotate(v, p)),
    }
}

fn axis(file: &mut step::File, p: Pose) -> String {
    let Frame {
        origin,
        axes: [x, _, z],
    } = frame(p);
    let point = file.point(origin);
    let normal = file.unit_direction(z);
    let reference = file.unit_direction(x);
    file.add(format!(
        "AXIS2_PLACEMENT_3D('',{point},{normal},{reference})"
    ))
}

fn strings(pair: &[String; 2]) -> [String; 2] {
    pair.each_ref().map(|s| s.replace('\'', "''"))
}

impl Tree {
    pub(super) fn capture(
        parts: &BTreeMap<Index, Part>,
        root: Index,
        labels: &Labels,
        cache: &BTreeMap<(Index, Index), Node>,
    ) -> R<Self> {
        // Multiple representations can share one label. Bound the expanded
        // metadata before cloning strings from a foreign file.
        let bytes = parts
            .values()
            .flat_map(|p| p.product.into_iter().chain(p.children.iter().map(|c| c.2)))
            .filter_map(|id| labels.get(&id))
            .flatten()
            .map(String::len)
            .sum::<usize>();
        if bytes > 512_000 {
            return Err("STEP assembly labels too large".into());
        }
        let keys: Vec<_> = std::iter::once(root)
            .chain(parts.keys().copied().filter(|&id| id != root))
            .collect();
        let indices: BTreeMap<_, _> = keys.iter().enumerate().map(|(i, &key)| (key, i)).collect();
        Ok(Self(
            keys.iter()
                .map(|key| {
                    let p = &parts[key];
                    let product = p
                        .product
                        .and_then(|id| labels.get(&id))
                        .cloned()
                        .unwrap_or_else(|| [format!("mapped-{key}"), format!("Mapped part {key}")]);
                    let stock = p
                        .solids
                        .iter()
                        .map(|&id| cache[&(p.context, id)].pose)
                        .collect();
                    let children = p
                        .children
                        .iter()
                        .map(|&(target, local, id)| {
                            let mut usage = labels.get(&id).cloned().unwrap_or_default();
                            if p.mapped.contains(&id) {
                                usage = [format!("map-{id}"), usage[0].clone()];
                            }
                            Occurrence {
                                usage,
                                child: indices[&target],
                                placement: local.place(Pose::default()),
                            }
                        })
                        .collect();
                    Definition {
                        product,
                        stock,
                        children,
                    }
                })
                .collect(),
        ))
    }

    // Saved JSON is untrusted. Match every occurrence to a current body
    // before reusing a definition. A divergent edit uses the flat writer.
    fn match_nodes(&mut self, nodes: &[Node]) -> Option<Vec<usize>> {
        if self.0.is_empty() || self.0.len() > 1024 {
            return None;
        }
        let mut first = vec![None; self.0.len()];
        let mut stack = vec![(0, frame(Pose::default()), None::<(usize, usize, bool)>, 1)];
        let mut count = 0;
        let mut visits = 1;
        while let Some((index, parent, edge, depth)) = stack.pop() {
            // A moved single-solid leaf still shares its geometry. Solve its
            // placement once per usage, then check it on every repeated path.
            let world = if let Some((owner, slot, initial)) = edge {
                let part = self.0.get(index)?;
                if initial && part.children.is_empty() && part.stock.len() == 1 {
                    let local = frame(part.stock[0]);
                    let actual = frame(nodes.get(count)?.pose);
                    let placement = parent.inverse().compose(actual).compose(local.inverse());
                    self.0[owner].children[slot].placement = placement.place(Pose::default());
                }
                parent.compose(frame(self.0[owner].children[slot].placement))
            } else {
                parent
            };
            let part = self.0.get(index)?;
            visits += part.children.len();
            if visits > 1024 || depth > 16 || (part.stock.is_empty() && part.children.is_empty()) {
                return None;
            }
            let initial = first[index].is_none();
            let start = *first[index].get_or_insert(count);
            for (j, &local) in part.stock.iter().enumerate() {
                let node = nodes.get(count)?;
                let expected = world.compose(frame(local));
                let actual = frame(node.pose);
                if node.id as usize != count + 1
                    || !matches!(node.feature, Kind::Imported { .. } | Kind::Nurbs { .. })
                    || !matches!(node.pose.mate, Mate::Free)
                    || !matches!(local.mate, Mate::Free)
                    || norm(sub(expected.origin, actual.origin)) > 1e-8
                    || expected
                        .axes
                        .iter()
                        .zip(actual.axes)
                        .any(|(&a, b)| norm(sub(a, b)) > 1e-10)
                    || (start + j != count
                        && serde_json::to_value(&nodes[start + j].feature).ok()?
                            != serde_json::to_value(&node.feature).ok()?)
                {
                    return None;
                }
                count += 1;
            }
            for (slot, child) in part.children.iter().enumerate().rev() {
                stack.push((child.child, world, Some((index, slot, initial)), depth + 1));
            }
        }
        if count != nodes.len() {
            return None;
        }
        first.into_iter().collect()
    }

    pub(in crate::workbench) fn write(&self, nodes: &[Node]) -> R<Option<String>> {
        let mut tree = self.clone();
        let Some(first) = tree.match_nodes(nodes) else {
            return Ok(None);
        };
        let [id, name] = strings(&tree.0[0].product);
        let mut file = step::product_header("workbench", &id, &name);
        file.text = file
            .text
            .replacen("Forma rectangular solid, mm", "Forma assembly, mm", 1);
        let datum = axis(&mut file, Pose::default());
        let mut defs = vec![];
        let mut targets = vec![];
        for (i, part) in tree.0.iter().enumerate() {
            let (definition, shape) = if i == 0 {
                ("#7".to_owned(), "#8".to_owned())
            } else {
                let [id, name] = strings(&part.product);
                let product = file.add(format!("PRODUCT('{id}','{name}','',(#3))"));
                let formation = file.add(format!("PRODUCT_DEFINITION_FORMATION('','',{product})"));
                let def = file.add(format!("PRODUCT_DEFINITION('design','',{formation},#6)"));
                let shape = file.add(format!("PRODUCT_DEFINITION_SHAPE('','',{def})"));
                (def, shape)
            };
            let mut items = vec![datum.clone()];
            for (j, &pose) in part.stock.iter().enumerate() {
                let mut node = nodes[first[i] + j].clone();
                node.step_assembly = None;
                node.pose = pose;
                let scene = build(&[node])?;
                let [body] = scene.bodies.as_slice() else {
                    return Ok(None);
                };
                let (stock, skin) = if let Some((skin, solid)) = &body.patch {
                    (solid, Some(skin))
                } else if let Some(solid) = &body.shape {
                    (solid, None)
                } else {
                    return Ok(None);
                };
                items.extend(step::emit_stock(&mut file, stock, body.id, skin)?);
            }
            for child in &part.children {
                let target = axis(&mut file, child.placement);
                items.push(target.clone());
                targets.push((i, child, target));
            }
            let kind = if part.stock.is_empty() {
                "SHAPE_REPRESENTATION"
            } else {
                "ADVANCED_BREP_SHAPE_REPRESENTATION"
            };
            let rep = file.add(format!("{kind}('',({}),#13)", items.join(",")));
            file.add(format!("SHAPE_DEFINITION_REPRESENTATION({shape},{rep})"));
            defs.push((definition, rep));
        }
        for (parent, child, target) in targets {
            let (parent_def, to) = &defs[parent];
            let (child_def, from) = &defs[child.child];
            let [id, name] = strings(&child.usage);
            let usage = file.add(format!(
                "NEXT_ASSEMBLY_USAGE_OCCURRENCE('{id}','{name}','',{parent_def},{child_def},$)"
            ));
            let shape = file.add(format!("PRODUCT_DEFINITION_SHAPE('','',{usage})"));
            let placement = file.add(format!(
                "ITEM_DEFINED_TRANSFORMATION('','',{datum},{target})"
            ));
            let rel=file.add(format!("(REPRESENTATION_RELATIONSHIP('','',{from},{to}) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION({placement}) SHAPE_REPRESENTATION_RELATIONSHIP())"));
            file.add(format!(
                "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION({rel},{shape})"
            ));
        }
        file.text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        Ok(Some(file.text))
    }
}

impl Tree {
    /// Mirror assembly expansion order. Each child slot disambiguates repeated definitions.
    pub(in crate::workbench) fn solid_paths(&self) -> Vec<String> {
        let mut paths = Vec::new();
        let mut stack = vec![(0, String::from("root"))];
        while let Some((i, path)) = stack.pop() {
            let part = &self.0[i];
            for index in 0..part.stock.len() {
                paths.push(format!("{path}/solid/{index}"));
            }
            for (slot, child) in part.children.iter().enumerate().rev() {
                stack.push((child.child, format!("{path}/child/{slot}")));
            }
        }
        paths
    }
}
