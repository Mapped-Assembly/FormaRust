"""Bounded clearance planning for fixed-heading planar carriers, in millimeters."""

from __future__ import annotations

import heapq
import itertools
import math
import xml.etree.ElementTree as ET

from embodied_p8 import Json

Point = tuple[float, float]
Box = tuple[float, float, float, float]


class NoRoute(ValueError):
    """A valid search space is obstructed and may become reachable after a move."""


def clear(a: Point, b: Point, obstacles: list[Box]) -> bool:
    """Conservatively test the entire swept axis-aligned rectangle, including endpoints."""
    return all(
        max(a[0], b[0]) <= left
        or min(a[0], b[0]) >= right
        or max(a[1], b[1]) <= bottom
        or min(a[1], b[1]) >= top
        for left, bottom, right, top in obstacles
    )


def route(start: Point, goal: Point, bounds: Box, obstacles: list[Box]) -> list[Point]:
    """Find a shortest rectilinear path, breaking ties by fewest turns."""
    if len(obstacles) > 24:
        raise ValueError("Planar obstacle budget exceeded")
    if any(not all(map(math.isfinite, row)) for row in [start, goal, bounds, *obstacles]):
        raise ValueError("Nonfinite planar input")
    if any(l >= r or b >= t for l, b, r, t in [bounds, *obstacles]):
        raise ValueError("Invalid planar rectangle")
    xs = sorted({start[0], goal[0], *(x for box in obstacles for x in box[::2])})
    ys = sorted({start[1], goal[1], *(y for box in obstacles for y in box[1::2])})
    nodes = {
        (x, y)
        for x, y in itertools.product(xs, ys)
        if bounds[0] <= x <= bounds[2] and bounds[1] <= y <= bounds[3] and clear((x, y), (x, y), obstacles)
    }
    if start not in nodes or goal not in nodes:
        raise ValueError("Blocked planar endpoint")
    queue = [(0.0, 0, start, -1, [start])]
    visited = set()
    while queue:
        distance, legs, p, heading, path = heapq.heappop(queue)
        if (p, heading) in visited:
            continue
        visited.add((p, heading))
        if p == goal:
            return path
        for axis, values in enumerate((xs, ys)):
            i = values.index(p[axis])
            for j in (i - 1, i + 1):
                if not 0 <= j < len(values):
                    continue
                q = (values[j], p[1]) if axis == 0 else (p[0], values[j])
                if q not in nodes or not clear(p, q, obstacles):
                    continue
                turn = axis != heading
                prefix = path if turn else path[:-1]
                heapq.heappush(
                    queue, (distance + abs(values[j] - values[i]), legs + turn, q, axis, prefix + [q])
                )
    raise NoRoute("No collision-free planar route")


def vector(element: ET.Element, name: str) -> list[float]:
    """Convert a model vector to millimeters."""
    return [round(float(v) * 1000, 8) for v in element.attrib[name].split()]


def compile_routes(xml: ET.ElementTree, spec: Json) -> None:
    """Resolve declared static world boxes and compile reversible carrier moves."""
    fixed = {g.attrib["name"]: g for g in xml.findall("worldbody/geom")}
    bases = {b.attrib["name"]: b for b in xml.findall("worldbody/body")}
    if "traffic" in spec:
        gate = spec["traffic"]
        base = bases[gate["body"]]
        gate["origin_mm"] = vector(base, "pos")[:2]
        (geom,) = base.findall("geom")
        if "driver" in gate:
            # A free load has no actuator. Only the opposing carrier accepts targets.
            if base.find("freejoint") is None or geom.get("type") != "box":
                raise ValueError("Expected a passive box")
            gate["half_mm"] = vector(geom, "size")[:2]
            gate["driver_origin_mm"] = vector(bases[gate["driver"]], "pos")[:2]
        else:
            (joint,) = base.findall("joint")
            if (
                geom.get("type", "box") != "box"
                or vector(geom, "pos") != [0, 0, 0]
                or joint.get("type") != "slide"
                or joint.get("name") != gate["axis"]
                or joint.get("axis") != "1 0 0"
            ):
                raise ValueError("Expected centered X-slide barrier")
            gate["half_mm"] = vector(geom, "size")[:2]
    for op in spec["capabilities"]:
        travel = op.get("carrier", {})
        if "axes" not in travel:
            continue
        base = bases[travel["body"]]
        x, y, _ = vector(base, "pos")
        start = (x, y)
        goal_x, goal_y = travel["goal_mm"]
        goal = (goal_x, goal_y)
        # Restrict the search to reachable joint positions before choosing a detour.
        bounds = list(travel["bounds_mm"])
        for i, (axis, expected) in enumerate(zip(travel["axes"], ((1, 0, 0), (0, 1, 0)), strict=True)):
            joint = base.find(f"joint[@name='{axis}']")
            if (
                joint is None
                or joint.get("type") != "slide"
                or tuple(map(float, joint.attrib["axis"].split())) != expected
            ):
                raise ValueError("Carrier requires aligned XY slide axes")
            lo = spec.get("minimum", {}).get(axis, 0)
            hi = spec["axes"][axis][0]
            bounds[i] = max(bounds[i], start[i] + lo)
            bounds[i + 2] = min(bounds[i + 2], start[i] + hi)
        half_x, half_y = travel["half_mm"]
        pad = travel["clearance_mm"]
        if not all(math.isfinite(v) and v > 0 for v in [half_x, half_y, pad]):
            raise ValueError("Invalid planar footprint")
        boxes = []
        for name in travel["obstacles"]:
            geom = fixed[name]
            if geom.get("type", "box") != "box" or set(geom.attrib) & {
                "euler",
                "quat",
                "axisangle",
                "xyaxes",
                "zaxis",
            }:
                raise ValueError("Expected axis-aligned world box")
            a, b, _ = vector(geom, "pos")
            u, v, _ = vector(geom, "size")
            boxes.append((a - u - half_x, b - v - half_y, a + u + half_x, b + v + half_y))
        inflated = [(a - pad, b - pad, c + pad, d + pad) for a, b, c, d in boxes]
        travel["reachable"] = tuple(bounds)
        path = route(start, goal, tuple(bounds), inflated)
        if len(path) < 2:
            raise ValueError("Carrier requires nonzero travel")
        travel["path"] = path
        travel["blocked"] = boxes
        for label, points in [("approach", path), ("depart", path[::-1])]:
            steps = []
            for i, (p, q) in enumerate(itertools.pairwise(points)):
                axis = 0 if p[0] != q[0] else 1
                mode = label if i == len(points) - 2 else f"{label}{i}"
                steps.append((mode, travel["axes"][axis], q[axis] - start[axis]))
                op.setdefault(mode, []).extend(
                    [
                        [f"body:{travel['body']}:{dim}_mm", value - 1, value + 1]
                        for dim, value in zip("xy", q, strict=True)
                    ]
                )
            travel[label] = steps


def check_clearance(travel: Json, samples: list[Json], previous: Json) -> None:
    """Reject any measured sweep across a barrier, including the first sample interval."""

    def position(obs: Json) -> Point:
        """Convert the measured scene origin into model XY millimeters."""
        x, _, z = obs["objects"][travel["body"]]["body_origin_scene_m"]
        return x * 1000, -z * 1000

    p = position(previous)
    for sample in samples:
        q = position(sample)
        if (
            not all(map(math.isfinite, (*p, *q)))
            or not clear(p, q, travel["blocked"])
            or any(set(pair).intersection(travel["obstacles"]) for pair in sample["contact_pairs"])
        ):
            raise ValueError("Measured obstacle clearance lost")
        p = q
