//! A bounded position program on one fork of a reserved physical transfer.
//! The existing transfer sampler and inventory journal alone decide the outcome.
use super::*;
use crate::execution::{
    instance::{AgentCommand, Position},
    Execution, Physics,
};
use sha2::{Digest, Sha256};

/// Maximum additional integrated ticks per experiment.
pub const MAX_STEPS: usize = 10_000;

/// Private execution state. No nonce or live authority enters the recording.
pub struct DeliveryTrial {
    goals: Vec<Position>,
    index: usize,
    session: String,
    run_id: String,
    gate: String,
    count: usize,
    peak_push: f64,
    peak_gate: f64,
    trace: Sha256,
    result: Option<Value>,
}

fn transfer(run: &Execution) -> Result<&Transfer, Error> {
    run.interactive
        .as_ref()
        .and_then(|s| s.transfer.as_ref())
        .ok_or_else(|| fail("Expected a live physical transfer"))
}

fn tick(run: &Execution) -> u64 {
    let session = run.interactive.as_ref().expect("checked transfer");
    session.revision - session.requests.len() as u64
}

impl DeliveryTrial {
    /// Bind one checked program to a fresh local session at the paused fork.
    pub fn new(
        run: &mut Execution,
        gate: &str,
        goals: Vec<Position>,
        nonce: String,
    ) -> Result<Self, Error> {
        let transfer = transfer(run)?;
        let spec = &transfer.spec;
        let gate = contact_key(&spec.payload, gate).replacen("contact:", "body_contact:", 1);
        let run_id = run
            .interactive
            .as_ref()
            .and_then(|s| s.lineage.last())
            .ok_or_else(|| fail("Fork the parent transfer before starting a trial"))?
            .run_id
            .clone();
        if transfer.decision.is_some()
            || transfer.settled >= SETTLE_SAMPLES
            || gate == transfer.drive
            || gate == transfer.support
            || observed(&run.feedback, &gate).is_none()
        {
            return Err(fail(
                "Expected a pending transfer and a distinct observed gate",
            ));
        }
        let revision = run.runtime_revision().unwrap();
        let binding = run.agent_command(AgentCommand::Attach {
            instance_id: spec.owner.clone(),
            nonce,
            revision,
        })?;
        let session = binding["session_id"]
            .as_str()
            .ok_or_else(|| fail("Missing delivery attachment"))?
            .to_owned();
        if let Err(e) = run.agent_command(AgentCommand::ValidateProgram {
            session_id: session.clone(),
            revision,
            steps: goals.clone(),
        }) {
            run.agent_command(AgentCommand::Stop {
                session_id: session,
            })?;
            return Err(e);
        }
        Ok(Self {
            goals,
            index: 0,
            session,
            run_id,
            gate,
            count: 0,
            peak_push: 0.,
            peak_gate: 0.,
            trace: Sha256::new(),
            result: None,
        })
    }

    fn readings(&self, run: &Execution) -> Result<[f64; 6], Error> {
        let transfer = transfer(run)?;
        let f = run.observation_feedback()?;
        let read =
            |key: &str| observed(f, key).ok_or_else(|| fail("Incomplete delivery observation"));
        let body = &transfer.spec.payload;
        Ok([
            read(&format!("body:{body}:x_mm"))?,
            read(&format!("body:{body}:linear_speed_m_s"))?,
            read(&transfer.drive)?,
            read(&self.gate)?,
            read(&transfer.support)?,
            f64::from(transfer.settled),
        ])
    }

    fn resolve(&mut self, run: &mut Execution) -> Result<(), Error> {
        run.agent_command(AgentCommand::Stop {
            session_id: self.session.clone(),
        })?;
        let spec = &transfer(run)?.spec;
        let input =
            json!({"reconcile":{"operation":"resolve","transfer":spec.id,"owner":spec.owner,
            "expected_revision":1,"tick":tick(run)}})
            .to_string();
        let reply = run.live_inventory(&input)?;
        let state = &run.live_inventory(r#""inspect""#)?["state"];
        let spec = &transfer(run)?.spec;
        let events = state["history"]["events"]
            .as_array()
            .ok_or_else(|| fail("Missing delivery journal"))?;
        let held = state["reservations"][&spec.id]["lot"] == spec.lot;
        let code = if events.len() == 1
            && events[0]["action"]["kind"] == "dispatch"
            && events[0]["action"]["id"] == spec.lot
            && !held
            && reply["ok"] == true
            && state["transfer"]["status"] == "delivered"
        {
            "delivered"
        } else if events.is_empty() && held && reply["error"]["code"] == "UNCONFIRMED" {
            "UNCONFIRMED"
        } else {
            return Err(fail(
                "Expected one measured delivery or a retained reservation",
            ));
        };
        let [x, speed, push, gate, support, stable] = self.readings(run)?;
        self.result = Some(json!({"credit":events.len(),"reserved":held,"code":code,
            "peak_push_n":self.peak_push,"peak_gate_n":self.peak_gate,"x_mm":x,"speed_m_s":speed,
            "push_n":push,"gate_n":gate,"support_n":support,"stable_samples":stable as u32,
            "trace_sha256":format!("{:x}",self.trace.clone().finalize()),"receipt":reply["receipt"],
            "revision":state["revision"],"run_id":self.run_id}));
        Ok(())
    }

    /// Advance by at most the requested number of solver ticks, ending on
    /// reconciliation. Every sample contributes to the comparison digest,
    /// independently of worker scheduling, frame rate and recorded stride.
    pub fn advance<P: Physics>(
        &mut self,
        run: &mut Execution,
        engine: &mut P,
        steps: usize,
    ) -> Result<Value, Error> {
        if !run
            .interactive
            .as_ref()
            .and_then(|s| s.lineage.last())
            .is_some_and(|f| f.run_id == self.run_id)
        {
            return Err(fail("Wrong delivery run"));
        }
        for _ in 0..steps {
            if self.result.is_some() {
                break;
            }
            if self.count >= MAX_STEPS {
                return Err(fail("Delivery trial exceeds tick limit"));
            }
            if !run.is_running() {
                run.agent_command(AgentCommand::Goal {
                    session_id: self.session.clone(),
                    position: self.goals[self.index].clone(),
                    revision: run.runtime_revision().unwrap(),
                })?;
                self.index += 1;
            }
            run.advance_live(1, engine)?;
            self.count += 1;
            let readings = self.readings(run)?;
            self.peak_push = self.peak_push.max(readings[2]);
            self.peak_gate = self.peak_gate.max(readings[3]);
            self.trace.update(tick(run).to_le_bytes());
            for value in readings {
                self.trace.update(value.to_le_bytes());
            }
            if !run.is_running() {
                if run.status() != "waiting_for_action" {
                    return Err(fail("Delivery motion failed"));
                }
                if self.index == self.goals.len() {
                    self.resolve(run)?;
                    break;
                }
            }
        }
        let [x, speed, push, gate, support, stable] = self.readings(run)?;
        Ok(
            json!({"tick":tick(run),"goal":self.index,"x_mm":x,"speed_m_s":speed,"push_n":push,
            "gate_n":gate,"support_n":support,"stable_samples":stable as u32,"peak_push_n":self.peak_push,
            "peak_gate_n":self.peak_gate,"result":self.result}),
        )
    }
}
