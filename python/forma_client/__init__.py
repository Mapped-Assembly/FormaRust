"""Typed standard-library client for FormaRust protocol v1; Rust owns all edit logic."""
from __future__ import annotations

import json
from threading import RLock
from typing import Any
from urllib.error import HTTPError, URLError
from urllib.parse import quote, urlsplit
from urllib.request import Request, build_opener, ProxyHandler
from uuid import uuid4


class ServiceError(RuntimeError):
    """A structured service rejection or transport failure."""

    def __init__(
        self, code: str, message: str, *, status: int | None = None,
        path: str = "", scene_revision: int | None = None, details: dict[str, Any] | None = None,
    ) -> None:
        """Retain machine-readable error context for conflict handling."""
        super().__init__(f"{code}: {message}")
        self.code = code
        self.status = status
        self.path = path
        self.scene_revision = scene_revision
        self.details = details


class Client:
    """Submit requests to the shared Rust authority without local scene mutation."""

    def __init__(self, endpoint: str, *, timeout: float = 10.0, expected_workspace_id: str | None = None) -> None:
        """Connect to an explicit loopback HTTP endpoint reported by the service."""
        parsed = urlsplit(endpoint)
        if (
            parsed.scheme != "http"
            or parsed.hostname not in {"127.0.0.1", "localhost"}
            or parsed.port is None
            or parsed.username is not None
            or parsed.password is not None
            or parsed.path not in {"", "/"}
            or parsed.query or parsed.fragment
        ):
            raise ValueError("Use the reported loopback HTTP endpoint with an explicit port")
        if timeout <= 0:
            raise ValueError("timeout must be positive")
        self.endpoint = endpoint.rstrip("/")
        self.timeout = timeout
        self._identity: dict[str, str] | None = None
        self._identity_lock = RLock()
        self._expected_workspace_id = expected_workspace_id
        # Loopback traffic must not be redirected through environment proxy settings.
        self._opener = build_opener(ProxyHandler({}))

    def _request(
        self, method: str, path: str, payload: dict[str, Any] | None = None,
    ) -> dict[str, Any]:
        """Exchange JSON, preserving structured server errors and transport failures."""
        with self._identity_lock:
            if self._identity is None and path != "/health":
                self.health()
        identity_headers = {} if self._identity is None else {
            "X-Forma-Workspace": self._identity["workspace_id"],
            "X-Forma-Session": self._identity["session_id"],
        }
        data = None if payload is None else json.dumps(payload, allow_nan=False).encode()
        request = Request(
            self.endpoint + path, data=data, method=method,
            headers={"Accept": "application/json", **identity_headers, **({"Content-Type": "application/json"} if data is not None else {})},
        )
        try:
            with self._opener.open(request, timeout=self.timeout) as response:
                value = json.load(response)
        except HTTPError as error:
            try:
                body = json.load(error)
                details = body["error"]
                code = details["code"]
                message = details["message"]
            except (ValueError, KeyError, TypeError):
                raise ServiceError("HTTP", f"Service returned HTTP {error.code}", status=error.code) from error
            finally:
                error.close()
            raise ServiceError(
                code, message, status=error.code, path=details.get("path", ""),
                scene_revision=body.get("scene_revision"), details=details.get("details"),
            ) from error
        except (URLError, OSError, TimeoutError) as error:
            raise ServiceError(
                "UNAVAILABLE",
                f"Cannot reach {self.endpoint}; check that forma-service is running. "
                "A timed-out write may have committed; retry with the same command ID and payload.",
                path=path, details={"reason": "SERVICE_DISCONNECTED", "method": method},
            ) from error
        except ValueError as error:
            raise ServiceError("PROTOCOL", "Service returned invalid JSON") from error
        if not isinstance(value, dict):
            raise ServiceError("PROTOCOL", "Expected a JSON object response")
        if path == "/health":
            with self._identity_lock:
                identity = value.get("identity", {})
                if identity.get("version") != "1" or any(not isinstance(identity.get(k), str) or not identity[k] for k in ("workspace_id", "session_id")):
                    raise ServiceError("PROTOCOL", "Service does not support identity preconditions")
                if (self._expected_workspace_id is not None and identity["workspace_id"] != self._expected_workspace_id) or (self._identity is not None and identity != self._identity):
                    raise ServiceError("IDENTITY_MISMATCH", "Create a new client explicitly and review the scene")
                self._identity = identity
        return value

    def health(self) -> dict[str, Any]:
        """Read readiness and supported protocol/schema versions."""
        return self._request("GET", "/health")

    def evaluate_eco(self, document: dict[str, Any]) -> dict[str, Any]:
        """Evaluate an EcoIR document in Rust against its exact loaded scene revision.

        The client owns no solver or environmental state. Results are derived batch
        evidence, not a running equipment simulation or a scene mutation.
        """
        return self._request("POST", "/v1/eco/evaluate", document)

    def capabilities(self, scene_id: str | None = None) -> dict[str, Any]:
        """Read global limits or capabilities of an existing scene."""
        path = "/v1/capabilities" if scene_id is None else self._scene_path(scene_id) + "/capabilities"
        return self._request("GET", path)

    @staticmethod
    def _scene_path(scene_id: str) -> str:
        """Encode a scene ID as one URL segment."""
        return "/v1/scenes/" + quote(scene_id, safe="")

    def load_oi(self, scene_id: str, document: dict[str, Any]) -> dict[str, Any]:
        """Create a new scene from an OI document; existing IDs are never replaced."""
        return self._request("POST", "/v1/scenes", {"format": "oi", "scene_id": scene_id, "document": document})["scene"]

    def load_snapshot(self, document: dict[str, Any]) -> dict[str, Any]:
        """Load a snapshot with fresh history; an existing durable scene must match exactly."""
        return self._request("POST", "/v1/scenes", {"format": "native", "document": document})["scene"]

    def submit_job(self, request: dict[str, Any]) -> dict[str, Any]:
        """Submit/retry an identical job payload; no generation or scene commit is implied."""
        return self._request("POST", "/v1/jobs", request)["job"]

    def job(self, job_id: str) -> dict[str, Any]:
        """Read authoring status and its separate scene-application outcome."""
        return self._request("GET", "/v1/jobs/" + quote(job_id, safe=""))["job"]

    def job_artifact_status(self, job_id: str) -> dict[str, Any]:
        """Verify the exact authored result without changing its recovered job state."""
        return self._request("GET", "/v1/jobs/" + quote(job_id, safe="") + "/artifact-status")

    def scene_artifact_status(self, scene_id: str) -> dict[str, Any]:
        """Check registered filesystem pins against the current workspace and revision."""
        return self._request("GET", self._scene_path(scene_id) + "/artifact-status")

    def cancel_job(self, job_id: str) -> dict[str, Any]:
        """Cancel queued/running work; a completed job cannot be retroactively cancelled."""
        return self._request("POST", "/v1/jobs/" + quote(job_id, safe="") + "/cancel", {})["job"]

    def publish(self, scene_id: str, request: dict[str, Any]) -> dict[str, Any]:
        """Apply or retry a verified asset publication with an explicit command ID and revision."""
        return self._request("POST", self._scene_path(scene_id) + "/publications", request)

    def check_publication(self, scene_id: str, request: dict[str, Any]) -> dict[str, Any]:
        """Validate artifacts, scope, revision and dependencies without changing state."""
        return self._request("POST", self._scene_path(scene_id) + "/publication-check", request)

    def save(self, scene_id: str, expected_revision: int) -> dict[str, Any]:
        """Atomically persist the exact acknowledged revision; never save a stale view."""
        return self._request("POST", self._scene_path(scene_id) + "/save", {"expected_scene_revision": expected_revision})

    def open_saved(self, scene_id: str) -> dict[str, Any]:
        """Reopen durable state as a new session; undo and command receipts start empty."""
        return self._request("POST", "/v1/saved-scenes/" + quote(scene_id, safe="") + "/open", {})["scene"]

    def snapshot(self, scene_id: str) -> dict[str, Any]:
        """Poll the authoritative current scene."""
        return self._request("GET", self._scene_path(scene_id))["scene"]

    def submit(self, command: dict[str, Any]) -> dict[str, Any]:
        """Submit/retry an exact command; retains the caller's ID and revision."""
        return self._request("POST", self._scene_path(command["scene_id"]) + "/commands", command)

    def command(
        self, scene_id: str, expected_revision: int, action: dict[str, Any],
        *, command_id: str,
    ) -> dict[str, Any]:
        """Submit an operation with an explicit retry ID; never guess current revision."""
        return self.submit({
            "schema_version": "0.1.0", "command_id": command_id,
            "scene_id": scene_id, "expected_scene_revision": expected_revision,
            "action": action,
        })

    def move(
        self, scene_id: str, instance_id: str, expected_revision: int,
        translation_m: tuple[float, float, float],
        rotation_xyz_deg: tuple[float, float, float], *, command_id: str,
    ) -> dict[str, Any]:
        """Set an instance pose through Rust; both translation and rotation are explicit."""
        return self.command(scene_id, expected_revision, {
            "operation": "set_instance_transform", "instance_id": instance_id,
            "transform": {"translation_m": translation_m, "rotation_xyz_deg": rotation_xyz_deg},
        }, command_id=command_id)

    def undo(self, scene_id: str, expected_revision: int, *, command_id: str) -> dict[str, Any]:
        """Undo through the same revision-checked command endpoint."""
        return self.command(scene_id, expected_revision, {"operation": "undo"}, command_id=command_id)

    def redo(self, scene_id: str, expected_revision: int, *, command_id: str) -> dict[str, Any]:
        """Redo through the same revision-checked command endpoint."""
        return self.command(scene_id, expected_revision, {"operation": "redo"}, command_id=command_id)


def new_command_id() -> str:
    """Allocate an ID once; retain it with the payload when retrying a request."""
    return str(uuid4())
