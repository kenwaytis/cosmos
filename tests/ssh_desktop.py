"""Optional Windows smoke: cargo build --locked, then run with Python + AsyncSSH.
Only a loopback SSH relay is started; no system SSH configuration is changed.
"""
import asyncio
import json
import os
from pathlib import Path
import subprocess
import tempfile

import asyncssh

EXE = Path('target/debug/cosmos.exe').resolve()


async def smoke(root):
    local, remote = root / 'local', root / 'remote'
    local.mkdir()
    remote.mkdir()
    config = '[[models]]\nname="mock"\nid="mock"\nurl="http://127.0.0.1:1/chat"\n'
    (remote / 'config.toml').write_text(config)
    key = asyncssh.generate_private_key('ssh-ed25519')
    host = asyncssh.generate_private_key('ssh-ed25519')
    key.write_private_key(root / 'client')
    key.write_public_key(root / 'client.pub')
    subprocess.run(['icacls', str(root / 'client'), '/inheritance:r', '/grant:r',
                    os.environ['USERNAME'] + ':R'], check=True, stdout=subprocess.PIPE)
    hosts, live, seen = [], [], set()

    async def spawn(home, *cmd):
        return await asyncio.create_subprocess_exec(
            *cmd, env=dict(os.environ, COSMOS_HOME=str(home)), cwd=root,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    async def relay(proc):
        if proc.command not in ('cosmos connect', b'cosmos connect'):
            proc.exit(1)
            return
        cli = await spawn(remote, EXE, 'connect')
        live.append(proc)
        try:
            async for line in proc.stdin:
                cli.stdin.write(line)
                await cli.stdin.drain()
                reply = await cli.stdout.readline()
                if not reply:
                    break
                snap = json.loads(reply).get('snapshot')
                if snap and snap['id']:
                    seen.add((snap['id'], snap['sessions'][0]['head']))
                proc.stdout.write(reply)
        except (asyncssh.ConnectionLost, ConnectionError):
            pass  # intentional transport loss
        finally:
            live.remove(proc)
            cli.stdin.close()
            await cli.wait()
            proc.exit(0)

    async def call(*args):
        child = await spawn(local, EXE, '-H', 'lab', *args)
        out, err = await asyncio.wait_for(child.communicate(), 20)
        assert child.returncode == 0, (args, err, out)
        return out.decode().strip()

    async def desktop_sync(head):
        for _ in range(160):
            if (sid, head) in seen:
                return
            await asyncio.sleep(.1)
        raise RuntimeError(f'Desktop did not request Head #{head}: {seen}')

    server = await asyncssh.listen(
        '127.0.0.1', 0, server_host_keys=[host], encoding=None,
        authorized_client_keys=str(root / 'client.pub'), process_factory=relay)
    port = server.get_port()
    (root / 'known').write_bytes(f'[127.0.0.1]:{port} '.encode() + host.export_public_key())
    cf = root / 'ssh_config'
    cf.write_text(f'''Host harness
 HostName 127.0.0.1
 Port {port}
 IdentityFile "{root.as_posix()}/client"
 IdentitiesOnly yes
 UserKnownHostsFile "{root.as_posix()}/known"
 StrictHostKeyChecking yes
''')
    (local / 'config.toml').write_text(
        config + f'\n[[hosts]]\nname="lab"\nssh="harness"\nbinary="cosmos"\nssh_config="{cf.as_posix()}"\n')
    gui = None
    try:
        for home in (local, remote):
            hosts.append(await spawn(home, EXE, 'serve'))
        await asyncio.sleep(.6)
        sid = await call('new', str(root))
        prefs = {'host': 'lab', 'session': sid, 'language': 'zh-CN'}
        (local / 'desktop.json').write_text(json.dumps(prefs))
        await call('shell', sid, 'echo first')
        await call('watch', sid)
        seen.clear()
        gui = await spawn(local, EXE.with_name('cosmos-desktop.exe'))
        await desktop_sync(2)
        for proc in list(live):
            proc.channel.get_connection().abort()
        seen.clear()
        await call('jump', sid, '1')
        await desktop_sync(1)
        print('Desktop reconnected after CLI moved Head to #1')
        await call('shell', sid, 'Start-Sleep -Seconds 4; echo background-ok')
        await desktop_sync(3)
        gui.kill()
        await gui.wait()
        gui = None
        await call('watch', sid)
        snap = json.loads(await call('show', sid, '--json'))['snapshot']
        assert snap['entries'][-1]['kind'] == 'output'
        assert 'background-ok' in snap['entries'][-1]['text']
        tree = json.loads(await call('tree', sid, '--json'))
        assert tree['head'] == 4 and len(tree['tree']) == 4
        assert not list((local / 'sessions/v2').glob('*.jsonl'))
        assert len(list((remote / 'sessions/v2').glob('*.jsonl'))) == 1
        print('CLI takeover: completed #4; local logs 0, remote logs 1')
    finally:
        server.close()
        await server.wait_closed()
        for proc in ([gui] if gui else []) + hosts:
            if proc.returncode is None:
                proc.kill()
            await proc.wait()
        await asyncio.sleep(.5)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as directory:
        asyncio.run(smoke(Path(directory)))
