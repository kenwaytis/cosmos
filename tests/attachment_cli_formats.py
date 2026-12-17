"""Windows offline CLI smoke: python -X utf8 tests/attachment_cli_formats.py COSMOS_EXE OPENXML_DLL CHROME_EXE"""
import json, os, subprocess as sp, sys, tempfile, time, uuid, shutil
from pathlib import Path
from http.server import HTTPServer, BaseHTTPRequestHandler


def dump(x):
    return json.dumps(x, ensure_ascii=False)


class Model(BaseHTTPRequestHandler):
    def log_message(self, *args): pass
    def do_POST(self):
        self.server.body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        delta = self.server.delta
        reason = 'tool_calls' if 'tool_calls' in delta else 'stop'
        data = dump({'choices':[{'delta':delta, 'finish_reason':reason}]})
        self.send_response(200)
        self.send_header('Content-Type','text/event-stream')
        self.end_headers()
        self.wfile.write(f'data: {data}\n\ndata: [DONE]\n\n'.encode())


def run(root, model, exe, sdk, chrome):
    home, work, src = [root/x for x in ['home','workspace','原件 私有']]
    for folder in [home,work,src]: folder.mkdir()
    tag = uuid.uuid4().hex[:12]
    env = dict(os.environ, HOME=str(home), USERPROFILE=str(home), COSMOS_HOME=str(home),
               HTTP_PROXY='http://127.0.0.1:1', HTTPS_PROXY='http://127.0.0.1:1', NO_PROXY='127.0.0.1')
    script = Path(__file__).resolve().parent/'fixtures'/'attachment_documents.ps1'
    sp.run(['pwsh','-NoProfile','-File',script,sdk,src,tag],env=env,check=True)
    html = root/'source.html'
    html.write_text(f'<meta charset=utf-8><style>body{{font:20px SimHei}}</style><div style="break-after:page">验收通过 私密{tag}</div>杭州团队 验收通过 {tag}', encoding='utf8')
    sp.run([chrome,'--headless','--no-first-run','--disable-background-networking','--disable-sync','--disable-extensions','--host-resolver-rules=MAP * ~NOTFOUND','--proxy-server=http://127.0.0.1:1',f'--user-data-dir={root}/profile','--no-pdf-header-footer',f'--print-to-pdf={src}/中文 分页.pdf',html.as_uri()],env=env,timeout=35,check=True)
    for ext in ['txt','csv']:
        (src/f'中文 记录.{ext}').write_text(f'姓名,结论\n杭州,验收通过 {tag}\n附录,私密{tag}\n', encoding='utf8', newline='\r\n')
    shutil.copyfile(script.parents[2]/'assets/cosmos.png',src/'中文 图片.png')
    (home/'config.toml').write_text(f"[[models]]\nname='fixture'\nid='fixture'\nurl='http://127.0.0.1:{model.server_port}/chat'\nvision=true\n")
    env['PATH']=str(home)
    def cli(*args, data=''):
        return sp.run([exe,*args],cwd=work,env=env,input=data,encoding='utf8',stdout=sp.PIPE,check=True,timeout=15).stdout.strip()
    def step(delta):
        model.delta,model.body=delta,None
        model.handle_request()
        assert model.body, 'no model request'
        raw=dump(model.body)
        assert src.name not in raw and '私密' not in raw and '旁表' not in raw
        return model.body['messages']
    def check(ext, selectors):
        image=ext=='image'
        p=next(src.glob('*.png' if image else '*.'+ext))
        sid=cli('run','检查','--model','fixture','--detach','--image' if image else '--file',p)
        log=home/'sessions/v2'/f'{sid}.jsonl'
        first=log.read_text(encoding='utf8')
        assert tag not in first
        if not image:
            aid=next(e['data']['attachments'][0]['id'] for e in json.loads(cli('show',sid,'--json'))['snapshot']['entries'] if e['kind']=='user')
        history=[]
        for i,args in enumerate(selectors+[None]):
            delta={'content':'ok'}
            if args is not None:
                name='search_attachment' if 'query' in args else 'read_attachment'
                delta={'tool_calls':[{'index':0,'id':f'c{i}','function':{'name':name,'arguments':dump(dict(args,id=aid))}}]}
            msgs=step(delta)
            if i==0:
                assert tag not in dump(msgs)
                if not image: assert aid in dump(msgs) and p.name in dump(msgs)
            else: history.append(msgs[-1]['content'])
        cli('watch',sid)
        journal=log.read_text(encoding='utf8')
        assert '私密' not in journal and '旁表' not in journal
        if ext in ['png','image']:
            vision='data:image/png;base64,' in dump(msgs)
            print(ext,'image payload:',vision,'tools:',[s[:130] for s in history])
            assert vision,'no visual input'
        else:
            print(ext, [s[:190] for s in history])
            assert all(tag in s and '验收通过' in s for s in history) and tag in journal
            assert sum(tag in line and '"tool"' in line for line in journal.splitlines())>=2
            for folder in (home,work):
                for file in folder.rglob('*'):
                    if file.is_file() and file.stat().st_size and file.suffix!='.jsonl': assert tag.encode() not in file.read_bytes(),file
    host=sp.Popen([exe,'serve'],cwd=work,env=env,stdin=sp.DEVNULL)
    failures=[]
    try:
        for _ in range(100):
            if (home/'pipe').exists(): break
            time.sleep(.05)
        ans=json.loads(cli('connect',data=dump([4,{'op':'provider','action':'title_route','value':'off'}])+'\n'))
        assert not ans.get('error'),ans
        for ext,sel in [('docx',{'offset':4}),('xlsx',{'sheet':'杭州 一季度','unit':'B2:B2'}),('pptx',{'slide':2}),('pdf',{'page':2}),('csv',{'offset':len('姓名,结论\r\n'.encode())}),('txt',{'offset':len('姓名,结论\r\n'.encode())}),('image',{}),('png',{})]:
            if os.getenv('QA_ONLY') and ext not in os.environ['QA_ONLY'].split(','): continue
            ops=[] if ext=='image' else [{},{'unit':'pixels','limit':1}] if ext=='png' else [dict(sel,limit=1),dict({} if ext in ['docx','txt','csv'] else sel,query='验收通过',limit=1)]
            try: check(ext,ops)
            except AssertionError as e: failures.append(ext); print('FAIL',ext,e)
    finally:
        host.kill();host.wait()
    if failures: raise SystemExit('Failures: '+str(failures))


if __name__=='__main__':
    with tempfile.TemporaryDirectory() as d, HTTPServer(('127.0.0.1',0),Model) as server:
        server.timeout=10
        run(Path(d),server,*sys.argv[1:])


