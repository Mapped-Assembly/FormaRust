//! Compile bounded, complete position vectors from the declared resources.
//! Each vector is authorized at bind time and again when the action starts.
use super::*;
use sensors::Route;
use std::cmp::Reverse;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub owner: String,
    pub dwell_s: f64,
    pub minimum_n: f64,
    pub tolerance_mm: f64,
    pub max_speed_m_s: f64,
    pub inventory: Value,
    pub transport: Option<Transport>,
    pub separation: Option<Separation>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Transport {
    pub operator: String,
    pub tool: String,
    shuttle_axis: String,
    reach_axis: String,
    fork_axis: String,
    pick_mm: f64,
    place_mm: f64,
    lift_mm: f64,
    rise_mm: f64,
    gate_axis: String,
    clear_mm: f64,
    pub loads: Vec<Pallet>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pallet {
    pub lot: String,
    pub quantity: u64,
    pub material: String,
    unit_mass_mg: u64,
    tare_mg: u64,
    priority: i64,
    pub arrival: u64,
    payload: String,
    feed_axis: String,
    feed_mm: f64,
    index_mm: f64,
    source: String,
    dock: String,
    bay: String,
    pub delivery: String,
    pub destination: String,
    origin_mm: Point,
    dock_mm: Point,
    bay_mm: Point,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Separation {
    pub tool: String,
    clamp_axis: String,
    clamp_mm: f64,
    shoe: String,
    gate_axis: String,
    clear_mm: f64,
    pub lot: String,
    pub competitors: [String; 2],
    pub sections: [Section; 3],
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Section {
    pub product: String,
    pub quantity: u64,
    pub remainder: Option<String>,
    payload: String,
    source: String,
    origin_mm: Point,
    drives: [Drive; 2],
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Drive {
    operator: String,
    axis: String,
    travel_mm: f64,
    support: String,
    destination_mm: Point,
}

#[derive(Clone)]
pub(super) struct Step {
    pub phase: Phase,
    pub lane: usize,
    pub feed: Vec<usize>,
    pub goal: Map,
}

impl Step {
    fn new(phase: Phase, lane: usize, goal: &Map) -> Self {
        Self {
            phase,
            lane,
            goal: goal.clone(),
            feed: vec![],
        }
    }
}

type Compiled = (Vec<Step>, Vec<Load>, Option<Sensor>);

impl Plan {
    pub fn gate(&self) -> (&str, f64) {
        if let Some(t) = &self.transport {
            (&t.gate_axis, t.clear_mm)
        } else {
            let s = self.separation.as_ref().unwrap();
            (&s.gate_axis, s.clear_mm)
        }
    }

    pub fn compile<'a>(
        &self,
        f: &Feedback,
        body: &impl Fn(&str) -> Result<&'a str, Error>,
        axes: &[Value],
    ) -> Result<Compiled, Error> {
        let home: Map = axes
            .iter()
            .map(|a| Ok((a["axis"].as_str().ok_or_else(invalid)?.to_owned(), 0.)))
            .collect::<Result<_, Error>>()?;
        match (&self.transport, &self.separation) {
            (Some(t), None)
                if !t.loads.is_empty()
                    && t.loads.len() <= 16
                    && home.len() == 4 + t.loads.len() =>
            {
                let slots = self.inventory["warehouse"]["receiving_slots"]
                    .as_u64()
                    .ok_or_else(invalid)? as usize;
                if slots == 0
                    || slots > 16
                    || t.pick_mm <= 0.
                    || t.place_mm <= t.pick_mm
                    || t.clear_mm <= 0.
                    || t.rise_mm <= self.tolerance_mm
                    || t.lift_mm <= t.rise_mm + self.tolerance_mm
                {
                    return Err(invalid());
                }
                let mut loads = vec![];
                let mut lots = BTreeSet::new();
                let mut deliveries = BTreeSet::new();
                let fork = body(&t.fork_axis)?;
                let at = point(f, fork)?;
                for b in &t.loads {
                    for id in [&b.lot, &b.material, &b.delivery, &b.destination] {
                        identifier(id, "routing")?;
                    }
                    let pose = |reach: f64| {
                        [
                            at[0] + b.index_mm,
                            at[1] + reach,
                            at[2] + t.lift_mm - t.rise_mm,
                        ]
                    };
                    if !lots.insert(&b.lot)
                        || !deliveries.insert(&b.delivery)
                        || b.quantity == 0
                        || b.unit_mass_mg == 0
                        || b.tare_mg == 0
                        || b.feed_mm <= 0.
                        || b.origin_mm[1] + 2. * self.tolerance_mm >= b.dock_mm[1]
                        || distance(pose(t.pick_mm), b.dock_mm) > self.tolerance_mm
                        || distance(pose(t.place_mm), b.bay_mm) > self.tolerance_mm
                    {
                        return Err(invalid());
                    }
                    loads.push(Load::bind(
                        f,
                        self.tolerance_mm,
                        body(&t.gate_axis)?,
                        Route {
                            payload: &b.payload,
                            lot: &b.lot,
                            operator: &t.operator,
                            source: (&b.source, b.origin_mm),
                            output: (&b.bay, b.bay_mm),
                            drive_axis: &t.reach_axis,
                            driver: fork,
                            inlet: Some((&b.dock, b.dock_mm, body(&b.feed_axis)?, t.rise_mm)),
                            opposing: None,
                        },
                    )?);
                }
                Ok((t.schedule(&home, slots), loads, None))
            }
            (None, Some(s)) if home.len() == 8 => {
                let clamp = Sensor::bind(f, body(&s.clamp_axis)?, &s.shoe)?;
                if s.competitors[0] == s.competitors[1] || s.clamp_mm <= 0. || s.clear_mm <= 0. {
                    return Err(invalid());
                }
                let mut steps = vec![Step::new(Stage, 0, &home)];
                let mut loads = vec![];
                let mut ids = BTreeSet::from([&s.lot]);
                for (i, b) in s.sections.iter().enumerate() {
                    if b.quantity == 0 || (i < 2) != b.remainder.is_some() {
                        return Err(invalid());
                    }
                    for id in std::iter::once(&b.product).chain(&b.remainder) {
                        identifier(id, "routing")?;
                        if !ids.insert(id) {
                            return Err(invalid());
                        }
                    }
                    let actor = &s.competitors[usize::from(i == 2)];
                    let driver = |id: &str| {
                        b.drives
                            .iter()
                            .find(|d| d.operator == id)
                            .ok_or_else(invalid)
                    };
                    let d = driver(actor)?;
                    let other = driver(&s.competitors[usize::from(i != 2)])?;
                    if d.travel_mm <= 0.
                        || other.travel_mm <= 0.
                        || (d.destination_mm[0] - b.origin_mm[0])
                            * (other.destination_mm[0] - b.origin_mm[0])
                            >= 0.
                    {
                        return Err(invalid());
                    }
                    loads.push(Load::bind(
                        f,
                        self.tolerance_mm,
                        body(&s.gate_axis)?,
                        Route {
                            payload: &b.payload,
                            lot: &b.product,
                            operator: actor,
                            source: (&b.source, b.origin_mm),
                            output: (&d.support, d.destination_mm),
                            drive_axis: &d.axis,
                            driver: body(&d.axis)?,
                            inlet: None,
                            opposing: Some(body(&other.axis)?),
                        },
                    )?);
                    let mut grip = home.clone();
                    grip.insert(s.clamp_axis.clone(), s.clamp_mm);
                    let mut push = grip.clone();
                    push.insert(d.axis.clone(), d.travel_mm);
                    for (phase, goal) in [
                        (Clamp, &grip),
                        (Push, &push),
                        (Withdraw, &grip),
                        (Reset, &home),
                    ] {
                        steps.push(Step::new(phase, i, goal));
                    }
                }
                Ok((steps, loads, Some(clamp)))
            }
            _ => Err(invalid()),
        }
    }
}

impl Transport {
    // Arrival order fills the finite dock. The highest-priority admitted
    // pallet gets the single fork next, with deterministic tie breaking.
    fn schedule(&self, home: &Map, slots: usize) -> Vec<Step> {
        let mut queue: Vec<_> = (0..self.loads.len()).collect();
        let key = |i: usize| {
            let b = &self.loads[i];
            (b.arrival, &b.lot)
        };
        queue.sort_by_key(|&i| key(i));
        let mut steps = vec![Step::new(Stage, queue[0], home)];
        let mut dock = Vec::new();
        let mut idle = home.clone();
        while !queue.is_empty() || !dock.is_empty() {
            let feed: Vec<_> = queue
                .drain(..(slots - dock.len()).min(queue.len()))
                .collect();
            dock.extend_from_slice(&feed);
            dock.sort_by_key(|&i| (Reverse(self.loads[i].priority), key(i)));
            let lane = dock.remove(0);
            if !feed.is_empty() {
                let mut infeed = idle.clone();
                for &i in &feed {
                    let b = &self.loads[i];
                    infeed.insert(b.feed_axis.clone(), b.feed_mm);
                }
                for (phase, goal) in [(Feed, &infeed), (Release, &idle)] {
                    steps.push(Step {
                        feed: feed.clone(),
                        ..Step::new(phase, lane, goal)
                    });
                }
            }
            idle.insert(self.shuttle_axis.clone(), self.loads[lane].index_mm);
            for phase in [Index, Approach, Lift, Carry, Seat, Withdraw] {
                let mut step = Step::new(phase, lane, &idle);
                let y = match phase {
                    Approach | Lift => self.pick_mm,
                    Carry | Seat => self.place_mm,
                    _ => 0.,
                };
                step.goal.insert(self.reach_axis.clone(), y);
                if matches!(phase, Lift | Carry) {
                    step.goal.insert(self.fork_axis.clone(), self.lift_mm);
                }
                steps.push(step);
            }
        }
        steps
    }
}
