"""Authoring adapters for existing evidence; all environmental stepping lives in Rust."""
from __future__ import annotations

import json
from typing import Any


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
