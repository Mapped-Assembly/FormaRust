"""Exercise private decision contracts without weights, credentials or network."""

from __future__ import annotations

import io
import json
import os
import unittest
from unittest.mock import Mock, patch

from embodied_p8 import Json
from team_llm import Fireworks, Recorded, Strategy


def view() -> Json:
    """Supply a pair of independent opportunities with local identifiers."""
    return {
        "credits": 3,
        "allowance": 2,
        "reversed": [],
        "visible": {},
        "offers": [
            {"actor": "a0", "load": "m0", "gain": 70, "gap": 10},
            {"actor": "a1", "load": "m1", "gain": 80, "gap": 5},
        ],
    }


def response(label: str) -> Json:
    """Make a model response for provider-independent protocol tests."""
    return {
        "provider": "fireworks",
        "model": "test",
        "label": label,
        "prompt_tokens": 2,
        "completion_tokens": 1,
    }


class StrategyTests(unittest.TestCase):
    """Check confidentiality, validation, call bounds and replay."""

    def test_independent_histories(self) -> None:
        """A placement and its reversal inform only the team that made it."""
        model = Mock(side_effect=[response("A"), response("B"), response("D")])
        left, right = Strategy(model, 2), Strategy(model, 2)
        self.assertEqual(left.choose(view())["decision"]["choices"], [0, 1])
        left.confirm()
        self.assertEqual(left.choose(view() | {"reversed": ["m1"]})["decision"]["choices"], [0])
        self.assertEqual(right.choose(view())["decision"]["choices"], [])
        first, second, third = [call.args[0] for call in model.call_args_list]
        self.assertEqual(first, third)
        self.assertIn("Successful moves: 1", second)
        self.assertIn("reversed", second)
        self.assertEqual((left.calls, right.calls), (2, 1))

    def test_budget(self) -> None:
        """Skip forced holds, and refuse additional calls after the team limit."""
        model = Mock(return_value=response("A"))
        team = Strategy(model, 1)
        for change in [{"credits": 0}, {"allowance": 0}, {"offers": []}]:
            self.assertNotIn("inference", team.choose(view() | change))
        team.choose(view())
        with self.assertRaisesRegex(ValueError, "budget"):
            team.choose(view())
        self.assertEqual(model.call_count, 1)

    def test_invalid_labels(self) -> None:
        """A model cannot send raw commands, inject fields or index an absent option."""
        for label in ["Z", "AB", "", False, "A + drive", "{}"]:
            with self.assertRaises(ValueError):
                Strategy(Mock(return_value=response(label)), 2).choose(view())

    def test_recorded(self) -> None:
        """Bind the recorded label to its options, private request and local scores."""
        reply = response("C") | {"provider": "gguf", "scores": {"A": 0, "B": 1, "C": 2, "D": 0}}
        old = Strategy(Mock(return_value=reply), 1).choose(view())
        self.assertEqual(old, Strategy(Recorded(old), 1).choose(view()))
        changed = Strategy(Recorded(old), 1).choose(view() | {"credits": 4})
        self.assertNotEqual(old["inference"]["prompt_sha256"], changed["inference"]["prompt_sha256"])
        old["inference"]["label"] = "D"
        with self.assertRaisesRegex(ValueError, "scores"):
            Strategy(Recorded(old), 1).choose(view())

    def test_fireworks(self) -> None:
        """Send one context, omit credentials from evidence and reject malformed replies."""
        wire = json.dumps(
            {
                "choices": [{"message": {"content": "A"}}],
                "usage": {"prompt_tokens": 2, "completion_tokens": 1},
            }
        ).encode()
        with (
            patch.dict(os.environ, {"FIREWORKS_API_KEY": "secret-test"}),
            patch("urllib.request.urlopen", side_effect=[io.BytesIO(wire), io.BytesIO(b"{}")]) as client,
        ):
            model = Fireworks("test")
            result = model("sample", "AB")
            self.assertEqual(result, response("A"))
            payload = json.loads(client.call_args.args[0].data)
            self.assertEqual([v["role"] for v in payload["messages"]], ["system", "user"])
            self.assertNotIn("secret-test", json.dumps([result, payload]))
            with self.assertRaises(ValueError):
                model("next", "AB")


if __name__ == "__main__":
    unittest.main()
