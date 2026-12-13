"""Opt-in real-model smoke. Uses the configured Host, costs tokens and creates a session.

python scripts/runtime-smoke.py path/to/cosmos path/to/trusted/test/repo \
    --routes OpenAI/my-model agent:codex/ agent:claude/ agent:pi/ OpenAI/my-model

Point COSMOS_HOME at a dedicated profile. No automatic tool approvals or auth edits.
"""
import argparse
import json
import pathlib
import subprocess
import time
import uuid


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=pathlib.Path)
    parser.add_argument('project', type=pathlib.Path)
    parser.add_argument('--routes', nargs='+', required=True)
    args = parser.parse_args()
    session = uuid.uuid4().hex
    marker = uuid.uuid4().hex[:10]
    child = subprocess.Popen([args.binary.resolve(), 'connect'], stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, text=True, encoding='utf-8')

    def call(op, **fields):
        child.stdin.write(json.dumps([4, dict(op=op, **fields)]) + '\n')
        child.stdin.flush()
        result = json.loads(child.stdout.readline())
        if result.get('error'):
            raise RuntimeError(result['error'])
        return result

    def wait():
        deadline = time.monotonic() + 180
        while time.monotonic() < deadline:
            snap = call('sync', id=session, after=0, revision=0)['snapshot']
            state = next(s['state'] for s in snap['sessions'] if s['id'] == session)
            if snap['live'].get('question'):
                call('stop', id=session)
                raise RuntimeError('Unexpected approval, stopped without authorizing')
            if state != 'running':
                if state != 'idle':
                    raise RuntimeError(f'{session} ended with {state}; inspect in Cosmos')
                return snap['entries']
            time.sleep(0.4)
        call('stop', id=session)
        raise TimeoutError(session)

    print('Session:', session, flush=True)
    try:
        call('discover')
        data = call('sync', id='', after=0, revision=0)['snapshot']
        routes = {r: a['id'] for a in data['agents'] for r in a['routes']}
        for i, route in enumerate(args.routes):
            if route not in routes:
                raise ValueError('Unavailable route: ' + route)
            if not i:
                call('start', id=session, path=str(args.project.resolve(strict=True)),
                     model=route, mode='follow', text=f'Remember {marker}. Echo it. No tools.')
            else:
                call('change', id=session, field='model', value=route)
                call('submit', id=session, mode='follow', text='Echo the original marker only. No tools.')
            entries = wait()
            answer = entries[-1]
            if (answer['kind'] != 'assistant' or marker not in answer['text'] or
                    answer['data']['executor'] != routes[route] or
                    any(e['kind'] == 'tool' for e in entries)):
                raise RuntimeError(f'Unexpected answer on turn {i + 1}: inspect {session}')
            print(i + 1, route, 'OK', flush=True)
        parent = entries[-1]['id']
        sibling = uuid.uuid4().hex[:12]
        call('submit', id=session, mode='follow', text=f'Echo only {sibling}. No tools.')
        leaf = wait()[-1]
        if sibling not in leaf['text']:
            raise RuntimeError('Sibling setup failed')
        call('jump', id=session, node=parent, expected=leaf['id'])
        call('submit', id=session, mode='follow', text='List all markers I gave you. No tools.')
        path = wait()
        if marker not in path[-1]['text'] or sibling in json.dumps(path):
            raise RuntimeError('Sibling history leaked or common root missing')
        print('Branch check OK')
    finally:
        child.stdin.close()
        child.wait(timeout=10)


if __name__ == '__main__':
    main()
