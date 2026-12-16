"""Run from a clean venv with only the workspace's installed HTTP client."""
from __future__ import annotations

import json
import os
import subprocess
from contextlib import contextmanager
from importlib.metadata import version
from pathlib import Path
from queue import Queue
from threading import Thread
from typing import Any, Iterator

from forma_client import Client, ServiceError


@contextmanager
def service() -> Iterator[Client]:
    """Own a real ephemeral loopback service with the same durable store on restart."""
    binary = Path("bin/forma-service.exe" if os.name == "nt" else "bin/forma-service")
    with subprocess.Popen([str(binary.resolve()), "serve", "--data-dir", "store"],
                          stdout=subprocess.PIPE, text=True) as process:
        try:
            lines: Queue[str] = Queue()
            assert process.stdout is not None
            Thread(target=lambda: lines.put(process.stdout.readline()), daemon=True).start()
            yield Client(json.loads(lines.get(timeout=20))["endpoint"])
        finally:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()


def replay(data: dict[str, Any]) -> dict[str, Any]:
    """Submit requests over HTTP, then reopen after actually restarting the service."""
    scene_id = data["commands"][0]["scene_id"]
    steps = []
    with service() as client:
        opening = client.load_oi(scene_id, data["scene"])
        for command in data["commands"]:
            try:
                result = {"receipt": client.submit(command)["receipt"]}
            except ServiceError as error:
                if error.status != 409:
                    raise
                result = {"error": error.code}
            steps.append({**result, "state": client.snapshot(scene_id)})
        client.save(scene_id, steps[-1]["state"]["revision"])
    with service() as client:
        reopened = client.open_saved(scene_id)
    return {"opening": opening, "steps": steps, "reopened": reopened}


def pure_operations(data: dict[str, Any]) -> dict[str, Any]:
    """Check the installed CLI proposal and compare EcoIR via CLI and HTTP without edits."""
    binary = Path("bin/forma-service.exe" if os.name == "nt" else "bin/forma-service").resolve()

    def cli(operation: str, payload: dict[str, Any]) -> dict[str, Any]:
        """Invoke a public Rust command using only the pinned input."""
        return json.loads(subprocess.check_output([binary, operation], input=json.dumps(payload).encode(),
                                                  timeout=15))

    scene = data["eco_scene"]
    with service() as client:
        before = client.load_snapshot(scene)
        for model in data["models"]:
            request = {"document": model, "scene": scene if model["scene"] else None}
            if client.evaluate_eco(model) != cli("eco-evaluate", request):
                raise ValueError(f"EcoIR CLI/HTTP divergence: {model.get('id')}")
            if client.snapshot(scene["id"]) != before:
                raise ValueError("EcoIR modified the scene")
    return {"plan": cli("plan-production", data["order"]), "eco_models": len(data["models"])}


if __name__ == "__main__":
    inputs = json.loads(Path("input.json").read_bytes())
    print(json.dumps({"trace": replay(inputs), **pure_operations(inputs),
                      "client": version("forma-rust-client")}))
