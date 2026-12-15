"""End-to-end tests with local fake providers. Python standard library only."""
import math, argparse, json, os, pathlib, re, socket, struct, subprocess, tempfile, threading, time, urllib.request, urllib.error
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

class Mock(BaseHTTPRequestHandler):
    def log_message(self,*args): pass
    def do_POST(self):
        assert self.headers['Authorization']=='Bearer TEST-ONLY'
        body=self.rfile.read(int(self.headers['Content-Length']))
        calls.append(self.path)
        mime='application/json'
        if self.path=='/asr':
            assert b'name="file"' in body and b'RIFF' in body and b'name="model"' in body
            if b'latency-test' in body:time.sleep(9.11)
            if b'timeout-test' in body:
                time.sleep(15)
                return  # Client already closed the connection on its 13 s deadline.
            at=body.index(b'RIFF')
            assert struct.unpack_from('<I',body,at+24)[0]==16000
            res=json.dumps({'text':answers.pop(0) if answers else '语音测试'}).encode()
        elif self.path=='/chat':
            q=json.loads(body)['messages']
            prompt=q[-1]['content']
            if prompt=='测试分句':
                assert json.loads(body)['stream']
                self.send_response(200)
                self.send_header('Content-Type','text/event-stream; charset=utf-8')
                self.end_headers()
                def delta(**part):
                    event=json.dumps({'choices':[{'delta':part}]},ensure_ascii=False)
                    self.wfile.write(('data: '+event+'\n\n').encode())
                    self.wfile.flush()
                delta(reasoning_content='不应朗读。')
                delta(content='[hap')
                delta(content='py:75]第一')
                delta(content='句。')
                if not spoken.wait(4):return
                time.sleep(.6)
                delta(content='第二句！')
                self.wfile.write(b'data: [DONE]\n\n')
                return
            if prompt=='原问题':time.sleep(3.5)
            if prompt=='照常回答':time.sleep(.8)
            if prompt=='选电机，省电一点':
                assert not any(m['content']=='选电机' for m in q)
            assert '喜欢蓝色' in q[0]['content']
            assert not any('离线演示' in m['content'] for m in q)
            if q[-1]['content']=='慢速':time.sleep(1)
            tag='[comfort:45]' if q[-1]['content']=='你好' else '[happy:80]'
            if q[-1]['content'] in ('我得去开会了','别挂断'):tag+='[end]'
            res=json.dumps({'choices':[{'message':{'content':tag+'你好，'+q[-1]['content']}}]}).encode()
        elif self.path=='/probe':
            q=json.loads(body)['messages']
            assert len(q)==1 and q[0]['role']=='user' and '喜欢蓝色' not in str(q)
            res=json.dumps({'choices':[{'message':{'content':'OK'}}]}).encode()
        else:
            assert self.path=='/tts' and json.loads(body)['voice']=='test' and json.loads(body)['input']
            utterances.append(json.loads(body)['input'])
            if '第一句。' in utterances[-1]:spoken.set()
            if '你好，选电机' in utterances[-1] and '省电一点' not in utterances[-1]:time.sleep(2)
            mime='audio/wav'
            res=synthetic_speech
        self.send_response(200)
        self.send_header('Content-Type',mime)
        self.send_header('Content-Length',str(len(res)))
        self.end_headers()
        self.wfile.write(res)

def wave(n):
    return struct.pack('<4sI4s4sIHHIIHH4sI',b'RIFF',36+n,b'WAVE',b'fmt ',16,1,1,16000,32000,2,16,b'data',n)+bytes(n)

# Silent intervals make sure the mouth closes during a pause within the reply.
synthetic_speech=wave(64000)[:44]+b''.join(
    struct.pack('<h',int(3000*math.sin(i*.09)) if i%16000<8000 else 0)
    for i in range(32000))

def call(route,payload=None,auth=True,timeout=8):
    raw=isinstance(payload,bytes)
    req=urllib.request.Request(url+'/api/'+route,data=payload if raw else json.dumps(payload or {}).encode(),
        headers={'X-HotDog':token if auth else '', 'Content-Type':'audio/wav' if raw else 'application/json'})
    with urllib.request.urlopen(req,timeout=timeout) as r:
        return r.read() if route=='tts' else json.load(r)

def spawn():
    global proc,token
    proc=subprocess.Popen([args.exe,'--port',str(port),'--data-dir',tmp,'--no-open'],env=env)
    for _ in range(80):
        try:
            with urllib.request.urlopen(url,timeout=1) as r:
                token=re.search('name="hotdog-token" content="([^"]+)',r.read().decode())[1]
            return
        except OSError:time.sleep(.1)
    raise RuntimeError('app not ready')

def stop():
    if proc.poll() is None:
        try:call('exit');proc.wait(3)
        except Exception:proc.terminate();proc.wait()

parser=argparse.ArgumentParser()
parser.add_argument('--advanced',action='store_true')
parser.add_argument('--short',action='store_true')
parser.add_argument('--latency',action='store_true')
spoken=threading.Event()
parser.add_argument('--noise',action='store_true')
parser.add_argument('exe');parser.add_argument('--ui',action='store_true')
args=parser.parse_args()
answers=[]
calls=[]
utterances=[]
env={k:v for k,v in os.environ.items() if k not in ('HOTDOG_SERIAL','HOTDOG_CPPBOX_BRIDGE','XIAOWEI_SERIAL','XIAOWEI_CPPBOX_BRIDGE')}
mock=ThreadingHTTPServer(('127.0.0.1',0),Mock)
threading.Thread(target=mock.serve_forever,daemon=True).start()
with socket.socket() as s:
    s.bind(('127.0.0.1',0));port=s.getsockname()[1]
url=f'http://127.0.0.1:{port}'
with tempfile.TemporaryDirectory() as base:
    root=pathlib.Path(base)
    old=root/'Xiaowei'
    old.mkdir()
    (old/'.xiaowei.lock').touch()
    (old/'state.json').write_text(json.dumps({'name':'自定义','memories':['旧版记忆']}),encoding='utf8')
    (old/'providers.json').write_text('{}',encoding='utf8')
    cfg=dict(env,LOCALAPPDATA=base,XDG_DATA_HOME=base)
    def run_cli(*args2):
        return subprocess.run([args.exe,'--cli',*args2],env=cfg,input=b'/memory\n/quit\n',capture_output=True,timeout=6,check=True).stdout.decode('utf8')
    run_cli('--data-dir',str(root/'自选路径'))
    assert old.is_dir() and not (root/'热狗').exists()
    assert '旧版记忆' in run_cli()
    assert (root/'热狗/providers.json').is_file() and not old.exists()
    old.mkdir()
    (old/'state.json').write_text('{}',encoding='utf8')
    assert '旧版记忆' in run_cli() and (old/'state.json').exists()
    print('PASS: migrate legacy folder, respect explicit directory and existing destination')
with tempfile.TemporaryDirectory() as tmp:
    pathlib.Path(tmp,'state.json').write_text(json.dumps({'name':'小薇','memories':['旧版记忆']}),encoding='utf8')
    spawn()
    try:
        old=call('state')
        assert old['name']=='热狗' and old['memories']==['旧版记忆'] and old['expressive']
        call('forget',dict(text='旧版记忆'))
        try:call('state',auth=False);raise AssertionError('missing token allowed')
        except urllib.error.HTTPError:pass
        assert call('chat',{'text':'记住：喜欢蓝色','id':'one'})['memories']==['喜欢蓝色']
        locked=subprocess.run([args.exe,'--cli','--data-dir',tmp],env=env,input=b'/clear yes\n',capture_output=True,timeout=4)
        assert locked.returncode!=0 and '已被占用' in locked.stderr.decode('utf8')
        assert len(call('state')['messages'])==2
        stop();spawn()
        assert call('state')['memories']==['喜欢蓝色']
        first=call('state')['messages']
        assert first and call('chats')==[]
        for _ in range(2):
            assert not call('chat-new')['messages']
        assert len(call('chats'))==1
        b=call('chat',dict(id='second',text='记住：喜欢咖啡'))
        assert len(b['messages'])==2
        stop();spawn()
        assert call('state')['messages']==b['messages']
        assert len(call('chats'))==1
        a=call('chat-open',dict(id=call('chats')[0]['id']))
        assert a['messages']==first and a['memories']==['喜欢蓝色','喜欢咖啡']
        stop();spawn()
        assert call('state')['messages']==first
        call('chat-delete',dict(id=call('chats')[0]['id']))
        assert call('chats')==[]
        call('forget',dict(text='喜欢咖啡'))
        print('PASS: manual chats, shared memory, restart and switch')
        before=call('state')['messages']
        for voice in (False,True):
            try:
                call('chat',dict(id='missing',text='你好',voice=voice,stream=voice))
                raise AssertionError('unexpected local reply')
            except urllib.error.HTTPError as exc:
                assert exc.code==400 and '配置对话模型' in json.load(exc)['error']
            assert call('state')['messages']==before
        # Simulate upgrading an old profile. Demo turns remain visible but never reach the model.
        stop()
        path=pathlib.Path(tmp,'state.json')
        saved=json.loads(path.read_text(encoding='utf8'))
        saved['messages'].extend([dict(role='user',text='旧问题',at=1,mood='neutral'),
            dict(role='assistant',source='离线演示',text='旧版离线演示',at=2,mood='happy')])
        path.write_text(json.dumps(saved),encoding='utf8')
        spawn()
        assert call('state')['messages'][-1]['source']=='离线演示'
        probe=dict(url=f'http://127.0.0.1:{mock.server_port}/probe',model='mock',key='TEST-ONLY')
        assert call('test-chat',{'services':{'chat':probe}})['reply']=='OK'
        assert calls==['/probe']
        calls.clear()
        services={k:dict(url=f'http://127.0.0.1:{mock.server_port}/{k}',model='mock',key='TEST-ONLY',voice='test') for k in ('chat','asr','tts')}
        services['tts']['model']='FunAudioLLM/CosyVoice2-0.5B'
        res=call('settings',dict(name='热狗',persona='简洁',services=services))
        assert 'TEST-ONLY' not in str(res) and b'TEST-ONLY' not in pathlib.Path(tmp,'state.json').read_bytes()
        text=call('asr',wave(3200))['text']
        res=call('chat',dict(text=text,id='two'))
        assert res['mood']=='happy' and res['messages'][-1]['text']=='你好，语音测试'
        assert res['messages'][-1]['source']=='API · mock'
        assert call('tts',dict(text='你好')).startswith(b'RIFF')
        assert calls==['/asr','/chat','/tts']
        try:
            call('test-asr',{})
            raise AssertionError('test-only route is accessible in production')
        except urllib.error.HTTPError as exc:
            assert '未知操作' in json.load(exc)['error']
        assert b'test-asr' not in urllib.request.urlopen(url+'/app.js').read()
        assert pathlib.Path('tests/voice-fixture.wav').read_bytes() not in pathlib.Path(args.exe).read_bytes()
        print('PASS: no ASR test route, UI or audio fixture in normal release')
        if args.latency:
            for model in ['latency-test','timeout-test']:
                current=dict(services,asr=dict(services['asr'],model=model))
                call('settings',dict(name='热狗',persona='简洁',services=current))
                start=time.monotonic()
                try:
                    response=call('asr',wave(32000),timeout=18)
                    assert model=='latency-test' and response['text']=='语音测试'
                except urllib.error.HTTPError as exc:
                    response=json.load(exc)
                    assert model=='timeout-test' and '超时' in response['error'],response
                print('PASS:',model,round(time.monotonic()-start,2),'s',flush=True)
            call('settings',dict(name='热狗',persona='简洁',services=services))
        assert utterances==['你好']
        call('tts',dict(text='回来啦',mood='sweet',intensity=80))
        assert '撒娇' in utterances[-1] and utterances[-1].endswith('<|endofprompt|>回来啦')
        call('settings',dict(name='热狗',persona='简洁',services=services,expressive=False))
        call('tts',dict(text='回来啦',mood='sweet',intensity=80))
        assert utterances[-1]=='回来啦'
        call('settings',dict(name='热狗',persona='简洁',services=services,expressive=True))
        def slow():
            try:call('chat',dict(text='慢速',id='three'))
            except urllib.error.HTTPError:pass
        t=threading.Thread(target=slow);t.start();time.sleep(.25)
        call('cancel',{'id':'three'});t.join()
        assert len(call('state')['messages'])==6
        call('motion',{'action':'mouth_start'});time.sleep(.1)
        assert call('ping')['action']=='mouth_start'
        time.sleep(4.5)
        assert call('ping')['action']=='mouth_stop'
        print('PASS: local memory, credentials, ASR -> chat -> TTS, cancellation, mouth timeout',flush=True)
        for i,phrase in enumerate(('我得去开会了','别挂断','再见')):
            answer=call('chat',dict(text=phrase,id=f'end{i}',voice=True))
            assert answer['hangup']==(i!=1),answer
            assert '[end]' not in answer['messages'][-1]['text']
        call('clear')
        if args.short:
            subprocess.run(['node','tests/browser.cjs',url,'--short'],timeout=40,check=True)
        if args.advanced:
            utterances.clear()
            subprocess.run(['node','tests/browser.cjs',url,'--advanced'],timeout=80,check=True)
            assert spoken.is_set() and len(utterances)==8,utterances
            history=call('state')['messages']
            assert [x['text'] for x in history[::2]]==['测试分句','原问题，改一下','选电机，省电一点','好','照常回答','我得去开会了','拜拜'],history
            assert history[1]['text']=='第一句。第二句！'
            call('clear')
        if args.noise:
            calls.clear()
            subprocess.run(['node','tests/browser.cjs',url,'--noise'],timeout=125,check=True)
            assert calls.count('/asr')==3 and calls.count('/chat')==3,calls
            call('clear')
        if args.ui:
            answers.extend(['旁人说你好热狗','喂，你好热购！','语音测试','你好','旁人在聊天','你好，热狗，吃饭了吗','拜拜','你好','热狗','你好热狗，过期回答','','迟到的回答'])
            calls.clear()
            utterances.clear()
            subprocess.run(['node','tests/browser.cjs',url],timeout=210,check=True)
            assert calls[:5]==['/asr']*3+['/chat','/tts'],calls
            assert '开心' in utterances[0] and '温柔' in utterances[1]
            assert '开心' in utterances[2] and '撒娇' in utterances[-1]
            assert utterances[3].endswith('好，下次见！') and sum('好，下次见！' in line for line in utterances)==1
            assert '嗯，我在！' in utterances[4] and sum('嗯，我在！' in line for line in utterances)==1
            extra=int(bool(os.environ.get('TEST_AUDIO')))
            assert not answers and calls.count('/asr')==12+extra and calls.count('/chat')==4+extra,calls
            print('PASS: voice hangup, model safeguards, wake filtering, emotional preview')
        call('forget',{'text':'喜欢蓝色'})
        assert call('state')['memories']==(['下午散步'] if args.ui else [])
        print("PASS: only the selected memory is removed")
    finally:stop();mock.shutdown()
