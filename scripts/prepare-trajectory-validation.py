"""Separate P5.4 experiment fixtures; frozen P5 inputs are never edited."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
from typing import Any

repo = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("output", type=Path)
parser.add_argument("--sparse-checkout", action="store_true", help="Fetch selected replay blobs from Git")
args = parser.parse_args()
out = args.output.resolve()
out.mkdir(parents=True, exist_ok=False)
cases = []
base = repo / "fixtures/grasp-gantry"


def derive(name: str, obstacle: str = "", self_collision: bool = False,
           source: Path = base) -> str:
    """Copy the source and pin the modified model without changing physical limits."""
    dest = out / "fixtures" / name
    shutil.copytree(source, dest)
    xml = (dest / "model.xml").read_text()
    if self_collision:
        # A rail-mounted guard is part of the mechanism; moving jaws can hit it.
        xml = xml.replace('<body name="carriage_y">', '<geom name="rail_guard" type="box" pos="0 .08 .12" size=".07 .01 .04" mass=".1"/><body name="carriage_y">')
    else:
        xml = xml.replace("</worldbody>", obstacle + "</worldbody>")
    (dest / "model.xml").write_bytes(xml.encode())
    config = json.loads((dest / "configuration.json").read_text())
    package = json.loads((dest / "machine-package.json").read_text())
    obs = json.loads((dest / "observation.json").read_text())
    # Model hashes are pins, not changes to force, joint or penetration limits.
    for value in config.get("artifacts", []):
        if value.get("path") == "model.xml":
            value["sha256"] = hashlib.sha256(xml.encode()).hexdigest()
    obs["scope"]["geoms"] += [g for g in ["obstacle", "rail_guard"] if f'name="{g}"' in xml and g not in obs["scope"]["geoms"]]
    pin = hashlib.sha256(json.dumps(config, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    package["adapter"]["configuration_sha256"] = pin
    obs["identity"]["configuration_sha256"] = pin
    for name, data in [("configuration.json",config),("machine-package.json",package),("observation.json",obs)]:
        (dest/name).write_text(json.dumps(data,indent=2)+"\n")
    return str(dest)

plain = derive("gantry")
wall = derive("gantry-obstacle", '<geom name="obstacle" type="box" pos=".22 0 .12" size=".015 .07 .05" rgba=".9 .1 .1 1"/>')
self_hit = derive("gantry-self", self_collision=True)


def add(id: str, fixture: str, parameters: dict[str, int] | None = None, **kw: Any) -> None:
    """Record one trajectory proposal and its setup for both hosts."""
    cases.append(dict(id=id,fixture=fixture,parameters=parameters,**kw))


add("gantry-unobstructed",plain,dict(u=300,v=0,w=120))
add("support-contact",plain,dict(u=120,v=0,w=120))
add("obstructed-intermediate",wall,dict(u=320,v=0,w=120))
add("alternative-around",wall,dict(u=320,v=0,w=120),
    setup=[dict(u=120,v=-140,w=120),dict(u=320,v=-140,w=120)])
add("robot-self-collision",self_hit,dict(u=120,v=140,w=120))
add("unreachable-endpoint",plain,position_scene_m=[5,5,5])
add("stale-revision",plain,dict(u=200,v=0,w=120),reject="stale")
add("unauthorized-action",plain,dict(u=200,v=0,w=120),reject="unauthorized")
budget = out/"fixtures/gantry-budget"
shutil.copytree(self_hit,budget)
xml=(budget/"model.xml").read_text().replace('timestep=".002"','timestep=".0005"')
(budget/"model.xml").write_text(xml)
c=json.loads((budget/"configuration.json").read_text())
c["artifacts"][0]["sha256"]=hashlib.sha256(xml.encode()).hexdigest()
pin=hashlib.sha256(json.dumps(c,sort_keys=True,separators=(",",":")).encode()).hexdigest()
p=json.loads((budget/"machine-package.json").read_text());p["adapter"]["configuration_sha256"]=pin
o=json.loads((budget/"observation.json").read_text());o["identity"]["configuration_sha256"]=pin
for n,v in [("configuration.json",c),("machine-package.json",p),("observation.json",o)]:
    (budget/n).write_text(json.dumps(v,indent=2)+"\n")
add("preview-step-budget",str(budget),dict(u=120,v=140,w=120),budget=True)

# Restore only the three recorded sessions and their original models. V3 stores
# the hold policy and updated pins separately from the shared P5.3 input blobs.
replays = out / "replays"
required = {"failure-5101": True, "reference-5105": False, "gantry-reference": False}
subprocess.run([
    sys.executable, str(repo / "scripts/reproduce-contact-fixtures.py"),
    str(repo / "evidence/embodied-p5.3"), str(replays), "--manifest", "legacy-cases.json",
    *(["--sparse-checkout"] if args.sparse_checkout else []),
    *(arg for case in required for arg in ("--case", case)),
], check=True)
policies = repo / "evidence/embodied-p5.3-v3/raw/experiments/fixtures/hold-2n"
for spec in json.loads((replays / "legacy-cases.json").read_text()):
    source = Path(spec["fixture"])
    held = out / "fixtures" / ("held-" + spec["id"])
    shutil.copytree(source, held)
    policy = policies / source.name
    for filename in ("configuration.json", "machine-package.json", "observation.json",
                     "contact-control-experiment.json"):
        shutil.copyfile(policy / filename, held / filename)
    add(held.name, str(held), session=spec["session"], lift=True,
        expected_loss=required[spec["id"]])
    if spec["id"] == "gantry-reference":
        carried = derive(
            "carried-payload-obstacle",
            '<geom name="obstacle" type="box" pos=".22 .025 .065" size=".008 .008 .005" rgba=".9 .1 .1 1"/>',
            source=held,
        )
        add("carried-payload-collision", carried, session=spec["session"], lift=True,
            expected_loss=True, expected_pair=["obstacle", "payload_geom"])

if len(cases) != 13 or len({case["id"] for case in cases}) != 13:
    raise ValueError("Expected exactly 13 distinct trajectory trials")
(out/"cases.json").write_text(json.dumps(cases,indent=2)+"\n")
(out/"protocol.json").write_text(json.dumps(dict(
    purpose="Matched forecast versus ordinary execution, no inference",
    tuning="New obstacle fixtures are exploratory; preserve every attempt. Frozen P5 fixtures unchanged.",
    classification="Fault or grasp loss is adverse; contact changes alone are advisory. Unknowns excluded from binary accuracy.",
    physical_limits=json.loads((base/"configuration.json").read_text())["physical_limits"]),indent=2)+"\n")
