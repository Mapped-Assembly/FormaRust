"""Exercise M3 through the native service. Only physical inputs are scheduled."""
import json
import subprocess
from typing import Any



Doc = dict[str, Any]


def require(condition: bool, message: str) -> None:
    """Keep qualification assertions enabled even under optimized Python."""
    if not condition:
        raise ValueError(message)


def execute(binary: str, doc: Doc) -> Doc:
    """Collect an independent run, including all transitions and measured states."""
    result = json.loads(subprocess.check_output(
        [binary, "electromechanical"], input=json.dumps(doc), text=True))
    if "thermal_bench" in doc:
        return result
    require(result["engine"] == "4.1.0", "unexpected engine")
    steps = doc["steps_per_ms"]
    require(result["accepted_ticks"] == steps * doc["duration_ms"], "partial run")
    for ms in range(1, doc["duration_ms"] + 1):
        row = result["samples"][str(ms)]
        require(row["tick"] == ms * steps and row["tension_n"] > 0, "tick or tension")
        residual = abs(row["work"] - row["losses"] - row["stored"])
        require(residual <= max(.001, .01 * abs(row["work"])), "energy balance")
    return result


def jam(binary: str, base: Doc, report: Doc, traces: Doc) -> None:
    """Separate prospective dose, interruption and explicit recovery."""
    steps = base["steps_per_ms"]
    for name, limit, duration in (("short", 35, 50), ("sustained", 35, 300), ("limited", 12, 300)):
        doc = dict(base, locked=True, duration_ms=duration, settings=dict(limit=limit, fuse=None))
        trial = execute(binary, doc)
        traces[name] = trial
        row = trial["samples"][str(duration)]
        require(abs(row["constraint_n"]) > 100 and abs(row["velocity"]) < 1e-5, "stop reaction")
        require(abs(row["constraint_n"] - row["reaction_n"]) < .1, "reaction balance")
        require(abs(row["amps"] - limit) < .01, "winding regulation")
        report[name] = dict(dose=row["control"]["dose"], clamp_bus=row["source_amps"])
        doc["settings"]["fuse"] = 100
        if name == "sustained":
            doc.update(duration_ms=500, actions=[[300, "release"], [350, "replace"], [400, "rearm"]])
        else:
            doc.update(duration_ms=duration + 100, actions=[[duration, "release"]])
        if name == "short":
            # A powered restart can still exhaust the remaining fuse budget.
            restart = execute(binary, doc)
            traces["powered_restart"] = restart
            trips = [e for e in restart["events"] if e["cause"] == "source_i2t"]
            require(len(trips) == 1 and trips[0]["tick"] > duration * steps, "post-release dose")
            doc["movement"] = dict(after_ms=duration, instance="plug", translation_m=[-.48, 0, 0])
        active = execute(binary, doc)
        traces[name + "_active"] = active
        events = [e for e in active["events"] if e["cause"] == "source_i2t"]
        rows = active["samples"]
        if name == "sustained":
            require(len(events) == 1, "expected one fuse opening")
            report["fuse_s"] = events[0]["tick"] / (1000 * steps)
            require(rows["151"]["source_amps"] == 0 < rows["151"]["amps"], "freewheel")
            require(rows["300"]["amps"] < .3, "current decay")
            require(rows["350"]["control"]["blown"] and not rows["400"]["control"]["blown"], "replacement")
            require(all(rows[str(t)]["source_amps"] == 0 for t in range(151, 401)), "unsafe restart")
            require(rows["500"]["velocity"] > 0, "rearm failed")
        else:
            require(not events and rows[str(duration + 100)]["velocity"] > 0, "spurious trip")


def shifted_fuse(binary: str, base: Doc, traces: Doc) -> None:
    """Predict other crossings from a separately measured uninterrupted dose curve."""
    for value in (80, 130):
        trial = execute(binary, dict(base, locked=True, settings=dict(limit=35, fuse=value)))
        traces[f"fuse_{value}"] = trial
        curve = traces["sustained"]["samples"]
        first = next(t for t in range(1, 301) if curve[str(t)]["control"]["dose"] >= value)
        trips = [e["tick"] for e in trial["events"] if e["cause"] == "source_i2t"]
        steps = base["steps_per_ms"]
        require(len(trips) == 1 and (first - 1) * steps < trips[0] <= first * steps, "dose boundary")


def feedback(binary: str, base: Doc, traces: Doc) -> None:
    """Unmate only the encoder signal and compare with fixed-duty operation."""
    for item in base["scene"]["instances"]:
        if item["id"] == "control":
            item["transform"]["translation_m"] = [-.1, .1, 0]
    for part in base["study"]["parts"]:
        for pin in part["ports"]:
            if pin["id"] == "feedback":
                pin["offset"] = [0, 50 if pin["output"] else -50, 0]
    link = next(x for x in base["study"]["links"] if x["id"] == "feedback")
    del link["wire"]
    link["plug"] = True
    actions = [[t, {"move": dict(instance="control", translation_m=[-.1, y, 0])}]
               for t, y in ((1000, .12), (1100, .1))]
    for speed in (None, .35):
        doc = dict(base, duration_ms=3000 if speed else 1300, settings=dict(limit=40, fuse=500, speed=speed))
        intact = execute(binary, doc)["samples"]
        doc.update(duration_ms=1300, actions=actions + ([[1150, "rearm"]] if speed else []))
        trial = execute(binary, doc)
        traces["speed" if speed else "fixed"] = trial
        rows = trial["samples"]
        require(not rows["1021"]["control"]["valid"] and rows["1021"]["supply_connected"], "signal isolation")
        if speed is None:
            for t, row in rows.items():
                require(all(row[k] == intact[t][k] for k in ("amps", "height", "velocity", "work")), "fixed drive changed")
        else:
            require(all(abs(intact[str(t)]["velocity"] - speed) <= .05 * speed for t in range(2000, 3001)), "tracking")
            trips = [e["tick"] for e in trial["events"] if e["cause"] == "encoder_timeout"]
            require(trips == [1015 * doc["steps_per_ms"]], "encoder deadline")
            require(all(rows[str(t)]["duty"] == 0 for t in range(1016, 1151)), "feedback latch")
            require(rows["1150"]["control"]["valid"] and rows["1300"]["source_amps"] > 0, "encoder recovery")


def temperature(binary: str, report: Doc, traces: Doc) -> None:
    """Score passive temperatures separately from hysteretic active control."""
    for name, cooling in (("warm", .8), ("cooled", 3.)):
        for active in (False, True):
            bench = dict(cooling=cooling, active=active, segments=[[10, 30000], [0, 10000]] * 6)
            trial = execute(binary, {"thermal_bench": bench})
            traces[name + ("_active" if active else "")] = trial
            require(abs(trial["heat"] - trial["loss"] - 100 * trial["rise"]) < .001, "thermal ledger")
            if not active:
                report[name] = trial["rise"]
            elif name == "warm":
                report["thermal_s"] = trial["events"][0]["ms"] / 1000
                require(any(r["amps"] == 5 for r in trial["samples"]), "missing derating")
                require(any(not e["hot"] for e in trial["events"]), "no cooling recovery")
                require(trial["rise"] < report[name], "derating ineffective")
            else:
                require(not trial["events"], "spurious thermal trip")


def cycle(binary: str, doc: Doc, traces: Doc) -> None:
    """Integrate measured heating independently through loaded direction changes."""
    doc.update(duration_ms=5000, settings=dict(limit=40, speed=.15, fuse=500),
               actions=[[t, dict(speed=v)] for t, v in ((600, -.04), (2400, .15), (3000, -.04))])
    traces["cycles"] = execute(binary, doc)
    rows = traces["cycles"]["samples"]
    rise = 0.
    for ms in range(1, 5001):
        r = rows[str(ms)]
        rise += (.4 * (1 + .00393 * rise) * r["amps"] ** 2 - .8 * rise) / 100000
        require(abs(rise - r["rise"]) <= .1, "cycle temperature")
    for start, end in ((600, 2400), (3000, 5000)):
        require(rows[str(start)]["velocity"] > .1 and rows[str(end)]["velocity"] < -.03, "direction change")
        require(rows[str(end)]["height"] < rows[str(start)]["height"], "no loaded return")
