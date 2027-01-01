//! Translate each serial lot join into pick-and-place cycles. Every source
//! is unstacked from its measured top. The destination is either empty or
//! the first input stack, never an unrelated lot or a reserved tool.
use super::*;

type Cell = [f64; 2];
type Layout = BTreeMap<String, (Cell, Vec<String>)>;
const SIZE: f64 = 30.;
const WEIGHT: f64 = 0.025 * 9.81;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    floor: String,
    left: String,
    right: String,
    height_mm: f64,
    gap_mm: f64,
    close_mm: f64,
    units: Vec<Unit>,
    batches: Vec<Batch>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unit {
    body: String,
    resource: String,
    cell_mm: Cell,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    operation: String,
    inputs: Vec<String>,
    output: String,
    target_mm: Cell,
}

#[derive(Clone)]
struct Support {
    body: String,
    below: String,
    goal: Point,
    expected: f64,
    contact: Pair,
    left: Pair,
    right: Pair,
}

#[derive(Clone, Default, Serialize)]
struct Reading {
    body: String,
    position_mm: Point,
    goal_mm: Point,
    support: String,
    support_n: f64,
    expected_n: f64,
    left_n: f64,
    right_n: f64,
    speed_m_s: f64,
    angular_speed_rad_s: f64,
}

#[derive(Clone)]
struct Move {
    payload: String,
    from: Point,
    to: Point,
    stacks: Vec<Support>,
}

#[derive(Clone, Default, Serialize)]
struct Evidence {
    #[serde(skip)]
    lane: usize,
    source_z_mm: f64,
    payload: String,
    position_mm: Point,
    left_n: f64,
    right_n: f64,
    lift_ticks: u64,
    settle_ticks: u64,
    minimum_grip_n: Option<f64>,
    #[serde(skip)]
    continuous: u64,
    #[serde(skip)]
    lost: bool,
    #[serde(skip)]
    released: bool,
}

#[derive(Clone)]
pub(super) struct Gantry {
    moves: Vec<Move>,
    reads: Vec<Reading>,
    evidence: Evidence,
    height: f64,
    required: u64,
}

fn top([x, y]: Cell, level: usize) -> Point {
    [x, y, SIZE * (level as f64 + 0.5)]
}

fn vacant(layout: &Layout, cell: Cell) -> bool {
    layout
        .values()
        .all(|(xy, _)| (xy[0] - cell[0]).abs() >= SIZE || (xy[1] - cell[1]).abs() >= SIZE)
}

impl Plan {
    pub(super) fn open(&self, book: &mut Book) -> Result<(), Error> {
        if !(1..=12).contains(&self.units.len())
            || !(1..=16).contains(&self.batches.len())
            || self.left == self.right
            || self.height_mm <= SIZE
            || self.close_mm <= 0.
            || !(0.0..=4.).contains(&self.gap_mm)
        {
            return Err(invalid());
        }
        for unit in &self.units {
            book.open(&unit.body, &unit.resource, vec![unit.body.clone()])?;
        }
        Ok(())
    }

    fn supports(&self, f: &Feedback, layout: &Layout) -> Result<Vec<Support>, Error> {
        let mut witnesses = vec![];
        for (cell, bodies) in layout.values() {
            let mut below = &self.floor;
            for (i, body) in bodies.iter().enumerate() {
                witnesses.push(Support {
                    body: body.clone(),
                    below: below.clone(),
                    goal: top(*cell, i),
                    expected: WEIGHT * (bodies.len() - i) as f64,
                    contact: Pair::bind(f, body, below)?,
                    left: Pair::bind(f, body, &self.left)?,
                    right: Pair::bind(f, body, &self.right)?,
                });
                below = body;
            }
        }
        if witnesses.len() != self.units.len() {
            return Err(invalid());
        }
        Ok(witnesses)
    }

    pub(super) fn compile(
        &self,
        f: &Feedback,
        order: &mut Order,
        book: &mut Book,
        steps: &mut Vec<Step>,
        dt: f64,
    ) -> Result<Gantry, Error> {
        let mut layout = Layout::new();
        for u in &self.units {
            if !vacant(&layout, u.cell_mm) || distance(point(f, &u.body)?, top(u.cell_mm, 0)) >= 5.
            {
                return Err(invalid());
            }
            layout.insert(u.body.clone(), (u.cell_mm, vec![u.body.clone()]));
        }
        let mut moves = vec![Move {
            payload: String::new(),
            from: [0.; 3],
            to: [0.; 3],
            stacks: self.supports(f, &layout)?,
        }];
        steps.push(Step {
            position: goal([0., 0.], 0., 0.),
            phase: "home",
            lane: 0,
            commit: false,
        });
        for batch in &self.batches {
            book.propose(order, &batch.operation, &batch.inputs, &batch.output, None)?;
            let target = batch.target_mm;
            let mut sources = batch.inputs.iter();
            if batch.inputs.len() > 1 {
                let base = layout.remove(sources.next().unwrap()).ok_or_else(invalid)?;
                if target != base.0 {
                    return Err(invalid());
                }
                layout.insert(batch.output.clone(), base);
            } else {
                if !vacant(&layout, target) {
                    return Err(invalid());
                }
                layout.insert(batch.output.clone(), (target, vec![]));
            }
            for source in sources {
                while let Some((cell, stack)) = layout.get_mut(source) {
                    let Some(payload) = stack.pop() else { break };
                    let cell = *cell;
                    let from = top(cell, stack.len());
                    let destination = &mut layout.get_mut(&batch.output).unwrap().1;
                    let to = top(target, destination.len());
                    if self.height_mm < from[2].max(to[2]) + 35. || moves.len() >= 32 {
                        return Err(invalid());
                    }
                    destination.push(payload.clone());
                    let lane = moves.len();
                    let close = self.close_mm;
                    let pick = self.height_mm - from[2];
                    let drop = self.height_mm - to[2] - self.gap_mm;
                    for (phase, position) in [
                        ("index", goal(cell, 0., 0.)),
                        ("descend", goal(cell, pick, 0.)),
                        ("grip", goal(cell, pick, close)),
                        ("lift", goal(cell, 0., close)),
                        ("carry", goal(target, 0., close)),
                        ("place", goal(target, drop, close)),
                        ("release", goal(target, drop, 0.)),
                        ("retract", goal(target, 0., 0.)),
                    ] {
                        steps.push(Step {
                            position,
                            phase,
                            lane,
                            commit: false,
                        });
                    }
                    moves.push(Move {
                        payload,
                        from,
                        to,
                        stacks: self.supports(f, &layout)?,
                    });
                }
                layout.remove(source).ok_or_else(invalid)?;
            }
            if layout[&batch.output].1 != book.lots[&batch.output].bodies {
                return Err(invalid());
            }
            steps.last_mut().unwrap().commit = true;
        }
        if !(0.00001..=0.02).contains(&dt) {
            return Err(invalid());
        }
        Ok(Gantry {
            moves,
            reads: vec![Reading::default(); self.units.len()],
            evidence: Evidence::default(),
            height: self.height_mm,
            required: (0.5 / dt).ceil() as u64 + 1,
        })
    }
}

fn goal([x, y]: Cell, z: f64, jaws: f64) -> Map {
    [
        ("axis-x", x),
        ("axis-y", y),
        ("axis-z", z),
        ("axis-left", jaws),
        ("axis-right", jaws),
    ]
    .into_iter()
    .map(|(key, v)| (key.into(), v))
    .collect()
}

impl Reading {
    fn update(&mut self, f: &Feedback, s: &Support) -> Result<bool, Error> {
        self.body.clone_from(&s.body);
        self.support.clone_from(&s.below);
        self.goal_mm = s.goal;
        self.position_mm = point(f, &s.body)?;
        self.left_n = s.left.force(f)?;
        self.right_n = s.right.force(f)?;
        self.support_n = s.contact.force(f)?;
        self.expected_n = s.expected;
        let speed = |k: &str| observed(f, &format!("body:{}:{k}", s.body)).ok_or_else(invalid);
        self.speed_m_s = speed("linear_speed_m_s")?;
        self.angular_speed_rad_s = speed("angular_speed_rad_s")?;
        Ok(distance(self.position_mm, s.goal) < 5.
            && self.speed_m_s < 0.01
            && self.angular_speed_rad_s < 0.1
            && self.left_n.max(self.right_n) < 0.01
            && (self.support_n - s.expected).abs() < 0.02)
    }
}

impl Gantry {
    pub(super) fn observe(
        &mut self,
        step: &Step,
        f: &Feedback,
    ) -> Result<Option<&'static str>, Error> {
        let mv = &self.moves[step.lane];
        let m = &mut self.evidence;
        if step.lane != m.lane {
            *m = Evidence {
                lane: step.lane,
                source_z_mm: point(f, &mv.payload)?[2],
                payload: mv.payload.clone(),
                ..Default::default()
            };
        }
        let mut settled = true;
        for (s, r) in mv.stacks.iter().zip(&mut self.reads) {
            settled &= r.update(f, s)?;
            if s.body == mv.payload {
                m.position_mm = r.position_mm;
                m.left_n = r.left_n;
                m.right_n = r.right_n;
            } else if step.phase != "home"
                && (r.left_n.max(r.right_n) >= 0.01
                    || distance(r.position_mm, r.goal_mm) >= 5.
                    || r.support_n <= 0.)
            {
                m.lost = true;
            }
        }
        let grip = m.left_n.min(m.right_n);
        let held = grip >= 0.01;
        if matches!(step.phase, "lift" | "carry" | "place") {
            m.minimum_grip_n = Some(m.minimum_grip_n.map_or(grip, |n| n.min(grip)));
            m.lost |= !held;
            m.continuous = if held && m.position_mm[2] >= m.source_z_mm + 35. {
                m.continuous + 1
            } else {
                0
            };
            m.lift_ticks = m.lift_ticks.max(m.continuous);
        }
        if matches!(step.phase, "release" | "retract") {
            m.settle_ticks = if settled { m.settle_ticks + 1 } else { 0 };
            if m.released && !settled {
                m.lost = true;
            }
            m.released |= m.settle_ticks >= self.required;
        }
        let issue = match step.phase {
            "home" if !settled => Some("initial support"),
            _ if m.lost => Some("lost grip or displaced stock"),
            "grip" if !held || distance(m.position_mm, mv.from) >= 5. => Some("bilateral grip"),
            "lift" if m.position_mm[2] < m.source_z_mm + 35. => Some("lift clearance"),
            "lift" if distance(m.position_mm, [mv.from[0], mv.from[1], self.height]) >= 5. => {
                Some("lift alignment")
            }
            "carry" if distance(m.position_mm, [mv.to[0], mv.to[1], self.height]) >= 5. => {
                Some("travel alignment")
            }
            "carry" if m.lift_ticks < self.required => Some("lift dwell"),
            "place" if distance(m.position_mm, mv.to) >= 5. => Some("placement"),
            "release" if m.left_n.max(m.right_n) >= 0.01 => Some("jaw release"),
            "retract" if m.settle_ticks < self.required => Some("stack support"),
            _ => None,
        };
        Ok(issue)
    }

    pub(super) fn report(&self, step: &Step) -> Value {
        let mut row = json!(self.evidence);
        if matches!(step.phase, "home" | "retract") {
            row["stacks"] = json!(self.reads);
        }
        row["required_ticks"] = json!(self.required);
        row
    }
}
