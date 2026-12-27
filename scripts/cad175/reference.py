"""Optional independent read-only STEP and dynamics comparison, after both hosts stop."""
from __future__ import annotations

from hashlib import sha256
import json
import math
import sys
from typing import Any

from OCP.Bnd import Bnd_Box
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer

from cases import LIMITS, ROOT, cases

OUT = ROOT / "target/cad175"


def read(name: str, case: dict[str, Any]) -> dict[str, Any]:
    """Transfer B-reps, measure each body, then predict an undamped spring response."""
    reader = STEPControl_Reader()
    path = OUT / f"{name}.step"
    if reader.ReadFile(str(path)) != IFSelect_RetDone or not reader.TransferRoots():
        raise ValueError("STEP transfer failed")
    shape = reader.OneShape()
    if not BRepCheck_Analyzer(shape).IsValid():
        raise ValueError("Invalid STEP topology")
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    volumes = []
    while solids.More():
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(solids.Current(), props, 1e-10, True, True)
        volumes.append(props.Mass())
        solids.Next()
    if len(volumes) != case.get("count", 1) or min(volumes) <= 0:
        raise ValueError(f"Bad solids: {volumes}")
    # On this two-piece stage the smaller solid is the movable carriage.
    moving = min(volumes) if "moving_id" in case else sum(volumes)
    omega = math.sqrt(case["k"] / (moving * 2700e-9))
    return {"volumes": volumes, "bounds": list(box.Get()),
            "motion": [[10*(1-math.cos(omega*t)),10*omega*math.sin(omega*t)]
                       for t in (.05,.10,.15,.20)]}


def main() -> int:
    """Record each discrepancy without generating or repairing any geometry."""
    report = json.loads((OUT/"results.json").read_bytes())
    results: dict[str, Any] = {}
    errors = []
    suite = cases()
    for name, limits in LIMITS["analytic"].items():
        case = suite[name]
        for host in ("native", "wasm"):
            key = f"{host}-{name}"
            try:
                actual = report["cases"][name][host]
                if sha256((OUT/f"{key}.step").read_bytes()).hexdigest() != actual["hashes"]["step"]:
                    raise ValueError("Unpinned STEP artifact")
                ref = results[key] = read(key, case)
                dv = abs(sum(ref["volumes"])-case["volume_mm3"])
                db = max(abs(x-y) for x,y in zip(ref["bounds"],case["lo"]+case["hi"],strict=True))
                tol = LIMITS["independent_step"]
                if not (dv <= tol["volume_abs"] and db <= tol["bounds_abs"]):
                    raise ValueError(f"STEP deviations {dv} mm3, {db} mm")
                for a,b in zip(actual["motion"],ref["motion"],strict=True):
                    if not all(abs(x-y)<=t for x,y,t in zip(a,b,limits[2:],strict=True)):
                        raise ValueError("Response outside reference tolerance")
            except Exception as error:
                errors.append(f"{key}: {error}")
    (OUT/"reference.json").write_text(json.dumps({"measurements":results, "failures":errors},
                                                 indent=2, allow_nan=False)+"\n")
    print(errors)
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
