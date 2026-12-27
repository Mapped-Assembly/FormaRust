"""Audit the production CAD boundary and exercise the standalone Rust worker."""
from __future__ import annotations

import argparse
import ast
from collections import Counter
import hashlib
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory, mkdtemp
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "fixtures/cad175"
Record = dict[str, Any]
# Match imports, dynamic loading, CLI switches, generated programs and package pins.
MARKERS = re.compile(
    r"openforma|opencad|formacad|cadquery|\b(?:occt|ocp|occ)\b|OpenCASCADE|"
    r"forma_core\.|forma_client\.authoring|FORMA_CAD_BACKEND|author_solid_asset|"
    r"model\.py\b|forma\.authored-asset|\blibTK(?:ernel|STEP|DESTEP)", re.I)
EXTENSIONS = set(".py .rs .js .mjs .cjs .ts .tsx .toml .txt .sh .ps1 .bat .yml .yaml .lock .cfg .in .c .cc .cpp .h .hpp .html .cmake".split())
CLASSES = {"exact", "approximate", "unsupported"}


def require(condition: bool, message: str) -> None:
    """Keep checks active under python -O."""
    if not condition:
        raise ValueError(message)


def digest(data: bytes) -> str:
    """Hash raw fixture bytes or normalized source evidence."""
    return hashlib.sha256(data).hexdigest()


def git(root: Path, *args: str) -> str:
    """Read Git metadata without assuming the current working directory."""
    return subprocess.check_output(["git", *args], cwd=root, text=True).strip()


def scan(root: Path) -> dict[str, list[Record]]:
    """Return reviewable file/line matches, including new nonignored files."""
    paths = git(root, "ls-files", "-co", "--exclude-standard", "-z").split("\0")
    result = {}
    for name in sorted(set(paths)):
        path = root / name
        if not name or name.split("/")[0] in {"fixtures", "tests", "evidence", "docs"}:
            continue
        if name == "scripts/audit_cad_migration.py":
            continue
        if path.suffix.lower() in {".whl", ".so", ".dll", ".pyd", ".dylib"} and MARKERS.search(name):
            result[name] = [{"line": 0, "text": name}]
            continue
        if path.suffix not in EXTENSIONS and path.name not in {"package.json", "Dockerfile"}:
            continue
        if not path.exists():
            continue
        matches = [{"line": n, "text": line.strip()} for n, line in
                   enumerate(path.read_text(encoding="utf-8").splitlines(), 1)
                   if MARKERS.search(line) and not line.strip().startswith(("# ", "//"))]
        if matches:
            result[name] = matches
    return result


def fingerprint(rows: list[Record]) -> str:
    """Ignore line movement but preserve duplicated calls, ordering and pin changes."""
    return digest("\n".join(row["text"] for row in rows).encode())


def unique(pairs: list[tuple[str, Any]]) -> Record:
    """Reject duplicate IDs rather than accepting the last disposition."""
    result = dict(pairs)
    require(len(result) == len(pairs), "Duplicate JSON key")
    return result


def load(name: str) -> Record:
    """Read a reviewed audit input."""
    return json.loads((DATA / name).read_bytes(), object_pairs_hook=unique)


def compare_sites(groups: Record, found: dict[str, list[Record]]) -> list[str]:
    """Flag new, changed, missing or multiply classified dependency matches."""
    errors = []
    known: dict[str, str] = {}
    for role, files in groups.items():
        require(role in {"adapter", "workspace", "publication", "distribution",
                         "adjacent", "metadata", "reference", "exclusions"}, f"Unknown role {role}")
        for path, expected in files.items():
            if path in known:
                errors.append(f"Duplicate role for {path}")
            known[path] = expected
    for path in sorted(set(known) | set(found)):
        if path not in known:
            errors.append(f"Unreviewed dependency: {path}")
        elif path not in found:
            errors.append(f"Missing dependency evidence: {path}")
        elif fingerprint(found[path]) != known[path]:
            errors.append(f"Changed dependency evidence: {path}")
    return errors


def dispositions(operations: Record, policy: Record) -> Record:
    """Resolve each non-exact contract once, keeping exceptions narrowly scoped."""
    require(isinstance(policy, dict) and set(policy) == {"native_required", "retire", "preview_only"},
            "Invalid migration policy")
    groups = policy["native_required"]
    require(isinstance(groups, dict), "Expected native workstreams")
    decisions: Record = {}
    for group, rows in groups.items():
        require(group in {"inspection", "assembly", "physics", "features", "geometry", "generators"}
                and isinstance(rows, dict) and rows, f"Invalid workstream: {group}")
        for name, check in rows.items():
            require(name not in decisions and isinstance(check, str) and check.strip(),
                    f"Duplicate or missing acceptance check: {name}")
            decisions[name] = {"decision": "native_required", "workstream": group, "acceptance": check}

    # Expanding exemptions requires a code review in addition to editing the inventory.
    for kind, allowed, status in (
        ("retire", {"kernel.get_native_shape", "local_authoring.execute_model_py"}, "unsupported"),
        ("preview_only", {"export_stl", "kernel.tessellate"}, "approximate"),
    ):
        entries = policy[kind]
        require(isinstance(entries, dict) and set(entries) == allowed, f"Unreviewed {kind} decisions")
        for name, entry in entries.items():
            require(name not in decisions and name in operations and operations[name][0] == status,
                    f"Incompatible decision: {name}")
            require(isinstance(entry, dict) and set(entry) == {"reason", "migration"}
                    and all(isinstance(v, str) and v.strip() for v in entry.values()),
                    f"Missing rationale or migration path: {name}")
            decisions[name] = {"decision": kind, **entry}

    expected = {name for name, row in operations.items() if row[0] != "exact"}
    require(set(decisions) == expected, f"Disposition drift: {sorted(expected ^ set(decisions))}")
    return decisions


def check_operations(sources: Record, operations: Record, cases: Record) -> None:
    """Check both the registry and non-registry consumer contracts."""
    ids = sources["registry"] + [f"{group}.{item}" for group, items in
                               sources["consumers"].items() for item in items]
    require(len(ids) == len(set(ids)), "Duplicate legacy operation")
    require(all(isinstance(row, list) and len(row) == 3 for row in operations.values()),
            "Expected [disposition, probe, scope]")
    missing = sorted(set(ids) ^ set(operations))
    require(not missing, f"Unclassified or unexpected operations: {missing}")
    for name, fixture in cases.items():
        expected = sorted(key for key, row in operations.items() if row[1] == name)
        require(sorted(fixture["proves"]) == expected, f"Probe coverage changed: {name}")
    for key, (status, case, scope) in operations.items():
        require(isinstance(status, str) and (case is None or isinstance(case, str)),
                f"Invalid operation row: {key}")
        require(status in CLASSES and isinstance(scope, str) and bool(scope.strip()),
                f"Invalid classification: {key}")
        if case is not None:
            require(case in cases and ("error" in cases[case]) == (status == "unsupported"),
                    f"Wrong probe for {key}")
        else:
            require(status == "unsupported", f"No positive evidence for {key}")


def check_sources(folder: Path, sources: Record) -> None:
    """Verify pinned source trees without importing or executing legacy code."""
    for project, pin in sources["pins"].items():
        base = folder / project
        require(git(base, "rev-parse", "HEAD") == pin["commit"], f"Wrong {project} revision")
        for path, sha in pin["files"].items():
            require(digest((base / path).read_bytes().replace(b"\r\n", b"\n")) == sha, f"Source drift: {project}/{path}")
    kernel = folder / "OpenCAD/packages/opencad/src/opencad/kernel/operations"
    registry = ast.parse((kernel / "registry.py").read_bytes())
    names = [ast.literal_eval(node.args[0]) for node in ast.walk(registry)
             if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute)
             and node.func.attr == "_register"]
    require(sorted(names) == sorted(sources["registry"]), "Registry coverage changed")
    tree = ast.parse((kernel / "handlers.py").read_bytes())
    methods = {fn.name for cls in tree.body if isinstance(cls, ast.ClassDef)
               and cls.name == "OpenCadKernel" for fn in cls.body
               if isinstance(fn, ast.FunctionDef) and not fn.name.startswith("_")}
    require(methods - {"backend"} == set(names + sources["consumers"]["kernel"]),
            "Unclassified public kernel handler")
    core = folder / "OpenForma/forma_core"
    module = ast.parse((core / "assets/local_authoring.py").read_bytes())
    fn = next(n for n in module.body if isinstance(n, ast.FunctionDef) and n.name == "author_solid_asset")
    params = [a.arg for a in fn.args.args + fn.args.kwonlyargs]
    require(params == sources["pins"]["OpenForma"]["author_solid_asset_parameters"],
            "Installed authoring signature changed")
    for path in core.rglob("*.py"):
        if re.search(rb"\b(?:from|import)\s+(?:opencad|formacad|cadquery|OCP)\b", path.read_bytes()):
            require(path.relative_to(core.parent).as_posix() in sources["pins"]["OpenForma"]["files"],
                    f"Unreviewed external import: {path}")


def build() -> dict[str, Path]:
    """Ask Cargo for executable paths, including custom targets and Windows suffixes."""
    cmd = ["cargo", "build", "--locked", "-p", "forma-core", "--bin", "forma-solid",
           "-p", "forma-service", "--bin", "forma-service",
           "--example", "cad_replay", "--message-format=json-render-diagnostics"]
    records = subprocess.check_output(cmd, cwd=ROOT, text=True, timeout=1200)
    return {item["target"]["name"]: Path(item["executable"])
            for item in map(json.loads, records.splitlines()) if item.get("executable")}


INSPECTION = ["import_step", "import_stl", "kernel.get_topology", "kernel.select_subshapes",
              "local_authoring.reimport_compound", "validation.inspect_step",
              "cad_adapter.inspect_single_step_body"]


def inspection_probe(bins: dict[str, Path]) -> Record:
    """Exercise installed inspection interfaces with independent STEP and mesh controls."""
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        request = root / "request.json"

        def inspect(data: bytes, reject: str = "", **params: Any) -> Record:
            """Check exact source binding and fail closed on rejected input."""
            options = {"format": "step", "sha256": digest(data), **params}
            request.write_text(json.dumps(options), encoding="utf-8")
            job = subprocess.run([bins["forma-service"], "inspect-cad", request], input=data,
                                 cwd=root, capture_output=True, timeout=30)
            if reject:
                require(job.returncode != 0 and not job.stdout and reject in job.stderr.decode(),
                        f"Expected {reject}: {job.stderr[:200]}")
                return {}
            require(job.returncode == 0, job.stderr.decode())
            report = json.loads(job.stdout)
            require(report["sha256"] == digest(data), "Lost source pin")
            return report

        def export(*boxes: tuple[int, int], notch: bool = False) -> bytes:
            """Author one or more boxes with a known analytic envelope."""
            stage = Path(mkdtemp(dir=root))
            spec = {"schema_id": "forma.solid-asset/1", "operations": [
                {"shape": "box", "size": {"x_mm": width, "y_mm": 4, "z_mm": 2},
                 "center": {"x_mm": x}} for width, x in boxes]}
            if notch:
                spec["operations"].append({"shape": "box", "operation": "cut",
                                           "size": {"x_mm": 1, "y_mm": 2, "z_mm": 4},
                                           "center": {"y_mm": 2}})
            subprocess.run([bins["forma-solid"]], cwd=stage, input=json.dumps(spec).encode(),
                           check=True, capture_output=True, timeout=30)
            return (stage / "model.step").read_bytes()

        folder = ROOT / "fixtures/step179"
        assembly = (folder / "ap203.step").read_bytes()
        path = "root/child/1/child/0/solid/0"
        placed = inspect(assembly, bind=path)
        require(len(placed["solids"]) == 4 and placed["binding"]["solid"]["path"] == path and
                placed["binding"]["sha256"] == digest(assembly), "Occurrence binding")
        ref = json.loads((folder / "moments.json").read_bytes())["ap203.step"]
        for solid, expected in zip(sorted(placed["solids"], key=lambda s: s["centroid_mm"][0]), ref, strict=True):
            require(math.dist(solid["centroid_mm"], expected["centroid_mm"]) < 1e-6 and
                    abs(solid["volume_mm3"] - expected["volume_mm3"]) < 1e-6, "Placed inch solid")
        inspect(assembly, "exactly one", bind="single")
        inspect(assembly, "exactly one", bind="root/solid/999")
        inspect(assembly, "digest mismatch", sha256="0" * 64)
        inspect(assembly.replace(b"CLOSED_SHELL", b"OPEN_SHELL"), "STEP")

        compound = inspect(export((6, 0), (2, 10)), bounds_mm=[[-3, -2, -1], [11, 2, 1]])
        bodies = sorted(compound["solids"], key=lambda s: s["centroid_mm"][0])
        require(math.dist([s["volume_mm3"] for s in bodies], [48, 16]) < 1e-6 and
                [s["bounds_mm"] for s in bodies] == [[[-3,-2,-1],[3,2,1]], [[9,-2,-1],[11,2,1]]],
                "Disconnected compound reimport")
        box = export((6, 0))
        inspect(box, "envelope mismatch", bounds_mm=[[0,0,0],[6,4,2]])
        inspect(box.replace(b"GLOBAL_UNIT_ASSIGNED_CONTEXT((#9,", b"GLOBAL_UNIT_ASSIGNED_CONTEXT((#9,#9,"),
                "Ambiguous STEP length units")
        graph = inspect(box, topology=True)["topology"]
        faces, edges = graph["faces"], graph["edges"]
        require(len(faces) == 6 and len(edges) == 12 and
                all(len(ids) == 4 and all(face in edges[e] for e in ids) for face, ids in faces.items()),
                "Invalid adjacency")
        resized = export((8, 0))
        for key in (next(iter(edges)), next(iter(faces))):
            changed = inspect(resized, select=key)["topology"]
            require(changed["selected"] == key and changed["faces"] == faces and changed["edges"] == edges,
                    "Unstable prism reference")
        inspect(export((6, 0), notch=True), "Ambiguous or split face", select=next(iter(faces)))
        inspect(box, "Missing subshape", select="face/deleted")
        inspect(box, "Missing subshape", select="")
        inspect(assembly, "exactly one", topology=True)

        mesh = bytes(80) + struct.pack("<I12fH", 1, 0,0,1, 0,0,0, 1,0,0, 0,1,0, 0)
        stl = {"format": "binary_stl", "unit": "inch"}
        triangles = inspect(mesh, **stl)
        require(triangles["kind"] == "triangle_mesh" and triangles["triangle_count"] == 1 and
                triangles["triangles_mm"] == [[[0,0,0],[25.4,0,0],[0,25.4,0]]], "STL scale or winding")
        inspect(mesh, "Unknown STL unit", format="binary_stl", unit="unspecified")
        inspect(mesh[:96] + struct.pack("<f", math.nan) + mesh[100:], "Nonfinite", **stl)
        inspect(mesh[:-1], "length", **stl)
        inspect(mesh[:96] + bytes(38), "area", **stl)
        inspect(mesh[:92] + struct.pack("<f", -1) + mesh[96:], "winding", **stl)
        return {"ap203": placed, "compound": compound, "topology": graph, "mesh": triangles,
                "rejections_verified": True}


ASSEMBLY = ["package.import_opencad_identity", "cad_mujoco.deserialize_assembly_tree",
            "create_assembly_mate", "delete_assembly_mate", "list_assembly_mates",
            "create_kinematic_joint", "delete_kinematic_joint", "list_kinematic_joints",
            "evaluate_kinematic_joint", "evaluate_kinematic_assembly"]


def assembly_probe(bins: dict[str, Path]) -> Record:
    """Compare a rotated four-bar and a separate slide against closed-form poses."""
    from copy import deepcopy

    rejected = []

    def run(doc: Record, op: str, reject: str = "", **fields: Any) -> Record:
        """Use a fresh process for each edit and only accept complete successful documents."""
        source = json.dumps({"document": doc, "command": {"op": op, **fields}})
        result = subprocess.run([bins["forma-service"], "assembly"], input=source, text=True,
                                capture_output=True, timeout=30)
        if reject:
            require(result.returncode != 0 and not result.stdout and reject in result.stderr,
                    f"Expected {reject}: {result.stderr[:300]}")
            rejected.append(reject)
            return {}
        require(result.returncode == 0, result.stderr)
        return json.loads(result.stdout)

    initial = load("assembly.json")["document"]
    imported = run(initial, "import")
    doc = imported["document"]
    identity = doc["mechanical"]
    require(identity["joint_components"] == {"crank": ["base", "left"], "rocker": ["base", "right"],
            "pin": ["left", "coupler"], "travel": ["base", "slide"]}, "Lost component identity")
    require(imported["solution"]["dof"] == 2, "Closed mobility")
    opened = run(doc, "delete_assembly_mate", id="closure")
    require(opened["solution"]["dof"] == 4 and not opened["document"]["mates"], "Open mobility")
    restored = run(opened["document"], "create_assembly_mate", mate=doc["mates"][0])
    require(run(restored["document"], "list_assembly_mates")["document"] == doc, "Mate replay")
    run(doc, "create_assembly_mate", "Unsolved constraints",
        mate=dict(doc["mates"][0], id="conflict", q=[64, 0, 10]))
    run(doc, "delete_assembly_mate", "Unknown mate", id="missing")
    run(doc, "delete_kinematic_joint", "drive or dependent", id="travel")
    unbound = deepcopy(doc)
    del unbound["mechanical"]["axis_joints"]["motor"]
    run(unbound, "delete_kinematic_joint", "drive or dependent", id="crank")
    free = deepcopy(doc)
    del free["mechanical"]["axis_joints"]["feed"]
    deleted = run(free, "delete_kinematic_joint", id="travel")["document"]
    require("travel" not in deleted["mechanical"]["joint_components"], "Stale joint binding")
    slide = identity["kinematic_joints"][-1]
    for change, reason in [({"axis": [0,0,0]}, "Zero joint axis"), ({"lower_limit": 13}, "Invalid limits"),
                           ({"child_shape_id": "missing"}, "Unknown child"), ({"unit": "radian"}, "units")]:
        run(deleted, "create_kinematic_joint", reason, joint={**slide, **change})
    # The captured mount is rigid when there is no joint. An explicit fixed
    # joint must retain it, while a tilted hinge moves around its parent pivot.
    fixed = dict(slide, type="fixed", unit="none", lower_limit=0, upper_limit=0)
    mounted = run(deleted, "create_kinematic_joint", joint=fixed)
    require(mounted["solution"]["world"] == imported["solution"]["world"], "Rigid mount drift")
    hinge = dict(slide, type="revolute", unit="radian", origin_mm=[0, 0, 0],
                 lower_limit=-2, upper_limit=2)
    tilted = run(deleted, "create_kinematic_joint", joint=hinge)["document"]
    moved = run(tilted, "evaluate_kinematic_joint", id="travel", value=math.pi/2)["solution"]
    require(math.dist(moved["world"]["slide"]["translation_mm"], [10, 20, -12]) < 1e-6,
            "Parent-local pivot or rotation axis changed")
    for kind, extra in [("distance", {"value": 64}), ("parallel", {}), ("perpendicular", {"v": [1,0,0]}),
                        ("angle", {"v": [1,0,0], "value": math.pi/2}), ("concentric", {"p": [64,0,0]})]:
        candidate = run(doc, "create_assembly_mate", mate={"id": "datum", "entity_a": "ground",
                        "entity_b": "arm.2", "type": kind, **extra})["document"]
        require(run(candidate, "delete_assembly_mate", id="datum")["document"] == doc, "Mate rollback")
    rebuilt = run(deleted, "create_kinematic_joint", joint=slide, axis_id="feed")
    require(run(rebuilt["document"], "list_kinematic_joints")["document"] == doc, "Joint replay")
    bad = deepcopy(doc)
    bad["mechanical"]["joint_components"]["travel"].reverse()
    run(bad, "import", "Stale joint")
    for axis in ["crank", "missing"]:
        bad = deepcopy(doc)
        bad["mechanical"]["axis_joints"]["duplicate"] = axis
        run(bad, "import", "drive binding")
    for field, value, reason in [("child_ids", ["base"], "repeated component"),
                                 ("geometry_refs", ["arm.1"], "Duplicate geometry")]:
        bad = deepcopy(doc)
        bad["mechanical"]["assembly_snapshot"]["assembly"]["components"]["sensor"][field] = value
        run(bad, "import", reason)

    samples = []
    for angle, travel in [(0, 0), (-0.6, -5), (0.25, 3), (0.6, 12)]:
        single = run(doc, "evaluate_kinematic_joint", id="travel", value=travel)["solution"]
        require(math.dist(single["world"]["slide"]["translation_mm"], [22, 20+travel, 0]) < 1e-6,
                "Individual joint displacement")
        solution = run(doc, "evaluate_kinematic_assembly",
                       positions={"motor": angle, "feed": travel})["solution"]
        c, s = math.cos(angle), math.sin(angle)
        expected = {"base": [10,20,0], "left": [10,20,0], "right": [10,84,0],
                    "coupler": [10-36*c,20-36*s,0], "sensor": [10-36*c,52-36*s,5],
                    "slide": [22,20+travel,0]}
        require(solution["dof"] == 0 and solution["world"].keys() == expected.keys(), "World identity")
        for key, xyz in expected.items():
            axes = [[-s,c,0],[-c,-s,0],[0,0,1]] if key in ("left", "right") else [[0,1,0],[-1,0,0],[0,0,1]]
            pose = solution["world"][key]
            require(math.dist(pose["translation_mm"], xyz) < 1e-5 and
                    all(math.dist(a,b) < 1e-7 for a,b in zip(pose["axes"], axes, strict=True)),
                    f"World frame mismatch: {key}")
        samples.append(solution)
    run(doc, "evaluate_kinematic_joint", "outside limits", id="travel", value=12.01)
    run(doc, "evaluate_kinematic_joint", "outside limits", id="crank", value=-0.61)
    run(doc, "evaluate_kinematic_assembly", "Unsolved constraints", positions={"motor": .4, "rocker": -.25})
    require(run(doc, "import") == imported, "Original solution changed")
    return {"samples": samples, "rejected": rejected, "reopened": True, "open_dof": 4, "closed_dof": 2}


def probe(bins: dict[str, Path], case: Record, table: bytes) -> Record:
    """Use fresh staging and compare the receipt to analytic expectations."""
    if case.get("service") == "assembly":
        return assembly_probe(bins)
    if case.get("service") == "inspection":
        return inspection_probe(bins)
    if case.get("service") == "plate_publication":
        env = dict(os.environ, FORMA_SERVICE_BIN=str(bins["forma-service"]),
                   PYTHONPATH=str(ROOT / "python"))
        run = subprocess.run([sys.executable, "-m", "unittest", "-v",
                              "test_native_authoring.NativeAuthoringTests"],
                             cwd=ROOT / "tests", env=env, timeout=180, capture_output=True, text=True)
        require(run.returncode == 0 and "test_plate_publication" in run.stderr and "skipped" not in run.stderr,
                f"Native publication failed: {run.stderr}")
        return {"immutable_versions": [0, 1], "reopened": True, "rollback": True}
    spec = case["spec"]
    if spec and "repeat" in spec:
        spec = {"schema_id": "forma.solid-asset/1", "operations": [spec["operation"]] * spec["repeat"]}
    data = table if spec is None else json.dumps(spec).encode()
    with TemporaryDirectory() as tmp:
        stage = Path(tmp)
        job = subprocess.run([bins["forma-solid"]], input=data, cwd=stage, capture_output=True, timeout=60)
        error = job.stderr.decode(errors="replace").strip()
        if "error" in case:
            require(job.returncode != 0 and case["error"] in error and not job.stdout
                    and not any(stage.iterdir()), f"Expected clean rejection {case['error']}: {error}")
            return {"rejected": error, "artifacts": 0}
        require(job.returncode == 0, error)
        receipt = json.loads(job.stdout)
        geo = receipt["geometry"]
        require(receipt["schema_id"] == "forma.solid-result/1" and geo["solid_count"] == 1,
                "Invalid receipt or disconnected stock")
        require(abs(geo["volume_mm3"] - case["volume_mm3"]) <= 1e-6, "Volume mismatch")
        for field, values in [("bounds_min_xyz_mm", case["lo"]), ("bounds_max_xyz_mm", case["hi"]),
                              ("dimensions_xyz_mm", [b-a for a, b in zip(case["lo"], case["hi"], strict=True)])]:
            require(math.dist(geo[field], values) <= 1e-8, f"{field} mismatch")
        files = {p.name: p.read_bytes() for p in stage.iterdir()}
        require(set(files) == {"model.step", "model.stl", "model.tree.json"}, "Unexpected export set")
        require(files["model.step"].startswith(b"ISO-10303-21;"), "Missing STEP header")
        stl = files["model.stl"]
        count, = struct.unpack_from("<I", stl, 80)
        require(count > 0 and len(stl) == 84 + count * 50, "Invalid binary STL")
        volume = 0.0
        for triangle in struct.iter_unpack("<12fH", stl[84:]):
            a, b, c, d, e, f, g, h, i = triangle[3:12]
            volume += (a*(e*i-f*h) + b*(f*g-d*i) + c*(d*h-e*g))/6
        require(abs(volume/geo["volume_mm3"] - 1) < 0.01, "Preview volume outside 1%")
        replay = subprocess.run([bins["cad_replay"]], cwd=stage, capture_output=True, timeout=60)
        require(replay.returncode == 0, replay.stderr.decode(errors="replace"))
        return {"geometry": geo, "preview_mm3": volume, "triangles": count,
                "replay_and_rollback": True, "sha256": {k: digest(v) for k, v in files.items()}}


def audit(folder: Path | None, strict: bool) -> Record:
    """Separate coverage regressions from known migration blockers."""
    sources, operations, cases, groups = map(load, ("sources.json", "operations.json",
                                                   "cases.json", "dependencies.json"))
    table = (ROOT / "fixtures/authoring/table.json").read_bytes()
    pin = sources["pins"]["OpenForma"]
    require(digest(table.replace(b"\r\n", b"\n")) == pin["files"]["tests/assets/fixtures/table.json"], "Table fixture drift")
    require(digest((DATA / "cases.json").read_text(encoding="utf-8").encode()) == sources["case_sha256"], "Case drift")
    require(digest((DATA / "assembly.json").read_text(encoding="utf-8").encode()) == sources["assembly_sha256"],
            "Assembly fixture drift")
    cases["assembly"] = {"service": "assembly", "proves": ASSEMBLY}
    cases["inspection"] = {"service": "inspection", "proves": INSPECTION}
    check_operations(sources, operations, cases)
    decisions = dispositions(operations, load("dispositions.json"))
    require(pin["commit"] in (ROOT / ".github/workflows/cad-migration.yml").read_text(encoding="utf-8"),
            "Reference checkout uses a different OpenForma revision")
    if folder:
        check_sources(folder, sources)
    found = scan(ROOT)
    errors = compare_sites(groups, found)
    bins = build()
    results: Record = {}
    for name, case in cases.items():
        try:
            results[name] = probe(bins, case, table)
        except (ValueError, KeyError, TypeError, OSError, struct.error, subprocess.SubprocessError) as exc:
            results[name] = {"failure": str(exc)}
            errors.append(f"{name}: {exc}")
    if not errors:
        old, new = results["plate_v0"], results["plate_v1"]
        if abs(old["geometry"]["volume_mm3"] - new["geometry"]["volume_mm3"] - 320) > 1e-6:
            errors.append("Wrong plate edit delta")
        for file, sha in old["sha256"].items():
            if new["sha256"][file] == sha:
                errors.append(f"Stale plate artifact: {file}")
    production = [path for role in ("adapter", "workspace", "publication", "distribution")
                  for path in groups[role] if path in found]
    blockers = [name for name, row in decisions.items() if row["decision"] == "native_required"]
    ready = not (errors or production or blockers)
    return {"schema": "forma.cad-migration/1", "revision": git(ROOT, "rev-parse", "HEAD"),
            "audit_passed": not errors, "retirement_ready": ready,
            "passed": ready if strict else not errors, "errors": errors,
            "source_check": "verified" if folder else "snapshot_only", "sources": sources,
            "production_paths": production, "review_required": blockers,
            "dispositions": decisions,
            "decision_counts": dict(Counter(row["decision"] for row in decisions.values())),
            "summary": dict(Counter(row[0] for row in operations.values())),
            "operations": {name: {"classification": row[0], "probe": row[1], "scope": row[2]}
                           for name, row in operations.items()},
            "cases": results, "roles": groups, "matches": found,
            "fingerprints": {name: fingerprint(rows) for name, rows in found.items()}}


def main() -> int:
    """Print a machine-readable report and return nonzero on unexpected drift."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sources", type=Path, help="Parent of pinned OpenCAD and OpenForma checkouts")
    parser.add_argument("--require-retired", action="store_true", help="Also fail on known migration gaps")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    try:
        report = audit(args.sources, args.require_retired)
    except (OSError, ValueError, TypeError, KeyError, StopIteration, SyntaxError, subprocess.SubprocessError) as exc:
        report = {"schema": "forma.cad-migration/1", "passed": False, "audit_passed": False,
                  "retirement_ready": False, "errors": [str(exc)]}
    text = json.dumps(report, indent=2, sort_keys=True, allow_nan=False) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(text, encoding="utf-8")
        summary = {k: report[k] for k in ("passed", "retirement_ready", "errors")}
        if "decision_counts" in report:
            summary["decision_counts"] = report["decision_counts"]
            summary["review_required"] = report["review_required"]
        print(json.dumps(summary))
    else:
        sys.stdout.write(text)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
