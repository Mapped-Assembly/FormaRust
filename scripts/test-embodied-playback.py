"""Check archived evaluation, timing, provenance and GIF sampling without inference."""

import sys
from pathlib import Path

from embodied_playback import module, report, runner, trial


def main(prepared: Path) -> None:
    """Require exact recorded outcomes, including interrupted and failed trials."""
    export = module("export-embodied-playback.py")
    root = Path(__file__).resolve().parents[1] / "evidence/embodied-p5.6"
    archive = report.load(root / "summary.json")
    incomplete = []
    for arm in ("A", "B"):
        for seed in runner.SEEDS:
            folder = root / f"live-{arm}" / str(seed)
            info, samples = trial(folder, prepared / arm / str(seed) / "fixture")
            saved = next(r for r in archive[arm]["trials"] if r["seed"] == seed)
            for key in (
                "tokens",
                "metrics",
                "strict_success",
                "physical_success",
                "physical_guard_faults",
                "recoveries",
                "inference_requests",
                "reported_responses",
                "wall_s",
            ):
                assert info[key] == saved[key], (arm, seed, key)
            if not info["usage_complete"]:
                incomplete.append((arm, seed))
            calls = info["timeline"]
            assert len(calls) == sum(info["tool_counts"].values())
            cursor = samples[0]["time_s"]
            for event in calls:
                assert cursor == event["start"] <= event["end"]
                cursor = event["end"]
            assert cursor == samples[-1]["time_s"]
            frames = [dict(time=s["time_s"]) for s in samples]
            keep = export.gif_indices(frames, calls)
            assert keep[0] == 0 and keep[-1] == len(samples) - 1
            assert {e["end"] for e in calls} <= {frames[i]["time"] for i in keep}
            if (arm, seed) == ("A", 5108):
                assert len(samples) == 348 and len(calls) == 20
                assert info["metrics"]["retention_s"] > 0.60 and not info["strict_success"]
            if (arm, seed) == ("B", 5110):
                assert info["failed_grasp_count"] == 1 and not info["recoveries"]
    assert incomplete == [("A", 5101), ("A", 5102)]
    try:
        trial(root / "live-A/5108", prepared / "B/5108/fixture")
    except ValueError as error:
        assert "Fixture" in str(error)
    else:
        raise AssertionError("Accepted the wrong fixture")
    print("Verified 24 trial histories, two incomplete usage records and fixture mismatch rejection")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
