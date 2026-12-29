"""EcoIR native CLI and actual HTTP/client regression boundaries."""
from __future__ import annotations

import copy
import json
import subprocess
import unittest
from pathlib import Path
from typing import Any

from forma_client import ServiceError
from forma_client.eco import import_tracer, water_document
from test_http import HTTPTests as _HTTPHarness, BINARY

_start_service = _HTTPHarness.setUpClass.__func__
_stop_service = _HTTPHarness.tearDownClass.__func__
del _HTTPHarness

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / 'fixtures/eco'


def read(name: str) -> dict[str, Any]:
    """Read one immutable fixture."""
    return json.loads((FIXTURES / name).read_text())


class EcoTests(unittest.TestCase):
    """Use one live Rust service for the API and the CLI for an independent transport."""

    @classmethod
    def setUpClass(cls) -> None:
        """Reuse the existing real-process service harness."""
        _start_service(cls)
        cls.a.load_snapshot(read('scene.json'))

    @classmethod
    def tearDownClass(cls) -> None:
        """Stop the owned service process."""
        _stop_service(cls)

    def test_cli_http_identical_for_all_models_without_scene_mutation(self) -> None:
        """Both transports call the same Rust core and leave the scene untouched."""
        for name in ('water.json', 'tracer.json', 'retention.json'):
            document = read(name)
            scene = read('scene.json') if document['scene'] else None
            before = self.a.snapshot(scene['id']) if scene else None
            cli = subprocess.run([str(BINARY), 'eco-evaluate'],
                                 input=json.dumps({'document': document, 'scene': scene}),
                                 text=True, capture_output=True, check=True)
            result = self.a.evaluate_eco(document)
            self.assertEqual(result, json.loads(cli.stdout))
            self.assertEqual(result, self.b.evaluate_eco(document))
            if scene:
                self.assertEqual(self.a.snapshot(scene['id']), before)
        capabilities = self.a.capabilities()['eco']
        self.assertEqual(capabilities['schema_id'], 'forma.eco/1')
        self.assertEqual(capabilities['models'], ['water_budget', 'conservative_tracer', 'moisture_retention'])

    def test_retention_verifier_recomputes_both_arms_from_trusted_inputs(self) -> None:
        """Reject fabricated success, a missing row, a changed measurement and a substituted input."""
        doc = read('retention.json')
        request = {'document': doc, 'scene': read('scene.json')}
        result = self.a.evaluate_eco(doc)

        def verify(claim: dict[str, Any]) -> subprocess.CompletedProcess[str]:
            """Use the CLI verifier with an independently supplied request."""
            return subprocess.run([str(BINARY), 'eco-verify'], capture_output=True, text=True,
                                  input=json.dumps({'request': request, 'result': claim}), timeout=30)

        good = verify(result)
        self.assertEqual(good.returncode, 0, good.stderr)
        self.assertEqual(json.loads(good.stdout), {'verified': True, 'study_id': doc['id']})
        for change in ('status', 'missing', 'measurement', 'input'):
            altered = copy.deepcopy(result)
            rows = altered['scenarios'][0]['daily']
            if change == 'status':
                self.assertEqual(altered['scenarios'][-1]['summary']['status'], 'failed')
                altered['scenarios'][-1]['summary']['status'] = 'passed'
            elif change == 'missing':
                rows.pop(3)
            elif change == 'measurement':
                rows[2]['covered']['drainage_l'] += 1
            else:
                altered['input']['model']['parameters']['required_gain_l'] = 0
            rejection = verify(altered)
            self.assertNotEqual(rejection.returncode, 0)
            self.assertIn('ECO_MISMATCH', rejection.stderr)

    def test_invalid_document_returns_structured_error(self) -> None:
        """A schema or reference failure never yields partial results."""
        document = read('tracer.json')
        document['model']['parameters']['exchanges'][0]['to'] = 'missing'
        with self.assertRaises(ServiceError) as caught:
            self.a.evaluate_eco(document)
        self.assertEqual(caught.exception.status, 422)
        self.assertEqual(caught.exception.code, 'ECO_INVALID')

    def test_stale_scene_rejected(self) -> None:
        """An edited scene requires explicit review of environmental inputs."""
        scene = read('scene.json')
        scene['id'] = 'eco-edit-test'
        self.a.load_snapshot(scene)
        document = read('water.json')
        document['scene']['id'] = scene['id']
        target = scene['instances'][0]
        self.a.move(scene['id'], target['id'], scene['revision'], (1, 0, 1), (0, 0, 0),
                    command_id='eco-scene-edit')
        with self.assertRaises(ServiceError) as caught:
            self.a.evaluate_eco(document)
        self.assertEqual(caught.exception.code, 'REVISION_CONFLICT')
        self.assertEqual(caught.exception.status, 409)

    def test_authoring_adapter_has_no_trajectory_calculation(self) -> None:
        """Mapping reviewed source fields reproduces the canonical water input."""
        canonical = read('water.json')
        source = copy.deepcopy(canonical['model']['parameters'])
        source.update(canonical['provenance'])
        rates = {b['delivery_channel_id']: b.pop('delivery_l_min') for b in source['beds']}
        converted = water_document(source, read('scene.json'), rates,
                                   sources=canonical['provenance']['sources'])
        self.assertEqual(converted, canonical)
        self.assertEqual(self.a.evaluate_eco(converted), self.a.evaluate_eco(canonical))

    def test_minimal_imported_tracer_uses_generic_rust_solver(self) -> None:
        """Unseen names and topology require no source-site logic."""
        config = {'schema': 'ecoir/0.1-prototype', 'id': 'other-study',
                  'time': {'step_days': 1, 'duration_days': 1},
                  'substance': {'id': 'salt', 'mass_unit': 'kg'},
                  'regions': [{'id': 'a', 'initial_mass_kg': 8},
                              {'id': 'b', 'initial_mass_kg': 0}],
                  'exchanges': [{'id': 'x', 'from': 'a', 'to': 'b', 'fraction_per_day': 0.25}],
                  'scenarios': ['new'], 'assumptions': ['Synthetic']}
        result = self.a.evaluate_eco(import_tracer(config, source='unit-test'))
        self.assertEqual(result['scenarios'][0]['daily'][1]['mass_kg'], {'a': 6, 'b': 2})
