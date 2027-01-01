import type {Scene} from './pkg/forma_wasm';
/** Immutable visual projection of the engine model, in millimetres and Z-up. */
export interface PhysicsModel {
 format:'forma.physics-scene'; units:'mm'; up_axis:'Z'; handedness:'right'; configuration_sha256:string;
 bodies:{index:number;parent:number;name:string}[];
 meshes:Record<string,{positions:number[];indices:number[]}>;
 geoms:{id:string;body:number;type:number;mesh_id:string;position_mm:number[];quaternion:number[];size_mm:number[];color:number[]}[];
}
export type AgentPosition = number | Record<string,number>;
/** Studio worker session commands. */
export type AgentCommand =
 | {op:'discover'}
 | {op:'attach';instance_id:string;nonce:string;revision:number}
 | {op:'goal';session_id:string;revision:number;position:AgentPosition}
 | {op:'validate_program';session_id:string;revision:number;steps:AgentPosition[]}
 | {op:'stop'|'observe';session_id:string};
/** Quantities use decimal strings so browsers retain exact integer balances. */
export interface FactoryAmount {
 material:string; unit:'piece'|'mg'|'mm'; quantity:string;
}
export interface LiveFactorySnapshot {
 mode:'live_factory'; name:string; status:string; tick:number; next_tick:number|null;
 inventory:Record<string,FactoryAmount[]>; balances:FactoryAmount[];
 held:string[]; pending:string[]; completed:string[]; capacity:Record<string,number>;
 running:Record<string,{resource:string;locks:string[];until:number|null}>;
 goals:Record<string,Record<string,number>>; gate_ticks:Record<string,number|null>;
 in_flight:string|null; receipts:Record<string,unknown>[]; ledger:Record<string,unknown>;
}
export interface ExecutionSnapshot {
 factory?:LiveFactorySnapshot | {mode:'mujoco_transfer';[key:string]:unknown};
 /** Accepted physics samples, including those restored by the runtime. */
 tick:number;
 /** Interactive command authorization, including pause and resume. */
 runtime_revision?:number;
 frozen?:boolean;
 /** Worker pacing only. Excluded from simulation state and checkpoint bytes. */
 clock?:{owner:'timer'|'manual'|'agent'; limitedMs:number; overruns:number};
 target?:{run_id:string;[key:string]:unknown}|null;
 lineage?:{run_id:string;parent_run_id:string;parent_sha256:string;fork_tick:number;fork_revision:number;nonce:string}[];
 requests?:Record<string,unknown>[];
 status:string; action_index:number; action_count:number; error:string|null;
  feedback:{time_s:number;positions:Record<string,number>;observations:Record<string,number>};
 receipts:Record<string,unknown>[];
}
/** Host-scoped proposal; it does not authorize a live action. */
export interface GraspGoal {
 epoch:string; expected_revision:number; object_id:string;
 position_scene_m:[number,number,number]; tool_z_scene?:[number,number,number]|null;
 open_action_id:string; open_parameters:Record<string,number>;
 close_action_id:string; close_parameters:Record<string,number>; dynamic?:boolean;
}
export interface GraspFeasibility {
 status:'ik_not_established'|'indeterminate'|'geometric_interference'|'bilateral_geometry_candidate'|'no_bilateral_contact_found';
 executed:false; dynamic_grasp_verified:false; path_verified:false; runtime_revision:number;
 dynamic?:{
  status:'unavailable'|'predicted_physical_fault'|'completed_candidate_closure'|'preview_budget_exhausted'|'preview_action_not_completed'|'target_contact_not_established';
  executed:false; dynamic_grasp_verified:false; [key:string]:unknown;
 };
 [key:string]:unknown;
}
/** Local display/control handle; no model state mutations are exposed. */
export interface RuntimeHandle {
 hostCapabilities():{schema_id:"forma.host-capabilities/1";runtime:{epoch:string;runtime_revision:number;actions:unknown[]}};
 negotiate(probe:{schema_id:string;operation:string;expected_epoch?:string;expected_revision?:number}):{ok:true;operation:string}|{ok:false;error:{code:string;path:string;message:string;details:unknown}};
 model:PhysicsModel; engineVersion:string;
 start():void; pause():void; cancel():void; dispose():void;
 snapshot():ExecutionSnapshot;
 frame():{provenance:'simulated-ground-truth';configuration_sha256:string;time_s:number;bodies:{index:number;position_mm:number[];rotation:number[]}[]};
}
/** Model-pinned simulation checkpoint for the radial drive only. */
export interface ShaftCheckpoint {
 pin:string; engine:string; state:{spec:number;values:number[]}; cursor:string;
}
export interface ShaftProgress {
 status:string;tick:number;leg:number;shaft:number;error:string|null;
 fault:Record<string,unknown>|null;
 cycle:{count:number;start_tick:number;leg_tick:number;last_ticks:number;
  home_deg:number;max_home_deg:number;rate:number;requested:number}|null;
}
/** Direct host binding, also usable for headless benchmarking. */
export function openRuntime(files:Map<string,Uint8Array>,packagePath?:string,taskPath?:string|null,wasmOptions?:unknown,
 diagnosticObserver?:(feedback:ExecutionSnapshot['feedback'],controls:Record<string,number>)=>void,
 resume?:{manifest:Record<string,unknown>;checkpoint:string},engineOptions?:{wasmBinary:Uint8Array},
 stepTiming?:(engineMs:number,feedbackMs:number,feedbackBytes:number)=>void):Promise<RuntimeHandle & {
 /** Available only on radial packages. Rates are commanded degrees per second. */
 repeatShaft?(rate:number):void;
 queueRate?(rate:number):void;
 progress?():ShaftProgress;
 injectFault?(mode:'weak'|'missing'|'limited'):void;
 saveShaft?():ShaftCheckpoint;
 restoreShaft?(checkpoint:ShaftCheckpoint):void;
 guidedTurn?():Record<string,unknown>|null;
 answerTurn?(submission?:Record<string,unknown>,recover?:boolean):void;
 saveJob?(previous:string):string;
 applyLoad?(axis:string,value:number):void;
 agent(command:AgentCommand):Record<string,unknown>;
 advance(seconds:number):void; observe(request:unknown):unknown;
 /** Hold idle physics for one bounded duration, independent of observation recording. */
 wait(epoch:string,revision:number,seconds:number):void;
 waitRecorded(epoch:string,revision:number,seconds:number,request:unknown):unknown[];
 /** Advance an idle stationary scene once at revision zero and measure convergence. */
 settle(epoch:string,revision:number):{
  status:'settled'|'settling_inconclusive'; epoch:string; runtime_revision:number;
  physics_steps:number; elapsed_s:number; steady_s:number; controls_maintained:true;
  support_candidates:[string,string][];
 };
 checkGraspFeasibility(goal:GraspGoal):GraspFeasibility;
 checkTrajectoryFeasibility(goal:TrajectoryGoal):TrajectoryFeasibility;
 planTrajectory(goal:TrajectoryGoal):TrajectoryPlan;
 /** Copied engine integration state for trusted host diagnostics, not agent authority. */
 integrationState():{spec:number;values:number[]}|null;
}>;
export interface GuardedSweep {
 decision:'verified'|'blocked'|'unresolved'; path_verified:boolean; safe_fraction:number;
 rule_id:string|null; surface_ids:[string,string]|null; bracket:[number,number]|null; witness:unknown; reason:string|null;
}
export interface GuardedTick {
 sweep:GuardedSweep; accepted:boolean; committed:boolean; resulting_revision:number;
 start_time_s:number; trial_time_s:number; start_tick:number; resulting_tick:number;
}
/** Only accepted tick() calls advance the MuJoCo and scheduler clocks. */
export function openGuardedRuntime(files:Map<string,Uint8Array>,guard:{
 scene:Record<string,unknown>;
 bindings:{axis_id:string;frame_id:string;channel:`${'translation'|'rotation'}_${'x'|'y'|'z'}`;reversed?:boolean}[];
 errors?:{surface_id:string;revision:string;tessellation_mm:number;distance_field_mm:number}[];
 max_queries?:number;
},wasmOptions?:unknown,engineOptions?:{wasmBinary:Uint8Array}):Promise<{
 /** Return the decision for this tick, discarding the trial even when accepted. */
 preview():GuardedTick;
 tick():GuardedTick;
 /** Save a running task at an accepted tick, including the complete engine integration. */
 checkpoint():string;
 /** Restore the opaque checkpoint into a fresh guarded task without stepping. */
 restore(checkpoint:string):void;
 moveObstacle(request:unknown):{sweep:GuardedSweep;recheck:GuardedSweep|null;accepted_fraction:number;resulting_revision:number};
 snapshot():{scene:Record<string,unknown>&{revision:number};execution:ExecutionSnapshot;accepted_tick:number};
 integrationState():{spec:number;values:number[]}|null;
 dispose():void;
}>;
export type CartesianCommand = {op:'observe'} |
 {op:'hold'; revision:number; samples:number} |
 {op:'move'; revision:number; id:string; point:[number,number,number]};
/** Execute in a browser worker, independent of viewport frame rate. */
export function openWorkerRuntime(files:Map<string,Uint8Array>|Uint8Array,packagePath:string,taskPath:string|null,embedded?:{workerUrl:string;forma:Uint8Array;mujoco:Uint8Array}):Promise<RuntimeHandle & {
 cartesian:{scene_id:string;scene_revision:number;site:string;timestep:number}|null;
 liveInventory(input:string):Promise<string>;
 moveTool(request:CartesianCommand):Promise<Record<string,unknown>>;
 /** Read compiled HTML eligibility inputs without stepping the frozen worker. */
 htmlGeometry():Promise<{configuration_sha256:string;geoms:Record<string,unknown>[]} | null>;
 checkpoint(op:'save',steps?:AgentPosition[]):Promise<Uint8Array>;
 /** Create a new run from a frozen instance checkpoint. The parent worker stays paused. */
 checkpoint(op:'fork',steps?:AgentPosition[]):Promise<{parent:Uint8Array;child:Uint8Array}>;
 checkpoint(op:'freeze'|'step'|'resume'):Promise<void>;
 agent(command:AgentCommand):Promise<Record<string,unknown>>}>;
/** Bind the existing core editor; all commits and history remain in Rust. */
export function openScene(document:unknown,id:string):Promise<Scene>;

/** Initialize WASM before handling synchronous editor input. */
export function sceneFactory():Promise<(document:unknown,id:string)=>Scene>;

/** Revision-pinned authorized package motion or Cartesian proposal. */
export interface TrajectoryGoal {
 epoch:string;
 expected_revision:number;
 action_id:string;
 parameters?:Record<string,number>;
 position_scene_m?:[number,number,number];
 tool_z_scene?:[number,number,number];
}
/** Advisory sampled forecast; never a continuous clearance certificate. */
export interface TrajectoryFeasibility {
 status:string;
 executed:false;
 preview_only:true;
 path_verified:false;
 runtime_revision?:number;
 epoch?:string;
 physics_steps?:number;
 contact_changes?:unknown[];
 predicted_grasp_loss?:boolean;
}

/** Disposable bounded search. Re-observe and replan after each dispatch. */
export interface TrajectoryPlan {
 status:'plan_found'|'contact_review_required'|'planning_budget_exhausted'|'no_plan_found'|'unavailable'|'ik_not_established';
 executed:false;
 preview_only:true;
 path_verified:false;
 epoch?:string;
 runtime_revision?:number;
 next_action?:{action_id:string;epoch:string;expected_revision:number;parameters:Record<string,number>}|null;
 selected_index?:number|null;
 candidates?:Array<{status:string;physics_steps:number;legs:Array<{
  status:string;parameters:Record<string,number>;physics_steps:number;
  contacts:unknown[];fault_code:string|null;predicted_grasp_loss:boolean;
 }>}>;
 physics_steps?:number;
 maximum_physics_steps?:number;
 maximum_candidates?:number;
 budget_exhausted?:boolean;
}
