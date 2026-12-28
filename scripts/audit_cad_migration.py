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
           "--features", "forma-service/mujoco", "--example", "cad_replay", "--message-format=json-render-diagnostics"]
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


PHYSICS = ["cad_mujoco." + key for key in
           ("convexity", "interference", "mesh_collision", "joint_frames", "build_package")]


def physics_probe(bins: dict[str, Path]) -> Record:
    """Build, reopen and execute a pinned STEP tree in fresh native processes."""
    from copy import deepcopy

    def invoke(data: bytes, *args: str, reject: str = "") -> Record:
        """Ensure a failed compile or replay emits no usable result."""
        job = subprocess.run([bins["forma-service"], "cad-machine", *args], input=data,
                             timeout=60, capture_output=True)
        error = job.stderr.decode(errors="replace")
        if reject:
            require(job.returncode != 0 and reject in error and not job.stdout, f"Expected {reject}: {error}")
            return {}
        require(job.returncode == 0, error)
        return json.loads(job.stdout)

    def stock(hole: bool = False) -> Record:
        """Export independent box stock with an optional through cavity."""
        ops = [{"shape": "box", "size": {"x_mm": 10, "y_mm": 20, "z_mm": 10}, "center": {}}]
        if hole:
            ops.append({"shape": "box", "operation": "cut",
                        "size": {"x_mm": 4, "y_mm": 4, "z_mm": 12}, "center": {}})
        with TemporaryDirectory() as tmp:
            subprocess.run([bins["forma-solid"]], cwd=tmp, check=True, capture_output=True, timeout=30,
                           input=json.dumps({"schema_id": "forma.solid-asset/1", "operations": ops}).encode())
            step = (Path(tmp) / "model.step").read_bytes()
        return {"step": step.decode(), "sha256": digest(step), "density_kg_m3": 2700}

    source = load("physics.json")
    box = stock()
    source["parts"] = {key: box for key in ("ground", "arm", "car", "stopper")}

    def build_case(x: float, z: float = 20, reject: str = "") -> Record:
        """Move the welded stop in the parent frame without changing its geometry."""
        case = deepcopy(source)
        components = case["document"]["mechanical"]["assembly_snapshot"]["assembly"]["components"]
        components["stop"]["transform"]["translation_mm"] = [x, 0, z]
        return invoke(json.dumps(case).encode(), "build", reject=reject)

    blocked = build_case(-28)
    machine = blocked["package"]["machine"]
    require(len(machine["neutral_pairs"]) == 6 and all(
        p["common_mm3"] == 0 for p in machine["neutral_pairs"]), "Missing neutral checks")
    for body in machine["bodies"]:
        for field in ("volume_mm3", "hull_mm3"):
            require(abs(body["stock"][field]-2000) < 1e-6, "Incorrect box volume")
    feed, turn = machine["controls"]
    require(feed["axis_id"] == "feed" and turn["axis_id"] == "turn" and
            feed["range_si"] == [-0.01, 0.025] and turn["range_si"] == [-0.5, 0.5] and
            math.dist(feed["axis_child"], [0,1,0]) < 1e-9 and math.dist(turn["axis_child"], [-1,0,0]) < 1e-9 and
            math.dist(turn["pivot_child_mm"], [0,20,0]) < 1e-9, "Incorrect local joint frame")

    def replay(envelope: Record) -> Record:
        """Validate compiled mass, principal moments and signed world-space rotation."""
        result = invoke(json.dumps(envelope).encode(), "run", envelope["sha256"])
        require(result["engine"] == "4.1.0" and result["sha256"] == envelope["sha256"], "Lost package pin")
        require(len(result["bodies"]) == 4, "Body count")
        for body in result["bodies"]:
            require(abs(body["mass_kg"] - .0054) < 1e-12 and
                    math.dist(sorted(body["principal_kg_m2"]), [9e-8, 2.25e-7, 2.25e-7]) < 1e-12,
                    "Compiled box properties")
        first, last = result["samples"][0], result["samples"][-1]
        require(first["q_si"] == [0,0] and last["tick"] == 10000 and
                abs(last["q_si"][1] - .5) < 1e-5 and math.dist(last["world_m"][3],
                [.04 + .02*math.cos(.5), 0, .02 + .02*math.sin(.5)]) < 1e-6, "Hinge stop or sign")
        return result

    hit = replay(blocked)
    require(replay(blocked) == hit, "Nondeterministic package replay")
    free = replay(build_case(-50))
    require(not free["contacts"] and math.dist(free["samples"][-1]["world_m"][1], [-.025,0,.02]) < 1e-6,
            "Incorrect free slide endpoint")
    require(len(hit["contacts"]) == 1 and {hit["contacts"][0]["a"], hit["contacts"][0]["b"]} == {"car", "stopper"}
            and hit["contacts"][0]["first_tick"] > 0 and
            abs(hit["samples"][-1]["q_si"][0] - .013) < .00005, "Incorrect collision stop")
    build_case(-15)  # Touching faces
    build_case(-14, reject="Initial interference")
    build_case(0, 0, reject="Initial interference ground / stopper")
    bad = deepcopy(source)
    bad["parts"]["car"] = stock(True)
    invoke(json.dumps(bad).encode(), "build", reject="Concave collision")
    bad["parts"]["car"] = {**box, "sha256": "0"*64}
    invoke(json.dumps(bad).encode(), "build", reject="STEP digest mismatch")
    bad["parts"]["car"] = {**box, "stl": "preview"}
    invoke(json.dumps(bad).encode(), "build", reject="unknown field")
    bad = deepcopy(source)
    bad["drives"]["turn"]["target"] = .51
    invoke(json.dumps(bad).encode(), "build", reject="Invalid drive")
    del bad["drives"]["turn"]
    invoke(json.dumps(bad).encode(), "build", reject="one drive")
    changed = deepcopy(blocked)
    changed["package"]["machine"]["model_xml"] = "<mujoco/>"
    invoke(json.dumps(changed).encode(), "run", blocked["sha256"], reject="Package digest mismatch")
    return {"loaded": hit, "free": free, "neutral_pairs": machine["neutral_pairs"],
            "replay_identical": True, "rejections_verified": True}


FEATURES = ["create_sketch", "extrude", "revolve", "sweep", "loft", "boolean_intersection",
            "fillet_edges", "chamfer_edges", "linear_pattern", "circular_pattern", "mirror",
            "solid_cad.axis_labels", "solid_cad.operations_33_to_128"]


def feature_probe(bins: dict[str, Path]) -> Record:
    """Exercise editable source revisions and their generated Workbench geometry."""
    def run(*ops: Record, reject: bool = False) -> dict[int, Record]:
        """Require clean rejection or return bodies indexed by persistent ID."""
        rows = [{"id": i, "operation": op} for i, op in enumerate(ops, 1)]
        job = subprocess.run([bins["forma-solid"], "features"], input=json.dumps(rows),
                             capture_output=True, text=True, timeout=60)
        if reject:
            require(job.returncode == 1 and not job.stdout and job.stderr.startswith("forma-solid:"),
                    f"Expected feature rejection for {ops[-1]}")
            return {}
        require(job.returncode == 0, job.stderr)
        return {b["id"]: b for b in json.loads(job.stdout)["scene"]["bodies"]}

    def close(a: float, b: float) -> None:
        """Compare analytic values or planar geometry within the kernel tolerance."""
        require(abs(a-b) < 1e-6, f"Feature mismatch {a} vs {b}")

    def volume(body: Record, expected: float) -> None:
        """Use exact circular integrals when available."""
        close(body["analytic_volume"] or body["volume"], expected)

    def points(body: Record, z: float) -> set[tuple[float, float]]:
        """Read the XY corners of a planar cap."""
        return {(round(x, 6), round(y, 6)) for face in body["mesh"] for x, y, h in face if abs(h-z)<1e-7}

    sketch, ext = [row["operation"] for row in load("features.json")]
    for width in (8, 12):
        a = dict(sketch, profile=dict(sketch["profile"], width=width))
        body = run(a, ext)[2]
        volume(body, (width*6-math.pi)*4)
        close(math.dist(body["bounds"][0], [6, 2-width/2, 0]), 0)
    run(dict(sketch, hole_radius=3), ext, reject=True)
    rect = dict(kind="rectangle", x=0, y=0, width=4, height=2)
    base = dict(op="create_sketch", plane="XY", origin=[0, 0, 0], profile=rect)
    stock = dict(ext, distance=3)
    radial = dict(base, plane="XZ", origin=[2, 1, 0], profile=dict(rect, x=4))
    turn = dict(op="revolve", sketch_id=1, angle=90)
    for span in (90, 270, 360):
        b = run(radial, dict(turn, angle=span))[2]
        volume(b, math.pi*32*2*span/360)
        if span == 90:
            close(math.dist(b["bounds"][1], [8, 7, 1]), 0)
    run(dict(base, plane="XZ"), turn, reject=True)
    sweep = dict(op="sweep", sketch_id=1, displacement=[3, -2, 8])
    b = run(base, sweep)[2]
    volume(b, 64)
    require(points(b, 8) == {(x+3, y-2) for x, y in points(b, 0)}, "Sweep frame drift")
    run(base, dict(sweep, twist=10), reject=True)
    run(base, dict(sweep, displacement=[0, 0, 0]), reject=True)
    upper = dict(base, origin=[0, 0, 6], profile=dict(rect, width=2, height=1))
    loft = dict(op="loft", profile_ids=[1, 2])
    b = run(base, upper, loft)[3]
    volume(b, 28)
    mids = {((x+u)/2, (y+v)/2) for face in b["mesh"] for (x,y,z),(u,v,h) in
            zip(face, face[1:]+face[:1]) if z != h and x*u>0 and y*v>0}
    require(mids == {(x,y) for x in (-1.5,1.5) for y in (-0.75,0.75)}, "Loft seam drift")
    run(base, upper, dict(loft, profile_ids=[2, 1]), reject=True)
    # The diagonal across a 4 x 2 rectangle leaves exactly half the prism.
    tri = dict(kind="path", x=-2, y=-1, segments=[
        dict(length=4, angle=0, sweep=0), dict(length=2, angle=90, sweep=0)], closing=0)
    common = dict(op="boolean_intersection", left=2, right=4)
    other = dict(stock, sketch_id=3)
    volume(run(base, stock, dict(base, profile=tri), other, common)[5], 12)
    for x in (4, 5):
        run(base, stock, dict(base, origin=[x,0,0]), other, common, reject=True)
    round_edge = dict(op="fillet_edges", shape_id=2, edge="min_min", radius=1)
    bevel = dict(op="chamfer_edges", shape_id=2, edge="min_min", distance=1)
    for w in (4, 6):
        changed = dict(base, profile=dict(rect, width=w))
        volume(run(changed, stock, round_edge)[3], (2*w-1+math.pi/4)*3)
        cut = run(changed, stock, bevel)[3]
        volume(cut, (2*w-0.5)*3)
        require({(-w/2,0), (1-w/2,-1)} <= points(cut,3), "Lost chamfer setback")
    run(base, stock, dict(round_edge, radius=5), reject=True)
    run(dict(base, profile=tri), stock, bevel, reject=True)
    seed = dict(base, origin=[5,0,0])
    linear = dict(op="linear_pattern", shape_id=2, direction=[0,2,0], spacing=6)
    circle = dict(op="circular_pattern", shape_id=2, axis_origin=[0,0,0], axis_direction=[0,0,1])
    for count in (3, 4):
        for pattern in (linear, dict(circle, angle=360), dict(circle, angle=180)):
            bodies = run(seed, stock, dict(pattern, count=count))
            require(set(bodies)=={2,*range(3001,3000+count)}, "Occurrence identity drift")
            for i,b in enumerate(bodies.values()):
                theta = 2*math.pi*i/count if pattern.get("angle")==360 else math.pi*i/(count-1)
                target = [5,6*i,1.5] if pattern == linear else [5*math.cos(theta),5*math.sin(theta),1.5]
                close(math.dist([(u+v)/2 for u,v in zip(*b["bounds"])],target),0)
    mirror = dict(op="mirror", shape_id=2, plane_origin=[1,0,0], plane_normal=[1,0,0])
    mate = dict(op="fixed_mate", shape_id=2, parent=3, offset=[0,0,4])
    for x in (5, 7):
        parts = run(dict(seed, origin=[x,0,0], profile=tri), stock, mirror, mate)
        volume(parts[3],12)
        require(points(parts[3],3)=={(2-u,v) for u,v in points(parts[2],3)}, "Mirror winding or plane")
        close(math.dist(parts[4]["bounds"][0], [-x,-1,4]),0)
    # Shoelace areas of the three pinned unit glyphs.
    removed = 0.1 * (0.41*1.35**2 + (0.3256+0.5392)*0.9**2)
    box = load("cases.json")["box"]
    labelled = json.loads(json.dumps(box))
    labelled["spec"]["operations"][0]["axis_labels"] = True
    labelled["volume_mm3"] -= removed
    engraved = probe(bins, labelled, b"")
    histories = {}
    for count in (33, 128):
        ops = [dict(shape="box", size=dict(x_mm=i, y_mm=2, z_mm=3)) for i in range(1, count+1)]
        history = {"spec": {"schema_id": "forma.solid-asset/1", "operations": ops},
                   "volume_mm3": 6*count, "lo": [-count/2,-1,-1.5], "hi": [count/2,1,1.5]}
        histories[count] = probe(bins, history, b"")
    return {"engraved": engraved, "histories": histories, "signed_extrusion": True, "turn_degrees": [90,270,360], "loft_mid_area_mm2": 4.5,
            "common_mm3": 12, "pattern_counts": [3,4], "mirror_mate": True}


GEOMETRY = ["create_sphere", "create_cone", "create_torus", "shell", "draft", "offset_shape"]


def geometry_probe(bins: dict[str, Path]) -> Record:
    """Check displaced primitives, oriented walls and signed box operations."""
    expected = {
        "sphere": (36*math.pi, [-2,-1,0], [4,5,6], "SPHERICAL_SURFACE"),
        "cone": (75*math.pi, [-4,-2,0], [6,7.4,10.2], "CONICAL_SURFACE"),
        "frustum": (56*math.pi, [-3,.4,1.8], [5,8.8,10.2], "CONICAL_SURFACE"),
        "torus": (48*math.pi**2, [-7,-4.8,-2.6], [9,8.8,8.6], "TOROIDAL_SURFACE"),
        "cup": (240, [-4,-2,3], [6,6,9], "PLANE"),
        "tube": (192, [-4,-2,3], [6,6,9], "PLANE"),
        "draft_in": (432, [-4.5,-2.5,3], [6.5,6.5,9], "PLANE"),
        "draft_out": (540, [-5,-3,3], [7,7,9], "PLANE"),
        "grow": (960, [-5,-3,2], [7,7,10], "PLANE"),
        "shrink": (192, [-3,-1,4], [5,5,8], "PLANE"),
    }
    ops = load("geometry.json")
    require(set(ops) == set(expected), "Geometry controls changed")

    def spec(name: str, **changes: Any) -> Record:
        """Use the same nonunit axis for both cone profiles and the torus."""
        axis = [0,3,4] if name in ("cone", "frustum", "torus") else [0,0,1]
        return {"schema_id": "forma.solid-asset/1", "geometry": {
            "origin": [1,2,3], "axis": axis, "operation": dict(ops[name], **changes)}}

    results = {}
    for name, (volume, lo, hi, surface) in expected.items():
        results[name] = probe(bins, {"spec": spec(name), "volume_mm3": volume, "lo": lo, "hi": hi,
                                     "surface": surface, "export_name": name}, b"")
    for name, changes, error in [
        ("sphere", {"radius": -1}, "dimension"),
        ("cone", {"height": 0}, "dimension"),
        ("torus", {"minor_radius": 6}, "dimension"),
        ("torus", {"minor_radius": 7}, "dimension"),
        ("cup", {"thickness": 4}, "dimension"),
        ("draft_in", {"angle": 60}, "dimension"),
        ("shrink", {"distance": -3}, "dimension"),
    ]:
        probe(bins, {"spec": spec(name, **changes), "error": error}, b"")
    return results


GENERATORS = ["gear_benchmark.spur_gear", "mechanism_benchmarks.hinge",
              "mechanism_benchmarks.flexure", "cad_generation.hardware_ir"]


def gear_check(pair: Record) -> int:
    """Check actual flank edges at all prescribed poses and a bad mesh phase."""
    left, right = pair["bodies"]
    pitch = pair["behavior"]["time_driver_driven_rad"]
    require(len(pitch) == 361 and left["origin"] == [-30, 0, 0]
            and right["origin"] == [30, 0, 0], "Wrong gear centers or cycle")
    outlines = []
    for body, teeth in ((left, 20), (right, 40)):
        rim, bore = body["layers"][0]["loops"]
        points = [complex(*edge["a"][:2]) for edge in rim]
        tips = [abs(p) > teeth+1.99999 for p in points]
        require(sum(t and not tips[i-1] for i, t in enumerate(tips)) == teeth
                and all(abs(math.hypot(*e["a"][:2])-3) < 1e-8 for e in bore), "Wrong teeth or bore")
        outlines.append(points)

    def nearby(index: int, angle: float) -> list[tuple[complex, complex]]:
        """Clip candidate edges to the overlap of the two addendum disks in X."""
        rot = complex(math.cos(angle), math.sin(angle))
        sign = 1 if index else -1
        pts = [p*rot+30*sign for p in outlines[index]]
        return [(a,b) for a,b in zip(pts, pts[1:]+pts[:1])
                if min(a.real*sign,b.real*sign) <= 2-10*sign+1e-8]

    def crossing(q: float, r: float) -> bool:
        """Find proper segment crossings between these non-nested simple rims."""
        second = nearby(1, r)
        for a,b in nearby(0, q):
            lo, hi = sorted((a.imag, b.imag))
            for c,d in second:
                if (c.imag > hi and d.imag > hi) or (c.imag < lo and d.imag < lo):
                    continue
                if ((c-a)/(b-a)).imag*((d-a)/(b-a)).imag < 0 and (
                        (a-c)/(d-c)).imag*((b-c)/(d-c)).imag < 0:
                    return True
        return False

    require(crossing(0, math.pi/40), "Wrong-phase gear control missed")
    for i, (t,q,r) in enumerate(pitch):
        require(abs(t-i/60) < 1e-9 and abs(q-math.tau*i/180) < 1e-9
                and abs(r+q/2) < 1e-9 and not crossing(q, r), f"Gear mismatch at {i}")
    return len(pitch)


def generator_probe(bins: dict[str, Path]) -> Record:
    """Generate the pinned mechanisms, reopen source and exercise parameter changes."""
    from copy import deepcopy
    specs = load("generators.json")
    output = ROOT / "target/cad175/generators"
    output.mkdir(parents=True, exist_ok=True)
    results: Record = {}

    def run(spec: Record, reject: str = "") -> tuple[Record, bytes]:
        """Require successful STEP or a clean diagnostic before export."""
        with TemporaryDirectory() as tmp:
            job = subprocess.run([bins["forma-solid"], "generate"], cwd=tmp, timeout=120,
                                 input=json.dumps(spec).encode(), capture_output=True)
            error = job.stderr.decode(errors="replace")
            if reject:
                require(job.returncode == 1 and reject in error and not job.stdout
                        and not list(Path(tmp).iterdir()), f"Expected {reject}, got {error}")
                return {}, b""
            require(job.returncode == 0, error)
            data = json.loads(job.stdout)
            require(data["source"] == spec, "Lost source parameters")
            return data, (Path(tmp) / "model.step").read_bytes()

    for name in ("gears", "hinge", "flexure", "hardware"):
        report, step = run(specs[name])
        require(run(report["source"]) == (report, step), f"{name} replay drift")
        (output / (name+".step")).write_bytes(step)
        bodies = report["bodies"]
        behavior = report["behavior"]
        volumes = [b["volume_mm3"] for b in bodies]
        results[name] = {"sha256": digest(step), "volumes": volumes, "refs": [b["ref"] for b in bodies]}
        if name == "gears":
            results[name]["samples"] = gear_check(report)
            run(dict(specs[name], bore_diameter_mm=36), "root wall")
        elif name == "hinge":
            angles = behavior["angles_rad"]
            require(len(angles) == 111 and all(abs(a-math.radians(i)) < 1e-9 for i,a in enumerate(angles)),
                    "Incomplete hinge sweep")
            fixed, moving = bodies

            def spans(body: Record, radius: float) -> list[tuple[float, float]]:
                """Recover axial intervals from the actual circular wall sections."""
                offset = body["origin"][0]
                return [(round(offset+l["lo"], 6), round(offset+l["hi"], 6)) for l in body["layers"]
                        if any(e["center"] == [0,0,0] and abs(math.hypot(*e["a"])-radius) < 1e-8
                               for loop in l["loops"] for e in loop)]

            require(spans(fixed, 2.35) == spans(fixed, 4.15) == [(-28,-14.2),(14.2,28)]
                    and spans(moving, 2.8) == [(-30.2,-28.4),(28.4,30.2)]
                    and spans(moving, 5) == [(-13.8,-5),(-5,5),(5,13.8)]
                    and spans(moving, 2) == [(-28.4,-28),(-28,-13.8),(13.8,28),(28,28.4)],
                    "Lost knuckles, pin or retaining caps")
            require(abs(behavior["radial_mm"]-.35) < 1e-9 and abs(behavior["axial_mm"]-.4) < 1e-9
                    and abs(behavior["retention_mm"]-.45) < 1e-9
                    and fixed["axes"][2] == moving["axes"][2] == [1,0,0], "Hinge fit changed")
            results[name]["samples"] = len(angles)
            run(dict(specs[name], pin_diameter_mm=9), "clearance")
            run(dict(specs[name], travel_deg=150), "interference")
        elif name == "flexure":
            inertia = 14*.8**3/12
            delta = 7.6**3/(3*1800*inertia)
            require(abs(volumes[0]-(2*24*24*4+7.6*14*.8)) < 1e-7 and
                    abs(behavior["deflection_mm"]-delta) < 1e-9 and
                    abs(behavior["root_stress_mpa"]-7.6*.4/inertia) < 1e-9, "Flexure regression")
            reverse, _ = run(dict(specs[name], load_n=2, bend_direction="negative_z"))
            require(abs(reverse["behavior"]["deflection_mm"]+2*delta) < 1e-9 and
                    len(behavior["preview_xyzw"]) == 41 and
                    abs(behavior["preview_xyzw"][-1][1]+math.sin(math.radians(11))) < 1e-9,
                    "Wrong bend direction or load scaling")
            results[name]["deflection_mm"] = delta
            run(dict(specs[name], load_n=100), "small deflection")
        else:
            refs = ["enclosure", "PCB1", "U1", "J1"]
            require(results[name]["refs"] == refs and [s["install"] for s in behavior["stages"]] == refs
                    and math.dist(volumes, [24832,4800,576,1200]) < 1e-7, "Hardware stages changed")
            for i in range(1,4):
                partial = deepcopy(specs[name])
                partial["component_placements"] = partial["component_placements"][:i]
                stage, _ = run(partial)
                require(stage["bodies"] == bodies[:i+1], "Changed component identity or geometry")
            edited = deepcopy(specs[name])
            placements = edited["component_placements"]
            placements[1]["position_mm"][0] = -9
            changed, _ = run(edited)
            require(changed["bodies"][2]["origin"][0] == -9 and
                    changed["bodies"][3] == bodies[3], "Stale placement or unrelated change")
            placements.reverse()
            run(edited, "Blocked insertion")
            placements.reverse()
            placements[1]["position_mm"][0] = 37
            run(edited, "clearance")
    return results


def probe(bins: dict[str, Path], case: Record, table: bytes) -> Record:
    """Use fresh staging and compare the receipt to analytic expectations."""
    if case.get("service") == "generators":
        return generator_probe(bins)
    if case.get("service") == "geometry":
        return geometry_probe(bins)
    if case.get("service") == "features":
        return feature_probe(bins)
    if case.get("service") == "physics":
        return physics_probe(bins)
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
        if "surface" in case:
            require((case["surface"]+"(").encode() in files["model.step"], "Lost analytic support")
            output = ROOT / "target/cad175/geometry"
            output.mkdir(parents=True, exist_ok=True)
            (output / (case["export_name"]+".step")).write_bytes(files["model.step"])
        stl = files["model.stl"]
        count, = struct.unpack_from("<I", stl, 80)
        require(count > 0 and len(stl) == 84 + count * 50, "Invalid binary STL")
        volume = 0.0
        for triangle in struct.iter_unpack("<12fH", stl[84:]):
            a, b, c, d, e, f, g, h, i = triangle[3:12]
            volume += (a*(e*i-f*h) + b*(f*g-d*i) + c*(d*h-e*g))/6
        require(abs(volume/geo["volume_mm3"] - 1) < 0.01, "Preview volume outside 1%")
        if spec and len(spec.get("operations", [])) > 32:
            nodes = json.loads(files["model.tree.json"])["nodes"]
            require(len(nodes) == 3*len(spec["operations"])-1 and
                    [n["feature"]["width"] for n in nodes if n["feature"]["kind"] == "rectangle"]
                    == [op["size"]["x_mm"] for op in spec["operations"]], "Truncated or reordered history")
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
    require(digest((DATA / "physics.json").read_text(encoding="utf-8").encode()) == sources["physics_sha256"],
            "Physics fixture drift")
    require(digest((DATA / "features.json").read_text(encoding="utf-8").encode()) == sources["features_sha256"],
            "Feature fixture drift")
    require(digest((DATA / "geometry.json").read_text(encoding="utf-8").encode()) == sources["geometry_sha256"],
            "Geometry fixture drift")
    require(digest((DATA / "generators.json").read_text(encoding="utf-8").encode()) == sources["generators_sha256"],
            "Generator fixture drift")
    cases["generators"] = {"service": "generators", "proves": GENERATORS}
    cases["geometry"] = {"service": "geometry", "proves": GEOMETRY}
    cases["features"] = {"service": "features", "proves": FEATURES}
    cases["physics"] = {"service": "physics", "proves": PHYSICS}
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
            "decision_counts": {"native_required": 0, **Counter(row["decision"] for row in decisions.values())},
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
