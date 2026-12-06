"""Publication contracts, corruption rejection and interrupted commit recovery over real HTTP."""
from __future__ import annotations
import copy
import hashlib
import json
import queue
import shutil
import struct
import subprocess
import tempfile
import threading
import unittest
from pathlib import Path
from typing import Any
from forma_client import Client, ServiceError
from test_http import BINARY, FIXTURE


class PublicationTests(unittest.TestCase):
    """Use small format-valid artifacts to exercise publication independently of native authoring."""
    def setUp(self) -> None:
        """Seed completed jobs and immutable artifact fixtures before starting the service."""
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        (self.root / 'data').mkdir()
        self.results = [self.artifact(v) for v in (0, 1)]
        self.requests = [self.job_request(v) for v in (0, 1)]
        jobs = [{'request': request, 'state': {'status': 'succeeded', 'result': result, 'application': {'status': 'pending'}}} for request, result in zip(self.requests, self.results)]
        (self.root / 'data/jobs.json').write_text(json.dumps({'job_version': '1', 'jobs': jobs}))
        self.start()
        self.client.load_oi('room', FIXTURE)

    def artifact(self, version: int) -> dict[str, Any]:
        """Create explicitly synthetic STEP/STL fixtures with a complete hash inventory."""
        folder = self.root / f'workspace/assets/table/v{version}'
        folder.mkdir(parents=True)
        files = {'specification.json': b'{}', 'model.py': b'# fixture', 'model.tree.json': b'{}', 'model.step': b'ISO-10303-21;\nEND-ISO-10303-21;\n', 'model.stl': b'\0' * 80 + struct.pack('<I12fH', 1, *([0.0] * 12), 0)}
        for name, data in files.items():
            (folder / name).write_bytes(data)
        manifest = {'schema_id': 'forma.authored-asset/1', 'asset': {'asset_id': 'table', 'version': version}, 'coordinates': {'units': 'mm', 'up_axis': 'Z', 'handedness': 'right'}, 'geometry': {'authoritative': 'model.step', 'preview': 'model.stl', 'feature_tree': 'model.tree.json', 'dimensions_xyz_mm': [1000 + 100 * version, 600, 750], 'solid_count': 1, 'volume_mm3': 1}, 'files': [{'path': name, 'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()} for name, data in files.items()]}
        data = json.dumps(manifest).encode(); (folder / 'manifest.json').write_bytes(data)
        return {'asset': manifest['asset'], 'manifest_path': (folder / 'manifest.json').relative_to(self.root / 'workspace').as_posix(), 'source_digest': 'sha256:' + hashlib.sha256(data).hexdigest()}

    def job_request(self, version: int) -> dict[str, Any]:
        """Create matching authoring scope and base metadata."""
        return {'job_version': '1', 'job_id': f'job{version}', 'scene_id': 'room', 'expected_scene_revision': version,
                'scope': {'kind': 'insert', 'instance_id': 'generated'} if version == 0 else {'kind': 'replace', 'instance_ids': ['generated']},
                'request': {'operation': 'generate' if version == 0 else 'edit', **({'base': {'asset_id': 'table', 'version': 0}} if version else {}), 'input': {'kind': 'declarative', 'specification': {'fixture': True}}}}

    def start(self) -> None:
        """Start a real service with an unused interpreter; seeded jobs are already terminal."""
        self.process = subprocess.Popen([str(BINARY), 'serve', '--data-dir', str(self.root / 'data'), '--asset-workspace', str(self.root / 'workspace'), '--openforma-python', '/missing-unused-python'], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        lines: queue.Queue[str] = queue.Queue()
        assert self.process.stdout
        threading.Thread(target=lambda: lines.put(self.process.stdout.readline()), daemon=True).start()
        line = lines.get(timeout=10)
        if not line:
            _, err = self.process.communicate(); self.fail(err)
        self.client = Client(json.loads(line)['endpoint'])

    def stop(self) -> None:
        """Stop the service and close its pipes."""
        self.process.terminate(); self.process.communicate(timeout=10)

    def tearDown(self) -> None:
        """Clean up test-owned processes and directories."""
        self.stop(); self.temp.cleanup()

    def insertion(self, *, instance_id: str = 'generated', registered: bool = False, revision: int = 0) -> dict[str, Any]:
        """Build an insertion with an explicit version, identity and placement."""
        return {'command_id': f'insert-{instance_id}', 'expected_scene_revision': revision, 'source': {'kind': 'registered', 'asset': self.results[0]['asset']} if registered else {'kind': 'job', 'job_id': 'job0'}, 'placement': {'kind': 'insert', 'instance': {'id': instance_id, 'name': 'Table', 'asset_id': 'table', 'asset_version': 0, 'cloud_version_id': None, 'parent_id': None, 'transform': {'translation_m': [2, 0, 3], 'rotation_xyz_deg': [0, 37, 0]}, 'visible': True}}}

    def replacement(self, *, revision: int = 1) -> dict[str, Any]:
        """Build a selected-instance replacement from v0 to v1."""
        return {'command_id': 'replace', 'expected_scene_revision': revision, 'source': {'kind': 'job', 'job_id': 'job1'}, 'placement': {'kind': 'replace', 'instance_ids': ['generated'], 'base': self.results[0]['asset']}}

    def test_insert_selected_replace_conflict_reapply_revert_and_restart(self) -> None:
        """Retries cannot duplicate; scope and placement survive edits, conflict and restart."""
        initial = self.client.snapshot('room')
        request = self.insertion()
        self.assertTrue(self.client.check_publication('room', request)['valid'])
        self.assertEqual(self.client.snapshot('room'), initial)
        first = self.client.publish('room', request)
        self.assertEqual(self.client.publish('room', request), first)
        self.client.publish('room', self.insertion(instance_id='second', registered=True, revision=1))
        before = self.client.snapshot('room')
        with self.assertRaises(ServiceError) as error:
            self.client.publish('room', self.replacement())
        self.assertEqual(error.exception.code, 'REVISION_CONFLICT')
        self.assertEqual(self.client.snapshot('room'), before)
        self.assertEqual(self.client.job('job1')['state']['application']['status'], 'blocked')
        edited = self.client.publish('room', self.replacement(revision=2))
        after = self.client.snapshot('room')
        self.assertEqual(after['schema_version'], '0.2.0')
        for old, new in zip(before['instances'], after['instances']):
            self.assertEqual(old['id'], new['id']); self.assertEqual(old['transform'], new['transform'])
            self.assertEqual(new.get('asset_version'), 1 if new['id'] == 'generated' else old.get('asset_version'))
        self.assertEqual(self.client.job('job1')['state']['application'], {'status': 'applied', 'scene_revision': 3})
        revert = self.replacement(revision=3); revert['command_id'] = 'revert'; revert['source'] = {'kind': 'registered', 'asset': self.results[0]['asset']}; revert['placement']['base'] = self.results[1]['asset']
        self.client.publish('room', revert)
        reverted = self.client.snapshot('room')
        self.assertEqual(reverted['revision'], 4)
        self.assertEqual(len([a for a in reverted['assets'] if a['id'] == 'table']), 2)
        self.stop(); self.start(); self.assertEqual(self.client.open_saved('room'), reverted)
        self.assertEqual(self.client.publish('room', request)['receipt'], first['receipt'])
        self.assertEqual(self.client.publish('room', self.replacement(revision=2))['receipt'], edited['receipt'])
        self.assertEqual(self.client.snapshot('room'), reverted)
        self.assertTrue((self.root / 'workspace/assets/table/v1/model.step').exists())
        with self.assertRaises(ServiceError): self.client.publish('room', {**request, 'command_id': 'new-id'})
        with self.assertRaises(ServiceError): self.client.move('room', 'generated', 4, (0,0,0), (0,0,0), command_id=request['command_id'])

    def test_relocated_workspace_retains_mixed_pins_attachments_and_receipts(self) -> None:
        """Move the intact root and reopen exact pins without regeneration or substitution."""
        first = self.insertion()
        receipt = self.client.publish('room', first)
        self.client.publish('room', self.insertion(instance_id='second', registered=True, revision=1))
        edit = self.replacement(revision=2)
        self.client.publish('room', edit)
        self.client.command('room', 3, {'operation': 'create_region', 'region': {
            'id': 'attached', 'name': 'Work zone', 'parent_id': 'generated',
            'transform': {'translation_m': [0, .1, 0], 'rotation_xyz_deg': [0, 20, 0]},
            'size_xz_m': [1, 1]}}, command_id='attach')
        self.client.save('room', 4)
        expected = self.client.snapshot('room')
        identity = self.client.health()['identity']
        original_files = {
            p.relative_to(self.root / 'workspace').as_posix(): p.read_bytes()
            for p in (self.root / 'workspace').rglob('*') if p.is_file()
        }
        self.stop()
        destination = self.root / 'relocated'
        destination.mkdir()
        for folder in ('data', 'workspace'):
            shutil.move(str(self.root / folder), str(destination / folder))
        self.root = destination
        self.start()
        self.assertEqual(self.client.open_saved('room'), expected)
        self.assertEqual(self.client.health()['identity']['workspace_id'], identity['workspace_id'])
        self.assertNotEqual(self.client.health()['identity']['session_id'], identity['session_id'])
        pins = {i['id']: i.get('asset_version') for i in expected['instances']}
        self.assertEqual((pins['generated'], pins['second']), (1, 0))
        report = self.client.scene_artifact_status('room')
        self.assertEqual(report['scene_revision'], 4)
        self.assertEqual({a['asset']['version']: a['status'] for a in report['assets']},
                         {0: 'resolved', 1: 'resolved'})
        self.assertEqual(self.client.publish('room', first)['receipt'], receipt['receipt'])
        self.assertEqual(self.client.submit_job(self.requests[1])['state']['application'],
                         {'status': 'applied', 'scene_revision': 3})
        self.assertEqual(self.client.snapshot('room'), expected)
        self.assertEqual({
            p.relative_to(self.root / 'workspace').as_posix(): p.read_bytes()
            for p in (self.root / 'workspace').rglob('*') if p.is_file()
        }, original_files)

    def test_missing_and_corrupt_recovered_artifacts_are_diagnosed_without_mutation(self) -> None:
        """Keep the last good scene/job manifests and never substitute another version."""
        self.client.publish('room', self.insertion())
        before = self.client.snapshot('room')
        self.stop()
        saved = self.root / 'data' / (b'room'.hex() + '.json')
        original = saved.read_bytes()
        ledger = self.root / 'data/jobs.json'
        ledger_before = json.loads(ledger.read_text())
        model = self.root / 'workspace/assets/table/v0/model.stl'
        data = model.read_bytes()
        model.unlink()
        self.start()
        self.assertEqual(self.client.open_saved('room'), before)
        report = self.client.scene_artifact_status('room')
        self.assertEqual(report['assets'][0]['status'], 'unresolved')
        self.assertEqual(report['assets'][0]['asset']['version'], 0)
        self.assertEqual(report['assets'][0]['error']['code'], 'ARTIFACT_INVALID')
        self.assertEqual(self.client.job_artifact_status('job0')['artifact']['status'], 'unresolved')
        pending = self.client.job_artifact_status('job1')
        self.assertEqual(pending['artifact']['status'], 'resolved')
        self.assertEqual(pending['job']['state']['application']['status'], 'pending')
        model.write_bytes(b'corrupt')
        self.assertEqual(self.client.scene_artifact_status('room')['assets'][0]['status'], 'unresolved')
        model.write_bytes(data)
        self.assertEqual(self.client.scene_artifact_status('room')['assets'][0]['status'], 'resolved')
        self.assertEqual(self.client.job_artifact_status('job0')['artifact']['status'], 'resolved')
        self.assertEqual(self.client.snapshot('room'), before)
        self.assertEqual(saved.read_bytes(), original)
        self.assertEqual(json.loads(ledger.read_text()), ledger_before)
        # The recovered pending result is published once, with its original job identity.
        request = self.replacement(revision=1)
        published = self.client.publish('room', request)
        self.assertEqual(self.client.publish('room', request), published)
        self.assertEqual(self.client.snapshot('room')['revision'], 2)

    def test_artifact_and_identity_rejections_preserve_scene(self) -> None:
        """Missing bytes, altered bytes, unsafe pins and unsupported formats never commit."""
        initial = self.client.snapshot('room')
        model = self.root / 'workspace/assets/table/v0/model.stl'
        original = model.read_bytes(); model.unlink()
        with self.assertRaises(ServiceError): self.client.publish('room', self.insertion())
        self.assertEqual(self.client.snapshot('room'), initial)
        model.write_bytes(b'corrupt')
        with self.assertRaises(ServiceError): self.client.publish('room', self.insertion())
        self.assertEqual(self.client.snapshot('room'), initial)
        model.write_bytes(original)
        invalid = self.insertion(); invalid['placement']['instance']['asset_version'] = 99
        with self.assertRaises(ServiceError): self.client.publish('room', invalid)
        self.assertEqual(self.client.snapshot('room'), initial)
        self.client.publish('room', self.insertion())

    def test_dependency_gate_blocks_child_region_and_explicit_group_is_atomic(self) -> None:
        """A selected asset with attached planning regions requires #12 reconciliation."""
        self.client.publish('room', self.insertion())
        self.client.command('room', 1, {'operation': 'create_region', 'region': {'id': 'attached', 'name': 'Work zone', 'parent_id': 'generated', 'transform': {'translation_m': [0,0,0], 'rotation_xyz_deg': [0,0,0]}, 'size_xz_m': [1,1]}}, command_id='region')
        before = self.client.snapshot('room')
        with self.assertRaises(ServiceError) as error: self.client.publish('room', self.replacement(revision=2))
        self.assertEqual(error.exception.code, 'DEPENDENCY_BLOCKED')
        self.assertEqual(self.client.snapshot('room'), before)
        bad = self.replacement(revision=2); bad['placement']['instance_ids'].append('second')
        with self.assertRaises(ServiceError) as error: self.client.publish('room', bad)
        self.assertEqual(error.exception.code, 'SCOPE')
        self.assertEqual(self.client.snapshot('room'), before)

    def test_interrupted_commit_recovers_scene_job_and_receipt_once(self) -> None:
        """Fail after durable intent and scene checkpoint, then replay the transaction on restart."""
        blocker = self.root / 'data/jobs.tmp'; blocker.mkdir()
        request = self.insertion()
        with self.assertRaises(ServiceError) as error: self.client.publish('room', request)
        self.assertEqual(error.exception.code, 'PUBLICATION_STORAGE')
        self.assertTrue((self.root / 'data/publication-intent.json').exists())
        with self.assertRaises(ServiceError) as error: self.client.snapshot('room')
        self.assertEqual(error.exception.status, 503)
        self.stop(); blocker.rmdir(); self.start()
        scene = self.client.open_saved('room')
        self.assertEqual(scene['revision'], 1)
        self.assertEqual(self.client.job('job0')['state']['application'], {'status': 'applied', 'scene_revision': 1})
        self.assertEqual(self.client.publish('room', request)['receipt']['scene_revision'], 1)
        self.assertEqual(self.client.snapshot('room'), scene)
        self.assertIsNone(json.loads((self.root / 'data/publication-intent.json').read_text()))
        self.client.command('room', 1, {'operation': 'create_region', 'region': {
            'id': 'after-recovery', 'name': 'Later edit', 'parent_id': None,
            'transform': {'translation_m': [0,0,0], 'rotation_xyz_deg': [0,0,0]}, 'size_xz_m': [1,1]}}, command_id='later')
        self.client.save('room', 2)
        later = self.client.snapshot('room')
        self.stop(); self.start()
        self.assertEqual(self.client.open_saved('room'), later)

    def test_crash_between_intent_and_checkpoints_recovers_once(self) -> None:
        """Kill the service at each additional redo checkpoint boundary and replay once."""
        self.client.save('room', 0)
        first = self.insertion()
        saved = self.root / 'data' / (b'room'.hex() + '.json')
        scene_blocker = saved.with_suffix('.tmp')
        scene_blocker.mkdir()
        with self.assertRaises(ServiceError) as error:
            self.client.publish('room', first)
        self.assertEqual(error.exception.code, 'PUBLICATION_STORAGE')
        self.assertEqual(json.loads(saved.read_text())['revision'], 0)
        self.process.kill()
        self.process.communicate(timeout=10)
        scene_blocker.rmdir()
        self.start()
        self.assertEqual(self.client.open_saved('room')['revision'], 1)
        self.assertEqual(self.client.publish('room', first)['receipt']['scene_revision'], 1)

        second = self.replacement(revision=1)
        receipt_blocker = self.root / 'data/publications.tmp'
        receipt_blocker.mkdir()
        with self.assertRaises(ServiceError) as error:
            self.client.publish('room', second)
        self.assertEqual(error.exception.code, 'PUBLICATION_STORAGE')
        self.assertEqual(json.loads(saved.read_text())['revision'], 2)
        self.process.kill()
        self.process.communicate(timeout=10)
        receipt_blocker.rmdir()
        self.start()
        scene = self.client.open_saved('room')
        self.assertEqual(scene['revision'], 2)
        self.assertEqual(self.client.job('job1')['state']['application'],
                         {'status': 'applied', 'scene_revision': 2})
        self.assertEqual(self.client.publish('room', second)['receipt']['scene_revision'], 2)
        self.assertEqual(self.client.snapshot('room'), scene)
        self.assertIsNone(json.loads((self.root / 'data/publication-intent.json').read_text()))

    def test_failure_before_intent_cannot_publish_on_restart(self) -> None:
        """A failure to persist intent never becomes a successful scene transition."""
        self.client.save('room', 0)
        blocker = self.root / 'data/publication-intent.tmp'; blocker.mkdir()
        with self.assertRaises(ServiceError): self.client.publish('room', self.insertion())
        self.stop(); blocker.rmdir(); self.start()
        self.assertEqual(self.client.open_saved('room')['revision'], 0)
        self.assertEqual(self.client.job('job0')['state']['application']['status'], 'pending')
        self.assertEqual(self.client.publish('room', self.insertion())['receipt']['scene_revision'], 1)

    def test_unsupported_manifest_geometry_and_mismatched_identity_fail_before_commit(self) -> None:
        """Even correctly hashed manifests must declare compatible formats and exact identity."""
        for mutation in ('format', 'identity', 'coordinates'):
            self.stop()
            manifest_path = self.root / self.results[0]['manifest_path'].replace('assets/', 'workspace/assets/', 1)
            manifest = json.loads(manifest_path.read_text())
            manifest['asset'] = {'asset_id': 'table', 'version': 0}
            manifest['geometry']['preview'] = 'model.stl'
            manifest['coordinates']['up_axis'] = 'Z'
            if mutation == 'format': manifest['geometry']['preview'] = 'model.obj'
            if mutation == 'identity': manifest['asset']['version'] = 99
            if mutation == 'coordinates': manifest['coordinates']['up_axis'] = 'Y'
            data = json.dumps(manifest).encode(); manifest_path.write_bytes(data)
            ledger_path = self.root / 'data/jobs.json'
            ledger = json.loads(ledger_path.read_text())
            job = next(j for j in ledger['jobs'] if j['request']['job_id'] == 'job0')
            job['state']['result']['source_digest'] = 'sha256:' + hashlib.sha256(data).hexdigest()
            ledger_path.write_text(json.dumps(ledger))
            self.start(); before = self.client.load_oi('room', FIXTURE)
            with self.assertRaises(ServiceError) as error: self.client.publish('room', self.insertion())
            self.assertEqual(error.exception.code, 'ARTIFACT_INVALID')
            self.assertEqual(self.client.snapshot('room'), before)

    def test_corrupt_redo_intent_aborts_startup_without_overwriting_saved_state(self) -> None:
        """Unreadable transaction state cannot be discarded as if publication never happened."""
        self.client.save('room', 0); self.stop()
        saved = self.root / 'data' / (b'room'.hex() + '.json')
        original = saved.read_bytes()
        intent = self.root / 'data/publication-intent.json'; intent.write_text('{broken')
        result = subprocess.run([str(BINARY), 'serve', '--data-dir', str(self.root / 'data')], capture_output=True, text=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Invalid publication intent', result.stderr)
        self.assertEqual(saved.read_bytes(), original)
        intent.unlink(); self.start()

    def test_layout_retry_receipt_survives_publication_history_barrier(self) -> None:
        """Publication clears undo history without forgetting successful layout retry IDs."""
        receipt = self.client.move('room', 'table-01', 0, (3,0,1), (0,0,0), command_id='layout-before')
        request = self.insertion(revision=1)
        self.client.publish('room', request)
        retry = self.client.move('room', 'table-01', 0, (3,0,1), (0,0,0), command_id='layout-before')
        self.assertEqual(retry['receipt'], receipt['receipt'])
        self.assertEqual(retry['scene_revision'], 2)
        with self.assertRaises(ServiceError) as error: self.client.undo('room', 2, command_id='undo-barrier')
        self.assertEqual(error.exception.code, 'NOTHING_TO_UNDO')

    def test_registered_artifact_endpoint_verifies_bytes_and_scope(self) -> None:
        """Only registered exact versions are exposed, with manifest checks on every read."""
        from urllib.request import Request
        from urllib.error import HTTPError
        route = self.client.endpoint + '/v1/scenes/room/assets/table/versions/0/preview'
        with self.assertRaises(HTTPError): self.client._opener.open(Request(route))
        self.client.publish('room', self.insertion())
        with self.client._opener.open(Request(route)) as response:
            self.assertEqual(response.headers['Content-Type'], 'application/octet-stream')
            self.assertEqual(response.headers['X-Content-Type-Options'], 'nosniff')
            self.assertEqual(response.read(), (self.root/'workspace/assets/table/v0/model.stl').read_bytes())
        self.assertEqual(self.client._request('GET', '/v1/scenes/room/assets/table/versions/0/specification'), {})
        for suffix in ('../manifest.json', 'manifest', 'model.py'):
            with self.assertRaises(HTTPError): self.client._opener.open(Request(route.rsplit('/',1)[0]+'/'+suffix))
        with self.assertRaises(HTTPError): self.client._opener.open(Request(route.replace('/versions/0/', '/versions/1/')))
        (self.root/'workspace/assets/table/v0/model.stl').write_bytes(b'changed')
        with self.assertRaises(HTTPError) as error: self.client._opener.open(Request(route))
        self.assertEqual(error.exception.code, 422)
        self.assertEqual(self.client.snapshot('room')['revision'], 1)
