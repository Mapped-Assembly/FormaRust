"""Native package CLI and HTTP round trips, pinned versions and hostile archive rejection."""
from __future__ import annotations
import copy,hashlib,io,json,os,queue,struct,subprocess,tempfile,threading,unittest,zipfile
from pathlib import Path
from typing import Any
from urllib.error import HTTPError
from urllib.request import Request,build_opener,ProxyHandler
from test_http import BINARY

class ScenePackageTests(unittest.TestCase):
    """Use small explicitly synthetic artifacts; no proprietary CAD is committed."""
    def setUp(self)->None:
        """Create a scene containing two distinct pinned versions and manufacturing data."""
        self.temp=tempfile.TemporaryDirectory();self.root=Path(self.temp.name)
        self.assets=self.root/'source';self.docs=self.root/'docs';self.docs.mkdir()
        (self.docs/'routing.csv').write_bytes(b'part,route\r\nwidget,machine->inspect\r\n')
        (self.docs/'nested').mkdir();(self.docs/'nested/process.json').write_text('{"unresolved":["finish"]}\n')
        self.scene:dict[str,Any]={'schema_version':'0.2.0','id':'factory','revision':7,'coordinates':{'units':'m','up_axis':'Y','handedness':'right'},'room_width_depth_height_m':[30,20,6],'assets':[],'instances':[],'regions':[{'id':'aisle','name':'Handling','parent_id':None,'transform':{'translation_m':[0,.006,0],'rotation_xyz_deg':[0,0,0]},'size_xz_m':[29.6,4]}],'source_oi':None}
        for version in [0,1]:
            folder=self.assets/f'assets/widget/v{version}';folder.mkdir(parents=True)
            files={'model.step':b'ISO-10303-21;\nEND-ISO-10303-21;\n','model.stl':b'\0'*80+struct.pack('<I12fH',1,*([float(version)]*12),0),'specification.json':json.dumps({'version':version}).encode(),'model.py':b'# synthetic fixture\n','model.tree.json':b'{}'}
            for n,b in files.items():(folder/n).write_bytes(b)
            manifest={'schema_id':'forma.authored-asset/1','asset':{'asset_id':'widget','version':version},'coordinates':{'units':'mm','up_axis':'Z','handedness':'right'},'geometry':{'authoritative':'model.step','preview':'model.stl','feature_tree':'model.tree.json','dimensions_xyz_mm':[1000,600,750],'solid_count':1,'volume_mm3':1},'files':[{'path':n,'bytes':len(b),'sha256':hashlib.sha256(b).hexdigest()} for n,b in files.items()]}
            data=json.dumps(manifest).encode();(folder/'manifest.json').write_bytes(data)
            self.scene['assets'].append({'id':'widget','filesystem_version':version,'manifest_path':f'assets/widget/v{version}/manifest.json','source_digest':'sha256:'+hashlib.sha256(data).hexdigest(),'project_revision':None,'dimensions_xyz_m':[1,.75,.6],'color_rgb':[.1,.4,.7]})
            self.scene['instances'].append({'id':f'part{version}','name':f'Part {version}','asset_id':'widget','asset_version':version,'cloud_version_id':None,'parent_id':'part0' if version else None,'transform':{'translation_m':[version*2,0,3],'rotation_xyz_deg':[0,37,0]},'visible':version==0})
        self.scene_path=self.root/'scene.json';self.scene_path.write_text(json.dumps(self.scene,indent=2))
        self.package=self.root/'scene.forma.zip'
        self.cli('export',str(self.scene_path),str(self.assets),str(self.package),str(self.docs))

    def tearDown(self)->None:
        """Remove isolated test files."""
        self.temp.cleanup()

    def cli(self,*args:str,success:bool=True)->subprocess.CompletedProcess[str]:
        """Run the actual native binary, requiring the expected exit status."""
        result=subprocess.run([str(BINARY),'package',*args],capture_output=True,text=True,timeout=20)
        self.assertEqual(result.returncode==0,success,result.stderr)
        return result

    def members(self,path:Path)->dict[str,bytes]:
        """Read member bytes to compare contents independently of ZIP compression."""
        with zipfile.ZipFile(path) as z:return {n:z.read(n) for n in z.namelist()}

    def test_cli_round_trip_preserves_scene_versions_and_documents(self)->None:
        """Scene bytes, all asset bytes, hierarchy and document bytes round-trip unchanged."""
        target=self.root/'restored';self.cli('import',str(self.package),str(target))
        scene=target/'.forma/scenes/666163746f7279.json'
        self.assertEqual(scene.read_bytes(),self.scene_path.read_bytes())
        for p in self.assets.rglob('*'):
            if p.is_file():self.assertEqual(p.read_bytes(),(target/'forma-workspace'/p.relative_to(self.assets)).read_bytes())
        docs=target/'forma-workspace/scene-data/666163746f7279'
        again=self.root/'again.zip';self.cli('export',str(scene),str(target/'forma-workspace'),str(again))
        self.assertEqual(self.members(self.package),self.members(again))
        self.cli('import',str(self.package),str(target),success=False)
        self.assertEqual(scene.read_bytes(),self.scene_path.read_bytes())

    def test_invalid_archives_never_create_destination(self)->None:
        """Reject altered, missing, extra, traversal, duplicate and unsupported-version members."""
        original=self.members(self.package)
        cases=[]
        changed=copy.deepcopy(original);changed['manufacturing/routing.csv']+=b'tampered';cases.append(changed)
        changed=copy.deepcopy(original);del changed['artifacts/assets/widget/v1/model.step'];cases.append(changed)
        for name in ['../escape','/absolute','manufacturing/../escape','manufacturing\\escape','manufacturing/C:evil','manufacturing/CON.txt','extra.txt']:
            changed=copy.deepcopy(original);changed[name]=b'x';cases.append(changed)
        changed=copy.deepcopy(original);m=json.loads(changed['package.json']);m['schema']='forma.scene-package/99';changed['package.json']=json.dumps(m).encode();cases.append(changed)
        # Outer hashes alone cannot authorize changes to an immutable asset version.
        changed=copy.deepcopy(original);key='artifacts/assets/widget/v1/model.step';changed[key]+=b'changed';m=json.loads(changed['package.json']);m['files'][key]={'bytes':len(changed[key]),'sha256':hashlib.sha256(changed[key]).hexdigest()};changed['package.json']=json.dumps(m).encode();cases.append(changed)
        for i,files in enumerate(cases):
            with self.subTest(case=i):
                bad=self.root/f'bad{i}.zip'
                with zipfile.ZipFile(bad,'w') as z:
                    for n,b in files.items():z.writestr(n,b)
                dest=self.root/f'bad{i}';self.cli('import',str(bad),str(dest),success=False);self.assertFalse(dest.exists())
        for kind in ['duplicate','symlink','case']:
            bad=self.root/(kind+'.zip')
            with zipfile.ZipFile(bad,'w') as z:
                for n,b in original.items():z.writestr(n,b)
                if kind=='duplicate':z.writestr('scene.json',original['scene.json'])
                elif kind=='case':z.writestr('SCENE.JSON',original['scene.json'])
                else:
                    info=zipfile.ZipInfo('manufacturing/link');info.create_system=3;info.external_attr=(0o120777<<16);z.writestr(info,b'/etc/passwd')
            self.cli('import',str(bad),str(self.root/(kind+'-out')),success=False)

    def test_export_rejects_changed_asset_and_unresolved_versions(self)->None:
        """A missing pin or corrupted immutable artifact cannot produce a successful package."""
        (self.assets/'assets/widget/v1/model.step').write_bytes(b'bad')
        out=self.root/'corrupt.zip';self.cli('export',str(self.scene_path),str(self.assets),str(out),str(self.docs),success=False);self.assertFalse(out.exists())
        self.scene['assets'][0]['filesystem_version']=99;self.scene_path.write_text(json.dumps(self.scene))
        self.cli('export',str(self.scene_path),str(self.assets),str(out),'-',success=False)

    def test_http_import_export_restart_and_conflict(self)->None:
        """Service restoration is durable, requires identity, and refuses existing workspaces."""
        (self.docs/'binary-manufacturing-record.bin').write_bytes(os.urandom(9*1024*1024))
        self.package=self.root/'large.forma.zip'
        self.cli('export',str(self.scene_path),str(self.assets),str(self.package),str(self.docs))
        self.assertGreater(self.package.stat().st_size,8*1024*1024)
        data=self.root/'service-data';assets=self.root/'service-assets'
        def start()->tuple[subprocess.Popen[str],str,dict[str,str]]:
            """Start a fresh service with authoring configured but never invoked."""
            p=subprocess.Popen([str(BINARY),'serve','--data-dir',str(data),'--asset-workspace',str(assets),'--openforma-python','unused-python'],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
            q:queue.Queue[str]=queue.Queue();threading.Thread(target=lambda:q.put(p.stdout.readline()),daemon=True).start()
            endpoint=json.loads(q.get(timeout=15))['endpoint'];identity=json.load(opener.open(endpoint+'/health'))['identity']
            return p,endpoint,{'X-Forma-Workspace':identity['workspace_id'],'X-Forma-Session':identity['session_id']}
        opener=build_opener(ProxyHandler({}));p,endpoint,headers=start()
        def request(path:str,body:bytes,content_type:str='application/json')->bytes:
            """Send one identity-pinned request without environmental proxies."""
            return opener.open(Request(endpoint+path,data=body,headers={**headers,'Content-Type':content_type}),timeout=20).read()
        try:
            with self.assertRaises(HTTPError) as error:opener.open(Request(endpoint+'/v1/scene-packages/import',data=b'PK'))
            self.assertEqual(error.exception.code,409)
            receipt=json.loads(request('/v1/scene-packages/import',self.package.read_bytes(),'application/zip'));self.assertEqual(receipt['scene_id'],'factory');self.assertEqual(receipt['manufacturing_files'],3)
            with self.assertRaises(HTTPError) as error:request('/v1/scene-packages/import',self.package.read_bytes(),'application/zip')
            self.assertEqual(error.exception.code,409)
            with self.assertRaises(HTTPError) as error:request('/v1/scenes/factory/package',b'{"expected_scene_revision":6}')
            self.assertEqual(error.exception.code,409)
            exported=self.root/'http.zip';exported.write_bytes(request('/v1/scenes/factory/package',b'{"expected_scene_revision":7}'))
            before=self.members(self.package);after=self.members(exported)
            self.assertEqual(json.loads(before.pop('scene.json')),json.loads(after.pop('scene.json')))
            before.pop('package.json');after.pop('package.json');self.assertEqual(before,after)
            p.terminate();p.communicate(timeout=10);p,endpoint,headers=start()
            request('/v1/saved-scenes/factory/open',b'{}')
            self.assertEqual(json.loads(opener.open(endpoint+'/v1/scenes/factory').read())['scene'],self.scene)
        finally:p.terminate();p.communicate(timeout=10)
