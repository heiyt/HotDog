"""Exercise actual UTF-8 Linux tarballs from x64 Linux with native or temporary QEMU."""
from pathlib import Path
import hashlib
import json
import re
import os
import shutil
import subprocess
import sys
import socket
import time
import urllib.request
import tempfile

dist = Path(__file__).resolve().parents[1] / "dist/热狗-6.0"
env = {k: v for k, v in os.environ.items()
       if not k.startswith(("HOTDOG_", "XIAOWEI_"))}
with tempfile.TemporaryDirectory(prefix="hotdog-") as work:
    base = Path(work)
    if len(sys.argv) == 2:
        # Optional local, apt-verified Ubuntu package. No installation or binfmt changes.
        deb = Path(sys.argv[1]).resolve()
        info = subprocess.check_output(["apt-cache", "show", "qemu-user-static"], text=True)
        hashes = [s.split()[1] for s in info.splitlines() if s.startswith("SHA256: ")]
        with deb.open("rb") as f:
            assert hashlib.file_digest(f, "sha256").hexdigest() in hashes
        with subprocess.Popen(["dpkg-deb", "--fsys-tarfile", deb], stdout=subprocess.PIPE) as unpack:
            emulators=["./usr/bin/qemu-aarch64-static"]
            if os.getenv("HOTDOG_LEGACY_ARCH_TESTS"):emulators.append("./usr/bin/qemu-arm-static")
            subprocess.run(["tar", "-xf", "-", "-C", base, *emulators], stdin=unpack.stdout, check=True)
            assert unpack.wait() == 0
    targets=[("arm64", "aarch64")]
    if os.getenv("HOTDOG_LEGACY_ARCH_TESTS"):
        targets.extend([("x64", ""), ("armv7", "arm")])
    for arch, cpu in targets:
        folder = base / arch
        folder.mkdir()
        if os.getenv("HOTDOG_TEST_BIN"):
            (folder/"热狗").mkdir()
            shutil.copyfile(os.environ["HOTDOG_TEST_BIN"],folder/"热狗/热狗")
            (folder/"热狗/热狗").chmod(0o755)
        else:
            subprocess.run(["tar", "-xzf", dist / f"热狗-linux-{arch}.tar.gz", "-C", folder], check=True)
        cwd = folder / "热狗"
        assert os.access(cwd / "热狗", os.X_OK)
        command = ["./热狗", "--cli"]
        if cpu:
            name = f"qemu-{cpu}-static"
            command.insert(0, shutil.which(name) or str(base / "usr/bin" / name))
        env["XDG_DATA_HOME"] = str(folder / "用户数据")
        env["XDG_CONFIG_HOME"] = str(folder / "config")
        env["HOME"] = str(folder)
        env["PATH"] = str(folder) + os.pathsep + os.environ["PATH"]
        opener=folder/"xdg-open"
        opener.write_text('#!/bin/sh\nprintf "%s" "$1" > "$HOME/opened"\n')
        opener.chmod(0o700)
        def run(text):
            return subprocess.run(command, cwd=cwd, env=env, text=True, input=text,
                                  stdout=subprocess.PIPE, timeout=20, check=True).stdout
        assert "热狗" in run("/status\n/remember 迁移测试\n你好\n/quit\n")
        assert "迁移测试" in run("/memory\n/quit\n")
        assert (folder / "用户数据/热狗/state.json").is_file()
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0))
            port=sock.getsockname()[1]
        gui=command[:-1]+["--no-open","--port",str(port)]
        url=f"http://127.0.0.1:{port}/"
        local=urllib.request.build_opener(urllib.request.ProxyHandler({}))
        def api(route, body=None):
            req=urllib.request.Request(url+'api/'+route,json.dumps(body or {},ensure_ascii=False).encode(),
                headers={'X-HotDog':token,'Content-Type':'application/json'})
            with local.open(req,timeout=8) as response:
                return json.load(response)
        def wait_for_home(web):
            for attempt in range(100):
                try:
                    with local.open(url,timeout=2) as res:
                        page=res.read().decode()
                    assert '语音对话' in page
                    return re.search(r'name="hotdog-token" content="([^"]+)"',page)[1]
                except urllib.error.URLError:
                    if web.poll() is not None or attempt==99:raise
                    time.sleep(.10)
        state=folder/"用户数据/热狗"
        reg=folder/"config/autostart/local.hotdog.voice.desktop"
        key=state/"voice-start.key"
        with subprocess.Popen(gui,cwd=cwd,env=env) as web:
            try:
                token=wait_for_home(web)
                with local.open(url+'app.js',timeout=5) as res:
                    ui=res.read()
                    assert b'stationaryFilter' in ui and b'localVad' in ui and b'candidateUntil' in ui
                    assert b'startSeedDuplex' in ui and b'seed-mic.js' in ui
                with local.open(url+'seed-mic.js',timeout=5) as res:
                    assert res.read()==(dist.parents[1]/'ui'/'seed-mic.js').read_bytes()
                with local.open(url+'vad-worker.js',timeout=5) as res:
                    assert b'silero-vad.onnx' in res.read()
                with local.open(url+'kws.js',timeout=5) as res:
                    assert b'zipformer' in res.read().lower()
                for name in ('rnnoise.wasm','ort-wasm.wasm','campplus.onnx','silero-vad.onnx','kws-tokens.txt','kws-encoder.onnx','kws-decoder.onnx','kws-joiner.onnx'):
                    with local.open(url+name,timeout=15) as res:
                        digest=hashlib.sha256(res.read()).digest()
                    assert digest==hashlib.sha256((dist.parents[1]/'audio'/name).read_bytes()).digest()
                cfg=api('state')
                cfg['voice'].update(engine='seeduplex',startVoice=True,seedWord='你好热狗')
                cfg['services']['seeduplex']={'key':'TEMP-ONLY'}
                for name in ('chat','asr','tts'):
                    cfg['services'][name]=dict(url='https://example.invalid/'+name, model='test',voice='test',key='TEMP-ONLY-'+name)
                api('settings',cfg)
                assert '--login-voice' in reg.read_text() and 'TEMP-ONLY' not in reg.read_text()
                master_key=state/'credentials.key'
                assert not key.exists() and master_key.stat().st_mode & 0o777 == 0o600
                assert len(master_key.read_bytes())==32 and b'TEMP-ONLY' not in master_key.read_bytes()
                assert 'TEMP-ONLY' not in (state/'state.json').read_text()
                txt=state/'记忆.txt'
                assert api('memory-open')['path']==str(txt)
                for _ in range(50):
                    if (folder/'opened').exists() and (folder/'opened').read_text():break
                    time.sleep(.05)
                assert (folder/'opened').read_text()==str(txt)
                assert txt.read_text()=='迁移测试\n'
                txt.write_text('新内容\n第二条\n')
                assert api('memory-open')['conflict']
                preview=api('memory-preview')
                assert api('memory-apply',preview)['memories']==['新内容','第二条']
                api('memory-edit',{'old':'第二条','text':'修正后'})
            finally:
                web.terminate()
        # Simulate a backup restored with permissive file modes, then repair them.
        original_sealed=json.loads((state/'state.json').read_text())['sealed_keys']
        master_key.chmod(0o644)
        with subprocess.Popen(gui,cwd=cwd,env=env) as web:
            try:
                token=wait_for_home(web)
                cfg=api('state')
                assert cfg['keyError'] and not any(cfg['keyed'].values())
                api('clear')
                assert json.loads((state/'state.json').read_text())['sealed_keys']==original_sealed
            finally:
                web.terminate()
                master_key.chmod(0o600)
        with subprocess.Popen(gui+['--login-voice'],cwd=cwd,env=env) as web:
            try:
                token=wait_for_home(web)
                cfg=api('state')
                assert cfg['keyed']['seeduplex'] and cfg['voice']['startVoice']
                assert cfg['voice']['seedWord']=='你好热狗'
                assert cfg['memories']==['新内容','修正后']
                cfg['voice']['startVoice']=False
                api('settings',cfg)
                assert not reg.exists() and not key.exists()
            finally:
                web.terminate()
        with subprocess.Popen(gui,cwd=cwd,env=env) as web:
            try:
                token=wait_for_home(web)
                cfg=api('state')
                assert not cfg['voice']['startVoice'] and all(cfg['keyed'][k] for k in ('chat','asr','tts','seeduplex'))
                assert 'TEMP-ONLY' not in json.dumps(cfg) and 'TEMP-ONLY' not in (state/'state.json').read_text()
                cfg['removeKeys']={k:True for k in ('chat','asr','tts','seeduplex')}
                assert not any(api('settings',cfg)['keyed'].values())
                assert not json.loads((state/'state.json').read_text()).get('sealed_keys')
            finally:
                web.terminate()
        print('PASS',arch,'all four saved keys survive disabling startup, 0600 key, explicit removal')
        print("PASS",arch,"CLI, UI, models, login registration, restart, removal and memory file")
        import pty,select
        master,slave=pty.openpty()
        def uart_line():
            out=bytearray()
            while not out.endswith(b'\n'):
                assert select.select([master],[],[],3)[0],out
                out.extend(os.read(master,1))
            return out.decode().strip()
        try:
            for extended in ('0','1'):
                serial=dict(env,HOTDOG_SERIAL=os.ttyname(slave),HOTDOG_BOARD_V1=extended)
                with subprocess.Popen(gui,cwd=cwd,env=serial) as web:
                    try:
                        token=wait_for_home(web)
                        if extended=='1':
                            assert uart_line()=='power?'
                            os.write(master,b'power 1360 6850\r\n')
                            for _ in range(50):
                                reading=api('ping')['power']
                                if reading:break
                                time.sleep(.02)
                            assert reading=={'currentMa':1360,'powerMw':6850},reading
                        api('motion',dict(action='mouth_start',mood='sweet'))
                        assert [uart_line(),uart_line()]==['playful','mouth_start']
                        if extended=='1':
                            api('motion',dict(action='mouth',level=65))
                            assert uart_line()=='mouth 65'
                            for value in [101,-4,0.5,'3\nneutral']:
                                try:api('motion',dict(action='mouth',level=value))
                                except urllib.error.HTTPError as e:assert e.code==400
                                else:raise AssertionError(value)
                        api('motion',dict(action='mouth_stop'))
                        assert uart_line()=='mouth_stop'
                        if extended=='1':
                            os.write(master,b'power 999 999\n')
                            assert uart_line()=='power?'
                            os.write(master,b'power -1 4\n')
                            time.sleep(.2)
                            assert api('ping')['power'] is None
                    finally:web.terminate()
        finally:os.close(master);os.close(slave)
        print("PASS",arch,"PTY legacy frames, power, bad samples, mouth levels")
        bridge=folder/'adapter'
        log=folder/'commands'
        bridge.write_text('#!/bin/sh\nprintf "%s\\n" "$1" >> "$HOME/commands"\ncase "$1" in "power?") echo "power 800 4200";; angry) exec sleep 3;; esac\n')
        bridge.chmod(0o700)
        wrapped=dict(env,HOTDOG_CPPBOX_BRIDGE=str(bridge),HOTDOG_BOARD_V1='1',HOTDOG_SERIAL='/missing')
        with subprocess.Popen(gui,cwd=cwd,env=wrapped) as web:
            try:
                token=wait_for_home(web)
                for _ in range(100):
                    hw=api('ping')
                    if hw['power']:break
                    time.sleep(.02)
                assert hw['mode']=='cppbox' and hw['power']==dict(currentMa=800,powerMw=4200),hw
                for cmd in ('angry','mouth_start','mouth_stop'):
                    api('motion',dict(action=cmd))
                for _ in range(100):
                    if 'mouth_stop' in log.read_text():break
                    time.sleep(.02)
                assert log.read_text().splitlines()[:4]==['power?','angry','mouth_start','mouth_stop']
            finally:web.terminate()
        print('PASS',arch,'cppbox argv, timeout recovery and power reply')
