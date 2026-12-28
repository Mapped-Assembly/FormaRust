"""Independent analytic controls and P0 fixture expansion for the P4 comparison."""
from __future__ import annotations

from hashlib import sha256
import json
import math
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "fixtures/cad175"
LIMITS = json.loads((DATA / "parity/limits.json").read_bytes())
Record = dict[str, Any]


def primitive(shape: str, size: list[int], x: int = 0, y: int = 0, z: int = 0,
              cut: bool = False) -> Record:
    """Build an explicitly centred solid declaration."""
    axes = ("x_mm", "y_mm", "z_mm")
    return {"shape": shape, "operation": "cut" if cut else "add",
            "size": dict(zip(axes, size, strict=True)), "center": dict(zip(axes, (x, y, z)))}


def holdouts() -> dict[str, Record]:
    """Author unseen geometry with hand-derived volumes and extrema."""
    pump = [primitive("cylinder", [80, 80, 12])]
    for x, y, d in [(0, 0, 20), (25, 0, 6), (-25, 0, 6), (0, 25, 6), (0, -25, 6)]:
        pump.append(primitive("cylinder", [d, d, 14], x, y, cut=True))
    # A common 80 x 14 recess opens into three ports through the remaining 20 mm.
    block = [primitive("box", [96, 44, 24]), primitive("box", [80, 14, 6], z=11, cut=True)]
    block.extend(primitive("cylinder", [10, 10, 28], x, cut=True) for x in (-28, 0, 28))
    stage = [
        {"id": 1, "feature": {"kind": "rectangle", "width": 100, "height": 20, "x": 0, "y": 0}},
        {"id": 2, "feature": {"kind": "extrude", "profile": 1, "height": 6}},
        {"id": 3, "feature": {"kind": "rectangle", "width": 22, "height": 24, "x": 0, "y": 0}},
        {"id": 4, "feature": {"kind": "extrude", "profile": 3, "height": 10}, "pose": {"z": 6}}]
    # Bridge with two feet. All three pieces translate together.
    bridge = [
        {"id": 1, "feature": {"kind": "rectangle", "width": 8, "height": 16, "x": 0, "y": 0}},
        *[{"id": i, "feature": {"kind": "extrude", "profile": 1, "height": 30},
           "pose": {"x": x}} for i, x in [(2, -24), (3, 24)]],
        {"id": 4, "feature": {"kind": "rectangle", "width": 60, "height": 16, "x": 0, "y": 0}},
        {"id": 5, "feature": {"kind": "extrude", "profile": 4, "height": 7}, "pose": {"z": 30}}]
    axis = {"degree": 2, "knots": [0, 0, 0, 1, 1, 1]}
    net = [[[x, y, 26 if (x, y) == (15, 10) else 8, 1] for y in (0, 10, 20)] for x in (0, 15, 30)]
    roof = [{"id": 1, "feature": {"kind": "nurbs", "patch": {
        "u": axis, "v": axis, "net": net, "steps": 32}}}]
    return {
        "pump_cover": dict(operations=pump, volume_mm3=12*math.pi*(1600-100-36),
                           lo=[-40,-40,-6], hi=[40,40,6]),
        "manifold": dict(operations=block, volume_mm3=96*44*24-80*14*4-3*math.pi*25*20,
                         lo=[-48,-22,-12], hi=[48,22,12]),
        "linear_stage": dict(nodes=stage, volume_mm3=17280, moving_id=4, moving_volume=5280,
                             count=2, lo=[-50,-12,0], hi=[50,12,16]),
        "assembly": dict(nodes=bridge, volume_mm3=14400, count=3, lo=[-30,-8,0], hi=[30,8,37]),
        "freeform": dict(nodes=roof, volume_mm3=30*20*(8+18/9), lo=[0,0,0], hi=[30,20,12.5])
    }


def cases() -> dict[str, Record]:
    """Include every pinned input and guard against silently dropped controls."""
    pins = json.loads((DATA / "sources.json").read_bytes())
    inputs = (DATA / "cases.json").read_bytes().replace(b"\r\n", b"\n")
    table = (ROOT / "fixtures/authoring/table.json").read_bytes().replace(b"\r\n", b"\n")
    if (sha256(inputs).hexdigest() != pins["case_sha256"] or
            sha256(table).hexdigest() != pins["pins"]["OpenForma"]["files"]["tests/assets/fixtures/table.json"]):
        raise ValueError("P0 input drift")
    suite = json.loads(inputs)
    suite["table"]["spec"] = json.loads(table)
    suite.update(holdouts())
    if set(suite) != set(LIMITS["analytic"]) | set(LIMITS["reject"]) | {"plate_publication"}:
        raise ValueError("Fixture and tolerance inventories differ")
    for name, case in suite.items():
        if "operations" in case:
            case["spec"] = {"schema_id": "forma.solid-asset/1", "operations": case.pop("operations")}
        spec = case.get("spec", {})
        if "repeat" in spec:
            case["spec"] = {"schema_id": "forma.solid-asset/1",
                            "operations": [spec["operation"]] * spec["repeat"]}
        if name in LIMITS["analytic"]:
            # Fixed N/m by stock class. Both revisions use the same fixture.
            case["k"] = {"box": 0.01, "translate": 0.01, "cylinder": 0.01, "union": 0.3,
                         "table": 3000, "linear_stage": 1, "assembly": 2, "freeform": 1}.get(name, 10)
    return suite
