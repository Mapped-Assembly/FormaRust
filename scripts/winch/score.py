"""Score independent benchmark observations. Missing evidence fails closed."""
import json
import math
import sys
from pathlib import Path
from reference import targets


def score(actual: object, expected: object, path: str = "") -> None:
    """Reject absent, malformed, nonfinite or out-of-envelope observations."""
    if isinstance(expected, dict):
        if not isinstance(actual, dict):
            raise ValueError(f"{path}: expected observation map")
        for key, value in expected.items():
            if key not in actual:
                raise ValueError(f"{path}/{key}: missing evidence")
            score(actual[key], value, f"{path}/{key}")
        if "stored" in expected:
            if abs(actual["work"] - actual["stored"] - actual["losses"]) > max(
                .001, .01 * abs(actual["work"])
            ):
                raise ValueError(f"{path}: energy imbalance")
        return
    if type(actual) not in (float, int) or not math.isfinite(actual):
        raise ValueError(f"{path}: expected finite number")
    floor = {"amps": .02, "source_amps": .02, "rise": .002,
             "velocity": .0002, "height": .0002}.get(path.split("/")[-1], .001)
    tol = {"fuse_s": .001, "thermal_s": .1}.get(path.strip("/"), max(floor, .01*abs(float(expected))))
    if abs(actual - float(expected)) > tol:
        raise ValueError(f"{path}: measured {actual}, reference {expected}")


if __name__ == "__main__":
    score(json.loads(Path(sys.argv[1]).read_text()), targets())
