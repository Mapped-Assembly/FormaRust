"""Compare the Rust planner with a pinned OpenForma checkout on PYTHONPATH."""
from __future__ import annotations

import itertools
import json
import subprocess
from pathlib import Path
from typing import Any

from forma_core.domains.planning import CompleteProductScope, select_domains
from forma_core.domains.registry import DEFAULT_REGISTRY, parse_domain, validate_domain
from forma_core.domains.selection import SelectionProject, SelectionDecision, prepare_selection, apply_selection


def rust(request: dict[str, Any]) -> dict[str, Any]:
    """Call the same public planner used by the guided service."""
    binary = Path(__file__).resolve().parents[1] / "target/debug/forma-service"
    return json.loads(subprocess.check_output([binary, "guided", "plan"], input=json.dumps(request).encode()))


def verify() -> None:
    """Cover every flag combination, all registered domains, missing inputs and complete inputs."""
    catalog = DEFAULT_REGISTRY.catalog()
    flags = [key for key in CompleteProductScope.model_fields if key != "domains"]
    cases = [dict(zip(flags, bits)) for bits in itertools.product((False, True), repeat=len(flags))]
    cases.extend({**cases[0], "domains": [d]} for d in catalog)
    cases.append({**cases[63], "domains": list(catalog)})
    count = 0
    for complete in (False, True):
        contexts = {}
        if complete:
            for domain, provider in catalog.items():
                contexts[domain] = {field["name"]: "test" if field["name"] in ("scope", "biological_question")
                                    else ["test"] for field in provider["required_context"]}
        project = SelectionProject(product_id="parity", brief="Design review", contexts=contexts)
        expected = prepare_selection(project)
        actual = rust({"project": project.model_dump()})
        for key in ("project", "domains", "request_sha256", "registry_sha256"):
            assert actual[key] == expected[key], key
        for fields in cases:
            scope = CompleteProductScope.model_validate(fields)
            tasks = select_domains("parity", project.brief, scope=scope).tasks
            decision = SelectionDecision(scope=scope, request_sha256=expected["request_sha256"],
                                         registry_sha256=expected["registry_sha256"],
                                         reasons={t.domain: t.reason for t in tasks})
            reference = apply_selection(project, decision).model_dump(mode="json")
            candidate = rust({"project": project.model_dump(), "decision": decision.model_dump()})
            assert candidate == reference, (scope, candidate, reference)
            count += 1
    evidence = Path(__file__).resolve().parents[1] / "evidence"
    for run, parts in (
        ("guided-assembly/restored.json", 3),
        ("guided-decomposition/restored.json", 3),
        ("guided-refinement/restored.json", 2),
        ("guided-refinement/fresh.json", 2),
        ("guided-cad/source.json", 3),
        ("guided-frame/source.json", 3),
        ("guided-constraints/source.json", 4),
    ):
        artifact = json.loads((evidence / run).read_bytes())["result"]["artifact"]
        assert not validate_domain(artifact)
        mechanical = parse_domain(artifact)
        assert len(mechanical.components) == parts
        assert len(mechanical.mechanical.spatial_relationships) == parts - 1
        print(f"{run} passed MechanicalIR validation with {parts} components and {parts - 1} mount(s)")
    print(f"{count} matched plans, {len(catalog)} domains, digest {expected['registry_sha256']}")


if __name__ == "__main__":
    verify()
