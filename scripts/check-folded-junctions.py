"""Inspect blend_exchange STEP files independently with cadquery-ocp, NumPy and SciPy."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from tempfile import NamedTemporaryFile
from typing import Iterator

import numpy as np
import OCP
from scipy.interpolate import BSpline
from scipy.optimize import brentq
from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Builder, BRep_Tool
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepAdaptor import BRepAdaptor_Surface as Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Check
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.GeomAbs import GeomAbs_BSplineSurface, GeomAbs_Sphere
from OCP.IFSelect import IFSelect_RetDone
from OCP.Precision import Precision
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_SHELL, TopAbs_SOLID, TopAbs_VERTEX, TopAbs_ShapeEnum
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS, TopoDS_Compound, TopoDS_Shape
from OCP.gp import gp_Pnt, gp_Vec

FIXTURES = Path(__file__).resolve().parents[1] / "fixtures" / "blends178"


def shapes(shape: TopoDS_Shape, kind: TopAbs_ShapeEnum) -> Iterator[TopoDS_Shape]:
    """Iterate all matching subshapes in the imported topology."""
    explorer = TopExp_Explorer(shape, kind)
    while explorer.More():
        yield explorer.Current()
        explorer.Next()


def face_bounds(face: TopoDS_Shape) -> Bnd_Box:
    """Bound the original surface and its trimming topology without triangulation."""
    box = Bnd_Box()
    BRepBndLib.Add_s(face, box, False)
    for kind in (TopAbs_EDGE, TopAbs_VERTEX):
        for item in shapes(face, kind):
            part = Bnd_Box()
            BRepBndLib.Add_s(item, part, False)
            box.Add(part)
    if box.IsVoid():
        raise ValueError("Missing face bounds")
    tolerance = max(BRep_Tool.MaxTolerance_s(face, k)
                    for k in (TopAbs_FACE, TopAbs_EDGE, TopAbs_VERTEX))
    box.SetGap(box.GetGap() + tolerance + Precision.Confusion_s())
    return box


def batches(boxes: list[Bnd_Box], limit: int) -> Iterator[tuple[list[int], int]]:
    """Cover every overlapping pair once or more, keeping only one row of blocks."""
    if limit < 2:
        raise ValueError("At least two faces are required")
    width = limit // 2
    for start in range(0, len(boxes), width):
        left = range(start, min(start + width, len(boxes)))
        # Each pair belongs to one block, including diagonal blocks. Combine
        # sparse blocks to avoid an OCCT invocation for every isolated pair.
        group: set[int] = set()
        count = 0
        for offset in range(start, len(boxes), width):
            right = range(offset, min(offset + width, len(boxes)))
            members: set[int] = set()
            candidates = 0
            for i in left:
                for j in right:
                    if i < j and not boxes[i].IsOut(boxes[j]):
                        members.update((i, j))
                        candidates += 1
            if not members:
                continue
            if len(group | members) > limit:
                yield sorted(group), count
                group, count = set(), 0
            group.update(members)
            count += candidates
        if group:
            yield sorted(group), count


def check_group(faces: list[TopoDS_Shape], indices: list[int]) -> None:
    """Keep shared topology intact and reject any OCCT interference."""
    builder = BRep_Builder()
    group = TopoDS_Compound()
    builder.MakeCompound(group)
    for i in indices:
        builder.Add(group, faces[i])
    if not BRepAlgoAPI_Check(group, True, True).IsValid():
        raise ValueError(f"OpenCascade rejected faces {indices}")


def checkpoint_path(directory: Path, step: Path, limit: int) -> Path:
    """Separate trusted local progress by exact input, code, binding and batch size."""
    digest = hashlib.sha256(f"{OCP.__version__}/{limit}".encode())
    for path in (Path(__file__), step):
        content = hashlib.sha256()
        with path.open("rb") as source:
            for block in iter(lambda: source.read(1 << 20), b""):
                content.update(block)
        digest.update(content.digest())
    directory.mkdir(parents=True, exist_ok=True)
    return directory / f"{digest.hexdigest()}.json"


def check_boundary(faces: list[TopoDS_Shape], limit: int, checkpoint: Path | None = None) -> None:
    """Check all faces and all potentially interacting boundary pairs."""
    if not faces:
        raise ValueError("Empty solid boundary")
    for i, face in enumerate(faces):
        if not BRepAlgoAPI_Check(face, True, True).IsValid():
            raise ValueError(f"OpenCascade rejected face {i}")
    boxes = [face_bounds(f) for f in faces]
    resume = 0
    expected = ""
    signature = hashlib.sha256()
    if checkpoint and checkpoint.exists():
        resume, expected = json.loads(checkpoint.read_text())
        if type(resume) is not int or resume < 1:
            raise ValueError("Invalid batch checkpoint")
    checked = 0
    number = 0
    for number, (group, count) in enumerate(batches(boxes, limit), 1):
        signature.update(json.dumps([group, count]).encode())
        checked += count
        if number <= resume:
            if number == resume:
                if signature.hexdigest() != expected:
                    raise ValueError("Batch schedule changed")
                print("Resuming after batch", number, flush=True)
            continue
        check_group(faces, group)
        if checkpoint:
            with NamedTemporaryFile("w", dir=checkpoint.parent, delete=False) as temp:
                json.dump([number, signature.hexdigest()], temp)
            Path(temp.name).replace(checkpoint)
        if number == 1 or number % 10 == 0:
            print("Completed batches", number, "candidate pairs", checked, flush=True)
    if resume > number:
        raise ValueError("Batch checkpoint exceeds schedule")
    total = len(faces) * (len(faces) - 1) // 2
    print("Boundary pairs", total, "checked", checked, "disjoint", total - checked, flush=True)


def read(path: Path, batch_size: int = 0, resume_dir: Path | None = None) -> list[Surface]:
    """Require a single valid solid with no self-intersections or small edges."""
    checkpoint = checkpoint_path(resume_dir, path, batch_size) if resume_dir else None
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone
    assert reader.TransferRoots() == 1
    solid, = shapes(reader.OneShape(), TopAbs_SOLID)
    shell, = shapes(solid, TopAbs_SHELL)
    assert BRep_Tool.IsClosed_s(shell), path.stem
    assert BRepCheck_Analyzer(solid).IsValid()
    faces = list(shapes(solid, TopAbs_FACE))
    if batch_size:
        # Retain the whole-solid small-edge check. Only the self-intersection
        # work moves to compounds of the original (shared) faces.
        assert BRepAlgoAPI_Check(solid, True, False).IsValid()
        check_boundary(faces, batch_size, checkpoint)
    else:
        if path.stem in DENSE:
            for index, face in enumerate(faces):
                assert BRepAlgoAPI_Check(face, True, True).IsValid(), (path.stem, index)
        assert BRepAlgoAPI_Check(solid, True, True).IsValid()
    return [Surface(TopoDS.Face_s(f)) for f in faces]


def contact(s: Surface, u: float, v: float) -> tuple[gp_Pnt, gp_Vec]:
    """Return the position and unit surface normal at a contact station."""
    p, a, b = gp_Pnt(), gp_Vec(), gp_Vec()
    s.D1(u, v, p, a, b)
    return p, a.Crossed(b).Normalized()


CURVED = {"curved-loop": 3, "curved-valley": 5, "curved-tree": 3,
          "curved-five": 1, "curved-six": 2}
# Rotation about Z in degrees, then translation along the rotated v axis in mm.
DENSE = {"dense-union": (5., 0.), "dense-inward": (5., 0.),
         "dense-11p5deg": (11.5, 0.),
         "dense-12p5deg": (12.5, 0.),
         "dense-13p5deg": (13.5, 0.),
         "dense-14p5deg": (14.5, 0.),
         "dense-12deg": (12., 0.), "dense-14deg": (14., 0.)}
# Keep the historical names of the shifted 2° and 5° fixtures.
INTEGER_SWEEP = {name: (float(angle), .25) for angle, name in enumerate((
    "chain-1deg", "shifted-chain", "chain-3deg", "chain-4deg", "tilted-chain",
    "chain-6deg", "chain-7deg", "chain-8deg", "chain-9deg", "chain-10deg",
    "chain-11deg", "chain-12deg", "chain-13deg", "chain-14deg", "chain-15deg",
), start=1)}
ROTATED = {**DENSE, **INTEGER_SWEEP,
           "long-four": (0., 0.), "long-inward": (0., 0.), "long-seven": (0., 0.),
           "chain-7p5deg": (7.5, .25),
           "chain-8p5deg": (8.5, .25),
           "chain-11p5deg": (11.5, .25),
           "chain-12p5deg": (12.5, .25),
           "mirrored-chain": (-5., .25), "tilted-center": (5., 0.)}
REPEATED = {**dict.fromkeys(ROTATED, 3), "repeat-four": 1, "repeat-inward": 1, "repeat-chain": 3,
            "repeat-oblique": 3, "repeat-offset": 3, "long-seven": 5, "long-inward": 5,
            **dict.fromkeys(DENSE, 5)}
REGION_BRIDGES = {**REPEATED, **CURVED, "obtuse-loop": 3, "uneven-tree": 3, "pentagon-valley": 5,
                  "mixed-forks": 1, "mixed-valleys": 1, "double-four": 1,
                  "five-spoke": 1, "six-spoke": 2}
# Arm counts per ball, ordered by the vertex radius entries in the design.
VALENCES = {**dict.fromkeys(ROTATED, (4, 4, 3, 3)),
            **dict.fromkeys(DENSE, (4, 4, 4, 4, 3, 3)),
            "long-four": (4, 4, 4, 4), "long-inward": (4, 4, 4, 4, 3, 3),
            "long-seven": (4, 4, 4, 4, 3, 3),
            "mixed-forks": (4, 3), "mixed-valleys": (4, 3), "double-four": (4, 4),
            "five-spoke": (5, 3), "six-spoke": (6, 3, 3),
            "curved-five": (5, 3), "curved-six": (6, 3, 3),
            "repeat-four": (4, 4), "repeat-inward": (4, 4),
            "repeat-chain": (4, 4, 3, 3), "repeat-oblique": (4, 4, 3, 3),
            "repeat-offset": (3, 3, 3, 3)}


def section_radius(s: Surface, t: float) -> float:
    """Fit the circle through the two contacts and the middle of a section."""
    a, b, c = (s.Value(t, v) for v in (0., 0.5, 1.))
    return circle_radius(a, b, c)


def circle_radius(a: gp_Pnt, b: gp_Pnt, c: gp_Pnt) -> float:
    """Return the circumradius through three distinct section samples."""
    area = gp_Vec(a, b).Crossed(gp_Vec(a, c)).Magnitude()
    return a.Distance(b) * b.Distance(c) * c.Distance(a) / (2 * area)


def region_radii(name: str, faces: list[Surface], law: dict[str, list[float]]) -> None:
    """Follow fitted spans from each ball to the wall or the shared section."""
    strips = [s for s in faces if s.GetType() == GeomAbs_BSplineSurface and s.VDegree() == 2]
    starts, ends = [], []
    balls = [s.Sphere() for s in faces if s.GetType() == GeomAbs_Sphere]
    gap = sine = 0.
    error = 0.
    samples = 0
    while strips:
        chain = [strips.pop()]
        for end in (0, 1):
            while True:
                tip = chain[-1] if end else chain[0]
                p = tip.Value(end, .5)
                near = [s for s in strips if p.Distance(s.Value(1-end, .5)) < 1e-7]
                if not near:
                    break
                s, = near
                strips.remove(s)
                chain.insert(len(chain) if end else 0, s)
        # Check multiplicities below, including an exterior arm that
        # shares its radius with a bridge after a recovery edit.
        start, end_radius = section_radius(chain[0], 0.), section_radius(chain[-1], 1.)
        a = min(law["vertices"], key=lambda r: abs(r-start))
        b = min(law["edges"], key=lambda r: abs(r-end_radius))
        starts.append(a)
        ends.append(b)
        if name in VALENCES or name in CURVED:
            ball, = [s for s in balls if abs(s.Radius() - a) < 1e-7]
            # A shared endpoint radius alone cannot establish tangency.
            # Sample the whole arc against the actual exported ball.
            for v in np.linspace(0., 1., 65):
                point, normal = contact(chain[0], 0., v)
                radial = gp_Vec(ball.Location(), point)
                gap = max(gap, abs(radial.Magnitude() - a))
                sine = max(sine, normal.Crossed(radial.Normalized()).Magnitude())
        for i, s in enumerate(chain):
            for u in np.linspace(0., 1., 17):
                t = (i+u)/len(chain)
                expected = a+(b-a)*t*t*(3-2*t)
                error = max(error, abs(section_radius(s, u)-expected))
                samples += 1
    print("Section samples and maximum radius error", samples, error)
    valences = VALENCES.get(name, (3,)*len(balls))
    expected_starts = [r for r, n in zip(law["vertices"], valences, strict=True) for _ in range(n)]
    assert sorted(starts) == sorted(expected_starts)
    if name in VALENCES or name in CURVED:
        print("Ball arc samples, gap and tangent sine", 65*len(starts), gap, sine)
        assert gap < 1e-7 and sine < 2e-6
    assert sorted(ends) == sorted(law["edges"]+law["edges"][-REGION_BRIDGES[name]:])
    assert error < 1e-7, (name, error)


def quadratic(patch: dict) -> np.ndarray:
    """Recover a physical quadratic from an independent rational tensor evaluation."""
    net = np.asarray(patch["net"], dtype=float)
    basis = []
    for axis, count in zip(("u", "v"), net.shape[:2], strict=True):
        spec = patch[axis]
        spline = BSpline(spec["knots"], np.eye(count), spec["degree"])
        basis.append(spline(np.linspace(0., 1., 9)))
    net[:, :, :3] *= net[:, :, 3:]
    samples = np.einsum("ui,vj,ijk->uvk", *basis, net).reshape(-1, 4)
    x, y, z = (samples[:, :3]/samples[:, 3:]).T
    columns = np.stack((np.ones_like(x), x, y, x*x, x*y, y*y), axis=1)
    coeff, _, rank, _ = np.linalg.lstsq(columns, z, rcond=None)
    assert rank == 6 and np.max(np.abs(columns @ coeff - z)) < 1e-8
    return coeff


def region_contacts(name: str, faces: list[Surface]) -> np.ndarray:
    """Compare both ends of every section to the original quadratic envelope."""
    nodes = json.loads((FIXTURES / f"{name}.json").read_text())["nodes"]
    patches = [n["feature"]["patch"] for n in nodes if n["feature"]["kind"] == "nurbs"]
    mode, = {n["feature"]["mode"] for n in nodes if n["feature"]["kind"] == "boolean"}
    sign = {"intersect": -1, "union": 1}[mode]
    roofs = np.array([quadratic(p) for p in patches])
    if name in INTEGER_SWEEP:
        # Recover the five height functions from the actual NURBS. A duplicate
        # fixture under a new angle name must fail before the STEP comparison.
        angle, shift = INTEGER_SWEEP[name]
        x, y = np.array([(a, b) for a in (-20., 0., 20.) for b in (-20., 0., 20.)]).T
        theta = np.deg2rad(angle)
        u = x*np.cos(theta) + y*np.sin(theta)
        v = y*np.cos(theta) - x*np.sin(theta) - shift
        datum = 35 + .0003*(x*x + y*y)
        rise = .0235*(v*v - 81)
        expected = datum + np.array([.3*u, -.3*u, rise+.15*u, rise-.15*u,
                                     rise+.026*(v*v-15.2**2)])
        actual = roofs @ np.array([np.ones_like(x), x, y, x*x, x*y, y*y])
        assert mode == "union" and actual.shape == expected.shape
        assert np.max(np.abs(actual-expected)) < 1e-8, name
        print("Five-roof rotation (degrees) and shift (mm)", angle, shift)
    if name not in CURVED and name not in REPEATED:
        k = .0004 if name == "obtuse-loop" else .0003
        assert np.allclose(roofs[:, 3:], [k, 0., k], rtol=0, atol=1e-10)
        for patch, (base, dx, dy, *_) in zip(patches, roofs, strict=True):
            size = patch["net"][2][2][0]
            for row in patch["net"]:
                for x, y, z, weight in row:
                    # The middle Bernstein coefficient of x² is -size².
                    h = base+dx*x+dy*y+k*(2*(x*x+y*y)-2*size**2)
                    assert abs(z-h) < 1e-8 and weight == 1
    if name in {"curved-tree", "repeat-inward", "repeat-chain"}:
        assert patches[1]["u"]["degree"] == 3 and .35 in patches[2]["v"]["knots"]
        assert all(any(q[3] != 1 for row in p["net"] for q in row) for p in patches[1:3])
    if name in ROTATED:
        # Include the corner triangles. A strip may meet the correct
        # contacts while its fan extends under another roof.
        errors = []
        for s in faces:
            if s.GetType() != GeomAbs_BSplineSurface or (s.UDegree(), s.VDegree()) != (6, 6):
                continue
            for u in np.linspace(0., 1., 9):
                for v in np.linspace(0., 1., 9):
                    x, y, z = s.Value(u, v).Coord()
                    height = np.max(sign * roofs @ [1., x, y, x*x, x*y, y*y])
                    errors.append(abs(sign*z - height))
        assert errors and max(errors) < 1e-7, name
        print("Roof samples and maximum height error", len(errors), max(errors))
    gap = sine = 0.
    samples = 0
    for s in faces:
        if s.GetType() != GeomAbs_BSplineSurface or s.VDegree() != 2:
            continue
        for u in np.linspace(0., 1., 9):
            for v in (0., 1.):
                pt, normal = contact(s, u, v)
                x, y, z = pt.Coord()
                heights = roofs @ [1., x, y, x*x, x*y, y*y]
                owner = np.argmax(sign*heights)
                gap = max(gap, abs(z-heights[owner]))
                _, dx, dy, xx, xy, yy = roofs[owner]
                expected = gp_Vec(-dx-2*xx*x-xy*y, -dy-xy*x-2*yy*y, 1).Normalized()
                sine = max(sine, normal.Crossed(expected).Magnitude())
                samples += 1
    print("Roof contacts, height error and tangent sine", samples, gap, sine)
    assert samples > 0 and max(gap, sine) < 2e-6
    return sign*roofs


def check_curved_section(roofs: np.ndarray, surface: Surface, t: float) -> None:
    """Find the sharp trim between contacts and check its curvature and section direction."""
    a, b = (np.array(surface.Value(t, v).Coord()[:2]) for v in (0., 1.))

    def heights(u: float) -> np.ndarray:
        """Evaluate the signed envelope candidates along the exported section."""
        x, y = a + u*(b-a)
        return roofs @ [1., x, y, x*x, x*y, y*y]

    i, j = np.argmax(heights(0.)), np.argmax(heights(1.))
    assert i != j
    u = brentq(lambda f: heights(f)[i]-heights(f)[j], 0., 1.)
    assert np.max(heights(u)) - heights(u)[i] < 1e-8
    x, y = a + u*(b-a)
    _, dx, dy, xx, xy, yy = roofs[i]-roofs[j]
    normal = np.array([dx+2*xx*x+xy*y, dy+xy*x+2*yy*y])
    slope = np.linalg.norm(normal)
    tangent = np.array([-normal[1], normal[0]]) / slope
    # For F = h_i - h_j, the curvature magnitude is |T' Hess(F) T| / |grad F|.
    curvature = abs(tangent @ [[2*xx, xy], [xy, 2*yy]] @ tangent) / slope
    sine = abs(tangent @ (b-a)) / np.linalg.norm(b-a)
    print("Projected curvature and section tangent error", curvature, sine)
    assert curvature > 1e-5 and sine < 2e-6


def repeated_sites(name: str, faces: list[Surface], law: dict[str, list[float]]) -> np.ndarray:
    """Check each ball against its expected sharp site in original radius order."""
    sites = [[0., -9.], [0., 9.]]
    if name == "repeat-offset":
        # Roof D is lowered by 1.2 + 0.03y. At B=C=D, x = -4 - 0.1y
        # and 0.0235(y² - 81) = -0.45x.
        roots = sorted(np.roots([.0235, -.045, -.0235*81 - 1.8]))
        sites.extend([[-4.-.1*y, y] for y in roots])
    elif name in DENSE:
        sites.extend([[0., -15.2], [0., 15.2], [0., -18.], [0., 18.]])
    elif name in {"long-four", "long-inward", "long-seven"}:
        sites.extend([[0., -14.], [0., 14.]])
        if name != "long-four":
            sites.extend([[0., -17.], [0., 17.]])
    elif REPEATED[name] == 3:
        sites.extend([[0., -15.2], [0., 15.2]])
    angle, shift = ROTATED.get(name, (2. if name == "repeat-oblique" else 0., 0.))
    theta = np.deg2rad(angle)
    co, si = np.cos(theta), np.sin(theta)
    positions = (np.array(sites) + [0., shift]) @ [[co, si], [-si, co]]
    balls = [s.Sphere() for s in faces if s.GetType() == GeomAbs_Sphere]
    for q, r in zip(positions, law["vertices"], strict=True):
        ball, = [b for b in balls if abs(b.Radius() - r) < 1e-7]
        assert np.linalg.norm(ball.Location().Coord()[:2]-q) < r
    return positions


def on_splice(name: str, roofs: np.ndarray, sites: np.ndarray,
              index: int, surface: Surface, t: float) -> bool:
    """Identify a section from its plane and supporting roofs before measuring it."""
    a, b = [(0, 1), (0, 2), (1, 3), (2, 4), (3, 5)][index]
    mid = .5*(sites[a]+sites[b])
    direction = sites[b]-sites[a]
    direction /= np.linalg.norm(direction)
    owners = []
    for v in (0., 1.):
        x, y, _ = surface.Value(t, v).Coord()
        # In these designs each splice lies on the perpendicular bisector.
        if abs((np.array([x, y])-mid) @ direction) >= 1e-7:
            return False
        owners.append(np.argmax(roofs @ [1., x, y, x*x, x*y, y*y]))
    outer = [1, 2] if name == "repeat-offset" else [2, 3]
    if index >= 3:
        return sorted(owners) == [4, 5]
    return sorted(owners) == ([0, 1] if index == 0 else outer)


def bridge(name: str, faces: list[Surface]) -> None:
    """Measure each shared section, junction ball and exterior arm radius."""
    balls = sorted(s.Sphere().Radius() for s in faces if s.GetType() == GeomAbs_Sphere)
    law = json.loads((FIXTURES / f"{name}.json").read_text())["nodes"][-1]["feature"]["network_radii"]
    assert len(balls) == len(law["vertices"])
    assert np.allclose(balls, sorted(law["vertices"]), atol=1e-7, rtol=0)
    ends = [(s, t) for s in faces if s.GetType() == GeomAbs_BSplineSurface
            and s.VDegree() == 2 for t in (0., 1.)]
    radii = [section_radius(s, t) for s, t in ends]
    for expected in law["edges"]:
        assert min(abs(x - expected) for x in radii) < 1e-7
    if name == "cubic-fork":
        return  # one ball, no splice
    if name in {"twin-forks", "twin-valleys"}:
        # Two sites on the same roof triple. Check the bridge's location
        # as well as the radius, and keep the ball IDs in spatial order.
        axis = 1 if name == "twin-forks" else 2
        centers = sorted((s.Sphere().Location().Coord(axis), s.Sphere().Radius())
                         for s in faces if s.GetType() == GeomAbs_Sphere)
        for (position, radius), expected, station in zip(
                centers, law["vertices"], (-10., 10.), strict=True):
            assert abs(position - station) < 1. and abs(radius - expected) < 1e-7
        joined = [(s, t) for (s, t), radius in zip(ends, radii, strict=True)
                  if abs(radius - law["edges"][-1]) < 1e-7]
        assert len(joined) == 2
        for s, t in joined:
            assert all(abs(s.Value(t, v).Coord(axis)) < 1e-7 for v in (0., .5, 1.))
        check_splice(*joined)
        return
    sites = repeated_sites(name, faces, law) if name in REPEATED else None
    roofs = None
    if name in REGION_BRIDGES:
        roofs = region_contacts(name, faces)
        region_radii(name, faces, law)
    if name in REGION_BRIDGES or name in {"oblique-loop", "oblique-tree", "oblique-double-exit"}:
        # In the repeated cases the tenth arm can be edited to the
        # same radius as the seventh. Locate both halves geometrically.
        count = REGION_BRIDGES.get(name, 3)
        for index, expected in enumerate(law["edges"][-count:]):
            if sites is not None:
                assert roofs is not None
                joined = [(s, t) for s, t in ends if on_splice(name, roofs, sites, index, s, t)]
                assert len(joined) == 2, (name, index, len(joined))
                for s, t in joined:
                    assert abs(section_radius(s, t) - expected) < 1e-7, (name, index, expected)
                check_splice(*joined)
                continue
            joined = [(s, t) for (s, t), radius in zip(ends, radii, strict=True)
                      if abs(radius - expected) < 1e-7]
            assert len(joined) == 2
            if name in CURVED:
                assert roofs is not None
                check_curved_section(roofs, *joined[0])
            for s, t in joined:
                chord = gp_Vec(s.Value(t, 0.), s.Value(t, 1.))
                if name in {"mixed-forks", "mixed-valleys", "double-four"}:
                    assert abs(chord.X()) > 1e-5 and abs(chord.Y()) < 1e-8
                    assert abs(s.Value(t, .5).Y() - .5) < 1e-7
                else:
                    assert min(abs(chord.X()), abs(chord.Y())) > 1e-5
            check_splice(*joined)
        return
    if name == "fork-ladder":
        # Four exterior arms followed by seven bridges in row order.
        # Several bridges lie in one plane, so match each by both its
        # location and its independently measured circular radius.
        sections = [(1, 0.), (2, -10.), (1, 0.), (2, -10.),
                    (2, 10.), (1, 0.), (2, 10.)]
        for (axis, station), expected in zip(sections, law["edges"][4:], strict=True):
            joined = [(s, t) for (s, t), radius in zip(ends, radii, strict=True)
                      if abs(radius - expected) < 1e-7
                      and abs(s.Value(t, 0.5).Coord(axis) - station) < 1e-9]
            assert len(joined) == 2
            check_splice(*joined)
        return
    stations = [-10., 10.] if name == "fork-chain" else [0.]
    for station in stations:
        joined = [(s, t) for s, t in ends if abs(s.Value(t, 0.5).Y() - station) < 1e-9]
        assert len(joined) == 2
        check_splice(*joined)


def check_splice(first: tuple[Surface, float], last: tuple[Surface, float]) -> None:
    """Compare two independently exported circular boundaries and normals."""
    (left, u), (right, w) = first, last
    flip = left.Value(u, 0.).Distance(right.Value(w, 0.)) > 1e-9
    gap = sine = 0.
    for t in np.linspace(0., 1., 65):
        p, x = contact(left, u, t)
        q, y = contact(right, w, 1. - t if flip else t)
        gap = max(gap, p.Distance(q))
        sine = max(sine, x.Crossed(y).Magnitude())
    print("Bridge gap and tangent sine", gap, sine)
    assert gap < 1e-7 and sine < 2e-6


def skew(name: str, faces: list[Surface]) -> None:
    """Check the mixed edge laws and oblique rolling transition in stock coordinates."""
    law = json.loads((FIXTURES / f"{name}.json").read_text())["nodes"][-1]["feature"]["network_radii"]
    notch = name == "skew-notch"
    # L/R, F/B and d/m/t are the stock walls and elevations. Y and S
    # bound the tool at y=16 and x=20+0.1(y-16). Keys follow design
    # radius slots, independently of the ordering of STEP faces.
    planes = {
        "L": (1, 0, 0, 0), "R": (1, 0, 0, 40), "F": (0, 1, 0, 0),
        "B": (0, 1, 0, 32), "Y": (0, 1, 0, 16), "S": (1, -.1, 0, 18.4),
        "d": (0, 0, 1, 0), "m": (0, 0, 1, 14), "t": (0, 0, 1, 26),
    }
    if notch:
        edges = "FR BR FL BL BS RY SY Fd Rd Bd Ld Rm Bm Sm Ym Ft Rt Bt Lt St Yt"
        vertices = "FLd FRd RYm BRd BRm BSm BLd SYm BSt SYt BLt FLt FRt RYt"
    else:
        edges = "FL FR BL BR RY BS SY Ld Fd Rd Bd Lm Fm Rm Bm Ym Sm Rt Bt Yt St"
        vertices = "BLd FLd FLm BLm FRd FRm RYm BRd BSm SYm RYt SYt BRt BSt"
    radii = dict(zip(edges.split(), law["edges"], strict=True))
    balls = dict(zip(vertices.split(), law["vertices"], strict=True))
    # At a saddle only the two like-signed arms approach the vertex
    # radius. The third arm retains its own radius into the rolling rim.
    carriers = {"RYm": "Ym", "BSm": "Sm", "SYt" if notch else "SYm": "SY"}
    gaps, sines, errors = [], [], []

    def support(surface: Surface, u: float, v: float) -> str:
        """Identify a contact by both position and normal, even near a crossing."""
        p, normal = contact(surface, u, v)
        matches = []
        for key, (a, b, c, h) in planes.items():
            n = gp_Vec(a, b, c)
            gap = abs(a*p.X()+b*p.Y()+c*p.Z()-h) / n.Magnitude()
            sine = normal.Crossed(n.Normalized()).Magnitude()
            if gap < 1e-7 and sine < 2e-6:
                matches.append(key)
                gaps.append(gap)
                sines.append(sine)
        assert len(matches) == 1, (name, p.Coord(), matches)
        return matches[0]

    splines = [s for s in faces if s.GetType() == GeomAbs_BSplineSurface]
    strips = [s for s in splines if s.UDegree() in (1, 3) and s.VDegree() == 2]
    groups: dict[str, list[Surface]] = {key: [] for key in radii}
    for s in strips:
        key, = {"".join(sorted(support(s, u, v) for v in (0., 1.)))
                for u in np.linspace(0., 1., 9)}
        groups[key].append(s)

    for key, group in groups.items():
        ends = []
        for vertex in balls:
            if all(k in vertex for k in key):
                matrix = np.array([planes[k] for k in vertex])
                xyz = np.linalg.solve(matrix[:, :3], matrix[:, 3])
                r = radii[key] if carriers.get(vertex) == key else balls[vertex]
                ends.append((xyz, r))
        (a, start), (b, finish) = ends

        def station(surface: Surface, u: float) -> float:
            """Project the section midpoint onto the original sharp edge."""
            return float((np.array(surface.Value(u, .5).Coord())-a) @ (b-a))

        group.sort(key=lambda s: station(s, .5))
        assert [s.UDegree() for s in group] == [3, 1, 3], (name, key)
        limits = [start, radii[key], radii[key], finish]
        previous = None
        for i, s in enumerate(group):
            reverse = station(s, 0.) > station(s, 1.)
            if previous:
                check_splice(previous, (s, float(reverse)))
            previous = (s, float(not reverse))
            for t in np.linspace(0., 1., 17):
                expected = limits[i] + (limits[i+1]-limits[i])*t*t*(3-2*t)
                errors.append(abs(section_radius(s, 1.-t if reverse else t)-expected))
                assert errors[-1] < 1e-7, (name, key, i, t, expected, errors[-1])

    # The degree-six boundary follows an oblique cut. Check the cylinder
    # against its known axis and the rolling arc against the back wall.
    collar, = [s for s in splines if (s.UDegree(), s.VDegree()) == (1, 6)]
    rim, = [s for s in splines if (s.UDegree(), s.VDegree()) == (2, 6)]
    radius = radii["Sm"]
    wall = float(rim.Value(1., .5).Y() > rim.Value(0., .5).Y())
    join = float(collar.Value(1., .5).Y() > collar.Value(0., .5).Y())
    check_splice((rim, 1.-wall), (collar, join))
    # The collar terminates on the shoulder nearest the back wall.
    shoulder = max(groups["Sm"], key=lambda s: s.Value(.5, .5).Y())
    end = float(shoulder.Value(1., .5).Y() > shoulder.Value(0., .5).Y())
    check_splice((collar, 1.-join), (shoulder, end))
    for v in np.linspace(0., 1., 33):
        assert support(rim, wall, v) == "B"
        a0, mid, a1 = [rim.Value(u, v) for u in (0., .5, 1.)]
        errors.append(abs(circle_radius(a0, mid, a1)-balls["BSm"]))
        for u in (0., .25, .5, .75, 1.):
            p, normal = contact(collar, u, v)
            lateral = (p.X()-.1*p.Y()-18.4)/np.sqrt(1.01)
            dx = lateral - (radius if notch else -radius)
            dz = p.Z()-14-radius
            radial = gp_Vec(dx/np.sqrt(1.01), -.1*dx/np.sqrt(1.01), dz)
            errors.append(abs(radial.Magnitude()-radius))
            sines.append(normal.Crossed(radial.Normalized()).Magnitude())
    print("Skew radius samples, maximum radius error, gap and tangent sine",
          len(errors), max(errors), max(gaps), max(sines))
    assert max(errors) < 1e-7 and max(gaps) < 1e-7 and max(sines) < 2e-6


def fold(name: str, faces: list[Surface]) -> None:
    """Compare trimmed strips per band with the rational design and crease laws."""
    patch = json.loads((FIXTURES / f"{name}.json").read_text())["nodes"][0]["feature"]["patch"]
    net = np.array(patch["net"], dtype=float)
    net[:, :, :3] *= net[:, :, 3:]
    along = BSpline(patch["v"]["knots"], net, patch["v"]["degree"], axis=1)
    groups: dict[float, list[Surface]] = {}
    for s in faces:
        if s.GetType() == GeomAbs_BSplineSurface and s.VDegree() == 2:
            groups.setdefault(round(s.Value(0.5, 0.5).Y(), 7), []).append(s)
    assert groups
    # The two extra smooth spans flank the creases and have no arcs of their own.
    arcs = {2: 1.3, 4: 2.1} if name == "smooth-fold" else {1: 1.3, 3: 2.1}
    strips = len(set(patch["u"]["knots"])) - 1 + len(arcs)
    gap = sine = radius = source = 0.
    for curves in groups.values():
        assert len(curves) == strips
        curves.sort(key=lambda s: s.Value(0.5, 0.5).Z())
        for u in np.linspace(0., 1., 17):
            # These fixtures use Greville ordinates in Y with equal V weights.
            t = curves[0].Value(u, 0.5).Y() / 25.
            profile = BSpline(patch["u"]["knots"], along(t), patch["u"]["degree"])
            for i, s in enumerate(curves):
                for v in (0.125, 0.375, 0.625, 0.875):
                    p, a, b = gp_Pnt(), gp_Vec(), gp_Vec()
                    aa, bb, ab = gp_Vec(), gp_Vec(), gp_Vec()
                    s.D2(u, v, p, a, b, aa, bb, ab)
                    if i in arcs:
                        r = b.Magnitude() ** 3 / b.Crossed(bb).Magnitude()
                        radius = max(radius, abs(r - arcs[i]))
                    else:
                        k = brentq(lambda x: profile(x)[2] / profile(x)[3] - p.Z(), 0., 1.)
                        source = max(source, abs(profile(k)[0] / profile(k)[3] - p.X()))
                if i:
                    p, x = contact(curves[i - 1], u, 1.)
                    q, y = contact(s, u, 0.)
                    gap = max(gap, p.Distance(q))
                    sine = max(sine, x.Crossed(y).Magnitude())
    print("Fold gap, tangent sine, radius error and source error", gap, sine, radius, source)
    assert gap < 1e-7 and max(sine, radius, source) < 2e-6


CASES = (
    "cubic-fork", "skew-notch", "skew-plinth", "twin-forks", "twin-valleys",
    "return-fold", "warped-fold", "multispan-fold", "smooth-fold",
    "linked-forks", "bowed-bridge", "fork-chain", "fork-ladder",
    "oblique-loop", "oblique-tree", "oblique-double-exit", *REGION_BRIDGES,
)


if __name__ == "__main__":
    if not __debug__:
        raise ValueError("Run with assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--batch-size", type=int, metavar="N",
                        help="check the boundary in groups of at most N faces instead of one solid operation")
    parser.add_argument("--resume-dir", type=Path, help="keep successful batches in a trusted local directory")
    parser.add_argument("directory", type=Path)
    parser.add_argument("cases", nargs="*")
    args = parser.parse_intermixed_args()
    if args.batch_size is not None and args.batch_size < 2:
        parser.error("--batch-size must be at least two")
    if args.resume_dir and not args.batch_size:
        parser.error("--resume-dir requires --batch-size")
    for case in args.cases or CASES:
        print(case, flush=True)
        surfaces = read(args.directory / f"{case}.step", args.batch_size or 0, args.resume_dir)
        if case in {"skew-notch", "skew-plinth"}:
            skew(case, surfaces)
        elif case.endswith("-fold"):
            fold(case, surfaces)
        else:
            bridge(case, surfaces)
