"""Optional conversion of historical network studies outside the installed runtime."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
from typing import Any


from forma_client.eco import water_document


def import_water_study(path: Path) -> tuple[dict[str, Any], dict[str, Any]]:
    """Convert an existing project water study after its original boundary checks.

    Requires OpenForma for native fluidic validation, never its project calculator.
    Returns (canonical document, pinned scene) for Client.load_snapshot/evaluate_eco.
    File paths are resolved locally during authoring, never by the Rust service.
    """
    from forma_core.fluidics.benchmark import FluidicBenchmarkSpec, score_fluidic_system
    from forma_core.fluidics.models import FluidicSystem

    study = json.loads(path.read_text())
    if study['schema_id'] != 'openai-hackday.water-budget/1':
        raise ValueError('Unsupported source study')
    scene_bytes = (path.parent / study['scene_file']).read_bytes()
    if hashlib.sha256(scene_bytes).hexdigest() != study['scene_sha256']:
        raise ValueError('Scene changed: review geometry and scenario inputs before repinning')
    scene = json.loads(scene_bytes)
    metrics = scene['source_oi']['extensions']['openai_hackday']['systems']['water']['metrics']
    if (study['tank_capacity_l'] != metrics['usable_storage_l']
            or study['catchment_area_m2'] != metrics['catchment_plan_area_m2']):
        raise ValueError('Water study disagrees with scene design metrics')
    network_bytes = (path.parent / study['network_file']).read_bytes()
    network_data = json.loads(network_bytes)
    network = FluidicSystem.model_validate(network_data)
    spec = FluidicBenchmarkSpec.model_validate_json(
        (path.parent / study['network_requirements_file']).read_text())
    result = score_fluidic_system(network_data, spec)
    if not result.passed:
        raise ValueError('Native Forma network validation failed: ' + result.model_dump_json())
    channels = {c.id: c for c in network.channels}
    rates: dict[str, float] = {}
    for bed in study['beds']:
        channel = channels.get(bed['delivery_channel_id'])
        if channel is None or channel.target_id != bed['outlet_id']:
            raise ValueError('Missing or mismatched bed delivery channel')
        rates[channel.id] = channel.target_flow_rate_ul_min / 1e6
    sources = [*study['formula_sources'], 'scene-sha256:' + study['scene_sha256'],
               'network-sha256:' + hashlib.sha256(network_bytes).hexdigest()]
    return water_document(study, scene, rates, sources=sources), scene
