"""Author a second physical manipulator: XYZ prismatic gantry with two sliding jaws.

No simulation steps or inverse-kinematics solution are produced here.
"""
import argparse
import hashlib
import json
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("output", type=Path)
args = parser.parse_args()
out = args.output
out.mkdir(parents=True, exist_ok=True)
xml = """<mujoco model="xyz-gantry">
<compiler angle="radian"/><option timestep=".002" gravity="0 0 -9.81" iterations="50"/>
<default><joint damping="10"/><geom friction="1.5 .01 .001" condim="6" solref=".01 1"/></default>
<worldbody>
 <geom name="floor" type="plane" size="1 1 .02"/>
 <body name="carriage_x"><joint name="rail_u" type="slide" axis="1 0 0" range=".05 .35"/><inertial pos="0 0 0" mass="1" diaginertia=".01 .01 .01"/>
 <body name="carriage_y"><joint name="rail_v" type="slide" axis="0 1 0" range="-.2 .2"/><inertial pos="0 0 0" mass="1" diaginertia=".01 .01 .01"/>
 <body name="carriage_z"><joint name="rail_w" type="slide" axis="0 0 1" range=".01 .25"/><inertial pos="0 0 0" mass="1" diaginertia=".01 .01 .01"/>
 <site name="working_point" size=".003" quat="1 0 0 0"/>
 <body name="jaw_a" pos="-.01 0 0"><joint name="finger_a" type="slide" axis="-1 0 0" range="0 .025"/>
 <geom name="pad_a" type="box" size=".01 .025 .012" mass=".1" rgba=".3 .4 .8 1"/></body>
 <body name="jaw_b" pos=".01 0 0"><joint name="finger_b" type="slide" axis="1 0 0" range="0 .025"/>
 <geom name="pad_b" type="box" size=".01 .025 .012" mass=".1" rgba=".3 .4 .8 1"/></body>
 </body></body></body>
 <body name="payload" pos=".22 .025 .015"><freejoint name="loose"/>
 <geom name="payload_geom" type="box" size=".015 .015 .015" mass=".025" rgba="1 .35 .08 1"/></body>
 <body name="destination" pos=".20 -.10 .0005"><geom name="zone" type="cylinder" size=".035 .0005" contype="0" conaffinity="0" rgba=".1 .7 .45 1"/></body>
</worldbody>
<actuator>
 <position name="drive_u" joint="rail_u" kp="30000" kv="500" ctrlrange=".05 .35" forcerange="-100 100"/>
 <position name="drive_v" joint="rail_v" kp="30000" kv="500" ctrlrange="-.2 .2" forcerange="-100 100"/>
 <position name="drive_w" joint="rail_w" kp="30000" kv="500" ctrlrange=".01 .25" forcerange="-100 100"/>
 <position name="drive_a" joint="finger_a" kp="2000" kv="20" ctrlrange="0 .025" forcerange="-5 5"/>
 <position name="drive_b" joint="finger_b" kp="2000" kv="20" ctrlrange="0 .025" forcerange="-5 5"/>
</actuator></mujoco>"""
(out/"model.xml").write_text(xml)
axis_specs = [("u", "rail_u", "drive_u", 50,350,120,100),
              ("v", "rail_v", "drive_v", -200,200,0,100),
              ("w", "rail_w", "drive_w", 10,250,120,100),
              ("a", "finger_a", "drive_a", 0,25,25,40),
              ("b", "finger_b", "drive_b", 0,25,25,40)]
axes = [dict(axis_id=n,unit="mm",minimum=lo,maximum=hi,neutral=home,max_rate=rate)
        for n,j,a,lo,hi,home,rate in axis_specs]
definition = dict(machine_id="gantry-manipulation",axes=axes)
contact = dict(jaw_groups=[["jaw_a"],["jaw_b"]],objects=["payload"],minimum_force_n=.01)
def action(name, targets, grip=False):
    completion = dict(source="simulated",positions=not grip,tolerance=.5,conditions=[],
                      dwell_s=.2,timeout_s=12)
    if grip:
        completion["bilateral"]=contact
    return dict(action_id=name,handler="grip" if grip else "move",parameters={},parameter_axes={},
                targets=targets,rates={k:30 if k in ("a","b") else 40 for k in targets},
                tool_parameters=[],completion=completion)
arm=action("arm_joints",{})
arm["parameters"]={a["axis_id"]:dict(minimum=a["minimum"],maximum=a["maximum"]) for a in axes[:3]}
arm["parameter_axes"]={n:n for n in ("u","v","w")}
arm["rates"]={n:40 for n in ("u","v","w")}
close=action("close_gripper",{"b":0},True)
close["parameters"]={"position":dict(minimum=0,maximum=25)}
close["parameter_axes"]={"position":"a"}
close["rates"]["a"]=30
actions=[arm,action("open_gripper",{"a":25,"b":25}),close]
config=dict(format="forma.mujoco-joints",version=1,definition=definition,model="model.xml",
            artifacts=[dict(path="model.xml",sha256=hashlib.sha256(xml.encode()).hexdigest())],
            bindings={n:dict(joint=j,actuator=a,control="position") for n,j,a,*_ in axis_specs},
            physical_limits=dict(penetration_mm=3.,joint_linear_mm=1.,joint_angular_degree=1.,
                                 check_gravity_at_neutral=True),
            interactive_actions=[a["action_id"] for a in actions],gripper_contact=contact,
            cartesian=dict(site="working_point",axes=["u","v","w"],action_id="arm_joints"))
# Canonical JSON floats must match serde_json's representation (use integral values for integral metadata).
config["physical_limits"].update(penetration_mm=3,joint_linear_mm=1,joint_angular_degree=1)
pin=hashlib.sha256(json.dumps(config,sort_keys=True,separators=(",",":")).encode()).hexdigest()
package=dict(format="forma.machine-package",version=1,definition=definition,
             adapter=dict(configuration_sha256=pin),actions=actions)
bodies={"cube":"payload","target":"destination","fixed-jaw":"jaw_a","moving-jaw":"jaw_b"}
assets=[dict(id=k+"-asset",source_digest=hashlib.sha256((k+pin).encode()).hexdigest(),
             dimensions_xyz_m=[.03,.03,.03] if k=="cube" else [.02,.05,.024],
             project_revision=None) for k in bodies]
scene=dict(schema_version="0.1.0",id="gantry",revision=0,
           coordinates=dict(units="m",up_axis="Y",handedness="right"),
           room_width_depth_height_m=[2,2,2],assets=assets,regions=[],source_oi=None,
           instances=[dict(id=k,name=k,asset_id=k+"-asset",cloud_version_id=None,parent_id=None,
                           transform=dict(translation_m=[0,0,0],rotation_xyz_deg=[0,0,0]),visible=True) for k in bodies])
request=dict(scene=scene,identity=dict(epoch="gantry",runtime_revision=0,scene_revision=0,configuration_sha256=pin),
             frame=dict(model_frame="mujoco-world",scene_frame="scene-world",
                        rotation=[[1,0,0],[0,0,1],[0,-1,0]],translation_m=[0,0,0]),
             scope=dict(bodies=bodies,axes=[a["axis_id"] for a in axes],geoms=["floor","pad_a","pad_b","payload_geom","zone"],
                        tcp_site="working_point",gripper_axes=["a","b"]))
for name,value in [("configuration",config),("machine-package",package),("observation",request)]:
    (out/(name+".json")).write_text(json.dumps(value,indent=2)+"\n")
