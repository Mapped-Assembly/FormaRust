//! Kinematic installation trial. The moving panel is a rigid child of the
//! carrier frame until it arrives. Scene transforms are metres, meshes mm.
use super::guard;
use crate::{
    continuous::{mesh_asset, named_pair, request},
    sweep::box_mesh,
    Tri, V,
};
use forma_core::{
    non_penetration::sweep::{Decision, MotionReport, SweepRequest},
    Region, Scene, Transform,
};
use serde_json::{json, Value};

const CARRIER: &str = "carrier";
const MOUNT: &str = "mount";
const STOP: &str = "stop";

fn offset(v: V) -> Transform {
    Transform {
        translation_m: v.map(|x| x / 1000.),
        ..Transform::default()
    }
}

fn shift(mesh: &[Tri], v: V) -> Vec<Tri> {
    mesh.iter()
        .map(|t| t.map(|p| [0, 1, 2].map(|i| p[i] + v[i])))
        .collect()
}

/// The first plate is already on the mount. This workpiece also holds all
/// immutable geometry used by the independent checks and the offline replay.
pub(super) struct Workpiece<'a> {
    pub panel: String,
    pub first: String,
    pub sign: f64,
    pub grip: V,
    pub obstacle: [Tri; 12],
    pub moving: &'a [Tri],
    pub locked: &'a [Tri],
    pub stationary: Vec<(String, Vec<Tri>, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct State {
    pub scene: Scene,
    // One completion receipt with both physical member IDs, issued at lock.
    pub receipt: Option<[String; 2]>,
}

impl State {
    pub fn holder(&self) -> &str {
        self.scene.instances[0].parent_id.as_deref().unwrap()
    }

    pub fn position(&self, id: &str) -> V {
        self.scene
            .world_point(id, [0.; 3])
            .unwrap()
            .map(|x| x * 1000.)
    }
}

impl<'a> Workpiece<'a> {
    pub fn new(
        panel: String,
        first: String,
        sign: f64,
        moving: &'a [Tri],
        locked: &'a [Tri],
        stationary: Vec<(String, Vec<Tri>, f64)>,
    ) -> Self {
        // A 20 mm deep stop covers the leading vertex in XY. Both ends of
        // the requested insertion clear it. Only the swept path is blocked.
        let points = moving.iter().flatten();
        let compare = |a: &&V, b: &&V| (sign * a[2]).total_cmp(&(sign * b[2]));
        let &[x, y, z] = points.clone().min_by(compare).unwrap();
        let grip = *points.max_by(compare).unwrap();
        let mid = z + sign * 200.;
        let obstacle = box_mesh([x - 40., y - 32., mid - 10.], [x + 40., y + 32., mid + 10.]);
        Self {
            panel,
            first,
            sign,
            grip,
            obstacle,
            moving,
            locked,
            stationary,
        }
    }

    pub fn begin(&self) -> State {
        let mut scene = named_pair(
            [&self.panel, STOP],
            [self.moving, &self.obstacle],
            [Transform::default(), Transform::default()],
            json!({"kind":"shell","thickness_mm":1.}),
        );
        for (id, z) in [(MOUNT, 0.), (CARRIER, self.sign * 480.)] {
            scene.regions.push(Region {
                id: id.into(),
                name: id.into(),
                parent_id: None,
                transform: offset([0., 0., z]),
                size_xz_m: [0.1, 0.1],
            });
        }
        scene.instances[0].parent_id = Some(CARRIER.into());
        let (name, plate, _) = self.stationary.last().unwrap();
        assert_eq!(name, &self.first);
        scene.assets.push(mesh_asset(name, plate));
        scene.instances.push(
            serde_json::from_value(json!({
                "id":name,"name":name,"asset_id":name,"visible":true,
                "parent_id":MOUNT,"transform":Transform::default()
            }))
            .unwrap(),
        );
        scene.validate().unwrap();
        State {
            scene,
            receipt: None,
        }
    }

    pub fn advance(&self, state: &State, remaining: f64) -> SweepRequest {
        request(
            &state.scene,
            CARRIER,
            offset([0., 0., self.sign * remaining]),
        )
    }

    pub fn withdraw(&self, state: &State) -> SweepRequest {
        request(&state.scene, STOP, offset([0., 800., -25. * self.sign]))
    }

    fn supported(&self, state: &State) -> bool {
        let parts = &state.scene.instances;
        parts.len() == 3
            && parts[0].id == self.panel
            && parts[0].transform == Transform::default()
            && parts[1].id == STOP
            && parts[2].id == self.first
            && parts[2].parent_id.as_deref() == Some(MOUNT)
            && parts[2].transform == Transform::default()
            && parts[0].parent_id.is_some()
    }

    /// A valid M3 command must also clear the pilot, installed plate and
    /// other installed armor. Publish neither state if any proof is missing.
    pub fn travel(
        &self,
        state: &mut State,
        cmd: &SweepRequest,
    ) -> Result<(MotionReport, Value), String> {
        if state.receipt.is_some()
            || !self.supported(state)
            || state.holder() != CARRIER
            || cmd.frames.len() != 1
            || !matches!(cmd.frames[0].id.as_str(), CARRIER | STOP)
            || cmd.frames[0].end.rotation_xyz_deg != [0.; 3]
            || !cmd.deformations.is_empty()
        {
            return Err("invalid carrier command".into());
        }
        let mut next = state.clone();
        let preview = state.scene.preview_motion(cmd).map_err(|e| e.code)?;
        let report = next.scene.advance_motion(cmd).map_err(|e| e.code)?;
        assert_eq!(json!(preview), json!(report));
        if report.sweep.decision == Decision::Unresolved {
            return Err("unresolved".into());
        }
        if report.accepted_fraction == 0. {
            assert_eq!(state, &next);
            return Ok((report, Value::Null));
        }
        if !report.sweep.path_verified && !report.recheck.as_ref().is_some_and(|r| r.path_verified)
        {
            return Err("unverified prefix".into());
        }
        let proof = self.prove(state, &next)?;
        *state = next;
        Ok((report, proof))
    }

    pub fn prove(&self, a: &State, b: &State) -> Result<Value, String> {
        let panel = [a, b].map(|s| shift(self.moving, s.position(&self.panel)));
        let stop = [a, b].map(|s| shift(&self.obstacle, s.position(STOP)));
        guard::check(
            &self.stationary,
            [&panel[0], &panel[1]],
            [&stop[0], &stop[1]],
        )
    }

    pub fn seat(&self, state: &mut State, id: &str) -> Result<(), String> {
        if !self.supported(state)
            || id != self.panel
            || state.scene.instances[0].id != id
            || state.holder() != CARRIER
            || state.position(id) != state.position(MOUNT)
        {
            return Err("panel missing or off mount".into());
        }
        let mut seated = state.clone();
        seated.scene.instances[0].parent_id = Some(MOUNT.into());
        seated.scene.revision += 1;
        seated.scene.validate().map_err(|e| e.code)?;
        self.prove(state, &seated)?;
        *state = seated;
        Ok(())
    }

    pub fn lock(&self, state: &mut State) -> Result<Value, String> {
        if state.receipt.is_some()
            || !self.supported(state)
            || state.holder() != MOUNT
            || state.scene.instances[0].id != self.panel
            || state.position(&self.panel) != [0.; 3]
        {
            return Err("both seats required for one lock".into());
        }
        let Some(((id, fixed, _), rest)) = self.stationary.split_last() else {
            return Err("empty mount".into());
        };
        if id != &self.first || self.locked.len() != fixed.len() + self.moving.len() {
            return Err("missing first seat".into());
        }
        // Replace the two checks with exactly one assembled mesh. The
        // partition regression checks the identity of every cut fragment.
        let stop = shift(&self.obstacle, state.position(STOP));
        let proof = guard::check(rest, [self.locked; 2], [&stop; 2])?;
        // Carry the actual stop pose and scene clock across the handoff.
        // Only one canonical chest instance survives, with both serials in
        // its receipt. Never overlay the seated fragments with a second suit.
        let mut joined = named_pair(
            ["chest", STOP],
            [self.locked, &self.obstacle],
            [
                Transform::default(),
                state.scene.instances[1].transform.clone(),
            ],
            json!({"kind":"shell","thickness_mm":1.}),
        );
        joined.revision = state.scene.revision + 1;
        joined.regions.clone_from(&state.scene.regions);
        joined.instances[0].parent_id = Some(MOUNT.into());
        joined.validate().map_err(|e| e.code)?;
        state.scene = joined;
        state.receipt = Some([self.first.clone(), self.panel.clone()]);
        Ok(proof)
    }

    pub fn frame(&self, state: &State, stage: &str) -> Value {
        let p = state.position(&state.scene.instances[0].id);
        let o = state.position(STOP);
        let panel = shift(self.moving, p);
        let stop = shift(&self.obstacle, o);
        let gap = super::super::independent::rigid_gap([&panel; 2], [&stop; 2], 1.).unwrap();
        json!({"stage":stage,"front":if self.sign>0.{p}else{[0.;3]},
           "rear":if self.sign<0.{p}else{[0.;3]},"obstacle":o,"holder":state.holder(),
           "locked":state.receipt.is_some(),"revision":state.scene.revision,"gap_mm":gap})
    }
}
