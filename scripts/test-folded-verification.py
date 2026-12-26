"""Regression tests for bounded OpenCascade boundary checks."""
from __future__ import annotations

from itertools import combinations
from pathlib import Path
import runpy
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch
import unittest

from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Builder
from OCP.BRepAlgoAPI import BRepAlgoAPI_Check
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
from OCP.TopAbs import TopAbs_FACE, TopAbs_SHELL
from OCP.TopoDS import TopoDS_Solid
from OCP.gp import gp_Pnt

checker = runpy.run_path(str(Path(__file__).with_name("check-folded-junctions.py")))
shapes = checker["shapes"]
batches = checker["batches"]
check_boundary = checker["check_boundary"]


def hollow_box(offset: float) -> TopoDS_Solid:
    """Move an inner shell through the stock wall without corrupting either shell."""
    outer = BRepPrimAPI_MakeBox(10., 10., 10.).Shape()
    inner = BRepPrimAPI_MakeBox(gp_Pnt(offset, 2., 2.), 4., 4., 4.).Shape()
    stock, = shapes(outer, TopAbs_SHELL)
    cavity, = shapes(inner, TopAbs_SHELL)
    result = TopoDS_Solid()
    builder = BRep_Builder()
    builder.MakeSolid(result)
    builder.Add(result, stock)
    builder.Add(result, cavity.Reversed())
    return result


class BoundaryVerification(unittest.TestCase):
    """Compare partitioned and original checks and exercise cross-block collisions."""

    def test_coverage(self) -> None:
        """Compare coverage to brute force, including touching and nested boxes."""
        boxes = []
        for start, end in [(0, 1), (1, 2), (3, 4), (10, 11), (0, 5), (0, 1), (2, 3)]:
            box = Bnd_Box()
            box.Update(start, 0., 0., end, 1., 1.)
            boxes.append(box)
        expected = {(i, j) for i, j in combinations(range(len(boxes)), 2)
                    if not boxes[i].IsOut(boxes[j])}
        for limit in range(2, 11):
            covered = set()
            total = 0
            for group, count in batches(boxes, limit):
                self.assertLessEqual(len(group), limit)
                covered.update(combinations(group, 2))
                total += count
            self.assertTrue(expected <= covered)
            self.assertEqual(total, len(expected))

    def test_resume(self) -> None:
        """A failed batch must run again, and changed inputs cannot reuse its prefix."""
        faces = list(shapes(hollow_box(2.), TopAbs_FACE))
        path_for = checker["checkpoint_path"]
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            step = root / "case.step"
            step.write_bytes(b"input")
            path = path_for(root, step, 4)
            actual = checker["check_group"]
            interrupted = Mock(side_effect=[None, RuntimeError("interrupted")])
            with patch.dict(check_boundary.__globals__, check_group=interrupted):
                with self.assertRaisesRegex(RuntimeError, "interrupted"):
                    check_boundary(faces, 4, path)
            retry = Mock(wraps=actual)
            with patch.dict(check_boundary.__globals__, check_group=retry):
                check_boundary(faces, 4, path)
            self.assertEqual(retry.call_args_list[0], interrupted.call_args_list[1])
            self.assertNotEqual(path, path_for(root, step, 5))
            step.write_bytes(b"changed")
            self.assertNotEqual(path, path_for(root, step, 4))
            path.write_text('[1,"wrong schedule"]')
            with self.assertRaisesRegex(ValueError, "schedule changed"):
                check_boundary(faces, 4, path)

    def test_cross_shell(self) -> None:
        """A valid cavity passes and a penetrating cavity fails across batches."""
        for offset, valid in ((2., True), (8., False)):
            solid = hollow_box(offset)
            self.assertTrue(BRepCheck_Analyzer(solid).IsValid())
            self.assertEqual(BRepAlgoAPI_Check(solid, True, True).IsValid(), valid)
            faces = list(shapes(solid, TopAbs_FACE))
            self.assertTrue(all(BRepAlgoAPI_Check(f, True, True).IsValid() for f in faces))
            if valid:
                check_boundary(faces, 4)
            else:
                with self.assertRaisesRegex(ValueError, "rejected faces"):
                    check_boundary(faces, 4)


if __name__ == "__main__":
    unittest.main()
