"""Trusted owner detach preserves immutable pins, history barriers and durable guards."""
from __future__ import annotations
import json
import unittest
from typing import Any
from unittest.mock import patch
from urllib.error import HTTPError
from urllib.request import Request, build_opener, ProxyHandler
from forma_client import ServiceError
import test_publications as fixtures


class RuntimeDetachTests(unittest.TestCase):
    """Exercise the actual Rust HTTP boundary with one configured control-host credential."""
    start=fixtures.PublicationTests.start
    stop=fixtures.PublicationTests.stop
    job_request=fixtures.PublicationTests.job_request
    artifact=fixtures.PublicationTests.artifact
    insertion=fixtures.PublicationTests.insertion
    replacement=fixtures.PublicationTests.replacement

    def setUp(self) -> None:
        """Create a pinned authored instance and a durable runtime guard."""
        self.token='runtime-adapter-test-secret-32-characters'
        self.env=patch.dict('os.environ',{'FORMA_RUNTIME_ADAPTER_TOKEN':self.token});self.env.start()
        fixtures.PublicationTests.setUp(self)
        self.client.publish('room',self.insertion())
        self.owner={'machine_id':'slide','epoch':'boot'}
        self.client.command('room',1,{'operation':'set_dependency','dependency':{'id':'guard','entity_id':'generated','instance_id':'generated','kind':'runtime','reference_id':None,'runtime_owner':self.owner}},command_id='bind')
        self.client.save('room',2)
        self.body={'expected_scene_revision':2,'dependency_id':'guard','instance_id':'generated','asset_id':'table','asset_version':0,'runtime_owner':self.owner}

    def tearDown(self) -> None:
        """Stop the test service and clear deployment-only configuration."""
        fixtures.PublicationTests.tearDown(self);self.env.stop()

    def detach(self, body: dict[str, Any] | None = None, headers: dict[str, str] | None = None) -> tuple[int, dict[str, Any]]:
        """Send one explicit adapter request with current service identity."""
        identity=self.client.health()['identity']
        request=Request(self.client.endpoint+'/v1/scenes/room/runtime-detach',data=json.dumps(self.body if body is None else body).encode(),headers={'Content-Type':'application/json','X-Forma-Workspace':identity['workspace_id'],'X-Forma-Session':identity['session_id'],'X-Forma-Runtime-Adapter':self.token,**(headers or {})})
        try:response=build_opener(ProxyHandler({})).open(request)
        except HTTPError as error:response=error
        with response:return response.status,json.load(response)

    def test_owner_pin_revision_and_history_are_enforced(self) -> None:
        """Only the configured owner can detach; generic edits/undo cannot bypass it."""
        before=self.client.snapshot('room')
        for headers in [{'X-Forma-Runtime-Adapter':'wrong'},{'Origin':'http://localhost:5173'}]:
            self.assertEqual(self.detach(headers=headers)[0],403)
        for body,code in [({**self.body,'runtime_owner':{**self.owner,'epoch':'other'}},'RUNTIME_BINDING'),({**self.body,'asset_version':1},'RUNTIME_BINDING'),({**self.body,'expected_scene_revision':1},'REVISION_CONFLICT')]:
            self.assertEqual(self.detach(body)[1]['error']['code'],code)
        self.assertEqual(self.client.snapshot('room'),before)
        with self.assertRaises(ServiceError):self.client.command('room',2,{'operation':'remove_dependency','dependency_id':'guard'},command_id='bypass')
        status,result=self.detach();self.assertEqual(status,200);self.assertTrue(result['detached'])
        after=self.client.snapshot('room');self.assertEqual(after['revision'],3);self.assertEqual(after.get('dependencies',[]),[])
        with self.assertRaises(ServiceError) as caught:self.client.command('room',3,{'operation':'undo'},command_id='undo')
        self.assertEqual(caught.exception.code,'NOTHING_TO_UNDO')
        self.stop();self.start();self.assertEqual(self.client.open_saved('room'),after)
        self.assertEqual(self.detach()[1]['error']['code'],'REVISION_CONFLICT')
        self.client.publish('room',self.replacement(revision=3))

    def test_save_failure_keeps_the_saved_guard_and_requires_recovery(self) -> None:
        """A failed durable write never acknowledges removal or exposes an unguarded editor."""
        blocker=self.root/'data'/('room'.encode().hex()+'.tmp');blocker.mkdir()
        self.assertGreaterEqual(self.detach()[0],400)
        with self.assertRaises(ServiceError):self.client.snapshot('room')
        self.stop();blocker.rmdir();self.start()
        saved=self.client.open_saved('room');self.assertEqual(saved['revision'],2);self.assertEqual(saved['dependencies'][0]['runtime_owner'],self.owner)

    def test_group_registration_and_detach_are_atomic(self) -> None:
        """Bad sibling pins cannot partially register or remove the owner's guards."""
        self.client.publish('room',self.insertion(instance_id='second',registered=True,revision=2))
        guard={'id':'second-guard','entity_id':'second','instance_id':'second','kind':'runtime','reference_id':None,'runtime_owner':self.owner}
        before=self.client.snapshot('room')
        with self.assertRaises(ServiceError):
            self.client.command('room',3,{'operation':'set_dependencies','dependencies':[guard,{**guard,'id':'bad','instance_id':'missing','entity_id':'missing'}]},command_id='invalid-group')
        self.assertEqual(self.client.snapshot('room'),before)
        self.client.command('room',3,{'operation':'set_dependencies','dependencies':[guard]},command_id='group')
        self.body['expected_scene_revision']=4
        before=self.client.snapshot('room')
        self.assertEqual(self.detach()[1]['error']['code'],'RUNTIME_BINDING')
        pin={'dependency_id':'second-guard','instance_id':'second','asset_id':'table','asset_version':0}
        for pins in [[{**pin,'asset_version':1}],[pin,pin]]:
            self.assertEqual(self.detach({**self.body,'additional_bindings':pins})[1]['error']['code'],'RUNTIME_BINDING')
            self.assertEqual(self.client.snapshot('room'),before)
        result=self.detach({**self.body,'additional_bindings':[pin]})
        self.assertEqual(result[0],200);self.assertEqual(result[1]['scene']['revision'],5)
        self.assertEqual(result[1]['scene'].get('dependencies',[]),[])
        with self.assertRaises(ServiceError):self.client.command('room',5,{'operation':'undo'},command_id='undo-group')
        self.stop();self.start();self.assertEqual(self.client.open_saved('room'),result[1]['scene'])

    def test_large_machine_retains_every_pin_through_atomic_detach(self) -> None:
        """A 65-body assembly stays guarded on bad late pins and detaches durably."""
        guards: list[dict[str, Any]] = []
        pins: list[dict[str, Any]] = []
        revision = 2
        for index in range(64):
            name = f'body-{index}'
            self.client.publish('room', self.insertion(instance_id=name, registered=True, revision=revision))
            revision += 1
            guards.append(dict(id=name+'-guard', entity_id=name, instance_id=name,
                               kind='runtime', reference_id=None, runtime_owner=self.owner))
            pins.append(dict(dependency_id=name+'-guard', instance_id=name, asset_id='table', asset_version=0))
        self.client.command('room', revision, {'operation':'set_dependencies','dependencies':guards}, command_id='large-group')
        revision += 1
        before = self.client.snapshot('room')
        self.assertEqual(len(before['dependencies']), 65)
        body = {**self.body, 'expected_scene_revision':revision, 'additional_bindings':pins}
        for bad in [pins[:-1], [*pins[:-1], {**pins[-1], 'asset_version':1}], [*pins[:-1], pins[0]]]:
            self.assertEqual(self.detach({**body, 'additional_bindings':bad})[1]['error']['code'], 'RUNTIME_BINDING')
            self.assertEqual(self.client.snapshot('room'), before)
        status, result = self.detach(body)
        self.assertEqual(status, 200)
        after = result['scene']
        self.assertEqual(after['instances'], before['instances'])
        self.assertEqual(after.get('dependencies', []), [])
        self.stop(); self.start()
        self.assertEqual(self.client.open_saved('room'), after)
