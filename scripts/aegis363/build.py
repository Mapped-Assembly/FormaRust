"""Build a local, single-file diagnostic after exporting the Cargo regression trace."""
from __future__ import annotations

import argparse
import base64
import json
from pathlib import Path


def main() -> None:
    """Embed the measured world streams without requiring a viewer dependency."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="AEGIS363_OUT directory")
    parser.add_argument("output", type=Path, help="standalone HTML")
    args = parser.parse_args()
    trace = json.loads((args.directory / "trace.json").read_text(encoding="utf-8"))
    streams = []
    for i in range(len(trace["poses"])):
        data = (args.directory / f"pose{i}.bin").read_bytes()
        if len(data) != 17528 * 37:
            raise ValueError("unexpected triangle stream")
        streams.append(base64.b64encode(data).decode("ascii"))
    source = Path(__file__).resolve().parent
    template = (source / "viewer.html").read_text(encoding="utf-8")
    script = (source / "viewer.js").read_text(encoding="utf-8")
    payload = json.dumps([trace, streams], separators=(",", ":")).replace("<", "\\u003c")
    args.output.write_text(template.replace("/*SCRIPT*/", script).replace("/*DATA*/", payload), encoding="utf-8")


if __name__ == "__main__":
    main()
