//! Guided keyhole fasteners and a rotary tool with breakaway cores.
//! The real process would remove chips. Here each core stays a passive
//! body before, during and after it is separated from the stock.
use super::*;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    plate: String,
    bushing: String,
    press: String,
    feed: String,
    spindle: String,
    tray: String,
    bed: String,
    alignment_mm: f64,
    bore_mm: f64,
    lock_mm: f64,
    lift_mm: f64,
    dwell_s: f64,
    turns: u32,
    seat_mm: f64,
    lanes: Vec<Lane>,
    steps: Vec<Command>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lane {
    blank: String,
    core: String,
    bolt: String,
    collar: String,
    key: String,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    lane: usize,
    phase: String,
    position: Map,
}

#[derive(Clone)]
struct Sensors {
    bed: Pair,
    feed: Pair,
    tool: Pair,
    tray: Pair,
    bolt: Pair,
    collar: Pair,
    key: Pair,
    blank: Point,
    core: Point,
    fastener: Point,
}

#[derive(Clone, Default, Serialize)]
struct Part {
    blank_mm: Point,
    core_mm: Point,
    bolt_mm: Point,
    feed_n: f64,
    bed_n: f64,
    tool_n: f64,
    tray_n: f64,
    collar_n: f64,
    key_n: f64,
    bolt_n: f64,
    peak_feed_n: f64,
    peak_key_n: f64,
}

#[derive(Clone, Default, Serialize)]
struct Reading {
    spindle_deg: f64,
    quill_mm: f64,
    spindle_speed_rad_s: f64,
    press_n: f64,
    bushing_n: f64,
    bushing_mm: Point,
    parts: Vec<Part>,
    peak_tool_n: f64,
    cutting_ticks: u64,
    cutting_deg: f64,
    proof_ticks: u64,
    minimum_proof_n: Option<f64>,
    settled_ticks: u64,
}

#[derive(Clone)]
pub(super) struct Cell {
    plan: Plan,
    press: Pair,
    seat: Pair,
    initial: Point,
    sensors: Vec<Sensors>,
    reading: Reading,
    required: u64,
    phase: &'static str,
    lost: bool,
}
fn xy(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Plan {
    pub(super) fn open(&self, book: &mut Book) -> Result<(), Error> {
        book.open(&self.plate, "fixture-plate", vec![self.plate.clone()])?;
        book.open(&self.bushing, "bushing", vec![self.bushing.clone()])?;
        for l in &self.lanes {
            book.open(&l.blank, "blank", vec![l.blank.clone(), l.core.clone()])?;
            book.open(&l.bolt, "bolt", vec![l.bolt.clone()])?;
        }
        Ok(())
    }

    pub(super) fn compile(
        mut self,
        f: &Feedback,
        order: &mut Order,
        book: &mut Book,
        steps: &mut Vec<Step>,
        dt: f64,
    ) -> Result<Cell, Error> {
        let n = self.lanes.len();
        if !(1..=8).contains(&n)
            || !(0.0..=2.).contains(&self.alignment_mm)
            || self.alignment_mm == 0.
            || self.turns == 0
            || self.bore_mm < 5.
            || self.lift_mm < 5.
            || self.lock_mm < 5.
            || self.seat_mm < 5.
            || !(0.02..=1.).contains(&self.dwell_s)
            || !(0.00001..=0.02).contains(&dt)
            || order.goal != BTreeMap::from([("bracket".into(), n as u32)])
        {
            return Err(invalid());
        }
        let mut required = vec![
            ("stage", 0, false),
            ("assemble", 0, true),
            ("feed", 0, false),
        ];
        book.propose(
            order,
            "assemble-jig",
            &[self.plate.clone(), self.bushing.clone()],
            "jig",
            None,
        )?;
        let mut sensors = vec![];
        for (i, l) in self.lanes.iter().enumerate() {
            if i != 0 {
                required.push(("index", i, false));
            }
            required.extend([("bore", i, false), ("retract", i, true)]);
            book.propose(
                order,
                "drill",
                std::slice::from_ref(&l.blank),
                &format!("drilled-{}", i + 1),
                Some(&l.core),
            )?;
            if book.receipts.last().unwrap().tools != ["jig"] {
                return Err(invalid());
            }
            let s = Sensors {
                bed: Pair::bind(f, &l.blank, &self.bed)?,
                feed: Pair::bind(f, &l.blank, &self.feed)?,
                tool: Pair::bind(f, &l.core, &self.spindle)?,
                tray: Pair::bind(f, &l.core, &self.tray)?,
                bolt: Pair::bind(f, &l.blank, &l.bolt)?,
                collar: Pair::bind(f, &l.collar, &l.bolt)?,
                key: Pair::bind(f, &l.key, &l.bolt)?,
                blank: point(f, &l.blank)?,
                core: point(f, &l.core)?,
                fastener: point(f, &l.bolt)?,
            };
            if xy(s.core, s.blank) > self.alignment_mm
                || s.fastener[1] - s.blank[1] < 2. * self.bore_mm
                || s.fastener[2] - s.blank[2] < self.lift_mm
            {
                return Err(invalid());
            }
            sensors.push(s);
        }
        required.push(("transfer", 0, false));
        for (i, l) in self.lanes.iter().enumerate() {
            for phase in ["seat", "lock", "release", "proof", "set"] {
                required.push((phase, i, phase == "set"));
            }
            book.propose(
                order,
                "fasten",
                &[format!("drilled-{}", i + 1), l.bolt.clone()],
                &format!("bracket-{}", i + 1),
                None,
            )?;
        }
        if self.steps.len() != required.len() {
            return Err(invalid());
        }
        for (cmd, (phase, lane, commit)) in self.steps.drain(..).zip(required) {
            if cmd.phase != phase || cmd.lane != lane || cmd.position.len() != f.positions.len() {
                return Err(invalid());
            }
            steps.push(Step {
                position: cmd.position,
                phase,
                lane,
                commit,
            });
        }
        Ok(Cell {
            press: Pair::bind(f, &self.press, &self.bushing)?,
            seat: Pair::bind(f, &self.bushing, &self.plate)?,
            initial: point(f, &self.bushing)?,
            sensors,
            reading: Reading {
                parts: vec![Part::default(); n],
                ..Default::default()
            },
            required: (self.dwell_s / dt).ceil() as u64 + 1,
            phase: "",
            lost: false,
            plan: self,
        })
    }
}

impl Cell {
    pub(super) fn observe(
        &mut self,
        step: &Step,
        f: &Feedback,
    ) -> Result<Option<&'static str>, Error> {
        let plan = &self.plan;
        let m = &mut self.reading;
        let lane = step.lane;
        let phase = step.phase;
        let tol = plan.alignment_mm;
        let entering = self.phase != phase;
        if entering {
            self.phase = phase;
            m.settled_ticks = 0;
            if phase == "bore" {
                m.peak_tool_n = 0.;
                m.cutting_ticks = 0;
                m.cutting_deg = 0.;
            }
            if phase == "proof" {
                m.proof_ticks = 0;
                m.minimum_proof_n = None;
            }
            if matches!(phase, "feed" | "transfer") {
                for p in &mut m.parts {
                    p.peak_feed_n = 0.;
                }
            }
        }
        let previous = m.spindle_deg;
        m.spindle_deg = *f.positions.get("axis-spindle").ok_or_else(invalid)?;
        m.spindle_speed_rad_s = observed(f, &format!("body:{}:angular_speed_rad_s", plan.spindle))
            .ok_or_else(invalid)?;
        m.quill_mm = *f.positions.get("axis-quill").ok_or_else(invalid)?;
        m.press_n = self.press.force(f)?;
        m.bushing_n = self.seat.force(f)?;
        m.bushing_mm = point(f, &plan.bushing)?;
        let engaged = m.press_n > 0.1
            && m.bushing_n > 0.1
            && (self.initial[2] - m.bushing_mm[2] - plan.seat_mm).abs() <= tol;
        if !matches!(phase, "stage" | "assemble") && !engaged {
            self.lost = true;
        }
        let fastening = matches!(phase, "seat" | "lock" | "release" | "proof" | "set");
        let downstream = fastening || phase == "transfer";
        let mut issue = None;
        for (i, ((s, l), p)) in self
            .sensors
            .iter()
            .zip(&plan.lanes)
            .zip(&mut m.parts)
            .enumerate()
        {
            p.blank_mm = point(f, &l.blank)?;
            p.core_mm = point(f, &l.core)?;
            p.bolt_mm = point(f, &l.bolt)?;
            p.feed_n = s.feed.force(f)?;
            p.bed_n = s.bed.force(f)?;
            p.tool_n = s.tool.force(f)?;
            p.tray_n = s.tray.force(f)?;
            p.collar_n = s.collar.force(f)?;
            p.key_n = s.key.force(f)?;
            p.bolt_n = s.bolt.force(f)?;
            if matches!(phase, "feed" | "transfer") {
                p.peak_feed_n = p.peak_feed_n.max(p.feed_n);
            }
            if phase == "lock" && i == lane {
                p.peak_key_n = p.peak_key_n.max(p.key_n);
            }
            if phase == "bore" && i == lane {
                m.peak_tool_n = m.peak_tool_n.max(p.tool_n);
                if p.tool_n > 0.05 && m.spindle_speed_rad_s > 1. {
                    m.cutting_ticks += 1;
                    m.cutting_deg += (m.spindle_deg - previous).max(0.);
                }
            } else if p.tool_n > 0. && !(phase == "retract" && i == lane) {
                self.lost = true;
            }
            let completed =
                downstream || i < lane || (i == lane && matches!(phase, "bore" | "retract"));
            let lifting = i == lane && matches!(phase, "proof" | "set");
            if !lifting && (p.bed_n < 0.1 || (p.blank_mm[2] - s.blank[2]).abs() > tol) {
                issue = Some("blank support");
            }
            if matches!(phase, "feed" | "transfer") && p.peak_feed_n < 0.01 {
                issue = Some("feed contact");
            }
            if completed {
                if (s.core[2] - p.core_mm[2] - plan.bore_mm).abs() > tol || p.tray_n < 0.01 {
                    issue = Some("core collection");
                }
            } else if xy(p.core_mm, p.blank_mm) > tol || (p.core_mm[2] - s.core[2]).abs() > tol {
                issue = Some("unseated core");
            }
            if downstream && xy(p.blank_mm, s.fastener) > tol {
                issue = Some("station alignment");
            }
            if fastening && i < lane && !retained(p, s, tol, plan.lock_mm) {
                self.lost = true;
            }
        }
        let p = &m.parts[lane];
        let s = &self.sensors[lane];
        let shift = p.bolt_mm[0] - s.fastener[0];
        let locked = (shift - plan.lock_mm).abs() < tol;
        let proof = locked
            && p.key_n == 0.
            && p.bed_n == 0.
            && p.bolt_n > 0.3
            && p.collar_n > 0.4
            && p.blank_mm[2] - s.blank[2] >= plan.lift_mm;
        if phase == "proof" {
            if proof {
                m.proof_ticks += 1;
                m.minimum_proof_n =
                    Some(m.minimum_proof_n.map_or(p.bolt_n, |old| old.min(p.bolt_n)));
            } else {
                m.proof_ticks = 0;
                m.minimum_proof_n = None;
            }
        }
        let error = match phase {
            _ if self.lost => Some("lost support"),
            "stage" if m.press_n > 0. || m.bushing_n > 0. => Some("jig already loaded"),
            "assemble" if !engaged => Some("bushing contact"),
            "bore" | "index" | "retract" if xy(p.blank_mm, m.bushing_mm) > tol => {
                Some("jig alignment")
            }
            "bore"
                if m.cutting_ticks < self.required
                    || m.cutting_deg < 90.
                    || m.peak_tool_n < 0.1
                    || m.quill_mm < plan.bore_mm
                    || m.spindle_deg + 1. < 360. * plan.turns as f64 * (lane + 1) as f64 =>
            {
                Some("rotary engagement")
            }
            "retract" if m.quill_mm.abs() > tol || p.tool_n > 0. => Some("tool clearance"),
            "seat" if shift.abs() > tol || p.bolt_n < 0.1 || p.collar_n < 0.1 => {
                Some("bolt seating")
            }
            "lock" if !locked || p.key_n < 0.1 || p.bolt_n < 0.1 => Some("key engagement"),
            "release" if !locked || p.key_n > 0. || p.bolt_n < 0.1 => Some("key release"),
            "proof" if !proof => Some("retention load"),
            "set" if !retained(p, s, tol, plan.lock_mm) => Some("released fastener"),
            _ => issue,
        };
        m.settled_ticks = if error.is_some() {
            0
        } else {
            m.settled_ticks + 1
        };
        Ok(error.or_else(|| (m.settled_ticks < self.required).then_some("evidence dwell")))
    }

    pub(super) fn report(&self, step: &Step) -> Value {
        let mut row = json!(self.reading);
        row["lane"] = json!(step.lane);
        row["required_ticks"] = json!(self.required);
        row
    }
}

fn retained(p: &Part, s: &Sensors, tol: f64, lock: f64) -> bool {
    p.collar_n == 0.
        && p.key_n == 0.
        && p.bolt_n > 0.05
        && p.bed_n > 0.4
        && (p.blank_mm[2] - s.blank[2]).abs() < tol
        && (p.bolt_mm[0] - s.fastener[0] - lock).abs() < tol
}
