"""Authoring adapters for existing evidence; all environmental stepping lives in Rust."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
from typing import Any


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


def water_document(
    study: dict[str, Any], scene: dict[str, Any], rates_l_min: dict[str, float],
    *, sources: list[str],
) -> dict[str, Any]:
    """Map reviewed inputs to the canonical schema without calculating trajectories.

    Call import_water_study for file/hash/native-network validation. This lower-level
    authoring function accepts explicitly supplied nominal rates; Rust validates
    physical inputs, scene references, revision and growing-area geometry.
    """
    keys = ('tank_instance_id', 'catchment_instance_id', 'tank_capacity_l',
            'catchment_area_m2', 'runoff_coefficient', 'irrigation_efficiency',
            'storage_loss_fraction_per_day', 'scenarios')
    parameters = {key: study[key] for key in keys}
    parameters['beds'] = [{**bed, 'delivery_l_min': rates_l_min[bed['delivery_channel_id']]}
                          for bed in study['beds']]
    ids = [study['tank_instance_id'], study['catchment_instance_id']]
    for bed in study['beds']:
        ids.extend((bed['instance_id'], bed['medium_instance_id']))
    return {'schema_id': 'forma.eco/1', 'id': scene['id'] + '-water-budget',
            'provenance': {'evidence_status': study['evidence_status'],
                           'sources': sources, 'assumptions': study['assumptions']},
            'scene': {'id': scene['id'], 'revision': scene['revision'],
                      'entity_ids': list(dict.fromkeys(ids))},
            'model': {'kind': 'water_budget', 'parameters': parameters}}


def import_tracer(config: dict[str, Any], *, source: str) -> dict[str, Any]:
    """Map the saved EcoIR prototype without executing its Python solver.

    Water volumes and region-kind annotations are retained as provenance because
    the original solver did not use them to determine transfers.
    """
    if config['schema'] != 'ecoir/0.1-prototype':
        raise ValueError('Unsupported tracer prototype')
    return {'schema_id': 'forma.eco/1', 'id': config['id'], 'scene': None,
            'provenance': {'evidence_status': 'synthetic-prototype', 'sources': [source],
                           'assumptions': [*config['assumptions'],
                                           'Original region metadata: ' + json.dumps(config['regions'], sort_keys=True)]},
            'model': {'kind': 'conservative_tracer', 'parameters': {
                'substance_id': config['substance']['id'],
                'mass_unit': config['substance']['mass_unit'],
                'step_days': config['time']['step_days'],
                'duration_days': config['time']['duration_days'],
                'regions': [{'id': r['id'], 'initial_mass_kg': r['initial_mass_kg']}
                            for r in config['regions']],
                'exchanges': [{**e, 'enabled_in': e.get('enabled_in')} for e in config['exchanges']],
                'scenarios': config['scenarios']}}}
