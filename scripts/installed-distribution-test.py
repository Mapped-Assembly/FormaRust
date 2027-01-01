"""Exercise automatic component acquisition and MCP from a fresh installed CLI."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import queue
import socket
import subprocess
import sys
import tarfile
import tempfile
import threading
from pathlib import Path
from typing import Any
from urllib.request import Request, urlopen


def line(process: subprocess.Popen[str], timeout: int = 180) -> dict[str, Any]:
    """Read one bounded protocol/readiness line without blocking indefinitely."""
    messages: queue.Queue[str] = queue.Queue()
    assert process.stdout
    threading.Thread(target=lambda: messages.put(process.stdout.readline()),daemon=True).start()
    value=messages.get(timeout=timeout)
    if not value:
        raise RuntimeError(f'Process exited: {process.poll()}')
    return json.loads(value)


def rpc(process: subprocess.Popen[str], method: str, params: dict[str, Any] | None = None) -> dict[str, Any]:
    """Send a real MCP request and read its response."""
    assert process.stdin
    process.stdin.write(json.dumps({'jsonrpc':'2.0','id':1,'method':method,'params':params or {}})+'\n')
    process.stdin.flush()
    return line(process,60)


def main() -> None:
    """Install without a source checkout, download/cache the archive, and use its agent adapter."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--reference-output", type=Path, help="Fresh Linux reference evidence directory")
    parser.add_argument("--html-output", type=Path, help="Verify the installed HTML kits after shutdown")
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--project-group")
    selection.add_argument("--project-shards", type=Path)
    args = parser.parse_args()
    options: list[str] = []
    if args.project_group is not None:
        options = ["--project-group", args.project_group]
    if args.project_shards is not None:
        options = ["--project-shards", str(args.project_shards.resolve())]
    if options and (not args.html_output or not sys.platform.startswith("linux")):
        parser.error("Project partitioning requires Linux and --html-output")
    archive = args.archive.resolve()
    with tempfile.TemporaryDirectory() as directory:
        root=Path(directory);wheels=root/'wheels';wheels.mkdir()
        with tarfile.open(archive) as package:
            for item in package.getmembers():
                if item.name.startswith('forma-demo/wheels/forma_rust_client-') and item.name.endswith('.whl'):
                    source=package.extractfile(item)
                    assert source
                    (wheels/Path(item.name).name).write_bytes(source.read())
        subprocess.run([sys.executable,'-m','venv',str(root/'client')],check=True)
        python=root/('client/Scripts/python.exe' if os.name=='nt' else 'client/bin/python');cli=root/('client/Scripts/forma.exe' if os.name=='nt' else 'client/bin/forma')
        subprocess.run([str(python),'-m','pip','install','--no-deps',str(next(wheels.glob('*.whl')))],check=True)
        manifest=root/'workspace.json'
        with archive.open('rb') as stream:
            archive_digest = hashlib.file_digest(stream, 'sha256').hexdigest()
        manifest.write_text(json.dumps({'schema':1,'protocol':'1','platform':'windows-x86_64' if os.name=='nt' else 'linux-x86_64','python':'3.12',
            'url':archive.as_uri(),'sha256':archive_digest}))
        env={**os.environ,'PYTHONPATH':'','FORMA_COMPONENT_CACHE':str(root/'cache'),'PIP_NO_INDEX':'1'}
        workspace=root/'project with spaces'
        subprocess.run([str(python), '-I', '-m', 'pip', 'check'], check=True, cwd=root, env=env)
        bad=root/'bad.json'
        bad.write_text(json.dumps({**json.loads(manifest.read_text()),'sha256':'0'*64}))
        rejected=subprocess.run([str(cli),'install','--workspace',str(root/'bad-project'),'--manifest',bad.as_uri()],cwd=root,env=env,capture_output=True,text=True,check=False,timeout=240)
        assert rejected.returncode and 'checksum mismatch' in rejected.stderr,rejected
        assert not (root/'bad-project/.forma/components.json').exists()
        subprocess.run([str(cli),'install','--workspace',str(workspace),'--manifest',manifest.as_uri()],cwd=root,env=env,check=True,timeout=240)
        manifest.unlink()  # Subsequent starts must resolve the workspace pin/cache offline.
        config=json.loads(subprocess.check_output([str(cli),'agent-config','--workspace',str(workspace)],cwd=root,env=env,text=True))
        occupied=socket.socket();occupied.bind(('127.0.0.1',0));occupied.listen()
        occupied_port=occupied.getsockname()[1]
        failed=subprocess.run([str(cli),'start','--workspace',str(workspace),'--port',str(occupied_port),'--no-browser'],cwd=root,env=env,capture_output=True,text=True,check=False,timeout=60)
        assert failed.returncode and 'ready' not in failed.stdout,failed
        assert occupied.getsockname()[1]==occupied_port
        service=subprocess.Popen([str(cli),'start','--workspace',str(workspace),'--no-browser'],cwd=root,env=env,stdout=subprocess.PIPE,text=True)
        agents=[]
        try:
            ready=line(service);assert ready['status']=='ready'
            assert ready['authoring_backend'] == 'rust', ready
            bundle=Path(ready['bundle'])
            installed=bundle/('.forma-venv/Scripts/python.exe' if os.name=='nt' else '.forma-venv/bin/python')
            scripts=Path(__file__).resolve().parent
            binary=bundle/('bin/forma-service.exe' if os.name=='nt' else 'bin/forma-service')
            subprocess.run([installed, '-I', scripts/'check-client-wheels.py', archive], cwd=root, env=env, check=True)
            slide_report = root / 'asset-slide.json'
            subprocess.run([installed, '-I', '-m', 'unittest', 'discover', '-s', scripts.parent/'tests',
                            '-p', 'test_native_authoring.py', '-v'], cwd=root, check=True,
                           env={**env,'FORMA_SERVICE_BIN':str(binary),
                                'FORMA_ASSET_SLIDE_REPORT':str(slide_report)})
            evidence = json.loads(slide_report.read_bytes())
            evidence['archive_sha256'] = archive_digest
            evidence['service_sha256'] = hashlib.sha256(binary.read_bytes()).hexdigest()
            evidence['revision'] = os.environ.get('GITHUB_SHA')
            archive.with_suffix('.asset-slide.json').write_text(
                json.dumps(evidence, indent=2) + '\n', encoding='utf-8')
            for version in ('baseline', 'edited'):
                row = evidence[version]
                print('PASS reopened asset', row['pin']['asset'], row['step_sha256'],
                      row['mass_kg'], 'kg', row['samples'][-1], flush=True)
            slide=bundle/'fixtures/runtime-slide'
            report=json.loads(subprocess.check_output([binary,'execute',slide/'machine-package.json',slide/'task.json'],
                                                      cwd=root,env=env,timeout=60))
            assert report['status']=='completed' and len(report['receipts'])==1,report
            print('PASS installed plate lifecycle and MuJoCo slide')
            def post(path: str, value: Any) -> Any:
                with urlopen(Request(ready['endpoint']+path,data=json.dumps(value).encode(),headers={
                    'Content-Type':'application/json','X-Forma-Workspace':ready['identity']['workspace_id'],
                    'X-Forma-Session':ready['identity']['session_id']}),timeout=30) as response:
                    return json.load(response)
            if json.loads((bundle/'manifest.json').read_text()).get('embodied_agent'):
                machine = post('/v1/agent/machine', {})
                assert machine['scene_id'] == 'so101-manipulation' and machine['session_id'] is None
                suffix = '.exe' if os.name == 'nt' else ''
                trial = bundle / 'agent/fixture'
                assert (bundle / 'agent/evaluate.py').is_file()
                probe = subprocess.run([str(bundle / ('bin/live_reasoning'+suffix)), '--session'],
                    cwd=root, env=env, capture_output=True, text=True, check=False, timeout=20)
                assert 'usage: live_reasoning' in probe.stderr, probe.stderr
                feedback = subprocess.run([str(bundle / ('bin/forma-service'+suffix)), 'interactive',
                    str(trial/'machine-package.json'), str(trial/'observation.json')], cwd=root,
                    env=env, input=json.dumps({'op':'observe'})+chr(10), text=True,
                    capture_output=True, timeout=60, check=True)
                assert json.loads(feedback.stdout.splitlines()[1])['result']['observation']['source']=='simulated_feedback'
            eco=bundle/'fixtures/eco'
            scene=json.loads((eco/'scene.json').read_text())
            post('/v1/scenes',{'format':'native','document':scene})
            for name in ('water.json','tracer.json','retention.json'):
                document=json.loads((eco/name).read_text())
                native_env={**env};native_env.pop('LD_LIBRARY_PATH',None)
                result=subprocess.run([str(bundle/('bin/forma-service.exe' if os.name=='nt' else 'bin/forma-service')),'eco-evaluate'],
                    input=json.dumps({'document':document,'scene':scene if document['scene'] else None}),
                    cwd=root,env=native_env,text=True,capture_output=True,check=True)
                assert post('/v1/eco/evaluate',document)==json.loads(result.stdout)
            print('PASS installed EcoIR water-budget, tracer and retention CLI/HTTP equivalence')
            agent=subprocess.Popen(config['mcp']['servers']['forma']['command'],cwd=root,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
            agents.append(agent)
            assert rpc(agent,'initialize')['result']['capabilities']['tools']=={}
            names=[t['name'] for t in rpc(agent,'tools/list')['result']['tools']]
            assert 'openindustries.rust_asset_publish' in names
            response=rpc(agent,'tools/call',{'name':'openindustries.rust_scene_snapshot'})
            assert not response['result'].get('isError'),response
            denied=rpc(agent,'tools/call',{'name':'openindustries.rust_scene_save','arguments':{'expected_scene_revision':0}})
            assert denied['result'].get('isError'),denied
            writer=subprocess.Popen(config['mcp']['servers']['forma']['command']+['--write'],cwd=root,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
            agents.append(writer)
            saved=rpc(writer,'tools/call',{'name':'openindustries.rust_scene_save','arguments':{'expected_scene_revision':0}})
            assert not saved['result'].get('isError'),saved
            print('PASS automatic install, offline pinned restart, generated OpenCode config, real MCP snapshot, read-only rejection and explicit write/save')
        finally:
            for agent in agents:
                agent.stdin.close();agent.wait(timeout=15)
            if os.name == 'nt':
                subprocess.run([str(cli),'stop','--workspace',str(workspace)],cwd=root,env=env,check=True,timeout=60)
            else:
                service.terminate()
            assert service.wait(timeout=20)==0
            with socket.create_connection(('127.0.0.1',occupied_port),timeout=2):
                pass
            occupied.close()
        if args.html_output:
            subprocess.run(
                [sys.executable, scripts / "portability/verify_release_html.py",
                 bundle, args.html_output.resolve(), *options],
                cwd=root, env=env, check=True, timeout=1500,
            )
        if args.reference_output:
            # Keep the installation, but take the dashboard, service and MCP offline first.
            subprocess.run(
                [sys.executable, "-I", scripts / "html/verify_recording.py",
                 args.reference_output.resolve(), "--installed", bundle, installed],
                cwd=root, env=env, check=True, timeout=1100,
            )


if __name__=='__main__':
    main()
