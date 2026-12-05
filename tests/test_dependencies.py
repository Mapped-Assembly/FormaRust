"""Semantic dependency reconciliation through verified manifests and real HTTP publication."""
from __future__ import annotations
import copy
import hashlib
import json
import unittest
from typing import Any, Callable
from forma_client import ServiceError
import test_publications as fixtures
from test_http import FIXTURE

POSE = {'translation_m': [0, .75, 0], 'rotation_xyz_deg': [0, 0, 0]}
ZERO = {'translation_m': [0, 0, 0], 'rotation_xyz_deg': [0, 0, 0]}


class DependencyTests(unittest.TestCase):
    """Author-provided semantic fixture evidence, never inferred from test geometry indices."""
    setUp = fixtures.PublicationTests.setUp
    start = fixtures.PublicationTests.start
    stop = fixtures.PublicationTests.stop
    tearDown = fixtures.PublicationTests.tearDown
    job_request = fixtures.PublicationTests.job_request
    insertion = fixtures.PublicationTests.insertion
    replacement = fixtures.PublicationTests.replacement

    def artifact(self, version: int) -> dict[str, Any]:
        """Add digest-bound semantic inventory and evidence to the publication fixture."""
        result = fixtures.PublicationTests.artifact(self, version)
        path = self.root / 'workspace' / result['manifest_path']
        manifest = json.loads(path.read_text())
        semantics = {'schema_id': 'forma.semantics/1', 'frame_id': 'table-design-origin', 'local_frame': ZERO,
                     'references': [{'id': 'tabletop.top' if version == 0 else 'tabletop.top.v1', 'kind': 'surface', 'frame': POSE}], 'mapping': None}
        if version:
            base_path = self.root / 'workspace/assets/table/v0/manifest.json'
            semantics['mapping'] = {'base': {'asset_id': 'table', 'version': 0}, 'source_digest': 'sha256:' + hashlib.sha256(base_path.read_bytes()).hexdigest(),
                                    'mappings': [{'source_id': 'tabletop.top', 'targets': ['tabletop.top.v1'], 'evidence': 'Fixture author: same named tabletop top plane; width extended, plane frame unchanged'}]}
        manifest['semantics'] = semantics
        data = json.dumps(manifest).encode(); path.write_bytes(data)
        result['source_digest'] = 'sha256:' + hashlib.sha256(data).hexdigest()
        return result

    def variant(self, mutate: Callable[[dict[str, Any]], None]) -> None:
        """Change author evidence before publication and reseed its correctly hashed result."""
        self.stop()
        path = self.root / 'workspace/assets/table/v1/manifest.json'
        manifest = json.loads(path.read_text()); mutate(manifest['semantics'])
        data = json.dumps(manifest).encode(); path.write_bytes(data)
        ledger_path = self.root / 'data/jobs.json'; ledger = json.loads(ledger_path.read_text())
        job = next(j for j in ledger['jobs'] if j['request']['job_id'] == 'job1')
        job['state']['result']['source_digest'] = 'sha256:' + hashlib.sha256(data).hexdigest()
        ledger_path.write_text(json.dumps(ledger)); self.start(); self.client.load_oi('room', FIXTURE)

    def bind(self, dependency: dict[str, Any]) -> None:
        """Bind through the revision-checked editor, not by mutating a saved snapshot."""
        revision = self.client.snapshot('room')['revision']
        self.client.command('room', revision, {'operation': 'set_dependency', 'dependency': dependency}, command_id='bind-' + dependency['id'])

    def attach(self) -> None:
        """Create a tabletop zone, mounted camera and selected face bound to the old version."""
        self.client.publish('room', self.insertion())
        self.client.command('room', 1, {'operation': 'create_region', 'region': {'id': 'zone', 'name': 'Work zone', 'parent_id': 'generated', 'transform': POSE, 'size_xz_m': [.3, .3]}}, command_id='zone')
        camera = self.insertion(instance_id='camera', registered=True, revision=2)
        camera['placement']['instance']['parent_id'] = 'generated'
        camera['placement']['instance']['transform'] = {'translation_m': [0, 1, 0], 'rotation_xyz_deg': [0, 0, 0]}
        self.client.publish('room', camera)
        for identity, owner, kind in [('zone-binding', 'zone', 'work_zone'), ('camera-binding', 'camera', 'camera'), ('selection', 'generated', 'selection')]:
            self.bind({'id': identity, 'entity_id': owner, 'instance_id': 'generated', 'kind': kind, 'reference_id': 'tabletop.top'})

    def test_compatible_tabletop_keeps_zone_camera_selection_and_placement(self) -> None:
        """Explicit renamed correspondence carries all bindings while leaving transforms exact."""
        self.attach(); before = self.client.snapshot('room')
        request = self.replacement(revision=before['revision'])
        self.assertTrue(self.client.check_publication('room', request)['valid'])
        self.assertEqual(self.client.snapshot('room'), before)
        receipt = self.client.publish('room', request)
        after = self.client.snapshot('room')
        self.assertEqual(after['schema_version'], '0.3.0')
        self.assertEqual(after['regions'], before['regions'])
        for old, new in zip(before['instances'], after['instances']):
            self.assertEqual(old['transform'], new['transform']); self.assertEqual(old['parent_id'], new['parent_id'])
        self.assertTrue(all(d['reference_id'] == 'tabletop.top.v1' for d in after['dependencies']))
        self.stop(); self.start(); self.assertEqual(self.client.open_saved('room'), after)
        self.assertEqual(self.client.publish('room', request)['receipt'], receipt['receipt'])

    def check_blocked(self, reason: str) -> None:
        """Check diagnostic ownership/remediation and persistence without changing any binding."""
        self.attach(); before = self.client.snapshot('room'); self.client.save('room', before['revision'])
        request = self.replacement(revision=before['revision'])
        with self.assertRaises(ServiceError) as caught: self.client.publish('room', request)
        error = caught.exception
        self.assertEqual(error.code, 'DEPENDENCY_BLOCKED')
        self.assertIsNotNone(error.details)
        report = error.details['unresolved']
        self.assertIn(reason, {d['reason'] for d in report})
        self.assertTrue(all(d['entity_id'] and d['instance_id'] == 'generated' and d['remediation'] for d in report))
        self.assertEqual(self.client.snapshot('room'), before)
        job = self.client.job('job1')
        self.assertEqual(job['state']['application']['error']['details'], error.details)
        self.stop(); self.start(); self.assertEqual(self.client.open_saved('room'), before)
        self.assertEqual(self.client.job('job1'), job)

    def test_removed_face_is_unresolved_without_fallback(self) -> None:
        """A removed top face never falls back to another plane or mesh index."""
        def removed(s: dict[str, Any]) -> None:
            s['references'] = []; s['mapping']['mappings'][0]['targets'] = []
        self.variant(removed); self.check_blocked('REFERENCE_REMOVED')

    def test_ambiguous_face_is_unresolved_without_nearest_match(self) -> None:
        """Two candidate surfaces remain ambiguous even if their frames are identical."""
        def ambiguous(s: dict[str, Any]) -> None:
            extra = copy.deepcopy(s['references'][0]); extra['id'] = 'other.top'; s['references'].append(extra)
            s['mapping']['mappings'][0]['targets'].append('other.top')
        self.variant(ambiguous); self.check_blocked('REFERENCE_AMBIGUOUS')

    def test_asset_origin_change_is_rejected_without_instance_compensation(self) -> None:
        """The asset-local origin cannot be hidden by moving the instance or its attachments."""
        self.variant(lambda s: s['local_frame']['translation_m'].__setitem__(0, .2))
        self.check_blocked('ASSET_FRAME_CHANGED')

    def test_attachment_frame_change_requires_explicit_reconciliation(self) -> None:
        """Changing tabletop height cannot silently leave a work zone attached to stale geometry."""
        self.variant(lambda s: s['references'][0]['frame']['translation_m'].__setitem__(1, .9))
        self.check_blocked('REFERENCE_FRAME_CHANGED')

    def test_mapping_to_wrong_base_digest_is_not_evidence(self) -> None:
        """A stable name alone cannot authorize correspondence across different source bytes."""
        self.variant(lambda s: s['mapping'].__setitem__('source_digest', 'sha256:wrong'))
        self.check_blocked('MAPPING_REQUIRED')

    def test_live_runtime_bindings_block_and_cannot_be_removed_by_undo(self) -> None:
        """Collision/joint/support/runtime ownership cannot be erased to bypass adapter checks."""
        self.client.publish('room', self.insertion())
        for kind in ('collision', 'joint', 'support', 'runtime'):
            self.bind({'id': kind, 'entity_id': 'generated', 'instance_id': 'generated', 'kind': kind, 'reference_id': None})
        before = self.client.snapshot('room')
        with self.assertRaises(ServiceError) as caught: self.client.publish('room', self.replacement(revision=before['revision']))
        report = caught.exception.details['unresolved']
        self.assertEqual({d['dependency_id'] for d in report}, {'collision', 'joint', 'support', 'runtime'})
        self.assertTrue(all(d['reason'] == 'RUNTIME_ADAPTER_REQUIRED' for d in report))
        for action in ({'operation': 'undo'}, {'operation': 'remove_dependency', 'dependency_id': 'runtime'}, {'operation': 'set_dependency', 'dependency': {'id': 'runtime', 'entity_id': 'generated', 'instance_id': 'generated', 'kind': 'selection', 'reference_id': 'tabletop.top'}}):
            with self.assertRaises(ServiceError) as error: self.client.command('room', before['revision'], action, command_id='bypass')
            self.assertEqual(error.exception.code, 'RUNTIME_ADAPTER_REQUIRED')
        self.assertEqual(self.client.snapshot('room'), before)

    def test_item_grouping_preserves_runtime_guards_and_parent_frames(self) -> None:
        """Grouping and ungrouping cannot remove runtime ownership or rewrite poses."""
        self.client.publish('room', self.insertion())
        self.bind({'id': 'joint', 'entity_id': 'generated', 'instance_id': 'generated', 'kind': 'joint', 'reference_id': None})
        before = self.client.snapshot('room')
        self.client.command('room', before['revision'], {'operation': 'set_items', 'items': [
            {'id': 'arm-item', 'name': 'robot arm_1', 'instance_ids': ['generated']}
        ]}, command_id='group-arm')
        grouped = self.client.snapshot('room')
        for key in ('instances', 'assets', 'dependencies', 'regions'):
            self.assertEqual(grouped[key], before[key])
        self.client.undo('room', grouped['revision'], command_id='ungroup')
        ungrouped = self.client.snapshot('room')
        self.assertEqual(ungrouped['dependencies'], before['dependencies'])
        self.assertEqual(ungrouped['instances'], before['instances'])
        self.assertFalse(ungrouped.get('items'))

    def test_missing_semantic_reference_rejects_binding_atomically(self) -> None:
        """Invalid selectors never enter authoritative dependency state."""
        self.client.publish('room', self.insertion()); before = self.client.snapshot('room')
        with self.assertRaises(ServiceError): self.bind({'id': 'bad', 'entity_id': 'generated', 'instance_id': 'generated', 'kind': 'selection', 'reference_id': 'triangle-19'})
        self.assertEqual(self.client.snapshot('room'), before)

    def test_interrupted_publication_recovers_reconciled_bindings_with_the_pin(self) -> None:
        """Dependency rewrites participate in the same redo transaction as scene/job/receipts."""
        self.attach(); before = self.client.snapshot('room'); self.client.save('room', before['revision'])
        request = self.replacement(revision=before['revision'])
        blocker = self.root / 'data/jobs.tmp'; blocker.mkdir()
        with self.assertRaises(ServiceError) as caught: self.client.publish('room', request)
        self.assertEqual(caught.exception.code, 'PUBLICATION_STORAGE')
        self.stop(); blocker.rmdir(); self.start()
        after = self.client.open_saved('room')
        self.assertEqual(after['revision'], before['revision'] + 1)
        self.assertTrue(all(d['reference_id'] == 'tabletop.top.v1' for d in after['dependencies']))
        self.assertEqual(next(i for i in after['instances'] if i['id'] == 'generated')['asset_version'], 1)
        self.assertEqual(self.client.job('job1')['state']['application']['scene_revision'], after['revision'])
        self.client.publish('room', request)
        self.assertEqual(self.client.snapshot('room'), after)

    def test_unselected_instance_binding_does_not_change(self) -> None:
        """A mapping applies only to consumers of the replaced instance, not every shared asset."""
        self.client.publish('room', self.insertion())
        self.client.publish('room', self.insertion(instance_id='second', registered=True, revision=1))
        self.bind({'id': 'other-selection', 'entity_id': 'second', 'instance_id': 'second', 'kind': 'selection', 'reference_id': 'tabletop.top'})
        before = self.client.snapshot('room')
        self.client.publish('room', self.replacement(revision=before['revision']))
        after = self.client.snapshot('room')
        self.assertEqual(after['dependencies'], before['dependencies'])
        self.assertEqual(next(i for i in after['instances'] if i['id'] == 'second')['asset_version'], 0)

    def test_explicit_selection_rebind_and_removal_use_revision_checked_commands(self) -> None:
        """Selection remediation is explicit and rejects stale edits rather than mutating the UI only."""
        self.client.publish('room', self.insertion())
        self.bind({'id': 'selection', 'entity_id': 'generated', 'instance_id': 'generated', 'kind': 'selection', 'reference_id': 'tabletop.top'})
        before = self.client.snapshot('room')
        with self.assertRaises(ServiceError): self.client.command('room', 1, {'operation': 'remove_dependency', 'dependency_id': 'selection'}, command_id='stale-remove')
        self.assertEqual(self.client.snapshot('room'), before)
        self.client.command('room', before['revision'], {'operation': 'remove_dependency', 'dependency_id': 'selection'}, command_id='remove-selection')
        self.assertEqual(self.client.snapshot('room').get('dependencies', []), [])
