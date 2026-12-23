"""Expand the pinned physical dimensions into paired workbench requests."""
import json
import math
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2] / "fixtures/surface-recipes"
CONFIG = json.loads((ROOT / "acceptance.json").read_text())
LIMITS = json.loads((ROOT / CONFIG["thresholds"]).read_text())


def case(spec: dict[str, Any], edit: int, level: int) -> dict[str, Any]:
    """Use analytic support coordinates, independent of the CAD integrator."""
    name = spec["id"]
    support = CONFIG["supports"][name]
    nodes = json.loads((ROOT / support["stock"]).read_text())["nodes"]
    radius, height, pitch = spec["radius_mm"][edit], spec["height_mm"], spec["pitch_mm"]
    target = support["target"]
    pattern = None
    origin = [0.5, 0.5]
    tests = []
    blocked = []
    seam = []
    volume = None
    if target == "sheet":
        def u(distance: float) -> float:
            """Inverse rational quadratic arc parameter at a given arc length."""
            return 0.5 + 0.5 * math.tan(distance/(2*radius))/math.tan(math.radians(spec["span_deg"]/4))

        surface = nodes[0]["feature"]["surface"]
        surface["tolerance_mm"] = LIMITS["chord_tolerance_mm"][level]
        for row in surface["net"]:
            for p in row:
                p[0] *= radius / spec["radius_mm"][0]
                p[1] *= radius / spec["radius_mm"][0]
        offset = spec["hole_offset_mm"][edit]
        hole = spec["hole_radius_mm"]
        left, center, right = [u(offset+i*hole) for i in (-1, 0, 1)]
        high, low = 0.5+hole/height, 0.5-hole/height
        surface["trims"] = [{"id": 7, "points": [[right,.5],[center,high],[left,.5],[center,low]],
                             "handles": [[x,y,math.sqrt(.5)] for x,y in
                                         [(right,high),(left,high),(left,low),(right,low)]]}]
        tests = [origin, [u(pitch), .5], [u(spec["hole_offset_mm"][1-edit]), .5]]
        blocked = [[center, .5], [u(offset+hole-.05), .5], [u(offset-hole+.05), .5]]
        tests.extend([[u(offset+hole+.05), .5], [u(offset-hole-.05), .5]])
        anchor = [radius,0,height/2]
    else:
        pattern = nodes.pop()
        nodes[0]["feature"]["radius"] = radius
        nodes[1]["feature"]["height"] = height
        p = pattern["feature"]["pattern"]
        delta = p["depth_mm"] * (1 if p["direction"] == "raise" else -1)
        volume = math.pi*(radius**2*height + p["count"]*p["width_mm"]*((radius+delta)**2-radius**2))
        if target == "cylinder":
            origin = [0, .5]
            tests = [origin, [0,.5+pitch/height], [1,.5], [.25,.5], [.75,.5]]
            seam = [0,2]
            anchor = [radius,0,height/2]
        else:
            tests = [origin,[.5+pitch/(2*radius),.5],[.75,.5],[.25,.5]]
            anchor = [0,0,height]
    owner = nodes[-1]["id"]
    nodes[-1]["finish"] = {"version":1, "seed":73, "layers":[{
        "id":"grain","effect":support["effect"],"target":target,"origin_uv":origin,
        "angle_deg":90 if target=="cylinder" else 0,"pitch_mm":pitch,"roughness":support["roughness"]}]}
    return dict(key=f"{name}-{edit}-{level}", name=name, radius=radius, height=height,
                view=support["view"], size=CONFIG["tile_px"][level], owner=owner,
                nodes=nodes, detail=pattern, probes=tests, blocked=blocked, seam=seam,
                anchor=anchor, volume=volume, pitch=pitch, span=max(110, radius*1.06 if target=="sheet" else 2*radius))


def shop_case(edit: int, level: int) -> dict[str, Any]:
    """Exercise the published ED128624 grip section and a deeper recut."""
    nodes = json.loads((ROOT/"detail/shop-grip.json").read_text())["nodes"]
    detail = nodes.pop()
    inch = 25.4
    r, h, width = 7*inch/16, 4.5*inch, inch/16
    depth = width + edit*0.5
    if edit:
        detail["feature"]["pattern"]["depth_mm"] = depth
    # Reference from the drawing and lathe instructions, independent of the JSON.
    volume = math.pi*(r*r*(h-5*width) + (r-depth)**2*5*width)
    return dict(key=f"shop-{edit}-{level}", name="shop", radius=r, height=h,
                view=[-28,16], size=CONFIG["tile_px"][level], owner=2, nodes=nodes,
                detail=detail, probes=[[0,.5],[0,.5+2/h],[1,.5],[0,13.49375/h]],
                blocked=[], seam=[0,2], anchor=[r,0,h/2], volume=volume,
                pitch=2, span=h, floor_radius=r-depth)


def main(folder: Path) -> None:
    """Write one identical suite for the native and browser runners."""
    folder.mkdir(parents=True, exist_ok=True)
    suite = [case(s,e,l) for s in LIMITS["cases"] for e in range(2) for l in range(2)]
    suite.extend(shop_case(e,l) for e in range(2) for l in range(2))
    (folder / "suite.json").write_text(json.dumps(suite))


if __name__ == "__main__":
    main(Path(sys.argv[1]))
