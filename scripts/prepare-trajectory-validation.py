"""Separate P5.4 experiment fixtures; frozen P5 inputs are never edited."""
import hashlib
import json
from pathlib import Path
import shutil
import sys

repo = Path(__file__).resolve().parents[1]
out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=False)
cases = []
base = repo / "fixtures/grasp-gantry"
def derive(name, obstacle="", self_collision=False):
    dest = out / "fixtures" / name
    shutil.copytree(base, dest)
    xml = (dest / "model.xml").read_text()
    if self_collision:
        # A rail-mounted guard is part of the mechanism; moving jaws can hit it.
        xml = xml.replace('<body name="carriage_y">', '<geom name="rail_guard" type="box" pos="0 .08 .12" size=".07 .01 .04" mass=".1"/><body name="carriage_y">')
    else:
        xml = xml.replace("</worldbody>", obstacle + "</worldbody>")
    (dest / "model.xml").write_text(xml)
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
def add(id, fixture, parameters=None, **kw):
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
prior=Path.home()/"forma-p53-v3/experiments/v3.json"
if prior.exists():
    for spec in json.loads(prior.read_text()):
        if spec["id"] in ["failure-5101","reference-5105","gantry-reference"]:
            add("held-"+spec["id"],spec["fixture"],session=spec["session"],lift=True)
        if spec["id"]=="gantry-reference":
            carried=out/"fixtures/carried-payload-obstacle"
            shutil.copytree(spec["fixture"],carried)
            xml=(carried/"model.xml").read_text().replace("</worldbody>",'<geom name="obstacle" type="box" pos=".22 .025 .065" size=".008 .008 .005" rgba=".9 .1 .1 1"/></worldbody>')
            (carried/"model.xml").write_text(xml)
            c=json.loads((carried/"configuration.json").read_text())
            for artifact in c["artifacts"]:
                if artifact["path"]=="model.xml":artifact["sha256"]=hashlib.sha256(xml.encode()).hexdigest()
            pin=hashlib.sha256(json.dumps(c,sort_keys=True,separators=(",",":")).encode()).hexdigest()
            p=json.loads((carried/"machine-package.json").read_text());p["adapter"]["configuration_sha256"]=pin
            o=json.loads((carried/"observation.json").read_text());o["identity"]["configuration_sha256"]=pin
            o["scope"]["geoms"].append("obstacle")
            for n,v in [("configuration.json",c),("machine-package.json",p),("observation.json",o)]:
                (carried/n).write_text(json.dumps(v,indent=2)+"\n")
            add("carried-payload-collision",str(carried),session=spec["session"],lift=True)
(out/"cases.json").write_text(json.dumps(cases,indent=2)+"\n")
(out/"protocol.json").write_text(json.dumps(dict(
    purpose="Matched forecast versus ordinary execution, no inference",
    tuning="New obstacle fixtures are exploratory; preserve every attempt. Frozen P5 fixtures unchanged.",
    classification="Fault or grasp loss is adverse; contact changes alone are advisory. Unknowns excluded from binary accuracy.",
    physical_limits=json.loads((base/"configuration.json").read_text())["physical_limits"]),indent=2)+"\n")
