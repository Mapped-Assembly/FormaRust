"""Negative controls for the shared sandbox host. No provider or native engine needed."""

import io
import json
import unittest
from unittest.mock import patch

from physical_sandboxes import LIMIT, ModelPolicy, check_motion, public_order, verify


class EvidenceTests(unittest.TestCase):
    """Exercise receipt rejection independently of the planner."""

    def setUp(self) -> None:
        """One quiet 25 g unit on a floor."""
        self.parts = {"u": {"geom": "g"}}
        self.stacks = {(0, 0): ["u"]}
        self.obs = {
            "objects": {
                "u": {"body_origin_scene_m": [0, 0.015, 0], "linear_speed_m_s": 0, "angular_speed_rad_s": 0}
            },
            "gripper_contact_force_n": {"u": [0, 0]},
            "contact_pairs": [["floor", "g"]],
            "contact_pair_force_n": [0.24525],
        }

    def test_support_and_conservation(self) -> None:
        """Reject missing, duplicated, held, displaced and underloaded stock."""
        verify(self.obs, self.parts, self.stacks)
        for invalid in [{}, {(0, 0): ["u", "u"]}, {(0, 0.01): ["u"]}]:
            with self.assertRaises(ValueError):
                verify(self.obs, self.parts, invalid)
        for change in [
            {"contact_pair_force_n": [0]},
            {"contact_pair_force_n": [0.1]},
            {"gripper_contact_force_n": {"u": [0.2, 0]}},
        ]:
            with self.assertRaises(ValueError):
                verify(self.obs | change, self.parts, self.stacks)

    def test_static_goal_is_not_a_transfer(self) -> None:
        """A plausible final state cannot substitute for a retained lift."""
        samples = [self.obs | {"time_s": i * 0.02} for i in range(60)]
        with self.assertRaises(ValueError):
            check_motion(samples, "u", self.parts, self.stacks)


class PolicyTests(unittest.TestCase):
    """Test the external model protocol without sending a network request."""

    def test_model_boundary(self) -> None:
        """The model sees opaque handles and cannot select unavailable tools or exceed budget."""
        op = {"id": "project-specific-name", "machine": "m", "inputs": {"a": 1}, "outputs": {"b": 1}}
        order = public_order({"machines": ["m"], "stock": {"a": 1}, "goal": {"b": 1}, "operations": [op]}, 0)
        policy = ModelPolicy("mock", "testing")

        def response() -> io.BytesIO:
            """Return the first capability index."""
            return io.BytesIO(json.dumps({"choices": [{"message": {"content": "0"}}]}).encode())

        with patch("urllib.request.urlopen", side_effect=[response(), response()]) as call:
            self.assertEqual(policy(order)["expected"], order["goal"])
            self.assertNotIn(b"project-specific-name", call.call_args.args[0].data)
            with self.assertRaises(RuntimeError):
                policy(order | {"machines": []})
            policy.calls = LIMIT
            self.assertEqual(policy(order)["status"], "action_limit")
            self.assertEqual(call.call_count, 2)


if __name__ == "__main__":
    unittest.main()
