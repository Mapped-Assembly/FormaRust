//! Incremental rigid face mates in continuous 3D.
//! Each component is solved against all its parents and all occupied material.
mod axes;
use super::profile::{Profile, Request};
pub(crate) use axes::Axis;
mod geometry;
mod oriented;
mod pattern;
use crate::workbench::{fit_faces, FaceMate};
mod rotary;
use super::{cross, step, sub, Component, Point, Run};
use geometry::{Block, Feature, Kind, Shape};
pub(crate) use rotary::material;
pub use rotary::Motion;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const EPS: f64 = 1e-6;
const X: Point = [1., 0., 0.];
const Y: Point = [0., 1., 0.];
const Z: Point = [0., 0., 1.];
fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}
fn scale(a: Point, k: f64) -> Point {
    a.map(|v| v * k)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum Face {
    Top,
    #[default]
    Bottom,
    Left,
    Right,
    Front,
    Back,
}
const FACES: [Face; 6] = [
    Face::Top,
    Face::Bottom,
    Face::Left,
    Face::Right,
    Face::Front,
    Face::Back,
];
impl Face {
    fn normal(self) -> Point {
        match self {
            Self::Top => Z,
            Self::Bottom => scale(Z, -1.),
            Self::Left => scale(X, -1.),
            Self::Right => X,
            Self::Front => scale(Y, -1.),
            Self::Back => Y,
        }
    }
    fn tangent(self) -> Point {
        if self.normal()[0] != 0. {
            Y
        } else {
            X
        }
    }
    fn center(self, dims: Point) -> Point {
        std::array::from_fn(|i| dims[i] * (1. + self.normal()[i]) / 2.)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mate {
    parent_face: Face,
    #[serde(default)]
    child_face: Face,
    #[serde(default)]
    offset_mm: [f64; 2],
    #[serde(default)]
    quarter_turns: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    roll_deg: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    #[serde(default)]
    profile: Option<Value>,
    mates: BTreeMap<String, Mate>,
    features: Vec<Feature>,
}

#[derive(Clone, Copy, Serialize)]
struct Pose {
    origin_mm: Point,
    // Columns are the three local unit axes expressed in world coordinates.
    axes: [Point; 3],
}
const IDENTITY: Pose = Pose {
    origin_mm: [0.; 3],
    axes: [X, Y, Z],
};
impl Pose {
    fn vector(self, v: Point) -> Point {
        std::array::from_fn(|i| {
            self.axes[0][i] * v[0] + self.axes[1][i] * v[1] + self.axes[2][i] * v[2]
        })
    }
    fn point(self, p: Point) -> Point {
        add(self.origin_mm, self.vector(p))
    }
}

struct Body {
    curved: Option<Profile>,
    pose: Pose,
    cells: Vec<Block>,
    shape: Shape,
    dims: Point,
}

impl Mate {
    fn target(&self, parent: &Body) -> (Point, Point, Point) {
        let n = self.parent_face.normal();
        let u = self.parent_face.tangent();
        let v = cross(n, u);
        let center = self.parent_face.center(parent.dims);
        let offset = add(scale(u, self.offset_mm[0]), scale(v, self.offset_mm[1]));
        (
            parent.pose.point(add(center, offset)),
            parent.pose.vector(n),
            parent.pose.vector(u),
        )
    }

    fn roll(&self) -> Option<f64> {
        self.roll_deg
            .map(|v| v.rem_euclid(360.))
            .or_else(|| self.quarter_turns.map(|q| 90. * f64::from(q)))
    }

    // Exact one-support seed. Preserve axial coordinates for legacy turns.
    fn solve(&self, parent: &Body, dims: Point, degrees: f64) -> Pose {
        let (anchor, n, u) = self.target(parent);
        let v = cross(n, u);
        let tangent = match degrees {
            0. => u,
            90. => v,
            180. => scale(u, -1.),
            270. => scale(v, -1.),
            _ => {
                let (s, c) = degrees.to_radians().sin_cos();
                add(scale(u, c), scale(v, s))
            }
        };
        let a = self.child_face.normal();
        let b = self.child_face.tangent();
        let c = cross(a, b);
        let inward = scale(n, -1.);
        let axes = std::array::from_fn(|i| {
            add(
                add(scale(inward, a[i]), scale(tangent, b[i])),
                scale(cross(inward, tangent), c[i]),
            )
        });
        let mut pose = Pose { axes, ..IDENTITY };
        pose.origin_mm = sub(anchor, pose.vector(self.child_face.center(dims)));
        pose
    }

    fn contact(&self, parent: &Body, child: &Body, min_width: f64) -> Result<f64, String> {
        let (anchor, n, _) = self.target(parent);
        if add(child.pose.vector(self.child_face.normal()), n)
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 1e-8)
            || sub(child.pose.point(self.child_face.center(child.dims)), anchor)
                .iter()
                .any(|v| !v.is_finite() || v.abs() > EPS)
        {
            return Err("Contradictory face normals or anchors".into());
        }
        let (area, span) = self.patch(parent, child);
        if !area.is_finite() || area <= EPS * EPS {
            return Err("No solid contact at the specified face offset".into());
        }
        if span + EPS < min_width {
            return Err("Contact span falls short of the accepted mounting width".into());
        }
        Ok(area)
    }
}

// A component sentence is scoped to its part. Never infer the same face
// or feature for every node from the entire project brief.
fn feature_hints(source: &str) -> (bool, bool, bool) {
    let pocket = source.contains("pocket");
    let through = [
        "through opening",
        "through cut",
        "through-cut",
        "through slot",
        "through hole",
    ]
    .iter()
    .any(|word| source.contains(word));
    let plain = source.split_whitespace().any(|word| word == "solid") && !pocket && !through;
    (pocket, through, plain)
}

// Cut tools approach from local +Z. For face-mounted stock keep that
// side accessible unless the description asks for a different orientation.
fn outward_cut(source: &str) -> bool {
    let (pocket, through, _) = feature_hints(source);
    (pocket || through)
        && ![
            "internal",
            "inward",
            "inside",
            "underside",
            "edge-mounted",
            "edge mount",
        ]
        .iter()
        .any(|s| source.contains(s))
}

/// A fixed root and a support-first graph of rigid, prismatic parts.
pub struct Assembly {
    parts: Vec<Component>,
    sources: Vec<String>,
    bodies: Vec<Body>,
}

impl Assembly {
    /// Apply a manual stock revision before solving any feature or mate.
    pub(crate) fn resize(&mut self, id: &str, axis: &str, mm: f64) -> Result<(), String> {
        if !self.bodies.is_empty() || !(0.01..=10000.).contains(&mm) {
            return Err("Expected unsolved stock and 0.01 to 10000 mm".into());
        }
        let index = match axis {
            "width" => 0,
            "height" => 1,
            "thickness" => 2,
            _ => return Err("Expected width, height or thickness".into()),
        };
        let part = self
            .parts
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("Unknown component")?;
        if part.dimensions_mm[index] == mm {
            return Err("Dimension unchanged".into());
        }
        part.dimensions_mm[index] = mm;
        Ok(())
    }

    /// Bind constraints to the accepted graph. Never trust display-only edits.
    pub fn new(run: &Run) -> Result<Self, String> {
        let parts = run.cad_components()?;
        if parts.iter().filter(|p| p.supports.is_empty()).count() != 1 {
            return Err("Require one anchored root for face mates".into());
        }
        let turn = run.turn();
        let nodes = turn["decomposition"]["components"].as_array();
        let sources = parts
            .iter()
            .map(|p| {
                nodes
                    .and_then(|a| a.iter().find(|item| item["id"] == p.id))
                    .and_then(|v| v["source"].as_str().or_else(|| v["purpose"].as_str()))
                    .or_else(|| {
                        run.journal.brief.lines().map(str::trim).find(|line| {
                            line.strip_prefix("Component ")
                                .and_then(|s| s.split([' ', ':']).next())
                                == Some(p.id.as_str())
                        })
                    })
                    .unwrap_or("")
                    .to_string()
            })
            .collect();
        Ok(Self {
            parts,
            sources,
            bodies: vec![],
        })
    }

    /// Ask for local features and named mates. The model never sets world coordinates.
    pub fn pending(&self) -> Option<Value> {
        let i = self.bodies.len();
        let p = self.parts.get(i)?;
        let source = self.sources[i].to_lowercase();
        let face = json!({"type":"string","enum":FACES});
        let offset = json!({"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2});
        let child_face = if outward_cut(&source) {
            json!({"type":"string","enum":["bottom"]})
        } else {
            face.clone()
        };
        // Keep quarter_turns readable on replay, but offer one rotation field to generators.
        let mate = json!({"type":"object","properties":{"parent_face":face,"child_face":child_face,
            "offset_mm":offset,"roll_deg":{"type":"number"}},
            "required":["parent_face"],"additionalProperties":false});
        let mates: BTreeMap<_, _> = p.supports.iter().map(|id| (id, &mate)).collect();
        let number = json!({"type":"number","exclusiveMinimum":0});
        let feature = json!({"type":"object","properties":{"kind":{"type":"string","enum":["pocket","through"]},
            "width_mm":number,"height_mm":number,"depth_mm":number,"offset_mm":offset},
            "required":["kind","width_mm","height_mm"],"additionalProperties":false});
        let [w, h, t] = p.dimensions_mm;
        let (pocket, through, plain) = feature_hints(&source);
        let mut cuts = json!({"type":"array","maxItems":5,"items":feature});
        if plain {
            cuts = json!({"enum":[[]]});
        } else if pocket != through {
            cuts["minItems"] = json!(1);
            cuts["items"]["properties"]["kind"]["enum"] = if pocket {
                json!(["pocket"])
            } else {
                json!(["through"])
            };
            if pocket {
                cuts["items"]["required"] = json!(["kind", "width_mm", "height_mm", "depth_mm"]);
            } else {
                cuts["items"]["properties"]
                    .as_object_mut()
                    .unwrap()
                    .remove("depth_mm");
            }
        }
        let grid = pattern::Grid::requested(&source);
        if let Some(g) = grid {
            cuts = g.schema(p.dimensions_mm, pocket);
        }
        let mut schema = json!({"type":"object","additionalProperties":false,"required":["mates","features"],
            "properties":{"mates":{"type":"object","properties":mates,"required":p.supports,"additionalProperties":false},
                "features":cuts}});
        let mut inputs = json!({"component":p.id,"source":self.sources[i],"supports":p.supports});
        if let Some(request) = Request::parse(&source, p.dimensions_mm) {
            schema["properties"]["profile"] = request.schema();
            schema["properties"]["features"] = json!({"enum":[[]]});
            schema["required"] = json!(["mates", "features", "profile"]);
            inputs["stock_mm"] = json!(p.dimensions_mm);
            inputs["profile_rule"]=json!("Choose profile dimensions for this part. Use the specified pattern. The profile creates its own cuts.");
        } else if grid.is_some() {
            inputs["stock_mm"] = json!([w, h, t]);
            inputs["grid"] = json!(grid);
        } else if !plain {
            let mut sizes = json!({"width_mm":w*0.5,"height_mm":h*0.5});
            if !through || pocket {
                sizes["depth_mm"] = json!(t * 0.25)
            }
            inputs["suggested_cut"] = sizes;
        }
        Some(
            json!({"task_id":format!("feature/{}",p.id),"kind":"solve_component",
            "instructions":"Describe this component only. Output one mate per support. Copy the parent face from the source. Default to child_face bottom. Use roll_deg for signed rotation about the outward parent normal in degrees. Omit offsets and rotation unless requested. For a solid use features: []. Otherwise use the suggested_cut dimensions for a single centered opening or pocket unless specified. Stock dimensions are not cut dimensions. For a grid, choose one repeated tool sized to a single cell. Omit depth for a through opening.",
            "inputs":inputs,"response_schema":schema}),
        )
    }

    fn candidate(
        &self,
        part: &Component,
        shape: Shape,
        curved: Option<Profile>,
        mates: &BTreeMap<String, Mate>,
        pose: Pose,
    ) -> Result<(Body, BTreeMap<String, f64>), String> {
        let parent = |id: &str| self.parts.iter().position(|p| p.id == id).unwrap();
        let cells = shape.cells.iter().map(|c| c.world(pose)).collect();
        let body = Body {
            curved,
            pose,
            cells,
            shape,
            dims: part.dimensions_mm,
        };
        let min_width = part.assumptions["proposed"]["mount_width_mm"]
            .as_f64()
            .unwrap_or(0.);
        let mut contacts = BTreeMap::new();
        for (id, mate) in mates {
            let support = &self.bodies[parent(id)];
            let area = mate
                .contact(support, &body, min_width)
                .map_err(|e| format!("{id}: {e}"))?;
            let mut bound = area;
            if support.curved.is_some() || body.curved.is_some() {
                if mate.parent_face != Face::Top
                    || mate.child_face != Face::Bottom
                    || pose.axes != IDENTITY.axes
                    || support.pose.axes != IDENTITY.axes
                {
                    return Err("Profiled parts require horizontal, unturned top mates".into());
                }
                for (b, top) in [(support, true), (&body, false)] {
                    if let Some(profile) = &b.curved {
                        bound -= b.dims[0] * b.dims[1] - profile.face_area(top);
                    }
                }
                if bound <= EPS || min_width > 0. && bound / body.dims[1] + EPS < min_width {
                    return Err("Insufficient guaranteed material overlap on profiled face".into());
                }
            }
            contacts.insert(id.clone(), bound);
        }
        for (i, other) in self.bodies.iter().enumerate() {
            if body.interferes(other) {
                return Err(format!("Interference with {}", self.parts[i].id));
            }
        }
        body.shape.validate(body.pose)?;
        Ok((body, contacts))
    }

    /// Place the component only after every mate and collision check succeeds.
    pub fn accept(&mut self, answer: &Value) -> Result<Value, String> {
        let i = self.bodies.len();
        let part = self.parts.get(i).ok_or("Assembly complete")?;
        let Proposal {
            mates,
            features,
            profile,
        } = serde_json::from_value(answer.clone()).map_err(|e| e.to_string())?;
        if mates.len() != part.supports.len()
            || part.supports.iter().any(|id| !mates.contains_key(id))
        {
            return Err(format!(
                "Supply exactly these supports: {:?}",
                part.supports
            ));
        }
        let source = self.sources[i].to_lowercase();
        let curved = if let Some(v) = &profile {
            if !features.is_empty() {
                return Err("Do not mix profile and legacy cuts".into());
            }
            Some(
                Request::parse(&source, part.dimensions_mm)
                    .ok_or("Unexpected profile")?
                    .build(v)?,
            )
        } else {
            None
        };
        let features = pattern::expand(
            features,
            part.dimensions_mm,
            if curved.is_some() {
                None
            } else {
                pattern::Grid::requested(&source)
            },
        )?;
        if outward_cut(&source) && mates.values().any(|m| m.child_face != Face::Bottom) {
            return Err("Use child_face bottom to leave the cut exposed".into());
        }
        if part.supports.len() == 1 {
            let face = mates[&part.supports[0]].parent_face;
            for named in FACES {
                let phrase = format!("{named:?} face").to_lowercase();
                if (source.contains(&format!("on the {phrase}"))
                    || source.contains(&format!("on {phrase}")))
                    && face != named
                {
                    return Err(format!("Use the specified {named:?} parent face"));
                }
            }
        }
        let (pocket, through, plain) = feature_hints(&source);
        if plain && !features.is_empty() {
            return Err("Solid stock requires an empty features array".into());
        }
        if curved.is_none() && pocket && !features.iter().any(|f| f.kind == Kind::Pocket) {
            return Err("Supply the requested pocket".into());
        }
        if curved.is_none() && through && !features.iter().any(|f| f.kind == Kind::Through) {
            return Err("Supply the requested through opening".into());
        }
        if mates
            .values()
            .any(|m| m.quarter_turns.is_some_and(|q| q > 3))
        {
            return Err("quarter_turns must be 0, 1, 2 or 3".into());
        }
        if mates
            .values()
            .any(|m| m.roll_deg.is_some() && m.quarter_turns.is_some())
        {
            return Err("Specify only one of roll_deg or quarter_turns".into());
        }
        let shape = Shape::build(part.dimensions_mm, &features)?;
        let supports: Vec<_> = mates
            .iter()
            .map(|(id, m)| {
                let parent = &self.bodies[self.parts.iter().position(|p| p.id == *id).unwrap()];
                (id, m, parent)
            })
            .collect();
        let graph: Vec<_> = supports
            .iter()
            .map(|(id, m, b)| FaceMate {
                support: id,
                anchor: m.target(b).0,
                axes: b.pose.axes,
                normal: m.parent_face.normal(),
                child_point: m.child_face.center(part.dimensions_mm),
                child_inward: scale(m.child_face.normal(), -1.),
                roll_deg: m.roll(),
            })
            .collect();
        // A locked mate determines the whole frame, regardless of support order.
        // Otherwise solve distinct face directions together. Parallel contacts
        // leave one twist free, so refine that circle for material clearance.
        let seed = supports
            .iter()
            .find(|(_, m, _)| m.roll().is_some())
            .or(supports.first());
        let free = seed.is_some_and(|(_, m, _)| {
            m.roll().is_none()
                && supports.iter().all(|(_, other, _)| {
                    cross(m.child_face.normal(), other.child_face.normal()) == [0.; 3]
                })
        });
        let attempts: u32 =
            if free && curved.is_none() && supports.iter().all(|(_, _, b)| b.curved.is_none()) {
                256
            } else if seed.is_some_and(|(_, m, _)| m.roll().is_none()) {
                4
            } else {
                1
            };
        let mut failure = String::new();
        for i in 0..attempts {
            let pose = if let Some((_, m, b)) = seed {
                let angle = match i {
                    0..=3 => 90. * f64::from(i),
                    _ => {
                        let count = 1 << i.ilog2();
                        360. * (f64::from(i - count) + 0.5) / f64::from(count)
                    }
                };
                let initial = m.solve(b, part.dimensions_mm, m.roll().unwrap_or(angle));
                match fit_faces(initial.origin_mm, initial.axes, &graph) {
                    Ok((origin_mm, axes)) => Pose { origin_mm, axes },
                    Err(e) if free => return Err(e),
                    Err(e) => {
                        failure = e;
                        continue;
                    }
                }
            } else {
                IDENTITY
            };
            match self.candidate(part, shape.clone(), curved.clone(), &mates, pose) {
                Ok((body, contacts)) => {
                    let mut record = json!({"component":part,"features":features,"mates":mates,"pose":body.pose,"contact_area_mm2":contacts,
                        "volume_mm3":body.shape.volume,"requires_review":true});
                    if let Some(p) = &body.curved {
                        record["volume_mm3"] = json!(p.volume);
                        record["features"] = p.features();
                        record["profile"] = json!(profile);
                        record["contact_measure"] = json!("lower bound");
                    }
                    self.bodies.push(body);
                    return Ok(record);
                }
                Err(e) => failure = e,
            }
        }
        Err(format!(
            "No feasible face mate. {failure}. Check the face, turn and offset_mm."
        ))
    }

    /// Serialize one positioned component without writing any other body.
    pub fn step(&self, i: usize) -> Result<String, String> {
        let body = self.bodies.get(i).ok_or("Unaccepted component")?;
        if let Some(p) = &body.curved {
            return Ok(step::profile(
                &self.parts[i].id,
                i,
                p,
                body.pose.point(scale(body.dims, 0.5)),
            ));
        }
        Ok(body.shape.render(&self.parts[i].id, i, body.pose))
    }

    /// Package already accepted component files.
    pub fn assemble(&self, files: &[String]) -> Result<String, String> {
        if self.pending().is_some() || files.len() != self.parts.len() {
            return Err("Incomplete assembly".into());
        }
        step::bundle(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(id: &str, dims: Point, parents: &[&str]) -> Component {
        Component {
            id: id.into(),
            material: "steel".into(),
            dimensions_mm: dims,
            assumptions: Value::Null,
            supports: parents.iter().map(|id| id.to_string()).collect(),
        }
    }

    fn scene(parts: Vec<Component>) -> Assembly {
        Assembly {
            sources: vec![String::new(); parts.len()],
            parts,
            bodies: vec![],
        }
    }
    fn plain(mates: Value) -> Value {
        json!({"mates":mates,"features":[]})
    }

    #[test]
    fn generated_mates_offer_only_optional_roll_and_replay_old_turns() {
        let mount = |rotation: Value| {
            let mut assembly = scene(vec![
                part("base", [100., 100., 20.], &[]),
                part("lid", [40., 30., 5.], &["base"]),
            ]);
            assembly.accept(&plain(json!({}))).unwrap();
            let action = assembly.pending().unwrap();
            let mate = &action["response_schema"]["properties"]["mates"]["properties"]["base"];
            assert_eq!(mate["additionalProperties"], false);
            assert_eq!(mate["required"], json!(["parent_face"]));
            assert_eq!(mate["properties"]["roll_deg"]["type"], "number");
            assert!(mate["properties"].get("quarter_turns").is_none());
            assert!(!action["instructions"]
                .as_str()
                .unwrap()
                .contains("quarter_turns"));
            assembly.accept(&plain(json!({"base":rotation}))).unwrap()["pose"].clone()
        };
        let legacy = mount(json!({"parent_face":"top","quarter_turns":1}));
        assert!(legacy.is_object());
        assert_eq!(legacy, mount(json!({"parent_face":"top","roll_deg":90.0})));
    }

    #[test]
    fn continuous_roll_chains_on_a_side_and_keeps_cut_material() {
        let mut a = scene(vec![
            part("base", [100., 100., 20.], &[]),
            part("block", [40., 30., 40.], &["base"]),
            part("lug", [12., 8., 3.], &["block"]),
        ]);
        a.accept(&plain(json!({}))).unwrap();
        assert_eq!(
            a.pending().unwrap()["response_schema"]["properties"]["mates"]["properties"]["base"]
                ["properties"]["roll_deg"]["type"],
            "number"
        );
        assert!(a
            .accept(&plain(
                json!({"base":{"parent_face":"top","quarter_turns":1,"roll_deg":31.25}})
            ))
            .is_err());
        let mounted=a.accept(&json!({"mates":{"base":{"parent_face":"top","roll_deg":31.25}},"features":[{"kind":"through","width_mm":10,"height_mm":10}]})).unwrap();
        assert!((mounted["contact_area_mm2"]["base"].as_f64().unwrap() - 1100.).abs() < EPS);
        let lug = a
            .accept(&plain(
                json!({"block":{"parent_face":"right","roll_deg":-23.75}}),
            ))
            .unwrap();
        let (s, c) = 31.25_f64.to_radians().sin_cos();
        let (t, r) = (-23.75_f64).to_radians().sin_cos();
        let expected = [[-s * r, c * r, t], [s * t, -c * t, r], [c, s, 0.]];
        let pose = a.bodies[2].pose;
        for (actual, want) in pose
            .axes
            .into_iter()
            .flatten()
            .zip(expected.into_iter().flatten())
        {
            assert!((actual - want).abs() < 1e-12);
        }
        assert!((lug["contact_area_mm2"]["block"].as_f64().unwrap() - 96.).abs() < EPS);
        let (xml, report) = a.rotary_model().unwrap();
        assert!(xml.contains("xyaxes="));
        assert_eq!(report["parts"][2]["volume_mm3"], 288.);
        let files = (0..3).map(|i| a.step(i).unwrap()).collect::<Vec<_>>();
        let step = a.assemble(&files).unwrap();
        assert!(step.contains(&format!("{c:.16E}")) || step.contains(&format!("{s:.16E}")));
    }

    #[test]
    fn free_roll_clears_posts_only_off_axis() {
        let mut a = scene(vec![
            part("base", [100., 100., 5.], &[]),
            part("east", [4., 4., 10.], &["base"]),
            part("north", [4., 4., 10.], &["base"]),
            part("bar", [40., 4., 6.], &["base"]),
        ]);
        a.accept(&plain(json!({}))).unwrap();
        for offset in [[12, 0], [0, 12]] {
            a.accept(&plain(
                json!({"base":{"parent_face":"top","offset_mm":offset}}),
            ))
            .unwrap();
        }
        for angle in [0., 5., 90., 180., 270.] {
            assert!(a
                .accept(&plain(
                    json!({"base":{"parent_face":"top","roll_deg":angle}})
                ))
                .unwrap_err()
                .contains("Interference"));
        }
        a.accept(&plain(json!({"base":{"parent_face":"top"}})))
            .unwrap();
        assert!((a.bodies[3].pose.axes[0][0] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    }

    #[test]
    fn two_unlocked_faces_determine_a_non_cardinal_angle() {
        let (s, c) = 27.345_f64.to_radians().sin_cos();
        for parents in [["base", "wall"], ["wall", "base"]] {
            let mut a = scene(vec![
                part("base", [100., 100., 5.], &[]),
                part("wall", [10., 30., 10.], &["base"]),
                part("block", [20., 10., 10.], &parents),
            ]);
            a.accept(&plain(json!({}))).unwrap();
            a.accept(&plain(json!({"base":{"parent_face":"top",
                "offset_mm":[15.*c,15.*s],"roll_deg":27.345}})))
                .unwrap();
            let result = a
                .accept(&plain(json!({
                    "base":{"parent_face":"top"},
                    "wall":{"parent_face":"left","child_face":"right"}
                })))
                .unwrap();
            let axis = a.bodies[2].pose.axes[0];
            assert!((axis[0] - c).abs() < 1e-8 && (axis[1] - s).abs() < 1e-8);
            assert!((result["contact_area_mm2"]["wall"].as_f64().unwrap() - 100.).abs() < 1e-4);
        }
    }

    #[test]
    fn secondary_support_drives_roll_and_conflicts_are_atomic() {
        let mut a = scene(vec![
            part("root", [120., 100., 5.], &[]),
            part("a", [10., 10., 10.], &["root"]),
            part("b", [10., 10., 10.], &["root"]),
            part("bar", [60., 40., 4.], &["a", "b"]),
        ]);
        a.accept(&plain(json!({}))).unwrap();
        for x in [-15, 15] {
            a.accept(&plain(
                json!({"root":{"parent_face":"top","offset_mm":[x,0]}}),
            ))
            .unwrap();
        }
        let previous = a.step(2).unwrap();
        let mut proposal = plain(
            json!({"a":{"parent_face":"top","offset_mm":[15,0],"roll_deg":-14.5},"b":{"parent_face":"top","offset_mm":[-15,0],"roll_deg":14.5}}),
        );
        assert!(a.accept(&proposal).unwrap_err().contains("Contradictory"));
        assert_eq!(previous, a.step(2).unwrap());
        proposal["mates"]["a"]
            .as_object_mut()
            .unwrap()
            .remove("roll_deg");
        a.accept(&proposal).unwrap();
        assert!((a.bodies[3].pose.axes[0][1] - 14.5_f64.to_radians().sin()).abs() < 1e-12);
    }

    #[test]
    fn grid_cut_retries_without_replacing_preceding_geometry() {
        let mut a = scene(vec![
            part("base", [160., 160., 10.], &[]),
            part("rack", [80., 80., 10.], &["base"]),
        ]);
        a.sources[1] = "4 by 4 grid of pockets".into();
        a.accept(&plain(json!({}))).unwrap();
        let first = a.step(0).unwrap();
        let mut proposal = json!({"mates":{"base":{"parent_face":"top"}},"features":[
            {"kind":"pocket","width_mm":20,"height_mm":10,"depth_mm":6,"grid":{"columns":4,"rows":4}}]});
        assert!(a.accept(&proposal).is_err());
        proposal["features"][0]["width_mm"] = json!(10);
        proposal["features"][0]["grid"]["rows"] = json!(100);
        assert!(a.accept(&proposal).is_err());
        proposal["features"][0]["grid"]["rows"] = json!(4);
        let record = a.accept(&proposal).unwrap();
        assert_eq!(record["features"].as_array().unwrap().len(), 16);
        assert_eq!(record["features"][15]["offset_mm"], json!([30., 30.]));
        assert_eq!(record["volume_mm3"], 54400.);
        assert_eq!(first, a.step(0).unwrap());
        let step = a.assemble(&[first, a.step(1).unwrap()]).unwrap();
        let mut ids = std::collections::BTreeSet::new();
        for line in step.lines().filter(|s| s.starts_with('#')) {
            assert!(ids.insert(line.split_once('=').unwrap().0));
        }
        assert_eq!(step.matches("=MANIFOLD_SOLID_BREP(").count(), 2);
    }

    #[test]
    fn xyc_checks_the_full_sweep_before_publishing_either_model() {
        // At 45 degrees the rounded square reaches its widest projection.
        let diameter = 2. * (32. * std::f64::consts::SQRT_2 + 8.);
        for (width, radius, fits) in [
            (90., 0., false),
            (90., 40., true),
            (110., 8., true),
            (90., 8., false),
            (diameter, 8., true),
            (diameter - 5e-8, 8., true), // Within both builders' length tolerances.
            (diameter - 2e-6, 8., false), // Outside both tolerances.
        ] {
            let mut a = scene(vec![
                part("bed", [360., 220., 20.], &[]),
                part("x", [200., 200., 20.], &["bed"]),
                part("y", [180., width, 20.], &["x"]),
                part("table", [80., 80., 15.], &["y"]),
            ]);
            a.accept(&plain(json!({}))).unwrap();
            for parent in ["bed", "x"] {
                a.accept(&plain(json!({(parent):{"parent_face":"top"}})))
                    .unwrap();
            }
            let mut table = plain(json!({"y":{"parent_face":"top"}}));
            if radius == 40. {
                a.sources[3] = "circular plate".into();
                table["profile"] = json!({"diameter_mm":80});
            } else if radius > 0. {
                a.sources[3] = "rounded plate".into();
                table["profile"] = json!({"corner_radius_mm":radius});
            }
            a.accept(&table).expect("table fits at rest");

            // Profiled stock cannot be imported directly into Workbench.
            let mut nodes = vec![];
            for (i, component) in a.parts.iter().enumerate() {
                let [w, h, t] = component.dimensions_mm;
                let id = 2 * i + 1;
                let sketch = if i == 3 && radius == 40. {
                    json!({"kind":"circle","x":0,"y":0,"radius":40})
                } else {
                    json!({"kind":"rectangle","x":0,"y":0,"width":w,"height":h})
                };
                nodes.push(json!({"id":id,"feature":sketch}));
                nodes.push(json!({"id":id+1,"name":component.id,"material":"steel",
                    "feature":{"kind":"extrude","profile":id,"height":t},"pose":{"z":20*i}}));
            }
            if radius > 0. && radius < 40. {
                nodes.push(
                    json!({"id":9,"feature":{"kind":"fillet","body":8,"corner":0,"radius":radius}}),
                );
            }
            let mut doc = crate::workbench::Design::default();
            doc.edit(0, &json!({"op":"load","nodes":nodes}).to_string(), false)
                .unwrap();

            let guided = a.motion_model(Motion::Xyc);
            let workbench = doc.machine("xyc");
            let case = format!("support {width} mm, corner {radius} mm");
            if fits {
                let (xml, report) = guided.expect(&case);
                assert!(xml.contains("joint_yaw"));
                assert_eq!(report["axes"][2]["limit"], 100.);
                workbench.expect(&case);
            } else {
                assert_eq!(
                    guided.err().as_deref(),
                    Some("Rotary swept diameter exceeds supporting face"),
                    "{case}"
                );
                assert_eq!(
                    workbench.err().as_deref(),
                    Some("Rotary sweep exceeds support"),
                    "{case}"
                );
            }
        }
    }

    #[test]
    fn orthogonal_slides_carry_only_their_descendants() {
        let stage = |table: f64| {
            let mut a = scene(vec![
                part("bed", [360., 220., 20.], &[]),
                part("x", [200., 200., 20.], &["bed"]),
                part("y", [180., 120., 20.], &["x"]),
                part("table", [table, 80., 15.], &["y"]),
            ]);
            a.accept(&plain(json!({}))).unwrap();
            for parent in ["bed", "x", "y"] {
                a.accept(&plain(json!({(parent):{"parent_face":"top"}})))
                    .unwrap();
            }
            a
        };
        let a = stage(80.);
        let (xml, r) = a.motion_model(Motion::Xyc).unwrap();
        assert_eq!(xml.matches("<joint ").count(), 3);
        assert_eq!(r["axes"][0]["limit"], 72.);
        assert_eq!(r["axes"][1]["limit"], 36.);
        let delta = r["axes"][0]["moving_mass_kg"].as_f64().unwrap()
            - r["axes"][1]["moving_mass_kg"].as_f64().unwrap();
        assert!((delta - r["parts"][1]["mass_kg"].as_f64().unwrap()).abs() < 1e-10);
        let (xml, xy) = a.motion_model(Motion::Xy).unwrap();
        assert!(!xml.contains("hinge"));
        assert_eq!(xy["axes"].as_array().unwrap().len(), 2);
        assert!(stage(100.)
            .motion_model(Motion::Xyc)
            .unwrap_err()
            .contains("swept diameter"));
    }

    #[test]
    fn stage_uses_moving_mass_and_rejects_side_mounts() {
        let mut a = scene(vec![
            part("bed", [200., 100., 10.], &[]),
            part("table", [80., 60., 20.], &["bed"]),
        ]);
        a.accept(&plain(json!({}))).unwrap();
        a.accept(&plain(json!({"bed":{"parent_face":"top"}})))
            .unwrap();
        let (xml, r) = a.motion_model(Motion::Linear).unwrap();
        assert!(xml.contains("type=\"slide\""));
        assert_eq!(r["travel_limit"], 54.);
        assert!((r["moving_mass_kg"].as_f64().unwrap() - 0.7536).abs() < 1e-9);
        let (xml, r) = a.motion_model(Motion::Index).unwrap();
        assert!(xml.contains("type=\"hinge\""));
        assert!(
            r["moving_inertia_z_kg_m2"].as_f64().unwrap() < r["inertia_z_kg_m2"].as_f64().unwrap()
        );
        let mut side = scene(vec![
            part("bed", [200., 100., 10.], &[]),
            part("table", [80., 60., 20.], &["bed"]),
        ]);
        side.accept(&plain(json!({}))).unwrap();
        side.accept(&plain(json!({"bed":{"parent_face":"front"}})))
            .unwrap();
        assert!(side.motion_model(Motion::Linear).is_err());
    }

    #[test]
    fn rotary_inertia_uses_net_material_and_the_spindle_offset() {
        let mut a = scene(vec![
            part("root", [100., 80., 10.], &[]),
            part("side", [30., 8., 4.], &["root"]),
        ]);
        a.accept(&json!({"mates":{}, "features":[{"kind":"through",
            "width_mm":20, "height_mm":10, "offset_mm":[25,0]}]}))
            .unwrap();
        assert!(a.rotary_model().is_err());
        a.accept(&plain(
            json!({"root":{"parent_face":"right","quarter_turns":0}}),
        ))
        .unwrap();
        let (_, report) = a.rotary_model().unwrap();
        // Independent parallel-axis calculation in mm, then convert to kg m².
        let moment = |w: f64, h: f64, t: f64, x: f64| w * h * t * ((w * w + h * h) / 12. + x * x);
        let expected = (moment(100., 80., 10., 0.) - moment(20., 10., 10., 25.)
            + moment(4., 30., 8., 52.))
            * 7850e-15;
        assert!((report["inertia_z_kg_m2"].as_f64().unwrap() - expected).abs() < 1e-14);
        assert_eq!(report["parts"][0]["cells"], 4);
        a.parts[1].material = "unknown".into();
        assert!(a.rotary_model().unwrap_err().contains("density"));
    }

    #[test]
    fn rotations_are_proper_and_chain_in_local_coordinates() {
        let mut a = scene(vec![
            part("root", [50., 40., 10.], &[]),
            part("wall", [30., 8., 5.], &["root"]),
            part("cap", [20., 6., 2.], &["wall"]),
        ]);
        a.accept(&plain(json!({}))).unwrap();
        let mut rotations = vec![];
        for face in FACES {
            let mate = Mate {
                parent_face: face,
                child_face: Face::Bottom,
                offset_mm: [0.; 2],
                quarter_turns: None,
                roll_deg: None,
            };
            for turn in 0..4 {
                let pose = mate.solve(
                    &a.bodies[0],
                    a.parts[1].dimensions_mm,
                    90. * f64::from(turn),
                );
                assert_eq!(cross(pose.axes[0], pose.axes[1]), pose.axes[2]);
                assert!(!rotations.contains(&pose.axes));
                rotations.push(pose.axes);
            }
        }
        a.accept(&plain(json!({"root":{"parent_face":"right"}})))
            .unwrap();
        a.accept(&plain(json!({"wall":{"parent_face":"top"}})))
            .unwrap();
        assert_eq!(a.bodies[2].pose.axes, [Y, Z, X]);
        assert_eq!(a.bodies[2].pose.origin_mm, [55., 10., 2.]);
    }

    #[test]
    fn bridge_needs_two_consistent_supports_and_preserves_accepted_siblings() {
        let mut a = scene(vec![
            part("root", [100., 50., 8.], &[]),
            part("a", [10., 10., 10.], &["root"]),
            part("b", [10., 10., 10.], &["root"]),
            part("bridge", [60., 20., 2.], &["a", "b"]),
        ]);
        a.accept(&plain(json!({}))).unwrap();
        let support = |dx: f64| plain(json!({"root":{"parent_face":"top","offset_mm":[dx,0]}}));
        a.accept(&support(-20.)).unwrap();
        let first = a.step(1).unwrap();
        assert!(a
            .accept(&support(-20.))
            .unwrap_err()
            .contains("Interference"));
        a.accept(&support(20.)).unwrap();
        let bridge = |dx: f64| {
            plain(json!({"a":{"parent_face":"top","offset_mm":[20,0]},
            "b":{"parent_face":"top","offset_mm":[dx,0]}}))
        };
        assert!(a.accept(&bridge(-19.)).is_err());
        let record = a.accept(&bridge(-20.)).unwrap();
        assert_eq!(record["contact_area_mm2"], json!({"a":100.0,"b":100.0}));
        assert_eq!(a.step(1).unwrap(), first);
    }

    #[test]
    fn subtract_actual_openings_from_contact_and_check_net_volume() {
        let mut a = scene(vec![
            part("root", [40., 40., 5.], &[]),
            part("lid", [40., 40., 1.], &["root"]),
        ]);
        let mut cuts = json!({"mates":{},"features":[
            {"kind":"pocket","width_mm":8,"height_mm":6,"depth_mm":2,"offset_mm":[-8,0]},
            {"kind":"through","width_mm":10,"height_mm":10,"offset_mm":[-8,0]}]});
        assert!(a.accept(&cuts).is_err());
        cuts["features"][1]["offset_mm"] = json!([8, 0]);
        assert_eq!(a.accept(&cuts).unwrap()["volume_mm3"], 7404.);
        let step = a.step(0).unwrap();
        assert_eq!(step.matches("FACE_BOUND(").count(), 3);
        let lid = a
            .accept(&plain(json!({"root":{"parent_face":"top"}})))
            .unwrap();
        assert_eq!(lid["contact_area_mm2"]["root"], 1452.);
    }
    #[test]
    fn free_roll_avoids_a_sibling_but_locked_roll_fails() {
        let mut a = scene(vec![
            part("root", [100., 100., 10.], &[]),
            part("post", [8., 8., 10.], &["root"]),
            part("bar", [30., 6., 10.], &["root"]),
        ]);
        a.accept(&plain(json!({}))).unwrap();
        a.accept(&plain(
            json!({"root":{"parent_face":"top","offset_mm":[12,0]}}),
        ))
        .unwrap();
        let bad = plain(json!({"root":{"parent_face":"top","quarter_turns":0}}));
        assert!(a.accept(&bad).unwrap_err().contains("Interference"));
        a.accept(&plain(json!({"root":{"parent_face":"top"}})))
            .unwrap();
        assert_eq!(a.bodies[2].pose.axes[0], Y);
    }

    #[test]
    fn a_part_above_a_void_has_no_material_contact() {
        let mut a = scene(vec![
            part("root", [60., 50., 4.], &[]),
            part("plug", [10., 10., 4.], &["root"]),
        ]);
        a.accept(&json!({"features":[{"kind":"through","width_mm":20,"height_mm":20}],"mates":{}}))
            .unwrap();
        let on_void = plain(json!({"root":{"parent_face":"top"}}));
        assert!(a.accept(&on_void).unwrap_err().contains("No solid contact"));
        a.parts[1].assumptions = json!({"proposed":{"mount_width_mm":9}});
        // Only 7 mm of the original X span contacts the root. A quarter
        // turn lets the local width run along the 10 mm contact dimension.
        let fixed =
            plain(json!({"root":{"parent_face":"top","offset_mm":[12,0],"quarter_turns":0}}));
        assert!(a.accept(&fixed).unwrap_err().contains("span"));
        let free = plain(json!({"root":{"parent_face":"top","offset_mm":[12,0]}}));
        a.accept(&free).unwrap();
        assert_eq!(a.bodies[1].pose.axes[0], Y);
    }
}
