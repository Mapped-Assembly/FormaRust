"""Generate the two-axis, spring-gate transfer workcell for the live fork trial."""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "portability"))
from instance_motion import digest, encode, fixture, write_package

# A compliant stop lets the slide reach its command with either gate setting.
# The unactuated return spring can carry the carton back out of the target.
# Carton guides constrain side motion and tilt only. Its height and travel
# depend on bed support, friction, and contact with the two moving bodies.
MODEL = """<mujoco model="spring-gate">
  <option timestep=".002"/>
  <default>
    <geom type="box" friction=".03 .001 .001" solref=".008 1"/>
    <default class="frame">
      <geom contype="0" conaffinity="0" mass="0" rgba=".13 .20 .28 1"/>
    </default>
  </default>
  <worldbody>
    <body name="bed" pos="-.85 0 -.035">
      <geom name="base" size=".25 .07 .01" rgba=".68 .74 .80 1"/>
      <geom name="skirt" class="frame" pos="0 0 -.021" size=".245 .067 .011"/>
      <geom name="near-runner" class="frame" pos="0 -.058 .016" size=".244 .006 .006"/>
      <geom name="far-runner" class="frame" pos="0 .058 .016" size=".244 .006 .006"/>
      <geom name="infeed-foot" class="frame" pos="-.204 0 -.044" size=".023 .065 .012"/>
      <geom name="outfeed-foot" class="frame" pos=".204 0 -.044" size=".023 .065 .012"/>
      <geom name="drive-case" class="frame" pos="-.168 0 .034" size=".082 .035 .024"/>
      <geom name="drive-cap" class="frame" pos="-.242 0 .034" size=".008 .036 .025" rgba=".25 .41 .55 1"/>
      <geom name="drive-stop" class="frame" pos="-.09 0 .034" size=".004 .032 .025" rgba=".25 .41 .55 1"/>
    </body>
    <body name="link-west" pos="-1 0 0">
      <joint name="axis-west" type="slide" axis="1 0 0" range="0 .2"/>
      <geom name="pusher" pos=".074 0 0" size=".006 .032 .02" mass="1" rgba=".07 .55 .68 1"/>
      <geom name="ram" class="frame" pos="-.016 0 0" size=".084 .014 .012" rgba=".45 .58 .67 1"/>
      <body name="gate-carriage" pos=".21 0 0">
        <joint name="recoil" type="slide" axis="1 0 0"/>
        <geom name="rail-bearing" class="frame" pos="0 .058 -.006" size=".018 .011 .007"/>
        <geom name="upright" class="frame" pos="0 .062 .055" size=".011 .007 .055" mass=".05"/>
        <geom name="finial" class="frame" pos="0 .062 .114" size=".014 .01 .004"/>
        <body name="stage-west" pos="0 0 .01" gravcomp="1">
          <joint name="y-west" type="slide" axis="0 0 1" range="0 .12"/>
          <geom name="gate" size=".006 .045 .031" mass=".05" rgba=".89 .20 .16 1"/>
          <geom name="lift-bearing" class="frame" pos="0 .056 0" size=".013 .011 .01" rgba=".33 .46 .58 1"/>
        </body>
      </body>
    </body>
    <body name="carton" pos="-.865 0 0">
      <joint name="travel" type="slide" axis="1 0 0" damping=".2"/>
      <joint name="settle" type="slide" axis="0 0 1"/>
      <geom name="load" size=".02 .02 .025" mass=".05" rgba=".94 .57 .18 1"/>
    </body>
  </worldbody>
  <!-- The carriage slides on the machine's moving root. Their summed
       positions measure the return spring extension relative to the bed. -->
  <tendon>
    <fixed name="gate-return" stiffness="7" damping=".55" springlength="0">
      <joint joint="axis-west" coef="1"/>
      <joint joint="recoil" coef="1"/>
    </fixed>
  </tendon>
  <actuator>
    <position name="servo-west" joint="axis-west" kp="4000" kv="90"/>
    <position name="y-servo-west" joint="y-west" kp="2000" kv="16"/>
  </actuator>
</mujoco>
"""


def goal(stroke: int, lift: int) -> dict[str, int]:
    """Return the two authorized actuator goals in millimetres."""
    return {"axis-west": stroke, "y-west": lift}


def build(folder: Path) -> dict[str, Any]:
    """Write the pinned single-machine inputs and return the branch programs."""
    cell = fixture("xy", ("west", "east"), 0)
    cell["model.xml"] = MODEL
    config = cell["configuration.json"]
    package = cell["machine-package.json"]
    observation = cell["observation.json"]
    scene = observation["scene"]
    # Use only the first instance of the portable XY control fixture. Its
    # second actuator now lifts a counterbalanced stop along model Z.
    scene["instances"] = scene["instances"][:1]
    scene["dependencies"] = scene["dependencies"][:1]
    observation["scope"]["bodies"].pop("east")
    observation["scope"]["agent_instances"] = ["west"]
    controls = config["instance_controls"]
    controls["instances"].pop("east")
    root = {"world_id": "delivery-lane", "run_id": "spring-gate-01"}
    controls.update(root)
    observation["scope"]["control"].update(root)
    scene["id"] = controls["scene_id"] = config["definition"]["machine_id"] = (
        "spring-gate"
    )
    observation["identity"]["epoch"] = "boot-spring-gate"
    scene["dependencies"][0]["runtime_owner"]["epoch"] = observation["identity"][
        "epoch"
    ]
    config["bindings"].pop("axis-east")
    config["bindings"].pop("y-east")
    config["definition"]["axes"] = config["definition"]["axes"][:2]
    config["interactive_actions"] = ["drive-west"]
    package["actions"] = package["actions"][:1]
    package["actions"][0]["completion"]["tolerance"] = 0.25
    source = digest(MODEL)
    config["artifacts"][0]["sha256"] = source
    scene["assets"][0].update(
        id="transfer-slide",
        manifest_path="assets/transfer-slide/v1/manifest.json",
        dimensions_xyz_m=[0.5, 0.212, 0.14],
        source_digest=source,
    )
    scene["instances"][0]["asset_id"] = "transfer-slide"
    controls["instances"]["west"].update(
        asset_id="transfer-slide", source_digest=source
    )
    config["live_inventory"] = {
        "schema_id": "forma.inventory/1",
        "account": "source",
        "capacity": 1,
        "machines": ["west"],
        "tools": [],
        "initial": [
            {
                "at": "source",
                "source": "delivery-1",
                "entity": {
                    "id": "lot",
                    "components": [
                        {"material": "carton", "unit": "piece", "quantity": 1}
                    ],
                },
            }
        ],
        "warehouse": {"dock": "dock", "receiving_slots": 1, "dispatch_per_tick": 1},
    }
    transfer = config["live_transfer"] = {
        "id": "pull-1",
        "owner": "west",
        "lot": "lot",
        "payload": "carton",
        "support": "bed",
        "destination": "outbound",
        "destination_mm": [-750, 0, 0],
        "tolerance_mm": 20,
        "minimum_support_n": 0.2,
    }
    pin = digest(encode(config))
    package["adapter"]["configuration_sha256"] = pin
    observation["identity"]["configuration_sha256"] = pin
    write_package(folder, cell)
    # A common obstruction and withdrawal leave the carton between
    # stations. Only the lift command changes in the two subsequent trials.
    return {
        **transfer,
        "transfer": transfer["id"],
        "driver": "link-west",
        "gate": "stage-west",
        "parent": [goal(95, 0), goal(20, 0)],
        "blocked": [goal(20, 0), goal(143, 0), goal(20, 0)],
        "recovered": [goal(20, 80), goal(143, 80), goal(20, 80)],
    }
