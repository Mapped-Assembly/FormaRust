"""Losslessly compress new P5.6 recordings and hash published evidence."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    a = p.parse_args()
    assert a.root.name == "embodied-p5.6"
    manifest_path = a.root / "recording-archive.json"
    records = json.loads(manifest_path.read_text()) if manifest_path.exists() else {}
    for path in sorted(a.root.rglob("*")):
        if path.name not in ("session.stdout", "session.json", "journal.jsonl") or not path.is_file():
            continue
        data = path.read_bytes()
        dest = Path(str(path) + ".gz")
        with dest.open("xb") as f:
            f.write(gzip.compress(data, mtime=0))
        assert gzip.decompress(dest.read_bytes()) == data
        records[dest.relative_to(a.root).as_posix()] = dict(uncompressed_sha256=sha(data), uncompressed_bytes=len(data))
        path.unlink()
    manifest_path.write_text(json.dumps(records, indent=2) + "\n")
    hashes = {}
    for path in sorted(a.root.rglob("*")):
        if not path.is_file() or any(part in ("fixture", "input") for part in path.relative_to(a.root).parts):
            continue
        if path.name in ("sha256.json", "render-input.json"):
            continue
        hashes[path.relative_to(a.root).as_posix()] = sha(path.read_bytes())
    (a.root / "sha256.json").write_text(json.dumps(hashes, indent=2) + "\n")


if __name__ == "__main__":
    main()
