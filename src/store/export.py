"""One-shot, read-only export for old Cosmos homes. stdout is private to the importer."""
import json
import pathlib
import sqlite3
import sys


def emit(tag, value):
    print(json.dumps({tag: value}, ensure_ascii=True, allow_nan=False))


db = sqlite3.connect(pathlib.Path(sys.argv[1]).resolve().as_uri() + '?mode=ro', uri=True)
db.row_factory = sqlite3.Row
db.execute('BEGIN')
if db.execute('PRAGMA quick_check').fetchone()[0] != 'ok' or db.execute('PRAGMA foreign_key_check').fetchone():
    raise ValueError('Legacy database failed integrity checks')
tables = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'")}
for table in ('entries', 'queue', 'overrides'):
    if table in tables and db.execute(
        f'SELECT 1 FROM {table} t LEFT JOIN sessions s ON s.id=t.sid WHERE s.id IS NULL LIMIT 1'
    ).fetchone():
        raise ValueError(f'Orphan rows in {table}')
for row in db.execute('SELECT * FROM sessions ORDER BY rowid'):
    s = dict(row)
    for key in ('pinned', 'archived', 'fast'):
        s[key] = bool(s.get(key))
    s['usage'] = json.loads(s.get('usage') or 'null')
    sid = (s['id'],)
    overrides = {}
    if 'overrides' in tables:
        for route, effort, fast in db.execute('SELECT route,effort,fast FROM overrides WHERE sid=?', sid):
            overrides[route] = [effort, None if fast is None else bool(fast)]
    emit('Session', [s, overrides])
    if 'entries' in tables:
        for e in db.execute('SELECT at,kind,text,data FROM entries WHERE sid=? ORDER BY seq', sid):
            emit('Entry', dict(e, id=0, data=json.loads(e['data'] or 'null')))
    if 'queue' in tables:
        for p in db.execute('SELECT * FROM queue WHERE sid=? ORDER BY id', sid):
            emit('Queued', [dict(p), json.loads(dict(p).get('images') or '[]')])
    emit('End', [s['updated'], s['tokens'], s['usage']])

# Independent counts and a mandatory final frame: an empty/truncated process
# stream must never become the authoritative directory, even on exit code 0.
emit('Counts', [db.execute(f'SELECT count(*) FROM {table}').fetchone()[0]
                if table in tables else 0
                for table in ('sessions', 'entries', 'queue', 'overrides')])
