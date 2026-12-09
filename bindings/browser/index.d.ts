import type {Scene} from './pkg/forma_wasm';
/** Immutable visual projection of the engine model, in millimetres and Z-up. */
export interface PhysicsModel {
 format:'forma.physics-scene'; units:'mm'; up_axis:'Z'; handedness:'right'; configuration_sha256:string;
 bodies:{index:number;parent:number;name:string}[];
 meshes:Record<string,{positions:number[];indices:number[]}>;
 geoms:{id:string;body:number;type:number;mesh_id:string;position_mm:number[];quaternion:number[];size_mm:number[];color:number[]}[];
}
/** Read-only report of Rust-owned task progression. */
export interface ExecutionSnapshot {
 status:string; action_index:number; action_count:number; error:string|null;
 feedback:{time_s:number;positions:Record<string,number>;observations:Record<string,number>};
 receipts:Record<string,unknown>[];
}
/** Local display/control handle; no model state mutations are exposed. */
export interface RuntimeHandle {
 model:PhysicsModel; engineVersion:string;
 start():void; pause():void; cancel():void; dispose():void;
 snapshot():ExecutionSnapshot;
 frame():{provenance:'simulated-ground-truth';configuration_sha256:string;time_s:number;bodies:{index:number;position_mm:number[];rotation:number[]}[]};
}
/** Direct host binding, also usable for headless benchmarking. */
export function openRuntime(files:Map<string,Uint8Array>,packagePath?:string,taskPath?:string,wasmOptions?:unknown):Promise<RuntimeHandle & {advance(seconds:number):void; observe(request:unknown):unknown}>;
/** Execute in a browser worker, independent of viewport frame rate. */
export function openWorkerRuntime(files:Map<string,Uint8Array>,packagePath:string,taskPath:string):Promise<RuntimeHandle>;
/** Bind the existing core editor; all commits and history remain in Rust. */
export function openScene(document:unknown,id:string):Promise<Scene>;

/** Initialize WASM before handling synchronous editor input. */
export function sceneFactory():Promise<(document:unknown,id:string)=>Scene>;
