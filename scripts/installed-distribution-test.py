"""Exercise automatic component acquisition and MCP from a fresh installed CLI."""
from __future__ import annotations
import hashlib
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tarfile
import tempfile
import threading
from typing import Any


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
    archive=Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as directory:
        root=Path(directory);wheels=root/'wheels';wheels.mkdir()
        with tarfile.open(archive) as package:
            for item in package.getmembers():
                if item.name.startswith('forma-demo/wheels/openforma-') and item.name.endswith('.whl'):
                    source=package.extractfile(item)
                    assert source
                    (wheels/Path(item.name).name).write_bytes(source.read())
        subprocess.run([sys.executable,'-m','venv',str(root/'client')],check=True)
        python=root/('client/Scripts/python.exe' if os.name=='nt' else 'client/bin/python');cli=root/('client/Scripts/forma.exe' if os.name=='nt' else 'client/bin/forma')
        subprocess.run([str(python),'-m','pip','install','--no-deps',str(next(wheels.glob('*.whl')))],check=True)
        manifest=root/'workspace.json'
        manifest.write_text(json.dumps({'schema':1,'protocol':'1','platform':'windows-x86_64' if os.name=='nt' else 'linux-x86_64','python':'3.12',
            'url':archive.as_uri(),'sha256':hashlib.file_digest(archive.open('rb'),'sha256').hexdigest()}))
        env={**os.environ,'PYTHONPATH':'','FORMA_COMPONENT_CACHE':str(root/'cache'),'PIP_NO_INDEX':'1'}
        workspace=root/'project with spaces'
        base=[str(cli),'--workspace',str(workspace)]
        subprocess.run([str(cli),'install','--workspace',str(workspace),'--manifest',manifest.as_uri()],cwd=root,env=env,check=True,timeout=240)
        manifest.unlink()  # Subsequent starts must resolve the workspace pin/cache offline.
        config=json.loads(subprocess.check_output([str(cli),'agent-config','--workspace',str(workspace)],cwd=root,env=env,text=True))
        service=subprocess.Popen([str(cli),'start','--workspace',str(workspace),'--no-browser'],cwd=root,env=env,stdout=subprocess.PIPE,text=True)
        agents=[]
        try:
            ready=line(service);assert ready['status']=='ready'
            agent=subprocess.Popen(config['mcp']['servers']['forma']['command'],cwd=root,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
            agents.append(agent)
            assert rpc(agent,'initialize')['result']['capabilities']['tools']=={}
            names=[t['name'] for t in rpc(agent,'tools/list')['result']['tools']]
            if os.environ.get('FORMA_EXPECT_MOTION')=='1':
                assert 'openindustries.rust_motion_discover' in names
                guide=rpc(agent,'tools/call',{'name':'openindustries.rust_motion_discover','arguments':{}})['result']['structuredContent']
                assert guide['native_motion']['workspace_attachment']=='not_configured'
                assert guide['scene_commands']['articulated_animation'] is False
                assert guide['example']['status']==('unsupported_platform' if os.name=='nt' else 'available')
                assert 'openindustries.rust_motion_discover' in (workspace/'AGENTS.md').read_text()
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


if __name__=='__main__':
    main()
