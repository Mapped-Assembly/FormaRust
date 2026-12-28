"""Build reproducible subtractive and periodic cases for Rust and browser runs."""
import json
import math
from copy import deepcopy
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2] / "fixtures"


def fixture(name: str) -> list[dict[str, Any]]:
    """Read a workbench feature list without changing the original fixture."""
    return json.loads((ROOT / (name + ".json")).read_text())["nodes"]


def stock(cylinder: bool = False) -> list[dict[str, Any]]:
    """Return one finished stock extrusion with a single chart."""
    nodes = fixture("surface-recipes/brush")
    if cylinder:
        nodes[0]["feature"] = dict(kind="circle", radius=20, x=0, y=0)
        nodes[1]["feature"]["height"] = 42
        for layer in nodes[1]["finish"]["layers"]:
            layer.update(target="cylinder", origin_uv=[0,.5], angle_deg=90)
    return nodes


def subtract(nodes: list[dict[str, Any]], profile: dict[str, Any], height: float,
             **pose: float) -> list[dict[str, Any]]:
    """Append an arbitrary extrusion cutter to the preceding result."""
    i = len(nodes)+1
    return nodes + [
        dict(id=i,feature=profile),
        dict(id=i+1,feature=dict(kind="extrude",profile=i,height=height),pose=pose),
        dict(id=i+2,feature=dict(kind="boolean",left=i-1,right=i+1,mode="cut",exact=True))]


def main(folder: Path) -> None:
    """Generate named editable files shared by both hosts."""
    folder.mkdir(parents=True,exist_ok=True)
    cases = {}
    slot = dict(kind="rectangle",x=0,y=0,width=5,height=65)
    disk = dict(kind="circle",x=0,y=0,radius=6)
    cases["split"] = subtract(stock(),slot,8,z=-2)
    first = subtract(stock(),disk,9,x=-19,z=-3)
    cases["chain"] = subtract(first,dict(slot,width=8,height=27),6,x=15,z=-2,yaw=32)
    cases["tilted"] = subtract(stock(),disk,30,z=-10,pitch=30)
    cases["pocket"] = stock()+[dict(id=3,feature=dict(kind="pocket",body=2,width=20,height=10,x=0,y=0,depth=1))]
    cases["barrel"] = subtract(stock(True),dict(slot,width=20),60,x=21,z=-5)
    cases["crossbore"] = subtract(stock(True),disk,60,x=-30,z=21,pitch=90)
    # Unequal perpendicular cylinders need a bounded non-conic trim.
    cases["crossbore"][-1]["feature"]["exact"] = False
    base = dict(slot, width=20, height=16)
    cases["taper"] = stock() + [
        dict(id=3, feature=base),
        dict(id=4, feature=dict(base, width=10, height=8)),
        dict(id=5, feature=dict(kind="loft", profile=3, top=4, height=10),
             pose=dict(z=-2, yaw=23)),
        dict(id=6, feature=dict(kind="boolean", left=2, right=5, mode="cut", exact=True)),
    ]
    # A reentrant L section, with a straight oblique sweep through the plate.
    segments = [dict(length=n, angle=a, sweep=0) for n, a in
                [(16, 0), (8, 90), (8, 180), (8, 90), (8, 180)]]
    cases["oblique"] = stock() + [
        dict(id=3, feature=dict(kind="path", x=-8, y=-8, segments=segments, closing=0)),
        dict(id=4, feature=dict(kind="sweep", profile=3, height=10, dx=6, dy=2, bend=0),
             pose=dict(z=-2)),
        dict(id=5, feature=dict(kind="boolean", left=2, right=4, mode="cut", exact=True)),
    ]
    axis = dict(degree=2, knots=[0, 0, 0, 1, 1, 1])
    net = [[[x, y, 14 if x == y == 0 else 2, 1] for y in (-12, 0, 12)]
           for x in (-16, 0, 16)]
    cases["roof"] = stock() + [
        dict(id=3, feature=dict(kind="nurbs", patch=dict(u=axis, v=axis, steps=12, net=net)),
             pose=dict(z=-1)),
        dict(id=4, feature=dict(kind="boolean", left=2, right=3, mode="cut", exact=False)),
    ]
    # Nonplanar walls. Stock occupies z=0..3, tools span z=-1..4.
    def sweep(profile: dict[str, Any], x: float, dx: float, bend: float) -> list[dict[str, Any]]:
        """Cut the same plate using a quadratic translation of a sketch."""
        return stock() + [
            dict(id=3, feature=profile),
            dict(id=4, feature=dict(kind="sweep", profile=3, height=5, dx=dx, dy=0,
                                    bend=bend), pose=dict(x=x, z=-1)),
            dict(id=5, feature=dict(kind="boolean", left=2, right=4, mode="cut", exact=True)),
        ]

    cases["curved"] = sweep(dict(disk, radius=5), -12, 18, 5)
    cases["breakout"] = sweep(dict(slot, width=18, height=14), 32, 4, 4)
    cases["breakout"][-1]["feature"]["exact"] = False
    cases["elbow"] = sweep(cases["oblique"][2]["feature"], -4, 4, 4)
    cases["conical"] = stock() + [
        dict(id=3, feature=dict(disk, radius=9)),
        dict(id=4, feature=dict(disk, radius=4)),
        dict(id=5, feature=dict(kind="loft", profile=3, top=4, height=5), pose=dict(z=-1)),
        dict(id=6, feature=dict(kind="boolean", left=2, right=5, mode="cut", exact=True)),
    ]
    # 3-4-5 rotation, scaled to a 16 mm square.
    angle = 36.86989764584402
    rotated = dict(kind="path", x=-1.6, y=-11.2, closing=0, segments=[
        dict(length=16, angle=angle+90*i, sweep=0) for i in range(3)])
    cases["twist"] = stock() + [
        dict(id=3, feature=dict(base, width=16)),
        dict(id=4, feature=rotated),
        dict(id=5, feature=dict(kind="loft", profile=3, top=4, height=5), pose=dict(z=-1)),
        dict(id=6, feature=dict(kind="boolean", left=2, right=5, mode="cut", exact=True)),
    ]
    cases["paired"] = sweep(dict(disk, radius=5), -20, 4, 4) + [
        dict(id=6, feature=dict(disk, radius=9)),
        dict(id=7, feature=dict(disk, radius=4)),
        dict(id=8, feature=dict(kind="loft", profile=6, top=7, height=5), pose=dict(x=16,z=-1)),
        dict(id=9, feature=dict(kind="boolean", left=5, right=8, mode="cut", exact=True)),
    ]
    cases["side_twist"] = deepcopy(cases["twist"])
    cases["side_twist"][4]["pose"]["x"] = 35
    cases["side_twist"][5]["feature"]["exact"] = False
    for name in ("conical", "curved", "twist"):
        blind = deepcopy(cases[name])
        blind[-2]["pose"]["z"] = 1
        cases["blind_"+name] = blind

    # One indexed shell. Cylinder reconstruction requires explicit consent.
    n = 16
    vertices = [[6*math.cos(i*math.tau/n), 6*math.sin(i*math.tau/n), z]
                for z in (-1, 4) for i in range(n)]
    faces = []
    for i in range(n):
        j = (i+1) % n
        faces.extend([[i, j, j+n], [i, j+n, i+n]])
        if 0 < i < n-1:
            faces.extend([[0, j, i], [n, i+n, j+n]])
    cases["prism"] = stock() + [
        dict(id=3, feature=dict(kind="mesh", vertices=vertices, triangles=faces)),
        dict(id=4, feature=dict(kind="boolean", left=2, right=3, mode="cut", exact=True)),
    ]
    cases["recovered"] = deepcopy(cases["prism"])
    cases["recovered"][2]["feature"]["cylinder_tolerance_mm"] = 0.12
    for name in ("sleeve","torus"):
        nodes = fixture("surface177/"+name)
        recipe = fixture("surface-recipes/plate")[0]["finish"]
        recipe["layers"][0].update(origin_uv=[0,.1],pitch_mm=4,angle_deg=90)
        nodes[0]["finish"] = recipe
        cases[name] = nodes
    for name,nodes in cases.items():
        (folder/(name+".forma.json")).write_text(json.dumps(dict(version=1,nodes=nodes),indent=2)+"\n")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
