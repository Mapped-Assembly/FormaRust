"""Independently transfer the migration exports after the native worker exits."""
from __future__ import annotations

import json
import math
from hashlib import sha256

from reference import OUT, ROOT, read


def main() -> None:
    """Validate every pinned solid, including the poles and periodic seams."""
    report = json.loads((OUT / "verified.json").read_bytes())
    generators = report["cases"]["generators"]
    if set(generators) != set(json.loads((ROOT / "fixtures/cad175/generators.json").read_bytes())):
        raise ValueError("Incomplete generator evidence")
    for name, generator in generators.items():
        key = f"generators/{name}"
        if sha256((OUT / f"{key}.step").read_bytes()).hexdigest() != generator["sha256"]:
            raise ValueError(f"{name} STEP digest mismatch")
        expected = generator["volumes"]
        actual = read(key, {"count": len(expected), "k": 1})["volumes"]
        if not math.dist(sorted(actual), sorted(expected)) <= 1e-6:
            raise ValueError(f"{name} solid volumes changed")
        print(f"{name}  {len(actual)} valid STEP solids")
    rows = report["cases"]["geometry"]
    pinned = json.loads((ROOT / "fixtures/cad175/geometry.json").read_bytes())
    if set(rows) != set(pinned):
        raise ValueError("Incomplete geometry evidence")
    for name, row in rows.items():
        key = f"geometry/{name}"
        if sha256((OUT / f"{key}.step").read_bytes()).hexdigest() != row["sha256"]["model.step"]:
            raise ValueError(f"{name} STEP digest mismatch")
        result = read(key, {"k": 1})
        geometry = row["geometry"]
        bounds = geometry["bounds_min_xyz_mm"] + geometry["bounds_max_xyz_mm"]
        dv = abs(result["volumes"][0] - geometry["volume_mm3"])
        db = math.dist(result["bounds"], bounds)
        if not (dv <= 1e-6 and db <= 1e-6):
            raise ValueError(f"{name} STEP deviations {dv} mm³, {db} mm")
        print(f"{name}  volume error {dv:.4g} mm³  bounds error {db:.4g} mm")


if __name__ == "__main__":
    main()
