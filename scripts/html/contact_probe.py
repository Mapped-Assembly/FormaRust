"""Isolate the blocked feed's steady contact response from the Forma scheduler."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import mujoco
from verify import ROOT, blocked


def probe() -> None:
    """Drive only the feed actuator to its target for four simulated seconds."""
    with TemporaryDirectory() as temp:
        cell = Path(temp) / "cell"
        blocked(ROOT / "fixtures/indexing-cell", cell)
        model = mujoco.MjModel.from_xml_path(str(cell / "model.xml"))
        data = mujoco.MjData(model)
        data.actuator("feed_motor").ctrl[0] = .07
        mujoco.mj_step(model, data, nstep=2000)
        print(json.dumps({"engine": mujoco.__version__, "time_s": data.time,
                          "feed_mm": float(data.joint("feed").qpos[0] * 1000)}))


if __name__ == "__main__":
    probe()
