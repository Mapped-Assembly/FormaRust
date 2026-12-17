"""Derive both wheel identity and the runtime guard from the authoring extra."""
from pathlib import Path

SUPPORTED_OPENFORMA = Path(__file__).with_name("openforma.txt").read_text("ascii").strip().removeprefix("openforma==")
CLIENT_VERSION = "0.1.0+openforma." + SUPPORTED_OPENFORMA.replace("+", ".local.")
